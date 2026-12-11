//! Network traffic from `/proc/net/dev`, summed over physical interfaces
//! (those with a `device` link in sysfs: no loopback, bridges, VPN tunnels).
//! "Today" totals survive restarts of the monitor within one boot.

use super::{Root, text};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    pub rx: u64,
    pub tx: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iface {
    pub name: String,
    pub counters: Counters,
}

pub fn parse_dev(text: &str) -> Vec<Iface> {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            let v: Vec<u64> = rest.split_whitespace().map(|f| f.parse().unwrap_or(0)).collect();
            Some(Iface { name: name.trim().to_string(), counters: Counters { rx: *v.first()?, tx: *v.get(8)? } })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ethernet,
    WiFi,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Ethernet => "Ethernet",
            Kind::WiFi => "Wi-Fi",
        }
    }
}

pub fn is_physical(root: &Root, name: &str) -> bool {
    name != "lo" && root.sys(&format!("class/net/{name}/device")).exists()
}

pub fn kind(root: &Root, name: &str) -> Kind {
    if root.sys(&format!("class/net/{name}/wireless")).exists() { Kind::WiFi } else { Kind::Ethernet }
}

/// Physical interfaces only; returns their sum and the busiest one's kind.
pub fn physical_total(root: &Root, ifaces: &[Iface]) -> (Counters, Option<Kind>) {
    let mut sum = Counters::default();
    let mut busiest: Option<(&Iface, u64)> = None;
    for i in ifaces.iter().filter(|i| is_physical(root, &i.name)) {
        sum.rx += i.counters.rx;
        sum.tx += i.counters.tx;
        let t = i.counters.rx + i.counters.tx;
        if busiest.is_none_or(|(_, b)| t > b) {
            busiest = Some((i, t));
        }
    }
    (sum, busiest.map(|(i, _)| kind(root, &i.name)))
}

/// Remembers the counters at the start of the day so "today" is exact
/// within one boot, even across restarts of the monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Today {
    pub day: String,
    pub boot_id: String,
    pub base: Counters,
}

impl Today {
    pub fn parse(s: &str) -> Option<Today> {
        let mut f = s.split_whitespace();
        Some(Today {
            day: f.next()?.to_string(),
            boot_id: f.next()?.to_string(),
            base: Counters { rx: f.next()?.parse().ok()?, tx: f.next()?.parse().ok()? },
        })
    }

    pub fn serialize(&self) -> String {
        format!("{} {} {} {}\n", self.day, self.boot_id, self.base.rx, self.base.tx)
    }

    /// The baseline for `day`. `booted_today`: the counters started at zero today.
    pub fn resolve(saved: Option<Today>, day: &str, boot_id: &str, booted_today: bool, now: Counters) -> Today {
        match saved {
            Some(t) if t.day == day && t.boot_id == boot_id && t.base.rx <= now.rx && t.base.tx <= now.tx => t,
            _ => Today {
                day: day.to_string(),
                boot_id: boot_id.to_string(),
                base: if booted_today { Counters::default() } else { now },
            },
        }
    }

    pub fn totals(&self, now: Counters) -> Counters {
        Counters { rx: now.rx.saturating_sub(self.base.rx), tx: now.tx.saturating_sub(self.base.tx) }
    }
}

pub fn state_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("minice-monitor/net-today"))
}

pub fn boot_id(root: &Root) -> String {
    text::read(&root.proc("sys/kernel/random/boot_id")).map(|s| s.trim().to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    const DEV: &str = "Inter-|   Receive                                                |  Transmit\n \
face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n\
    lo: 1000      10    0    0    0     0          0         0     1000      10    0    0    0     0       0          0\n\
enp5s0: 5000000   100    0    0    0     0          0         0   300000     50    0    0    0     0       0          0\n\
wlan0: 200   2    0    0    0     0          0         0   100     1    0    0    0     0       0          0\n\
awg0: 999999 1 0 0 0 0 0 0 999999 1 0 0 0 0 0 0\n";

    #[test]
    fn parses_rx_tx() {
        let v = parse_dev(DEV);
        assert_eq!(v.len(), 4);
        assert_eq!(v[1], Iface { name: "enp5s0".into(), counters: Counters { rx: 5_000_000, tx: 300_000 } });
    }

    #[test]
    fn sums_only_physical_and_names_busiest() {
        let t = Tree::new("net");
        t.file("sys/class/net/enp5s0/device/vendor", "x")
            .file("sys/class/net/wlan0/device/vendor", "x")
            .file("sys/class/net/wlan0/wireless/x", "")
            .file("sys/class/net/awg0/type", "65534");
        let (sum, kind) = physical_total(&t.root(), &parse_dev(DEV));
        assert_eq!(sum, Counters { rx: 5_000_200, tx: 300_100 });
        assert_eq!(kind, Some(Kind::Ethernet));
        let (none, k) = physical_total(&Tree::new("nonet").root(), &parse_dev(DEV));
        assert_eq!((none, k), (Counters::default(), None));
    }

    #[test]
    fn today_baseline_rules() {
        let now = Counters { rx: 500, tx: 50 };
        let saved = Today { day: "2026-12-11".into(), boot_id: "b1".into(), base: Counters { rx: 100, tx: 10 } };
        let same = Today::resolve(Some(saved.clone()), "2026-12-11", "b1", false, now);
        assert_eq!(same.totals(now), Counters { rx: 400, tx: 40 });
        let new_day = Today::resolve(Some(saved.clone()), "2026-12-12", "b1", false, now);
        assert_eq!(new_day.totals(now), Counters::default());
        let rebooted_today = Today::resolve(Some(saved.clone()), "2026-12-11", "b2", true, now);
        assert_eq!(rebooted_today.totals(now), now);
        assert_eq!(Today::parse(&saved.serialize()), Some(saved));
        assert_eq!(Today::parse("garbage"), None);
    }
}
