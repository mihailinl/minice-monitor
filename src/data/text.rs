//! Small helpers for reading kernel text files.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Reads a whole file into `buf` (cleared first). Returns false when it cannot be read.
pub fn read_into(path: &Path, buf: &mut String) -> bool {
    buf.clear();
    match File::open(path) {
        Ok(mut f) => f.read_to_string(buf).is_ok(),
        Err(_) => false,
    }
}

pub fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// A trimmed single-value file parsed as a number.
pub fn read_num<T: std::str::FromStr>(path: &Path) -> Option<T> {
    read(path)?.trim().parse().ok()
}

/// `key:   value unit` lines (meminfo, fdinfo). Returns the first number after the key.
pub fn field_u64(text: &str, key: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            if let Some(rest) = rest.strip_prefix(':') {
                return rest.split_whitespace().next()?.parse().ok();
            }
        }
    }
    None
}

/// Parses sizes such as `98304K`, `32M`, `1024` (bytes).
pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let (num, mul) = match s.as_bytes().last()? {
        b'K' | b'k' => (&s[..s.len() - 1], 1024),
        b'M' | b'm' => (&s[..s.len() - 1], 1024 * 1024),
        b'G' | b'g' => (&s[..s.len() - 1], 1024 * 1024 * 1024),
        _ => (s, 1),
    };
    num.trim().parse::<u64>().ok().map(|n| n * mul)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("98304K"), Some(98304 * 1024));
        assert_eq!(parse_size("32M\n"), Some(32 << 20));
        assert_eq!(parse_size("512"), Some(512));
        assert_eq!(parse_size("x"), None);
    }

    #[test]
    fn fields() {
        let t = "MemTotal:       96393008 kB\nMemFree:  12 kB\n";
        assert_eq!(field_u64(t, "MemTotal"), Some(96393008));
        assert_eq!(field_u64(t, "MemFree"), Some(12));
        assert_eq!(field_u64(t, "Mem"), None);
    }
}
