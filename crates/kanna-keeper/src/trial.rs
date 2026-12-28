use crate::pty::{self, What};
use crate::ExitStatus;
use serde_json::{Map, Value};
use std::os::fd::AsRawFd;
use std::os::unix::process::ExitStatusExt;
use std::time::{Duration, Instant};

const LOOK_EVERY: libc::c_int = 20;

pub fn run(command: &str, cwd: Option<&str>, env: &[(String, Option<String>)], limit: Duration) -> Result<Option<ExitStatus>, String> {
    let env: Map<String, Value> = env.iter().map(|(key, value)| (key.clone(), value.clone().map_or(Value::Null, Value::String))).collect();
    let (spawned, _) = pty::spawn(&pty::Base::load(), &What::Command(command), cwd, Some(&env), 24, 80).map_err(|e| format!("{e:#}"))?;
    crate::sig::set_nonblocking(spawned.master.as_raw_fd());
    let deadline = Instant::now() + limit;
    let mut printed = [0u8; 4096];
    loop {
        while unsafe { libc::read(spawned.master.as_raw_fd(), printed.as_mut_ptr().cast(), printed.len()) } > 0 {}
        let mut status = 0;
        match unsafe { libc::waitpid(spawned.pid, &mut status, libc::WNOHANG) } {
            0 => {}
            pid if pid == spawned.pid => {
                let status = std::process::ExitStatus::from_raw(status);
                return Ok(Some(status.code().map_or_else(|| ExitStatus::Signal(status.signal().unwrap_or(0)), ExitStatus::Code)));
            }
            _ => {
                let error = std::io::Error::last_os_error();
                if error.kind() != std::io::ErrorKind::Interrupted {
                    return Err(format!("couldn't wait for it: {error}"));
                }
            }
        }
        if Instant::now() >= deadline {
            unsafe {
                libc::kill(-spawned.pid, libc::SIGKILL);
                libc::kill(spawned.pid, libc::SIGKILL);
                drop(spawned.master);
                libc::waitpid(spawned.pid, &mut status, 0);
            }
            return Ok(None);
        }
        unsafe { libc::poll(std::ptr::null_mut(), 0, LOOK_EVERY) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(command: &str, env: &[(&str, &str)], limit: Duration) -> Option<ExitStatus> {
        let env: Vec<_> = env.iter().map(|(k, v)| (k.to_string(), Some(v.to_string()))).collect();
        run(command, Some("/"), &env, limit).unwrap()
    }

    #[test]
    fn a_command_runs_in_a_terminal_and_says_how_it_ended() {
        let limit = Duration::from_secs(20);
        assert_eq!(ran("[ -t 0 ] && [ -t 1 ] && [ \"$KANNA_TRIED\" = yes ] && exit 7", &[("KANNA_TRIED", "yes")], limit), Some(ExitStatus::Code(7)));
        assert_eq!(ran("i=0; while [ $i -lt 9000 ]; do echo 0123456789; i=$((i+1)); done; exit 3", &[], limit), Some(ExitStatus::Code(3)), "what it prints doesn't block it");
    }

    #[test]
    fn a_command_that_takes_too_long_is_ended() {
        let started = Instant::now();
        assert_eq!(ran("sleep 60", &[], Duration::from_millis(300)), None);
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
