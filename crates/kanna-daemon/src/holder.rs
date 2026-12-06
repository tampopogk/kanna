use std::io::{Read, Seek, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const DAEMON: &str = "kanna-daemon";

pub struct Holder {
    pub pid: Option<i32>,
    pub socket: Option<PathBuf>,
}

pub fn record(file: &mut std::fs::File, socket: &Path) {
    let _ = file.set_len(0);
    let _ = file.rewind();
    let _ = file.write_all(format!("{}\n{}\n", std::process::id(), socket.display()).as_bytes());
    let _ = file.flush();
}

pub fn recorded(lock: &mut std::fs::File, state_dir: &Path) -> Holder {
    let mut text = String::new();
    let _ = lock.rewind();
    let _ = lock.read_to_string(&mut text);
    let parse = |text: &str| text.trim().parse::<i32>().ok().filter(|pid| *pid > 0);
    let mut lines = text.lines();
    match lines.next().and_then(parse) {
        Some(pid) => Holder { pid: Some(pid), socket: lines.next().filter(|line| !line.is_empty()).map(PathBuf::from) },
        None => Holder { pid: parse(&std::fs::read_to_string(state_dir.join("daemon.pid")).unwrap_or_default()), socket: None },
    }
}

pub fn is_daemon_of(pid: i32, lock: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(lock) else { return false };
    executable(pid).is_some_and(|exe| exe.file_name().is_some_and(|name| name == DAEMON)) && holds_open(pid, meta.dev(), meta.ino())
}

#[cfg(target_os = "macos")]
fn executable(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buffer = vec![0u8; 4 * libc::PATH_MAX as usize];
    let n = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    (n > 0).then(|| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..n as usize])))
}

#[cfg(target_os = "linux")]
fn executable(pid: i32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct FileInfo {
    openflags: u32,
    status: u32,
    offset: libc::off_t,
    kind: i32,
    guardflags: u32,
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct VnodeWithPath {
    file: FileInfo,
    vnode: libc::vnode_info_path,
}

#[cfg(target_os = "macos")]
const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;

#[cfg(target_os = "macos")]
fn holds_open(pid: i32, dev: u64, ino: u64) -> bool {
    let entry = std::mem::size_of::<libc::proc_fdinfo>();
    let needed = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return false;
    }
    let mut fds: Vec<libc::proc_fdinfo> = Vec::with_capacity(needed as usize / entry + 16);
    let size = (fds.capacity() * entry) as libc::c_int;
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), size) };
    if got <= 0 {
        return false;
    }
    unsafe { fds.set_len(got as usize / entry) };
    fds.iter().filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32).any(|fd| {
        let mut info: VnodeWithPath = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<VnodeWithPath>() as libc::c_int;
        let read = unsafe { libc::proc_pidfdinfo(pid, fd.proc_fd, PROC_PIDFDVNODEPATHINFO, (&mut info as *mut VnodeWithPath).cast(), size) };
        read == size && info.vnode.vip_vi.vi_stat.vst_dev as u64 == dev && info.vnode.vip_vi.vi_stat.vst_ino == ino
    })
}

#[cfg(target_os = "linux")]
fn holds_open(pid: i32, dev: u64, ino: u64) -> bool {
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { return false };
    entries.flatten().any(|entry| std::fs::metadata(entry.path()).is_ok_and(|meta| meta.dev() == dev && meta.ino() == ino))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pid_is_kept_in_the_lock_and_read_back() {
        let dir = std::env::temp_dir().join(format!("kanna-holder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("daemon.lock")).unwrap();
        file.write_all(b"123456789\n").unwrap();
        record(&mut file, &dir.join("kanna.sock"));
        let holder = recorded(&mut file, &dir);
        assert_eq!((holder.pid, holder.socket), (Some(std::process::id() as i32), Some(dir.join("kanna.sock"))));
        file.set_len(0).unwrap();
        std::fs::write(dir.join("daemon.pid"), "42\n").unwrap();
        let holder = recorded(&mut file, &dir);
        assert_eq!((holder.pid, holder.socket), (Some(42), None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_kanna_daemon_holding_the_folders_lock_is_its_daemon() {
        let dir = std::env::temp_dir().join(format!("kanna-holder-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("daemon.lock");
        let file = std::fs::File::create(&lock).unwrap();
        let meta = std::fs::metadata(&lock).unwrap();
        let me = std::process::id() as i32;
        assert!(holds_open(me, meta.dev(), meta.ino()));
        assert!(!is_daemon_of(me, &lock), "a test binary isn't a kanna-daemon");
        drop(file);
        assert!(!holds_open(me, meta.dev(), meta.ino()));
        assert!(!is_daemon_of(999_999, &lock));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
