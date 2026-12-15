//! Ending an app: a signal to each of its processes.
//!
//! Each process is addressed by pid *and* start time, through a pidfd: the
//! pidfd is opened first, then the start time is checked, so a pid that was
//! reused by an unrelated process after the sample is never signalled.

use super::procs::{Process, parse_stat_line};
use super::{Root, text};
use crate::lang::tr;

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

/// The processes `me` may signal: its own, or all of them for root. Others'
/// processes would only answer "not permitted", so End task leaves them out
/// (and is not offered for an app that has none of ours).
pub fn own_targets<'a>(procs: impl IntoIterator<Item = &'a Process>, me: u32) -> Vec<Target> {
    procs.into_iter().filter(|p| me == 0 || p.fixed.uid == me).map(|p| Target { pid: p.pid, start: p.start }).collect()
}

/// The real user id of this process.
pub fn my_uid() -> u32 {
    // SAFETY: getuid has no preconditions.
    unsafe { libc::getuid() }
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

/// Suspended (stopped) right now: every target that is still alive is in state `T`.
pub fn suspended(root: &Root, targets: &[Target]) -> bool {
    let mut any = false;
    for &t in targets {
        match start_of(root, t.pid) {
            Some((start, state)) if start == t.start && state != 'Z' && state != 'X' => {
                if state != 'T' && state != 't' {
                    return false;
                }
                any = true;
            }
            _ => {}
        }
    }
    any
}

/// The compositor, display server and shell: suspending one of these
/// freezes the whole desktop, and nobody could click Resume.
const FREEZES_DESKTOP: &[&str] = &[
    "kwin_wayland",
    "kwin_wayland_wr",
    "kwin_x11",
    "plasmashell",
    "gnome-shell",
    "mutter",
    "Xwayland",
    "Xorg",
    "sway",
    "Hyprland",
    "niri",
    "labwc",
    "weston",
    "cosmic-comp",
    "river",
];

/// Why this process must not be suspended, in a word for the menu: it is
/// this window ("This window"), or the desktop would freeze ("Desktop").
pub fn must_keep_running(p: &Process, me: u32) -> Option<&'static str> {
    if p.pid == me {
        Some(tr("This window"))
    } else if FREEZES_DESKTOP.contains(&p.comm.as_str()) {
        Some(tr("Desktop"))
    } else {
        None
    }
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
    fn only_own_processes_are_targets() {
        use crate::data::procs::Fixed;
        use std::sync::Arc;
        let p = |pid: u32, uid: u32| Process {
            pid,
            ppid: 1,
            comm: "x".into(),
            state: 'S',
            start: 7,
            fixed: Arc::new(Fixed { uid, ..Default::default() }),
            cpu: 0.0,
            mem: 0,
            disk_bps: 0.0,
            gpu: 0.0,
            ..Default::default()
        };
        let procs = [p(10, 1000), p(11, 0), p(12, 1000)];
        assert_eq!(own_targets(&procs, 1000), vec![Target { pid: 10, start: 7 }, Target { pid: 12, start: 7 }]);
        assert!(own_targets(&procs[1..2], 1000).is_empty());
        assert_eq!(own_targets(&procs, 0).len(), 3, "root may end anything");
    }

    #[test]
    fn stop_and_continue_our_own_sleep() {
        let root = Root::system();
        let mut child = Command::new("sleep").arg("1000").spawn().unwrap();
        let t = target(&child);
        assert!(!suspended(&root, &[t]));
        assert_eq!(signal(&root, &[t], libc::SIGSTOP).sent, 1);
        let until = Instant::now() + Duration::from_secs(5);
        while !suspended(&root, &[t]) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(suspended(&root, &[t]));
        assert_eq!(signal(&root, &[t], libc::SIGCONT).sent, 1);
        let until = Instant::now() + Duration::from_secs(5);
        while suspended(&root, &[t]) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!suspended(&root, &[t]));
        assert!(!suspended(&root, &[]), "nothing alive is not suspended");
        child.kill().unwrap();
        let _ = child.wait();
    }

    #[test]
    fn compositor_and_self_are_not_suspended() {
        use crate::data::procs::Fixed;
        let p = |pid: u32, comm: &str| Process {
            pid,
            ppid: 1,
            comm: comm.into(),
            state: 'S',
            start: 1,
            fixed: std::sync::Arc::new(Fixed::default()),
            cpu: 0.0,
            mem: 0,
            disk_bps: 0.0,
            gpu: 0.0,
            ..Default::default()
        };
        assert_eq!(must_keep_running(&p(5, "kwin_wayland"), 99), Some("Desktop"));
        assert_eq!(must_keep_running(&p(99, "minice-monitor"), 99), Some("This window"));
        assert_eq!(must_keep_running(&p(5, "steam"), 99), None);
    }

    #[test]
    fn init_is_refused() {
        assert_eq!(signal(&Root::system(), &[Target { pid: 1, start: 0 }], 0).denied, 1);
    }
}
