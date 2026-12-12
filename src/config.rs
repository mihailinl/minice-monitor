//! The app's settings file: `$XDG_CONFIG_HOME/minice-monitor/settings.conf`
//! (else `~/.config/…`), `key = value` lines. Unknown keys are kept when a
//! value is saved, so an older or newer Monitor can share the file.

use std::path::{Path, PathBuf};

pub fn dir() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(base.join("minice-monitor"))
}

pub fn file() -> Option<PathBuf> {
    dir().map(|d| d.join("settings.conf"))
}

/// The value of `key` in the settings text.
pub fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim())
    })
}

/// The settings text with `key` set to `value` (replaced in place, or added).
pub fn set(text: &str, key: &str, value: &str) -> String {
    let mut out = String::with_capacity(text.len() + key.len() + value.len() + 4);
    let mut done = false;
    for l in text.lines() {
        let is_key = l.split_once('=').is_some_and(|(k, _)| k.trim() == key);
        if is_key {
            if !done {
                out.push_str(&format!("{key} = {value}\n"));
                done = true;
            }
        } else {
            out.push_str(l);
            out.push('\n');
        }
    }
    if !done {
        out.push_str(&format!("{key} = {value}\n"));
    }
    out
}

pub fn load(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    get(&text, key).map(String::from)
}

/// Saves one value, keeping the rest of the file; written to a temporary
/// file and renamed, so a crash never leaves half a file.
pub fn save(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("conf.tmp");
    std::fs::write(&tmp, set(&old, key, value))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_and_set_keep_other_lines() {
        let t = "# Monitor\ncolumns = cpu,memory\nother=1\n";
        assert_eq!(get(t, "columns"), Some("cpu,memory"));
        assert_eq!(get(t, "other"), Some("1"));
        assert_eq!(get(t, "missing"), None);
        let t2 = set(t, "columns", "cpu,swap");
        assert_eq!(t2, "# Monitor\ncolumns = cpu,swap\nother=1\n");
        assert_eq!(set("", "a", "b"), "a = b\n");
        assert_eq!(set("a = 1\na = 2\n", "a", "3"), "a = 3\n", "a duplicate key collapses into one");
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("mm-config-{}", std::process::id()));
        let f = dir.join("sub/settings.conf");
        save(&f, "columns", "cpu").unwrap();
        save(&f, "sort", "cpu").unwrap();
        save(&f, "columns", "cpu,swap").unwrap();
        assert_eq!(load(&f, "columns").as_deref(), Some("cpu,swap"));
        assert_eq!(load(&f, "sort").as_deref(), Some("cpu"));
        assert!(!f.with_extension("conf.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
