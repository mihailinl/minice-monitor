//! Raise the window when a later launch asks for it (single instance).
//!
//! Wayland has no "unminimize" or "raise" a client can just do: the
//! compositor raises a surface handed an xdg-activation token. The launcher
//! (Plasma's task manager, the load widget) gives the second process a token
//! in `XDG_ACTIVATION_TOKEN`; it is passed over D-Bus and used here. Without
//! one we ask for our own; KWin may then only mark the window as wanting
//! attention, which is its focus-stealing rule, not ours to override.

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::{xdg_activation_token_v1, xdg_activation_v1};

#[derive(Default)]
struct State {
    token: Option<String>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_activation_v1::XdgActivationV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &xdg_activation_v1::XdgActivationV1,
        _: xdg_activation_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_activation_token_v1::XdgActivationTokenV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_activation_token_v1::XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            state.token = Some(token);
        }
    }
}

/// Activates the window with `token`, or with a token of our own when it is empty.
/// Returns false when the compositor has no xdg-activation (not Wayland, old compositor).
pub fn activate(w: &dyn iced::window::Window, token: &str) -> bool {
    try_activate(w, token).is_some()
}

fn try_activate(w: &dyn iced::window::Window, token: &str) -> Option<()> {
    let RawDisplayHandle::Wayland(d) = w.display_handle().ok()?.as_raw() else { return None };
    let RawWindowHandle::Wayland(h) = w.window_handle().ok()?.as_raw() else { return None };
    // SAFETY: winit's display pointer outlives this call; a foreign backend never closes it.
    let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(d.display.as_ptr().cast()) };
    let conn = Connection::from_backend(backend);
    let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    // SAFETY: winit's wl_surface pointer, valid while the window lives (we are inside window::run).
    let sid = unsafe { wayland_backend::client::ObjectId::from_ptr(WlSurface::interface(), h.surface.as_ptr().cast()) }.ok()?;
    let surface = WlSurface::from_id(&conn, sid).ok()?;
    let activation: xdg_activation_v1::XdgActivationV1 = globals.bind(&qh, 1..=1, ()).ok()?;
    let mut state = State::default();
    let token = if token.is_empty() {
        let t = activation.get_activation_token(&qh, ());
        t.set_surface(&surface);
        t.set_app_id(super::APP_ID.to_string());
        t.commit();
        queue.roundtrip(&mut state).ok()?;
        t.destroy();
        state.token.take()?
    } else {
        token.to_string()
    };
    activation.activate(token, &surface);
    activation.destroy();
    conn.flush().ok()?;
    Some(())
}

/// Raises the window through KWin's scripting interface (KDE only): the way
/// to bring a window back without a launcher's token, as `kdotool` does.
/// Runs a two-line script that unminimizes and activates the window of this
/// process. Returns false when KWin is not on the session bus.
pub fn kwin_raise() -> bool {
    try_kwin_raise().is_some()
}

fn try_kwin_raise() -> Option<()> {
    let pid = std::process::id();
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("minice-monitor-raise-{pid}.js"));
    let script = format!(
        "for (const w of workspace.windowList()) {{ if (w.pid === {pid} && w.normalWindow) {{ w.minimized = false; workspace.activeWindow = w; }} }}\n"
    );
    std::fs::write(&path, script).ok()?;
    let name = format!("minice-monitor-raise-{pid}");
    let result = (|| {
        let conn = zbus::blocking::Connection::session().ok()?;
        // A script of this name left over from a crash would make loadScript fail.
        let _ = conn.call_method(Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), "unloadScript", &(name.as_str(),));
        let reply = conn
            .call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "loadScript",
                &(path.to_string_lossy().as_ref(), name.as_str()),
            )
            .ok()?;
        let id: i32 = reply.body().deserialize().ok()?;
        if id < 0 {
            return None;
        }
        conn.call_method(Some("org.kde.KWin"), format!("/Scripting/Script{id}").as_str(), Some("org.kde.kwin.Script"), "run", &()).ok()?;
        let _ = conn.call_method(Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), "unloadScript", &(name.as_str(),));
        Some(())
    })();
    let _ = std::fs::remove_file(&path);
    result
}
