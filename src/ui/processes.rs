//! Processes: apps with their process trees, search, sort, End task.

use super::columns::{self, Cells, Col};
use super::parts::{self, LABEL, SMALL};
use super::{Monitor, Msg, Pick, Sort, glyphs};
use crate::data::apps::{self, App, Key};
use crate::data::kill::Target;
use crate::data::procs::Process;
use crate::format;
use crate::lang::{fill, plural_form, tr, trf};
use iced::widget::{Space, button, canvas, column, container, mouse_area, row, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Renderer, Theme, mouse};
use minice_glass::{Tokens, fonts};
use std::cmp::Ordering;

const ROW_H: f32 = 40.0;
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
    search_field(t, value, tr("Search processes"), Msg::Search)
}

/// The header's search capsule (220 wide, 34 high).
pub fn search_field<'a>(t: &Tokens, value: &str, placeholder: &str, on_input: fn(String) -> Msg) -> Element<'a, Msg> {
    let (ink, muted, field) = (t.ink, t.muted, t.field);
    let input = text_input(placeholder, value).on_input(on_input).size(14).padding(0).style(move |_, _| text_input::Style {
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
            row![parts::icon(glyphs::END, 16.0, 1.7, fg), text(tr("End task")).size(14).font(fonts::MEDIUM).color(fg)]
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

/// A row is shown as suspended when every process in it is stopped.
pub fn is_suspended(mut states: impl Iterator<Item = char>) -> bool {
    let mut any = false;
    let all = states.all(|c| {
        any = true;
        c == 'T' || c == 't'
    });
    any && all
}

pub fn cmp_apps(sort: Sort, a: &App, b: &App) -> Ordering {
    let o = columns::cmp(sort.by, &Cells::of_app(a), &Cells::of_app(b));
    let o = if sort.desc { o.reverse() } else { o };
    o.then_with(|| a.name.cmp(&b.name)).then_with(|| a.leader.cmp(&b.leader))
}

pub fn cmp_procs(sort: Sort, a: &Process, b: &Process) -> Ordering {
    let o = columns::cmp(sort.by, &Cells::of_proc(a), &Cells::of_proc(b));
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
    let cols = m.columns.visible();
    // The pane, less the body's margins, its ring and the scroll bar's lane.
    let shares = portions(&columns::widths(&cols, (m.size.width - 28.0 - 2.0 - 10.0).max(100.0)));
    let now_secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let ctx = Ctx { cols: &cols, shares: &shares, mem_hot, now_secs, boot: m.boot_secs, clk: m.clk };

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
            is_suspended(app.procs.iter().map(|p| p.state)),
        );
        rows = rows.push(table_row(t, m, pick, name, &Cells::of_app(app), &ctx));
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
                let name =
                    name_cell(t, app, r.expanded, r.has_children, &label, None, &r.guides, Some(r.depth), toggle, 26.0, p.state == 'T');
                rows = rows.push(table_row(t, m, Pick::Proc(app.key.clone(), target), name, &Cells::of_proc(p), &ctx));
            }
        }
    }

    let header = header_row(t, m.sort, &cols, &shares);
    let total = m.counts.map(|c| c.processes).unwrap_or(0);
    let s = m.snap.as_deref();
    let paused: Element<'_, Msg> = if m.freeze.held() { parts::paused(t) } else { Space::new().into() };
    let status = row![
        text(format!(
            "{} · {}",
            trf("{n} shown", &[("n", &shown.to_string())]),
            fill(plural_form("{n} process|{n} processes", total as u64), &[("n", &format::count(total as u64))])
        ))
        .size(SMALL)
        .color(t.muted),
        paused,
        Space::new().width(Length::Fill),
        text(format!("{} {}", tr("CPU"), s.map(|s| format::pct(s.cpu.total)).unwrap_or_default())).size(SMALL).color(t.muted),
        text(format!("{} {}", tr("Memory"), s.map(|s| format::pct(s.mem.used_fraction())).unwrap_or_default())).size(SMALL).color(t.muted),
    ]
    .push(match s.and_then(|s| s.gpu.as_ref()).and_then(|g| g.reading.busy) {
        Some(b) => Element::from(text(format!("{} {}", tr("GPU"), format::pct(b))).size(SMALL).color(t.muted)),
        None => Space::new().into(),
    })
    .spacing(16)
    .align_y(Alignment::Center)
    .padding([0, 18])
    .height(34);

    parts::table_pane(t, header, rows, status)
}

/// Widths as fill portions (tenths of a pixel), so the row fills exactly
/// whatever the pane's real width.
fn portions(widths: &[f32]) -> Vec<u16> {
    widths.iter().map(|w| (w * 10.0).round().clamp(1.0, 60_000.0) as u16).collect()
}

/// A cell's padding: 18 at the table's outer edges, 12 between columns
/// (8 around the plates of CPU and Memory).
fn cell_pad(col: Col, first: bool, last: bool, header: bool) -> Padding {
    let inner = if !header && matches!(col, Col::Cpu | Col::Memory) { 8.0 } else { 12.0 };
    let left = if first { if header { 18.0 } else { 10.0 } } else { inner };
    let right = if last { 18.0 } else { inner };
    Padding { top: 0.0, right, bottom: 0.0, left }
}

fn header_row<'a>(t: &Tokens, sort: Sort, cols: &[Col], shares: &[u16]) -> Element<'a, Msg> {
    let mut cells = row![];
    for (i, (&col, &share)) in cols.iter().zip(shares).enumerate() {
        let on = col == sort.by;
        let color = if on { t.ink } else { t.muted };
        let mut r = row![text(col.header()).size(SMALL).font(fonts::MEDIUM).color(color).wrapping(text::Wrapping::None)]
            .spacing(6)
            .align_y(Alignment::Center);
        if on {
            r = r.push(parts::icon(if sort.desc { glyphs::SORT_DOWN } else { glyphs::SORT_UP }, 12.0, 2.0, color));
        }
        let inner: Element<'a, Msg> = if col.sortable() {
            button(r).padding(0).style(|_, _| button::Style::default()).on_press(Msg::Sort(col)).into()
        } else {
            r.into()
        };
        let c = container(inner)
            .width(Length::FillPortion(share))
            .height(38)
            .center_y(38)
            .padding(cell_pad(col, i == 0, i + 1 == cols.len(), true))
            .clip(true);
        cells = cells.push(if col.is_text() { c } else { c.align_x(iced::alignment::Horizontal::Right) });
    }
    // A right click anywhere on the titles opens the column picker.
    mouse_area(parts::table_header(t, cells)).on_right_press(Msg::ColumnMenu).into()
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
    suspended: bool,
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
    if suspended {
        let plate = t.white(0.08);
        name = name.push(container(text(tr("Suspended")).size(11).font(fonts::MEDIUM).color(t.muted)).padding([2, 8]).style(move |_| {
            container::Style {
                background: Some(plate.into()),
                border: Border { radius: 999.0.into(), ..Default::default() },
                ..Default::default()
            }
        }));
    }
    r.push(name).into()
}

/// What every row of one frame shares.
struct Ctx<'c> {
    cols: &'c [Col],
    shares: &'c [u16],
    mem_hot: f32,
    now_secs: u64,
    /// When the machine booted (epoch seconds) and the clock tick rate:
    /// turn `stat` start times and CPU ticks into time.
    boot: u64,
    clk: f64,
}

/// One cell's content.
fn cell<'a>(t: &Tokens, col: Col, c: &Cells, x: &Ctx) -> Element<'a, Msg> {
    let num = |s: String, quiet: bool| text(s).size(LABEL).color(if quiet { t.muted } else { t.ink }).wrapping(text::Wrapping::None);
    let word = |s: String| text(s).size(LABEL).color(t.ink).wrapping(text::Wrapping::None);
    let mono = |s: String| text(s).size(SMALL).font(parts::mono()).color(t.muted).wrapping(text::Wrapping::None);
    let bytes = |b: u64| num(format::mem(b), b < 1 << 20);
    let rate = |bps: f32| num(format::rate(bps as f64), bps < 0.05 * 1024.0);
    match col {
        Col::Name => Space::new().into(),
        Col::Cpu => parts::plate(t, format::pct_fine(c.cpu), if c.cpu * 100.0 <= 0.05 { 0.0 } else { c.cpu / CPU_HOT }, 48.0),
        Col::Memory => parts::plate(t, format::mem(c.mem), if c.mem < 50 << 20 { 0.0 } else { c.mem as f32 / x.mem_hot }, 60.0),
        Col::Gpu => num(if c.gpu < 0.005 { "0%".into() } else { format::pct(c.gpu) }, c.gpu < 0.005).into(),
        Col::Disk => rate(c.disk).into(),
        Col::DiskRead => rate(c.read).into(),
        Col::DiskWrite => rate(c.write).into(),
        Col::Swap => bytes(c.swap).into(),
        Col::Shared => bytes(c.shared).into(),
        Col::GpuMem => bytes(c.vram).into(),
        Col::Threads => num(format::count(c.threads as u64), false).into(),
        Col::CpuTime => num(format::cpu_time(c.cpu_ticks as f64 / x.clk), c.cpu_ticks == 0).into(),
        Col::Priority => {
            let level = tr(crate::data::priority::LEVELS[crate::data::priority::level_of(c.nice)].0);
            word(if c.nice == 0 { level.into() } else { format!("{level} ({})", c.nice) }).into()
        }
        Col::State => word(columns::state_short(c.state).into()).into(),
        Col::User => word(crate::data::details::user_name_cached(c.uid).to_string()).into(),
        Col::Started => num(format::started_short(x.boot + (c.start as f64 / x.clk) as u64, x.now_secs), false).into(),
        Col::Pid => mono(c.pid.to_string()).into(),
        // A long command line would lay out text nobody sees: the cell clips at ~200 characters anyway.
        Col::Command => mono(c.cmdline.join(" ").chars().take(200).collect()).into(),
        Col::Scope => mono(crate::data::details::scope(c.cgroup).to_string()).into(),
    }
}

fn table_row<'a>(t: &Tokens, m: &Monitor, pick: Pick, name: Element<'a, Msg>, c: &Cells, x: &Ctx) -> Element<'a, Msg> {
    let selected = m.selected.as_ref() == Some(&pick);
    let mut content = row![];
    let mut name = Some(name);
    for (i, (&col, &share)) in x.cols.iter().zip(x.shares).enumerate() {
        let inner = if col == Col::Name { name.take().unwrap_or_else(|| Space::new().into()) } else { cell(t, col, c, x) };
        let pad = cell_pad(col, i == 0, i + 1 == x.cols.len(), false);
        let e = container(inner).width(Length::FillPortion(share)).height(ROW_H).center_y(ROW_H).padding(pad).clip(true);
        content = content.push(if col.is_text() { e } else { e.align_x(iced::alignment::Horizontal::Right) });
    }
    let (hover_bg, sel_bg, line) = (t.white(0.04), t.white(0.1), t.white(0.05));
    let menu = Msg::RowMenu(pick.clone());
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
    column![mouse_area(b).on_right_press(menu), parts::hline(line)].padding(Padding { right: 10.0, ..Padding::ZERO }).into()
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
            state: 'S',
            start: pid as u64,
            fixed: Arc::new(Fixed::default()),
            cpu,
            mem: pid as u64,
            disk_bps: 0.0,
            gpu: 0.0,
            ..Default::default()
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
            read_bps: 0.0,
            write_bps: 0.0,
            swap: 0,
            shared: 0,
            vram: 0,
            threads: 0,
            cpu_ticks: 0,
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
        v.sort_by(|x, y| cmp_apps(Sort { by: Col::Name, desc: false }, x, y));
        assert_eq!(v[0].name, "Brave", "names ignore case");
        assert!(matches(&b, "RUST"));
        assert!(matches(&a, "10"));
        assert!(!matches(&a, "1"), "pid matches whole");
        assert!(matches(&a, ""));
    }

    #[test]
    fn suspended_rows() {
        assert!(is_suspended("TT".chars()));
        assert!(!is_suspended("TS".chars()), "one still runs");
        assert!(!is_suspended("".chars()));
    }

    #[test]
    fn chevron_columns_step_per_level() {
        assert_eq!(chevron_center(None), 11.0);
        assert_eq!(chevron_center(Some(0)), INDENT0 + 11.0);
        assert_eq!(chevron_center(Some(2)), INDENT0 + 2.0 * STEP + 11.0);
        assert_eq!(chevron_center(Some(50)), chevron_center(Some(MAX_DEPTH)), "indent is capped");
    }
}
