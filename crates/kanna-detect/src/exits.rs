use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub trait Watch {
    fn watch(&self, pid: i32) -> io::Result<bool>;
    fn unwatch(&self, pid: i32);
}

impl<W: Watch + ?Sized> Watch for Arc<W> {
    fn watch(&self, pid: i32) -> io::Result<bool> {
        (**self).watch(pid)
    }

    fn unwatch(&self, pid: i32) {
        (**self).unwatch(pid)
    }
}

impl<W: Watch + ?Sized> Watch for Rc<W> {
    fn watch(&self, pid: i32) -> io::Result<bool> {
        (**self).watch(pid)
    }

    fn unwatch(&self, pid: i32) {
        (**self).unwatch(pid)
    }
}

pub struct Exits {
    queue: OwnedFd,
    #[cfg(target_os = "linux")]
    pidfds: std::sync::Mutex<std::collections::HashMap<i32, OwnedFd>>,
}

const BATCH: usize = 16;

fn owned(fd: libc::c_int) -> io::Result<OwnedFd> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn interrupted(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EINTR)
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
impl Exits {
    pub fn new() -> io::Result<Exits> {
        let queue = owned(unsafe { libc::kqueue() })?;
        if unsafe { libc::fcntl(queue.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Exits { queue })
    }

    fn change(&self, pid: i32, flags: u16) -> io::Result<()> {
        let mut change: libc::kevent = unsafe { std::mem::zeroed() };
        change.ident = pid as libc::uintptr_t;
        change.filter = libc::EVFILT_PROC;
        change.flags = flags;
        change.fflags = libc::NOTE_EXIT;
        if unsafe { libc::kevent(self.queue.as_raw_fd(), &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn wait(&self, timeout: Option<Duration>) -> io::Result<Vec<i32>> {
        let mut events: [libc::kevent; BATCH] = unsafe { std::mem::zeroed() };
        let limit = timeout.map(|t| libc::timespec { tv_sec: t.as_secs() as libc::time_t, tv_nsec: t.subsec_nanos() as libc::c_long });
        let limit = limit.as_ref().map_or(std::ptr::null(), |t| t as *const libc::timespec);
        let n = unsafe { libc::kevent(self.queue.as_raw_fd(), std::ptr::null(), 0, events.as_mut_ptr(), BATCH as libc::c_int, limit) };
        if n < 0 {
            let error = io::Error::last_os_error();
            return if interrupted(&error) { Ok(vec![]) } else { Err(error) };
        }
        Ok(events[..n as usize].iter().filter(|e| e.filter == libc::EVFILT_PROC && e.fflags & libc::NOTE_EXIT != 0).map(|e| e.ident as i32).collect())
    }
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
impl Watch for Exits {
    fn watch(&self, pid: i32) -> io::Result<bool> {
        match self.change(pid, libc::EV_ADD | libc::EV_ONESHOT) {
            Ok(()) => Ok(true),
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn unwatch(&self, pid: i32) {
        let _ = self.change(pid, libc::EV_DELETE);
    }
}

#[cfg(target_os = "linux")]
impl Exits {
    pub fn new() -> io::Result<Exits> {
        let queue = owned(unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) })?;
        Ok(Exits { queue, pidfds: Default::default() })
    }

    pub fn wait(&self, timeout: Option<Duration>) -> io::Result<Vec<i32>> {
        let mut events: [libc::epoll_event; BATCH] = unsafe { std::mem::zeroed() };
        let limit = timeout.map_or(-1, |t| t.as_millis().min(i32::MAX as u128) as libc::c_int);
        let n = unsafe { libc::epoll_wait(self.queue.as_raw_fd(), events.as_mut_ptr(), BATCH as libc::c_int, limit) };
        if n < 0 {
            let error = io::Error::last_os_error();
            return if interrupted(&error) { Ok(vec![]) } else { Err(error) };
        }
        let pids: Vec<i32> = events[..n as usize].iter().map(|e| e.u64 as i32).collect();
        let mut pidfds = self.pidfds.lock().unwrap_or_else(|e| e.into_inner());
        for pid in &pids {
            if let Some(fd) = pidfds.remove(pid) {
                unsafe { libc::epoll_ctl(self.queue.as_raw_fd(), libc::EPOLL_CTL_DEL, fd.as_raw_fd(), std::ptr::null_mut()) };
            }
        }
        Ok(pids)
    }
}

#[cfg(target_os = "linux")]
impl Watch for Exits {
    fn watch(&self, pid: i32) -> io::Result<bool> {
        let mut pidfds = self.pidfds.lock().unwrap_or_else(|e| e.into_inner());
        if pidfds.contains_key(&pid) {
            return Ok(true);
        }
        let fd = match owned(unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as libc::c_int) {
            Ok(fd) => fd,
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => return Ok(false),
            Err(error) => return Err(error),
        };
        let mut event = libc::epoll_event { events: libc::EPOLLIN as u32, u64: pid as u64 };
        if unsafe { libc::epoll_ctl(self.queue.as_raw_fd(), libc::EPOLL_CTL_ADD, fd.as_raw_fd(), &mut event) } < 0 {
            return Err(io::Error::last_os_error());
        }
        pidfds.insert(pid, fd);
        Ok(true)
    }

    fn unwatch(&self, pid: i32) {
        let mut pidfds = self.pidfds.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(fd) = pidfds.remove(&pid) {
            unsafe { libc::epoll_ctl(self.queue.as_raw_fd(), libc::EPOLL_CTL_DEL, fd.as_raw_fd(), std::ptr::null_mut()) };
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "freebsd", target_os = "linux")))]
impl Exits {
    pub fn new() -> io::Result<Exits> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "watching a process's exit needs kqueue or pidfd"))
    }

    pub fn wait(&self, _timeout: Option<Duration>) -> io::Result<Vec<i32>> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "watching a process's exit needs kqueue or pidfd"))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "freebsd", target_os = "linux")))]
impl Watch for Exits {
    fn watch(&self, _pid: i32) -> io::Result<bool> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "watching a process's exit needs kqueue or pidfd"))
    }

    fn unwatch(&self, _pid: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    fn exited(exits: &Exits, within: Duration) -> Vec<i32> {
        let by = Instant::now() + within;
        let mut seen = vec![];
        while seen.is_empty() && Instant::now() < by {
            seen = exits.wait(Some(by - Instant::now())).unwrap();
        }
        seen
    }

    fn kill(pid: i32) {
        assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
    }

    fn sleeping() -> Child {
        Command::new("sleep").arg("30").stdin(Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn a_watched_process_that_is_killed_is_seen_to_exit() {
        let exits = Exits::new().unwrap();
        let mut child = sleeping();
        let pid = child.id() as i32;
        assert!(exits.watch(pid).unwrap());
        assert!(exits.wait(Some(Duration::from_millis(100))).unwrap().is_empty(), "it still runs");
        kill(pid);
        assert_eq!(exited(&exits, Duration::from_secs(5)), [pid]);
        child.wait().unwrap();
    }

    #[test]
    fn a_process_already_gone_is_not_watched() {
        let exits = Exits::new().unwrap();
        let mut child = Command::new("true").spawn().unwrap();
        let pid = child.id() as i32;
        child.wait().unwrap();
        assert!(!exits.watch(pid).unwrap());
    }

    #[test]
    fn an_unwatched_process_sends_nothing_when_it_exits() {
        let exits = Exits::new().unwrap();
        let mut child = sleeping();
        let pid = child.id() as i32;
        exits.watch(pid).unwrap();
        exits.unwatch(pid);
        kill(pid);
        child.wait().unwrap();
        assert!(exits.wait(Some(Duration::from_millis(200))).unwrap().is_empty());
    }

    #[test]
    fn a_grandchild_its_parent_leaves_behind_can_be_watched_once_the_parent_exits() {
        let exits = Exits::new().unwrap();
        let mut parent = Command::new("sh").arg("-c").arg("sleep 30 & echo $!; read _").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let pid = parent.id() as i32;
        assert!(exits.watch(pid).unwrap());
        let mut line = String::new();
        BufRead::read_line(&mut BufReader::new(parent.stdout.take().unwrap()), &mut line).unwrap();
        let grandchild: i32 = line.trim().parse().unwrap();
        drop(parent.stdin.take());
        assert_eq!(exited(&exits, Duration::from_secs(5)), [pid]);
        parent.wait().unwrap();
        assert_eq!(unsafe { libc::kill(grandchild, 0) }, 0, "the grandchild runs on");
        assert!(exits.watch(grandchild).unwrap());
        kill(grandchild);
        assert_eq!(exited(&exits, Duration::from_secs(5)), [grandchild]);
    }
}
