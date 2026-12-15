//! The user's systemd services (`systemctl --user`): what runs, what starts
//! at login, and Start / Stop / Restart / Enable / Disable.
//!
//! Only the user's own manager: system services need an administrator, and a
//! task manager has no business there. The manager is reached on the session
//! bus (`org.freedesktop.systemd1`), or on the user bus socket
//! (`$XDG_RUNTIME_DIR/bus`) when the session bus has no systemd on it (nested
//! or test sessions). The private socket (`systemd/private`) is not used:
//! zbus 5.19 panics on its peer-to-peer messages.

use crate::lang::tr;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const DEST: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// One row of `ListUnits`: name, description, load, active, sub, following,
/// object path, job id, job type, job path.
type UnitRow = (String, String, String, String, String, String, OwnedObjectPath, u32, String, OwnedObjectPath);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Failed,
    Running,
    Starting,
    Stopping,
    /// Ran and finished (a oneshot that stays "active (exited)").
    Done,
    Stopped,
}

impl Status {
    pub fn from(active: &str, sub: &str) -> Status {
        match (active, sub) {
            ("failed", _) => Status::Failed,
            ("active", "exited") => Status::Done,
            ("active", _) | ("reloading", _) => Status::Running,
            ("activating", _) => Status::Starting,
            ("deactivating", _) => Status::Stopping,
            _ => Status::Stopped,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Failed => tr("Failed"),
            Status::Running => tr("Running"),
            Status::Starting => tr("Starting"),
            Status::Stopping => tr("Stopping"),
            Status::Done => tr("Done"),
            Status::Stopped => tr("Stopped"),
        }
    }

    pub fn active(self) -> bool {
        matches!(self, Status::Running | Status::Starting | Status::Done)
    }
}

/// Whether it starts at login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    Enabled,
    Disabled,
    /// Started by something else (a socket, another unit, D-Bus): no switch.
    Static,
    /// From an autostart `.desktop` file (`app-…@autostart.service`).
    Autostart,
    Masked,
    /// A runtime or generated unit with no file of its own.
    Transient,
}

impl Startup {
    pub fn from(file_state: Option<&str>, name: &str) -> Startup {
        if name.ends_with("@autostart.service") {
            return Startup::Autostart;
        }
        match file_state {
            Some("enabled" | "enabled-runtime" | "linked" | "linked-runtime" | "alias") => Startup::Enabled,
            Some("disabled") => Startup::Disabled,
            Some("masked" | "masked-runtime") => Startup::Masked,
            Some("static" | "indirect" | "generated") => Startup::Static,
            _ => Startup::Transient,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Startup::Enabled => tr("At login"),
            Startup::Disabled => tr("Off"),
            Startup::Static => tr("When needed"),
            Startup::Autostart => tr("Autostart"),
            Startup::Masked => tr("Blocked"),
            Startup::Transient => "—",
        }
    }

    /// Can the user switch it on or off here?
    pub fn switchable(self) -> bool {
        matches!(self, Startup::Enabled | Startup::Disabled)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Service {
    /// The unit name, e.g. `pipewire.service`.
    pub name: String,
    pub description: String,
    pub status: Status,
    pub startup: Startup,
    pub main_pid: u32,
    /// Memory of the whole unit (its cgroup), when it runs.
    pub memory: Option<u64>,
}

impl Service {
    /// The name people read: the description, or the unit name without `.service`.
    pub fn title(&self) -> String {
        if self.description.is_empty() { self.short_name() } else { self.description.clone() }
    }

    /// The unit name without `.service`, with systemd's `\x2d` escapes undone.
    pub fn short_name(&self) -> String {
        unescape(self.name.strip_suffix(".service").unwrap_or(&self.name))
    }

    /// Stopping or restarting it would end the session itself: the bus every
    /// app talks through, the compositor, the session manager.
    pub fn session_critical(&self) -> bool {
        const CRITICAL: &[&str] = &[
            "dbus.service",
            "dbus-broker.service",
            "plasma-kwin_wayland.service",
            "plasma-kwin_x11.service",
            "plasma-ksmserver.service",
            "plasma-workspace.target",
            "org.gnome.Shell@wayland.service",
            "org.gnome.Shell@x11.service",
            "gnome-session-manager@gnome.service",
        ];
        CRITICAL.contains(&self.name.as_str())
    }
}

/// Services from loaded units plus installed unit files that are not loaded
/// (disabled ones), sorted: failed first, then running, then the rest, by title.
/// Transient units (apps the desktop launched, `systemd-run` commands) are
/// processes, not services: they are left to the Processes tab unless failed.
pub fn merge(units: Vec<UnitRow>, files: Vec<(String, String)>, extra: impl Fn(&str) -> (u32, Option<u64>)) -> Vec<Service> {
    let file_state = |name: &str| files.iter().find(|(p, _)| p.rsplit('/').next() == Some(name)).map(|(_, s)| s.as_str());
    let mut out: Vec<Service> = units
        .iter()
        .filter(|u| u.0.ends_with(".service") && u.2 != "not-found")
        .filter(|u| Status::from(&u.3, &u.4) == Status::Failed || Startup::from(file_state(&u.0), &u.0) != Startup::Transient)
        .map(|u| {
            let status = Status::from(&u.3, &u.4);
            let (main_pid, memory) = if status.active() { extra(&u.0) } else { (0, None) };
            Service {
                name: u.0.clone(),
                description: u.1.clone(),
                status,
                startup: Startup::from(file_state(&u.0), &u.0),
                main_pid,
                memory,
            }
        })
        .collect();
    for (path, state) in &files {
        let Some(name) = path.rsplit('/').next() else { continue };
        // Templates (`foo@.service`) are not services until instantiated.
        if !name.ends_with(".service") || name.ends_with("@.service") || out.iter().any(|s| s.name == name) {
            continue;
        }
        out.push(Service {
            name: name.to_string(),
            description: String::new(),
            status: Status::Stopped,
            startup: Startup::from(Some(state), name),
            main_pid: 0,
            memory: None,
        });
    }
    out.sort_by(|a, b| {
        let rank = |s: &Service| match s.status {
            Status::Failed => 0,
            Status::Running | Status::Starting | Status::Stopping => 1,
            Status::Done => 2,
            Status::Stopped => 3,
        };
        rank(a).cmp(&rank(b)).then_with(|| a.title().to_lowercase().cmp(&b.title().to_lowercase()))
    });
    out
}

/// Undoes systemd's unit name escaping (`app-brave\x2dbrowser` → `app-brave-browser`).
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut bytes = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("\\x") {
        out.push_str(&rest[..i]);
        match u8::from_str_radix(rest.get(i + 2..i + 4).unwrap_or(""), 16) {
            Ok(b) => {
                bytes.clear();
                bytes.push(b);
                out.push_str(&String::from_utf8_lossy(&bytes));
                rest = &rest[i + 4..];
            }
            Err(_) => {
                out.push_str("\\x");
                rest = &rest[i + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A connection to the user's service manager.
pub struct Manager {
    conn: Connection,
    /// The manager's bus name (always `Some` today; `None` would be a
    /// peer-to-peer socket).
    dest: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

impl Manager {
    pub fn connect() -> zbus::Result<Manager> {
        if let Ok(conn) = Connection::session() {
            let m = Manager { conn, dest: Some(DEST) };
            if m.call::<()>(PATH, "org.freedesktop.DBus.Peer", "Ping", &()).is_ok() {
                return Ok(m);
            }
        }
        // A nested session's own bus has no systemd on it: the user bus
        // (where `systemd --user` lives) is at $XDG_RUNTIME_DIR/bus.
        let bus = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .filter(|d| d.join("bus").exists())
            .unwrap_or_else(|| format!("/run/user/{}", super::kill::my_uid()).into())
            .join("bus");
        let conn = zbus::blocking::connection::Builder::address(format!("unix:path={}", bus.display()).as_str())?.build()?;
        Ok(Manager { conn, dest: Some(DEST) })
    }

    fn call<R>(
        &self,
        path: &str,
        iface: &str,
        method: &str,
        body: &(impl zbus::export::serde::Serialize + zbus::zvariant::DynamicType),
    ) -> zbus::Result<R>
    where
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        self.conn.call_method(self.dest, path, Some(iface), method, body)?.body().deserialize::<R>()
    }

    fn property(&self, path: &str, iface: &str, name: &str) -> Option<OwnedValue> {
        self.call::<OwnedValue>(path, "org.freedesktop.DBus.Properties", "Get", &(iface, name)).ok()
    }

    pub fn list(&self) -> zbus::Result<Vec<Service>> {
        let units: Vec<UnitRow> = self.call(PATH, MANAGER, "ListUnits", &())?;
        let files: Vec<(String, String)> = self.call(PATH, MANAGER, "ListUnitFiles", &()).unwrap_or_default();
        let paths: Vec<(String, String)> = units.iter().map(|u| (u.0.clone(), u.6.to_string())).collect();
        Ok(merge(units, files, |name| {
            let Some((_, path)) = paths.iter().find(|(n, _)| n == name) else { return (0, None) };
            let pid = self.property(path, "org.freedesktop.systemd1.Service", "MainPID").and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            // u64::MAX: memory accounting is off for this unit.
            let mem = self
                .property(path, "org.freedesktop.systemd1.Service", "MemoryCurrent")
                .and_then(|v| u64::try_from(v).ok())
                .filter(|m| *m != u64::MAX);
            (pid, mem)
        }))
    }

    /// Does `action` to the unit `name`. Changes a real service: never from tests.
    pub fn act(&self, name: &str, action: Action) -> zbus::Result<()> {
        match action {
            Action::Start => self.call::<OwnedObjectPath>(PATH, MANAGER, "StartUnit", &(name, "replace")).map(drop),
            Action::Stop => self.call::<OwnedObjectPath>(PATH, MANAGER, "StopUnit", &(name, "replace")).map(drop),
            Action::Restart => self.call::<OwnedObjectPath>(PATH, MANAGER, "RestartUnit", &(name, "replace")).map(drop),
            Action::Enable => {
                self.call::<(bool, Vec<(String, String, String)>)>(PATH, MANAGER, "EnableUnitFiles", &(vec![name], false, false))?;
                self.call::<()>(PATH, MANAGER, "Reload", &())
            }
            Action::Disable => {
                self.call::<Vec<(String, String, String)>>(PATH, MANAGER, "DisableUnitFiles", &(vec![name], false))?;
                self.call::<()>(PATH, MANAGER, "Reload", &())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(name: &str, desc: &str, load: &str, active: &str, sub: &str) -> UnitRow {
        let p = OwnedObjectPath::try_from("/org/freedesktop/systemd1/unit/x").unwrap();
        (name.into(), desc.into(), load.into(), active.into(), sub.into(), String::new(), p.clone(), 0, String::new(), p)
    }

    #[test]
    fn words_for_states() {
        assert_eq!(Status::from("active", "running"), Status::Running);
        assert_eq!(Status::from("active", "exited"), Status::Done);
        assert_eq!(Status::from("failed", "failed"), Status::Failed);
        assert_eq!(Status::from("inactive", "dead"), Status::Stopped);
        assert_eq!(Startup::from(Some("enabled"), "a.service"), Startup::Enabled);
        assert_eq!(Startup::from(Some("static"), "a.service"), Startup::Static);
        assert_eq!(Startup::from(None, "app-steam@autostart.service"), Startup::Autostart);
        assert_eq!(Startup::from(None, "run-u42.service"), Startup::Transient);
        assert!(Startup::Disabled.switchable() && !Startup::Static.switchable());
    }

    #[test]
    fn merges_units_and_files() {
        let units = vec![
            unit("pipewire.service", "PipeWire Multimedia Service", "loaded", "active", "running"),
            unit("broken.service", "Broken", "loaded", "failed", "failed"),
            unit("gone.service", "", "not-found", "inactive", "dead"),
            unit("pipewire.socket", "PipeWire socket", "loaded", "active", "listening"),
            unit("setup.service", "One-off setup", "loaded", "active", "exited"),
            unit("run-u42.service", "[systemd-run] sleep", "loaded", "active", "running"),
            unit("run-u43.service", "[systemd-run] false", "loaded", "failed", "failed"),
        ];
        let files = vec![
            ("/usr/lib/systemd/user/pipewire.service".to_string(), "enabled".to_string()),
            ("/home/u/.config/systemd/user/syncthing.service".to_string(), "disabled".to_string()),
            ("/usr/lib/systemd/user/foo@.service".to_string(), "static".to_string()),
            ("/usr/lib/systemd/user/setup.service".to_string(), "static".to_string()),
            ("/usr/lib/systemd/user/broken.service".to_string(), "enabled".to_string()),
        ];
        let s = merge(units, files, |name| if name == "pipewire.service" { (1234, Some(8 << 20)) } else { (0, None) });
        let names: Vec<&str> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["run-u43.service", "broken.service", "pipewire.service", "setup.service", "syncthing.service"],
            "failed, running, done, stopped; a transient unit only when it failed"
        );
        assert_eq!((s[2].main_pid, s[2].memory, s[2].startup), (1234, Some(8 << 20), Startup::Enabled));
        assert_eq!(s[4].title(), "syncthing", "an unloaded file has no description: its name");
        assert_eq!(s[4].startup, Startup::Disabled);
        assert_eq!(s[3].main_pid, 0);
        assert_eq!(unescape("app-brave\\x2dbrowser@1"), "app-brave-browser@1");
        assert_eq!(unescape("a\\xZZb"), "a\\xZZb", "not an escape: kept");
    }

    /// Reads (only reads) the real user manager: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn lists_the_real_user_services() {
        let m = Manager::connect().expect("user manager");
        let s = m.list().expect("list");
        assert!(!s.is_empty());
        eprintln!("{} services, {} running", s.len(), s.iter().filter(|s| s.status == Status::Running).count());
    }

    #[test]
    fn the_session_itself_is_critical() {
        let s = |n: &str| Service {
            name: n.into(),
            description: String::new(),
            status: Status::Running,
            startup: Startup::Static,
            main_pid: 0,
            memory: None,
        };
        assert!(s("dbus-broker.service").session_critical());
        assert!(s("plasma-kwin_wayland.service").session_critical());
        assert!(!s("pipewire.service").session_critical());
    }
}
