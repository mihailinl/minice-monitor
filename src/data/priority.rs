//! CPU priority (nice) of processes.
//!
//! Without root a user may always lower a process's priority (raise its
//! nice), but raising it again needs `CAP_SYS_NICE` or an `RLIMIT_NICE`
//! that allows it (systemd's default is 0: never). So the menu offers the
//! levels that will work and greys out the rest.
//!
//! Linux keeps a nice value per thread: `setpriority(PRIO_PROCESS, pid)`
//! changes only the main thread, so every thread in `/proc/<pid>/task` is set.

use super::kill::{Report, Target};
use super::procs::parse_stat_line;
use super::{Root, text};
use crate::lang::trk;

/// The menu's levels, highest priority first: (label, nice).
pub const LEVELS: [(&str, i32); 6] = [
    (trk!("High"), -10),
    (trk!("Above normal"), -5),
    (trk!("Normal"), 0),
    (trk!("Below normal"), 5),
    (trk!("Low"), 10),
    (trk!("Very low"), 19),
];

/// The level a nice value belongs to (index into [`LEVELS`]): the nearest
/// one, so a session that runs everything at -4 reads "Above normal".
pub fn level_of(nice: i32) -> usize {
    match nice {
        ..=-8 => 0,
        -7..=-3 => 1,
        -2..=2 => 2,
        3..=7 => 3,
        8..=14 => 4,
        _ => 5,
    }
}

/// The lowest nice this process may set without help: anything for root,
/// else what `RLIMIT_NICE` allows (`20 - limit`, so 20 = only raising).
pub fn floor() -> i32 {
    // SAFETY: getuid/getrlimit have no preconditions; getrlimit writes a local struct.
    unsafe {
        if libc::geteuid() == 0 {
            return -20;
        }
        let mut r: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NICE, &mut r) != 0 {
            return 20;
        }
        floor_from_rlimit(r.rlim_cur)
    }
}

pub fn floor_from_rlimit(cur: libc::rlim_t) -> i32 {
    20 - cur.min(40) as i32
}

/// Can processes whose highest nice now is `current` all be set to `nice`?
pub fn allowed(nice: i32, current: i32, floor: i32) -> bool {
    nice >= current || nice >= floor
}

/// The nice of the main thread, if the target is still the same process.
pub fn nice_of(root: &Root, t: Target) -> Option<i32> {
    let st = parse_stat_line(&text::read(&root.proc(&format!("{}/stat", t.pid)))?)?;
    (st.start == t.start).then_some(st.nice)
}

/// Sets `nice` on every thread of every target that is still the same process.
pub fn set(root: &Root, targets: &[Target], nice: i32) -> Report {
    let mut r = Report::default();
    for &t in targets {
        if t.pid <= 1 || nice_of(root, t).is_none() {
            r.gone += 1;
            continue;
        }
        let tids: Vec<u32> = std::fs::read_dir(root.proc(&format!("{}/task", t.pid)))
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect())
            .unwrap_or_else(|_| vec![t.pid]);
        let mut denied = false;
        for tid in tids {
            // SAFETY: plain syscall with integer arguments.
            let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, nice) };
            if rc != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
                denied = true;
            }
        }
        if denied { r.denied += 1 } else { r.sent += 1 }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_works_without_root() {
        let floor = floor_from_rlimit(0);
        assert_eq!(floor, 20);
        assert!(allowed(19, 0, floor), "lowering the priority always works");
        assert!(allowed(0, 0, floor), "the current level");
        assert!(!allowed(0, 10, floor), "back up from 10 needs root");
        assert!(!allowed(-5, 0, floor));
        assert!(allowed(-5, 0, floor_from_rlimit(25)), "RLIMIT_NICE 25 allows nice -5");
        assert_eq!(floor_from_rlimit(libc::RLIM_INFINITY), -20);
        assert_eq!(LEVELS[level_of(-4)].0, "Above normal");
        assert_eq!(LEVELS[level_of(0)].0, "Normal");
        assert_eq!(LEVELS[level_of(19)].0, "Very low");
        assert_eq!(LEVELS[level_of(-20)].0, "High");
        assert!(LEVELS.iter().enumerate().all(|(i, (_, n))| level_of(*n) == i), "each level maps to itself");
    }

    /// Only on a `sleep` this test starts itself.
    #[test]
    fn renices_every_thread_of_own_child() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let start = parse_stat_line(&std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap()).unwrap().start;
        let root = Root::system();
        let t = Target { pid, start };
        let before = nice_of(&root, t).unwrap();
        let r = set(&root, &[t], (before + 3).min(19));
        assert_eq!(r.sent, 1);
        assert_eq!(nice_of(&root, t), Some((before + 3).min(19)));
        assert_eq!(set(&root, &[Target { pid, start: start + 1 }], 19).gone, 1, "a different start time is another process");
        child.kill().unwrap();
        let _ = child.wait();
    }
}
