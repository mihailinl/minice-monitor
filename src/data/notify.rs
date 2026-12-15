//! Desktop notifications through `org.freedesktop.Notifications` on the session bus (KDE, GNOME and others serve it).

use crate::lang::tr;
use std::collections::HashMap;
use zbus::zvariant::Value;

/// Shows a critical notification (it stays until dismissed) on a thread of its own; a desktop without a
/// notification service is ignored.
pub fn critical(summary: String, body: String) {
    std::thread::spawn(move || {
        let sent = zbus::blocking::Connection::session().and_then(|c| {
            let mut hints: HashMap<&str, Value> = HashMap::new();
            hints.insert("urgency", Value::U8(2));
            hints.insert("desktop-entry", Value::from(crate::ui::APP_ID));
            c.call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(tr("Monitor"), 0u32, crate::ui::APP_ID, summary.as_str(), body.as_str(), Vec::<&str>::new(), hints, -1i32),
            )
            .map(|_| ())
        });
        if let Err(e) = sent {
            eprintln!("minice-monitor: notification not shown: {e}");
        }
    });
}
