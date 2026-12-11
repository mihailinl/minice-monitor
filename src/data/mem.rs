//! Memory from `/proc/meminfo` and compressed swap from `/sys/block/zram*`.

use super::{Root, text};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    /// Used by programs: total minus free minus cache (the `free` command's "used").
    pub apps: u64,
    /// Page cache, buffers and reclaimable slab.
    pub cache: u64,
    pub free: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

impl Memory {
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.apps as f32 / self.total as f32 }
    }
}

pub fn parse_meminfo(text: &str) -> Memory {
    let kb = |k: &str| text::field_u64(text, k).unwrap_or(0) * 1024;
    let total = kb("MemTotal");
    let free = kb("MemFree");
    let cache = kb("Buffers") + kb("Cached") + kb("SReclaimable");
    let apps = total.saturating_sub(free).saturating_sub(cache);
    let swap_total = kb("SwapTotal");
    Memory { total, apps, cache, free, swap_total, swap_used: swap_total.saturating_sub(kb("SwapFree")) }
}

/// zram devices summed: data stored in them (uncompressed) and their size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Zram {
    pub stored: u64,
    /// RAM the compressed data takes.
    pub compressed: u64,
    pub size: u64,
}

pub fn read_zram(root: &Root) -> Option<Zram> {
    let mut z = Zram::default();
    let mut found = false;
    for e in std::fs::read_dir(root.sys("block")).ok()?.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().starts_with("zram") {
            continue;
        }
        let size: u64 = text::read_num(&e.path().join("disksize")).unwrap_or(0);
        if size == 0 {
            continue;
        }
        found = true;
        z.size += size;
        // mm_stat: orig_data_size compr_data_size mem_used_total ...
        if let Some(mm) = text::read(&e.path().join("mm_stat")) {
            let v: Vec<u64> = mm.split_whitespace().take(3).map(|f| f.parse().unwrap_or(0)).collect();
            z.stored += v.first().copied().unwrap_or(0);
            z.compressed += v.get(2).copied().unwrap_or(0);
        }
    }
    found.then_some(z)
}

/// Installed size as people say it: "32 GB" for 31.2 GiB usable, "96 GB" for 91.9.
pub fn installed_gb(total: u64) -> u64 {
    let gib = total as f64 / (1u64 << 30) as f64;
    let step = if gib > 12.0 {
        8.0
    } else if gib > 3.0 {
        2.0
    } else {
        1.0
    };
    ((gib / step).ceil() * step) as u64
}

/// "DDR5" when a DDR5 SPD hub reports through hwmon (the spd5118 driver).
pub fn read_ram_kind(root: &Root) -> Option<&'static str> {
    for e in std::fs::read_dir(root.sys("class/hwmon")).ok()?.flatten() {
        match text::read(&e.path().join("name")).as_deref().map(str::trim) {
            Some("spd5118") => return Some("DDR5"),
            Some("jc42") | Some("ee1004") => return Some("DDR4"),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    const MEMINFO: &str = "MemTotal:       32000000 kB\nMemFree:         9000000 kB\nMemAvailable:   18000000 kB\n\
Buffers:          500000 kB\nCached:          8000000 kB\nSwapCached:          0 kB\nSReclaimable:    1000000 kB\n\
SwapTotal:      16000000 kB\nSwapFree:       15000000 kB\n";

    #[test]
    fn splits_apps_cache_free() {
        let m = parse_meminfo(MEMINFO);
        assert_eq!(m.total, 32_000_000 * 1024);
        assert_eq!(m.cache, 9_500_000 * 1024);
        assert_eq!(m.free, 9_000_000 * 1024);
        assert_eq!(m.apps, 13_500_000 * 1024);
        assert_eq!(m.apps + m.cache + m.free, m.total);
        assert_eq!(m.swap_used, 1_000_000 * 1024);
        assert!((m.used_fraction() - 13.5 / 32.0).abs() < 1e-6);
    }

    #[test]
    fn empty_meminfo_is_zero_not_panic() {
        let m = parse_meminfo("");
        assert_eq!(m, Memory::default());
        assert_eq!(m.used_fraction(), 0.0);
    }

    #[test]
    fn zram_sums_devices_and_skips_unset() {
        let t = Tree::new("zram");
        t.file("sys/block/zram0/disksize", "1000\n")
            .file("sys/block/zram0/mm_stat", "  400  100  120 0 200 1 2 3 4\n")
            .file("sys/block/zram1/disksize", "0\n")
            .file("sys/block/nvme0n1/size", "1\n");
        assert_eq!(read_zram(&t.root()), Some(Zram { stored: 400, compressed: 120, size: 1000 }));
        let none = Tree::new("nozram");
        none.file("sys/block/sda/size", "1\n");
        assert_eq!(read_zram(&none.root()), None);
    }

    #[test]
    fn installed_size_rounds_up() {
        assert_eq!(installed_gb(96393008 * 1024), 96);
        assert_eq!(installed_gb((31.2 * (1u64 << 30) as f64) as u64), 32);
        assert_eq!(installed_gb((15.3 * (1u64 << 30) as f64) as u64), 16);
        assert_eq!(installed_gb((7.6 * (1u64 << 30) as f64) as u64), 8);
    }

    #[test]
    fn ram_kind_from_spd_hub() {
        let t = Tree::new("ramkind");
        t.file("sys/class/hwmon/hwmon4/name", "spd5118\n");
        assert_eq!(read_ram_kind(&t.root()), Some("DDR5"));
        assert_eq!(read_ram_kind(&Tree::new("noram").root()), None);
    }
}
