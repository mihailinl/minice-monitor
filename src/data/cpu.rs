//! Processor: per-thread load from `/proc/stat`, the core groups derived from
//! L3 cache size, clock, temperature, load average and uptime.

use super::{Root, text};

/// Jiffies counted by `/proc/stat` for one CPU line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Times {
    pub busy: u64,
    pub total: u64,
}

impl Times {
    /// Share of the interval since `prev` that was busy, 0–1.
    pub fn usage_since(&self, prev: &Times) -> f32 {
        let total = self.total.saturating_sub(prev.total);
        if total == 0 {
            return 0.0;
        }
        (self.busy.saturating_sub(prev.busy) as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stat {
    pub all: Times,
    /// `(cpu index, times)` for each `cpuN` line, in file order.
    pub threads: Vec<(usize, Times)>,
}

fn parse_times(fields: &mut std::str::SplitWhitespace<'_>) -> Times {
    // user nice system idle iowait irq softirq steal guest guest_nice
    let v: Vec<u64> = fields.take(8).map(|f| f.parse().unwrap_or(0)).collect();
    let get = |i: usize| v.get(i).copied().unwrap_or(0);
    let idle = get(3) + get(4);
    let total: u64 = v.iter().sum();
    Times { busy: total - idle, total }
}

pub fn parse_stat(text: &str) -> Stat {
    let mut stat = Stat::default();
    for line in text.lines() {
        let mut f = line.split_whitespace();
        let Some(name) = f.next() else { continue };
        if name == "cpu" {
            stat.all = parse_times(&mut f);
        } else if let Some(idx) = name.strip_prefix("cpu").and_then(|n| n.parse().ok()) {
            stat.threads.push((idx, parse_times(&mut f)));
        }
    }
    stat
}

/// What kind of cores a group holds. With two L3 sizes the larger is the
/// stacked-cache die; with one size every core is in one plain group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    VCache,
    Frequency,
    All,
}

impl GroupKind {
    pub fn label(self) -> &'static str {
        match self {
            GroupKind::VCache => "3D V-Cache",
            GroupKind::Frequency => "Frequency",
            GroupKind::All => "Cores",
        }
    }
}

/// One physical core and its hardware threads (logical CPU indices).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Core {
    pub id: u32,
    pub threads: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: GroupKind,
    pub l3_bytes: u64,
    pub cores: Vec<Core>,
}

impl Group {
    pub fn threads(&self) -> impl Iterator<Item = usize> + '_ {
        self.cores.iter().flat_map(|c| c.threads.iter().copied())
    }
}

/// Builds the core groups for the given logical CPUs from sysfs topology.
/// CPUs whose cache or topology cannot be read go to the group of L3 size 0.
pub fn read_groups(root: &Root, cpus: &[usize]) -> Vec<Group> {
    // (L3 bytes, [(package, core id, cpu)])
    type Threads = Vec<(u32, u32, usize)>;
    let mut by_l3: Vec<(u64, Threads)> = Vec::new();
    for &cpu in cpus {
        let base = format!("devices/system/cpu/cpu{cpu}");
        let l3 = text::read(&root.sys(&format!("{base}/cache/index3/size")))
            .and_then(|s| text::parse_size(&s))
            .unwrap_or(0);
        let core: u32 = text::read_num(&root.sys(&format!("{base}/topology/core_id"))).unwrap_or(cpu as u32);
        let pkg: u32 = text::read_num(&root.sys(&format!("{base}/topology/physical_package_id"))).unwrap_or(0);
        match by_l3.iter_mut().find(|(s, _)| *s == l3) {
            Some((_, v)) => v.push((pkg, core, cpu)),
            None => by_l3.push((l3, vec![(pkg, core, cpu)])),
        }
    }
    // Larger cache first: the V-Cache die leads, as in the design.
    by_l3.sort_by_key(|g| std::cmp::Reverse(g.0));
    let two = by_l3.len() == 2;
    by_l3
        .into_iter()
        .enumerate()
        .map(|(i, (l3, mut threads))| {
            threads.sort();
            let mut cores: Vec<Core> = Vec::new();
            let mut last: Option<(u32, u32)> = None;
            for (pkg, core, cpu) in threads {
                if last == Some((pkg, core)) {
                    cores.last_mut().unwrap().threads.push(cpu);
                } else {
                    cores.push(Core { id: core, threads: vec![cpu] });
                    last = Some((pkg, core));
                }
            }
            let kind = match (two, i) {
                (true, 0) => GroupKind::VCache,
                (true, _) => GroupKind::Frequency,
                _ => GroupKind::All,
            };
            Group { kind, l3_bytes: l3, cores }
        })
        .collect()
}

/// "AMD Ryzen 9 9950X3D 16-Core Processor" -> "Ryzen 9 9950X3D".
pub fn pretty_model(raw: &str) -> String {
    let mut s = raw.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    for prefix in ["AMD ", "Intel "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    let cut = words
        .iter()
        .position(|w| w.ends_with("-Core") || *w == "Processor" || *w == "CPU" || *w == "w/")
        .unwrap_or(words.len());
    let out = words[..cut].join(" ");
    let out = out.split(" @ ").next().unwrap_or(&out).trim().to_string();
    if out.is_empty() { raw.trim().to_string() } else { out }
}

pub fn read_model(root: &Root) -> String {
    let info = text::read(&root.proc("cpuinfo")).unwrap_or_default();
    info.lines()
        .find_map(|l| l.strip_prefix("model name").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim().to_string()))
        .map(|m| pretty_model(&m))
        .unwrap_or_else(|| "Processor".into())
}

/// Average current clock over the given CPUs, in GHz.
pub fn read_clock_ghz(root: &Root, cpus: &[usize]) -> Option<f32> {
    let mut sum = 0u64;
    let mut n = 0u64;
    for &cpu in cpus {
        if let Some(khz) =
            text::read_num::<u64>(&root.sys(&format!("devices/system/cpu/cpu{cpu}/cpufreq/scaling_cur_freq")))
        {
            sum += khz;
            n += 1;
        }
    }
    (n > 0).then(|| (sum as f64 / n as f64 / 1e6) as f32)
}

/// The hwmon file with the package temperature, found once.
pub fn find_temp_sensor(root: &Root) -> Option<std::path::PathBuf> {
    let dir = root.sys("class/hwmon");
    let mut entries: Vec<_> = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).collect();
    entries.sort();
    for hw in entries {
        let name = text::read(&hw.join("name")).unwrap_or_default();
        let name = name.trim();
        let wanted: &[&str] = match name {
            "k10temp" | "zenpower" => &["Tctl", "Tdie"],
            "coretemp" => &["Package id 0"],
            "cpu_thermal" => &[""],
            _ => continue,
        };
        for i in 1..=16 {
            let input = hw.join(format!("temp{i}_input"));
            if !input.exists() {
                continue;
            }
            let label = text::read(&hw.join(format!("temp{i}_label"))).unwrap_or_default();
            if wanted.iter().any(|w| w.is_empty() || label.trim() == *w) {
                return Some(input);
            }
        }
        let first = hw.join("temp1_input");
        if first.exists() {
            return Some(first);
        }
    }
    None
}

pub fn read_millidegrees(path: &std::path::Path) -> Option<f32> {
    text::read_num::<i64>(path).map(|m| m as f32 / 1000.0)
}

pub fn parse_loadavg(text: &str) -> [f32; 3] {
    let mut f = text.split_whitespace().map(|v| v.parse().unwrap_or(0.0));
    [f.next().unwrap_or(0.0), f.next().unwrap_or(0.0), f.next().unwrap_or(0.0)]
}

pub fn parse_uptime(text: &str) -> u64 {
    text.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    const STAT: &str = "cpu  100 0 50 800 50 0 0 0 0 0\n\
cpu0 10 0 5 80 5 0 0 0 0 0\n\
cpu1 20 0 10 60 10 0 0 0 0 0\n\
intr 1 2 3\nctxt 5\nprocs_running 3\n";

    #[test]
    fn parses_stat_lines() {
        let s = parse_stat(STAT);
        assert_eq!(s.all, Times { busy: 150, total: 1000 });
        assert_eq!(s.threads.len(), 2);
        assert_eq!(s.threads[1], (1, Times { busy: 30, total: 100 }));
    }

    #[test]
    fn usage_is_delta_share() {
        let a = Times { busy: 100, total: 1000 };
        let b = Times { busy: 150, total: 1100 };
        assert!((b.usage_since(&a) - 0.5).abs() < 1e-6);
        assert_eq!(a.usage_since(&a), 0.0);
        // Counter reset (CPU hot-plug) must not panic or go negative.
        assert_eq!(a.usage_since(&b), 0.0);
    }

    fn cpu(t: &Tree, n: usize, l3: &str, core: u32) {
        let b = format!("sys/devices/system/cpu/cpu{n}");
        t.file(&format!("{b}/cache/index3/size"), &format!("{l3}\n"));
        t.file(&format!("{b}/topology/core_id"), &format!("{core}\n"));
        t.file(&format!("{b}/topology/physical_package_id"), "0\n");
    }

    #[test]
    fn x3d_splits_into_vcache_and_frequency_by_l3() {
        // Like a 9950X3D shrunk to 2+2 cores: SMT siblings are n and n+4,
        // and the V-Cache die is listed second to prove order comes from size.
        let t = Tree::new("x3d");
        for (n, core, l3) in [(0, 0, "32768K"), (1, 1, "32768K"), (2, 8, "98304K"), (3, 9, "98304K")] {
            cpu(&t, n, l3, core);
            cpu(&t, n + 4, l3, core);
        }
        let g = read_groups(&t.root(), &[0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].kind, GroupKind::VCache);
        assert_eq!(g[0].l3_bytes, 98304 * 1024);
        assert_eq!(g[0].cores, vec![Core { id: 8, threads: vec![2, 6] }, Core { id: 9, threads: vec![3, 7] }]);
        assert_eq!(g[1].kind, GroupKind::Frequency);
        assert_eq!(g[1].threads().collect::<Vec<_>>(), vec![0, 4, 1, 5]);
    }

    #[test]
    fn one_l3_size_is_one_group() {
        let t = Tree::new("one-l3");
        for n in 0..4 {
            cpu(&t, n, "32768K", n as u32 % 2);
        }
        let g = read_groups(&t.root(), &[0, 1, 2, 3]);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].kind, GroupKind::All);
        assert_eq!(g[0].cores.len(), 2);
    }

    #[test]
    fn missing_topology_still_groups() {
        let t = Tree::new("no-topo");
        let g = read_groups(&t.root(), &[0, 1]);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].cores.len(), 2);
    }

    #[test]
    fn model_names() {
        assert_eq!(pretty_model("AMD Ryzen 9 9950X3D 16-Core Processor"), "Ryzen 9 9950X3D");
        assert_eq!(pretty_model("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz"), "Core i7-8700K");
        assert_eq!(pretty_model("AMD Ryzen 7 7840U w/ Radeon 780M Graphics"), "Ryzen 7 7840U");
        assert_eq!(pretty_model("ARMv8"), "ARMv8");
    }

    #[test]
    fn temp_sensor_prefers_tctl() {
        let t = Tree::new("temp");
        t.file("sys/class/hwmon/hwmon0/name", "nvme\n")
            .file("sys/class/hwmon/hwmon0/temp1_input", "40000\n")
            .file("sys/class/hwmon/hwmon2/name", "k10temp\n")
            .file("sys/class/hwmon/hwmon2/temp1_input", "64250\n")
            .file("sys/class/hwmon/hwmon2/temp1_label", "Tctl\n")
            .file("sys/class/hwmon/hwmon2/temp3_input", "50000\n")
            .file("sys/class/hwmon/hwmon2/temp3_label", "Tccd1\n");
        let p = find_temp_sensor(&t.root()).unwrap();
        assert_eq!(read_millidegrees(&p), Some(64.25));
    }

    #[test]
    fn loadavg_and_uptime() {
        assert_eq!(parse_loadavg("8.9 4.9 4.1 3/812 1234\n"), [8.9, 4.9, 4.1]);
        assert_eq!(parse_uptime("198000.52 3000000.00\n"), 198000);
    }

    #[test]
    fn clock_average() {
        let t = Tree::new("clock");
        t.file("sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq", "5000000\n")
            .file("sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq", "4000000\n");
        let ghz = read_clock_ghz(&t.root(), &[0, 1, 2]).unwrap();
        assert!((ghz - 4.5).abs() < 1e-4);
        assert_eq!(read_clock_ghz(&t.root(), &[5]), None);
    }
}
