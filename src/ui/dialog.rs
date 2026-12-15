//! Dialogs over a dimmed window: End task / Force quit, and a process's
//! Properties. Both share the scrim and the card (menu plate, radius 22,
//! the deep shadow), and slide 8 px up while they fade in.

use super::parts::{self, SMALL};
use super::{Ending, Msg, Phase, glyphs};
use crate::data::details::{self, Details};
use crate::format;
use crate::lang::{fill, tr, trf, trk, trn};
use iced::widget::{Column, Space, button, column, container, mouse_area, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Padding};
use minice_glass::{Tokens, fonts};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// A process's Properties, read when the dialog opens.
#[derive(Debug, Clone)]
pub struct Props {
    pub name: String,
    pub icon: Option<Arc<Path>>,
    pub details: Details,
    /// For an app row: how many processes it has and their memory in all.
    pub group: Option<(usize, u64)>,
    pub show_env: bool,
    pub opened: Instant,
}

const SCRIM: Color = Color::from_rgb(4.0 / 255.0, 5.0 / 255.0, 8.0 / 255.0);

/// The card on the scrim. `window_radius` is the window's corner radius
/// (0 when maximized): the scrim follows it, so the corners dim too.
pub(super) fn frame<'a>(
    t: &Tokens,
    content: impl Into<Element<'a, Msg>>,
    width: f32,
    opened: Instant,
    now: Instant,
    window_radius: f32,
) -> Element<'a, Msg> {
    let p = minice_glass::motion::progress(opened, super::DIALOG_IN, now);
    let scrim = Color { a: 0.45 * p, ..SCRIM };
    let menu = t.menu;
    let card = container(content).width(width).padding(20).style(move |_| container::Style {
        background: Some(menu.into()),
        border: Border { radius: 22.0.into(), width: 0.0, color: Color::TRANSPARENT },
        shadow: iced::Shadow { color: Color { a: 0.75, ..SCRIM }, offset: iced::Vector::new(0.0, 24.0), blur_radius: 60.0 },
        ..Default::default()
    });
    let card = container(card).padding(Padding { top: (1.0 - p) * 8.0, ..Padding::ZERO });
    // Clicks on the scrim do nothing (the dialog decides); the window stays put.
    mouse_area(container(card).center(Length::Fill).padding(24).style(move |_| container::Style {
        background: Some(scrim.into()),
        border: Border { radius: window_radius.into(), ..Default::default() },
        ..Default::default()
    }))
    .into()
}

pub(super) fn pill<'a>(label: &'a str, fg: Color, bg: Color, hover: Color, msg: Option<Msg>, bold: bool) -> Element<'a, Msg> {
    let b = button(container(text(label).size(14).font(if bold { fonts::SEMIBOLD } else { fonts::MEDIUM }).color(fg)).center_y(36))
        .height(36)
        .padding([0, 16])
        .style(move |_, st| button::Style {
            background: Some(
                match st {
                    button::Status::Hovered => hover,
                    button::Status::Disabled => Color { a: bg.a * 0.6, ..bg },
                    _ => bg,
                }
                .into(),
            ),
            border: Border { radius: 999.0.into(), ..Default::default() },
            text_color: fg,
            ..Default::default()
        });
    match msg {
        Some(m) => b.on_press(m).into(),
        None => b.into(),
    }
}

pub(super) fn cancel<'a>(t: &Tokens, label: &'a str, msg: Msg) -> Element<'a, Msg> {
    pill(label, t.ink, t.field, t.white(0.12), Some(msg), false)
}

/// The End task dialog: confirm, then force quit if it is still running
/// after the grace time. Force quit from the menu asks straight away.
pub fn end_task<'a>(t: &Tokens, e: &Ending, now: Instant, window_radius: f32) -> Element<'a, Msg> {
    let (title, body, action, msg) = match e.phase {
        Phase::Confirm | Phase::Ending(_) if e.force => (
            trf("Force quit {name}?", &[("name", &e.name)]),
            tr("It stops at once, without a chance to save. Unsaved work will be lost.").to_string(),
            tr("Force quit"),
            Msg::ForceQuit,
        ),
        Phase::Confirm | Phase::Ending(_) => {
            let n = e.targets.len();
            let body = if n == 1 {
                tr("Unsaved work in it will be lost.").to_string()
            } else {
                trn("Unsaved work in its {n} process will be lost.|Unsaved work in its {n} processes will be lost.", n as u64)
            };
            (trf("End {name}?", &[("name", &e.name)]), body, tr("End task"), Msg::Confirm)
        }
        Phase::Stuck => (
            trf("{name} is still running", &[("name", &e.name)]),
            tr("Force quit stops it at once. Unsaved work will be lost.").to_string(),
            tr("Force quit"),
            Msg::ForceQuit,
        ),
    };
    let busy = matches!(e.phase, Phase::Ending(_));
    let danger = t.danger;
    let brighter = Color { r: (danger.r * 1.08).min(1.0), g: (danger.g * 1.08).min(1.0), b: (danger.b * 1.08).min(1.0), ..danger };
    let act = pill(action, Color::from_rgb8(0x1a, 0x0b, 0x0e), danger, brighter, (!busy).then_some(msg), true);
    let head = row![parts::app_tile(t, e.icon.as_deref(), glyphs::GEAR, 40.0), text(title).size(17).font(fonts::SEMIBOLD).color(t.ink)]
        .spacing(12)
        .align_y(Alignment::Center);
    let content = column![
        head,
        text(body).size(14).color(t.muted).line_height(1.5),
        row![Space::new().width(Length::Fill), cancel(t, tr("Cancel"), Msg::Cancel), act].spacing(8)
    ]
    .spacing(16);
    frame(t, content, 380.0, e.opened, now, window_radius)
}

/// Stop a user service? The session keeps running; apps that use the
/// service may stop working until it starts again.
pub fn stop_service<'a>(
    t: &Tokens,
    s: &crate::data::services::Service,
    opened: Instant,
    now: Instant,
    window_radius: f32,
) -> Element<'a, Msg> {
    let danger = t.danger;
    let brighter = Color { r: (danger.r * 1.08).min(1.0), g: (danger.g * 1.08).min(1.0), b: (danger.b * 1.08).min(1.0), ..danger };
    let content = column![
        text(trf("Stop {name}?", &[("name", &s.title())])).size(17).font(fonts::SEMIBOLD).color(t.ink),
        text(trf("Apps that use {name} may stop working until it starts again.", &[("name", &s.name)]))
            .size(14)
            .color(t.muted)
            .line_height(1.5),
        row![
            Space::new().width(Length::Fill),
            cancel(t, tr("Cancel"), Msg::Cancel),
            pill(tr("Stop"), Color::from_rgb8(0x1a, 0x0b, 0x0e), danger, brighter, Some(Msg::SvcStop), true)
        ]
        .spacing(8)
    ]
    .spacing(16);
    frame(t, content, 400.0, opened, now, window_radius)
}

/// The memory line: "412 MB private · 120 MB files · 8 MB shared · 2 MB swap".
pub fn memory_line(m: &details::Memory) -> String {
    let mut s = trf(
        "{private} private · {files} files · {shared} shared",
        &[("private", &format::mem(m.anon)), ("files", &format::mem(m.file)), ("shared", &format::mem(m.shmem))],
    );
    if m.swap > 0 {
        s.push_str(" · ");
        s.push_str(&trf("{swap} swap", &[("swap", &format::mem(m.swap))]));
    }
    s
}

/// The rows shown in a monospace font (paths and commands).
const MONO_ROWS: [&str; 3] = [trk!("Executable"), trk!("Command line"), trk!("App scope")];

/// The rows of the Properties dialog: (label key, value); the label is translated where it is shown.
pub fn property_rows(p: &Props, now_secs: u64) -> Vec<(&'static str, String)> {
    let d = &p.details;
    let none = || "—".to_string();
    let mut exe = d.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_else(|| tr("Not readable").into());
    if d.exe_deleted {
        exe.push_str(tr(" (replaced since it started)"));
    }
    let level = crate::data::priority::LEVELS[crate::data::priority::level_of(d.nice)].0;
    let mut rows = vec![
        (MONO_ROWS[0], exe),
        (MONO_ROWS[1], if d.cmdline.is_empty() { none() } else { shorten(&d.cmdline.join(" "), 600) }),
        (trk!("User"), details::user_name(d.uid)),
        (trk!("Started"), d.started.map(|s| format::started(s, now_secs)).unwrap_or_else(none)),
        (trk!("CPU time"), format::cpu_time(d.cpu_secs)),
        (trk!("Memory"), memory_line(&d.memory)),
        (trk!("Threads"), format::count(d.threads as u64)),
        (trk!("Open files"), d.open_files.map(|n| format::count(n as u64)).unwrap_or_else(|| tr("Not readable").into())),
        (MONO_ROWS[2], if d.cgroup.is_empty() { none() } else { details::scope(&d.cgroup).to_string() }),
        (trk!("Priority"), format!("{} (nice {})", tr(level), d.nice)),
    ];
    if let Some((n, mem)) = p.group {
        rows.insert(
            0,
            (
                trk!("App"),
                fill(&trn("{n} process · {total} in all|{n} processes · {total} in all", n as u64), &[("total", &format::mem(mem))]),
            ),
        );
    }
    rows
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

pub fn properties<'a>(t: &Tokens, p: &Props, now: Instant, window_radius: f32) -> Element<'a, Msg> {
    let d = &p.details;
    let now_secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let head = row![
        parts::app_tile(t, p.icon.as_deref(), glyphs::GEAR, 40.0),
        column![
            text(p.name.clone()).size(17).font(fonts::SEMIBOLD).color(t.ink).wrapping(text::Wrapping::None),
            text(format!("PID {} · {}", d.target.pid, details::state_word(d.state))).size(SMALL).color(t.muted),
        ]
        .spacing(2)
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let mut grid = Column::new().spacing(8);
    for (label, value) in property_rows(p, now_secs) {
        let mono = MONO_ROWS.contains(&label);
        let v = text(value).size(if mono { 12 } else { 13 }).color(t.ink).font(if mono { parts::mono() } else { fonts::SANS });
        grid = grid.push(row![text(tr(label)).size(13).color(t.muted).width(110), v.width(Length::Fill)].spacing(12));
    }
    let line = t.white(0.06);
    let rule = || {
        container(Space::new().height(1))
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(line.into()), ..Default::default() })
    };
    let mut body = column![head, rule(), grid].spacing(14);

    // The environment, behind a disclosure: it is long, and may hold tokens.
    match &d.env {
        Some(env) => {
            let (muted, white8) = (t.muted, t.white(0.08));
            let toggle = button(
                row![
                    parts::icon(if p.show_env { glyphs::CHEVRON_DOWN } else { glyphs::CHEVRON_RIGHT }, 14.0, 1.7, muted),
                    text(trn("Environment ({n} variable)|Environment ({n} variables)", env.len() as u64)).size(13).color(t.ink),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .on_press(Msg::ToggleEnv)
            .style(move |_, st| button::Style {
                background: matches!(st, button::Status::Hovered | button::Status::Pressed).then(|| white8.into()),
                border: Border { radius: 999.0.into(), ..Default::default() },
                ..Default::default()
            });
            body = body.push(rule()).push(toggle);
            if p.show_env {
                let mut lines = Column::new().spacing(2);
                for v in env {
                    lines = lines.push(text(shorten(v, 400)).size(12).font(parts::mono()).color(t.ink));
                }
                let field = t.field;
                body = body.push(
                    container(
                        scrollable(container(lines).width(Length::Fill).padding(Padding { right: 12.0, ..Padding::ZERO }))
                            .style(parts::scroll_style),
                    )
                    .width(Length::Fill)
                    .max_height(196)
                    .padding([8, 10])
                    .style(move |_| container::Style {
                        background: Some(field.into()),
                        border: Border { radius: 12.0.into(), ..Default::default() },
                        ..Default::default()
                    }),
                );
            }
        }
        None => body = body.push(text(tr("Environment: not readable (another user's process)")).size(SMALL).color(t.muted)),
    }
    body = body.push(row![Space::new().width(Length::Fill), cancel(t, tr("Close"), Msg::CloseProps)]);
    frame(t, body, 560.0, p.opened, now, window_radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::kill::Target;

    fn props() -> Props {
        Props {
            name: "Steam".into(),
            icon: None,
            details: Details {
                target: Target { pid: 42, start: 1 },
                exe: Some("/usr/lib/steam/steam".into()),
                exe_deleted: false,
                cmdline: vec!["steam".into(), "-silent".into()],
                uid: 0,
                started: None,
                cpu_secs: 723.0,
                threads: 84,
                nice: 10,
                state: 'S',
                memory: details::Memory { anon: 400 << 20, file: 120 << 20, shmem: 8 << 20, swap: 0 },
                open_files: None,
                cgroup: "/user.slice/app.slice/app-steam-1.scope".into(),
                env: None,
            },
            group: Some((18, 626 << 20)),
            show_env: false,
            opened: Instant::now(),
        }
    }

    #[test]
    fn property_rows_read_like_words() {
        let rows = property_rows(&props(), 0);
        let get = |k: &str| rows.iter().find(|(l, _)| *l == k).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(rows[0].0, "App", "a group row says how big the app is first");
        assert_eq!(get("App"), "18 processes · 626 MB in all");
        assert_eq!(get("Command line"), "steam -silent");
        assert_eq!(get("CPU time"), "12 m 3 s");
        assert_eq!(get("Memory"), "400 MB private · 120 MB files · 8 MB shared");
        assert_eq!(get("Open files"), "Not readable");
        assert_eq!(get("App scope"), "app-steam-1.scope");
        assert_eq!(get("Priority"), "Low (nice 10)");
        assert_eq!(get("Started"), "—");
        assert_eq!(get("User"), "root");
        let mut p = props();
        p.details.exe_deleted = true;
        p.details.memory.swap = 2 << 20;
        let rows = property_rows(&p, 0);
        assert!(rows.iter().any(|(l, v)| *l == "Executable" && v.ends_with("(replaced since it started)")));
        assert!(rows.iter().any(|(l, v)| *l == "Memory" && v.ends_with("· 2 MB swap")));
        assert_eq!(shorten("abcdef", 3), "abc…");
    }
}
