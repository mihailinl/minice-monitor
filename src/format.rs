//! How numbers read on screen. Sizes use 1024 steps with the names people
//! expect (KB, MB, GB), as the mockup does: 32 GiB of RAM reads "31.2 GB" usable.

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

/// "28%" from 0.28; below 10 % one decimal ("9.5%"), as in the process table.
pub fn pct_fine(v: f32) -> String {
    let p = v * 100.0;
    if p < 9.95 { format!("{p:.1}%") } else { format!("{:.0}%", p.round()) }
}

/// "28%" from 0.28, whole numbers.
pub fn pct(v: f32) -> String {
    format!("{:.0}%", (v * 100.0).round())
}

/// "12.3 GB", "501 MB", "82 MB", "0 MB" (the mockup's fmtMem).
pub fn mem(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 0.95 * GB { format!("{:.1} GB", b / GB) } else { format!("{:.0} MB", b / MB) }
}

/// Just the number of GB with one decimal: "12.3".
pub fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / GB)
}

/// Whole or one-decimal GB for capacities: "16", "31.2".
pub fn gb_total(bytes: u64) -> String {
    let g = bytes as f64 / GB;
    if (g - g.round()).abs() < 0.05 { format!("{:.0}", g.round()) } else { format!("{g:.1}") }
}

/// Disk and network rates: "0", "435 KB/s", "20.3 MB/s", "1.2 GB/s".
pub fn rate(bps: f64) -> String {
    if bps < 0.05 * KB {
        "0".into()
    } else if bps < MB {
        format!("{:.0} KB/s", bps / KB)
    } else if bps < GB {
        format!("{:.1} MB/s", bps / MB)
    } else {
        format!("{:.1} GB/s", bps / GB)
    }
}

/// Network headline: always MB/s with one decimal below 1 GB/s ("0.3 MB/s").
pub fn rate_mb(bps: f64) -> String {
    if bps >= GB { format!("{:.1} GB/s", bps / GB) } else { format!("{:.1} MB/s", bps / MB) }
}

/// Totals: "18.4 GB", "512 MB".
pub fn total(bytes: u64) -> String {
    mem(bytes)
}

/// "2 d 7 h", "5 h 12 m", "12 m".
pub fn uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} m")
    } else {
        format!("{m} m")
    }
}

/// "5,184"
pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "8.9 · 4.9 · 4.1"
pub fn load(l: [f32; 3]) -> String {
    format!("{:.1} · {:.1} · {:.1}", l[0], l[1], l[2])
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
