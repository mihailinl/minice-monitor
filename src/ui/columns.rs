//! The Processes table's columns: which exist, which are shown (the
//! right-click picker on the header, saved in the settings file), how wide
//! each is, and the values a row shows and sorts by.

use crate::lang::tr;
use crate::data::apps::App;
use crate::data::procs::Process;
use std::cmp::Ordering;

/// Every column, in the order they appear left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Col {
    Name,
    Cpu,
    CpuTime,
    Memory,
    Swap,
    Shared,
    Gpu,
    GpuMem,
    Disk,
    DiskRead,
    DiskWrite,
    Threads,
    Priority,
    State,
    User,
    Started,
    Pid,
    Command,
    Scope,
}

pub const ALL: [Col; 19] = [
    Col::Name,
    Col::Cpu,
    Col::CpuTime,
    Col::Memory,
    Col::Swap,
    Col::Shared,
    Col::Gpu,
    Col::GpuMem,
    Col::Disk,
    Col::DiskRead,
    Col::DiskWrite,
    Col::Threads,
    Col::Priority,
    Col::State,
    Col::User,
    Col::Started,
    Col::Pid,
    Col::Command,
    Col::Scope,
];

/// The columns shown before anyone picks: the table as it always was.
pub const DEFAULT: [Col; 6] = [Col::Name, Col::Cpu, Col::Memory, Col::Gpu, Col::Disk, Col::Pid];

impl Col {
    /// The name in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Col::Name => "name",
            Col::Cpu => "cpu",
            Col::CpuTime => "cpu-time",
            Col::Memory => "memory",
            Col::Swap => "swap",
            Col::Shared => "shared",
            Col::Gpu => "gpu",
            Col::GpuMem => "gpu-memory",
            Col::Disk => "disk",
            Col::DiskRead => "disk-read",
            Col::DiskWrite => "disk-write",
            Col::Threads => "threads",
            Col::Priority => "priority",
            Col::State => "state",
            Col::User => "user",
            Col::Started => "started",
            Col::Pid => "pid",
            Col::Command => "command",
            Col::Scope => "scope",
        }
    }

    pub fn from_id(s: &str) -> Option<Col> {
        ALL.into_iter().find(|c| c.id() == s)
    }

    /// The header's title.
    pub fn header(self) -> &'static str {
        match self {
            Col::Name => tr("Name"),
            Col::Cpu => tr("CPU"),
            Col::CpuTime => tr("CPU time"),
            Col::Memory => tr("Memory"),
            Col::Swap => tr("Swap"),
            Col::Shared => tr("Shared"),
            Col::Gpu => tr("GPU"),
            Col::GpuMem => tr("GPU mem"),
            Col::Disk => tr("Disk"),
            Col::DiskRead => tr("Read"),
            Col::DiskWrite => tr("Write"),
            Col::Threads => tr("Threads"),
            Col::Priority => tr("Priority"),
            Col::State => tr("State"),
            Col::User => tr("User"),
            Col::Started => tr("Started"),
            Col::Pid => "PID",
            Col::Command => tr("Command line"),
            Col::Scope => tr("App scope"),
        }
    }

    /// The picker's line: the header, spelled out where it is short.
    pub fn menu_label(self) -> &'static str {
        match self {
            Col::GpuMem => tr("GPU memory"),
            Col::Shared => tr("Shared memory"),
            Col::DiskRead => tr("Disk read"),
            Col::DiskWrite => tr("Disk write"),
            other => other.header(),
        }
    }

    /// Words, not numbers: left-aligned, sorted A to Z first.
    pub fn is_text(self) -> bool {
        matches!(self, Col::Name | Col::State | Col::User | Col::Command | Col::Scope | Col::Priority)
    }

    /// PID has never sorted (the order of pids means little).
    pub fn sortable(self) -> bool {
        self != Col::Pid
    }

    /// Share of the free width, and the least it gets. The six default
    /// columns keep the shares they always had (40/13/15/11/12/9).
    fn weight_min(self) -> (f32, f32) {
        match self {
            Col::Name => (40.0, 170.0),
            Col::Cpu => (13.0, 72.0),
            Col::Memory => (15.0, 84.0),
            Col::Gpu => (11.0, 58.0),
            Col::Disk => (12.0, 82.0),
            Col::Pid => (9.0, 64.0),
            Col::CpuTime => (12.0, 84.0),
            Col::Swap | Col::Shared | Col::GpuMem => (12.0, 76.0),
            Col::DiskRead | Col::DiskWrite => (12.0, 82.0),
            Col::Threads => (9.0, 72.0),
            Col::Priority => (12.0, 92.0),
            Col::State => (12.0, 84.0),
            Col::User => (11.0, 80.0),
            Col::Started => (12.0, 76.0),
            Col::Command => (30.0, 150.0),
            Col::Scope => (24.0, 140.0),
        }
    }
}

/// The shown columns: Name always, the rest as picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Columns(u32);

impl Default for Columns {
    fn default() -> Self {
        Columns::of(&DEFAULT)
    }
}

impl Columns {
    pub fn of(cols: &[Col]) -> Columns {
        Columns(cols.iter().fold(1 << Col::Name as u32, |m, c| m | 1 << *c as u32))
    }

    pub fn is_on(self, c: Col) -> bool {
        self.0 & (1 << c as u32) != 0
    }

    /// Shows or hides `c`; Name cannot be hidden. True when something changed.
    pub fn toggle(&mut self, c: Col) -> bool {
        if c == Col::Name {
            return false;
        }
        self.0 ^= 1 << c as u32;
        true
    }

    /// The shown columns, left to right.
    pub fn visible(self) -> Vec<Col> {
        ALL.into_iter().filter(|c| self.is_on(*c)).collect()
    }

    /// For the settings file: `cpu,memory,gpu,disk,pid` (Name is implied).
    pub fn to_config(self) -> String {
        self.visible().into_iter().filter(|c| *c != Col::Name).map(Col::id).collect::<Vec<_>>().join(",")
    }

    /// From the settings file; names it does not know are skipped (a newer
    /// Monitor's columns), so an empty value is just Name.
    pub fn from_config(s: &str) -> Columns {
        let cols: Vec<Col> = s.split(',').filter_map(|id| Col::from_id(id.trim())).collect();
        Columns::of(&cols)
    }
}

/// Widths of `cols` sharing `avail` pixels: by weight, but none under its
/// minimum (the others give way, by weight). When even the minimums do not
/// fit, all shrink in proportion and their cells clip.
pub fn widths(cols: &[Col], avail: f32) -> Vec<f32> {
    let wm: Vec<(f32, f32)> = cols.iter().map(|c| c.weight_min()).collect();
    let min_sum: f32 = wm.iter().map(|w| w.1).sum();
    if min_sum >= avail {
        let k = if min_sum > 0.0 { avail / min_sum } else { 0.0 };
        return wm.iter().map(|w| w.1 * k).collect();
    }
    // Fix columns at their minimum until the rest, shared by weight, all fit.
    let mut fixed = vec![false; cols.len()];
    loop {
        let free = avail - wm.iter().zip(&fixed).filter(|(_, f)| **f).map(|(w, _)| w.1).sum::<f32>();
        let weight: f32 = wm.iter().zip(&fixed).filter(|(_, f)| !**f).map(|(w, _)| w.0).sum();
        let share = |w: f32| if weight > 0.0 { free * w / weight } else { 0.0 };
        let mut changed = false;
        for (i, w) in wm.iter().enumerate() {
            if !fixed[i] && share(w.0) < w.1 {
                fixed[i] = true;
                changed = true;
            }
        }
        if !changed {
            return wm.iter().zip(&fixed).map(|(w, f)| if *f { w.1 } else { share(w.0) }).collect();
        }
    }
}

/// What one row shows in every column: an app (its processes summed) or a
/// single process.
#[derive(Debug, Clone, Copy)]
pub struct Cells<'a> {
    pub name: &'a str,
    pub cpu: f32,
    pub mem: u64,
    pub gpu: f32,
    pub disk: f32,
    pub pid: u32,
    pub swap: u64,
    pub shared: u64,
    pub vram: u64,
    pub read: f32,
    pub write: f32,
    pub threads: u32,
    pub cpu_ticks: u64,
    pub nice: i32,
    pub state: char,
    pub uid: u32,
    /// Clock ticks after boot (`stat` field 22).
    pub start: u64,
    pub cmdline: &'a [String],
    pub cgroup: &'a str,
}

impl<'a> Cells<'a> {
    pub fn of_proc(p: &'a Process) -> Cells<'a> {
        Cells {
            name: &p.comm,
            cpu: p.cpu,
            mem: p.mem,
            gpu: p.gpu,
            disk: p.disk_bps,
            pid: p.pid,
            swap: p.swap,
            shared: p.shared,
            vram: p.vram,
            read: p.read_bps,
            write: p.write_bps,
            threads: p.threads,
            cpu_ticks: p.cpu_ticks,
            nice: p.nice,
            state: p.state,
            uid: p.fixed.uid,
            start: p.start,
            cmdline: &p.fixed.cmdline,
            cgroup: &p.fixed.cgroup,
        }
    }

    /// An app: sums, and the leader's user, priority, command and scope;
    /// started when its first process did; suspended when all of it is,
    /// running when any of it runs.
    pub fn of_app(a: &'a App) -> Cells<'a> {
        let lead = a.procs.iter().find(|p| p.pid == a.leader).or(a.procs.first());
        let state = if super::processes::is_suspended(a.procs.iter().map(|p| p.state)) {
            'T'
        } else if a.procs.iter().any(|p| p.state == 'R') {
            'R'
        } else {
            lead.map(|p| p.state).unwrap_or('S')
        };
        Cells {
            name: &a.name,
            cpu: a.cpu,
            mem: a.mem,
            gpu: a.gpu,
            disk: a.disk_bps,
            pid: a.leader,
            swap: a.swap,
            shared: a.shared,
            vram: a.vram,
            read: a.read_bps,
            write: a.write_bps,
            threads: a.threads,
            cpu_ticks: a.cpu_ticks,
            nice: lead.map(|p| p.nice).unwrap_or(0),
            state,
            uid: lead.map(|p| p.fixed.uid).unwrap_or(u32::MAX),
            start: a.procs.iter().map(|p| p.start).min().unwrap_or(0),
            cmdline: lead.map(|p| p.fixed.cmdline.as_slice()).unwrap_or(&[]),
            cgroup: lead.map(|p| p.fixed.cgroup.as_str()).unwrap_or(""),
        }
    }
}

fn cmp_f32(a: f32, b: f32) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// How two rows compare in `col`, smallest (or A) first.
pub fn cmp(col: Col, a: &Cells, b: &Cells) -> Ordering {
    match col {
        Col::Name => lower(a.name).cmp(&lower(b.name)),
        Col::Cpu => cmp_f32(a.cpu, b.cpu),
        Col::CpuTime => a.cpu_ticks.cmp(&b.cpu_ticks),
        Col::Memory => a.mem.cmp(&b.mem),
        Col::Swap => a.swap.cmp(&b.swap),
        Col::Shared => a.shared.cmp(&b.shared),
        Col::Gpu => cmp_f32(a.gpu, b.gpu),
        Col::GpuMem => a.vram.cmp(&b.vram),
        Col::Disk => cmp_f32(a.disk, b.disk),
        Col::DiskRead => cmp_f32(a.read, b.read),
        Col::DiskWrite => cmp_f32(a.write, b.write),
        Col::Threads => a.threads.cmp(&b.threads),
        // A to Z reads as the highest priority first: lowest nice.
        Col::Priority => a.nice.cmp(&b.nice),
        Col::State => state_short(a.state).cmp(state_short(b.state)),
        Col::User => crate::data::details::user_name_cached(a.uid).cmp(&crate::data::details::user_name_cached(b.uid)),
        Col::Started => a.start.cmp(&b.start),
        Col::Pid => a.pid.cmp(&b.pid),
        Col::Command => a.cmdline.cmp(b.cmdline),
        Col::Scope => crate::data::details::scope(a.cgroup).cmp(crate::data::details::scope(b.cgroup)),
    }
}

/// The state in a word that fits a column.
pub fn state_short(c: char) -> &'static str {
    match c {
        'R' => tr("Running"),
        'S' | 'I' => tr("Sleeping"),
        'D' => tr("Disk wait"),
        'T' | 't' => tr("Suspended"),
        'Z' => tr("Zombie"),
        _ => tr("Unknown"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_are_unique() {
        for c in ALL {
            assert_eq!(Col::from_id(c.id()), Some(c));
        }
        let mut ids: Vec<&str> = ALL.iter().map(|c| c.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), ALL.len());
        assert!(ALL.windows(2).all(|w| w[0] < w[1]), "ALL is in the enum's (left-to-right) order");
    }

    #[test]
    fn default_set_is_the_old_table() {
        assert_eq!(Columns::default().visible(), DEFAULT.to_vec());
        assert_eq!(Columns::default().to_config(), "cpu,memory,gpu,disk,pid");
    }

    #[test]
    fn picker_toggles_and_name_stays() {
        let mut s = Columns::default();
        assert!(s.toggle(Col::Swap));
        assert!(s.is_on(Col::Swap));
        assert_eq!(s.visible(), vec![Col::Name, Col::Cpu, Col::Memory, Col::Swap, Col::Gpu, Col::Disk, Col::Pid], "in its place");
        assert!(s.toggle(Col::Swap));
        assert!(!s.is_on(Col::Swap));
        assert!(!s.toggle(Col::Name), "Name cannot be hidden");
        assert!(s.is_on(Col::Name));
        for c in ALL {
            if c != Col::Name && s.is_on(c) {
                s.toggle(c);
            }
        }
        assert_eq!(s.visible(), vec![Col::Name], "everything else can go");
    }

    #[test]
    fn column_set_persists() {
        let mut s = Columns::default();
        s.toggle(Col::Swap);
        s.toggle(Col::Pid);
        s.toggle(Col::Scope);
        let saved = s.to_config();
        assert_eq!(saved, "cpu,memory,swap,gpu,disk,scope");
        assert_eq!(Columns::from_config(&saved), s);
        assert_eq!(Columns::from_config(" swap , future-col ,name"), Columns::of(&[Col::Swap]), "unknown names skipped");
        assert_eq!(Columns::from_config("").visible(), vec![Col::Name]);
    }

    #[test]
    fn widths_keep_the_old_shares_and_minimums() {
        let w = widths(&DEFAULT, 1000.0);
        let want = [400.0, 130.0, 150.0, 110.0, 120.0, 90.0];
        for (a, b) in w.iter().zip(want) {
            assert!((a - b).abs() < 0.01, "{w:?}");
        }
        // Narrow: GPU and PID stop at their minimum, the rest give way.
        let w = widths(&DEFAULT, 600.0);
        assert!((w.iter().sum::<f32>() - 600.0).abs() < 0.01);
        assert!(w.iter().zip(DEFAULT).all(|(w, c)| *w >= c.weight_min().1 - 0.01), "{w:?}");
        // Everything on in a small window: all shrink alike, the sum still fits.
        let w = widths(&ALL, 1000.0);
        assert!((w.iter().sum::<f32>() - 1000.0).abs() < 0.01);
        assert!(w[0] > w[1], "Name stays the widest numeric neighbour");
        assert!(widths(&[], 500.0).is_empty());
    }

    #[test]
    fn app_cells_sum_and_take_the_leader() {
        use crate::data::apps::Key;
        use crate::data::procs::Fixed;
        use std::sync::Arc;
        let p = |pid, state, start, swap| Process {
            pid,
            state,
            start,
            swap,
            nice: if pid == 2 { 5 } else { 0 },
            fixed: Arc::new(Fixed { uid: 1000, cgroup: "/a/app-x-1.scope".into(), ..Default::default() }),
            ..Default::default()
        };
        let procs = vec![p(1, 'S', 50, 1), p(2, 'R', 40, 2)];
        let app = crate::data::apps::App {
            key: Key::Unit("app-x-1.scope".into()),
            name: "X".into(),
            icon: None,
            icon_path: None,
            leader: 2,
            cpu: 0.0,
            mem: 0,
            disk_bps: 0.0,
            gpu: 0.0,
            read_bps: 0.0,
            write_bps: 0.0,
            swap: 3,
            shared: 0,
            vram: 0,
            threads: 0,
            cpu_ticks: 0,
            procs,
        };
        let c = Cells::of_app(&app);
        assert_eq!((c.state, c.start, c.nice, c.swap, c.pid), ('R', 40, 5, 3, 2));
        let a = Cells { swap: 10, ..c };
        assert_eq!(cmp(Col::Swap, &a, &c), Ordering::Greater);
        assert_eq!(cmp(Col::Name, &Cells { name: "abc", ..c }, &Cells { name: "ABD", ..c }), Ordering::Less, "names ignore case");
    }
}
