//! The right-click menu of a process row (Processes table, Overview's top
//! processes). Not in the design handoff: drawn in the language of Minice
//! Files' context menu (§4): a floating `menu` plate, radius 16, padding 6,
//! 34 px lines with an 18 px glyph, label 14 and a muted hint on the right,
//! 1 px separators, the dangerous actions last in `danger_text`. Priority and
//! Copy open a second plate beside the first.

use crate::lang::tr;
use super::{Monitor, Msg, Pick, glyphs};
use crate::data::kill::{self, Target};
use crate::data::{Root, priority};
use iced::widget::{Column, Space, button, container, mouse_area, opaque, pin, row, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Point, Shadow, Size};
use minice_glass::{Tokens, glyph, motion};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const MENU_W: f32 = 240.0;
pub const SUB_W: f32 = 220.0;
pub const MENU_IN: Duration = Duration::from_millis(160);
pub const ITEM_H: f32 = 34.0;
/// Lines of a long list of choices (the column picker), so it fits the
/// smallest window: menus of more than [`DENSE_FROM`] lines.
pub const DENSE_H: f32 = 28.0;
pub const DENSE_FROM: usize = 14;

/// The line height of a menu with these items.
pub fn line_height(items: &[Item]) -> f32 {
    if items.len() > DENSE_FROM { DENSE_H } else { ITEM_H }
}
const SEP_H: f32 = 9.0;
const PAD: f32 = 6.0;
const GAP: f32 = 1.0;
const NOTE_H: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    Priority,
    Copy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Reveal,
    Properties,
    Suspend,
    Resume,
    Open(Sub),
    Priority(i32),
    /// The app's Memory & swap dialog.
    MemorySwap,
    CopyName,
    CopyPid,
    CopyCommand,
    EndTask,
    ForceQuit,
    /// On a row of the Services table.
    Service(SvcAct),
    /// The column picker: show or hide this column.
    Column(super::columns::Col),
    /// On the Fans card.
    Fan(super::fans::FanAct),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvcAct {
    Start,
    Stop,
    Restart,
    /// Switch "start at login" on or off.
    Enable,
    Disable,
    CopyName,
    /// Find its main process in Processes.
    ShowProcess,
}

/// One line of a menu.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Act {
        glyph: &'static str,
        label: &'static str,
        hint: String,
        act: Act,
        danger: bool,
        enabled: bool,
        checked: bool,
    },
    Sep,
    /// A muted explanation under the items (why some are greyed out).
    Note(&'static str),
}

pub fn act(glyph: &'static str, label: &'static str, act: Act) -> Item {
    Item::Act { glyph, label, hint: String::new(), act, danger: false, enabled: true, checked: false }
}

impl Item {
    pub fn hint(mut self, h: impl Into<String>) -> Item {
        if let Item::Act { hint, .. } = &mut self {
            *hint = h.into();
        }
        self
    }
    pub fn enabled(mut self, on: bool) -> Item {
        if let Item::Act { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }
    pub fn checked(mut self, on: bool) -> Item {
        if let Item::Act { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }
    pub fn danger(mut self) -> Item {
        if let Item::Act { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    fn height(&self, line_h: f32) -> f32 {
        match self {
            Item::Act { .. } => line_h,
            Item::Sep => SEP_H,
            Item::Note(_) => NOTE_H,
        }
    }
}

/// What the menu acts on, read when it opens.
#[derive(Debug, Clone)]
pub struct RowMenu {
    pub pick: Pick,
    pub at: Point,
    pub opened: Instant,
    pub sub: Option<Sub>,
    /// The app's name, or the process's label.
    pub name: String,
    /// The process that Copy, Properties and Open file location are about:
    /// the app's leader, or the row's process.
    pub lead: Target,
    pub cmdline: String,
    pub exe: Option<PathBuf>,
    /// Ours to signal: the app's processes, or the process and its subtree.
    pub targets: Vec<Target>,
    pub suspended: bool,
    /// Suspending would freeze the desktop (compositor, shell, this window).
    /// Why suspending is not offered ("Desktop", "This window"): the
    /// compositor, the shell or this window is among the processes.
    pub keep_running: Option<&'static str>,
    /// The highest nice among the targets, and the lead's own.
    pub nice_max: i32,
    pub nice: Option<i32>,
    pub floor: i32,
}

impl RowMenu {
    /// Reads what the menu needs about `pick`; `None` when it is gone.
    pub fn open(m: &Monitor, pick: Pick, at: Point) -> Option<RowMenu> {
        let root = Root::system();
        let app = m.apps.iter().find(|a| &a.key == pick.key())?;
        let (name, lead_proc, procs) = match &pick {
            Pick::App(_) => (app.name.clone(), app.procs.iter().find(|p| p.pid == app.leader)?, app.procs.iter().collect::<Vec<_>>()),
            Pick::Proc(_, t) => {
                let p = app.procs.iter().find(|p| p.pid == t.pid && p.start == t.start)?;
                let sub = super::subtree(app, *t);
                (
                    crate::data::apps::process_label(p, app),
                    p,
                    app.procs.iter().filter(|p| sub.contains(&Target { pid: p.pid, start: p.start })).collect(),
                )
            }
        };
        let lead = Target { pid: lead_proc.pid, start: lead_proc.start };
        let me = kill::my_uid();
        let targets = kill::own_targets(procs.iter().copied(), me);
        let self_pid = std::process::id();
        let nices: Vec<i32> = targets.iter().filter_map(|t| priority::nice_of(&root, *t)).collect();
        Some(RowMenu {
            at,
            opened: Instant::now(),
            sub: None,
            name,
            lead,
            cmdline: lead_proc.fixed.cmdline.join(" "),
            exe: std::fs::read_link(format!("/proc/{}/exe", lead.pid))
                .ok()
                .map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").into())
                .filter(|p: &PathBuf| p.is_absolute() && p.exists()),
            suspended: kill::suspended(&root, &targets),
            keep_running: procs.iter().find_map(|p| kill::must_keep_running(p, self_pid)),
            nice_max: nices.iter().copied().max().unwrap_or(0),
            nice: priority::nice_of(&root, lead),
            floor: priority::floor(),
            targets,
            pick,
        })
    }

    pub fn items(&self) -> Vec<Item> {
        let mine = !self.targets.is_empty();
        let pause = if self.suspended {
            act(glyph::PLAY, tr("Resume"), Act::Resume)
        } else {
            act(glyph::PAUSE, tr("Suspend"), Act::Suspend).hint(self.keep_running.unwrap_or(""))
        };
        vec![
            act(glyph::FOLDER, tr("Open file location"), Act::Reveal).enabled(self.exe.is_some()),
            act(glyph::INFO, tr("Properties"), Act::Properties).hint("Alt+Enter"),
            Item::Sep,
            pause.enabled(mine && self.keep_running.is_none()),
            act(glyphs::PRIORITY, tr("Priority"), Act::Open(Sub::Priority)).enabled(mine),
            act(glyphs::MEMORY, tr("Memory & swap…"), Act::MemorySwap),
            act(glyph::COPY, tr("Copy"), Act::Open(Sub::Copy)),
            Item::Sep,
            act(glyphs::END, tr("End task"), Act::EndTask).hint("Del").danger().enabled(mine),
            act(glyphs::BOLT, tr("Force quit"), Act::ForceQuit).danger().enabled(mine),
        ]
    }

    pub fn sub_items(&self, sub: Sub) -> Vec<Item> {
        match sub {
            Sub::Priority => {
                let mut v: Vec<Item> = priority::LEVELS
                    .iter()
                    .map(|&(label, nice)| {
                        act("", tr(label), Act::Priority(nice))
                            .enabled(priority::allowed(nice, self.nice_max, self.floor))
                            .checked(self.nice.is_some_and(|n| priority::LEVELS[priority::level_of(n)].1 == nice))
                    })
                    .collect();
                if priority::LEVELS.iter().any(|&(_, n)| !priority::allowed(n, self.nice_max, self.floor)) {
                    v.push(Item::Note(tr("Higher needs administrator rights")));
                }
                v
            }
            Sub::Copy => vec![
                act(glyph::COPY, tr("Name"), Act::CopyName),
                act(glyph::COPY, "PID", Act::CopyPid).hint(self.lead.pid.to_string()),
                act(glyph::COPY, tr("Command line"), Act::CopyCommand).enabled(!self.cmdline.is_empty()),
            ],
        }
    }
}

pub fn height(items: &[Item], line_h: f32) -> f32 {
    let n = items.len() as f32;
    2.0 * PAD + items.iter().map(|it| it.height(line_h)).sum::<f32>() + GAP * (n - 1.0).max(0.0)
}

/// Top of item `i` inside its plate.
pub fn item_top(items: &[Item], i: usize, line_h: f32) -> f32 {
    PAD + items[..i].iter().map(|it| it.height(line_h) + GAP).sum::<f32>()
}

/// The column picker: every column with a check by the shown ones, in
/// groups (name; what it uses; what it is; its command and scope). Name is
/// always shown, so its line is checked and greyed.
pub fn column_items(cols: super::columns::Columns) -> Vec<Item> {
    use super::columns::{ALL, Col};
    let mut v = Vec::with_capacity(ALL.len() + 3);
    for c in ALL {
        if matches!(c, Col::Cpu | Col::Threads | Col::Command) {
            v.push(Item::Sep);
        }
        let mut it = act("", c.menu_label(), Act::Column(c)).checked(cols.is_on(c));
        if c == Col::Name {
            it = it.enabled(false).hint(tr("Always shown"));
        }
        v.push(it);
    }
    v
}

/// Where the menu opens: at the pointer, flipped left / up when it would
/// leave the window (4 px margin).
pub fn origin(at: Point, size: Size, window: Size) -> Point {
    let x = if at.x + size.width + 4.0 > window.width { (at.x - size.width).max(4.0) } else { at.x };
    let y = if at.y + size.height + 4.0 > window.height { (at.y - size.height).max(4.0) } else { at.y };
    Point::new(x, y)
}

/// Where a submenu opens: right of the menu at its parent line (left when
/// there is no room), kept inside the window.
pub fn sub_origin(menu: Point, parent_top: f32, size: Size, window: Size) -> Point {
    let right = menu.x + MENU_W - 2.0;
    let x = if right + size.width + 4.0 > window.width { (menu.x - size.width + 2.0).max(4.0) } else { right };
    let y = (menu.y + parent_top - PAD).min(window.height - size.height - 4.0).max(4.0);
    Point::new(x, y)
}

fn floating(t: &Tokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(t.menu)),
        text_color: Some(t.ink),
        border: Border { radius: 16.0.into(), width: 1.0, color: t.white(0.10) },
        shadow: Shadow {
            color: Color { a: 0.55 * t.menu.a, ..minice_glass::tokens::fixed::SHADOW },
            offset: iced::Vector::new(0.0, 18.0),
            blur_radius: 40.0,
        },
        snap: true,
    }
}

fn plate<'a>(t: &Tokens, items: &[Item], width: f32, sub_of: Option<Sub>, open: Option<Sub>, line_h: f32) -> Element<'a, Msg> {
    let mut col = Column::new().spacing(GAP);
    for it in items {
        match it {
            Item::Sep => {
                let c = t.white(0.08);
                col = col.push(
                    container(
                        container(Space::new())
                            .width(Length::Fill)
                            .height(1)
                            .style(move |_| container::Style { background: Some(c.into()), ..Default::default() }),
                    )
                    .padding([4, 8]),
                );
            }
            Item::Note(s) => {
                col = col.push(container(text(*s).size(12).color(t.muted)).height(NOTE_H).padding([0, 10]).center_y(NOTE_H));
            }
            Item::Act { glyph: g, label, hint, act, danger, enabled, checked } => {
                let alpha = if *enabled { 1.0 } else { 0.4 };
                let fade = |c: Color| Color { a: c.a * alpha, ..c };
                let (ink, sub) = if *danger { (t.danger_text, t.danger_text) } else { (t.ink, t.muted) };
                let (ink, sub, icon_c) = (fade(ink), fade(sub), fade(if *danger { t.danger_text } else { t.muted }));
                let lead: Element<'a, Msg> = if *checked {
                    glyph::icon(glyph::CHECK, 18.0, 1.8, fade(t.accent))
                } else if g.is_empty() {
                    Space::new().width(18).into()
                } else {
                    glyph::icon(g, 18.0, 1.6, icon_c)
                };
                let mut line = row![lead, text(*label).size(14).color(ink).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
                if !hint.is_empty() {
                    line = line.push(text(hint.clone()).size(12).color(sub));
                }
                let opens = match act {
                    Act::Open(s) => Some(*s),
                    _ => None,
                };
                if opens.is_some() {
                    line = line.push(glyph::icon(glyphs::CHEVRON_RIGHT, 14.0, 1.7, sub));
                }
                let lit = opens.is_some() && opens == open;
                let hover = t.white(0.08);
                let mut b =
                    button(container(line).center_y(Length::Fill).padding([0, 10])).width(Length::Fill).height(line_h).padding(0).style(
                        move |_, st| button::Style {
                            background: (lit || (alpha == 1.0 && matches!(st, button::Status::Hovered | button::Status::Pressed)))
                                .then(|| hover.into()),
                            text_color: ink,
                            border: Border { radius: 10.0.into(), ..Default::default() },
                            ..Default::default()
                        },
                    );
                if *enabled {
                    b = b.on_press(Msg::MenuAct(*act));
                }
                // In the main plate, resting on a line opens its submenu (or
                // closes the open one); inside a submenu nothing changes.
                let line: Element<'a, Msg> = match sub_of {
                    None => mouse_area(b).on_enter(Msg::SubMenu(if *enabled { opens } else { None })).into(),
                    Some(_) => b.into(),
                };
                col = col.push(line);
            }
        }
    }
    let style = floating(t);
    opaque(container(col).padding(PAD).width(width).style(move |_| style))
}

/// The menu over the window: a full-window catcher (a click elsewhere only
/// closes it), the plate, and the open submenu.
pub fn view<'a>(t: &Tokens, menu: &RowMenu, window: Size, now: Instant) -> Element<'a, Msg> {
    overlay(t, menu.items(), menu.sub.map(|s| (s, menu.sub_items(s))), menu.at, menu.opened, window, now)
}

/// Any menu: `items` opened at `at` (flipping at the window's edges), and the
/// open submenu beside its parent line.
pub fn overlay<'a>(
    t: &Tokens,
    items: Vec<Item>,
    sub: Option<(Sub, Vec<Item>)>,
    at: Point,
    opened: Instant,
    window: Size,
    now: Instant,
) -> Element<'a, Msg> {
    let p = motion::progress(opened, MENU_IN, now);
    let line_h = line_height(&items);
    let t = &t.faded(p);
    let h = height(&items, line_h);
    let o = origin(at, Size::new(MENU_W, h), window);
    let lift = 4.0 * (1.0 - p);
    let y = o.y + if o.y < at.y { lift } else { -lift };
    let catcher = mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(Msg::CloseMenu).on_right_press(Msg::CloseMenu);
    let mut layers = stack![opaque(catcher), pin(plate(t, &items, MENU_W, None, sub.as_ref().map(|s| s.0), line_h)).x(o.x).y(y)];
    if let Some((sub, sub_items)) = sub {
        let parent = items.iter().position(|it| matches!(it, Item::Act { act: Act::Open(s), .. } if *s == sub)).unwrap_or(0);
        let so = sub_origin(Point::new(o.x, y), item_top(&items, parent, line_h), Size::new(SUB_W, height(&sub_items, line_h)), window);
        layers = layers.push(pin(plate(t, &sub_items, SUB_W, Some(sub), None, line_h)).x(so.x).y(so.y));
    }
    layers.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::apps::Key;

    fn menu() -> RowMenu {
        RowMenu {
            pick: Pick::App(Key::Unit("x".into())),
            at: Point::ORIGIN,
            opened: Instant::now(),
            sub: None,
            name: "Steam".into(),
            lead: Target { pid: 42, start: 1 },
            cmdline: "steam -silent".into(),
            exe: Some("/usr/bin/steam".into()),
            targets: vec![Target { pid: 42, start: 1 }],
            suspended: false,
            keep_running: None,
            nice_max: 0,
            nice: Some(0),
            floor: 20,
        }
    }

    fn enabled(items: &[Item], label: &str) -> bool {
        items.iter().any(|it| matches!(it, Item::Act { label: l, enabled: true, .. } if *l == label))
    }

    #[test]
    fn main_menu() {
        let m = menu();
        let items = m.items();
        assert!(enabled(&items, "Suspend") && enabled(&items, "End task") && enabled(&items, "Open file location"));
        assert!(matches!(items.last(), Some(Item::Act { act: Act::ForceQuit, danger: true, .. })), "dangerous actions last");
        let others = RowMenu { targets: vec![], exe: None, ..menu() };
        let items = others.items();
        assert!(!enabled(&items, "Suspend") && !enabled(&items, "End task") && !enabled(&items, "Priority"), "not ours");
        assert!(enabled(&items, "Properties") && enabled(&items, "Copy"), "looking is always allowed");
        assert!(!enabled(&items, "Open file location"), "no executable to show");
        assert!(enabled(&RowMenu { suspended: true, ..menu() }.items(), "Resume"));
        let kwin = RowMenu { keep_running: Some("Desktop"), ..menu() }.items();
        assert!(!enabled(&kwin, "Suspend"), "the compositor stays running");
        assert!(kwin.iter().any(|it| matches!(it, Item::Act { label: "Suspend", hint, .. } if hint == "Desktop")), "and says why");
    }

    #[test]
    fn priority_without_root() {
        let m = RowMenu { nice_max: 10, nice: Some(10), ..menu() };
        let items = m.sub_items(Sub::Priority);
        assert!(!enabled(&items, "Normal") && !enabled(&items, "High"), "back up needs root");
        assert!(enabled(&items, "Low") && enabled(&items, "Very low"));
        assert!(items.iter().any(|it| matches!(it, Item::Act { label: "Low", checked: true, .. })), "the current level is ticked");
        assert!(matches!(items.last(), Some(Item::Note(_))), "says why");
        let root = RowMenu { floor: -20, ..m };
        assert!(enabled(&root.sub_items(Sub::Priority), "High"));
        assert!(!matches!(root.sub_items(Sub::Priority).last(), Some(Item::Note(_))));
    }

    #[test]
    fn geometry() {
        let items = menu().items();
        assert_eq!(height(&items, ITEM_H), 12.0 + 8.0 * ITEM_H + 2.0 * SEP_H + 9.0);
        assert_eq!(item_top(&items, 0, ITEM_H), PAD);
        assert_eq!(item_top(&items, 3, ITEM_H), PAD + 2.0 * (ITEM_H + GAP) + SEP_H + GAP);
        let w = Size::new(1180.0, 740.0);
        assert_eq!(origin(Point::new(100.0, 100.0), Size::new(240.0, 300.0), w), Point::new(100.0, 100.0));
        assert_eq!(origin(Point::new(1100.0, 600.0), Size::new(240.0, 300.0), w), Point::new(860.0, 300.0), "flips at the edges");
        assert_eq!(sub_origin(Point::new(100.0, 100.0), 50.0, Size::new(220.0, 200.0), w), Point::new(338.0, 144.0));
        assert_eq!(sub_origin(Point::new(800.0, 100.0), 50.0, Size::new(220.0, 200.0), w).x, 582.0, "left when no room");
        assert_eq!(sub_origin(Point::new(100.0, 600.0), 100.0, Size::new(220.0, 200.0), w).y, 536.0, "stays inside");
    }

    #[test]
    fn column_picker_lists_every_column_checked_when_shown() {
        use super::super::columns::{ALL, Col, Columns};
        let mut cols = Columns::default();
        cols.toggle(Col::Swap);
        let items = column_items(cols);
        let lines: Vec<_> = items.iter().filter(|it| matches!(it, Item::Act { .. })).collect();
        assert_eq!(lines.len(), ALL.len(), "every column is offered");
        let checked = |c: Col| items.iter().any(|it| matches!(it, Item::Act { act: Act::Column(x), checked: true, .. } if *x == c));
        assert!(checked(Col::Name) && checked(Col::Cpu) && checked(Col::Swap) && checked(Col::Pid));
        assert!(!checked(Col::Threads) && !checked(Col::Command));
        assert!(!enabled(&items, "Name"), "Name cannot be hidden");
        assert!(enabled(&items, "Swap") && enabled(&items, "CPU"));
        assert_eq!(line_height(&items), DENSE_H, "a long list gets dense lines");
        assert_eq!(line_height(&menu().items()), ITEM_H);
        assert!(height(&items, DENSE_H) <= 620.0 - 8.0, "fits the smallest window: {}", height(&items, DENSE_H));
    }
}
