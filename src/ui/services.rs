//! Services: the user's systemd services, what runs and what starts at login.
//! Not in the design handoff: the Processes table's pane, header and rows.
//! Right click: Start / Stop / Restart, start at login, copy the unit name,
//! find its process. Stop asks first; the session's own services (the bus,
//! the compositor) are never stopped from here.

use crate::lang::{tr, trf, trn};
use super::menu::{self, Act, Item, SvcAct, act};
use super::parts::{self, LABEL, SMALL};
use super::{Monitor, Msg, glyphs};
use crate::data::services::{Service, Startup, Status};
use crate::format;
use iced::widget::{button, column, container, mouse_area, row, text};
use iced::{Alignment, Border, Color, Element, Length, Padding, Point};
use minice_glass::{Tokens, fonts, glyph};
use std::time::Instant;

const ROW_H: f32 = 40.0;
/// Columns: Name 46 %, Status 14 %, Startup 16 %, Memory 14 %, PID 10 %.
const W: [u16; 5] = [46, 14, 16, 14, 10];

/// The right-click menu of a service row.
#[derive(Debug, Clone)]
pub struct SvcMenu {
    pub service: Service,
    pub at: Point,
    pub opened: Instant,
}

impl SvcMenu {
    pub fn items(&self) -> Vec<Item> {
        let s = &self.service;
        let critical = s.session_critical();
        let hint = if critical { tr("Session") } else { "" };
        let mut v = Vec::new();
        if s.status.active() {
            v.push(act(glyphs::END, tr("Stop"), Act::Service(SvcAct::Stop)).hint(hint).enabled(!critical));
            v.push(act(glyphs::RESTART, tr("Restart"), Act::Service(SvcAct::Restart)).hint(hint).enabled(!critical));
        } else {
            v.push(act(glyph::PLAY, tr("Start"), Act::Service(SvcAct::Start)));
        }
        if s.startup.switchable() {
            v.push(Item::Sep);
            let on = s.startup == Startup::Enabled;
            v.push(act("", tr("Start at login"), Act::Service(if on { SvcAct::Disable } else { SvcAct::Enable })).checked(on));
        }
        v.push(Item::Sep);
        v.push(act(glyph::COPY, tr("Copy unit name"), Act::Service(SvcAct::CopyName)));
        v.push(act(glyph::SEARCH, tr("Show process"), Act::Service(SvcAct::ShowProcess)).enabled(s.main_pid > 0));
        v
    }
}

pub fn view_menu<'a>(t: &Tokens, m: &SvcMenu, window: iced::Size, now: Instant) -> Element<'a, Msg> {
    menu::overlay(t, m.items(), None, m.at, m.opened, window, now)
}

/// Does a service match the search (its description or unit name)?
pub fn matches(s: &Service, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    q.is_empty() || s.name.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q)
}

fn status_color(t: &Tokens, s: Status) -> Color {
    match s {
        Status::Failed => t.danger_text,
        Status::Running | Status::Starting | Status::Stopping => t.accent,
        Status::Done | Status::Stopped => t.muted,
    }
}

pub fn view(m: &Monitor) -> Element<'_, Msg> {
    let t = m.tokens();
    let shown: Vec<&Service> = m.services.iter().filter(|s| matches(s, &m.svc_search)).collect();
    let mut rows = column![];
    for s in &shown {
        rows = rows.push(service_row(t, s, m.svc_selected.as_deref() == Some(s.name.as_str())));
    }
    let p = |l: f32, r: f32| Padding { top: 0.0, right: r, bottom: 0.0, left: l };
    let th = |label: &'static str, w: u16, right: bool, pad: Padding| {
        let c = container(text(label).size(SMALL).font(fonts::MEDIUM).color(t.muted))
            .width(Length::FillPortion(w))
            .height(38)
            .center_y(38)
            .padding(pad);
        if right { c.align_x(iced::alignment::Horizontal::Right) } else { c }
    };
    let header = parts::table_header(
        t,
        row![
            th(tr("Name"), W[0], false, p(18.0, 12.0)),
            th(tr("Status"), W[1], false, p(12.0, 12.0)),
            th(tr("Startup"), W[2], false, p(12.0, 12.0)),
            th(tr("Memory"), W[3], true, p(12.0, 12.0)),
            th("PID", W[4], true, p(12.0, 18.0)),
        ],
    );
    let running = m.services.iter().filter(|s| s.status == Status::Running).count();
    let failed = m.services.iter().filter(|s| s.status == Status::Failed).count();
    let mut summary = format!(
        "{} · {} · {}",
        trf("{n} shown", &[("n", &shown.len().to_string())]),
        trn("{n} service|{n} services", m.services.len() as u64),
        trf("{n} running", &[("n", &running.to_string())])
    );
    if failed > 0 {
        summary.push_str(" · ");
        summary.push_str(&trf("{n} failed", &[("n", &failed.to_string())]));
    }
    let mut status = row![text(summary).size(SMALL).color(t.muted)].align_y(Alignment::Center);
    if m.freeze.held() {
        status = status.push(parts::paused(t));
    }
    status = status.push(iced::widget::Space::new().width(Length::Fill));
    if let Some(e) = &m.svc_error {
        status = status.push(text(e.clone()).size(SMALL).color(t.danger_text).wrapping(text::Wrapping::None));
    } else {
        status = status.push(text(tr("Your user services (systemctl --user)")).size(SMALL).color(t.muted));
    }
    let status = status.spacing(16).padding([0, 18]).height(34);
    let body: Element<'_, Msg> = if m.services.is_empty() && m.svc_error.is_some() {
        container(text(tr("The user service manager (systemd --user) is not reachable.")).size(LABEL).color(t.muted))
            .center(Length::Fill)
            .into()
    } else {
        rows.into()
    };
    parts::table_pane(t, header, body, status)
}

fn service_row<'a>(t: &Tokens, s: &Service, selected: bool) -> Element<'a, Msg> {
    let p = |l: f32, r: f32| Padding { top: 0.0, right: r, bottom: 0.0, left: l };
    let cell = |e: Element<'a, Msg>, w: u16, pad: Padding, right: bool| {
        let c = container(e).width(Length::FillPortion(w)).height(ROW_H).center_y(ROW_H).padding(pad).clip(true);
        if right { c.align_x(iced::alignment::Horizontal::Right) } else { c }
    };
    let name = row![
        text(s.title()).size(14).color(t.ink).wrapping(text::Wrapping::None),
        text(s.short_name()).size(12).font(parts::mono()).color(t.muted).wrapping(text::Wrapping::None),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let sc = status_color(t, s.status);
    let status = row![parts::dot(sc), text(s.status.label()).size(LABEL).color(if s.status == Status::Failed { sc } else { t.ink })]
        .spacing(8)
        .align_y(Alignment::Center);
    let startup_c = if s.startup == Startup::Enabled { t.ink } else { t.muted };
    let mem: Element<'a, Msg> = match s.memory {
        Some(b) => text(format::mem(b)).size(LABEL).color(t.ink).into(),
        None => text("—").size(LABEL).color(t.muted).into(),
    };
    let pid = if s.main_pid > 0 { s.main_pid.to_string() } else { String::new() };
    let content = row![
        cell(name.into(), W[0], p(18.0, 12.0), false),
        cell(status.into(), W[1], p(12.0, 12.0), false),
        cell(text(s.startup.label()).size(LABEL).color(startup_c).into(), W[2], p(12.0, 12.0), false),
        cell(mem, W[3], p(12.0, 12.0), true),
        cell(text(pid).size(SMALL).font(parts::mono()).color(t.muted).into(), W[4], p(12.0, 18.0), true),
    ];
    let (hover_bg, sel_bg, line) = (t.white(0.04), t.white(0.1), t.white(0.05));
    let b = button(content).padding(0).width(Length::Fill).on_press(Msg::SvcSelect(s.name.clone())).style(move |_, st| button::Style {
        background: if selected {
            Some(sel_bg.into())
        } else if matches!(st, button::Status::Hovered | button::Status::Pressed) {
            Some(hover_bg.into())
        } else {
            None
        },
        border: Border::default(),
        ..Default::default()
    });
    column![mouse_area(b).on_right_press(Msg::SvcMenu(s.name.clone())), parts::hline(line)]
        .padding(Padding { right: 10.0, ..Padding::ZERO })
        .into()
}

/// The search field of the Services tab.
pub fn search<'a>(t: &Tokens, value: &str) -> Element<'a, Msg> {
    super::processes::search_field(t, value, tr("Search services"), Msg::SvcSearch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svc(name: &str, status: Status, startup: Startup, pid: u32) -> Service {
        Service { name: name.into(), description: format!("{name} desc"), status, startup, main_pid: pid, memory: None }
    }

    fn labels(items: &[Item]) -> Vec<(&'static str, bool)> {
        items
            .iter()
            .filter_map(|i| match i {
                Item::Act { label, enabled, .. } => Some((*label, *enabled)),
                _ => None,
            })
            .collect()
    }

    fn menu_for(s: Service) -> Vec<Item> {
        SvcMenu { service: s, at: Point::ORIGIN, opened: Instant::now() }.items()
    }

    #[test]
    fn menu_follows_the_state() {
        let running = labels(&menu_for(svc("pipewire.service", Status::Running, Startup::Enabled, 42)));
        assert_eq!(
            running,
            [("Stop", true), ("Restart", true), ("Start at login", true), ("Copy unit name", true), ("Show process", true)]
        );
        let stopped = labels(&menu_for(svc("syncthing.service", Status::Stopped, Startup::Disabled, 0)));
        assert_eq!(stopped[0], ("Start", true));
        assert!(stopped.contains(&("Show process", false)), "no process to show");
        let on = menu_for(svc("a.service", Status::Stopped, Startup::Enabled, 0));
        assert!(
            on.iter().any(|i| matches!(i, Item::Act { label: "Start at login", checked: true, act: Act::Service(SvcAct::Disable), .. }))
        );
        let static_ = labels(&menu_for(svc("b.service", Status::Running, Startup::Static, 1)));
        assert!(!static_.iter().any(|(l, _)| *l == "Start at login"), "no switch for a static unit");
        let bus = labels(&menu_for(svc("dbus-broker.service", Status::Running, Startup::Static, 1)));
        assert_eq!(&bus[..2], [("Stop", false), ("Restart", false)], "the session bus is never stopped from here");
    }

    #[test]
    fn search_matches_name_and_description() {
        let s = svc("pipewire.service", Status::Running, Startup::Enabled, 1);
        assert!(matches(&s, "PIPE") && matches(&s, "desc") && matches(&s, " "));
        assert!(!matches(&s, "steam"));
    }
}
