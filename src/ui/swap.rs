//! The Memory & swap dialog of an app (row menu › Memory & swap…): keep it
//! in RAM, protect its memory, now or for every launch, and a read-only
//! summary of the system's swap. The work is in `data::swapctl`.

use super::dialog::{cancel, frame, pill};
use super::parts::{self, SMALL};
use super::{Msg, glyphs};
use crate::data::Root;
use crate::data::apps::App;
use crate::data::swapctl::{self, AppUnit, PROTECT, Report, Settings, SystemSwap};
use crate::format;
use crate::lang::{tr, trf};
use iced::widget::{Column, Space, button, column, container, row, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use minice_glass::{Tokens, fonts, glyph};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Until the app closes.
    Now,
    /// Monitor's drop-in: every launch.
    Always,
    /// Remove Monitor's drop-in, back to what is left.
    Reset,
    SwapOut,
}

#[derive(Debug, Clone)]
pub enum SwapMsg {
    Report(Result<Report, String>),
    Keep(bool),
    Protect(u64),
    Do(Action),
    /// An action finished: what to say.
    Done(Result<String, String>),
    Close,
}

#[derive(Debug, Clone)]
pub struct SwapDlg {
    pub name: String,
    pub icon: Option<Arc<Path>>,
    pub unit: Result<AppUnit, &'static str>,
    /// The cgroup's last part, shown under the name (a scope, a service, a session).
    pub scope: String,
    /// The app's processes' swap (`VmSwap`) when it opened: for apps
    /// without a scope, whose cgroup cannot say.
    pub procs_swap: u64,
    pub report: Option<Result<Report, String>>,
    pub system: SystemSwap,
    pub chosen: Settings,
    pub busy: bool,
    pub note: Option<Result<String, String>>,
    pub opened: Instant,
}

fn reread(unit: AppUnit) -> Task<Msg> {
    super::off_thread(move || swapctl::report(&Root::system(), &unit), |r| Msg::Swap(SwapMsg::Report(r)))
}

impl SwapDlg {
    pub fn open(app: &App) -> (SwapDlg, Task<Msg>) {
        let root = Root::system();
        let unit = swapctl::app_unit(app, crate::data::kill::my_uid());
        let task = match &unit {
            Ok(u) => reread(u.clone()),
            Err(_) => Task::none(),
        };
        let dlg = SwapDlg {
            name: app.name.clone(),
            icon: app.icon_path.clone(),
            scope: app.procs.first().map(|p| crate::data::details::scope(&p.fixed.cgroup).to_string()).unwrap_or_default(),
            procs_swap: swapctl::processes_swap(&root, app.procs.iter().map(|p| p.pid)),
            unit,
            report: None,
            system: swapctl::read_system(&root),
            chosen: Settings::default(),
            busy: false,
            note: None,
            opened: Instant::now(),
        };
        (dlg, task)
    }

    /// What the unit has now, once read.
    fn current(&self) -> Option<&Report> {
        self.report.as_ref()?.as_ref().ok()
    }

    /// Which buttons work: (Apply now, Always, Reset).
    pub fn can(&self) -> (bool, bool, bool) {
        let Some(r) = self.current().filter(|_| !self.busy) else { return (false, false, false) };
        let now = self.chosen != r.state.settings();
        let always = r.own != Some(self.chosen);
        let reset = r.own.is_some() || r.state.settings() != Settings::default();
        (now, always, reset)
    }

    /// Handles a message of the dialog; `false` from `Close`.
    pub fn update(&mut self, m: SwapMsg) -> (bool, Task<Msg>) {
        match m {
            SwapMsg::Close => return (false, Task::none()),
            SwapMsg::Report(r) => {
                if let Ok(rep) = &r
                    && (self.report.is_none() || self.busy)
                {
                    self.chosen = rep.state.settings();
                }
                self.busy = false;
                self.report = Some(r);
            }
            SwapMsg::Keep(on) => self.chosen.keep_in_ram = on,
            SwapMsg::Protect(b) => self.chosen.protect = b,
            SwapMsg::Do(a) => {
                let Ok(u) = self.unit.clone() else { return (true, Task::none()) };
                self.busy = true;
                self.note = None;
                let (s, name) = (self.chosen, self.name.clone());
                let work = move || -> Result<String, String> {
                    match a {
                        Action::Now => swapctl::apply_now(&u.unit, s).map(|_| tr("Applied until the app closes.").to_string()),
                        Action::Always => {
                            let dir = swapctl::unit_dir()?;
                            swapctl::apply_always(&dir, &u.unit, &name, s).map(|f| {
                                trf(
                                    "Applied, and for every launch ({file}).",
                                    &[("file", &f.file_name().unwrap_or_default().to_string_lossy())],
                                )
                            })
                        }
                        Action::Reset => {
                            let dir = swapctl::unit_dir()?;
                            swapctl::reset(&dir, &u.unit).map(|_| tr("Monitor's setting removed.").to_string())
                        }
                        Action::SwapOut => swapctl::swap_out(&Root::system(), &u.cgroup).map(|_| tr("Moved to swap.").to_string()),
                    }
                };
                return (true, super::off_thread(work, |r| Msg::Swap(SwapMsg::Done(r))));
            }
            SwapMsg::Done(r) => {
                self.note = Some(r);
                self.system = swapctl::read_system(&Root::system());
                if let Ok(u) = self.unit.clone() {
                    return (true, reread(u));
                }
                self.busy = false;
            }
        }
        (true, Task::none())
    }
}

/// "1.2 GB in RAM · 340 MB in swap"
pub fn use_line(mem: Option<u64>, swap: u64) -> String {
    match mem {
        Some(m) => trf("{ram} in RAM · {swap} in swap", &[("ram", &format::mem(m)), ("swap", &format::mem(swap))]),
        None => trf("{swap} in swap", &[("swap", &format::mem(swap))]),
    }
}

/// "Swap: not allowed · Protected: 2 GB"
pub fn limits_line(s: Settings) -> String {
    let swap = if s.keep_in_ram { tr("Swap not allowed") } else { tr("Swap allowed") };
    let low =
        if s.protect == 0 { tr("nothing protected").to_string() } else { trf("{size} protected", &[("size", &format::mem(s.protect))]) };
    format!("{swap} · {low}")
}

/// Where the current values come from, in words.
pub fn source_line(r: &Report) -> String {
    let mut parts = Vec::new();
    if r.own.is_some() {
        parts.push(tr("Monitor, for every launch").to_string());
    }
    if !r.foreign.is_empty() {
        parts.push(trf("another drop-in Monitor leaves alone: {files}", &[("files", &r.foreign.join(", "))]));
    }
    if parts.is_empty() {
        parts.push(if r.state.settings() == Settings::default() {
            tr("Nothing (system defaults)").into()
        } else {
            tr("This run only").into()
        });
    }
    let s = parts.join("; ");
    // the first letter up, in any alphabet ("другой файл…" too)
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// "zram0 · 11.4 of 46.0 GB · priority 100"
pub fn device_line(d: &swapctl::SwapDevice) -> String {
    let name = if d.is_zram() { d.name.rsplit('/').next().unwrap_or(&d.name).to_string() } else { d.name.clone() };
    let of = trf("{used} of {total}", &[("used", &format::mem(d.used)), ("total", &format::mem(d.size))]);
    format!("{name} · {of} · {}", trf("priority {n}", &[("n", &d.priority.to_string())]))
}

fn check_row<'a>(t: &Tokens, on: bool, label: &'a str, enabled: bool, msg: Msg) -> Element<'a, Msg> {
    let (accent, ink, line, white8) = (t.accent, t.ink, t.white(0.3), t.white(0.08));
    let alpha = if enabled { 1.0 } else { 0.4 };
    let boxed: Element<'a, Msg> = container(if on { glyph::icon(glyph::CHECK, 14.0, 2.2, Color::WHITE) } else { Space::new().into() })
        .center(18)
        .style(move |_| container::Style {
            background: on.then(|| Color { a: accent.a * alpha, ..accent }.into()),
            border: Border { radius: 5.0.into(), width: if on { 0.0 } else { 1.5 }, color: Color { a: line.a * alpha, ..line } },
            ..Default::default()
        })
        .into();
    let b = button(row![boxed, text(label).size(14).color(Color { a: ink.a * alpha, ..ink })].spacing(10).align_y(Alignment::Center))
        .padding([6, 8])
        .style(move |_, st| button::Style {
            background: (enabled && matches!(st, button::Status::Hovered | button::Status::Pressed)).then(|| white8.into()),
            border: Border { radius: 10.0.into(), ..Default::default() },
            ..Default::default()
        });
    if enabled { b.on_press(msg).into() } else { b.into() }
}

fn rule<'a>(t: &Tokens) -> Element<'a, Msg> {
    parts::hline(t.white(0.06))
}

fn info_row<'a>(t: &Tokens, label: &'a str, value: String) -> Element<'a, Msg> {
    row![text(label).size(13).color(t.muted).width(84), text(value).size(13).color(t.ink).width(Length::Fill)].spacing(12).into()
}

/// A pill that reads as off (faded text) when it has nothing to do.
fn soft_pill<'a>(t: &Tokens, label: &'a str, msg: Option<Msg>) -> Element<'a, Msg> {
    let fg = if msg.is_some() { t.ink } else { Color { a: t.ink.a * 0.4, ..t.ink } };
    pill(label, fg, t.field, t.white(0.12), msg, false)
}

/// The app's name on one line: a name taken from a command line (`python3
/// -c "…"`) can span several.
pub fn one_line(name: &str) -> String {
    let first = name.lines().next().unwrap_or("").trim();
    let mut s: String = first.chars().take(48).collect();
    if first.chars().count() > 48 || name.lines().nth(1).is_some() {
        s.push('…');
    }
    s
}

pub fn view<'a>(t: &Tokens, d: &'a SwapDlg, now: Instant, window_radius: f32) -> Element<'a, Msg> {
    let subtitle = match &d.unit {
        Ok(u) => u.unit.clone(),
        Err(_) => d.scope.clone(),
    };
    let head = row![
        parts::app_tile(t, d.icon.as_deref(), glyphs::GEAR, 40.0),
        column![
            text(trf("{name} · Memory & swap", &[("name", &one_line(&d.name))]))
                .size(17)
                .font(fonts::SEMIBOLD)
                .color(t.ink)
                .wrapping(text::Wrapping::None),
            text(subtitle).size(SMALL).font(parts::mono()).color(t.muted).wrapping(text::Wrapping::None),
        ]
        .spacing(2)
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let mut body = column![head, rule(t)].spacing(12);

    match (&d.unit, &d.report) {
        (Err(why), _) => {
            body = body.push(info_row(t, tr("Now"), use_line(None, d.procs_swap)));
            body = body.push(text(*why).size(13).color(t.muted).line_height(1.5));
        }
        (Ok(_), None) => body = body.push(text(tr("Reading…")).size(13).color(t.muted)),
        (Ok(_), Some(Err(e))) => {
            body = body.push(text(trf("Could not read its settings: {error}", &[("error", e)])).size(13).color(t.danger_text))
        }
        (Ok(_), Some(Ok(r))) => {
            body = body
                .push(info_row(t, tr("Now"), use_line(r.mem, r.swap.unwrap_or(d.procs_swap))))
                .push(info_row(t, tr("Limits"), limits_line(r.state.settings())))
                .push(info_row(t, tr("Set by"), source_line(r)))
                .push(rule(t));
            let on = !d.busy;
            body = body.push(
                column![
                    check_row(t, d.chosen.keep_in_ram, tr("Keep in RAM (don't swap)"), on, Msg::Swap(SwapMsg::Keep(!d.chosen.keep_in_ram))),
                    container(
                        text(tr("None of its memory is moved to swap, so it never waits for it to come back.")).size(SMALL).color(t.muted)
                    )
                    .padding([0, 36]),
                ]
                .spacing(2),
            );
            let items: Vec<(u64, &'static str)> = PROTECT.iter().map(|(l, b, _)| (*b, tr(l))).collect();
            let protect: Element<'a, Msg> = if on {
                parts::segmented(t, &items, d.chosen.protect, 13.0, 12.0, |b| Msg::Swap(SwapMsg::Protect(b)))
            } else {
                text(if d.chosen.protect == 0 { tr("Off").into() } else { format::mem(d.chosen.protect) }).size(13).color(t.muted).into()
            };
            body = body.push(
                column![
                    row![text(tr("Protect memory")).size(14).color(t.ink).width(Length::Fill), protect].align_y(Alignment::Center),
                    text(tr("When memory runs short, other apps give up this much first.")).size(SMALL).color(t.muted),
                ]
                .spacing(6)
                .padding([0, 8]),
            );
            if !PROTECT.iter().any(|p| p.1 == d.chosen.protect) {
                body = body
                    .push(text(trf("Now {size} (set elsewhere).", &[("size", &format::mem(d.chosen.protect))])).size(SMALL).color(t.muted));
            }
            let (can_now, can_always, can_reset) = d.can();
            let accent = t.accent;
            let bright = Color { a: 1.0, ..accent };
            let swap_out: Element<'a, Msg> = if r.can_reclaim {
                soft_pill(t, tr("Swap out now"), (on && r.mem.is_some_and(|m| m > 0)).then_some(Msg::Swap(SwapMsg::Do(Action::SwapOut))))
            } else {
                Space::new().into()
            };
            body = body.push(
                row![
                    swap_out,
                    Space::new().width(Length::Fill),
                    soft_pill(t, tr("Reset"), can_reset.then_some(Msg::Swap(SwapMsg::Do(Action::Reset)))),
                    soft_pill(t, tr("Apply now"), can_now.then_some(Msg::Swap(SwapMsg::Do(Action::Now)))),
                    pill(
                        tr("Always for this app"),
                        Color::from_rgb8(0x0b, 0x10, 0x1a),
                        accent,
                        bright,
                        can_always.then_some(Msg::Swap(SwapMsg::Do(Action::Always))),
                        true
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            body = body
                .push(text(tr("Apply now lasts until the app closes; Always also covers every later launch.")).size(SMALL).color(t.muted));
        }
    }
    if let Some(n) = &d.note {
        let (s, c) = match n {
            Ok(s) => (s.clone(), t.muted),
            Err(e) => (e.clone(), t.danger_text),
        };
        body = body.push(text(s).size(13).color(c));
    }

    // The whole system's swap, read-only: changing it needs root.
    let mut sys = Column::new().spacing(4);
    sys = sys.push(text(tr("System swap")).size(13).font(fonts::MEDIUM).color(t.ink));
    if d.system.devices.is_empty() {
        sys = sys.push(text(tr("No swap devices.")).size(SMALL).color(t.muted));
    }
    for dev in &d.system.devices {
        sys = sys.push(text(device_line(dev)).size(SMALL).color(t.muted));
    }
    let swappiness = d.system.swappiness.map(|v| v.to_string()).unwrap_or_else(|| "—".into());
    sys = sys.push(
        row![
            text(format!("vm.swappiness {swappiness}")).size(SMALL).color(t.muted),
            text(trf("Change (needs root): {command}", &[("command", swapctl::SWAPPINESS_HINT)]))
                .size(SMALL)
                .font(parts::mono())
                .color(t.muted),
        ]
        .spacing(12),
    );
    if !d.system.devices.is_empty() {
        sys = sys.push(
            text(trf("Device priority (needs root): {command}", &[("command", swapctl::PRIORITY_HINT)]))
                .size(SMALL)
                .font(parts::mono())
                .color(t.muted),
        );
    }
    body = body.push(rule(t)).push(sys);
    body = body.push(row![Space::new().width(Length::Fill), cancel(t, tr("Close"), Msg::Swap(SwapMsg::Close))]);
    frame(t, body, 600.0, d.opened, now, window_radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_line_capitalises_russian_too() {
        let r = Report { foreign: vec!["50-no-swap.conf".into()], ..Default::default() };
        let s = minice_glass::i18n::scoped(minice_glass::i18n::Lang::Ru, || source_line(&r));
        assert_eq!(s, "Чужой drop-in, Монитор его не трогает: 50-no-swap.conf");
    }
    use crate::data::swapctl::UnitState;

    fn dlg(report: Option<Report>) -> SwapDlg {
        SwapDlg {
            name: "Probe".into(),
            icon: None,
            unit: Ok(AppUnit { unit: "app-mmprobe-1.scope".into(), cgroup: "/x/app-mmprobe-1.scope".into() }),
            scope: "app-mmprobe-1.scope".into(),
            procs_swap: 0,
            chosen: report.as_ref().map(|r| r.state.settings()).unwrap_or_default(),
            report: report.map(Ok),
            system: SystemSwap::default(),
            busy: false,
            note: None,
            opened: Instant::now(),
        }
    }

    #[test]
    fn words() {
        assert_eq!(use_line(Some(1 << 30), 340 << 20), "1.0 GB in RAM · 340 MB in swap");
        assert_eq!(use_line(None, 0), "0 MB in swap");
        assert_eq!(one_line("x=1\nimport time"), "x=1…");
        assert_eq!(one_line("Discord"), "Discord");
        assert_eq!(limits_line(Settings { keep_in_ram: true, protect: 2 << 30 }), "Swap not allowed · 2.0 GB protected");
        assert_eq!(limits_line(Settings::default()), "Swap allowed · nothing protected");
        let mut r = Report::default();
        assert_eq!(source_line(&r), "Nothing (system defaults)");
        r.state.swap_max = Some(0);
        assert_eq!(source_line(&r), "This run only");
        r.foreign = vec!["50-no-swap.conf".into()];
        assert_eq!(source_line(&r), "Another drop-in Monitor leaves alone: 50-no-swap.conf");
        r.own = Some(Settings::default());
        assert!(source_line(&r).starts_with("Monitor, for every launch; another"));
        let z = swapctl::SwapDevice { name: "/dev/zram0".into(), kind: "partition".into(), size: 46 << 30, used: 0, priority: 100 };
        assert_eq!(device_line(&z), "zram0 · 0 MB of 46.0 GB · priority 100");
    }

    #[test]
    fn buttons_follow_the_choice() {
        assert_eq!(dlg(None).can(), (false, false, false), "nothing until the unit is read");
        let mut d = dlg(Some(Report { state: UnitState::default(), ..Default::default() }));
        assert_eq!(d.can(), (false, true, false), "nothing to apply yet; Always can still write the defaults");
        let _ = d.update(SwapMsg::Keep(true));
        assert_eq!(d.can(), (true, true, false));
        d.busy = true;
        assert_eq!(d.can(), (false, false, false), "not while an action runs");
        let own = Settings { keep_in_ram: true, protect: 1 << 30 };
        let mut d = dlg(Some(Report {
            state: UnitState { swap_max: Some(0), low: 1 << 30, ..Default::default() },
            own: Some(own),
            ..Default::default()
        }));
        assert_eq!(d.chosen, own, "the dialog starts from what the app has");
        assert_eq!(d.can(), (false, false, true), "already so, for every launch: only Reset");
        let _ = d.update(SwapMsg::Protect(2 << 30));
        assert_eq!(d.can(), (true, true, true));
        let (open, _) = d.update(SwapMsg::Close);
        assert!(!open);
    }

    #[test]
    fn no_scope_says_why_and_offers_nothing() {
        let mut d = dlg(None);
        d.unit = Err("A system service");
        let (open, _) = d.update(SwapMsg::Do(Action::Always));
        assert!(open && !d.busy, "nothing runs without a scope");
        assert_eq!(d.can(), (false, false, false));
    }
}
