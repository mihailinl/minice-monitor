//! Groups processes into apps.
//!
//! 1. Desktops start apps in systemd units (`app-….scope`, `app-…@….service`,
//!    `plasma-….service`); every process in one unit is one app.
//! 2. A terminal's unit is split further: each command run from one of its
//!    shells (and that command's children) becomes its own app, and the same
//!    command run in several terminals is one app ("claude (4)").
//! 3. Processes outside such units group by process tree within their cgroup.
//!
//! Inside an app, processes form a tree by parent pid; a process whose parent
//! is outside the app is one of its roots.

use crate::lang::tr;
use super::desktop::Index;
use super::procs::Process;
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// A systemd unit name.
    Unit(String),
    /// A command run from a terminal, by its program name.
    Command(String),
    /// Process tree rooted at this pid (and start time).
    Tree(u32, u64),
}

#[derive(Debug, Clone)]
pub struct App {
    pub key: Key,
    pub name: String,
    /// Icon name from the app's `.desktop` file.
    pub icon: Option<String>,
    /// That icon's file, resolved by the sampler (icon themes are slow to search).
    pub icon_path: Option<std::sync::Arc<std::path::Path>>,
    pub procs: Vec<Process>,
    /// The process shown as the app's PID: its earliest started root.
    pub leader: u32,
    pub cpu: f32,
    pub mem: u64,
    pub disk_bps: f32,
    pub gpu: f32,
    /// Sums over the app's processes (see [`Process`]).
    pub read_bps: f32,
    pub write_bps: f32,
    pub swap: u64,
    pub shared: u64,
    pub vram: u64,
    pub threads: u32,
    pub cpu_ticks: u64,
}

const SHELLS: &[&str] = &["bash", "zsh", "fish", "sh", "dash", "nu", "tcsh", "ksh", "elvish", "xonsh"];
const TERMINALS: &[&str] = &[
    "konsole",
    "kitty",
    "alacritty",
    "foot",
    "wezterm-gui",
    "gnome-terminal-",
    "ptyxis-agent",
    "ptyxis",
    "xterm",
    "tilix",
    "terminator",
    "ghostty",
    "kgx",
    "yakuake",
    "rio",
    "contour",
    "st",
];

fn is_shell(p: &Process) -> bool {
    SHELLS.contains(&p.comm.trim_start_matches('-'))
}

fn is_terminal(p: &Process, index: &Index) -> bool {
    let exe = p.fixed.exe.as_deref().unwrap_or(&p.comm);
    TERMINALS.contains(&p.comm.as_str()) || TERMINALS.contains(&exe) || index.is_terminal(exe)
}

/// The systemd unit the process belongs to, when it is one apps are started in.
pub fn unit_of(cgroup: &str) -> Option<&str> {
    let unit = cgroup.rsplit('/').next()?;
    if !(unit.ends_with(".scope") || unit.ends_with(".service")) {
        return None;
    }
    if unit == "init.scope" || (unit.starts_with("user@") && unit.ends_with(".service")) {
        return None;
    }
    Some(unit)
}

/// Candidate application ids from a unit name, most specific first:
/// `app-flatpak-com.discordapp.Discord-12345.scope` -> `com.discordapp.Discord`, …
pub fn unit_app_ids(unit: &str) -> Vec<String> {
    let mut s = unit.trim_end_matches(".scope").trim_end_matches(".service").replace("\\x2d", "-");
    if let Some(at) = s.find('@') {
        s.truncate(at);
    }
    let mut ids = Vec::new();
    let s = match s.strip_prefix("app-") {
        Some(rest) => {
            // Drop a trailing random part: "-1234", "-a1b2c3d4".
            let rest = match rest.rsplit_once('-') {
                Some((head, tail))
                    if !head.is_empty()
                        && tail.len() >= 3
                        && tail.bytes().all(|b| b.is_ascii_hexdigit())
                        && tail.bytes().any(|b| b.is_ascii_digit()) =>
                {
                    head
                }
                _ => rest,
            };
            rest.to_string()
        }
        None => match s.strip_prefix("plasma-") {
            Some(rest) => rest.to_string(),
            None => s.clone(),
        },
    };
    ids.push(s.clone());
    for launcher in ["flatpak-", "gnome-", "kde-"] {
        if let Some(rest) = s.strip_prefix(launcher).filter(|r| !r.is_empty()) {
            ids.push(rest.to_string());
        }
    }
    ids
}

/// Names for programs that ship no `.desktop` file but people know.
fn known_name(program: &str) -> Option<&'static str> {
    Some(match program {
        "kwin_wayland" | "kwin_x11" | "kwin" => "KWin",
        "plasmashell" => "Plasma",
        "pipewire" => "PipeWire",
        "pipewire-pulse" => "PipeWire Pulse",
        "wireplumber" => "WirePlumber",
        "Xwayland" => "Xwayland",
        "gnome-shell" => "GNOME Shell",
        "claude" => "Claude Code",
        "minice-monitor" => tr("Monitor"),
        _ => return None,
    })
}

fn group_key(i: usize, procs: &[Process], by_pid: &HashMap<u32, usize>, index: &Index) -> Key {
    let p = &procs[i];
    if let Some(unit) = unit_of(&p.fixed.cgroup) {
        if let Some(cmd) = terminal_command(i, procs, by_pid, index) {
            return Key::Command(procs[cmd].comm.clone());
        }
        return Key::Unit(unit.to_string());
    }
    // Fallback: highest ancestor in the same cgroup.
    let mut cur = i;
    let mut guard = 0;
    while let Some(&parent) = by_pid.get(&procs[cur].ppid) {
        if procs[parent].pid <= 1 || procs[parent].fixed.cgroup != p.fixed.cgroup || guard > 64 {
            break;
        }
        cur = parent;
        guard += 1;
    }
    Key::Tree(procs[cur].pid, procs[cur].start)
}

/// When `i` runs under a shell of a terminal in the same unit, the index of
/// the command the shell started (`i` itself or an ancestor).
fn terminal_command(i: usize, procs: &[Process], by_pid: &HashMap<u32, usize>, index: &Index) -> Option<usize> {
    let cg = &procs[i].fixed.cgroup;
    let mut chain = vec![i];
    let mut cur = i;
    while let Some(&parent) = by_pid.get(&procs[cur].ppid) {
        if procs[parent].fixed.cgroup != *cg || chain.len() > 64 {
            break;
        }
        chain.push(parent);
        cur = parent;
    }
    // Highest shell whose parent is the terminal; the command is just below it.
    for k in (1..chain.len()).rev() {
        let shell = &procs[chain[k]];
        if !is_shell(shell) {
            continue;
        }
        let parent_is_terminal = by_pid.get(&shell.ppid).is_some_and(|&t| is_terminal(&procs[t], index));
        if parent_is_terminal {
            // Skip shells started from the shell (fish in bash): the command is
            // the first program below them; a nested shell itself stays with
            // its terminal.
            let mut j = k - 1;
            while j > 0 && is_shell(&procs[chain[j]]) {
                j -= 1;
            }
            return (!is_shell(&procs[chain[j]])).then_some(chain[j]);
        }
    }
    None
}

fn display(key: &Key, leader: &Process, index: &Index) -> (String, Option<String>) {
    let program = leader.fixed.exe.clone().unwrap_or_else(|| leader.comm.clone());
    let mut candidates: Vec<String> = match key {
        Key::Unit(u) => unit_app_ids(u),
        _ => Vec::new(),
    };
    candidates.push(program.clone());
    candidates.push(leader.comm.clone());
    let entry = candidates.iter().find_map(|c| index.find(c));
    // A unit named after a terminal holds commands' leftovers too: the terminal's
    // own entry is still the right name for the unit.
    let icon = entry.and_then(|e| e.icon.clone());
    let name = known_name(&program)
        .or_else(|| known_name(&leader.comm))
        .map(str::to_string)
        .or_else(|| entry.map(|e| e.name.clone()))
        .unwrap_or_else(|| program_name(leader));
    (name, icon)
}

const INTERPRETERS: &[&str] = &["python", "python2", "python3", "node", "perl", "ruby", "bun", "deno", "lua", "php"];

/// The name a person knows a process by: the script for an interpreter
/// ("python3 monitor.py" -> "monitor.py"), the full executable name when the
/// kernel's 15-character `comm` cut it ("dbus-run-sessio" -> "dbus-run-session"),
/// else `comm`.
/// The script an interpreter runs: the first argument that is not an
/// option, by file name; the module of `-m mod`; none for `-c code` (the
/// code is not a name, and may span lines).
fn script_name(cmdline: &[String]) -> Option<String> {
    let mut args = cmdline.iter().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-c" | "-e" | "--eval" => return None,
            "-m" => return args.next().cloned(),
            _ if a.starts_with('-') => {}
            _ => return std::path::Path::new(a).file_name().map(|n| n.to_string_lossy().into_owned()),
        }
    }
    None
}

pub fn program_name(p: &Process) -> String {
    let base = p.comm.split(['.']).next().unwrap_or(&p.comm);
    let interp = INTERPRETERS.contains(&p.comm.as_str()) || (base.starts_with("python") && base[6..].bytes().all(|b| b.is_ascii_digit()));
    if interp && let Some(name) = script_name(&p.fixed.cmdline) {
        return name;
    }
    if p.comm.len() >= 15 {
        // The exe link of another user's process is not readable; argv[0] is.
        let argv0 = p.fixed.cmdline.first().and_then(|a| std::path::Path::new(a).file_name()).map(|f| f.to_string_lossy().into_owned());
        if let Some(full) = p.fixed.exe.clone().into_iter().chain(argv0).find(|n| n.starts_with(&p.comm)) {
            return full;
        }
    }
    p.comm.clone()
}

/// The process that stands for an app (its PID, its name): the root with the
/// most processes under it, the earliest started on a tie. A browser's
/// crash handler starts first but the browser holds the tree.
fn leader(procs: &[Process]) -> usize {
    fn size(n: &Node) -> usize {
        1 + n.children.iter().map(size).sum::<usize>()
    }
    let roots = tree(procs, &|a, b| (a.start, a.pid).cmp(&(b.start, b.pid)));
    let mut best: Option<(usize, usize)> = None; // (size, index)
    for r in &roots {
        let s = size(r);
        if best.is_none_or(|(bs, _)| s > bs) {
            best = Some((s, r.index));
        }
    }
    best.map(|(_, i)| i).unwrap_or(0)
}

/// Groups processes into apps. Order is by key; the caller sorts.
pub fn group(procs: Vec<Process>, index: &Index) -> Vec<App> {
    let by_pid: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let keys: Vec<Key> = (0..procs.len()).map(|i| group_key(i, &procs, &by_pid, index)).collect();
    let mut buckets: HashMap<Key, Vec<Process>> = HashMap::new();
    for (p, k) in procs.into_iter().zip(keys) {
        buckets.entry(k).or_default().push(p);
    }
    let mut apps: Vec<App> = buckets
        .into_iter()
        .map(|(key, mut procs)| {
            procs.sort_by_key(|p| (p.start, p.pid));
            let leader_i = leader(&procs);
            let (name, icon) = display(&key, &procs[leader_i], index);
            App {
                leader: procs[leader_i].pid,
                cpu: procs.iter().map(|p| p.cpu).sum::<f32>().min(1.0),
                mem: procs.iter().map(|p| p.mem).sum(),
                disk_bps: procs.iter().map(|p| p.disk_bps).sum(),
                gpu: procs.iter().map(|p| p.gpu).sum::<f32>().min(1.0),
                read_bps: procs.iter().map(|p| p.read_bps).sum(),
                write_bps: procs.iter().map(|p| p.write_bps).sum(),
                swap: procs.iter().map(|p| p.swap).sum(),
                shared: procs.iter().map(|p| p.shared).sum(),
                vram: procs.iter().map(|p| p.vram).sum(),
                threads: procs.iter().map(|p| p.threads).sum(),
                cpu_ticks: procs.iter().map(|p| p.cpu_ticks).sum(),
                key,
                name,
                icon,
                icon_path: None,
                procs,
            }
        })
        .collect();
    apps.sort_by(|a, b| a.key.cmp(&b.key));
    apps
}

/// The role a Chromium or Electron child names with `--type=` ("renderer",
/// "gpu-process", or a utility's service: "network").
pub fn chromium_role(cmdline: &[String]) -> Option<String> {
    let arg = |k: &str| cmdline.iter().find_map(|a| a.strip_prefix(k)).filter(|v| !v.is_empty());
    let kind = arg("--type=")?;
    if kind == "utility"
        && let Some(sub) = arg("--utility-sub-type=")
    {
        let head = sub.split(".mojom").next().unwrap_or(sub);
        return Some(head.rsplit('.').next().unwrap_or(head).to_string());
    }
    Some(kind.to_string())
}

/// A row label for one process inside an app: its program name, and for a
/// command started from a terminal the folder it runs in ("claude · astra-ui"),
/// for a browser's child its role ("brave · renderer").
pub fn process_label(p: &Process, app: &App) -> String {
    let is_root = !app.procs.iter().any(|o| o.pid == p.ppid);
    if let Some(role) = chromium_role(&p.fixed.cmdline) {
        return format!("{} · {}", program_name(p), role);
    }
    match (&app.key, is_root, &p.fixed.cwd) {
        (Key::Command(_), true, Some(cwd)) if !cwd.is_empty() && cwd != "/" => format!("{} · {}", program_name(p), cwd),
        _ => program_name(p),
    }
}

/// One process in an app's tree; `index` points into `App::procs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub index: usize,
    pub children: Vec<Node>,
}

/// Builds the app's process tree from parent pids. A process whose parent is
/// not in the app is a root. Siblings are ordered by `cmp`.
pub fn tree(procs: &[Process], cmp: &dyn Fn(&Process, &Process) -> Ordering) -> Vec<Node> {
    let by_pid: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); procs.len()];
    let mut roots = Vec::new();
    for (i, p) in procs.iter().enumerate() {
        match by_pid.get(&p.ppid) {
            Some(&parent) if parent != i => kids[parent].push(i),
            _ => roots.push(i),
        }
    }
    struct Ctx<'a> {
        procs: &'a [Process],
        kids: Vec<Vec<usize>>,
        cmp: &'a dyn Fn(&Process, &Process) -> Ordering,
        seen: Vec<bool>,
    }
    fn build(i: usize, cx: &mut Ctx<'_>) -> Node {
        cx.seen[i] = true;
        let mut c: Vec<usize> = cx.kids[i].iter().copied().filter(|&k| !cx.seen[k]).collect();
        c.sort_by(|&a, &b| (cx.cmp)(&cx.procs[a], &cx.procs[b]));
        let mut children = Vec::with_capacity(c.len());
        for k in c {
            // A racy sample can pair a new process with a stale parent and
            // make a loop; a node is placed once and never revisited.
            if !cx.seen[k] {
                children.push(build(k, cx));
            }
        }
        Node { index: i, children }
    }
    let mut cx = Ctx { procs, kids, cmp, seen: vec![false; procs.len()] };
    // Members of a parent loop have no root; the earliest of them becomes one.
    let mut out: Vec<Node> = Vec::new();
    roots.sort_by(|&a, &b| cmp(&procs[a], &procs[b]));
    for r in roots {
        out.push(build(r, &mut cx));
    }
    for i in 0..procs.len() {
        if !cx.seen[i] {
            out.push(build(i, &mut cx));
        }
    }
    out
}

/// A visible row of a flattened tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub index: usize,
    pub depth: usize,
    pub has_children: bool,
    pub expanded: bool,
    /// For each ancestor level (and this one last): whether a guide line
    /// continues below this row at that level, i.e. a later sibling follows.
    pub guides: Vec<bool>,
}

/// Flattens the tree in display order; `collapsed(i)` hides a node's subtree.
pub fn flatten(roots: &[Node], collapsed: &dyn Fn(usize) -> bool) -> Vec<Row> {
    fn walk(n: &[Node], depth: usize, guides: &mut Vec<bool>, collapsed: &dyn Fn(usize) -> bool, out: &mut Vec<Row>) {
        for (k, node) in n.iter().enumerate() {
            let more = k + 1 < n.len();
            guides.push(more);
            let expanded = !node.children.is_empty() && !collapsed(node.index);
            out.push(Row { index: node.index, depth, has_children: !node.children.is_empty(), expanded, guides: guides.clone() });
            if expanded {
                walk(&node.children, depth + 1, guides, collapsed, out);
            }
            guides.pop();
        }
    }
    let mut out = Vec::new();
    walk(roots, 0, &mut Vec::new(), collapsed, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::desktop::Entry;
    use crate::data::procs::Fixed;
    use std::sync::Arc;

    fn p(pid: u32, ppid: u32, comm: &str, cgroup: &str, cpu: f32) -> Process {
        Process {
            pid,
            ppid,
            comm: comm.into(),
            state: 'S',
            start: pid as u64,
            fixed: Arc::new(Fixed { cgroup: cgroup.into(), cwd: Some(format!("dir{pid}")), ..Default::default() }),
            cpu,
            mem: 1000,
            disk_bps: 0.0,
            gpu: 0.0,
            ..Default::default()
        }
    }

    const APP: &str = "/user.slice/user-1000.slice/user@1000.service/app.slice";

    fn index() -> Index {
        Index::from_entries(vec![
            Entry { id: "brave-browser".into(), name: "Brave".into(), icon: Some("brave".into()), ..Default::default() },
            Entry {
                id: "org.kde.konsole".into(),
                name: "Konsole".into(),
                exec: Some("konsole".into()),
                terminal_emulator: true,
                ..Default::default()
            },
            Entry { id: "com.discordapp.Discord".into(), name: "Discord".into(), ..Default::default() },
        ])
    }

    #[test]
    fn unit_names_to_app_ids() {
        assert_eq!(unit_app_ids("app-flatpak-com.discordapp.Discord-12345.scope")[0], "flatpak-com.discordapp.Discord");
        assert!(unit_app_ids("app-flatpak-com.discordapp.Discord-12345.scope").contains(&"com.discordapp.Discord".into()));
        assert_eq!(unit_app_ids("app-brave\\x2dbrowser@a1b2c3.service")[0], "brave-browser");
        assert_eq!(unit_app_ids("app-org.kde.konsole-1234.scope")[0], "org.kde.konsole");
        assert_eq!(unit_app_ids("plasma-kwin_wayland.service")[0], "kwin_wayland");
        assert_eq!(unit_of(&format!("{APP}/app-x.scope")), Some("app-x.scope"));
        assert_eq!(unit_of("/user.slice/user-1000.slice/user@1000.service/init.scope"), None);
        assert_eq!(unit_of("/user.slice/user-1000.slice/user@1000.service"), None);
        assert_eq!(unit_of("/"), None);
    }

    #[test]
    fn app_sums_swap_and_the_other_columns() {
        let scope = format!("{APP}/app-steam-5.scope");
        let mk = |pid, ppid, swap: u64, threads| Process {
            swap,
            threads,
            shared: 10,
            vram: 1,
            read_bps: 1.0,
            write_bps: 2.0,
            cpu_ticks: 5,
            ..p(pid, ppid, "steam", &scope, 0.0)
        };
        let apps = group(vec![mk(10, 1, 4 << 20, 3), mk(11, 10, 1 << 20, 2), mk(12, 10, 0, 1)], &index());
        let a = &apps[0];
        assert_eq!(a.swap, 5 << 20, "an app's swap is the sum of its processes'");
        assert_eq!((a.threads, a.shared, a.vram, a.cpu_ticks), (6, 30, 3, 15));
        assert_eq!((a.read_bps, a.write_bps), (3.0, 6.0));
    }

    #[test]
    fn groups_by_unit_splits_terminal_commands_and_falls_back_to_tree() {
        let brave = format!("{APP}/app-brave\\x2dbrowser@abc.service");
        let term = format!("{APP}/app-org.kde.konsole-77.scope");
        let term2 = format!("{APP}/app-org.kde.konsole-88.scope");
        let procs = vec![
            p(100, 1, "brave", &brave, 0.1),
            p(101, 100, "brave", &brave, 0.2),
            p(200, 1, "konsole", &term, 0.0),
            p(201, 200, "fish", &term, 0.0),
            p(202, 201, "claude", &term, 0.3),
            p(203, 202, "node", &term, 0.1),
            p(300, 1, "konsole", &term2, 0.0),
            p(301, 300, "bash", &term2, 0.0),
            p(302, 301, "claude", &term2, 0.1),
            p(310, 300, "bash", &term2, 0.0),
            p(311, 310, "fish", &term2, 0.0),
            p(312, 311, "cargo", &term2, 0.2),
            p(313, 312, "rustc", &term2, 0.4),
            p(400, 1, "daemon", "/system.slice/foo.service", 0.0),
            p(500, 1, "orphan", "/user.slice/user-1000.slice/session-2.scope/x", 0.0),
            p(501, 500, "child", "/user.slice/user-1000.slice/session-2.scope/x", 0.0),
        ];
        let apps = group(procs, &index());
        let find = |k: &Key| apps.iter().find(|a| &a.key == k).unwrap();
        let b = find(&Key::Unit("app-brave\\x2dbrowser@abc.service".into()));
        assert_eq!((b.name.as_str(), b.procs.len(), b.leader), ("Brave", 2, 100));
        assert!((b.cpu - 0.3).abs() < 1e-6);
        let c = find(&Key::Command("claude".into()));
        assert_eq!(c.name, "Claude Code");
        assert_eq!(c.procs.iter().map(|p| p.pid).collect::<Vec<_>>(), vec![202, 203, 302]);
        assert_eq!(process_label(&c.procs[0], c), "claude · dir202");
        assert_eq!(process_label(&c.procs[1], c), "node");
        let k = find(&Key::Unit("app-org.kde.konsole-77.scope".into()));
        assert_eq!((k.name.as_str(), k.procs.len()), ("Konsole", 2), "terminal keeps itself and its shell");
        assert_eq!(find(&Key::Unit("foo.service".into())).procs.len(), 1);
        let cargo = find(&Key::Command("cargo".into()));
        assert_eq!(cargo.procs.iter().map(|p| p.pid).collect::<Vec<_>>(), vec![312, 313], "nested shells are skipped");
        let k2 = find(&Key::Unit("app-org.kde.konsole-88.scope".into()));
        assert_eq!(k2.procs.iter().map(|p| p.pid).collect::<Vec<_>>(), vec![300, 301, 310, 311], "shells stay with the terminal");
        let t = find(&Key::Tree(500, 500));
        assert_eq!(t.procs.len(), 2);
        assert_eq!(t.name, "orphan");
    }

    fn by_cpu(a: &Process, b: &Process) -> Ordering {
        b.cpu.partial_cmp(&a.cpu).unwrap().then(a.pid.cmp(&b.pid))
    }

    #[test]
    fn leader_is_the_biggest_tree_not_the_first_started() {
        let g = "/x";
        // 5 crash handler starts first; 6 is the browser with two children.
        let procs = vec![p(5, 1, "crashpad", g, 0.0), p(6, 1, "brave", g, 0.0), p(7, 6, "brave", g, 0.0), p(8, 6, "brave", g, 0.0)];
        assert_eq!(procs[leader(&procs)].pid, 6);
        let lone = vec![p(9, 1, "a", g, 0.0), p(10, 1, "b", g, 0.0)];
        assert_eq!(lone[leader(&lone)].pid, 9, "tie: earliest");
    }

    #[test]
    fn chromium_roles() {
        let v = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(chromium_role(&v("brave --type=renderer --lang=en")).as_deref(), Some("renderer"));
        assert_eq!(chromium_role(&v("brave --type=utility --utility-sub-type=network.mojom.NetworkService")).as_deref(), Some("network"));
        assert_eq!(chromium_role(&v("brave --type=utility --utility-sub-type=audio.mojom.AudioService")).as_deref(), Some("audio"));
        assert_eq!(chromium_role(&v("brave --enable-features=x")), None);
    }

    #[test]
    fn program_names() {
        let mut py = p(1, 0, "python3", "/x", 0.0);
        Arc::get_mut(&mut py.fixed).unwrap().cmdline = vec!["python3".into(), "-u".into(), "/opt/tools/sync.py".into()];
        assert_eq!(program_name(&py), "sync.py");
        Arc::get_mut(&mut py.fixed).unwrap().cmdline = vec!["python3".into(), "-c".into(), "x=1\nimport time".into()];
        assert_eq!(program_name(&py), "python3", "-c code is not a name");
        Arc::get_mut(&mut py.fixed).unwrap().cmdline = vec!["python3".into(), "-m".into(), "http.server".into()];
        assert_eq!(program_name(&py), "http.server", "-m names the module");
        let mut d = p(2, 0, "dbus-run-sessio", "/x", 0.0);
        Arc::get_mut(&mut d.fixed).unwrap().exe = Some("dbus-run-session".into());
        assert_eq!(program_name(&d), "dbus-run-session");
        let mut short = p(3, 0, "bash", "/x", 0.0);
        Arc::get_mut(&mut short.fixed).unwrap().exe = Some("bash5".into());
        assert_eq!(program_name(&short), "bash", "comm wins when it was not cut");
        let mut other = p(4, 0, "dbus-broker-lau", "/x", 0.0);
        Arc::get_mut(&mut other.fixed).unwrap().cmdline = vec!["/usr/bin/dbus-broker-launch".into(), "--scope".into()];
        assert_eq!(program_name(&other), "dbus-broker-launch", "argv[0] when exe is unreadable");
    }

    #[test]
    fn tree_orphans_sibling_sort_and_depth() {
        // 10 -> 11 -> 12 -> 13 (a chain), 10 -> 14; 20's parent is outside (orphan root);
        // 30's parent 99 does not exist (orphan root).
        let g = "/x";
        let procs = vec![
            p(10, 1, "root", g, 0.1),
            p(11, 10, "a", g, 0.1),
            p(12, 11, "b", g, 0.0),
            p(13, 12, "c", g, 0.0),
            p(14, 10, "busy", g, 0.5),
            p(20, 5, "orphan-low", g, 0.0),
            p(30, 99, "orphan-high", g, 0.9),
        ];
        let roots = tree(&procs, &by_cpu);
        let pid = |n: &Node| procs[n.index].pid;
        assert_eq!(roots.iter().map(pid).collect::<Vec<_>>(), vec![30, 10, 20], "roots sorted by cpu");
        assert_eq!(roots[1].children.iter().map(pid).collect::<Vec<_>>(), vec![14, 11], "siblings sorted by cpu");

        let rows = flatten(&roots, &|_| false);
        let shape: Vec<(u32, usize, bool)> = rows.iter().map(|r| (procs[r.index].pid, r.depth, r.has_children)).collect();
        assert_eq!(
            shape,
            vec![(30, 0, false), (10, 0, true), (14, 1, false), (11, 1, true), (12, 2, true), (13, 3, false), (20, 0, false)]
        );
        // Guides: row 12 (depth 2) under 11 (last child of 10) under 10 (not last root).
        let r12 = rows.iter().find(|r| procs[r.index].pid == 12).unwrap();
        assert_eq!(r12.guides, vec![true, false, false]);

        // Collapsing 11 hides 12 and 13 only.
        let i11 = procs.iter().position(|p| p.pid == 11).unwrap();
        let rows = flatten(&roots, &|i| i == i11);
        assert_eq!(rows.len(), 5);
        assert!(!rows.iter().find(|r| r.index == i11).unwrap().expanded);
    }

    #[test]
    fn parent_loop_still_shows_every_process() {
        let procs = vec![p(7, 8, "a", "/x", 0.0), p(8, 7, "b", "/x", 0.0)];
        let rows = flatten(&tree(&procs, &by_cpu), &|_| false);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn self_parent_is_a_root_not_a_loop() {
        let procs = vec![p(7, 7, "weird", "/x", 0.0)];
        let roots = tree(&procs, &by_cpu);
        assert_eq!(roots.len(), 1);
        assert!(roots[0].children.is_empty());
    }
}
