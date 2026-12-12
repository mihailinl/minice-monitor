//! Per-process CPU, memory, disk and GPU from `/proc/<pid>/`.
//!
//! Cheap per tick: `stat`, `statm`, `io`, and the fdinfo of the few file
//! descriptors already known to be DRM. Things that do not change (command
//! line, cgroup, owner) are read once per process. The list of a process's
//! descriptors is rescanned for DRM devices only every [`FD_RESCAN_TICKS`]
//! ticks, staggered by pid, so the cost is spread out.

use super::{Root, text};
use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;

pub const FD_RESCAN_TICKS: u64 = 8;
const PF_KTHREAD: u64 = 0x0020_0000;

/// The fields of `/proc/<pid>/stat` the monitor uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatLine {
    pub pid: u32,
    pub comm: String,
    pub state: char,
    pub ppid: u32,
    pub flags: u64,
    /// utime + stime, in clock ticks.
    pub cpu_ticks: u64,
    pub threads: u32,
    /// -20 (highest priority) … 19 (lowest).
    pub nice: i32,
    pub start: u64,
    pub rss_pages: u64,
}

pub fn parse_stat_line(s: &str) -> Option<StatLine> {
    let open = s.find('(')?;
    let close = s.rfind(')')?;
    let pid = s[..open].trim().parse().ok()?;
    let comm = s[open + 1..close].to_string();
    let f: Vec<&str> = s[close + 1..].split_whitespace().collect();
    let n = |i: usize| -> Option<u64> { f.get(i)?.parse().ok() };
    Some(StatLine {
        pid,
        comm,
        state: f.first()?.chars().next()?,
        ppid: n(1)? as u32,
        flags: n(6)?,
        cpu_ticks: n(11)? + n(12)?,
        threads: n(17)? as u32,
        nice: f.get(16)?.parse().ok()?,
        start: n(19)?,
        rss_pages: n(21)?,
    })
}

/// Resident memory in pages: (private, shared). Private is resident minus
/// shared; shared is file-backed plus shmem pages (statm's third field).
pub fn parse_statm(s: &str) -> Option<(u64, u64)> {
    let mut f = s.split_whitespace().skip(1);
    let resident: u64 = f.next()?.parse().ok()?;
    let shared: u64 = f.next()?.parse().ok()?;
    Some((resident.saturating_sub(shared), shared))
}

/// Bytes that came from and reached storage: (read, written).
pub fn parse_io(s: &str) -> Option<(u64, u64)> {
    Some((text::field_u64(s, "read_bytes")?, text::field_u64(s, "write_bytes")?))
}

/// `VmSwap` of `/proc/<pid>/status`, bytes.
pub fn parse_status_swap(s: &str) -> Option<u64> {
    text::field_u64(s, "VmSwap").map(|kb| kb * 1024)
}

/// One DRM client seen through a descriptor's fdinfo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrmClient {
    pub pdev: String,
    pub id: u64,
    /// Sum of all `drm-engine-*` busy time, ns.
    pub engine_ns: u64,
    /// Video memory the client holds, bytes (`drm-resident-vram`, or the
    /// older `drm-memory-vram`; Intel's `drm-resident-local0`).
    pub vram: u64,
}

/// A fdinfo size: "410348 KiB", "4 MiB", "0".
fn fdinfo_bytes(v: &str) -> Option<u64> {
    let mut f = v.split_whitespace();
    let n: u64 = f.next()?.parse().ok()?;
    let mul = match f.next() {
        Some("KiB") => 1 << 10,
        Some("MiB") => 1 << 20,
        Some("GiB") => 1 << 30,
        _ => 1,
    };
    Some(n * mul)
}

pub fn parse_drm_fdinfo(s: &str) -> Option<DrmClient> {
    if !s.contains("drm-driver:") {
        return None;
    }
    let id = text::field_u64(s, "drm-client-id")?;
    let pdev = s.lines().find_map(|l| l.strip_prefix("drm-pdev:")).map(|v| v.trim().to_string()).unwrap_or_default();
    let mut engine_ns = 0;
    let mut vram = None;
    for key in ["drm-resident-vram:", "drm-memory-vram:", "drm-resident-local0:"] {
        if let Some(v) = s.lines().find_map(|l| l.strip_prefix(key)).and_then(fdinfo_bytes) {
            vram = Some(v);
            break;
        }
    }
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("drm-engine-")
            && let Some((name, v)) = rest.split_once(':')
        {
            // `drm-engine-capacity-*` is a count of engines, not time.
            if !name.starts_with("capacity") {
                engine_ns += v.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
            }
        }
    }
    Some(DrmClient { pdev, id, engine_ns, vram: vram.unwrap_or(0) })
}

/// What does not change during a process's life (or rarely, and we do not care).
#[derive(Debug, Default)]
pub struct Fixed {
    pub cmdline: Vec<String>,
    /// File name of the executable (`/proc/<pid>/exe`), when readable.
    pub exe: Option<String>,
    /// cgroup v2 path, e.g. `/user.slice/.../app.slice/app-org.kde.konsole-1234.scope`.
    pub cgroup: String,
    pub uid: u32,
    /// Last component of the working directory, read when first seen.
    pub cwd: Option<String>,
}

pub fn parse_cgroup(s: &str) -> String {
    s.lines().find_map(|l| l.strip_prefix("0::")).unwrap_or("").trim().to_string()
}

/// Arguments of `/proc/<pid>/cmdline` (the first 32). Programs that rewrite
/// their title (Chromium, Electron) leave one string with spaces: split that.
pub fn parse_cmdline(raw: &[u8]) -> Vec<String> {
    let args: Vec<String> =
        raw.split(|b| *b == 0).filter(|a| !a.is_empty()).take(32).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    match args.as_slice() {
        [one] if one.contains(' ') => one.split_whitespace().take(32).map(String::from).collect(),
        _ => args,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Process {
    pub pid: u32,
    pub ppid: u32,
    pub comm: String,
    /// `stat` state letter: `R` running, `S` sleeping, `T` stopped (suspended), …
    pub state: char,
    pub start: u64,
    pub fixed: Arc<Fixed>,
    /// Share of the whole machine (all threads), 0–1.
    pub cpu: f32,
    /// Private resident bytes.
    pub mem: u64,
    /// Read plus written, bytes per second.
    pub disk_bps: f32,
    pub read_bps: f32,
    pub write_bps: f32,
    /// Share of one GPU's engine time, 0–1.
    pub gpu: f32,
    pub threads: u32,
    pub nice: i32,
    /// utime + stime, in clock ticks.
    pub cpu_ticks: u64,
    /// Resident shared bytes: mapped files and shared memory.
    pub shared: u64,
    /// Swapped-out bytes (`VmSwap`). Read only while someone looks at it
    /// ([`Table::want_swap`]); 0 otherwise.
    pub swap: u64,
    /// Video memory, bytes (DRM fdinfo), on full reads only.
    pub vram: u64,
}

/// What the table keeps per process between ticks. The `/proc` files read
/// every tick stay open and are re-read from offset 0, which costs one
/// syscall instead of three; a read fails once the process is gone, so a
/// reused pid can never be mistaken for the old process.
struct Entry {
    start: u64,
    kthread: bool,
    stat: Option<File>,
    statm: Option<File>,
    io: Option<File>,
    /// Opened the first time swap is wanted.
    status: Option<File>,
    cpu_ticks: u64,
    io_bytes: Option<(u64, u64)>,
    gpu_ns: Option<u64>,
    vram: u64,
    swap: u64,
    fixed: Arc<Fixed>,
    drm_fds: Vec<u32>,
    /// Tick of the next descriptor rescan for DRM devices.
    next_fd_scan: u64,
    age: u64,
}

/// How much of each process to read. `Light` is for views that show only
/// CPU and memory: it skips disk counters and GPU descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    Light,
    Full,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub processes: u32,
    pub threads: u32,
}

/// Keeps the previous sample of every process to turn counters into rates.
pub struct Table {
    root: Root,
    entries: HashMap<u32, Entry>,
    tick: u64,
    page: u64,
    clk_tck: f64,
    buf: Vec<u8>,
    sbuf: String,
    /// Read each process's swap (`/proc/<pid>/status`, the costliest file):
    /// only while the Swap column is on screen.
    pub want_swap: bool,
}

/// Swap moves slowly: each process's status is read every this many ticks
/// (staggered by pid).
pub const SWAP_EVERY: u64 = 3;

/// Kernel threads are not shown; their stat is re-checked this rarely, just to
/// notice a pid that was freed and reused by a user process.
const KTHREAD_RECHECK_TICKS: u64 = 16;

fn open(path: &Path) -> Option<File> {
    File::open(path).ok()
}

/// Reads an open `/proc` file from the start into `buf` (as text).
fn reread<'a>(f: &File, buf: &'a mut Vec<u8>) -> Option<&'a str> {
    buf.clear();
    let mut off = 0u64;
    loop {
        if buf.capacity() - buf.len() < 512 {
            buf.reserve(4096);
        }
        let len = buf.len();
        let spare = buf.capacity() - len;
        buf.resize(len + spare, 0);
        match f.read_at(&mut buf[len..], off) {
            Ok(0) => {
                buf.truncate(len);
                break;
            }
            Ok(n) => {
                buf.truncate(len + n);
                off += n as u64;
                // /proc single-record files return everything in one read when
                // the buffer is large enough; skip the extra read for EOF.
                if n < spare {
                    break;
                }
            }
            Err(_) => {
                buf.truncate(len);
                return None;
            }
        }
    }
    std::str::from_utf8(buf).ok()
}

impl Table {
    pub fn new(root: Root) -> Self {
        // SAFETY: sysconf has no preconditions.
        let (page, clk) = unsafe { (libc::sysconf(libc::_SC_PAGESIZE), libc::sysconf(libc::_SC_CLK_TCK)) };
        raise_fd_limit();
        Table {
            root,
            entries: HashMap::new(),
            tick: 0,
            page: if page > 0 { page as u64 } else { 4096 },
            clk_tck: if clk > 0 { clk as f64 } else { 100.0 },
            buf: Vec::with_capacity(4096),
            sbuf: String::new(),
            want_swap: false,
        }
    }

    /// One sample. `elapsed` is the wall time since the previous one;
    /// `threads_total` the logical CPU count (to scale CPU to the machine).
    pub fn sample(&mut self, elapsed: f64, threads_total: usize, detail: Detail) -> (Vec<Process>, Counts) {
        self.tick += 1;
        let first = self.entries.is_empty();
        let mut out = Vec::with_capacity(self.entries.len().max(256));
        let mut counts = Counts::default();
        let Ok(rd) = std::fs::read_dir(&self.root.proc_dir) else { return (out, counts) };
        let mut old = std::mem::take(&mut self.entries);
        let mut next: HashMap<u32, Entry> = HashMap::with_capacity(old.len().max(256));
        let cpu_scale = 1.0 / (elapsed.max(1e-3) * self.clk_tck * threads_total.max(1) as f64);
        let per_sec = 1.0 / elapsed.max(1e-3);
        for e in rd.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let mut prev = old.remove(&pid);
            if let Some(p) = &prev
                && p.kthread
                && !(pid as u64 + self.tick).is_multiple_of(KTHREAD_RECHECK_TICKS)
            {
                next.insert(pid, prev.take().unwrap());
                continue;
            }
            // Re-read the open stat; on failure the old process is gone.
            let mut st = None;
            if let Some(p) = &prev {
                st = p.stat.as_ref().and_then(|f| reread(f, &mut self.buf)).and_then(parse_stat_line);
                if st.is_none() {
                    prev = None;
                }
            }
            let dir = self.root.proc_dir.join(pid.to_string());
            let mut stat_file = match &prev {
                Some(_) => None,
                None => {
                    let f = open(&dir.join("stat"));
                    st = f.as_ref().and_then(|f| reread(f, &mut self.buf)).and_then(parse_stat_line);
                    f
                }
            };
            let Some(st) = st else { continue };
            let kthread = st.flags & PF_KTHREAD != 0;
            if prev.as_ref().is_some_and(|p| p.start != st.start) {
                stat_file = prev.take().and_then(|p| p.stat);
            }
            if kthread {
                let stat = prev.and_then(|p| p.stat).or(stat_file);
                next.insert(pid, Entry::kernel(st.start, stat));
                continue;
            }
            if st.state == 'Z' {
                continue;
            }
            counts.processes += 1;
            counts.threads += st.threads;
            let mut entry = match prev {
                Some(p) => p,
                None => Entry {
                    start: st.start,
                    kthread: false,
                    stat: stat_file,
                    statm: open(&dir.join("statm")),
                    io: open(&dir.join("io")),
                    status: None,
                    cpu_ticks: st.cpu_ticks,
                    io_bytes: None,
                    gpu_ns: None,
                    vram: 0,
                    swap: 0,
                    fixed: Arc::new(read_fixed(&dir, &mut self.sbuf)),
                    drm_fds: Vec::new(),
                    next_fd_scan: self.tick,
                    age: 0,
                },
            };
            let fresh = entry.age == 0;
            let (private, shared) =
                entry.statm.as_ref().and_then(|f| reread(f, &mut self.buf)).and_then(parse_statm).unwrap_or((st.rss_pages, 0));
            let (mem, shared) = (private * self.page, shared * self.page);
            if self.want_swap && (fresh || (pid as u64 + self.tick).is_multiple_of(SWAP_EVERY) || entry.status.is_none()) {
                if entry.status.is_none() {
                    entry.status = open(&dir.join("status"));
                }
                entry.swap = entry.status.as_ref().and_then(|f| reread(f, &mut self.buf)).and_then(parse_status_swap).unwrap_or(0);
            } else if !self.want_swap {
                entry.status = None;
                entry.swap = 0;
            }
            let full = detail == Detail::Full;
            let io = if full { entry.io.as_ref().and_then(|f| reread(f, &mut self.buf)).and_then(parse_io) } else { None };
            if full && entry.io.is_some() && io.is_none() {
                entry.io = None; // not ours to read; do not retry every tick
            }
            if full && self.tick >= entry.next_fd_scan {
                entry.drm_fds = scan_drm_fds(&dir);
                // Apps open the GPU at start-up: look again soon, then rarely.
                let wait = match entry.age {
                    0 => 2,
                    1..=9 => 10,
                    _ => FD_RESCAN_TICKS * 8,
                } + (pid as u64 % FD_RESCAN_TICKS);
                entry.next_fd_scan = self.tick + wait;
            }
            let (gpu_ns, vram) = if full { read_gpu(&dir, &entry.drm_fds, &mut self.buf) } else { (None, entry.vram) };
            let cpu = if !fresh {
                st.cpu_ticks.saturating_sub(entry.cpu_ticks) as f64 * cpu_scale
            } else if first {
                0.0
            } else {
                // Born since the last tick: all its time is within this interval.
                (st.cpu_ticks as f64 * cpu_scale).min(1.0)
            };
            let rate = |now: Option<u64>, before: Option<u64>| match (now, before) {
                (Some(n), Some(b)) if !fresh => n.saturating_sub(b) as f64 * per_sec,
                _ => 0.0,
            };
            let read_bps = rate(io.map(|i| i.0), entry.io_bytes.map(|i| i.0)) as f32;
            let write_bps = rate(io.map(|i| i.1), entry.io_bytes.map(|i| i.1)) as f32;
            let gpu = (rate(gpu_ns, entry.gpu_ns) / 1e9).min(1.0) as f32;
            entry.cpu_ticks = st.cpu_ticks;
            entry.io_bytes = io;
            entry.gpu_ns = gpu_ns;
            entry.vram = vram;
            entry.age += 1;
            out.push(Process {
                pid,
                ppid: st.ppid,
                comm: st.comm,
                state: st.state,
                start: st.start,
                fixed: entry.fixed.clone(),
                cpu: (cpu as f32).clamp(0.0, 1.0),
                mem,
                disk_bps: read_bps + write_bps,
                read_bps,
                write_bps,
                gpu,
                threads: st.threads,
                nice: st.nice,
                cpu_ticks: st.cpu_ticks,
                shared,
                swap: entry.swap,
                vram,
            });
            next.insert(pid, entry);
        }
        self.entries = next;
        (out, counts)
    }
}

impl Entry {
    fn kernel(start: u64, stat: Option<File>) -> Entry {
        Entry {
            start,
            kthread: true,
            stat,
            statm: None,
            io: None,
            status: None,
            cpu_ticks: 0,
            io_bytes: None,
            gpu_ns: None,
            vram: 0,
            swap: 0,
            fixed: Arc::default(),
            drm_fds: Vec::new(),
            next_fd_scan: u64::MAX,
            age: 0,
        }
    }
}

/// Up to three files stay open per process; lift the soft limit to the hard one.
fn raise_fd_limit() {
    // SAFETY: getrlimit/setrlimit write into and read from a local struct.
    unsafe {
        let mut r: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) == 0 && r.rlim_cur < r.rlim_max {
            r.rlim_cur = r.rlim_max.min(65536);
            libc::setrlimit(libc::RLIMIT_NOFILE, &r);
        }
    }
}

/// GPU engine time (ns) and video memory (bytes) of the process's DRM
/// clients, each client counted once however many descriptors share it.
fn read_gpu(dir: &Path, fds: &[u32], buf: &mut Vec<u8>) -> (Option<u64>, u64) {
    if fds.is_empty() {
        return (None, 0);
    }
    let mut clients: Vec<DrmClient> = Vec::new();
    for fd in fds {
        let Some(f) = open(&dir.join(format!("fdinfo/{fd}"))) else { continue };
        if let Some(c) = reread(&f, buf).and_then(parse_drm_fdinfo)
            && !clients.iter().any(|o| o.id == c.id && o.pdev == c.pdev)
        {
            clients.push(c);
        }
    }
    if clients.is_empty() {
        return (None, 0);
    }
    (Some(clients.iter().map(|c| c.engine_ns).sum()), clients.iter().map(|c| c.vram).sum())
}

fn read_fixed(dir: &Path, buf: &mut String) -> Fixed {
    let cmdline = std::fs::read(dir.join("cmdline")).map(|b| parse_cmdline(&b)).unwrap_or_default();
    let exe = std::fs::read_link(dir.join("exe"))
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().trim_end_matches(" (deleted)").to_string()));
    let cgroup = if text::read_into(&dir.join("cgroup"), buf) { parse_cgroup(buf) } else { String::new() };
    let uid = std::fs::metadata(dir).map(|m| m.uid()).unwrap_or(u32::MAX);
    let cwd = std::fs::read_link(dir.join("cwd")).ok().and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()));
    Fixed { cmdline, exe, cgroup, uid, cwd }
}

/// Descriptors that point at a DRM device node.
fn scan_drm_fds(dir: &std::path::Path) -> Vec<u32> {
    let Ok(rd) = std::fs::read_dir(dir.join("fd")) else { return Vec::new() };
    rd.flatten()
        .filter(|e| std::fs::read_link(e.path()).is_ok_and(|t| t.starts_with("/dev/dri/")))
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    fn stat(pid: u32, comm: &str, ppid: u32, flags: u64, ticks: u64, start: u64) -> String {
        format!("{pid} ({comm}) S {ppid} {pid} {pid} 0 -1 {flags} 10 0 0 0 {ticks} 0 0 0 20 0 3 0 {start} 1000 250 0 0 0\n")
    }

    #[test]
    fn stat_line_with_tricky_comm() {
        let s = stat(42, "Web (Content) 2", 1, 0, 120, 9999);
        let l = parse_stat_line(&s).unwrap();
        assert_eq!(l.comm, "Web (Content) 2");
        assert_eq!((l.pid, l.ppid, l.cpu_ticks, l.threads, l.start, l.rss_pages), (42, 1, 120, 3, 9999, 250));
        assert_eq!((l.state, l.nice), ('S', 0));
        let reniced = s.replace(" 20 0 3 0 ", " 39 19 3 0 ");
        assert_eq!(parse_stat_line(&reniced).unwrap().nice, 19);
        assert_eq!(parse_stat_line("garbage"), None);
    }

    #[test]
    fn statm_io_cgroup_cmdline() {
        assert_eq!(parse_statm("5000 1200 300 10 0 900 0\n"), Some((900, 300)));
        assert_eq!(parse_io("rchar: 9\nwchar: 9\nread_bytes: 4096\nwrite_bytes: 8192\ncancelled_write_bytes: 0\n"), Some((4096, 8192)));
        assert_eq!(parse_status_swap("Name:\tx\nVmRSS:\t 100 kB\nVmSwap:\t    2048 kB\n"), Some(2 << 20));
        assert_eq!(parse_status_swap("Name:\tkthreadd\n"), None, "kernel threads have no VmSwap");
        assert_eq!(parse_cgroup("0::/user.slice/app.slice/app-x.scope\n"), "/user.slice/app.slice/app-x.scope");
        assert_eq!(parse_cmdline(b"/usr/bin/cargo\0build\0--release\0"), vec!["/usr/bin/cargo", "build", "--release"]);
        // A rewritten title is one string padded with NULs.
        assert_eq!(
            parse_cmdline(b"/opt/brave/brave --type=renderer --lang=en\0\0\0"),
            vec!["/opt/brave/brave", "--type=renderer", "--lang=en"]
        );
        assert_eq!(parse_cmdline(b"/opt/My App/app\0--x\0"), vec!["/opt/My App/app", "--x"], "a path with a space stays whole");
    }

    #[test]
    fn drm_fdinfo_sums_engines_skips_capacity() {
        let s = "pos:\t0\nflags:\t02100002\ndrm-driver:\tamdgpu\ndrm-client-id:\t7904\ndrm-pdev:\t0000:03:00.0\n\
drm-resident-vram:\t2 MiB\ndrm-memory-vram:\t9 KiB\ndrm-engine-gfx:\t1000 ns\ndrm-engine-compute:\t500 ns\ndrm-engine-capacity-gfx:\t2\n";
        let c = parse_drm_fdinfo(s).unwrap();
        assert_eq!(c, DrmClient { pdev: "0000:03:00.0".into(), id: 7904, engine_ns: 1500, vram: 2 << 20 }, "resident-vram first");
        let old = "drm-driver:\tamdgpu\ndrm-client-id:\t1\ndrm-memory-vram:\t410348 KiB\n";
        assert_eq!(parse_drm_fdinfo(old).unwrap().vram, 410348 << 10, "older kernels: memory-vram");
        let intel = "drm-driver:\txe\ndrm-client-id:\t1\ndrm-resident-local0:\t0\n";
        assert_eq!(parse_drm_fdinfo(intel).unwrap().vram, 0);
        assert_eq!(parse_drm_fdinfo("pos:\t0\nflags:\t0\n"), None);
    }

    #[test]
    fn table_turns_counters_into_rates() {
        let t = Tree::new("procs");
        t.file("proc/10/stat", &stat(10, "app", 1, 0, 100, 500))
            .file("proc/10/statm", "100 50 10 0 0 0 0\n")
            .file("proc/10/io", "read_bytes: 0\nwrite_bytes: 0\n")
            .file("proc/10/cgroup", "0::/user.slice/app.slice/app-a.scope\n")
            .file("proc/10/cmdline", "app\0--x\0")
            .file("proc/2/stat", &stat(2, "kthreadd", 0, PF_KTHREAD, 0, 1))
            .file("proc/self/stat", "ignored")
            .file("proc/stat", "cpu 0 0 0 0\n");
        let mut table = Table::new(t.root());
        let (p, c) = table.sample(1.0, 4, Detail::Full);
        assert_eq!(c, Counts { processes: 1, threads: 3 }, "kernel threads are not counted");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].cpu, 0.0, "no rate on the first sample");
        assert_eq!(p[0].mem, 40 * table.page);
        assert_eq!(p[0].fixed.cmdline, vec!["app", "--x"]);

        // One second later: 2 cores' worth of ticks on a 4-thread machine = 50 %.
        let ticks = 100 + 2 * table.clk_tck as u64;
        t.file("proc/10/stat", &stat(10, "app", 1, 0, ticks, 500)).file("proc/10/io", "read_bytes: 1000\nwrite_bytes: 1000\n");
        let (p, _) = table.sample(1.0, 4, Detail::Full);
        assert!((p[0].cpu - 0.5).abs() < 1e-4, "cpu {}", p[0].cpu);
        assert_eq!(p[0].disk_bps, 2000.0);
        assert_eq!((p[0].read_bps, p[0].write_bps), (1000.0, 1000.0));
        assert_eq!((p[0].threads, p[0].cpu_ticks, p[0].shared), (3, ticks, 10 * table.page));
        // A light tick skips disk counters; the next full tick has no rate yet.
        let (p, _) = table.sample(1.0, 4, Detail::Light);
        assert_eq!(p[0].disk_bps, 0.0);
        let (p, _) = table.sample(1.0, 4, Detail::Full);
        assert_eq!(p[0].disk_bps, 0.0);

        // Same pid, new process (different start time): no bogus delta.
        t.file("proc/10/stat", &stat(10, "other", 1, 0, 1, 777));
        let (p, _) = table.sample(1.0, 4, Detail::Full);
        assert_eq!(p[0].comm, "other");
        assert!(p[0].cpu < 0.01);
        assert_eq!(p[0].disk_bps, 0.0);
    }

    #[test]
    fn swap_is_read_only_while_wanted() {
        let t = Tree::new("procs-swap");
        t.file("proc/10/stat", &stat(10, "app", 1, 0, 100, 500))
            .file("proc/10/statm", "100 50 10 0 0 0 0\n")
            .file("proc/10/status", "Name:\tapp\nVmSwap:\t  4096 kB\n");
        let mut table = Table::new(t.root());
        let (p, _) = table.sample(1.0, 4, Detail::Full);
        assert_eq!(p[0].swap, 0, "the Swap column is off: status is not read");
        table.want_swap = true;
        let (p, _) = table.sample(1.0, 4, Detail::Full);
        assert_eq!(p[0].swap, 4 << 20, "read at once when it is switched on");
        // Later reads are staggered, but a change shows within SWAP_EVERY ticks.
        t.file("proc/10/status", "Name:\tapp\nVmSwap:\t  8 kB\n");
        let seen: Vec<u64> = (0..SWAP_EVERY).map(|_| table.sample(1.0, 4, Detail::Full).0[0].swap).collect();
        assert!(seen.contains(&8192), "{seen:?}");
        table.want_swap = false;
        assert_eq!(table.sample(1.0, 4, Detail::Full).0[0].swap, 0);
    }
}
