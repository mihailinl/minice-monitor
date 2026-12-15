//! How numbers read on screen. Sizes use 1024 steps with the names people
//! expect (KB, MB, GB), as the mockup does: 32 GiB of RAM reads "31.2 GB" usable.
//! In Russian: КБ, МБ, ГБ, a decimal comma, ч / мин / с, "9 дек" (glass `i18n`).

use crate::lang::{decimal, lang, tr, trf};
use minice_glass::i18n;

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

/// "28%" from 0.28; below 10 % one decimal ("9.5%"), as in the process table.
pub fn pct_fine(v: f32) -> String {
    let p = v * 100.0;
    if p < 9.95 { decimal(format!("{p:.1}%")) } else { format!("{:.0}%", p.round()) }
}

/// "28%" from 0.28, whole numbers.
pub fn pct(v: f32) -> String {
    format!("{:.0}%", (v * 100.0).round())
}

/// "12.3 GB", "501 MB", "82 MB", "0 MB" (the mockup's fmtMem).
pub fn mem(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 0.95 * GB { format!("{} {}", decimal(format!("{:.1}", b / GB)), unit(3)) } else { format!("{:.0} {}", b / MB, unit(2)) }
}

/// Just the number of GB with one decimal: "12.3".
pub fn gb(bytes: u64) -> String {
    decimal(format!("{:.1}", bytes as f64 / GB))
}

/// KB, MB, GB… by power of 1024 (КБ, МБ, ГБ in Russian).
pub fn unit(power: usize) -> &'static str {
    i18n::bytes_unit(lang(), power)
}

/// "MB/s" ("МБ/с").
pub fn per_second(power: usize) -> String {
    trf("{unit}/s", &[("unit", unit(power))])
}

/// Whole or one-decimal GB for capacities: "16", "31.2".
pub fn gb_total(bytes: u64) -> String {
    let g = bytes as f64 / GB;
    if (g - g.round()).abs() < 0.05 { format!("{:.0}", g.round()) } else { decimal(format!("{g:.1}")) }
}

/// Disk and network rates: "0", "435 KB/s", "20.3 MB/s", "1.2 GB/s".
pub fn rate(bps: f64) -> String {
    if bps < 0.05 * KB {
        "0".into()
    } else if bps < MB {
        format!("{:.0} {}", bps / KB, per_second(1))
    } else if bps < GB {
        format!("{} {}", decimal(format!("{:.1}", bps / MB)), per_second(2))
    } else {
        format!("{} {}", decimal(format!("{:.1}", bps / GB)), per_second(3))
    }
}

/// Network headline: always MB/s with one decimal below 1 GB/s ("0.3 MB/s").
pub fn rate_mb(bps: f64) -> String {
    if bps >= GB {
        format!("{} {}", decimal(format!("{:.1}", bps / GB)), per_second(3))
    } else {
        format!("{} {}", decimal(format!("{:.1}", bps / MB)), per_second(2))
    }
}

/// Totals: "18.4 GB", "512 MB".
pub fn total(bytes: u64) -> String {
    mem(bytes)
}

/// "2 d 7 h", "5 h 12 m", "12 m".
pub fn uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    let n = |v: u64| v.to_string();
    if d > 0 {
        trf("{d} d {h} h", &[("d", &n(d)), ("h", &n(h))])
    } else if h > 0 {
        trf("{h} h {m} m", &[("h", &n(h)), ("m", &n(m))])
    } else {
        trf("{m} m", &[("m", &n(m))])
    }
}

/// CPU time: "4.2 s", "12 m 3 s", "2 h 5 m".
pub fn cpu_time(secs: f64) -> String {
    let whole = secs as u64;
    if secs < 60.0 {
        trf("{s} s", &[("s", &decimal(format!("{secs:.1}")))])
    } else if whole < 3600 {
        trf("{m} m {s} s", &[("m", &(whole / 60).to_string()), ("s", &(whole % 60).to_string())])
    } else {
        trf("{h} h {m} m", &[("h", &(whole / 3600).to_string()), ("m", &(whole / 60 % 60).to_string())])
    }
}

/// When something started: "09:12" today, else "Dec 9, 09:12", with how long
/// ago: "09:12 · 3 h 4 m ago". `now` and `at` are seconds since the epoch.
pub fn started(at: u64, now: u64) -> String {
    let (day_at, clock) = local(at);
    let (day_now, _) = local(now);
    let when = if day_at == day_now { clock } else { format!("{}, {clock}", day_label(at)) };
    let ago = now.saturating_sub(at);
    if ago < 60 { format!("{when} · {}", tr("just now")) } else { format!("{when} · {}", trf("{time} ago", &[("time", &uptime(ago))])) }
}

/// A table cell for a start time: "09:12" today, else "Dec 9".
pub fn started_short(at: u64, now: u64) -> String {
    let (day_at, clock) = local(at);
    if day_at == local(now).0 { clock } else { day_label(at) }
}

/// (day of the epoch in local time, "HH:MM").
fn local(t: u64) -> ((i32, i32), String) {
    // SAFETY: localtime_r writes into a local struct.
    unsafe {
        let tt = t as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&tt, &mut tm).is_null() {
            return ((0, 0), String::new());
        }
        ((tm.tm_year, tm.tm_yday), format!("{:02}:{:02}", tm.tm_hour, tm.tm_min))
    }
}

fn day_label(t: u64) -> String {
    // SAFETY: as in `local`.
    unsafe {
        let tt = t as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&tt, &mut tm).is_null() {
            return String::new();
        }
        i18n::day_month(lang(), tm.tm_mday as u32, tm.tm_mon.clamp(0, 11) as usize)
    }
}

/// "5,184" ("5 184" in Russian)
pub fn count(n: u64) -> String {
    i18n::group_thousands(lang(), n)
}

/// "8.9 · 4.9 · 4.1"
pub fn load(l: [f32; 3]) -> String {
    decimal(format!("{:.1} · {:.1} · {:.1}", l[0], l[1], l[2]))
}

/// A round axis maximum at or above `v`: 1, 2, 5 × 10^n.
pub fn nice_ceil(v: f64) -> f64 {
    if v <= 0.0 {
        return 1.0;
    }
    let exp = v.log10().floor();
    let base = 10f64.powf(exp);
    for m in [1.0, 2.0, 5.0, 10.0] {
        if v <= m * base * 1.000_001 {
            return m * base;
        }
    }
    10.0 * base
}

/// A round axis maximum for a rate in bytes/s, round in the unit it is shown
/// in: 500 KB/s, 1 MB/s, 2 MB/s, 5 MB/s, 10 MB/s…
pub fn nice_rate_ceil(bps: f64) -> f64 {
    // Above 500 KB/s the next round step is 1 MB/s, not "1000 KB/s".
    if bps > KB * 500.0 { nice_ceil(bps / MB) * MB } else { nice_ceil(bps / KB) * KB }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages() {
        assert_eq!(pct(0.28), "28%");
        assert_eq!(pct_fine(0.095), "9.5%");
        assert_eq!(pct_fine(0.0), "0.0%");
        assert_eq!(pct_fine(0.1234), "12%");
    }

    #[test]
    fn sizes_and_rates() {
        assert_eq!(mem((12.3 * GB) as u64), "12.3 GB");
        assert_eq!(mem((501.0 * MB) as u64), "501 MB");
        assert_eq!(mem((0.96 * GB) as u64), "1.0 GB");
        assert_eq!(gb_total((16.0 * GB) as u64), "16");
        assert_eq!(gb_total((31.2 * GB) as u64), "31.2");
        assert_eq!(rate(0.0), "0");
        assert_eq!(rate(435.0 * KB), "435 KB/s");
        assert_eq!(rate(20.3 * MB), "20.3 MB/s");
        assert_eq!(rate_mb(0.3 * MB), "0.3 MB/s");
    }

    #[test]
    fn words() {
        assert_eq!(uptime(2 * 86400 + 7 * 3600 + 120), "2 d 7 h");
        assert_eq!(uptime(5 * 3600 + 12 * 60), "5 h 12 m");
        assert_eq!(uptime(59), "0 m");
        assert_eq!(count(5184), "5,184");
        assert_eq!(count(412), "412");
        assert_eq!(count(1234567), "1,234,567");
        assert_eq!(load([8.94, 4.9, 4.1]), "8.9 · 4.9 · 4.1");
        assert_eq!(cpu_time(4.24), "4.2 s");
        assert_eq!(cpu_time(723.0), "12 m 3 s");
        assert_eq!(cpu_time(7500.0), "2 h 5 m");
    }

    #[test]
    fn start_times() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let (_, clock) = local(now);
        assert_eq!(started(now, now), format!("{clock} · just now"));
        let old = started(now - 40 * 86400, now);
        assert!(old.contains(", ") && old.ends_with("40 d 0 h ago"), "{old}");
        assert_eq!(started_short(now, now), clock, "today: the clock");
        let day = started_short(now - 40 * 86400, now);
        assert!(!day.contains(':') && day.contains(' '), "{day}");
    }

    #[test]
    fn russian() {
        i18n::scoped(i18n::Lang::Ru, || {
            assert_eq!(pct_fine(0.095), "9,5%");
            assert_eq!(mem((12.3 * GB) as u64), "12,3 ГБ");
            assert_eq!(mem((501.0 * MB) as u64), "501 МБ");
            assert_eq!(gb_total((31.2 * GB) as u64), "31,2");
            assert_eq!(rate(435.0 * KB), "435 КБ/с");
            assert_eq!(rate(20.3 * MB), "20,3 МБ/с");
            assert_eq!(rate_mb(0.3 * MB), "0,3 МБ/с");
            assert_eq!(uptime(2 * 86400 + 7 * 3600 + 120), "2 д 7 ч");
            assert_eq!(uptime(5 * 3600 + 12 * 60), "5 ч 12 мин");
            assert_eq!(cpu_time(4.24), "4,2 с");
            assert_eq!(cpu_time(723.0), "12 мин 3 с");
            assert_eq!(count(5184), "5\u{a0}184");
            assert_eq!(load([8.94, 4.9, 4.1]), "8,9 · 4,9 · 4,1");
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            assert!(started(now, now).ends_with(" · только что"));
            assert!(started(now - 40 * 86400, now).ends_with("40 д 0 ч назад"));
        });
    }

    #[test]
    fn axis() {
        assert_eq!(nice_ceil(0.0), 1.0);
        assert_eq!(nice_ceil(7.3), 10.0);
        assert_eq!(nice_ceil(10.0), 10.0);
        assert_eq!(nice_ceil(1.4e6), 2e6);
        assert_eq!(nice_ceil(4.2e3), 5e3);
        assert_eq!(nice_rate_ceil(1.4 * MB), 2.0 * MB);
        assert_eq!(nice_rate_ceil(300.0 * KB), 500.0 * KB);
        assert_eq!(nice_rate_ceil(700.0 * KB), MB);
    }
}
