//! Processes: apps with their process trees, search, sort, End task.

use super::parts::{self, LABEL, SMALL};
use super::{Column, Ending, Monitor, Msg, Phase, Pick, Sort, glyphs};
use crate::data::apps::{self, App, Key};
use crate::data::kill::Target;
use crate::data::procs::Process;
use crate::format;
use iced::widget::{Space, button, canvas, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Renderer, Theme, mouse};
use minice_glass::{Tokens, fonts};
use std::cmp::Ordering;
use std::time::Instant;

const ROW_H: f32 = 40.0;
/// The table pane's corner radius; the sticky header's plate follows it at the top.
pub const PANE_R: f32 = 18.0;
/// Columns: Name 40 %, CPU 13 %, Memory 15 %, GPU 11 %, Disk 12 %, PID 9 %.
const W: [u16; 6] = [40, 13, 15, 11, 12, 9];
/// Tree: where depth 0 starts, the step per level, and the deepest level drawn indented.
const INDENT0: f32 = 28.0;
const STEP: f32 = 18.0;
const MAX_DEPTH: usize = 8;
/// Heat scale tops: 12 % CPU; memory a sixth of RAM (5 GB on the mockup's 31 GB).
const CPU_HOT: f32 = 0.12;

pub fn fallback_glyph(a: &App) -> &'static str {
    match a.key {
        Key::Command(_) => glyphs::TERM,
        _ => glyphs::GEAR,
    }
}

pub fn search<'a>(t: &Tokens, value: &str) -> Element<'a, Msg> {
    let (ink, muted, field) = (t.ink, t.muted, t.field);
    let input = text_input("Search processes", value).on_input(Msg::Search).size(14).padding(0).style(move |_, _| text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: muted,
        placeholder: Color { a: muted.a * 0.75, ..muted },
        value: ink,
        selection: Color { a: 0.3, ..ink },
    });
    container(row![parts::icon(glyphs::SEARCH, 16.0, 1.6, muted), input].spacing(8).align_y(Alignment::Center))
        .width(220)
        .height(34)
        .padding([0, 12])
        .center_y(34)
        .style(move |_| container::Style {
            background: Some(field.into()),
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

pub fn end_button<'a>(t: &Tokens, enabled: bool) -> Element<'a, Msg> {
    let (danger, text_c) = (t.danger, t.danger_text);
    let alpha = if enabled { 1.0 } else { 0.4 };
    let fg = Color { a: text_c.a * alpha, ..text_c };
    let b = button(
        container(
            row![parts::icon(glyphs::END, 16.0, 1.7, fg), text("End task").size(14).font(fonts::MEDIUM).color(fg)]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .center_y(34),
    )
    .height(34)
    .padding([0, 14])
    .style(move |_, st| {
        let hover = matches!(st, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Color { a: (if hover { 0.24 } else { 0.16 }) * alpha, ..danger }.into()),
            text_color: fg,
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        }
    });
    let b = if enabled { b.on_press(Msg::EndTask) } else { b };
    container(b).center_y(34).into()
}

fn cmp_f32(a: f32, b: f32) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

pub fn cmp_apps(sort: Sort, a: &App, b: &App) -> Ordering {
    let o = match sort.by {
        Column::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        Column::Cpu => cmp_f32(a.cpu, b.cpu),
        Column::Memory => a.mem.cmp(&b.mem),
        Column::Gpu => cmp_f32(a.gpu, b.gpu),
        Column::Disk => cmp_f32(a.disk_bps, b.disk_bps),
    };
    let o = if sort.desc { o.reverse() } else { o };
    o.then_with(|| a.name.cmp(&b.name)).then_with(|| a.leader.cmp(&b.leader))
}

pub fn cmp_procs(sort: Sort, a: &Process, b: &Process) -> Ordering {
    let o = match sort.by {
        Column::Name => a.comm.to_lowercase().cmp(&b.comm.to_lowercase()),
        Column::Cpu => cmp_f32(a.cpu, b.cpu),
        Column::Memory => a.mem.cmp(&b.mem),
        Column::Gpu => cmp_f32(a.gpu, b.gpu),
        Column::Disk => cmp_f32(a.disk_bps, b.disk_bps),
    };
    let o = if sort.desc { o.reverse() } else { o };
    o.then_with(|| a.pid.cmp(&b.pid))
}

/// Does an app match the search (its name, a process name or a pid)?
pub fn matches(app: &App, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let q = q.to_lowercase();
    app.name.to_lowercase().contains(&q) || app.procs.iter().any(|p| p.comm.to_lowercase().contains(&q) || p.pid.to_string() == q)
}

pub fn view(m: &Monitor) -> Element<'_, Msg> {
    let t = m.tokens();
    let mut apps: Vec<&App> = m.apps.iter().filter(|a| matches(a, m.search.trim())).collect();
    apps.sort_by(|a, b| cmp_apps(m.sort, a, b));
    let mem_hot = m.snap.as_ref().map(|s| s.mem.total as f32 / 6.0).unwrap_or(5e9).max(1e9);

    let mut rows = column![];
    let mut shown = 0usize;
    for app in &apps {
        shown += 1;
        let expanded = m.expanded.contains(&app.key);
        let pick = Pick::App(app.key.clone());
        let name = name_cell(
            t,
            app,
            expanded,
            app.procs.len() > 1,
            &app.name,
            Some(app.procs.len()),
            &[],
            None,
            Msg::Toggle(app.key.clone()),
            26.0,
        );
        rows = rows.push(table_row(t, m, pick, name, app.cpu, app.mem, app.gpu, app.disk_bps, app.leader, mem_hot));
        if expanded && app.procs.len() > 1 {
            let sort = m.sort;
            let roots = apps::tree(&app.procs, &|a, b| cmp_procs(sort, a, b));
            let collapsed = |i: usize| {
                let p = &app.procs[i];
                m.collapsed.contains(&Target { pid: p.pid, start: p.start })
            };
            for r in apps::flatten(&roots, &collapsed) {
                let p = &app.procs[r.index];
                let target = Target { pid: p.pid, start: p.start };
                let label = apps::process_label(p, app);
                let toggle = Msg::ToggleProc(target);
                let name = name_cell(t, app, r.expanded, r.has_children, &label, None, &r.guides, Some(r.depth), toggle, 26.0);
                rows =
                    rows.push(table_row(t, m, Pick::Proc(app.key.clone(), target), name, p.cpu, p.mem, p.gpu, p.disk_bps, p.pid, mem_hot));
            }
        }
    }

    let header = header_row(t, m.sort);
    let total = m.counts.map(|c| c.processes).unwrap_or(0);
    let s = m.snap.as_deref();
    let status = row![
        text(format!("{shown} shown · {} processes", format::count(total as u64))).size(SMALL).color(t.muted).width(Length::Fill),
        text(format!("CPU {}", s.map(|s| format::pct(s.cpu.total)).unwrap_or_default())).size(SMALL).color(t.muted),
        text(format!("Memory {}", s.map(|s| format::pct(s.mem.used_fraction())).unwrap_or_default())).size(SMALL).color(t.muted),
    ]
    .push(match s.and_then(|s| s.gpu.as_ref()).and_then(|g| g.reading.busy) {
        Some(b) => Element::from(text(format!("GPU {}", format::pct(b))).size(SMALL).color(t.muted)),
        None => Space::new().into(),
    })
    .spacing(16)
    .align_y(Alignment::Center)
    .padding([0, 18])
    .height(34);

    let (view, ring, line5) = (t.view, t.white(0.05), t.white(0.05));
    let scroller = scrollable(rows).height(Length::Fill).style(move |th, st| {
        let mut s = scrollable::default(th, st);
        s.vertical_rail.background = None;
        s.vertical_rail.scroller.background = Color { a: 0.18, ..Color::WHITE }.into();
        s.vertical_rail.border = Border::default();
        s
    });
    container(column![header, scroller, hline(line5), status])
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(view.into()),
            border: Border { radius: PANE_R.into(), width: 1.0, color: ring },
            ..Default::default()
        })
        .into()
}

fn hline<'a>(c: Color) -> Element<'a, Msg> {
    container(Space::new().height(1))
        .width(Length::Fill)
        .style(move |_| container::Style { background: Some(c.into()), ..Default::default() })
        .into()
}

fn header_row<'a>(t: &Tokens, sort: Sort) -> Element<'a, Msg> {
    let cell = |label: &'static str, col: Option<Column>, w: u16, right: bool, pad: Padding| -> Element<'a, Msg> {
        let on = col.is_some_and(|c| c == sort.by);
        let color = if on { t.ink } else { t.muted };
        let mut r = row![text(label).size(SMALL).font(fonts::MEDIUM).color(color)].spacing(6).align_y(Alignment::Center);
        if on {
            r = r.push(parts::icon(if sort.desc { glyphs::SORT_DOWN } else { glyphs::SORT_UP }, 12.0, 2.0, color));
        }
        let inner: Element<'a, Msg> = match col {
            Some(c) => button(r).padding(0).style(|_, _| button::Style::default()).on_press(Msg::Sort(c)).into(),
            None => r.into(),
        };
        let c = container(inner).width(Length::FillPortion(w)).height(38).center_y(38).padding(pad);
        if right { c.align_x(iced::alignment::Horizontal::Right).into() } else { c.into() }
    };
    let p = |l: f32, r: f32| Padding { top: 0.0, right: r, bottom: 0.0, left: l };
    let bar = t.white(0.08);
    let bg = Color { a: 0.28, ..Color::BLACK };
    column![
        container(
            row![
                cell("Name", Some(Column::Name), W[0], false, p(18.0, 12.0)),
                cell("CPU", Some(Column::Cpu), W[1], true, p(12.0, 12.0)),
                cell("Memory", Some(Column::Memory), W[2], true, p(12.0, 12.0)),
                cell("GPU", Some(Column::Gpu), W[3], true, p(12.0, 12.0)),
                cell("Disk", Some(Column::Disk), W[4], true, p(12.0, 12.0)),
                cell("PID", None, W[5], true, p(12.0, 18.0)),
            ]
            .padding(Padding { right: 10.0, ..Padding::ZERO })
        )
        .style(move |_| header_plate(bg)),
        hline(bar)
    ]
    .into()
}

/// The header's dark plate. The pane's `clip` is rectangular, so a square
/// plate would poke out of the pane's rounded top corners: round its top.
fn header_plate(bg: Color) -> container::Style {
    container::Style {
        background: Some(bg.into()),
        border: Border { radius: iced::border::top(PANE_R), ..Default::default() },
        ..Default::default()
    }
}

/// The guide lines left of a process row: one vertical per ancestor level that
/// continues below, and the elbow into this row.
struct Guides {
    guides: Vec<bool>,
    depth: usize,
    color: Color,
}

fn chevron_center(depth: Option<usize>) -> f32 {
    match depth {
        None => 11.0,
        Some(d) => INDENT0 + d.min(MAX_DEPTH) as f32 * STEP + 11.0,
    }
}

impl canvas::Program<Msg> for Guides {
    type State = ();
    fn draw(&self, _s: &(), renderer: &Renderer, _t: &Theme, bounds: Rectangle, _c: mouse::Cursor) -> Vec<canvas::Geometry> {
        use canvas::{Path, Stroke};
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let h = bounds.height;
        let stroke = Stroke::default().with_color(self.color).with_width(1.0);
        let parent_x = |level: usize| if level == 0 { chevron_center(None) } else { chevron_center(Some(level - 1)) };
        for level in 0..self.depth.min(MAX_DEPTH + 1) {
            if self.guides.get(level).copied().unwrap_or(false) {
                let x = parent_x(level).round() + 0.5;
                f.stroke(&Path::line(Point::new(x, 0.0), Point::new(x, h)), stroke);
            }
        }
        if self.depth <= MAX_DEPTH {
            let x = parent_x(self.depth).round() + 0.5;
            let more = self.guides.get(self.depth).copied().unwrap_or(false);
            let mid = (h / 2.0).round() + 0.5;
            f.stroke(&Path::line(Point::new(x, 0.0), Point::new(x, if more { h } else { mid })), stroke);
            let end = chevron_center(Some(self.depth)) - 11.0 + 2.0;
            f.stroke(&Path::line(Point::new(x, mid), Point::new(end, mid)), stroke);
        }
        vec![f.into_geometry()]
    }
}

#[allow(clippy::too_many_arguments)]
fn name_cell<'a>(
    t: &Tokens,
    app: &App,
    expanded: bool,
    has_children: bool,
    label: &str,
    count: Option<usize>,
    guides: &[bool],
    depth: Option<usize>,
    toggle: Msg,
    tile: f32,
) -> Element<'a, Msg> {
    let muted = t.muted;
    let white8 = t.white(0.08);
    let chevron: Element<'a, Msg> = if has_children {
        button(container(parts::icon(if expanded { glyphs::CHEVRON_DOWN } else { glyphs::CHEVRON_RIGHT }, 14.0, 1.7, muted)).center(22))
            .width(22)
            .height(22)
            .padding(0)
            .on_press(toggle)
            .style(move |_, st| button::Style {
                background: matches!(st, button::Status::Hovered | button::Status::Pressed).then(|| white8.into()),
                border: Border { radius: 999.0.into(), ..Default::default() },
                ..Default::default()
            })
            .into()
    } else {
        Space::new().width(22).into()
    };
    let mut r = row![].align_y(Alignment::Center);
    if let Some(d) = depth {
        let indent = INDENT0 + d.min(MAX_DEPTH) as f32 * STEP;
        r = r.push(canvas(Guides { guides: guides.to_vec(), depth: d, color: t.white(0.1) }).width(indent).height(ROW_H));
    }
    r = r.push(chevron).push(Space::new().width(6));
    let mut name = row![
        parts::app_tile(t, app.icon_path.as_deref(), fallback_glyph(app), tile),
        text(label.to_string()).size(14).color(t.ink).wrapping(text::Wrapping::None),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if let Some(n) = count.filter(|n| *n > 1) {
        name = name.push(text(format!("({n})")).size(SMALL).color(t.muted));
    }
    r.push(name).into()
}

#[allow(clippy::too_many_arguments)]
fn table_row<'a>(
    t: &Tokens,
    m: &Monitor,
    pick: Pick,
    name: Element<'a, Msg>,
    cpu: f32,
    mem: u64,
    gpu: f32,
    disk: f32,
    pid: u32,
    mem_hot: f32,
) -> Element<'a, Msg> {
    let selected = m.selected.as_ref() == Some(&pick);
    let num = |s: String, c: Color| text(s).size(LABEL).color(c);
    let cell = |e: Element<'a, Msg>, w: u16, pad: Padding| {
        container(e).width(Length::FillPortion(w)).height(ROW_H).center_y(ROW_H).align_x(iced::alignment::Horizontal::Right).padding(pad)
    };
    let p = |l: f32, r: f32| Padding { top: 0.0, right: r, bottom: 0.0, left: l };
    let cpu_heat = if cpu * 100.0 <= 0.05 { 0.0 } else { cpu / CPU_HOT };
    let mem_heat = if mem < 50 << 20 { 0.0 } else { mem as f32 / mem_hot };
    let gpu_c = if gpu < 0.005 { t.muted } else { t.ink };
    let disk_c = if disk < 0.05 * 1024.0 { t.muted } else { t.ink };
    let content = row![
        container(name).width(Length::FillPortion(W[0])).height(ROW_H).center_y(ROW_H).padding(p(10.0, 12.0)).clip(true),
        cell(parts::plate(t, format::pct_fine(cpu), cpu_heat, 48.0), W[1], p(8.0, 8.0)),
        cell(parts::plate(t, format::mem(mem), mem_heat, 60.0), W[2], p(8.0, 8.0)),
        cell(num(if gpu < 0.005 { "0%".into() } else { format::pct(gpu) }, gpu_c).into(), W[3], p(12.0, 12.0)),
        cell(num(format::rate(disk as f64), disk_c).into(), W[4], p(12.0, 12.0)),
        cell(text(pid.to_string()).size(SMALL).font(parts::mono()).color(t.muted).into(), W[5], p(12.0, 18.0)),
    ];
    let (hover_bg, sel_bg, line) = (t.white(0.04), t.white(0.1), t.white(0.05));
    let b = button(content).padding(0).width(Length::Fill).on_press(Msg::Select(pick)).style(move |_, st| button::Style {
        background: if selected {
            Some(sel_bg.into())
        } else if matches!(st, button::Status::Hovered | button::Status::Pressed) {
            Some(hover_bg.into())
        } else {
            None
        },
        ..Default::default()
    });
    column![b, hline(line)].padding(Padding { right: 10.0, ..Padding::ZERO }).into()
}

/// The End task dialog over a dimmed window.
/// `window_radius`: the window's corner radius (0 when maximized), which the
/// scrim follows so it dims the corners too.
pub fn dialog<'a>(t: &Tokens, e: &Ending, now: Instant, window_radius: f32) -> Element<'a, Msg> {
    let p = minice_glass::motion::progress(e.opened, super::DIALOG_IN, now);
    let scrim = Color { a: 0.45 * p, ..Color::from_rgb8(4, 5, 8) };
    let (title, body, action, msg) = match e.phase {
        Phase::Confirm | Phase::Ending(_) => {
            let n = e.targets.len();
            let body = if n == 1 {
                "Unsaved work in it will be lost.".to_string()
            } else {
                format!("Unsaved work in its {n} processes will be lost.")
            };
            (format!("End {}?", e.name), body, "End task", Msg::Confirm)
        }
        Phase::Stuck => (
            format!("{} is still running", e.name),
            "Force quit stops it at once. Unsaved work will be lost.".to_string(),
            "Force quit",
            Msg::ForceQuit,
        ),
    };
    let busy = matches!(e.phase, Phase::Ending(_));
    let (field, ink, danger) = (t.field, t.ink, t.danger);
    let white12 = t.white(0.12);
    let cancel = button(container(text("Cancel").size(14).font(fonts::MEDIUM).color(ink)).center_y(36))
        .height(36)
        .padding([0, 16])
        .on_press(Msg::Cancel)
        .style(move |_, st| button::Style {
            background: Some(if matches!(st, button::Status::Hovered | button::Status::Pressed) { white12 } else { field }.into()),
            border: Border { radius: 999.0.into(), ..Default::default() },
            text_color: ink,
            ..Default::default()
        });
    let on_danger = Color::from_rgb8(0x1a, 0x0b, 0x0e);
    let mut act = button(container(text(action).size(14).font(fonts::SEMIBOLD).color(on_danger)).center_y(36))
        .height(36)
        .padding([0, 16])
        .style(move |_, st| button::Style {
            background: Some(
                match st {
                    button::Status::Hovered => {
                        Color { r: (danger.r * 1.08).min(1.0), g: (danger.g * 1.08).min(1.0), b: (danger.b * 1.08).min(1.0), ..danger }
                    }
                    button::Status::Disabled => Color { a: 0.6, ..danger },
                    _ => danger,
                }
                .into(),
            ),
            border: Border { radius: 999.0.into(), ..Default::default() },
            text_color: on_danger,
            ..Default::default()
        });
    if !busy {
        act = act.on_press(msg);
    }
    let head = row![parts::app_tile(t, e.icon.as_deref(), glyphs::GEAR, 40.0), text(title).size(17).font(fonts::SEMIBOLD).color(ink)]
        .spacing(12)
        .align_y(Alignment::Center);
    let menu = t.menu;
    let edge = t.white(0.3);
    let card = container(
        column![head, text(body).size(14).color(t.muted).line_height(1.5), row![Space::new().width(Length::Fill), cancel, act].spacing(8)]
            .spacing(16),
    )
    .width(380)
    .padding(20)
    .style(move |_| container::Style {
        background: Some(menu.into()),
        border: Border { radius: 22.0.into(), width: 0.0, color: Color::TRANSPARENT },
        shadow: iced::Shadow {
            color: Color { a: 0.75, ..Color::from_rgb8(4, 5, 8) },
            offset: iced::Vector::new(0.0, 24.0),
            blur_radius: 60.0,
        },
        ..Default::default()
    });
    let _ = edge;
    let card = container(card).padding(Padding { top: (1.0 - p) * 8.0, ..Padding::ZERO });
    // Clicks on the scrim do nothing (the dialog decides); the window stays put.
    iced::widget::mouse_area(container(card).center(Length::Fill).style(move |_| container::Style {
        background: Some(scrim.into()),
        border: Border { radius: window_radius.into(), ..Default::default() },
        ..Default::default()
    }))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::procs::Fixed;
    use std::sync::Arc;

    fn proc(pid: u32, comm: &str, cpu: f32) -> Process {
        Process {
            pid,
            ppid: 1,
            comm: comm.into(),
            start: pid as u64,
            fixed: Arc::new(Fixed::default()),
            cpu,
            mem: pid as u64,
            disk_bps: 0.0,
            gpu: 0.0,
        }
    }

    fn app(name: &str, cpu: f32, procs: Vec<Process>) -> App {
        App {
            key: Key::Unit(name.into()),
            name: name.into(),
            icon: None,
            icon_path: None,
            leader: procs[0].pid,
            cpu,
            mem: 0,
            disk_bps: 0.0,
            gpu: 0.0,
            procs,
        }
    }

    #[test]
    fn sort_and_search() {
        let a = app("Brave", 0.3, vec![proc(10, "brave", 0.3)]);
        let b = app("cargo", 0.5, vec![proc(20, "rustc", 0.5)]);
        let mut v = [&a, &b];
        v.sort_by(|x, y| cmp_apps(Sort::default(), x, y));
        assert_eq!(v[0].name, "cargo", "CPU, highest first");
        v.sort_by(|x, y| cmp_apps(Sort { by: Column::Name, desc: false }, x, y));
        assert_eq!(v[0].name, "Brave", "names ignore case");
        assert!(matches(&b, "RUST"));
        assert!(matches(&a, "10"));
        assert!(!matches(&a, "1"), "pid matches whole");
        assert!(matches(&a, ""));
    }

    #[test]
    fn header_plate_follows_the_pane_corners() {
        let r = header_plate(Color::BLACK).border.radius;
        assert_eq!((r.top_left, r.top_right), (PANE_R, PANE_R), "rounded like the pane at the top");
        assert_eq!((r.bottom_left, r.bottom_right), (0.0, 0.0), "square where it meets the rows");
    }

    #[test]
    fn chevron_columns_step_per_level() {
        assert_eq!(chevron_center(None), 11.0);
        assert_eq!(chevron_center(Some(0)), INDENT0 + 11.0);
        assert_eq!(chevron_center(Some(2)), INDENT0 + 2.0 * STEP + 11.0);
        assert_eq!(chevron_center(Some(50)), chevron_center(Some(MAX_DEPTH)), "indent is capped");
    }
}
