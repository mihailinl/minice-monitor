//! Fans and the AIO pump (handoff v8 §5): the fan and pump pictures, the Cooling card, the CPU and GPU cards' cooling
//! lines, the stopped-pump alarm (red, and one desktop notification per stop), the row
//! menu (Rename…, Show as pump / fan, Use as CPU fan, Show empty headers) and the Rename dialog. Names, kinds, the CPU
//! fan pick and "show empty headers" live in settings.conf (`fan.<key>.name`, `fan.<key>.kind`, `fan.cpu`,
//! `fans.show_empty`).
//!
//! A fan turns at a scaled-down speed, one turn every `1150 / RPM` seconds (1,250 RPM: 0.92 s), a pump every
//! `1600 / RPM` seconds: each keeps an angle that advances every frame by its current speed, so a change of speed is
//! smooth. They turn only while the window is focused and motion is not reduced (`Monitor::moving`), like the charts
//! glide, on every frame of the screen the window is on (`minice_glass::frames`), each frame by the time since the
//! last one, so a picture turns as fast on a 60 Hz screen as on a 260 Hz one. A picture never turns faster than
//! `MAX_DEG_S`.

use super::parts::{LABEL, SMALL};
use super::{Msg, dialog, menu};
use crate::data::fans::{self, Fan, Kind};
use crate::format;
use crate::lang::{tr, trf};
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, path::Arc};
use iced::widget::{Space, canvas as canvas_widget, column, container, mouse_area, row, text, text_input};
use iced::{Alignment, Color, Element, Length, Point, Radians, Rectangle, Renderer, Size, Theme, mouse};
use minice_glass::{Tokens, fonts};
use std::collections::HashMap;
use std::sync::Arc as Shared;
use std::time::Instant;

/// Seconds for one turn at 1 RPM: a fan turns once every `1150 / RPM` seconds, a pump every `1600 / RPM`.
const FAN_TURN: f32 = 1150.0;
const PUMP_TURN: f32 = 1600.0;
/// The fastest a picture turns, 600°/s (a fan above ~1,900 RPM, a pump above ~2,650 RPM turn at this speed; the
/// number still says the truth). Five blades repeat every 72°, six vanes every 60°: a turn of more than half of that
/// between two frames reads as wobbling or running backwards, and at 600°/s even a 25 Hz frame stays under it (24°;
/// 10° at 60 Hz, 2.3° at 260 Hz).
const MAX_DEG_S: f32 = 600.0;
const NAME_ID: &str = "fan-name";

#[derive(Debug, Clone)]
pub enum FanMsg {
    /// Right click on a row (its key) or on the card.
    Menu(Option<Shared<str>>),
    Input(String),
    Submit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanAct {
    Rename,
    ShowAsPump,
    ShowAsFan,
    UseAsCpu,
    ToggleEmpty,
}

#[derive(Debug, Clone)]
pub struct Rename {
    pub key: Shared<str>,
    pub value: String,
    pub opened: Instant,
}

#[derive(Debug, Default)]
pub struct Fans {
    names: HashMap<Shared<str>, String>,
    kinds: HashMap<Shared<str>, Kind>,
    cpu_pick: Option<String>,
    pub show_empty: bool,
    /// Degrees, per fan.
    angles: HashMap<Shared<str>, f32>,
    /// Pumps that have read 0 RPM for two samples in a row and were notified (once per stop).
    alarmed: std::collections::HashSet<Shared<str>>,
    /// Pumps that read 0 on the last sample (a single 0 can be a sensor glitch).
    zero_once: std::collections::HashSet<Shared<str>>,
    last: Option<Instant>,
    /// The fastest each fan has turned, for the bar of a fan without `fan*_max`.
    highest: HashMap<Shared<str>, u32>,
    /// The open menu: on which fan (None: the card), where, when.
    pub menu: Option<(Option<Shared<str>>, Point, Instant)>,
    pub rename: Option<Rename>,
}

impl Fans {
    /// The saved names, kinds, CPU pick and "show empty headers" from the settings text.
    pub fn from_config(text: &str) -> Fans {
        let mut f = Fans::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            if let Some(key) = k.strip_prefix("fan.").and_then(|k| k.strip_suffix(".name")) {
                if !v.is_empty() {
                    f.names.insert(key.into(), v.to_string());
                }
            } else if let Some(key) = k.strip_prefix("fan.").and_then(|k| k.strip_suffix(".kind")) {
                if let Some(kind) = Kind::from_config(v) {
                    f.kinds.insert(key.into(), kind);
                }
            } else if k == "fan.cpu" && !v.is_empty() {
                f.cpu_pick = Some(v.to_string());
            } else if k == "fans.show_empty" {
                f.show_empty = v == "true";
            }
        }
        f
    }

    pub fn load() -> Fans {
        crate::config::file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Fans::from_config(&t)).unwrap_or_default()
    }

    fn save(key: &str, value: &str) {
        if let Some(f) = crate::config::file() {
            let _ = crate::config::save(&f, key, value);
        }
    }

    pub fn name<'a>(&'a self, f: &'a Fan) -> &'a str {
        self.names.get(&f.key).map(String::as_str).unwrap_or(&f.label)
    }

    pub fn kind(&self, f: &Fan) -> Kind {
        fans::resolve(f.kind, self.kinds.get(&f.key).copied())
    }

    /// The fan that holds the CPU-fan role (see `fans::cpu_fan`).
    pub fn cpu<'a>(&self, all: &'a [Fan]) -> Option<&'a Fan> {
        fans::cpu_fan(all, self.cpu_pick.as_deref(), |f| self.kind(f))
    }

    /// The card's rows: empty headers only when asked for.
    pub fn rows<'a>(&self, all: &'a [Fan]) -> Vec<&'a Fan> {
        all.iter().filter(|f| self.show_empty || !f.empty).collect()
    }

    /// The fastest a fan without `fan*_max` has turned, at least 2,000 RPM: its bar's full length.
    fn max_of(&self, f: &Fan) -> u32 {
        f.max.unwrap_or_else(|| self.highest.get(&f.key).copied().unwrap_or(0).max(2000))
    }

    pub fn observe(&mut self, all: &[Fan]) {
        for f in all {
            let h = self.highest.entry(f.key.clone()).or_insert(0);
            *h = (*h).max(f.rpm);
        }
    }

    /// Advances every fan's angle by its speed since the last call. Still (`moving` false): nothing turns, and the
    /// next motion starts from here, not with a jump.
    pub fn spin(&mut self, all: &[Fan], now: Instant, moving: bool) {
        let dt = self.last.map(|l| now.saturating_duration_since(l).as_secs_f32()).unwrap_or(0.0).min(0.25);
        self.last = Some(now);
        if !moving || dt == 0.0 {
            return;
        }
        for f in all {
            let speed = degrees_per_s(f.rpm, self.kind(f));
            let a = self.angles.entry(f.key.clone()).or_insert(0.0);
            *a = (*a + dt * speed) % 360.0;
        }
    }

    /// Anything on the Overview that turns.
    pub fn animating(&self, all: &[Fan]) -> bool {
        all.iter().any(|f| f.rpm > 0 && !f.empty)
    }

    /// The pumps that stopped since the last sample and need a notification: a pump is notified once per stop, after
    /// two samples at 0 RPM (one can be a glitch); it is armed again when it turns.
    pub fn newly_stopped<'a>(&mut self, all: &'a [Fan]) -> Vec<&'a Fan> {
        let mut out = Vec::new();
        let pumps: Vec<&'a Fan> = all.iter().filter(|f| self.kind(f) == Kind::Pump).collect();
        for f in pumps {
            if f.rpm > 0 {
                self.zero_once.remove(&f.key);
                self.alarmed.remove(&f.key);
            } else if !self.zero_once.insert(f.key.clone()) && self.alarmed.insert(f.key.clone()) {
                out.push(f);
            }
        }
        out
    }

    /// A stopped pump (the card's name line and the big picture say so).
    pub fn stopped_pump<'a>(&self, all: &'a [Fan]) -> Option<&'a Fan> {
        all.iter().find(|f| self.kind(f) == Kind::Pump && f.rpm == 0)
    }

    /// The first pump (the big picture and the CPU card's line follow it).
    pub fn pump<'a>(&self, all: &'a [Fan]) -> Option<&'a Fan> {
        all.iter().find(|f| self.kind(f) == Kind::Pump)
    }

    fn angle(&self, f: &Fan) -> f32 {
        self.angles.get(&f.key).copied().unwrap_or(0.0)
    }

    /// A menu line was chosen.
    pub fn act(&mut self, a: FanAct, all: &[Fan]) {
        let target = self.menu.take().and_then(|m| m.0);
        let fan = target.as_ref().and_then(|k| all.iter().find(|f| &f.key == k));
        match (a, fan) {
            (FanAct::ToggleEmpty, _) => {
                self.show_empty = !self.show_empty;
                Fans::save("fans.show_empty", if self.show_empty { "true" } else { "false" });
            }
            (FanAct::Rename, Some(f)) => {
                self.rename = Some(Rename { key: f.key.clone(), value: self.name(f).to_string(), opened: Instant::now() });
            }
            (FanAct::ShowAsPump | FanAct::ShowAsFan, Some(f)) => {
                let kind = if a == FanAct::ShowAsPump { Kind::Pump } else { Kind::Fan };
                self.kinds.insert(f.key.clone(), kind);
                Fans::save(&format!("fan.{}.kind", f.key), kind.to_config());
            }
            (FanAct::UseAsCpu, Some(f)) => {
                self.cpu_pick = Some(f.key.to_string());
                Fans::save("fan.cpu", &f.key);
            }
            _ => {}
        }
    }

    /// The rename dialog's messages.
    pub fn update(&mut self, m: FanMsg) {
        match m {
            FanMsg::Menu(_) => {}
            FanMsg::Input(v) => {
                if let Some(r) = &mut self.rename {
                    r.value = v;
                }
            }
            FanMsg::Submit => {
                if let Some(r) = self.rename.take() {
                    let v = r.value.trim().to_string();
                    // an empty name goes back to the sensor's own
                    if v.is_empty() {
                        self.names.remove(&r.key);
                    } else {
                        self.names.insert(r.key.clone(), v.clone());
                    }
                    Fans::save(&format!("fan.{}.name", r.key), &v);
                }
            }
            FanMsg::Cancel => self.rename = None,
        }
    }

    pub fn focus_name() -> iced::Task<Msg> {
        iced::widget::operation::focus(NAME_ID)
    }

    /// The menu's lines for `target` (a fan's row, or the card).
    pub fn menu_items(&self, target: Option<&Fan>, all: &[Fan]) -> Vec<menu::Item> {
        let mut items = Vec::new();
        if let Some(f) = target {
            items.push(menu::act(minice_glass::glyph::RENAME, tr("Rename…"), menu::Act::Fan(FanAct::Rename)));
            if !f.gpu {
                match self.kind(f) {
                    Kind::Fan => {
                        let is_cpu = self.cpu(all).is_some_and(|c| c.key == f.key);
                        items.push(menu::act(super::glyphs::CPU, tr("Use as CPU fan"), menu::Act::Fan(FanAct::UseAsCpu)).checked(is_cpu));
                        items.push(menu::act(super::glyphs::DROP, tr("Show as pump"), menu::Act::Fan(FanAct::ShowAsPump)));
                    }
                    Kind::Pump => items.push(menu::act(super::glyphs::FAN, tr("Show as fan"), menu::Act::Fan(FanAct::ShowAsFan))),
                }
            }
            items.push(menu::Item::Sep);
        }
        items.push(
            menu::act(minice_glass::glyph::EYE, tr("Show empty headers"), menu::Act::Fan(FanAct::ToggleEmpty)).checked(self.show_empty),
        );
        items
    }
}

fn degrees_per_s(rpm: u32, kind: Kind) -> f32 {
    let turn = match kind {
        Kind::Fan => FAN_TURN,
        Kind::Pump => PUMP_TURN,
    };
    (360.0 * rpm as f32 / turn).min(MAX_DEG_S)
}

/// "1,250 RPM".
pub fn rpm(r: u32) -> String {
    trf("{n} RPM", &[("n", &format::count(r as u64))])
}

/// The disc under the blades: 5–17 %, higher for a faster fan (it reads as motion blur); none when stopped.
pub fn disc(rpm: u32) -> f32 {
    if rpm == 0 { 0.0 } else { 0.05 + 0.12 * (rpm as f32 / 2500.0).min(1.0) }
}

/// The fan or pump picture (24 × 24 design units, scaled to `size`).
#[derive(Debug, Clone)]
pub struct Picture {
    pub kind: Kind,
    /// Degrees (a fan's blades).
    pub angle: f32,
    pub color: Color,
    /// The disc's opacity.
    pub disc: f32,
}

#[derive(Default)]
pub struct PictureCache {
    cache: canvas::Cache,
    key: std::cell::Cell<[u32; 7]>,
}

impl<M> canvas::Program<M> for Picture {
    type State = PictureCache;

    fn draw(&self, st: &PictureCache, renderer: &Renderer, _t: &Theme, bounds: Rectangle, _c: mouse::Cursor) -> Vec<Geometry> {
        let c = self.color;
        let key = [
            matches!(self.kind, Kind::Pump) as u32,
            (self.angle * 4.0).round() as u32,
            c.r.to_bits(),
            c.g.to_bits(),
            c.b.to_bits(),
            c.a.to_bits(),
            (self.disc * 200.0).round() as u32,
        ];
        if st.key.get() != key {
            st.cache.clear();
            st.key.set(key);
        }
        vec![st.cache.draw(renderer, bounds.size(), |frame| self.paint(frame, bounds.size()))]
    }
}

impl Picture {
    fn paint(&self, frame: &mut Frame, size: Size) {
        let k = size.width.min(size.height) / 24.0;
        let p = |x: f32, y: f32| Point::new(x * k, y * k);
        let centre = p(12.0, 12.0);
        let c = self.color;
        match self.kind {
            Kind::Fan => {
                let frame_path = Path::rounded_rectangle(p(2.5, 2.5), Size::new(19.0 * k, 19.0 * k), (5.5 * k).into());
                frame.stroke(&frame_path, Stroke::default().with_color(Color { a: c.a * 0.4, ..c }).with_width(1.4 * k));
                if self.disc > 0.0 {
                    frame.fill(&Path::circle(centre, 7.4 * k), Color { a: c.a * self.disc, ..c });
                }
                for i in 0..5 {
                    frame.fill(&blade(k, (self.angle + 72.0 * i as f32).to_radians()), c);
                }
                frame.fill(&Path::circle(centre, 2.2 * k), c);
            }
            Kind::Pump => {
                // the snail volute and its outlet: M19.1 12.5 A7.6 7.6 0 1 1 11.5 4.9 H20.5 V8.6 H19.1 Z
                let hub = p(11.5, 12.5);
                let volute = Path::new(|b| {
                    b.move_to(p(19.1, 12.5));
                    b.arc(Arc { center: hub, radius: 7.6 * k, start_angle: Radians(0.0), end_angle: Radians(1.5 * std::f32::consts::PI) });
                    b.line_to(p(20.5, 4.9));
                    b.line_to(p(20.5, 8.6));
                    b.line_to(p(19.1, 8.6));
                    b.close();
                });
                let edge = Stroke { line_join: canvas::LineJoin::Round, ..Stroke::default() };
                frame.stroke(&volute, edge.with_color(Color { a: c.a * 0.5, ..c }).with_width(1.4 * k));
                frame.fill(&Path::circle(hub, 5.6 * k), Color { a: c.a * self.disc, ..c });
                let vane = Stroke { line_cap: canvas::LineCap::Round, ..Stroke::default() }.with_color(c).with_width(1.7 * k);
                for i in 0..6 {
                    frame.stroke(&vane_path(k, (self.angle + 60.0 * i as f32).to_radians()), vane);
                }
                frame.fill(&Path::circle(hub, 1.9 * k), c);
            }
        }
    }
}

/// One swept blade (Monitor.dc.html, the blade path), turned by `turn` radians around the centre:
/// M11.67 9.62 Q11.80 6.40 14.73 5.23 A7.3 7.3 0 0 1 18.56 8.80 Q15.20 8.69 13.20 9.92 A2.4 2.4 0 0 0 11.67 9.62 Z.
/// Both arcs are centred on the fan's centre (7.3: the blade's tip, 2.4: its root at the hub).
fn blade(k: f32, turn: f32) -> Path {
    let (s, co) = turn.sin_cos();
    let at = |x: f32, y: f32| {
        let (dx, dy) = (x - 12.0, y - 12.0);
        Point::new((12.0 + dx * co - dy * s) * k, (12.0 + dx * s + dy * co) * k)
    };
    let angle = |x: f32, y: f32| Radians((y - 12.0).atan2(x - 12.0) + turn);
    Path::new(|b| {
        b.move_to(at(11.67, 9.62));
        b.quadratic_curve_to(at(11.80, 6.40), at(14.73, 5.23));
        b.arc(Arc {
            center: Point::new(12.0 * k, 12.0 * k),
            radius: 7.3 * k,
            start_angle: angle(14.73, 5.23),
            end_angle: angle(18.56, 8.80),
        });
        b.quadratic_curve_to(at(15.20, 8.69), at(13.20, 9.92));
        // counter-clockwise back to the start along the hub
        b.arc(Arc {
            center: Point::new(12.0 * k, 12.0 * k),
            radius: 2.4 * k,
            start_angle: angle(13.20, 9.92),
            end_angle: angle(11.67, 9.62),
        });
        b.close();
    })
}

/// One impeller vane (Monitor.dc.html): M11.5 10.6 Q12.7 8.8 14.6 8.3, turned by `turn` radians around the hub.
fn vane_path(k: f32, turn: f32) -> Path {
    let (s, co) = turn.sin_cos();
    let at = |x: f32, y: f32| {
        let (dx, dy) = (x - 11.5, y - 12.5);
        Point::new((11.5 + dx * co - dy * s) * k, (12.5 + dx * s + dy * co) * k)
    };
    Path::new(|b| {
        b.move_to(at(11.5, 10.6));
        b.quadratic_curve_to(at(12.7, 8.8), at(14.6, 8.3));
    })
}

/// A fan or pump picture of `size` px for `f`: turning (its angle), muted when a fan is stopped, danger when a pump is.
fn picture<'a>(fans: &Fans, t: &Tokens, f: &Fan, size: f32, _moving: bool) -> Element<'a, Msg> {
    let kind = fans.kind(f);
    let (color, d) = match (kind, f.rpm) {
        (Kind::Fan, 0) => (t.muted, 0.0),
        (Kind::Fan, r) => (t.accent, disc(r)),
        (Kind::Pump, 0) => (t.danger, 0.14),
        (Kind::Pump, _) => (t.accent, 0.15),
    };
    canvas_widget(Picture { kind, angle: fans.angle(f), color, disc: d }).width(size).height(size).into()
}

/// The CPU card's cooling line: the CPU fan (with an AIO: the radiator's fans) · the pump, each a turning 15 px
/// picture and its RPM; on air cooling the fan alone. A stopped pump is red. None without either.
pub fn cpu_line<'a>(fans: &Fans, t: &Tokens, all: &[Fan], moving: bool) -> Option<Element<'a, Msg>> {
    let item = |f: &Fan| -> Element<'a, Msg> {
        let value = match (fans.kind(f), f.rpm) {
            (Kind::Pump, 0) => text(tr("Stopped")).size(SMALL).color(t.danger_text),
            (Kind::Fan, 0) => text(tr("Stopped")).size(SMALL).color(t.muted),
            (_, r) => text(rpm(r)).size(SMALL).color(t.ink),
        };
        row![picture(fans, t, f, 15.0, moving), value].spacing(5).align_y(Alignment::Center).into()
    };
    let parts: Vec<Element<'a, Msg>> = [fans.cpu(all), fans.pump(all)].into_iter().flatten().map(item).collect();
    if parts.is_empty() {
        return None;
    }
    let mut line = row![].spacing(6).align_y(Alignment::Center);
    for (i, p) in parts.into_iter().enumerate() {
        if i > 0 {
            line = line.push(text("·").size(SMALL).color(t.muted));
        }
        line = line.push(p);
    }
    Some(line.into())
}

/// The GPU card's fan: 14 px and its RPM, or "Stopped" with a still, muted fan (cards stop their fans at low load).
pub fn gpu_line<'a>(fans: &Fans, t: &Tokens, all: &[Fan], hwmon: Option<&str>, moving: bool) -> Option<Element<'a, Msg>> {
    let f = all.iter().find(|f| f.gpu && Some(&*f.hwmon) == hwmon)?;
    let label = if f.rpm == 0 { tr("Stopped").to_string() } else { rpm(f.rpm) };
    Some(row![picture(fans, t, f, 14.0, moving), text(label).size(SMALL).color(t.muted)].spacing(5).align_y(Alignment::Center).into())
}

/// "4 of 5 spinning": fans only (pumps are not counted: a stopped pump shows as a fault on its own row; empty
/// headers are not fans).
pub fn spinning(fans: &Fans, rows: &[&Fan]) -> Option<String> {
    let all: Vec<_> = rows.iter().filter(|f| fans.kind(f) == Kind::Fan && !f.empty).collect();
    if all.is_empty() {
        return None;
    }
    Some(trf("{n} of {total} spinning", &[("n", &all.iter().filter(|f| f.rpm > 0).count().to_string()), ("total", &all.len().to_string())]))
}

/// The Cooling card: header ("Cooling", the name line, a 44 px pump turning at the pump's speed, or a fan when there
/// is no pump) and a row per pump and fan.
pub fn card<'a>(fans: &Fans, t: &Tokens, all: &[Fan], moving: bool) -> Element<'a, Msg> {
    let rows = fans.rows(all);
    let big: Element<'a, Msg> = match fans.pump(all).or_else(|| fans.cpu(all)).or_else(|| rows.iter().copied().find(|f| f.rpm > 0)) {
        Some(f) => picture(fans, t, f, 44.0, moving),
        None => canvas_widget(Picture { kind: Kind::Fan, angle: 0.0, color: t.muted, disc: 0.0 }).width(44).height(44).into(),
    };
    let (title, alarm, hint) = if all.is_empty() {
        (tr("No fan sensors").to_string(), false, Some(tr("The board's sensor driver is not loaded (sensors-detect finds it).")))
    } else if fans.stopped_pump(all).is_some() {
        (tr("Pump stopped").to_string(), true, None)
    } else if let Some(c) = fans.pump(all).and_then(|p| p.coolant_c) {
        (trf("Liquid {t} °C", &[("t", &crate::lang::decimal(format!("{c:.1}")))]), false, None)
    } else if all.iter().all(|f| f.gpu) {
        (spinning(fans, &rows).unwrap_or_default(), false, Some(tr("Board fans need its sensor driver (sensors-detect finds it).")))
    } else {
        (spinning(fans, &rows).unwrap_or_else(|| tr("Pump only").into()), false, None)
    };
    let head = row![
        column![
            text(tr("Cooling")).size(LABEL).color(t.muted),
            text(title).size(15).font(fonts::MEDIUM).color(if alarm { t.danger_text } else { t.ink })
        ]
        .spacing(2)
        .width(Length::Fill),
        big
    ]
    .spacing(12)
    .align_y(Alignment::Start);
    let mut list = column![].spacing(12);
    for f in &rows {
        list = list.push(fan_row(fans, t, f, moving));
    }
    // Up to six rows sit at the bottom as designed; more (empty headers shown, a big board) scroll under the header.
    let mut body = column![head];
    if rows.len() > 6 {
        let list = iced::widget::scrollable(list).spacing(6).style(super::parts::scroll_style).height(Length::Fill);
        body = body.push(Space::new().height(12)).push(list);
    } else {
        body = body.push(Space::new().height(Length::Fill));
        if !rows.is_empty() {
            body = body.push(list);
        }
    }
    if let Some(h) = hint {
        body = body.push(Space::new().height(if rows.is_empty() { 0 } else { 12 })).push(text(h).size(SMALL).color(t.muted));
    }
    let card = super::parts::card(t, body, iced::Padding::new(18.0));
    mouse_area(card).on_right_press(Msg::Fan(FanMsg::Menu(None))).into()
}

fn fan_row<'a>(fans: &Fans, t: &Tokens, f: &Fan, moving: bool) -> Element<'a, Msg> {
    let kind = fans.kind(f);
    let stopped = f.rpm == 0;
    let value = match (kind, stopped) {
        // nothing plugged in (shown on request): not a stopped fan
        _ if f.empty => text(tr("Not connected")).size(LABEL).color(t.muted),
        (Kind::Pump, true) => text(tr("Stopped")).size(LABEL).color(t.danger_text),
        (Kind::Fan, true) => text(tr("Stopped")).size(LABEL).color(t.muted),
        (Kind::Pump, false) => {
            let v = match f.coolant_c {
                Some(c) => format!("{c:.0} °C · {}", rpm(f.rpm)),
                None => rpm(f.rpm),
            };
            text(v).size(LABEL).color(t.ink)
        }
        (Kind::Fan, false) => text(rpm(f.rpm)).size(LABEL).color(t.ink),
    };
    let name = fans.name(f).to_string();
    // a stopped pump's bar is full and red: the alarm
    let (fill, bar_color) = if kind == Kind::Pump && stopped {
        (1.0, t.danger)
    } else {
        ((f.rpm as f32 / fans.max_of(f).max(1) as f32).clamp(0.0, 1.0), t.accent)
    };
    let line = column![
        row![text(name).size(LABEL).color(t.ink).wrapping(text::Wrapping::None), Space::new().width(Length::Fill), value].spacing(8),
        super::parts::bar(t.white(0.09), 3.0, 2.0, &[(fill, bar_color)]),
    ]
    .spacing(6)
    .width(Length::Fill);
    let r = row![picture(fans, t, f, 24.0, moving), line].spacing(10).align_y(Alignment::Center);
    mouse_area(container(r).width(Length::Fill)).on_right_press(Msg::Fan(FanMsg::Menu(Some(f.key.clone())))).into()
}

/// The Rename dialog.
pub fn rename_dialog<'a>(t: &Tokens, r: &Rename, label: &str, now: Instant, window_radius: f32) -> Element<'a, Msg> {
    let (ink, muted, field) = (t.ink, t.muted, t.field);
    let input = text_input(label, &r.value)
        .id(NAME_ID)
        .on_input(|v| Msg::Fan(FanMsg::Input(v)))
        .on_submit(Msg::Fan(FanMsg::Submit))
        .size(14)
        .padding([8, 12])
        .style(move |_, _| text_input::Style {
            background: field.into(),
            border: iced::Border { radius: 10.0.into(), ..Default::default() },
            icon: muted,
            placeholder: Color { a: muted.a * 0.75, ..muted },
            value: ink,
            selection: Color { a: 0.3, ..ink },
        });
    let content = column![
        text(tr("Rename")).size(17).font(fonts::SEMIBOLD).color(t.ink),
        text(trf("The sensor calls it \u{201c}{label}\u{201d}. An empty name goes back to that.", &[("label", label)]))
            .size(14)
            .color(t.muted)
            .line_height(1.5),
        input,
        row![
            Space::new().width(Length::Fill),
            dialog::cancel(t, tr("Cancel"), Msg::Fan(FanMsg::Cancel)),
            dialog::pill(tr("Rename"), t.on_accent, t.accent, t.accent_at(0.9), Some(Msg::Fan(FanMsg::Submit)), true)
        ]
        .spacing(8)
    ]
    .spacing(16);
    dialog::frame(t, content, 400.0, r.opened, now, window_radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fans::CpuSource;

    fn fan(key: &str, kind: Kind, rpm: u32) -> Fan {
        Fan {
            key: key.into(),
            hwmon: "hwmon8".into(),
            label: key.into(),
            gpu: false,
            kind,
            cpu: None,
            rpm,
            max: None,
            coolant_c: None,
            empty: false,
        }
    }

    #[test]
    fn settings_round_trip() {
        let f = Fans::from_config(
            "columns = cpu\nfan.nct6799.fan4.name = Front\nfan.nct6799.fan7.kind = pump\nfan.cpu = nct6799.fan4\nfans.show_empty = true\nfan.x.name =\n",
        );
        let front = fan("nct6799.fan4", Kind::Fan, 900);
        assert_eq!(f.name(&front), "Front");
        assert_eq!(f.name(&fan("x", Kind::Fan, 0)), "x", "an empty saved name is the sensor's");
        assert_eq!(f.kind(&fan("nct6799.fan7", Kind::Fan, 430)), Kind::Pump, "shown as a pump by the user");
        assert!(f.show_empty);
        let mut radiator = fan("nct6799.fan2", Kind::Fan, 1600);
        radiator.cpu = Some(CpuSource::Table);
        let all = [radiator, front];
        assert_eq!(f.cpu(&all).map(|f| &*f.key), Some("nct6799.fan4"), "the user's pick over the table");
        assert_eq!(Fans::default().cpu(&all).map(|f| &*f.key), Some("nct6799.fan2"));
    }

    #[test]
    fn angles_advance_by_speed_only_while_moving() {
        let mut f = Fans::default();
        let all = [fan("a", Kind::Fan, 1150), fan("b", Kind::Fan, 0)];
        let t0 = Instant::now();
        f.spin(&all, t0, true);
        f.spin(&all, t0 + std::time::Duration::from_millis(100), true);
        assert!((f.angle(&all[0]) - 36.0).abs() < 0.01, "1,150 RPM: one turn a second, 36° in 0.1 s");
        let mut p = Fans::default();
        let pump = [fan("p", Kind::Pump, 1600), fan("q", Kind::Pump, 6000)];
        p.spin(&pump, t0, true);
        p.spin(&pump, t0 + std::time::Duration::from_millis(100), true);
        assert!((p.angle(&pump[0]) - 36.0).abs() < 0.01, "a pump: one turn every 1600 / RPM s");
        assert!((p.angle(&pump[1]) - MAX_DEG_S * 0.1).abs() < 0.01, "a fast pump turns at the cap");
        assert_eq!(f.angle(&all[1]), 0.0, "a stopped fan stays");
        f.spin(&all, t0 + std::time::Duration::from_millis(600), false);
        f.spin(&all, t0 + std::time::Duration::from_millis(700), true);
        assert!((f.angle(&all[0]) - 72.0).abs() < 0.01, "still for 0.5 s, then on from where it stood");
    }

    #[test]
    fn the_angle_follows_time_not_frames() {
        // the same 0.2 s at 260, 60 and 25 frames a second turns a picture by the same angle
        let all = [fan("a", Kind::Fan, 1150), fan("p", Kind::Pump, 5800)];
        let t0 = Instant::now();
        let turned = |hz: u32| {
            let mut f = Fans::default();
            let frames = hz / 5;
            for i in 0..=frames {
                f.spin(&all, t0 + std::time::Duration::from_secs_f64(i as f64 / hz as f64), true);
            }
            (f.angle(&all[0]), f.angle(&all[1]))
        };
        let (fan260, pump260) = turned(260);
        for hz in [60, 25] {
            let (fan, pump) = turned(hz);
            assert!((fan - fan260).abs() < 0.05, "{hz} Hz: the fan turned {fan}°, at 260 Hz {fan260}°");
            assert!((pump - pump260).abs() < 0.05, "{hz} Hz: the pump turned {pump}°, at 260 Hz {pump260}°");
        }
        assert!((fan260 - 72.0).abs() < 0.05, "one turn a second: 72° in 0.2 s");
        assert!((pump260 - 120.0).abs() < 0.05, "a fast pump at the cap: 600°/s");
    }

    #[test]
    fn only_turning_pictures_animate() {
        let f = Fans::default();
        assert!(!f.animating(&[fan("p", Kind::Pump, 0), fan("a", Kind::Fan, 0)]), "nothing turns");
        let mut empty = fan("e", Kind::Fan, 0);
        empty.empty = true;
        assert!(!f.animating(&[empty]));
        assert!(f.animating(&[fan("p", Kind::Pump, 5800)]), "a running pump breathes");
    }

    #[test]
    fn spinning_counts_fans_not_pumps_or_empty_headers() {
        let f = Fans::default();
        let mut e = fan("e", Kind::Fan, 0);
        e.empty = true;
        let all = [fan("p", Kind::Pump, 5800), fan("a", Kind::Fan, 1600), fan("b", Kind::Fan, 0), fan("c", Kind::Fan, 900), e];
        let rows: Vec<&Fan> = all.iter().collect();
        assert_eq!(spinning(&f, &rows).as_deref(), Some("2 of 3 spinning"));
        assert_eq!(spinning(&f, &rows[..1]), None, "a pump alone");
    }

    #[test]
    fn a_stopped_pump_is_notified_once_per_stop() {
        let mut f = Fans::default();
        let run = [fan("p", Kind::Pump, 2600), fan("a", Kind::Fan, 0)];
        let stop = [fan("p", Kind::Pump, 0), fan("a", Kind::Fan, 0)];
        assert!(f.newly_stopped(&run).is_empty());
        assert!(f.newly_stopped(&stop).is_empty(), "one sample at 0 can be a glitch");
        assert_eq!(f.newly_stopped(&stop).len(), 1, "two in a row: notify");
        assert!(f.newly_stopped(&stop).is_empty(), "not again every second");
        assert!(f.newly_stopped(&run).is_empty());
        f.newly_stopped(&stop);
        assert_eq!(f.newly_stopped(&stop).len(), 1, "it ran again, so a new stop is a new alarm");
        assert!(f.stopped_pump(&stop).is_some() && f.stopped_pump(&run).is_none());
        let mut fan_only = Fans::default();
        let zero = [fan("a", Kind::Fan, 0)];
        fan_only.newly_stopped(&zero);
        assert!(fan_only.newly_stopped(&zero).is_empty(), "a stopped fan is no alarm");
    }

    #[test]
    fn empty_headers_hidden_unless_asked() {
        let mut f = Fans::default();
        let mut e = fan("e", Kind::Fan, 0);
        e.empty = true;
        let all = [fan("a", Kind::Fan, 900), e];
        assert_eq!(f.rows(&all).len(), 1);
        f.show_empty = true;
        assert_eq!(f.rows(&all).len(), 2);
    }

    #[test]
    fn rpm_and_disc() {
        assert_eq!(rpm(1250), "1,250 RPM");
        assert_eq!(disc(0), 0.0);
        assert!((disc(1250) - 0.11).abs() < 1e-6, "the mockup's 11 % at 1,250 RPM");
        assert!((disc(9000) - 0.17).abs() < 1e-6);
    }
}
