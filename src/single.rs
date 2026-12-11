//! One window per session. The first instance owns the D-Bus name
//! `org.minice.Monitor`; a later launch (`minice-monitor --tab processes`
//! from the desktop's load widget) asks it to show itself on that tab and exits.

use std::sync::mpsc::Sender;

pub const NAME: &str = "org.minice.Monitor";
pub const PATH: &str = "/org/minice/Monitor";

/// What a later launch asked for: a tab ("" keeps the current one) and its
/// activation token (`XDG_ACTIVATION_TOKEN`, "" when there is none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Show {
    pub tab: String,
    pub token: String,
}

struct Service {
    tx: std::sync::Mutex<Sender<Show>>,
}

#[zbus::interface(name = "org.minice.Monitor")]
impl Service {
    /// Raise the window and switch to `tab` (overview, processes, history; "" keeps it).
    fn show(&self, tab: String, token: String) {
        let _ = self.tx.lock().map(|tx| tx.send(Show { tab, token }));
    }
}

pub enum Claim {
    /// This is the first instance: keep the connection alive while running.
    Primary(zbus::blocking::Connection),
    /// Another instance took the request.
    Forwarded,
    /// No session bus: run without single-instance.
    NoBus,
}

/// Owns the name, or hands `tab` to the instance that does.
pub fn claim(tab: Option<&str>, tx: Sender<Show>) -> Claim {
    let Ok(conn) = zbus::blocking::Connection::session() else { return Claim::NoBus };
    if conn.object_server().at(PATH, Service { tx: std::sync::Mutex::new(tx) }).is_err() {
        return Claim::NoBus;
    }
    use zbus::fdo::RequestNameFlags;
    match conn.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()) {
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner) | Ok(zbus::fdo::RequestNameReply::AlreadyOwner) => Claim::Primary(conn),
        _ => {
            let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
            let sent = conn.call_method(Some(NAME), PATH, Some(NAME), "Show", &(tab.unwrap_or(""), token.as_str()));
            if sent.is_ok() { Claim::Forwarded } else { Claim::NoBus }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Uses the real session bus when there is one, under a test name, so it
    // never meets a running Monitor.
    #[test]
    fn second_claim_forwards_to_the_first() {
        let Ok(conn) = zbus::blocking::Connection::session() else { return };
        let name = format!("org.minice.MonitorTest{}", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        conn.object_server().at(PATH, Service { tx: std::sync::Mutex::new(tx) }).unwrap();
        conn.request_name(name.as_str()).unwrap();
        let other = zbus::blocking::Connection::session().unwrap();
        other.call_method(Some(name.as_str()), PATH, Some(NAME), "Show", &("processes", "tok")).unwrap();
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(got, Show { tab: "processes".into(), token: "tok".into() });
    }
}
