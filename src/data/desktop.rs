//! Application names and icons from `.desktop` files, and icon files from
//! icon themes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// File name without `.desktop`, e.g. `org.kde.konsole`.
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// File name of the program in `Exec` (or `TryExec`).
    pub exec: Option<String>,
    pub wm_class: Option<String>,
    pub terminal_emulator: bool,
}

pub fn parse(id: &str, text: &str) -> Option<Entry> {
    let mut e = Entry { id: id.to_string(), ..Default::default() };
    let mut in_main = false;
    let mut try_exec = None;
    let mut hidden = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "Name" => e.name = v.to_string(),
            "Icon" if !v.is_empty() => e.icon = Some(v.to_string()),
            "Exec" => e.exec = exec_program(v),
            "TryExec" => try_exec = exec_program(v),
            "StartupWMClass" => e.wm_class = Some(v.to_string()),
            "Categories" => e.terminal_emulator = v.split(';').any(|c| c == "TerminalEmulator"),
            "Hidden" => hidden = v == "true",
            "Type" if v != "Application" => return None,
            _ => {}
        }
    }
    if hidden || e.name.is_empty() {
        return None;
    }
    let wrapper = |x: &str| matches!(x, "flatpak" | "env" | "sh" | "bash" | "dash" | "zsh" | "fish" | "python3" | "python");
    if e.exec.as_deref().is_none_or(wrapper) {
        e.exec = try_exec.filter(|x| !wrapper(x));
    }
    Some(e)
}

/// The program's file name in an `Exec` line, skipping `env VAR=x` prefixes.
fn exec_program(v: &str) -> Option<String> {
    let mut words = v.split_whitespace().map(|w| w.trim_matches('"'));
    let mut w = words.next()?;
    if w == "env" || w.ends_with("/env") {
        w = words.find(|w| !w.contains('=') && !w.starts_with('-'))?;
    }
    if w == "flatpak" {
        // flatpak run [--opts] app.id ...
        w = words.filter(|w| !w.starts_with('-') && *w != "run").next()?;
        return Some(w.to_string());
    }
    Some(Path::new(w).file_name()?.to_string_lossy().into_owned())
}

/// All applications, looked up by id, program or window class.
#[derive(Debug, Default)]
pub struct Index {
    entries: Vec<Entry>,
    by_key: HashMap<String, usize>,
}

impl Index {
    pub fn from_entries(entries: Vec<Entry>) -> Self {
        let mut by_key = HashMap::new();
        // Earlier directories win (user overrides system), so insert in reverse.
        for (i, e) in entries.iter().enumerate().rev() {
            let id = e.id.to_lowercase();
            by_key.insert(id.clone(), i);
            if let Some(last) = id.rsplit('.').next() {
                by_key.entry(last.to_string()).or_insert(i);
            }
            if let Some(x) = &e.exec {
                by_key.entry(x.to_lowercase()).or_insert(i);
            }
            if let Some(c) = &e.wm_class {
                by_key.entry(c.to_lowercase()).or_insert(i);
            }
        }
        Index { entries, by_key }
    }

    pub fn load(dirs: &[PathBuf]) -> Self {
        let mut entries = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for d in dirs {
            let Ok(rd) = std::fs::read_dir(d) else { continue };
            let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            files.sort();
            for f in files {
                let Some(id) = f.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".desktop")) else {
                    continue;
                };
                if !seen.insert(id.to_string()) {
                    continue;
                }
                if let Some(e) = std::fs::read_to_string(&f).ok().and_then(|t| parse(id, &t)) {
                    entries.push(e);
                }
            }
        }
        Index::from_entries(entries)
    }

    pub fn find(&self, key: &str) -> Option<&Entry> {
        self.by_key.get(&key.to_lowercase()).map(|&i| &self.entries[i])
    }

    pub fn is_terminal(&self, program: &str) -> bool {
        self.find(program).is_some_and(|e| e.terminal_emulator)
    }
}

/// `$XDG_DATA_HOME` then `$XDG_DATA_DIRS`, plus Flatpak exports.
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut v = vec![
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")),
        home.join(".local/share/flatpak/exports/share"),
    ];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let sys = if sys.is_empty() { "/usr/local/share:/usr/share".to_string() } else { sys };
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v.push("/var/lib/flatpak/exports/share".into());
    let mut out = Vec::new();
    for d in v {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

pub fn application_dirs() -> Vec<PathBuf> {
    data_dirs().into_iter().map(|d| d.join("applications")).collect()
}

/// Finds an icon file: an absolute path as is, else the theme, its
/// fallback `breeze`/`Adwaita`, `hicolor`, then `pixmaps`. Prefers SVG, then
/// the PNG size closest above 32.
pub fn find_icon(name: &str, theme: Option<&str>, dirs: &[PathBuf]) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Path::new(name).exists().then(|| name.into());
    }
    let mut themes: Vec<&str> = Vec::new();
    themes.extend(theme);
    for t in ["breeze-dark", "breeze", "Adwaita", "hicolor"] {
        if !themes.contains(&t) {
            themes.push(t);
        }
    }
    const SIZES: [&str; 9] = ["scalable", "48x48", "48", "64x64", "64", "32x32", "32", "128x128", "256x256"];
    const KINDS: [&str; 3] = ["apps", "categories", "devices"];
    for t in &themes {
        for d in dirs {
            let base = d.join("icons").join(t);
            if !base.is_dir() {
                continue;
            }
            for size in SIZES {
                for kind in KINDS {
                    for (a, b) in [(size, kind), (kind, size)] {
                        let dir = base.join(a).join(b);
                        for ext in ["svg", "png"] {
                            let p = dir.join(format!("{name}.{ext}"));
                            if p.exists() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
    }
    for d in dirs {
        for ext in ["svg", "png"] {
            let p = d.join("pixmaps").join(format!("{name}.{ext}"));
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// The icon theme from `kdeglobals` `[Icons] Theme=`.
pub fn kde_icon_theme(kdeglobals: &str) -> Option<String> {
    let mut in_icons = false;
    for line in kdeglobals.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_icons = line == "[Icons]";
        } else if in_icons {
            if let Some(v) = line.strip_prefix("Theme=") {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    #[test]
    fn parses_main_group_only() {
        let t = "[Desktop Entry]\nType=Application\nName=Konsole\nName[ru]=Консоль\nIcon=utilities-terminal\n\
Exec=konsole\nCategories=Qt;KDE;System;TerminalEmulator;\n\n[Desktop Action NewWindow]\nName=Open a New Window\nExec=konsole --new\n";
        let e = parse("org.kde.konsole", t).unwrap();
        assert_eq!(e.name, "Konsole");
        assert_eq!(e.icon.as_deref(), Some("utilities-terminal"));
        assert_eq!(e.exec.as_deref(), Some("konsole"));
        assert!(e.terminal_emulator);
        assert!(parse("x", "[Desktop Entry]\nType=Link\nName=X\n").is_none());
        assert!(parse("x", "[Desktop Entry]\nName=X\nHidden=true\n").is_none());
        // A shell wrapper is not the program: it must not claim every `sh`.
        let w = parse("scrcpy", "[Desktop Entry]\nName=scrcpy\nExec=sh -c \"scrcpy\"\n").unwrap();
        assert_eq!(w.exec, None);
    }

    #[test]
    fn exec_variants() {
        assert_eq!(exec_program("/usr/bin/brave-browser-stable %U").as_deref(), Some("brave-browser-stable"));
        assert_eq!(exec_program("env GDK_BACKEND=x11 /opt/app/bin/thing --flag").as_deref(), Some("thing"));
        assert_eq!(
            exec_program("/usr/bin/flatpak run --branch=stable --command=discord com.discordapp.Discord").as_deref(),
            Some("flatpak")
        );
        assert_eq!(exec_program("flatpak run --branch=stable com.discordapp.Discord").as_deref(), Some("com.discordapp.Discord"));
    }

    #[test]
    fn index_lookup_by_id_suffix_exec_and_class() {
        let ix = Index::from_entries(vec![
            Entry { id: "org.kde.konsole".into(), name: "Konsole".into(), exec: Some("konsole".into()), ..Default::default() },
            Entry {
                id: "brave-browser".into(),
                name: "Brave".into(),
                exec: Some("brave-browser-stable".into()),
                wm_class: Some("brave-browser".into()),
                ..Default::default()
            },
        ]);
        assert_eq!(ix.find("org.kde.konsole").unwrap().name, "Konsole");
        assert_eq!(ix.find("KONSOLE").unwrap().name, "Konsole");
        assert_eq!(ix.find("brave-browser-stable").unwrap().name, "Brave");
        assert!(ix.find("nothing").is_none());
    }

    #[test]
    fn user_entry_overrides_system() {
        let t = Tree::new("desk");
        t.file("user/a.desktop", "[Desktop Entry]\nName=Mine\n").file("sys/a.desktop", "[Desktop Entry]\nName=System\n");
        let ix = Index::load(&[t.dir.join("user"), t.dir.join("sys")]);
        assert_eq!(ix.find("a").unwrap().name, "Mine");
    }

    #[test]
    fn icon_lookup_order() {
        let t = Tree::new("icons");
        t.file("share/icons/hicolor/48x48/apps/foo.png", "")
            .file("share/icons/Papirus/64x64/apps/foo.svg", "")
            .file("share/pixmaps/bar.png", "");
        let dirs = [t.dir.join("share")];
        assert!(find_icon("foo", Some("Papirus"), &dirs).unwrap().ends_with("Papirus/64x64/apps/foo.svg"));
        assert!(find_icon("foo", None, &dirs).unwrap().ends_with("hicolor/48x48/apps/foo.png"));
        assert!(find_icon("bar", None, &dirs).unwrap().ends_with("pixmaps/bar.png"));
        assert!(find_icon("none", None, &dirs).is_none());
        assert_eq!(kde_icon_theme("[General]\nX=1\n[Icons]\nTheme=Papirus-Dark\n").as_deref(), Some("Papirus-Dark"));
    }
}
