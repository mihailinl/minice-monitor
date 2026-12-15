//! Memory and swap per app, and the system's swap.
//!
//! Linux has no swap priority per process, but cgroup v2 limits swap and
//! protects memory per cgroup, and every app the desktop starts runs in a
//! systemd user unit of its own (`app-<id>-<random>.scope`, or
//! `app-<id>@<random>.service`). The user manager has the memory controller
//! delegated, so no root is needed:
//!
//! - now: `systemctl --user set-property --runtime <unit> MemorySwapMax=0 MemoryLow=2G`
//!   (lasts until the app closes);
//! - always: a prefix drop-in, `~/.config/systemd/user/app-<id>-.scope.d/50-minice-monitor.conf`,
//!   which applies to every later launch, then `systemctl --user daemon-reload`.
//!
//! Monitor edits or removes only drop-ins it wrote: files named [`OWN_FILE`]
//! whose first line is [`HEADER`]. Any other drop-in (one written by hand,
//! like a `50-no-swap.conf`) is shown, never touched.

use super::apps::{App, Key};
use super::{Root, text};
use crate::lang::{tr, trf, trk};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const OWN_FILE: &str = "50-minice-monitor.conf";
pub const HEADER: &str = "# Written by Minice Monitor (Memory & swap).";

/// "Protect memory" choices: (label, bytes, systemd value).
pub const PROTECT: [(&str, u64, &str); 5] = [
    (trk!("Off"), 0, "0"),
    (trk!("512 MB"), 512 << 20, "512M"),
    (trk!("1 GB"), 1 << 30, "1G"),
    (trk!("2 GB"), 2 << 30, "2G"),
    (trk!("4 GB"), 4 << 30, "4G"),
];

// ---------------------------------------------------------------------------
// The system's swap (read-only: changing it needs root).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapDevice {
    /// `/dev/zram0`, `/swap/swapfile`
    pub name: String,
    /// `partition` or `file`
    pub kind: String,
    pub size: u64,
    pub used: u64,
    /// Higher is used first.
    pub priority: i32,
}

impl SwapDevice {
    pub fn is_zram(&self) -> bool {
        self.name.rsplit('/').next().is_some_and(|n| n.starts_with("zram"))
    }
}

/// `/proc/swaps`: a header line, then name, type, size and used (KiB), priority.
pub fn parse_swaps(s: &str) -> Vec<SwapDevice> {
    s.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 5 {
                return None;
            }
            Some(SwapDevice {
                name: f[0].replace("\\040", " "),
                kind: f[1].to_string(),
                size: f[2].parse::<u64>().ok()? * 1024,
                used: f[3].parse::<u64>().ok()? * 1024,
                priority: f[4].parse().ok()?,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemSwap {
    pub devices: Vec<SwapDevice>,
    pub swappiness: Option<u32>,
}

pub fn read_system(root: &Root) -> SystemSwap {
    SystemSwap {
        devices: parse_swaps(&text::read(&root.proc("swaps")).unwrap_or_default()),
        swappiness: text::read_num(&root.proc("sys/vm/swappiness")),
    }
}

/// The commands that change what the summary shows. They need root, so
/// Monitor only shows them, never runs them.
pub const SWAPPINESS_HINT: &str = "sudo sysctl vm.swappiness=N";
pub const PRIORITY_HINT: &str = "sudo swapon --priority=N <device>";

// ---------------------------------------------------------------------------
// Which unit an app's memory settings go to.

/// The app's own systemd user unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppUnit {
    /// `app-flatpak-com.discordapp.Discord-27404652.scope`
    pub unit: String,
    /// Its cgroup path, `/user.slice/…/app.slice/<unit>`.
    pub cgroup: String,
}

/// The unit that memory settings for `app` would change, or why there is
/// none: settings need a unit of the app's own in the user's manager.
pub fn app_unit(app: &App, my_uid: u32) -> Result<AppUnit, &'static str> {
    let first = app.procs.first().ok_or(tr("The app has ended."))?;
    if app.procs.iter().any(|p| p.fixed.uid != my_uid) {
        return Err(tr("It runs as another user: only an administrator can change its memory settings."));
    }
    let unit = match &app.key {
        Key::Unit(u) => u,
        Key::Command(_) => {
            return Err(tr("It runs inside its terminal's scope: a setting would apply to the whole terminal. \
                Start it as an app of its own to set it."));
        }
        Key::Tree(..) => return Err(tr("It has no app scope of its own (it was not started as an app by the desktop).")),
    };
    let manager = format!("/user@{my_uid}.service/");
    let cgroup = &first.fixed.cgroup;
    if !cgroup.contains(&manager) {
        return Err(tr("A system service: its memory settings need administrator rights."));
    }
    if !unit.starts_with("app-") {
        return Err(tr("Part of the desktop session, not an app: only apps started from the desktop get an app scope."));
    }
    if app.procs.iter().any(|p| p.fixed.cgroup != *cgroup) || !cgroup.ends_with(&format!("/{unit}")) {
        return Err(tr("Its processes are spread over several scopes."));
    }
    Ok(AppUnit { unit: unit.clone(), cgroup: cgroup.clone() })
}

/// The unit's type: `scope` or `service`.
fn unit_kind(unit: &str) -> Option<&'static str> {
    if unit.ends_with(".scope") {
        Some("scope")
    } else if unit.ends_with(".service") {
        Some("service")
    } else {
        None
    }
}

/// A random part systemd or the launcher added to the name: digits, or
/// hex with a digit in it, at least 3 long.
fn is_random(part: &str) -> bool {
    part.len() >= 3 && part.bytes().all(|b| b.is_ascii_hexdigit()) && part.bytes().any(|b| b.is_ascii_digit())
}

/// The drop-in directory that applies to every launch of the app behind
/// `unit`: the name without its random part, ending in `-` (systemd's prefix
/// drop-ins), or the template's for an instance:
/// `app-flatpak-com.discordapp.Discord-123.scope` → `app-flatpak-com.discordapp.Discord-.scope.d`,
/// `app-org.kde.dolphin@a1b2.service` → `app-org.kde.dolphin@.service.d`.
pub fn dropin_dir_name(unit: &str) -> Option<String> {
    let kind = unit_kind(unit)?;
    let stem = &unit[..unit.len() - kind.len() - 1];
    if stem.is_empty() {
        return None;
    }
    if let Some((head, _instance)) = stem.split_once('@') {
        return (!head.is_empty()).then(|| format!("{head}@.{kind}.d"));
    }
    match stem.rsplit_once('-') {
        Some((head, tail)) if !head.is_empty() && is_random(tail) => Some(format!("{head}-.{kind}.d")),
        _ => Some(format!("{stem}.{kind}.d")),
    }
}

/// How the drop-in directory reads in words: `app-flatpak-com.discordapp.Discord-*.scope`.
pub fn dropin_pattern(dir_name: &str) -> String {
    let unit = dir_name.trim_end_matches(".d");
    match unit.rsplit_once('.') {
        Some((stem, kind)) if stem.ends_with('-') || stem.ends_with('@') => format!("{stem}*.{kind}"),
        _ => unit.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Settings and Monitor's drop-in.

/// What Monitor sets for an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// MemorySwapMax=0: none of it is swapped out.
    pub keep_in_ram: bool,
    /// MemoryLow in bytes (0 = off): reclaim takes from others first.
    pub protect: u64,
}

impl Settings {
    /// The systemd assignments, `MemorySwapMax=0 MemoryLow=2G`; a setting that
    /// is off goes back to the default (`infinity`, `0`).
    pub fn assignments(self) -> Vec<String> {
        vec![
            format!("MemorySwapMax={}", if self.keep_in_ram { "0" } else { "infinity" }),
            format!("MemoryLow={}", systemd_size(self.protect)),
        ]
    }
}

/// Bytes as systemd writes them: `2G`, `512M`, or plain bytes.
pub fn systemd_size(b: u64) -> String {
    if b == 0 {
        "0".into()
    } else if b.is_multiple_of(1 << 30) {
        format!("{}G", b >> 30)
    } else if b.is_multiple_of(1 << 20) {
        format!("{}M", b >> 20)
    } else {
        b.to_string()
    }
}

/// Monitor's drop-in for the app called `name`. The name goes into a
/// comment, so it is cut to one line without control characters: a name
/// taken from a command line (`python3 -c "…"`) can hold newlines, and a
/// second line would be read as settings.
pub fn dropin_text(name: &str, dir_name: &str, s: Settings) -> String {
    let section = if dir_name.contains(".service.d") { "Service" } else { "Scope" };
    let name: String = name.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect();
    let mut out = format!(
        "{HEADER}\n# {name}: every launch of {}. Monitor edits or removes only files that start with the line above.\n[{section}]\n",
        dropin_pattern(dir_name)
    );
    for a in s.assignments() {
        out.push_str(&a);
        out.push('\n');
    }
    out
}

pub fn is_ours(text: &str) -> bool {
    text.lines().next().is_some_and(|l| l.trim_end() == HEADER)
}

/// `MemorySwapMax=` and `MemoryLow=` in a drop-in (the last of each wins),
/// as (swap max: `None` = not set, `Some(None)` = infinity; low).
pub fn parse_memory_lines(text: &str) -> (Option<Option<u64>>, Option<u64>) {
    let (mut swap, mut low) = (None, None);
    for l in text.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("MemorySwapMax=") {
            swap = Some(parse_limit(v));
        } else if let Some(v) = l.strip_prefix("MemoryLow=") {
            low = Some(parse_limit(v).unwrap_or(0));
        }
    }
    (swap, low)
}

/// Settings stored in one of Monitor's drop-ins; `None` for anyone else's.
pub fn parse_own(text: &str) -> Option<Settings> {
    if !is_ours(text) {
        return None;
    }
    let (swap, low) = parse_memory_lines(text);
    Some(Settings { keep_in_ram: swap == Some(Some(0)), protect: low.unwrap_or(0) })
}

/// A limit as systemd shows or takes it: `infinity` (none), bytes, or a
/// size with K/M/G/T; `None` for no limit.
pub fn parse_limit(v: &str) -> Option<u64> {
    let v = v.trim();
    if v.is_empty() || v == "infinity" || v == "max" {
        return None;
    }
    let (num, mul) = match v.as_bytes().last()? {
        b'K' => (&v[..v.len() - 1], 1u64 << 10),
        b'M' => (&v[..v.len() - 1], 1 << 20),
        b'G' => (&v[..v.len() - 1], 1 << 30),
        b'T' => (&v[..v.len() - 1], 1 << 40),
        _ => (v, 1),
    };
    num.parse::<u64>().ok().map(|n| n * mul)
}

// ---------------------------------------------------------------------------
// The unit's state.

/// What `systemctl --user show` says about a unit's memory settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitState {
    /// `None`: no limit (infinity).
    pub swap_max: Option<u64>,
    pub low: u64,
    /// Every drop-in that applies, in systemd's order.
    pub dropins: Vec<PathBuf>,
    pub active: bool,
}

impl UnitState {
    pub fn settings(&self) -> Settings {
        Settings { keep_in_ram: self.swap_max == Some(0), protect: self.low }
    }
}

/// The output of `systemctl --user show -p MemorySwapMax -p MemoryLow -p DropInPaths -p ActiveState <unit>`.
pub fn parse_show(s: &str) -> UnitState {
    let mut st = UnitState::default();
    for l in s.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k {
            "MemorySwapMax" => st.swap_max = parse_limit(v),
            "MemoryLow" => st.low = parse_limit(v).unwrap_or(0),
            "DropInPaths" => st.dropins = v.split_whitespace().map(PathBuf::from).collect(),
            "ActiveState" => st.active = v.trim() == "active",
            _ => {}
        }
    }
    st
}

/// The user's own unit directory from the manager's `UnitPath`
/// (`systemctl --user show -p UnitPath`): the one under the home, where
/// `~/.config/systemd/user` usually is. Asking the manager, not the
/// environment, finds the directory it really reads.
pub fn parse_unit_path(s: &str) -> Option<PathBuf> {
    let v = s.lines().find_map(|l| l.strip_prefix("UnitPath="))?;
    v.split_whitespace()
        .filter(|p| p.ends_with("/systemd/user"))
        .find(|p| !["/run/", "/etc/", "/usr/", "/var/", "/lib/"].iter().any(|sys| p.starts_with(sys)))
        .map(PathBuf::from)
}

/// The swap of these processes now (`VmSwap` summed), read once.
pub fn processes_swap(root: &Root, pids: impl Iterator<Item = u32>) -> u64 {
    pids.filter_map(|pid| text::read(&root.proc(&format!("{pid}/status")))).filter_map(|s| super::procs::parse_status_swap(&s)).sum()
}

/// Live use of the unit's cgroup: (memory, swap) in bytes.
pub fn read_use(root: &Root, cgroup: &str) -> (Option<u64>, Option<u64>) {
    let dir = cgroup_dir(root, cgroup);
    (text::read_num(&dir.join("memory.current")), text::read_num(&dir.join("memory.swap.current")))
}

fn cgroup_dir(root: &Root, cgroup: &str) -> PathBuf {
    root.sys(&format!("fs/cgroup{cgroup}"))
}

/// Everything the Memory & swap dialog shows about one app, read off the
/// UI thread.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub state: UnitState,
    pub mem: Option<u64>,
    pub swap: Option<u64>,
    /// Monitor's drop-in for this app, when there is one.
    pub own: Option<Settings>,
    /// Other drop-ins that set memory or swap (file names): Monitor leaves them be.
    pub foreign: Vec<String>,
    /// Swap out now works (memory.reclaim is there and ours to write).
    pub can_reclaim: bool,
}

/// Monitor's drop-in file for `unit` in `unit_dir`.
pub fn own_path(unit_dir: &Path, unit: &str) -> Option<PathBuf> {
    Some(unit_dir.join(dropin_dir_name(unit)?).join(OWN_FILE))
}

/// Drop-ins other than Monitor's that set memory or swap, by file name.
fn foreign_memory_dropins(state: &UnitState) -> Vec<String> {
    state
        .dropins
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n != OWN_FILE))
        .filter(|p| !is_runtime(p))
        .filter(|p| {
            let t = std::fs::read_to_string(p).unwrap_or_default();
            parse_memory_lines(&t) != (None, None)
        })
        .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        .collect()
}

pub fn report(root: &Root, u: &AppUnit) -> Result<Report, String> {
    let state =
        parse_show(&systemctl(&["show", "-p", "MemorySwapMax", "-p", "MemoryLow", "-p", "DropInPaths", "-p", "ActiveState", &u.unit])?);
    let (mem, swap) = read_use(root, &u.cgroup);
    let own_path = unit_dir().ok().and_then(|d| own_path(&d, &u.unit));
    let own = own_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| parse_own(&t));
    let reclaim = cgroup_dir(root, &u.cgroup).join("memory.reclaim");
    let can_reclaim = std::fs::metadata(&reclaim).is_ok_and(|m| {
        use std::os::unix::fs::MetadataExt;
        m.uid() == super::kill::my_uid()
    });
    Ok(Report { foreign: foreign_memory_dropins(&state), state, mem, swap, own, can_reclaim })
}

// ---------------------------------------------------------------------------
// Changing things (each needs the user's systemd manager).

/// `systemctl --user …`. A nested test session may point XDG_RUNTIME_DIR
/// elsewhere; the user manager's socket is always under /run/user/<uid>.
fn systemctl(args: &[&str]) -> Result<String, String> {
    let mut c = Command::new("systemctl");
    c.arg("--user").args(args);
    let has_manager = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("systemd/private").exists());
    if !has_manager {
        c.env("XDG_RUNTIME_DIR", format!("/run/user/{}", super::kill::my_uid()));
    }
    let out = c.output().map_err(|e| trf("systemctl could not run: {error}", &[("error", &e.to_string())]))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().next().unwrap_or(tr("systemctl failed")).trim().to_string())
    }
}

/// The user's unit directory (normally `~/.config/systemd/user`).
pub fn unit_dir() -> Result<PathBuf, String> {
    parse_unit_path(&systemctl(&["show", "-p", "UnitPath"])?).ok_or_else(|| tr("The user manager has no unit directory in the home").into())
}

/// Applies `s` to the running unit until it ends.
pub fn apply_now(unit: &str, s: Settings) -> Result<(), String> {
    let a = s.assignments();
    let mut args = vec!["set-property", "--runtime", unit];
    args.extend(a.iter().map(String::as_str));
    systemctl(&args).map(|_| ())
}

/// Writes Monitor's drop-in for every launch of the app and reloads the
/// manager, which applies it to the running unit as well. Refuses to
/// replace a file of that name that Monitor did not write.
pub fn apply_always(unit_dir: &Path, unit: &str, name: &str, s: Settings) -> Result<PathBuf, String> {
    let dir_name = dropin_dir_name(unit).ok_or(tr("Not a unit Monitor can set"))?;
    let dir = unit_dir.join(&dir_name);
    let file = dir.join(OWN_FILE);
    if let Ok(old) = std::fs::read_to_string(&file)
        && !is_ours(&old)
    {
        return Err(trf("{file} was not written by Monitor: it is left as it is", &[("file", &file.display().to_string())]));
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| trf("Could not create {file}: {error}", &[("file", &dir.display().to_string()), ("error", &e.to_string())]))?;
    let tmp = dir.join(format!(".{OWN_FILE}.tmp"));
    std::fs::write(&tmp, dropin_text(name, &dir_name, s))
        .map_err(|e| trf("Could not write {file}: {error}", &[("file", &file.display().to_string()), ("error", &e.to_string())]))?;
    std::fs::rename(&tmp, &file)
        .map_err(|e| trf("Could not write {file}: {error}", &[("file", &file.display().to_string()), ("error", &e.to_string())]))?;
    systemctl(&["daemon-reload"])?;
    Ok(file)
}

/// Runtime values (`set-property --runtime`) live beside the unit: they are
/// not anyone's lasting choice.
fn is_runtime(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.contains("/user.control/") || s.contains("/transient/")
}

/// Removes Monitor's drop-in (only Monitor's), reloads, and puts the
/// running unit back to what is left: other drop-ins' values, else the
/// defaults.
pub fn reset(unit_dir: &Path, unit: &str) -> Result<(), String> {
    if let Some(file) = own_path(unit_dir, unit)
        && let Ok(text) = std::fs::read_to_string(&file)
    {
        if !is_ours(&text) {
            return Err(trf("{file} was not written by Monitor: it is left as it is", &[("file", &file.display().to_string())]));
        }
        std::fs::remove_file(&file)
            .map_err(|e| trf("Could not remove {file}: {error}", &[("file", &file.display().to_string()), ("error", &e.to_string())]))?;
        if let Some(dir) = file.parent() {
            let _ = std::fs::remove_dir(dir); // only when empty
        }
        systemctl(&["daemon-reload"])?;
    }
    let state = parse_show(&systemctl(&["show", "-p", "DropInPaths", unit])?);
    let mut back = Settings::default();
    for p in state.dropins.iter().filter(|p| !is_runtime(p)) {
        let (swap, low) = parse_memory_lines(&std::fs::read_to_string(p).unwrap_or_default());
        if let Some(s) = swap {
            back.keep_in_ram = s == Some(0);
        }
        if let Some(l) = low {
            back.protect = l;
        }
    }
    apply_now(unit, back)
}

/// Pushes the app's memory out to swap now (cgroup `memory.reclaim`): it
/// stays usable, and comes back from swap as it is touched.
pub fn swap_out(root: &Root, cgroup: &str) -> Result<(), String> {
    let dir = cgroup_dir(root, cgroup);
    let now: u64 = text::read_num(&dir.join("memory.current")).ok_or(tr("The app has ended"))?;
    // Reclaim fails with EAGAIN when it frees less than asked; that is fine.
    match std::fs::write(dir.join("memory.reclaim"), now.to_string()) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => Ok(()),
        Err(e) => Err(trf("Could not swap it out: {error}", &[("error", &e.to_string())])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::procs::{Fixed, Process};
    use std::sync::Arc;

    #[test]
    fn processes_swap_sums_status() {
        let t = crate::data::fixture::Tree::new("swapctl-procs");
        t.file("proc/10/status", "VmSwap:\t 1024 kB\n").file("proc/11/status", "VmSwap:\t 2048 kB\n");
        assert_eq!(processes_swap(&t.root(), [10, 11, 12].into_iter()), 3 << 20, "a gone process counts nothing");
    }

    #[test]
    fn swaps_file() {
        let s = "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n\
/dev/zram0                              partition\t48196092\t11987448\t100\n\
/swap/swapfile                          file\t\t67108860\t0\t\t-1\n";
        let d = parse_swaps(s);
        assert_eq!(d.len(), 2);
        assert_eq!(
            d[0],
            SwapDevice { name: "/dev/zram0".into(), kind: "partition".into(), size: 48196092 * 1024, used: 11987448 * 1024, priority: 100 }
        );
        assert!(d[0].is_zram() && !d[1].is_zram());
        assert_eq!((d[1].priority, d[1].used), (-1, 0));
        assert!(parse_swaps("Filename Type Size Used Priority\n").is_empty(), "no swap at all");
        assert_eq!(parse_swaps("h\n/my\\040swap file 8 0 -2\n")[0].name, "/my swap", "spaces are escaped");
    }

    #[test]
    fn dropin_names() {
        assert_eq!(
            dropin_dir_name("app-flatpak-com.discordapp.Discord-27404652.scope").as_deref(),
            Some("app-flatpak-com.discordapp.Discord-.scope.d"),
            "the drop-in this machine already has for Discord"
        );
        assert_eq!(dropin_dir_name("app-org.kde.konsole-1234.scope").as_deref(), Some("app-org.kde.konsole-.scope.d"));
        assert_eq!(dropin_dir_name("app-gnome-org.gnome.Nautilus-a1b2c3.scope").as_deref(), Some("app-gnome-org.gnome.Nautilus-.scope.d"));
        assert_eq!(
            dropin_dir_name("app-org.kde.dolphin@a1b2c3d4.service").as_deref(),
            Some("app-org.kde.dolphin@.service.d"),
            "@ instance"
        );
        assert_eq!(
            dropin_dir_name("app-brave\\x2dbrowser@abc.service").as_deref(),
            Some("app-brave\\x2dbrowser@.service.d"),
            "escapes kept"
        );
        assert_eq!(dropin_dir_name("app-steam.service").as_deref(), Some("app-steam.service.d"), "no random part: the unit itself");
        assert_eq!(dropin_dir_name("app-my-tool-abc.scope").as_deref(), Some("app-my-tool-abc.scope.d"), "a word is not random");
        assert_eq!(dropin_dir_name("app-x.slice"), None);
        assert_eq!(dropin_dir_name(".scope"), None);
        assert_eq!(dropin_pattern("app-flatpak-com.discordapp.Discord-.scope.d"), "app-flatpak-com.discordapp.Discord-*.scope");
        assert_eq!(dropin_pattern("app-org.kde.dolphin@.service.d"), "app-org.kde.dolphin@*.service");
        assert_eq!(dropin_pattern("app-steam.service.d"), "app-steam.service");
    }

    #[test]
    fn systemctl_show_output() {
        let s = "DropInPaths=/home/u/.config/systemd/user/app-flatpak-com.discordapp.Discord-.scope.d/50-no-swap.conf /usr/lib/systemd/user/app-flatpak-.scope.d/override.conf\n\
ActiveState=active\nMemoryLow=2147483648\nMemorySwapMax=0\n";
        let st = parse_show(s);
        assert_eq!(st.swap_max, Some(0));
        assert_eq!(st.low, 2 << 30);
        assert!(st.active);
        assert_eq!(st.dropins.len(), 2);
        assert_eq!(st.settings(), Settings { keep_in_ram: true, protect: 2 << 30 });
        let none = parse_show("DropInPaths=\nMemoryLow=0\nMemorySwapMax=infinity\nActiveState=inactive\n");
        assert_eq!(none, UnitState { swap_max: None, low: 0, dropins: vec![], active: false });
        assert_eq!(none.settings(), Settings::default());
        let up = "UnitPath=/home/u/.config/systemd/user.control /run/user/1000/systemd/user.control /run/user/1000/systemd/transient \
/home/u/.config/systemd/user /etc/systemd/user /run/systemd/user /usr/lib/systemd/user\n";
        assert_eq!(parse_unit_path(up), Some(PathBuf::from("/home/u/.config/systemd/user")));
        assert_eq!(parse_unit_path("UnitPath=/etc/systemd/user\n"), None);
    }

    #[test]
    fn limits_and_sizes() {
        assert_eq!(parse_limit("infinity"), None);
        assert_eq!(parse_limit("2G"), Some(2 << 30));
        assert_eq!(parse_limit("512M"), Some(512 << 20));
        assert_eq!(parse_limit("1048576"), Some(1 << 20));
        assert_eq!(systemd_size(2 << 30), "2G");
        assert_eq!(systemd_size(512 << 20), "512M");
        assert_eq!(systemd_size(0), "0");
        for (_, b, v) in PROTECT {
            assert_eq!(systemd_size(b), v);
        }
        let s = Settings { keep_in_ram: true, protect: 2 << 30 };
        assert_eq!(s.assignments(), vec!["MemorySwapMax=0", "MemoryLow=2G"]);
        assert_eq!(Settings::default().assignments(), vec!["MemorySwapMax=infinity", "MemoryLow=0"], "off means the defaults");
    }

    #[test]
    fn own_dropin_round_trip_and_others_are_not_ours() {
        let s = Settings { keep_in_ram: true, protect: 1 << 30 };
        let t = dropin_text("Discord", "app-flatpak-com.discordapp.Discord-.scope.d", s);
        assert!(t.starts_with(HEADER));
        assert!(t.contains("[Scope]\nMemorySwapMax=0\nMemoryLow=1G\n"), "{t}");
        assert!(t.contains("app-flatpak-com.discordapp.Discord-*.scope"));
        assert_eq!(parse_own(&t), Some(s));
        assert!(dropin_text("Dolphin", "app-org.kde.dolphin@.service.d", s).contains("[Service]"));
        let evil = dropin_text("x=1\nMemorySwapMax=max\r[Unit]", "app-x-.scope.d", s);
        assert_eq!(evil.lines().filter(|l| !l.starts_with('#')).count(), 3, "the name stays in its comment line: {evil}");
        assert_eq!(parse_own(&evil), Some(s));
        let hand = "# Discord не уходит в swap\n[Scope]\nMemorySwapMax=0\nMemoryLow=2G\n";
        assert!(!is_ours(hand));
        assert_eq!(parse_own(hand), None, "a hand-written drop-in is never Monitor's");
        assert_eq!(parse_memory_lines(hand), (Some(Some(0)), Some(2 << 30)));
        assert_eq!(parse_memory_lines("[Scope]\nCPUWeight=10\n"), (None, None));
    }

    fn proc(pid: u32, uid: u32, cgroup: &str) -> Process {
        Process { pid, fixed: Arc::new(Fixed { uid, cgroup: cgroup.into(), ..Default::default() }), ..Default::default() }
    }

    fn app(key: Key, procs: Vec<Process>) -> App {
        let mut a = crate::data::apps::group(procs, &Default::default()).remove(0);
        a.key = key;
        a
    }

    #[test]
    fn which_apps_can_be_set() {
        let base = "/user.slice/user-1000.slice/user@1000.service/app.slice";
        let unit = "app-org.kde.konsole-77.scope";
        let ok = app(Key::Unit(unit.into()), vec![proc(10, 1000, &format!("{base}/{unit}"))]);
        assert_eq!(app_unit(&ok, 1000), Ok(AppUnit { unit: unit.into(), cgroup: format!("{base}/{unit}") }));
        assert!(app_unit(&ok, 1001).unwrap_err().contains("another user"));
        let sys = app(Key::Unit("sshd.service".into()), vec![proc(10, 1000, "/system.slice/sshd.service")]);
        assert!(app_unit(&sys, 1000).unwrap_err().contains("system service"));
        let cmd = app(Key::Command("claude".into()), vec![proc(10, 1000, &format!("{base}/{unit}"))]);
        assert!(app_unit(&cmd, 1000).unwrap_err().contains("terminal"));
        let session =
            app(Key::Unit("plasma-kwin_wayland.service".into()), vec![proc(10, 1000, &format!("{base}/plasma-kwin_wayland.service"))]);
        assert!(app_unit(&session, 1000).unwrap_err().contains("desktop session"));
        let tree = app(Key::Tree(10, 1), vec![proc(10, 1000, "/user.slice/user-1000.slice/session-2.scope")]);
        assert!(app_unit(&tree, 1000).is_err());
    }

    /// Starts an own transient scope (`app-mmtest-<n>.scope` around a sleep)
    /// and stops it, and removes the test's own drop-in, when dropped.
    struct TestScope {
        unit: String,
        cgroup: String,
        child: std::process::Child,
    }

    impl TestScope {
        fn start() -> TestScope {
            let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() % 1_000_000;
            let unit = format!("app-mmtest-{}{n}.scope", std::process::id());
            let child = Command::new("systemd-run")
                .args(["--user", "--scope", "--quiet", "-u", &unit, "sleep", "60"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("systemd-run");
            let mut cgroup = String::new();
            for _ in 0..50 {
                let st = systemctl(&["show", "-p", "ActiveState", "-p", "ControlGroup", &unit]).unwrap_or_default();
                if st.contains("ActiveState=active") {
                    cgroup = st.lines().find_map(|l| l.strip_prefix("ControlGroup=")).unwrap_or("").to_string();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            assert!(!cgroup.is_empty(), "the test scope did not start");
            TestScope { unit, cgroup, child }
        }

        fn show(&self) -> UnitState {
            parse_show(
                &systemctl(&["show", "-p", "MemorySwapMax", "-p", "MemoryLow", "-p", "DropInPaths", "-p", "ActiveState", &self.unit])
                    .unwrap(),
            )
        }
    }

    impl Drop for TestScope {
        fn drop(&mut self) {
            if let Ok(dir) = unit_dir() {
                let file = own_path(&dir, &self.unit).unwrap();
                // Only the test's own name, and only a file Monitor wrote.
                assert!(file.to_string_lossy().contains("/app-mmtest-.scope.d/"));
                if std::fs::read_to_string(&file).is_ok_and(|t| is_ours(&t)) {
                    let _ = std::fs::remove_file(&file);
                    let _ = std::fs::remove_dir(file.parent().unwrap());
                    let _ = systemctl(&["daemon-reload"]);
                }
            }
            let _ = systemctl(&["stop", &self.unit]);
            let _ = self.child.wait();
        }
    }

    /// Changes systemd: only on a scope it starts itself, and a drop-in for
    /// that test name (`app-mmtest-.scope.d`). Run with `--ignored`.
    #[test]
    #[ignore]
    fn live_settings_on_an_own_scope() {
        let t = TestScope::start();
        assert_eq!(t.show().settings(), Settings::default(), "a new scope has no limits");

        let s = Settings { keep_in_ram: true, protect: 512 << 20 };
        apply_now(&t.unit, s).unwrap();
        assert_eq!(t.show().settings(), s, "Apply now");
        let cg = Root::system().sys(&format!("fs/cgroup{}", t.cgroup));
        assert_eq!(text::read(&cg.join("memory.swap.max")).unwrap().trim(), "0", "the kernel has it");

        let dir = unit_dir().unwrap();
        let always = Settings { keep_in_ram: true, protect: 1 << 30 };
        let file = apply_always(&dir, &t.unit, "mmtest", always).unwrap();
        assert!(file.ends_with("app-mmtest-.scope.d/50-minice-monitor.conf"), "{}", file.display());
        let st = t.show();
        assert_eq!(st.settings(), always, "the reload applies the drop-in to the running scope too");
        assert!(st.dropins.contains(&file));
        let r = report(&Root::system(), &AppUnit { unit: t.unit.clone(), cgroup: t.cgroup.clone() }).unwrap();
        assert_eq!(r.own, Some(always));
        assert!(r.foreign.is_empty());
        assert!(r.mem.is_some());

        swap_out(&Root::system(), &t.cgroup).unwrap();

        reset(&dir, &t.unit).unwrap();
        assert!(!file.exists() && !file.parent().unwrap().exists(), "Reset removes the drop-in and its empty directory");
        assert_eq!(t.show().settings(), Settings::default(), "and puts the scope back");

        // A drop-in Monitor did not write is never replaced or removed.
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[Scope]\nMemoryLow=1G\n").unwrap();
        assert!(apply_always(&dir, &t.unit, "mmtest", s).unwrap_err().contains("not written by Monitor"));
        assert!(reset(&dir, &t.unit).unwrap_err().contains("not written by Monitor"));
        assert!(file.exists());
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(file.parent().unwrap()).unwrap();
    }
}
