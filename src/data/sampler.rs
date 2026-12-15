//! One sample of the whole system per tick, taken on a worker thread.

use super::apps::{self, App};
use super::cpu::{self, Group};
use super::desktop::Index;
use super::fans::{self, Fan};
use super::gpu::{self, Card, Reading};
use super::mem::{self, Memory, Zram};
use super::net::{self, Counters, Kind, Today};
use super::procs::{Counts, Detail, Table};
use super::{Root, text};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CpuSnap {
    pub model: Arc<str>,
    pub total: f32,
    /// Load of each logical CPU by index, 0–1.
    pub threads: Vec<f32>,
    pub groups: Arc<Vec<Group>>,
    pub clock_ghz: Option<f32>,
    pub temp_c: Option<f32>,
}

impl CpuSnap {
    pub fn group_avg(&self, g: &Group) -> f32 {
        let (sum, n) = g.threads().fold((0.0, 0), |(s, n), t| (s + self.threads.get(t).copied().unwrap_or(0.0), n + 1));
        if n == 0 { 0.0 } else { sum / n as f32 }
    }
}

#[derive(Debug, Clone)]
pub struct GpuSnap {
    pub name: Arc<str>,
    pub reading: Reading,
    /// Its hwmon directory's name: the card's fan in `Snapshot::fans` has the same `hwmon`.
    pub hwmon: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NetSnap {
    pub kind: Option<Kind>,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub today: Counters,
}

/// Disk throughput: all physical disks, and each one.
#[derive(Debug, Clone, Default)]
pub struct DiskSnap {
    pub read_bps: f64,
    pub write_bps: f64,
    pub disks: Vec<super::disk::DiskRate>,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub seq: u64,
    pub cpu: CpuSnap,
    pub mem: Memory,
    /// "32 GB DDR5"
    pub ram_label: Arc<str>,
    pub zram: Option<Zram>,
    pub gpu: Option<GpuSnap>,
    /// Fans and pumps that report (board chip first, graphics cards last), empty headers marked.
    pub fans: Vec<Fan>,
    pub net: NetSnap,
    pub disk: DiskSnap,
    /// Process and thread counts, when processes were sampled this tick.
    pub counts: Option<Counts>,
    pub load: [f32; 3],
    pub uptime_s: u64,
    /// Apps, only when processes were sampled this tick.
    pub apps: Option<Arc<Vec<App>>>,
    /// The monitor's own CPU use (all its threads), share of one core.
    pub self_cpu: f32,
}

pub struct Sampler {
    root: Root,
    seq: u64,
    last: Option<Instant>,
    prev_stat: Option<cpu::Stat>,
    model: Arc<str>,
    groups: Arc<Vec<Group>>,
    cpus: Vec<usize>,
    temp: Option<PathBuf>,
    cards: Vec<Card>,
    fan_sensors: Vec<fans::Sensor>,
    /// Where fans are read: the system, or `MINICE_MONITOR_FANS_ROOT` (a fixture tree with `sys/class/hwmon`, for
    /// screenshots of states a real machine should not be put in, such as a stopped pump).
    fan_root: Root,
    /// The last fan readings (read every second only while Overview is in front).
    fans: Vec<Fan>,
    /// Board fans seen turning (`fans::mark_empty`).
    fans_seen: std::collections::HashSet<Arc<str>>,
    ram_label: Option<Arc<str>>,
    ram_kind: Option<&'static str>,
    prev_net: Option<Counters>,
    prev_disk: Option<Vec<super::disk::DiskCounters>>,
    today: Option<Today>,
    today_file: Option<PathBuf>,
    table: Table,
    pub index: Arc<Index>,
    self_prev: Option<u64>,
    clk_tck: f64,
    last_table: Option<Instant>,
    icon_theme: Option<String>,
    icon_dirs: Vec<PathBuf>,
    icons: HashMap<String, Option<Arc<Path>>>,
    /// Read swap per process (the Swap column is on), set before each tick.
    pub want_swap: bool,
}

/// What the visible view needs, as [`Demand`] in a u8; the UI sets it.
pub static DEMAND: AtomicU8 = AtomicU8::new(1);

/// The Swap column is shown: read each process's swap on full table reads.
pub static WANT_SWAP: AtomicBool = AtomicBool::new(false);

/// True while the window is in the background (not focused): the process
/// table is then read half as often, and the UI takes snapshots in pairs.
pub static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// What the visible view needs from the process table, set by the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Demand {
    /// No process list on screen.
    None,
    /// Only the top processes by CPU and memory: every second tick, light reads.
    Top,
    /// The full table: every tick, disk and GPU too.
    All,
}

impl Demand {
    pub fn to_u8(self) -> u8 {
        self as u8
    }
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Demand::Top,
            2 => Demand::All,
            _ => Demand::None,
        }
    }
}

impl Sampler {
    pub fn new(root: Root, index: Arc<Index>, today_file: Option<PathBuf>) -> Self {
        let stat = cpu::parse_stat(&text::read(&root.proc("stat")).unwrap_or_default());
        let cpus: Vec<usize> = stat.threads.iter().map(|(i, _)| *i).collect();
        let groups = Arc::new(cpu::read_groups(&root, &cpus));
        let cards = gpu::find_cards(&root, &["/usr/share/hwdata/pci.ids".into(), "/usr/share/misc/pci.ids".into()]);
        // SAFETY: sysconf has no preconditions.
        let clk = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let fan_root = match std::env::var_os("MINICE_MONITOR_FANS_ROOT") {
            Some(d) => Root { proc_dir: root.proc_dir.clone(), sys_dir: PathBuf::from(d).join("sys") },
            None => root.clone(),
        };
        Sampler {
            model: cpu::read_model(&root).into(),
            temp: cpu::find_temp_sensor(&root),
            ram_kind: mem::read_ram_kind(&root),
            table: Table::new(root.clone()),
            root,
            seq: 0,
            last: None,
            prev_stat: Some(stat),
            groups,
            cpus,
            cards,
            fan_sensors: Vec::new(),
            fan_root,
            fans: Vec::new(),
            fans_seen: Default::default(),
            ram_label: None,
            prev_net: None,
            prev_disk: None,
            today: None,
            today_file,
            index,
            self_prev: None,
            last_table: None,
            icon_theme: std::env::var_os("HOME")
                .and_then(|h| text::read(&PathBuf::from(h).join(".config/kdeglobals")))
                .and_then(|k| super::desktop::kde_icon_theme(&k)),
            icon_dirs: super::desktop::data_dirs(),
            icons: HashMap::new(),
            want_swap: false,
            clk_tck: if clk > 0 { clk as f64 } else { 100.0 },
        }
    }

    pub fn sample(&mut self, demand: Demand, background: bool) -> Snapshot {
        let now = Instant::now();
        let elapsed = self.last.map(|l| now.duration_since(l).as_secs_f64()).unwrap_or(1.0).max(1e-3);
        self.last = Some(now);
        self.seq += 1;

        let stat = cpu::parse_stat(&text::read(&self.root.proc("stat")).unwrap_or_default());
        let max_cpu = stat.threads.iter().map(|(i, _)| *i + 1).max().unwrap_or(0);
        let mut threads = vec![0.0; max_cpu];
        let mut total = 0.0;
        if let Some(prev) = &self.prev_stat {
            total = stat.all.usage_since(&prev.all);
            for (i, t) in &stat.threads {
                if let Some((_, p)) = prev.threads.iter().find(|(j, _)| j == i) {
                    threads[*i] = t.usage_since(p);
                }
            }
        }
        self.prev_stat = Some(stat);

        let memory = mem::parse_meminfo(&text::read(&self.root.proc("meminfo")).unwrap_or_default());
        let ram_label = self
            .ram_label
            .get_or_insert_with(|| {
                let gb = mem::installed_gb(memory.total);
                let gb_unit = crate::format::unit(3);
                match self.ram_kind {
                    Some(k) => format!("{gb} {gb_unit} {k}").into(),
                    None => format!("{gb} {gb_unit}").into(),
                }
            })
            .clone();

        let gpu = self
            .cards
            .iter()
            .map(|c| (c, gpu::read(c)))
            .filter(|(_, r)| r.is_useful())
            .max_by_key(|(_, r)| r.vram_total.unwrap_or(0))
            .map(|(c, r)| GpuSnap { name: c.name.as_str().into(), reading: r, hwmon: c.hwmon_name() });

        // hwmon chips can come later (a sensor driver loaded while Monitor runs): look again every 10 s
        if self.seq % 10 == 1 {
            self.fan_sensors = fans::find(&self.fan_root);
        }
        // A board chip's fans cost: nct6775 refreshes all its registers over port I/O on a read (~0.3 % of a core
        // at one read a second). Every second while Overview shows them; else every 5 s (still in time for the
        // stopped-pump alarm).
        if (demand == Demand::Top && !background) || self.seq % 5 == 1 || self.fans.is_empty() {
            self.fans = fans::mark_empty(fans::read(&self.fan_sensors), &mut self.fans_seen);
        }
        let fans = self.fans.clone();

        let uptime_s = cpu::parse_uptime(&text::read(&self.root.proc("uptime")).unwrap_or_default());
        let net = self.sample_net(elapsed, uptime_s);
        let disk = self.sample_disk(elapsed);

        let every = |n: u64| self.seq % n == 1 || self.last_table.is_none();
        let detail = match demand {
            Demand::All if !background || every(4) => Some(Detail::Full),
            Demand::Top if every(if background { 6 } else { 2 }) => Some(Detail::Light),
            _ => None,
        };
        let (apps, counts) = match detail {
            Some(detail) => {
                let since = self.last_table.map(|l| now.duration_since(l).as_secs_f64()).unwrap_or(1.0);
                self.last_table = Some(now);
                self.table.want_swap = detail == Detail::Full && self.want_swap;
                let (procs, counts) = self.table.sample(since, self.cpus.len(), detail);
                let mut apps = apps::group(procs, &self.index);
                for app in &mut apps {
                    if let Some(name) = &app.icon {
                        let (theme, dirs) = (self.icon_theme.as_deref(), &self.icon_dirs);
                        app.icon_path = self
                            .icons
                            .entry(name.clone())
                            .or_insert_with(|| super::desktop::find_icon(name, theme, dirs).map(Arc::from))
                            .clone();
                    }
                }
                (Some(Arc::new(apps)), Some(counts))
            }
            None => (None, None),
        };

        Snapshot {
            seq: self.seq,
            cpu: CpuSnap {
                model: self.model.clone(),
                total,
                threads,
                groups: self.groups.clone(),
                clock_ghz: cpu::read_clock_ghz(&self.root, &self.cpus),
                temp_c: self.temp.as_deref().and_then(cpu::read_millidegrees),
            },
            mem: memory,
            ram_label,
            zram: mem::read_zram(&self.root),
            gpu,
            fans,
            net,
            disk,
            counts,
            load: cpu::parse_loadavg(&text::read(&self.root.proc("loadavg")).unwrap_or_default()),
            uptime_s,
            apps,
            self_cpu: self.self_cpu(elapsed),
        }
    }

    fn sample_net(&mut self, elapsed: f64, uptime_s: u64) -> NetSnap {
        let ifaces = net::parse_dev(&text::read(&self.root.proc("net/dev")).unwrap_or_default());
        let (now, kind) = net::physical_total(&self.root, &ifaces);
        let (rx_bps, tx_bps) = match self.prev_net {
            Some(p) => (now.rx.saturating_sub(p.rx) as f64 / elapsed, now.tx.saturating_sub(p.tx) as f64 / elapsed),
            None => (0.0, 0.0),
        };
        self.prev_net = Some(now);
        let day = local_day(0);
        if self.today.as_ref().is_none_or(|t| t.day != day) {
            let saved = self.today_file.as_ref().and_then(|f| text::read(f)).and_then(|s| Today::parse(&s));
            let booted_today = local_day(uptime_s as i64) == day;
            let t = Today::resolve(saved.clone(), &day, &net::boot_id(&self.root), booted_today, now);
            if Some(&t) != saved.as_ref()
                && let Some(f) = &self.today_file
            {
                if let Some(dir) = f.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(f, t.serialize());
            }
            self.today = Some(t);
        }
        let today = self.today.as_ref().map(|t| t.totals(now)).unwrap_or_default();
        NetSnap { kind, rx_bps, tx_bps, today }
    }

    fn sample_disk(&mut self, elapsed: f64) -> DiskSnap {
        let now = super::disk::read(&self.root);
        let disks = match &self.prev_disk {
            Some(prev) => super::disk::rates(prev, &now, elapsed),
            None => super::disk::rates(&now, &now, elapsed),
        };
        self.prev_disk = Some(now);
        DiskSnap { read_bps: disks.iter().map(|d| d.read_bps).sum(), write_bps: disks.iter().map(|d| d.write_bps).sum(), disks }
    }

    fn self_cpu(&mut self, elapsed: f64) -> f32 {
        let ticks = text::read("/proc/self/stat".as_ref()).and_then(|s| super::procs::parse_stat_line(&s)).map(|l| l.cpu_ticks);
        let out = match (ticks, self.self_prev) {
            (Some(n), Some(p)) => (n.saturating_sub(p) as f64 / self.clk_tck / elapsed) as f32,
            _ => 0.0,
        };
        self.self_prev = ticks;
        out
    }
}

/// Local calendar day `secs_ago` seconds ago, as `YYYY-MM-DD`.
pub fn local_day(secs_ago: i64) -> String {
    // SAFETY: time/localtime_r write only into the provided struct.
    unsafe {
        let t: libc::time_t = libc::time(std::ptr::null_mut()) - secs_ago as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
    }
}

/// Runs the sampler on its own thread, once per `period`, aligned to the
/// period so ticks do not drift. `demand` ([`Demand`] as u8) is read before
/// every tick: the process table (the costly part) is sampled only as much
/// as the visible view needs.
/// Stops when `sink` returns false.
pub fn spawn(
    mut sampler: Sampler,
    period: Duration,
    demand: &'static AtomicU8,
    background: &'static AtomicBool,
    mut sink: impl FnMut(Snapshot) -> bool + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || {
            // Low priority: the monitor must not compete with what it watches.
            // SAFETY: setpriority on the calling thread only.
            unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 5) };
            let start = Instant::now();
            let mut n: u32 = 0;
            loop {
                sampler.want_swap = WANT_SWAP.load(Ordering::Relaxed);
                let snap = sampler.sample(Demand::from_u8(demand.load(Ordering::Relaxed)), background.load(Ordering::Relaxed));
                if !sink(snap) {
                    return;
                }
                n += 1;
                let next = start + period * n;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    // Fell behind (suspend, heavy load): resync instead of bursting.
                    n = (now.duration_since(start).as_secs_f64() / period.as_secs_f64()).ceil() as u32;
                }
            }
        })
        .expect("spawn sampler thread")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    fn fixture() -> Tree {
        let t = Tree::new("sampler");
        t.file("proc/stat", "cpu 100 0 0 900 0 0 0 0\ncpu0 50 0 0 450 0 0 0 0\ncpu1 50 0 0 450 0 0 0 0\n")
            .file("proc/meminfo", "MemTotal: 32000000 kB\nMemFree: 16000000 kB\n")
            .file("proc/uptime", "100.0 100.0\n")
            .file("proc/loadavg", "1.0 2.0 3.0 1/2 3\n")
            .file("proc/cpuinfo", "model name\t: AMD Ryzen 9 9950X3D 16-Core Processor\n")
            .file("proc/net/dev", "h\nh\n  eth0: 1000 0 0 0 0 0 0 0 500 0 0 0 0 0 0 0\n")
            .file("sys/class/net/eth0/device/x", "");
        t
    }

    #[test]
    fn two_ticks_give_rates_without_gpu_or_procs() {
        let t = fixture();
        let state = t.dir.join("state/net-today");
        let mut s = Sampler::new(t.root(), Arc::new(Index::default()), Some(state.clone()));
        let a = s.sample(Demand::None, false);
        assert_eq!(&*a.cpu.model, "Ryzen 9 9950X3D");
        assert!(a.gpu.is_none(), "no DRM cards: GPU card hidden");
        assert!(a.apps.is_none());
        assert_eq!(&*a.ram_label, "32 GB");
        assert_eq!(a.net.today, Counters { rx: 1000, tx: 500 }, "booted 100 s ago, so today counts from zero");
        assert!(state.exists());

        t.file("proc/stat", "cpu 200 0 0 1000 0 0 0 0\ncpu0 150 0 0 450 0 0 0 0\ncpu1 50 0 0 550 0 0 0 0\n")
            .file("proc/net/dev", "h\nh\n  eth0: 3000 0 0 0 0 0 0 0 500 0 0 0 0 0 0 0\n");
        let b = s.sample(Demand::None, false);
        assert!((b.cpu.total - 0.5).abs() < 1e-6);
        assert_eq!(b.cpu.threads, vec![1.0, 0.0]);
        assert_eq!(b.cpu.groups.len(), 1);
        assert!((b.cpu.group_avg(&b.cpu.groups[0]) - 0.5).abs() < 1e-6);
        assert!(b.net.rx_bps > 0.0);
        assert_eq!(b.load, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn process_table_rate_follows_demand_and_focus() {
        let t = fixture();
        t.file("proc/10/stat", "10 (app) S 1 10 10 0 -1 0 0 0 0 0 5 5 0 0 20 0 1 0 100 0 10 0 0\n");
        let mut s = Sampler::new(t.root(), Arc::new(Index::default()), None);
        let ticks = |s: &mut Sampler, d: Demand, bg: bool| (0..12).filter(|_| s.sample(d, bg).apps.is_some()).count();
        assert_eq!(ticks(&mut s, Demand::All, false), 12);
        assert_eq!(ticks(&mut s, Demand::All, true), 3);
        assert_eq!(ticks(&mut s, Demand::Top, false), 6);
        assert_eq!(ticks(&mut s, Demand::Top, true), 2);
        assert_eq!(ticks(&mut s, Demand::None, false), 0);
    }

    #[test]
    fn local_day_shape() {
        let d = local_day(0);
        assert_eq!(d.len(), 10);
        assert_eq!(&d[4..5], "-");
    }
}
