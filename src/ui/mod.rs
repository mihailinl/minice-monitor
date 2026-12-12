//! The window: state, messages, and the three tabs.

mod activate;
mod bars;
mod card;
mod chart;
mod dialog;
mod glyphs;
mod history;
mod menu;
mod overview;
mod parts;
mod processes;

use crate::data::apps::{App, Key};
use crate::data::kill::{self, Target};
use crate::data::sampler::{self, BACKGROUND, DEMAND, Demand, Snapshot};
use crate::data::{Root, desktop::Index};
use crate::history::{History, Range};
use iced::widget::{column, container, stack};
use iced::{Color, Element, Event, Length, Point, Size, Subscription, Task, window};
use minice_glass::motion::{self, Tween};
use minice_glass::{Glass, WinAction, frame, titlebar};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Wayland app id, the .desktop file's name and the single-instance bus name.
pub const APP_ID: &str = "org.minice.Monitor";

pub const GLIDE: Duration = Duration::from_millis(950);
pub const EASE: Duration = Duration::from_millis(600);
pub const TAB_FADE: Duration = Duration::from_millis(340);
pub const DIALOG_IN: Duration = Duration::from_millis(220);
/// How long End task waits before offering force quit.
pub const GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Overview,
    Processes,
    History,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Overview, Tab::Processes, Tab::History];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Processes => "Processes",
            Tab::History => "History",
        }
    }

    pub fn parse(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s))
    }

    fn demand(self) -> Demand {
        match self {
            Tab::Overview => Demand::Top,
            Tab::Processes => Demand::All,
            Tab::History => Demand::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Cpu,
    Memory,
    Gpu,
    Disk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub by: Column,
    /// Highest first.
    pub desc: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort { by: Column::Cpu, desc: true }
    }
}

/// What a row of the process table points at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pick {
    App(Key),
    Proc(Key, Target),
}

impl Pick {
    pub fn key(&self) -> &Key {
        match self {
            Pick::App(k) | Pick::Proc(k, _) => k,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Confirm,
    /// TERM sent; waiting to see whether everything ended.
    Ending(Instant),
    /// Still running after the grace time: offer force quit.
    Stuck,
}

#[derive(Debug, Clone)]
pub struct Ending {
    pub name: String,
    pub icon: Option<Arc<std::path::Path>>,
    pub targets: Vec<Target>,
    pub phase: Phase,
    pub opened: Instant,
    /// Force quit straight away (from the menu), not End task first.
    pub force: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Id(Option<window::Id>),
    Fx(Option<Arc<minice_glass::window_fx::WindowFx>>),
    System(Box<minice_glass::System>),
    Win(WinAction),
    Drag,
    ToggleMax,
    Menu,
    Resize(window::Direction),
    Maximized(bool),
    Event(Event),
    /// One snapshot, or two while the window is in the background.
    Sample(Vec<Arc<Snapshot>>),
    Frame,
    Tab(Tab),
    Range(Range),
    Sort(Column),
    Search(String),
    Select(Pick),
    Toggle(Key),
    ToggleProc(Target),
    EndTask,
    Confirm,
    ForceQuit,
    Cancel,
    Poll(Instant),
    /// A later launch asked this window to show itself (and a tab).
    Show(crate::single::Show),
    /// Right click on a row: select it and open its menu at the pointer.
    RowMenu(Pick),
    MenuAct(menu::Act),
    /// The pointer rests on a line of the menu: open this submenu (or none).
    SubMenu(Option<menu::Sub>),
    CloseMenu,
    ToggleEnv,
    CloseProps,
}

pub struct Monitor {
    glass: Glass,
    id: Option<window::Id>,
    size: Size,
    tab: Tab,
    tab_at: Instant,
    pub(crate) snap: Option<Arc<Snapshot>>,
    pub(crate) apps: Arc<Vec<App>>,
    pub(crate) counts: Option<crate::data::procs::Counts>,
    pub(crate) hist: History,
    /// When the newest sample arrived (the charts glide from here).
    sample_at: Instant,
    pub(crate) threads: Vec<Tween>,
    pub(crate) mem_apps: Tween,
    pub(crate) mem_cache: Tween,
    pub(crate) vram: Tween,
    pub(crate) range: Range,
    pub(crate) sort: Sort,
    pub(crate) search: String,
    pub(crate) selected: Option<Pick>,
    pub(crate) expanded: HashSet<Key>,
    pub(crate) collapsed: HashSet<Target>,
    pub(crate) ending: Option<Ending>,
    menu: Option<menu::RowMenu>,
    props: Option<dialog::Props>,
    /// The pointer in window coordinates (where a menu opens).
    cursor: Point,
    now: Instant,
}

impl Monitor {
    pub fn boot(tab: Tab) -> (Monitor, Task<Msg>) {
        let now = Instant::now();
        DEMAND.store(tab.demand().to_u8(), Ordering::Relaxed);
        let mut glass = Glass::new();
        glass.resized(Size::new(1180.0, 740.0));
        let m = Monitor {
            glass,
            id: None,
            size: Size::new(1180.0, 740.0),
            tab,
            tab_at: now - TAB_FADE,
            snap: None,
            apps: Arc::new(Vec::new()),
            counts: None,
            hist: History::default(),
            sample_at: now,
            threads: Vec::new(),
            mem_apps: Tween::new(0.0, EASE),
            mem_cache: Tween::new(0.0, EASE),
            vram: Tween::new(0.0, EASE),
            range: Range::default(),
            sort: Sort::default(),
            search: String::new(),
            selected: None,
            expanded: HashSet::new(),
            collapsed: HashSet::new(),
            ending: None,
            menu: None,
            props: None,
            cursor: Point::ORIGIN,
            now,
        };
        (m, window::oldest().map(Msg::Id))
    }

    pub fn title(&self) -> String {
        "Monitor".into()
    }

    /// Whether charts glide and bars ease. Only while the window is focused:
    /// a software-rendered glide repaints the charts 30 times a second, which
    /// is fine while someone watches it and too much for a window in the
    /// background (then the charts step once a second). Reduced motion: never.
    pub(crate) fn moving(&self) -> bool {
        self.glass.active && !motion::reduced()
    }

    /// A tween's value now, or its target when nothing moves.
    pub(crate) fn eased(&self, tw: &Tween) -> f32 {
        if self.moving() { tw.value(self.now) } else { tw.target() }
    }

    /// 0..1: how far the charts have glided towards the newest sample.
    pub(crate) fn glide(&self) -> f32 {
        if !self.moving() {
            return 1.0;
        }
        (self.now.saturating_duration_since(self.sample_at).as_secs_f32() / GLIDE.as_secs_f32()).clamp(0.0, 1.0)
    }

    pub(crate) fn tokens(&self) -> &minice_glass::Tokens {
        &self.glass.tokens
    }

    fn set_tab(&mut self, tab: Tab) {
        if tab != self.tab {
            self.tab = tab;
            self.tab_at = Instant::now();
            self.now = self.tab_at;
            DEMAND.store(tab.demand().to_u8(), Ordering::Relaxed);
        }
    }

    fn on_sample(&mut self, s: Arc<Snapshot>) {
        let now = Instant::now();
        self.now = now;
        self.sample_at = now;
        self.hist.push(&s);
        if self.threads.len() != s.cpu.threads.len() {
            self.threads = s.cpu.threads.iter().map(|v| Tween::new(*v, EASE)).collect();
        } else {
            for (t, v) in self.threads.iter_mut().zip(&s.cpu.threads) {
                t.set(*v, now);
            }
        }
        let total = s.mem.total.max(1) as f32;
        self.mem_apps.set(s.mem.apps as f32 / total, now);
        self.mem_cache.set(s.mem.cache as f32 / total, now);
        if let Some(g) = &s.gpu {
            let r = &g.reading;
            if let (Some(u), Some(t)) = (r.vram_used, r.vram_total) {
                self.vram.set(u as f32 / t.max(1) as f32, now);
            }
        }
        if let Some(apps) = &s.apps {
            self.apps = apps.clone();
            self.counts = s.counts;
            self.prune();
        }
        self.snap = Some(s);
    }

    /// Forget selection and tree state for apps and processes that are gone.
    fn prune(&mut self) {
        let keys: HashSet<&Key> = self.apps.iter().map(|a| &a.key).collect();
        self.expanded.retain(|k| keys.contains(k));
        if let Some(sel) = &self.selected {
            let alive = match sel {
                Pick::App(k) => keys.contains(k),
                Pick::Proc(k, t) => {
                    self.apps.iter().find(|a| &a.key == k).is_some_and(|a| a.procs.iter().any(|p| p.pid == t.pid && p.start == t.start))
                }
            };
            if !alive {
                self.selected = None;
            }
        }
        if self.collapsed.len() > 4096 {
            self.collapsed.clear();
        }
    }

    /// What End task would end for the current selection: (name, icon, targets).
    pub(crate) fn end_targets(&self) -> Option<(String, Option<Arc<std::path::Path>>, Vec<Target>)> {
        self.targets_for(self.selected.as_ref()?)
    }

    /// What ending `pick` would end, of ours: the app's processes, or the
    /// process and everything below it. `None` when there is nothing of ours.
    pub(crate) fn targets_for(&self, pick: &Pick) -> Option<(String, Option<Arc<std::path::Path>>, Vec<Target>)> {
        let app = self.apps.iter().find(|a| &a.key == pick.key())?;
        let me = kill::my_uid();
        let out = match pick {
            Pick::App(_) => Some((app.name.clone(), app.icon_path.clone(), kill::own_targets(&app.procs, me))),
            Pick::Proc(_, t) => {
                let set = subtree(app, *t);
                let p = app.procs.iter().find(|p| p.pid == t.pid)?;
                let set = kill::own_targets(app.procs.iter().filter(|p| set.contains(&Target { pid: p.pid, start: p.start })), me);
                Some((crate::data::apps::process_label(p, app), app.icon_path.clone(), set))
            }
        };
        out.filter(|(_, _, targets)| !targets.is_empty())
    }

    /// Ask to end (or force quit) `pick`.
    fn ask_end(&mut self, pick: &Pick, force: bool) {
        if let Some((name, icon, targets)) = self.targets_for(pick) {
            self.menu = None;
            self.ending = Some(Ending { name, icon, targets, phase: Phase::Confirm, opened: Instant::now(), force });
        }
    }

    fn menu_act(&mut self, a: menu::Act) -> Task<Msg> {
        let Some(m) = self.menu.clone() else { return Task::none() };
        let root = Root::system();
        if let menu::Act::Open(sub) = a {
            if let Some(menu) = &mut self.menu {
                menu.sub = Some(sub);
            }
            return Task::none();
        }
        self.menu = None;
        match a {
            menu::Act::Open(_) => {}
            menu::Act::Reveal => {
                if let Some(exe) = m.exe {
                    std::thread::spawn(move || crate::data::reveal::show(&exe));
                }
            }
            menu::Act::Properties => self.open_props(&m.pick),
            menu::Act::Suspend => {
                kill::signal(&root, &m.targets, libc::SIGSTOP);
            }
            menu::Act::Resume => {
                kill::signal(&root, &m.targets, libc::SIGCONT);
            }
            menu::Act::Priority(n) => {
                crate::data::priority::set(&root, &m.targets, n);
            }
            menu::Act::CopyName => return iced::clipboard::write(m.name),
            menu::Act::CopyPid => return iced::clipboard::write(m.lead.pid.to_string()),
            menu::Act::CopyCommand => return iced::clipboard::write(m.cmdline),
            menu::Act::EndTask => self.ask_end(&m.pick, false),
            menu::Act::ForceQuit => self.ask_end(&m.pick, true),
        }
        Task::none()
    }

    /// Opens Properties for `pick`: the app's leader, or the row's process.
    fn open_props(&mut self, pick: &Pick) {
        let Some(app) = self.apps.iter().find(|a| &a.key == pick.key()) else { return };
        let (target, name, group) = match pick {
            Pick::App(_) => {
                let Some(p) = app.procs.iter().find(|p| p.pid == app.leader) else { return };
                let group = (app.procs.len() > 1).then_some((app.procs.len(), app.mem));
                (Target { pid: p.pid, start: p.start }, app.name.clone(), group)
            }
            Pick::Proc(_, t) => {
                let Some(p) = app.procs.iter().find(|p| p.pid == t.pid) else { return };
                (*t, crate::data::apps::process_label(p, app), None)
            }
        };
        // SAFETY: sysconf has no preconditions.
        let clk = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        if let Some(details) = crate::data::details::read(&Root::system(), target, clk) {
            self.props = Some(dialog::Props { name, icon: app.icon_path.clone(), details, group, show_env: false, opened: Instant::now() });
        }
    }

    fn animating(&self) -> bool {
        let now = Instant::now();
        let reduced = motion::reduced();
        let tab = now.saturating_duration_since(self.tab_at) < TAB_FADE && !reduced;
        let dialog = [self.ending.as_ref().map(|e| e.opened), self.props.as_ref().map(|p| p.opened)]
            .into_iter()
            .flatten()
            .any(|at| now.saturating_duration_since(at) < DIALOG_IN)
            && !reduced;
        let menu = self.menu.as_ref().is_some_and(|m| now.saturating_duration_since(m.opened) < menu::MENU_IN) && !reduced;
        let glide = self.tab != Tab::Processes && self.moving() && now.saturating_duration_since(self.sample_at) < GLIDE;
        let tweens = self.tab == Tab::Overview && self.moving() && now.saturating_duration_since(self.sample_at) < EASE;
        tab || dialog || menu || glide || tweens
    }

    /// Frame interval: 60 fps for the short transitions; for glides about one
    /// device pixel of movement per frame (Overview's charts move ~16 px/s at
    /// 125 %: 12.5 fps), which keeps the software renderer's repaints down;
    /// History's 5 and 30 minute charts move a few pixels a second: 8 and 4 fps.
    fn frame_ms(&self) -> u64 {
        let now = Instant::now();
        if now.saturating_duration_since(self.tab_at) < TAB_FADE || self.ending.is_some() || self.props.is_some() || self.menu.is_some() {
            return 16;
        }
        match (self.tab, self.range) {
            (Tab::History, Range::Min5) => 120,
            (Tab::History, Range::Min30) => 250,
            _ => 80,
        }
    }

    pub fn update(&mut self, m: Msg) -> Task<Msg> {
        // Every view draws at the time of its last update.
        self.now = Instant::now();
        let Some(id) = self.id else {
            match m {
                Msg::Id(Some(id)) => {
                    self.id = Some(id);
                    return minice_glass::attach(id, Msg::Fx);
                }
                Msg::Sample(batch) => batch.into_iter().for_each(|s| self.on_sample(s)),
                Msg::System(s) => self.set_system(*s),
                // The first configure comes before the window id: keep the size,
                // or the blur region would stay empty until the next resize.
                Msg::Event(Event::Window(window::Event::Resized(s))) => {
                    self.size = s;
                    self.glass.resized(s);
                }
                _ => {}
            }
            return Task::none();
        };
        match m {
            Msg::Id(_) => {}
            Msg::Fx(fx) => self.glass.attach(fx),
            Msg::System(s) => self.set_system(*s),
            Msg::Win(a) => return minice_glass::window_action(id, a),
            Msg::Drag => return window::drag(id),
            Msg::ToggleMax => return window::toggle_maximize(id),
            Msg::Menu => return window::show_system_menu(id),
            Msg::Resize(d) => return window::drag_resize(id, d),
            Msg::Maximized(m) => self.glass.set_maximized(m),
            Msg::Event(e) => match e {
                Event::Window(window::Event::Resized(s)) => {
                    self.size = s;
                    self.glass.resized(s);
                    return window::is_maximized(id).map(Msg::Maximized);
                }
                Event::Window(window::Event::Focused) => {
                    self.glass.active = true;
                    BACKGROUND.store(false, Ordering::Relaxed);
                }
                Event::Window(window::Event::Unfocused) => {
                    self.glass.active = false;
                    BACKGROUND.store(true, Ordering::Relaxed);
                }
                Event::Mouse(iced::mouse::Event::CursorMoved { position }) => self.cursor = position,
                Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    use iced::keyboard::{Key, key::Named};
                    let calm = self.ending.is_none() && self.props.is_none() && self.menu.is_none();
                    match key {
                        Key::Named(Named::Escape) if self.menu.is_some() => self.menu = None,
                        Key::Named(Named::Escape) if self.ending.is_some() => self.ending = None,
                        Key::Named(Named::Escape) if self.props.is_some() => self.props = None,
                        Key::Named(Named::Delete) if self.tab == Tab::Processes && calm => {
                            return self.update(Msg::EndTask);
                        }
                        Key::Named(Named::Enter) if modifiers.alt() && self.tab == Tab::Processes && calm => {
                            if let Some(p) = self.selected.clone() {
                                self.open_props(&p);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            Msg::Sample(batch) => batch.into_iter().for_each(|s| self.on_sample(s)),
            Msg::Frame => {}
            Msg::Tab(t) => self.set_tab(t),
            Msg::Range(r) => {
                self.range = r;
                self.now = Instant::now();
            }
            Msg::Sort(c) => {
                self.sort = if self.sort.by == c { Sort { by: c, desc: !self.sort.desc } } else { Sort { by: c, desc: c != Column::Name } };
            }
            Msg::Search(s) => self.search = s,
            Msg::Select(p) => self.selected = Some(p),
            Msg::Toggle(k) => {
                if !self.expanded.remove(&k) {
                    self.expanded.insert(k);
                }
            }
            Msg::ToggleProc(t) => {
                if !self.collapsed.remove(&t) {
                    self.collapsed.insert(t);
                }
            }
            Msg::EndTask => {
                if let Some(p) = self.selected.clone() {
                    self.ask_end(&p, false);
                }
            }
            Msg::RowMenu(pick) => {
                if self.ending.is_none() && self.props.is_none() {
                    if self.tab == Tab::Processes {
                        self.selected = Some(pick.clone());
                    }
                    self.menu = menu::RowMenu::open(self, pick, self.cursor);
                }
            }
            Msg::MenuAct(a) => return self.menu_act(a),
            Msg::SubMenu(sub) => {
                if let Some(m) = &mut self.menu {
                    m.sub = sub;
                }
            }
            Msg::CloseMenu => self.menu = None,
            Msg::ToggleEnv => {
                if let Some(p) = &mut self.props {
                    p.show_env = !p.show_env;
                }
            }
            Msg::CloseProps => self.props = None,
            Msg::Confirm => {
                if let Some(e) = &mut self.ending {
                    kill::signal(&Root::system(), &e.targets, libc::SIGTERM);
                    e.phase = Phase::Ending(Instant::now());
                }
            }
            Msg::ForceQuit => {
                if let Some(e) = &mut self.ending {
                    kill::signal(&Root::system(), &e.targets, libc::SIGKILL);
                    e.phase = Phase::Ending(Instant::now() - GRACE + Duration::from_millis(800));
                }
            }
            Msg::Cancel => self.ending = None,
            Msg::Show(req) => {
                if let Some(tab) = Tab::parse(&req.tab) {
                    self.set_tab(tab);
                }
                // A launcher's token raises the window the Wayland way; without
                // one, KWin's scripting does (elsewhere a token of our own).
                let token = req.token;
                return window::run(id, move |w| {
                    if !token.is_empty() || !activate::kwin_raise() {
                        activate::activate(w, &token);
                    }
                })
                .discard();
            }
            Msg::Poll(now) => {
                if let Some(e) = &mut self.ending
                    && let Phase::Ending(since) = e.phase
                {
                    let alive = kill::alive(&Root::system(), &e.targets);
                    if alive.is_empty() {
                        self.ending = None;
                        self.selected = None;
                    } else if now.saturating_duration_since(since) >= GRACE {
                        e.targets = alive;
                        e.phase = Phase::Stuck;
                    }
                }
            }
        }
        Task::none()
    }

    fn set_system(&mut self, s: minice_glass::System) {
        self.glass.set_system(s);
        motion::set_reduced(self.glass.system.reduced_motion());
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let t = &self.glass.tokens;
        let g = &self.glass;
        let tile = titlebar::app_tile(t, "silver", glyphs::CPU).into();
        let left = titlebar::window_buttons(&g.plan.left, g.style, t, g.active, Msg::Win).into();
        let right = titlebar::window_buttons(&g.plan.right, g.style, t, g.active, Msg::Win).into();
        let mut controls: Vec<Element<'_, Msg>> = vec![parts::tabs(t, self.tab), iced::widget::Space::new().width(Length::Fill).into()];
        match self.tab {
            Tab::Processes => {
                controls.push(processes::search(t, &self.search));
                controls.push(processes::end_button(t, self.end_targets().is_some()));
            }
            Tab::History => controls.push(history::ranges(t, self.range)),
            Tab::Overview => {}
        }
        let header = titlebar::arrange(&g.plan, tile, left, right, controls);

        let body: Element<'_, Msg> = match self.tab {
            Tab::Overview => overview::view(self, self.size.width - 28.0),
            Tab::Processes => processes::view(self),
            Tab::History => history::view(self),
        };
        // Tabs cross-fade 340 ms from 8 px lower: the new view slides up while
        // a veil of the window colour over it clears.
        let p = motion::progress(self.tab_at, TAB_FADE, self.now);
        let shift = (1.0 - p) * 8.0;
        let body = container(body).padding(iced::Padding { top: shift, right: 14.0, bottom: 14.0 - shift.min(14.0), left: 14.0 });
        let corner = g.frame_look().radius;
        let body: Element<'_, Msg> = if p < 1.0 {
            let veil = Color { a: (1.0 - p) * 0.9, ..t.bg };
            stack![
                body,
                container(iced::widget::Space::new()).width(Length::Fill).height(Length::Fill).style(move |_| veil_style(veil, corner))
            ]
            .into()
        } else {
            body.into()
        };
        let content = column![frame::drag_region(header, Msg::Drag, Msg::ToggleMax, Some(Msg::Menu)), body];
        let mut layers = stack![content];
        if let Some(p) = &self.props {
            layers = layers.push(dialog::properties(t, p, self.now, corner));
        }
        if let Some(e) = &self.ending {
            layers = layers.push(dialog::end_task(t, e, self.now, corner));
        }
        if let Some(m) = &self.menu {
            layers = layers.push(menu::view(t, m, self.size, self.now));
        }
        frame::glass_frame(layers, g.frame_look(), Msg::Resize).into()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            minice_glass::system::subscription().map(|s| Msg::System(Box::new(s))),
            iced::event::listen_with(events),
            samples().map(Msg::Sample),
            show_requests().map(Msg::Show),
        ];
        if self.animating() {
            subs.push(minice_glass::frame_tick(self.frame_ms()).map(|_| Msg::Frame));
        }
        if matches!(self.ending.as_ref().map(|e| &e.phase), Some(Phase::Ending(_))) {
            subs.push(minice_glass::frame_tick(250).map(Msg::Poll));
        }
        Subscription::batch(subs)
    }
}

/// Window events the widgets left alone, plus Escape and pointer moves even
/// when a widget took them: Escape in the search field still closes a menu
/// or dialog, and a menu opens where the pointer is.
fn events(e: Event, status: iced::event::Status, _: window::Id) -> Option<Msg> {
    use iced::keyboard::{self, Key, key::Named};
    let always = matches!(
        &e,
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Escape), .. })
            | Event::Mouse(iced::mouse::Event::CursorMoved { .. })
    );
    (always || status == iced::event::Status::Ignored).then_some(Msg::Event(e))
}

/// The process `t` and everything below it in the app's tree.
pub(crate) fn subtree(app: &App, t: Target) -> Vec<Target> {
    let mut set = vec![t];
    let mut i = 0;
    while i < set.len() {
        let parent = set[i].pid;
        for p in &app.procs {
            let c = Target { pid: p.pid, start: p.start };
            if p.ppid == parent && !set.contains(&c) {
                set.push(c);
            }
        }
        i += 1;
    }
    set
}

/// The tab-change veil over the body. The window clips nothing to its rounded
/// shape, so the veil rounds its bottom corners like the window (square when
/// maximized), or they would flash square during the fade.
fn veil_style(c: Color, window_radius: f32) -> container::Style {
    container::Style {
        background: Some(c.into()),
        border: iced::Border { radius: iced::border::bottom(window_radius), ..Default::default() },
        ..Default::default()
    }
}

/// Snapshots from the sampler thread: one per second, or two every two
/// seconds while the window is in the background (one repaint instead of
/// two; the history still gets every second).
fn samples() -> Subscription<Vec<Arc<Snapshot>>> {
    Subscription::run(|| {
        iced::stream::channel(2, async |mut out: iced::futures::channel::mpsc::Sender<Vec<Arc<Snapshot>>>| {
            use iced::futures::{SinkExt, StreamExt};
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<Vec<Arc<Snapshot>>>();
            std::thread::spawn(move || {
                let index = Arc::new(Index::load(&crate::data::desktop::application_dirs()));
                let s = sampler::Sampler::new(Root::system(), index, crate::data::net::state_file());
                let mut held: Vec<Arc<Snapshot>> = Vec::with_capacity(2);
                sampler::spawn(s, Duration::from_secs(1), &DEMAND, &BACKGROUND, move |snap| {
                    held.push(Arc::new(snap));
                    if BACKGROUND.load(Ordering::Relaxed) && held.len() < 2 {
                        return true;
                    }
                    tx.unbounded_send(std::mem::take(&mut held)).is_ok()
                });
            });
            while let Some(s) = rx.next().await {
                if out.send(s).await.is_err() {
                    return;
                }
            }
        })
    })
}

static SHOW: std::sync::Mutex<Option<std::sync::mpsc::Receiver<crate::single::Show>>> = std::sync::Mutex::new(None);

/// Where requests from later launches arrive (see `single`).
pub fn set_show_requests(rx: std::sync::mpsc::Receiver<crate::single::Show>) {
    *SHOW.lock().unwrap() = Some(rx);
}

fn show_requests() -> Subscription<crate::single::Show> {
    Subscription::run(|| {
        iced::stream::channel(2, async |mut out: iced::futures::channel::mpsc::Sender<crate::single::Show>| {
            use iced::futures::{SinkExt, StreamExt};
            let Some(rx) = SHOW.lock().unwrap().take() else { return };
            let (tx, mut arx) = iced::futures::channel::mpsc::unbounded();
            std::thread::spawn(move || {
                while let Ok(s) = rx.recv() {
                    if tx.unbounded_send(s).is_err() {
                        return;
                    }
                }
            });
            while let Some(s) = arx.next().await {
                if out.send(s).await.is_err() {
                    return;
                }
            }
        })
    })
}

pub fn run(tab: Tab) -> iced::Result {
    if std::env::var_os("ICED_BACKEND").is_none() {
        // SAFETY: first thing the UI does, before iced starts any threads.
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
    }
    // KDE's Rounded Corners effect would stroke a black outline over the glass rim.
    minice_glass::kwin_effects::keep_own_frame(APP_ID);
    let app = iced::application(move || Monitor::boot(tab), Monitor::update, Monitor::view)
        .title(Monitor::title)
        .subscription(Monitor::subscription)
        .style(|m: &Monitor, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: m.glass.tokens.ink })
        .default_font(minice_glass::fonts::SANS)
        .window(window::Settings {
            size: Size::new(1180.0, 740.0),
            min_size: Some(Size::new(960.0, 620.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.into(), ..Default::default() },
            ..Default::default()
        });
    minice_glass::fonts::load(app).run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_reaches_the_window_even_from_the_search_field() {
        use iced::event::Status;
        use iced::keyboard::{self, Key, Location, Modifiers, key};
        let press = |k: Key| {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: k.clone(),
                modified_key: k,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat: false,
            })
        };
        let id = window::Id::unique();
        assert!(events(press(Key::Named(key::Named::Escape)), Status::Captured, id).is_some());
        assert!(events(press(Key::Named(key::Named::Delete)), Status::Captured, id).is_none(), "Delete edits the search text");
        assert!(events(press(Key::Named(key::Named::Delete)), Status::Ignored, id).is_some());
    }

    #[test]
    fn veil_follows_the_window_corners() {
        let r = veil_style(Color::BLACK, 20.0).border.radius;
        assert_eq!((r.bottom_left, r.bottom_right, r.top_left), (20.0, 20.0, 0.0));
        let r = veil_style(Color::BLACK, 0.0).border.radius;
        assert_eq!(r.bottom_left, 0.0, "maximized: square");
    }
}
