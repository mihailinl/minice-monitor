//! Disk throughput from `/proc/diskstats`, per physical disk.
//!
//! Only whole disks with a real device behind them (`/sys/block/<name>/device`)
//! count: partitions would count their disk twice, and loop, zram, device
//! mapper and md devices are views of other storage (zram is memory).

use super::{Root, text};

/// Bytes read and written since boot by one disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiskCounters {
    pub name: String,
    pub read: u64,
    pub written: u64,
}

/// `/proc/diskstats` sectors are always 512 bytes, whatever the device's own sector size.
const SECTOR: u64 = 512;

pub fn parse_diskstats(s: &str) -> Vec<DiskCounters> {
    s.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let n = |i: usize| f.get(i)?.parse::<u64>().ok();
            Some(DiskCounters { name: f.get(2)?.to_string(), read: n(5)? * SECTOR, written: n(9)? * SECTOR })
        })
        .collect()
}

/// The physical whole disks among `all`.
pub fn physical(root: &Root, all: Vec<DiskCounters>) -> Vec<DiskCounters> {
    all.into_iter().filter(|d| root.sys(&format!("block/{}/device", d.name)).exists()).collect()
}

pub fn read(root: &Root) -> Vec<DiskCounters> {
    physical(root, parse_diskstats(&text::read(&root.proc("diskstats")).unwrap_or_default()))
}

/// One disk's rates, bytes per second.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiskRate {
    pub name: String,
    pub read_bps: f64,
    pub write_bps: f64,
}

/// Rates between two readings `elapsed` seconds apart; a disk that was not
/// in the previous reading (just plugged in) starts at zero.
pub fn rates(prev: &[DiskCounters], now: &[DiskCounters], elapsed: f64) -> Vec<DiskRate> {
    let e = elapsed.max(1e-3);
    now.iter()
        .map(|d| match prev.iter().find(|p| p.name == d.name) {
            Some(p) => DiskRate {
                name: d.name.clone(),
                read_bps: d.read.saturating_sub(p.read) as f64 / e,
                write_bps: d.written.saturating_sub(p.written) as f64 / e,
            },
            None => DiskRate { name: d.name.clone(), ..Default::default() },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    const STATS: &str = "\
   8       0 sda 100 0 2000 0 50 0 1000 0 0 0 0 0 0 0 0 0 0
   8       1 sda1 90 0 1800 0 40 0 900 0 0 0 0 0 0 0 0 0 0
 259       0 nvme0n1 10 0 8 0 20 0 16 0 0 0 0 0 0 0 0 0 0
 252       0 zram0 5 0 40 0 5 0 40 0 0 0 0 0 0 0 0 0 0
   7       0 loop0 1 0 2 0 0 0 0 0 0 0 0 0 0 0 0 0 0
";

    #[test]
    fn only_physical_whole_disks() {
        let t = Tree::new("disk");
        t.file("proc/diskstats", STATS)
            .file("sys/block/sda/device/model", "x")
            .file("sys/block/nvme0n1/device/model", "x")
            .file("sys/block/zram0/size", "1")
            .file("sys/block/loop0/size", "1");
        let d = read(&t.root());
        assert_eq!(
            d,
            vec![
                DiskCounters { name: "sda".into(), read: 2000 * 512, written: 1000 * 512 },
                DiskCounters { name: "nvme0n1".into(), read: 8 * 512, written: 16 * 512 },
            ]
        );
    }

    #[test]
    fn rates_per_disk() {
        let a = vec![DiskCounters { name: "sda".into(), read: 1000, written: 0 }];
        let b = vec![
            DiskCounters { name: "sda".into(), read: 3000, written: 512 },
            DiskCounters { name: "sdb".into(), read: 9999, written: 9999 },
        ];
        let r = rates(&a, &b, 2.0);
        assert_eq!(r[0], DiskRate { name: "sda".into(), read_bps: 1000.0, write_bps: 256.0 });
        assert_eq!(r[1], DiskRate { name: "sdb".into(), read_bps: 0.0, write_bps: 0.0 }, "new disk: no bogus burst");
        assert!(parse_diskstats("garbage\n").is_empty());
    }
}
