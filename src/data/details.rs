//! One process in detail, for its Properties dialog: read once when the
//! dialog opens, not per tick.

use super::kill::Target;
use super::procs::{parse_cgroup, parse_cmdline, parse_stat_line};
use super::{Root, text};
use crate::lang::tr;
use std::path::PathBuf;

/// Resident memory split the way `/proc/<pid>/status` reports it, bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Memory {
    /// Private (anonymous) resident memory: what the table's Memory column shows, roughly.
    pub anon: u64,
    /// Resident pages of mapped files (libraries, the executable).
    pub file: u64,
    /// Resident shared memory (tmpfs, shm, GPU buffers mapped shared).
    pub shmem: u64,
    pub swap: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    pub target: Target,
    /// The executable's full path (`/proc/<pid>/exe`), when readable.
    pub exe: Option<PathBuf>,
    /// The executable was replaced or removed since the process started.
    pub exe_deleted: bool,
    pub cmdline: Vec<String>,
    pub uid: u32,
    /// Seconds since the Unix epoch.
    pub started: Option<u64>,
    /// User + system CPU time, seconds.
    pub cpu_secs: f64,
    pub threads: u32,
    pub nice: i32,
    pub state: char,
    pub memory: Memory,
    /// Open descriptors; `None` when not ours to look at.
    pub open_files: Option<usize>,
    pub cgroup: String,
    /// `KEY=value` lines; `None` when not ours to read.
    pub env: Option<Vec<String>>,
}

/// `kB` fields of `/proc/<pid>/status` as bytes.
fn status_kb(s: &str, key: &str) -> u64 {
    text::field_u64(s, key).unwrap_or(0) * 1024
}

pub fn parse_memory(status: &str) -> Memory {
    Memory {
        anon: status_kb(status, "RssAnon"),
        file: status_kb(status, "RssFile"),
        shmem: status_kb(status, "RssShmem"),
        swap: status_kb(status, "VmSwap"),
    }
}

/// `btime` of `/proc/stat`: when the machine booted, seconds since the epoch.
pub fn boot_time(root: &Root) -> Option<u64> {
    text::read(&root.proc("stat"))?.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()
}

pub fn parse_environ(raw: &[u8]) -> Vec<String> {
    raw.split(|b| *b == 0).filter(|v| !v.is_empty()).map(|v| String::from_utf8_lossy(v).into_owned()).collect()
}

/// Reads the process behind `t`, or `None` when it is gone or the pid now
/// belongs to another process. `clk_tck` is `sysconf(_SC_CLK_TCK)`.
pub fn read(root: &Root, t: Target, clk_tck: f64) -> Option<Details> {
    let dir = root.proc(&t.pid.to_string());
    let st = parse_stat_line(&text::read(&dir.join("stat"))?)?;
    if st.start != t.start {
        return None;
    }
    let link = std::fs::read_link(dir.join("exe")).ok();
    let exe_deleted = link.as_ref().is_some_and(|p| p.to_string_lossy().ends_with(" (deleted)"));
    let exe = link.map(|p| match p.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(s) => PathBuf::from(s),
        None => p,
    });
    let status = text::read(&dir.join("status")).unwrap_or_default();
    let uid =
        status.lines().find_map(|l| l.strip_prefix("Uid:")).and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(u32::MAX);
    let started = boot_time(root).map(|b| b + (st.start as f64 / clk_tck) as u64);
    Some(Details {
        target: t,
        exe,
        exe_deleted,
        cmdline: std::fs::read(dir.join("cmdline")).map(|b| parse_cmdline(&b)).unwrap_or_default(),
        uid,
        started,
        cpu_secs: st.cpu_ticks as f64 / clk_tck,
        threads: st.threads,
        nice: st.nice,
        state: st.state,
        memory: parse_memory(&status),
        open_files: std::fs::read_dir(dir.join("fd")).ok().map(|rd| rd.count()),
        cgroup: text::read(&dir.join("cgroup")).map(|s| parse_cgroup(&s)).unwrap_or_default(),
        env: std::fs::read(dir.join("environ")).ok().map(|b| parse_environ(&b)),
    })
}

/// What the `stat` state letter means, in words.
pub fn state_word(c: char) -> &'static str {
    match c {
        'R' => tr("Running"),
        'S' | 'I' => tr("Sleeping"),
        'D' => tr("Waiting for the disk"),
        'T' | 't' => tr("Suspended"),
        'Z' => tr("Ended (zombie)"),
        _ => tr("Unknown"),
    }
}

/// The last part of a cgroup path: the app's systemd scope or service,
/// e.g. `app-org.kde.konsole-1234.scope`.
pub fn scope(cgroup: &str) -> &str {
    cgroup.rsplit('/').next().unwrap_or(cgroup)
}

/// [`user_name`], looked up once per uid (the table asks every frame).
pub fn user_name_cached(uid: u32) -> std::sync::Arc<str> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    static NAMES: Mutex<Option<HashMap<u32, Arc<str>>>> = Mutex::new(None);
    let mut g = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(HashMap::new).entry(uid).or_insert_with(|| user_name(uid).into()).clone()
}

/// The account name for `uid` (`getpwuid_r`), or the number.
pub fn user_name(uid: u32) -> String {
    let mut buf = vec![0u8; 4096];
    // SAFETY: getpwuid_r fills `pw` with pointers into `buf`, which outlives their use here.
    unsafe {
        let mut pw: libc::passwd = std::mem::zeroed();
        let mut out: *mut libc::passwd = std::ptr::null_mut();
        if libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr().cast(), buf.len(), &mut out) == 0 && !out.is_null() && !pw.pw_name.is_null() {
            return std::ffi::CStr::from_ptr(pw.pw_name).to_string_lossy().into_owned();
        }
    }
    uid.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    #[test]
    fn reads_a_fixture_process() {
        let t = Tree::new("details");
        t.file("proc/stat", "cpu 0 0 0 0\nbtime 1700000000\n")
            .file("proc/42/stat", "42 (app) T 1 42 42 0 -1 0 10 0 0 0 250 50 0 0 30 10 7 0 1000 1000 250 0 0 0\n")
            .file(
                "proc/42/status",
                "Name:\tapp\nUid:\t1000\t1000\t1000\t1000\nRssAnon:\t   2048 kB\nRssFile:\t  1024 kB\nRssShmem:\t 0 kB\nVmSwap:\t 4 kB\n",
            )
            .file("proc/42/cmdline", "app\0--x\0")
            .file("proc/42/cgroup", "0::/user.slice/app.slice/app-a.scope\n")
            .file("proc/42/environ", "HOME=/home/u\0LANG=C\0");
        let d = read(&t.root(), Target { pid: 42, start: 1000 }, 100.0).unwrap();
        assert_eq!(d.uid, 1000);
        assert_eq!(d.started, Some(1700000000 + 10), "boot time + start ticks / CLK_TCK");
        assert_eq!(d.cpu_secs, 3.0);
        assert_eq!((d.threads, d.nice, d.state), (7, 10, 'T'));
        assert_eq!(d.memory, Memory { anon: 2048 * 1024, file: 1024 * 1024, shmem: 0, swap: 4096 });
        assert_eq!(d.cmdline, vec!["app", "--x"]);
        assert_eq!(scope(&d.cgroup), "app-a.scope");
        assert_eq!(d.env, Some(vec!["HOME=/home/u".to_string(), "LANG=C".to_string()]));
        assert_eq!(d.exe, None, "no exe link in a fixture");
        assert!(read(&t.root(), Target { pid: 42, start: 999 }, 100.0).is_none(), "a reused pid is another process");
        assert!(read(&t.root(), Target { pid: 43, start: 1000 }, 100.0).is_none());
    }

    #[test]
    fn reads_itself() {
        let me = std::process::id();
        let st = parse_stat_line(&std::fs::read_to_string(format!("/proc/{me}/stat")).unwrap()).unwrap();
        let d = read(&Root::system(), Target { pid: me, start: st.start }, 100.0).unwrap();
        assert!(d.exe.is_some_and(|p| p.is_absolute()));
        assert!(d.open_files.is_some_and(|n| n >= 3));
        assert!(d.env.is_some());
        assert_eq!(d.uid, crate::data::kill::my_uid());
        assert!(!user_name(d.uid).is_empty());
        assert_eq!(&*user_name_cached(d.uid), user_name(d.uid));
        assert_eq!(&*user_name_cached(0), "root");
    }

    #[test]
    fn words() {
        assert_eq!(state_word('T'), "Suspended");
        assert_eq!(scope("/a/b/app-x.scope"), "app-x.scope");
        assert_eq!(scope(""), "");
    }
}
