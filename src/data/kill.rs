//! Ending an app: a signal to each of its processes.
//!
//! Each process is addressed by pid *and* start time, through a pidfd: the
//! pidfd is opened first, then the start time is checked, so a pid that was
//! reused by an unrelated process after the sample is never signalled.

use super::procs::parse_stat_line;
use super::{Root, text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    pub pid: u32,
    pub start: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub sent: u32,
    /// Already gone, or the pid now belongs to another process.
    pub gone: u32,
    /// Not ours to signal (another user's process).
    pub denied: u32,
}

fn start_of(root: &Root, pid: u32) -> Option<(u64, char)> {
    let s = text::read(&root.proc(&format!("{pid}/stat")))?;
    let l = parse_stat_line(&s)?;
    Some((l.start, l.state))
}

/// True while the process exists, is the same one, and is not a zombie.
pub fn is_alive(root: &Root, t: Target) -> bool {
    matches!(start_of(root, t.pid), Some((start, state)) if start == t.start && state != 'Z' && state != 'X')
}

pub fn alive(root: &Root, targets: &[Target]) -> Vec<Target> {
    targets.iter().copied().filter(|&t| is_alive(root, t)).collect()
}

/// Sends `sig` (e.g. `libc::SIGTERM`) to every target that is still the same process.
pub fn signal(root: &Root, targets: &[Target], sig: i32) -> Report {
    let mut r = Report::default();
    for &t in targets {
        if t.pid <= 1 {
            r.denied += 1;
            continue;
        }
        // SAFETY: plain syscalls with integer arguments; the fd is closed below.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, t.pid as libc::pid_t, 0) } as i32;
        if fd < 0 {
            r.gone += 1;
            continue;
        }
        let res = if start_of(root, t.pid).is_some_and(|(s, _)| s == t.start) {
            let rc = unsafe { libc::syscall(libc::SYS_pidfd_send_signal, fd, sig, std::ptr::null::<libc::siginfo_t>(), 0) };
            if rc == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
        } else {
            Err(std::io::Error::from_raw_os_error(libc::ESRCH))
        };
        unsafe { libc::close(fd) };
        match res {
            Ok(()) => r.sent += 1,
            Err(e) if e.raw_os_error() == Some(libc::EPERM) => r.denied += 1,
            Err(_) => r.gone += 1,
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};
    use std::time::{Duration, Instant};

    fn target(child: &Child) -> Target {
        let pid = child.id();
        let (start, _) = start_of(&Root::system(), pid).unwrap();
        Target { pid, start }
    }

    fn wait_dead(root: &Root, t: Target, child: &mut Child) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            let _ = child.try_wait();
            if !is_alive(root, t) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    // Only processes this test spawned itself are ever signalled.
    #[test]
    fn term_ends_our_own_sleep() {
        let root = Root::system();
        let mut child = Command::new("sleep").arg("1000").spawn().unwrap();
        let t = target(&child);
        assert!(is_alive(&root, t));
        let r = signal(&root, &[t], libc::SIGTERM);
        assert_eq!(r, Report { sent: 1, gone: 0, denied: 0 });
        assert!(wait_dead(&root, t, &mut child));
        let _ = child.wait();
        // Once reaped, a second signal reports it gone and touches nothing.
        assert_eq!(signal(&root, &[t], libc::SIGTERM).gone, 1);
    }

    #[test]
    fn force_quit_after_term_is_ignored() {
        let root = Root::system();
        let mut child = Command::new("sh").args(["-c", "trap '' TERM; while :; do sleep 0.05; done"]).spawn().unwrap();
        let t = target(&child);
        std::thread::sleep(Duration::from_millis(150)); // let the trap install
        assert_eq!(signal(&root, &[t], libc::SIGTERM).sent, 1);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(alive(&root, &[t]), vec![t], "TERM is trapped");
        assert_eq!(signal(&root, &[t], libc::SIGKILL).sent, 1);
        assert!(wait_dead(&root, t, &mut child));
        let _ = child.wait();
    }

    #[test]
    fn wrong_start_time_is_never_signalled() {
        let root = Root::system();
        let mut child = Command::new("sleep").arg("1000").spawn().unwrap();
        let mut t = target(&child);
        t.start += 1; // as if the pid had been reused
        assert_eq!(signal(&root, &[t], libc::SIGTERM), Report { sent: 0, gone: 1, denied: 0 });
        t.start -= 1;
        assert!(is_alive(&root, t));
        child.kill().unwrap();
        let _ = child.wait();
    }

    #[test]
    fn init_is_refused() {
        assert_eq!(signal(&Root::system(), &[Target { pid: 1, start: 0 }], 0).denied, 1);
    }
}
