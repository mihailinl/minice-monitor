//! The window: state, messages, and the three tabs.

mod activate;
mod bars;
mod card;
mod chart;
mod columns;
mod dialog;
mod fans;
mod freeze;
mod glyphs;
mod history;
mod menu;
mod overview;
mod parts;
mod processes;
mod services;
mod swap;

use crate::data::apps::{App, Key};
use crate::data::kill::{self, Target};
use crate::data::sampler::{self, BACKGROUND, DEMAND, Demand, Snapshot};
use crate::data::{Root, desktop::Index};
use crate::history::{History, Range};
use crate::lang::{tr, trf, trk};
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

/// How often the sampler reads the system; the charts glide one step per sample.
pub const SAMPLE_PERIOD: Duration = Duration::from_secs(1);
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
    Services,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Overview, Tab::Processes, Tab::History, Tab::Services];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => trk!("Overview"),
            Tab::Processes => trk!("Processes"),
            Tab::History => trk!("History"),
            Tab::Services => trk!("Services"),
        }
    }

    pub fn parse(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s))
    }

    fn demand(self) -> Demand {
        match self {
            Tab::Overview => Demand::Top,
            Tab::Processes => Demand::All,
            Tab::History | Tab::Services => Demand::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub by: columns::Col,
    /// Highest first.
    pub desc: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort { by: columns::Col::Cpu, desc: true }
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
    Sort(columns::Col),
    /// Right click on the table's titles: the column picker.
    ColumnMenu,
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
    /// A fresh list of user services, or why there is none.
    Services(Result<Vec<crate::data::services::Service>, String>),
    /// A service action finished: its error, if any, and the list after it.
    SvcDone(Option<String>, Result<Vec<crate::data::services::Service>, String>),
    SvcSearch(String),
    SvcSelect(String),
    SvcMenu(String),
    /// Stop confirmed in its dialog.
    SvcStop,
    /// The Memory & swap dialog.
    Swap(swap::SwapMsg),
    /// The Fans card's menu and Rename dialog.
    Fan(fans::FanMsg),
}

/// One sample's apps and process counts.
pub(crate) type AppList = (Arc<Vec<App>>, Option<crate::data::procs::Counts>);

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
    /// Where the glide stood when that sample arrived, one step back (`glide_at`): -0.03 when the last glide had 97 %
    /// to go, so the charts move on without a jump or a pause.
    glide_from: f32,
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
    swap: Option<swap::SwapDlg>,
    pub(crate) services: Vec<crate::data::services::Service>,
    /// Why the list is empty or the last action failed.
    pub(crate) svc_error: Option<String>,
    /// `svc_error` came from listing the services (the manager is unreachable): the next good list clears it.
    svc_error_from_list: bool,
    pub(crate) svc_search: String,
    pub(crate) svc_selected: Option<String>,
    svc_menu: Option<services::SvcMenu>,
    /// Stop asked for, waiting for its confirmation.
    svc_stop: Option<(crate::data::services::Service, Instant)>,
    /// The Processes table's shown columns (saved in the settings file).
    pub(crate) columns: columns::Columns,
    /// The column picker: where it opened, and when.
    col_menu: Option<(Point, Instant)>,
    /// Boot time (epoch seconds) and clock ticks per second, for start and CPU times.
    pub(crate) boot_secs: u64,
    pub(crate) clk: f64,
    /// Ctrl held: the Processes and Services lists pause.
    pub(crate) freeze: freeze::Freeze<AppList, Vec<crate::data::services::Service>>,
    /// Fan names, kinds, angles; the Fans menu and Rename dialog.
    pub(crate) fans: fans::Fans,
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
        let cols = crate::config::file()
            .and_then(|f| crate::config::load(&f, "columns"))
            .map(|v| columns::Columns::from_config(&v))
            .unwrap_or_default();
        sampler::WANT_SWAP.store(cols.is_on(columns::Col::Swap), Ordering::Relaxed);
        // SAFETY: sysconf has no preconditions.
        let clk = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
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
            glide_from: 0.0,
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
            swap: None,
            services: Vec::new(),
            svc_error: None,
            svc_error_from_list: false,
            svc_search: String::new(),
            svc_selected: None,
            svc_menu: None,
            svc_stop: None,
            columns: cols,
            col_menu: None,
            freeze: freeze::Freeze::default(),
            boot_secs: crate::data::details::boot_time(&Root::system()).unwrap_or(0),
            clk,
            fans: fans::Fans::load(),
            cursor: Point::ORIGIN,
            now,
        };
        (m, window::oldest().map(Msg::Id))
    }

    pub fn title(&self) -> String {
        tr("Monitor").into()
    }

    /// Whether charts glide, bars ease and fans turn. Only while the window is
    /// focused: the glide redraws the window on every frame of the screen (260
    /// a second on the owner's DP-1), which is fine while someone watches it
    /// and too much for a window in the background (then the charts step once
    /// a second). Reduced motion: never.
    pub(crate) fn moving(&self) -> bool {
        self.glass.active && !motion::reduced()
    }

    /// A tween's value now, or its target when nothing moves.
    pub(crate) fn eased(&self, tw: &Tween) -> f32 {
        if self.moving() { tw.value(self.now) } else { tw.target() }
    }

    /// How far the charts have glided towards the newest sample: 1 = there; just after a sample a little below 0
    /// when the glide before had not quite finished (`glide_at`).
    pub(crate) fn glide(&self) -> f32 {
        if !self.moving() {
            return 1.0;
        }
        glide_at(self.glide_from, self.now.saturating_duration_since(self.sample_at))
    }

    pub(crate) fn tokens(&self) -> &minice_glass::Tokens {
        &self.glass.tokens
    }

    fn set_tab(&mut self, tab: Tab) {
        if tab != self.tab {
            self.unfreeze();
            self.tab = tab;
            self.tab_at = Instant::now();
            self.now = self.tab_at;
            DEMAND.store(tab.demand().to_u8(), Ordering::Relaxed);
        }
    }

    fn on_sample(&mut self, s: Arc<Snapshot>) {
        let now = Instant::now();
        self.now = now;
        self.glide_from = if self.moving() { next_glide_from(self.glide()) } else { 0.0 };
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
        if let Some(apps) = &s.apps
            && let Some(list) = self.freeze.apps((apps.clone(), s.counts))
        {
            self.set_apps(list);
        }
        self.fans.observe(&s.fans);
        // a stopped pump is an alarm: one notification per stop (fans::Fans::newly_stopped)
        for f in self.fans.newly_stopped(&s.fans) {
            crate::data::notify::critical(
                trf("{name} stopped", &[("name", self.fans.name(f))]),
                tr("The liquid cooler's pump reads 0 RPM. The CPU will overheat without it: check the cooler.").into(),
            );
        }
        self.snap = Some(s);
    }

    fn set_apps(&mut self, (apps, counts): AppList) {
        self.apps = apps;
        self.counts = counts;
        self.prune();
    }

    /// Ends a Ctrl pause: the newest lists land in one step.
    fn unfreeze(&mut self) {
        let (apps, services) = self.freeze.release();
        if let Some(a) = apps {
            self.set_apps(a);
        }
        if let Some(list) = services {
            self.services = list;
        }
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

    /// Shows or hides a column, at once and for the next start. The picker
    /// stays open, so several can be changed in one go.
    fn toggle_column(&mut self, c: columns::Col) {
        if !self.columns.toggle(c) {
            return;
        }
        if !self.columns.is_on(self.sort.by) {
            self.sort = Sort::default();
            if !self.columns.is_on(self.sort.by) {
                self.sort = Sort { by: columns::Col::Name, desc: false };
            }
        }
        sampler::WANT_SWAP.store(self.columns.is_on(columns::Col::Swap), Ordering::Relaxed);
        if let Some(f) = crate::config::file() {
            let _ = crate::config::save(&f, "columns", &self.columns.to_config());
        }
    }

    fn menu_act(&mut self, a: menu::Act) -> Task<Msg> {
        if let menu::Act::Service(sa) = a {
            return self.service_act(sa);
        }
        if let menu::Act::Column(c) = a {
            self.toggle_column(c);
            return Task::none();
        }
        if let menu::Act::Fan(fa) = a {
            let all = self.snap.as_ref().map(|s| s.fans.clone()).unwrap_or_default();
            self.fans.act(fa, &all);
            return if self.fans.rename.is_some() { fans::Fans::focus_name() } else { Task::none() };
        }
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
            menu::Act::MemorySwap => {
                if let Some(app) = self.apps.iter().find(|a| &a.key == m.pick.key()) {
                    let (dlg, task) = swap::SwapDlg::open(app);
                    self.swap = Some(dlg);
                    return task;
                }
            }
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
            menu::Act::Service(_) | menu::Act::Column(_) | menu::Act::Fan(_) => {}
        }
        Task::none()
    }

    /// A menu or dialog is over the window.
    fn overlay_open(&self) -> bool {
        self.ending.is_some()
            || self.props.is_some()
            || self.swap.is_some()
            || self.menu.is_some()
            || self.svc_menu.is_some()
            || self.svc_stop.is_some()
            || self.col_menu.is_some()
            || self.fans.menu.is_some()
            || self.fans.rename.is_some()
    }

    fn service_act(&mut self, a: menu::SvcAct) -> Task<Msg> {
        use crate::data::services::Action;
        let Some(m) = self.svc_menu.take() else { return Task::none() };
        let s = m.service;
        let action = match a {
            menu::SvcAct::CopyName => return iced::clipboard::write(s.name),
            menu::SvcAct::ShowProcess => {
                self.search = s.main_pid.to_string();
                self.set_tab(Tab::Processes);
                return Task::none();
            }
            menu::SvcAct::Stop => {
                self.svc_stop = Some((s, Instant::now()));
                return Task::none();
            }
            menu::SvcAct::Start => Action::Start,
            menu::SvcAct::Restart => Action::Restart,
            menu::SvcAct::Enable => Action::Enable,
            menu::SvcAct::Disable => Action::Disable,
        };
        run_service_action(s.name, action)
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

    /// What moves now, and so how the window gets its frames: `None` when nothing moves (no frames at all).
    fn pace(&self) -> Option<Pace> {
        let now = Instant::now();
        let reduced = motion::reduced();
        let tab = now.saturating_duration_since(self.tab_at) < TAB_FADE && !reduced;
        let dialog = [
            self.ending.as_ref().map(|e| e.opened),
            self.props.as_ref().map(|p| p.opened),
            self.svc_stop.as_ref().map(|s| s.1),
            self.swap.as_ref().map(|s| s.opened),
            self.fans.rename.as_ref().map(|r| r.opened),
        ]
        .into_iter()
        .flatten()
        .any(|at| now.saturating_duration_since(at) < DIALOG_IN)
            && !reduced;
        let menu = [
            self.menu.as_ref().map(|m| m.opened),
            self.svc_menu.as_ref().map(|m| m.opened),
            self.col_menu.map(|m| m.1),
            self.fans.menu.as_ref().map(|m| m.2),
        ]
        .into_iter()
        .flatten()
        .any(|at| now.saturating_duration_since(at) < menu::MENU_IN)
            && !reduced;
        let glide = matches!(self.tab, Tab::Overview | Tab::History)
            && self.moving()
            && glide_at(self.glide_from, now.saturating_duration_since(self.sample_at)) < 1.0;
        let tweens = self.tab == Tab::Overview && self.moving() && now.saturating_duration_since(self.sample_at) < EASE;
        let fans = self.tab == Tab::Overview && self.moving() && self.snap.as_ref().is_some_and(|s| self.fans.animating(&s.fans));
        pace_of(Moving {
            transition: tab || dialog || menu,
            overview: self.tab == Tab::Overview && (glide || tweens || fans),
            history: (self.tab == Tab::History && glide).then_some(self.range),
        })
    }

    pub fn update(&mut self, m: Msg) -> Task<Msg> {
        // Every view draws at the time of its last update.
        self.now = Instant::now();
        let turning = self.tab == Tab::Overview && self.moving();
        if let Some(s) = &self.snap {
            self.fans.spin(&s.fans, self.now, turning);
        }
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
                    self.unfreeze();
                    self.glass.active = false;
                    BACKGROUND.store(true, Ordering::Relaxed);
                }
                Event::Mouse(iced::mouse::Event::CursorMoved { position }) => self.cursor = position,
                Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                    let can = self.glass.active && matches!(self.tab, Tab::Processes | Tab::Services);
                    let (apps, services) = self.freeze.ctrl(m.control(), can);
                    if let Some(a) = apps {
                        self.set_apps(a);
                    }
                    if let Some(list) = services {
                        self.services = list;
                    }
                }
                Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    use iced::keyboard::{Key, key::Named};
                    let calm = !self.overlay_open();
                    match key {
                        Key::Named(Named::Escape)
                            if self.menu.is_some() || self.svc_menu.is_some() || self.col_menu.is_some() || self.fans.menu.is_some() =>
                        {
                            self.menu = None;
                            self.svc_menu = None;
                            self.col_menu = None;
                            self.fans.menu = None;
                        }
                        Key::Named(Named::Escape) if self.fans.rename.is_some() => self.fans.rename = None,
                        Key::Named(Named::Escape) if self.svc_stop.is_some() => self.svc_stop = None,
                        Key::Named(Named::Escape) if self.ending.is_some() => self.ending = None,
                        Key::Named(Named::Escape) if self.props.is_some() => self.props = None,
                        Key::Named(Named::Escape) if self.swap.is_some() => self.swap = None,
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
                self.sort = if self.sort.by == c { Sort { by: c, desc: !self.sort.desc } } else { Sort { by: c, desc: !c.is_text() } };
            }
            Msg::ColumnMenu => {
                if !self.overlay_open() {
                    self.col_menu = Some((self.cursor, Instant::now()));
                }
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
                if !self.overlay_open() {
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
            Msg::CloseMenu => {
                self.menu = None;
                self.svc_menu = None;
                self.col_menu = None;
                self.fans.menu = None;
            }
            Msg::Fan(fans::FanMsg::Menu(target)) => {
                if !self.overlay_open() {
                    self.fans.menu = Some((target, self.cursor, Instant::now()));
                }
            }
            Msg::Fan(fm) => self.fans.update(fm),
            Msg::Services(r) => match r {
                Ok(list) => {
                    if let Some(list) = self.freeze.services(list) {
                        self.services = list;
                    }
                    if self.svc_error_from_list {
                        self.svc_error = None;
                        self.svc_error_from_list = false;
                    }
                }
                Err(e) => {
                    self.svc_error = Some(e);
                    self.svc_error_from_list = true;
                }
            },
            Msg::SvcDone(err, list) => {
                self.svc_error = err;
                self.svc_error_from_list = false;
                if let Ok(list) = list {
                    self.services = list;
                }
            }
            Msg::SvcSearch(s) => self.svc_search = s,
            Msg::SvcSelect(n) => self.svc_selected = Some(n),
            Msg::SvcMenu(name) => {
                if !self.overlay_open()
                    && let Some(s) = self.services.iter().find(|s| s.name == name)
                {
                    self.svc_selected = Some(name);
                    self.svc_menu = Some(services::SvcMenu { service: s.clone(), at: self.cursor, opened: Instant::now() });
                }
            }
            Msg::SvcStop => {
                if let Some((s, _)) = self.svc_stop.take() {
                    return run_service_action(s.name, crate::data::services::Action::Stop);
                }
            }
            Msg::ToggleEnv => {
                if let Some(p) = &mut self.props {
                    p.show_env = !p.show_env;
                }
            }
            Msg::CloseProps => self.props = None,
            Msg::Swap(sm) => {
                if let Some(d) = &mut self.swap {
                    let (open, task) = d.update(sm);
                    if !open {
                        self.swap = None;
                    }
                    return task;
                }
            }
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
            Msg::Cancel => {
                self.ending = None;
                self.svc_stop = None;
            }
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
            Tab::Services => controls.push(services::search(t, &self.svc_search)),
            Tab::Overview => {}
        }
        let header = titlebar::arrange(&g.plan, tile, left, right, controls);

        let body: Element<'_, Msg> = match self.tab {
            Tab::Overview => overview::view(self, self.size.width - 28.0),
            Tab::Processes => processes::view(self),
            Tab::History => history::view(self),
            Tab::Services => services::view(self),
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
        if let Some(d) = &self.swap {
            layers = layers.push(swap::view(t, d, self.now, corner));
        }
        if let Some(e) = &self.ending {
            layers = layers.push(dialog::end_task(t, e, self.now, corner));
        }
        if let Some((s, opened)) = &self.svc_stop {
            layers = layers.push(dialog::stop_service(t, s, *opened, self.now, corner));
        }
        if let Some(m) = &self.menu {
            layers = layers.push(menu::view(t, m, self.size, self.now));
        }
        if let Some(m) = &self.svc_menu {
            layers = layers.push(services::view_menu(t, m, self.size, self.now));
        }
        if let Some((at, opened)) = self.col_menu {
            layers = layers.push(menu::overlay(t, menu::column_items(self.columns), None, at, opened, self.size, self.now));
        }
        if let (Some(r), Some(s)) = (&self.fans.rename, &self.snap) {
            let label = s.fans.iter().find(|f| f.key == r.key).map(|f| f.label.to_string()).unwrap_or_default();
            layers = layers.push(fans::rename_dialog(t, r, &label, self.now, corner));
        }
        if let (Some((target, at, opened)), Some(s)) = (&self.fans.menu, &self.snap) {
            let fan = target.as_ref().and_then(|k| s.fans.iter().find(|f| &f.key == k));
            layers = layers.push(menu::overlay(t, self.fans.menu_items(fan, &s.fans), None, *at, *opened, self.size, self.now));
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
        match self.pace() {
            Some(Pace::Display) => subs.push(minice_glass::frames().map(|_| Msg::Frame)),
            Some(Pace::Every(ms)) => subs.push(minice_glass::timer(ms).map(|_| Msg::Frame)),
            None => {}
        }
        if matches!(self.ending.as_ref().map(|e| &e.phase), Some(Phase::Ending(_))) {
            subs.push(minice_glass::timer(250).map(Msg::Poll));
        }
        if self.tab == Tab::Services {
            subs.push(service_feed().map(Msg::Services));
        }
        Subscription::batch(subs)
    }
}

/// The user's services every 3 s (9 s in the background) while the tab is
/// shown; the thread ends when the tab is left.
fn service_feed() -> Subscription<Result<Vec<crate::data::services::Service>, String>> {
    type List = Result<Vec<crate::data::services::Service>, String>;
    Subscription::run(|| {
        iced::stream::channel(1, async |mut out: iced::futures::channel::mpsc::Sender<List>| {
            use iced::futures::{SinkExt, StreamExt};
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<List>();
            std::thread::spawn(move || {
                let mut manager = None;
                loop {
                    if manager.is_none() {
                        manager = crate::data::services::Manager::connect().ok();
                    }
                    let r = match &manager {
                        Some(m) => m.list().map_err(|e| {
                            manager = None;
                            trf("The user service manager stopped answering ({error})", &[("error", &e.to_string())])
                        }),
                        None => Err(tr("The user service manager (systemd --user) is not reachable").into()),
                    };
                    if tx.unbounded_send(r).is_err() {
                        return;
                    }
                    let wait = if BACKGROUND.load(Ordering::Relaxed) { 9 } else { 3 };
                    std::thread::sleep(Duration::from_secs(wait));
                }
            });
            while let Some(r) = rx.next().await {
                if out.send(r).await.is_err() {
                    return;
                }
            }
        })
    })
}

/// Runs blocking `work` (D-Bus, systemctl) on a thread of its own and
/// turns its result into a message.
pub(crate) fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, msg: fn(T) -> Msg) -> Task<Msg> {
    Task::future(async move {
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        rx.await.map(msg).unwrap_or(Msg::Frame)
    })
}

/// Does `action` to a user service off the UI thread, then lists again.
fn run_service_action(name: String, action: crate::data::services::Action) -> Task<Msg> {
    off_thread(
        move || {
            crate::data::services::Manager::connect().map_err(|e| e.to_string()).map(|m| {
                let err = m.act(&name, action).err().map(|e| trf(failed(action), &[("name", &name), ("error", &short_error(&e))]));
                (err, m.list().map_err(|e| e.to_string()))
            })
        },
        |r| match r {
            Ok((err, list)) => Msg::SvcDone(err, list),
            Err(e) => Msg::SvcDone(Some(e.clone()), Err(e)),
        },
    )
}

/// The message for an action that failed, `{name}` and `{error}` to fill.
fn failed(a: crate::data::services::Action) -> &'static str {
    use crate::data::services::Action;
    match a {
        Action::Start => trk!("Could not start {name}: {error}"),
        Action::Stop => trk!("Could not stop {name}: {error}"),
        Action::Restart => trk!("Could not restart {name}: {error}"),
        Action::Enable => trk!("Could not turn on {name} at login: {error}"),
        Action::Disable => trk!("Could not turn off {name} at login: {error}"),
    }
}

/// The readable part of a D-Bus error: its message, without the error name.
fn short_error(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(msg), _) => msg.clone(),
        other => other.to_string(),
    }
}

/// Window events the widgets left alone, plus Escape, modifier changes and
/// pointer moves even when a widget took them: Escape in the search field
/// still closes a menu or dialog, Ctrl pauses the lists from the search
/// field too, and a menu opens where the pointer is.
fn events(e: Event, status: iced::event::Status, _: window::Id) -> Option<Msg> {
    use iced::keyboard::{self, Key, key::Named};
    let always = matches!(
        &e,
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Escape), .. })
            | Event::Keyboard(keyboard::Event::ModifiersChanged(_))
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
/// How the window gets frames while something moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pace {
    /// Every frame of the screen the window is on (`minice_glass::frames`): 260 a second on a 260 Hz screen.
    Display,
    /// A timer: only for History's 5 and 30 minute charts, which move a few device pixels a second, so a step every
    /// this many ms is under a quarter of a pixel and no frame of the screen would show more.
    Every(u64),
}

/// What moves, for [`pace_of`].
#[derive(Debug, Clone, Copy, Default)]
struct Moving {
    /// A tab fading in, a dialog rising, a menu opening.
    transition: bool,
    /// Overview's charts gliding, its bars easing or its fans turning.
    overview: bool,
    /// History's charts gliding, at this range.
    history: Option<Range>,
}

/// The pace for what moves: the screen's own frames for anything a person watches move; History's slow ranges by a
/// timer; nothing at all when nothing moves.
fn pace_of(m: Moving) -> Option<Pace> {
    if m.transition || m.overview {
        return Some(Pace::Display);
    }
    match m.history? {
        Range::Min1 => Some(Pace::Display),
        Range::Min5 => Some(Pace::Every(60)),
        Range::Min30 => Some(Pace::Every(250)),
    }
}

/// How far the charts have glided `since` the newest sample, starting `from` (0, or a little below after a glide
/// that had not finished): one step per `SAMPLE_PERIOD` at an even speed, held at 1 if the next sample is late.
pub(crate) fn glide_at(from: f32, since: Duration) -> f32 {
    (from + since.as_secs_f32() / SAMPLE_PERIOD.as_secs_f32()).min(1.0)
}

/// Where the next glide starts when a sample arrives while the charts stand at `glide`: the part still to go, one
/// step back, so the line goes on from where it is (samples come a little early or late; a jump of a few percent
/// of a step each second reads as a stutter). More than half a step behind (samples bunched up): snap.
pub(crate) fn next_glide_from(glide: f32) -> f32 {
    (glide - 1.0).clamp(-0.5, 0.0)
}

fn samples() -> Subscription<Vec<Arc<Snapshot>>> {
    Subscription::run(|| {
        iced::stream::channel(2, async |mut out: iced::futures::channel::mpsc::Sender<Vec<Arc<Snapshot>>>| {
            use iced::futures::{SinkExt, StreamExt};
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<Vec<Arc<Snapshot>>>();
            std::thread::spawn(move || {
                let index = Arc::new(Index::load(&crate::data::desktop::application_dirs()));
                let s = sampler::Sampler::new(Root::system(), index, crate::data::net::state_file());
                let mut held: Vec<Arc<Snapshot>> = Vec::with_capacity(2);
                sampler::spawn(s, SAMPLE_PERIOD, &DEMAND, &BACKGROUND, move |snap| {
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
    // The renderer: wgpu where there is a GPU (the default `wgpu` feature; iced falls back to tiny-skia by itself,
    // ICED_BACKEND overrides), tiny-skia in a --no-default-features build. Both keep the window's alpha for the blur
    // (glass's patched iced_wgpu and softbuffer) and draw the glass alike (tools/renderer-bench.sh, HANDOFF.md).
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
        let ctrl = Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::CTRL));
        assert!(events(ctrl, Status::Captured, id).is_some(), "Ctrl pauses the lists even from the search field");
    }

    #[test]
    fn veil_follows_the_window_corners() {
        let r = veil_style(Color::BLACK, 20.0).border.radius;
        assert_eq!((r.bottom_left, r.bottom_right, r.top_left), (20.0, 20.0, 0.0));
        let r = veil_style(Color::BLACK, 0.0).border.radius;
        assert_eq!(r.bottom_left, 0.0, "maximized: square");
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn charts_glide_on_without_a_jump_or_a_pause() {
        let ms = Duration::from_millis;
        // a sample every 1.0 s on the dot: an even glide from 0 to 1
        assert_eq!(glide_at(0.0, ms(0)), 0.0);
        assert!((glide_at(0.0, ms(500)) - 0.5).abs() < 1e-6);
        assert_eq!(glide_at(0.0, ms(1300)), 1.0, "a late sample: held at the edge");
        // a sample 30 ms early: the glide had 3 % to go, and goes on from there instead of jumping to the end
        let at = glide_at(0.0, ms(970));
        let from = next_glide_from(at);
        assert!((from - -0.03).abs() < 1e-4);
        let before = at - 1.0; // the same position, counted one step on
        assert!((glide_at(from, ms(0)) - before).abs() < 1e-6, "no jump when the sample lands");
        let speed = |f: f32, a: u64, b: u64| (glide_at(f, ms(b)) - glide_at(f, ms(a))) / ((b - a) as f32 / 1000.0);
        assert!((speed(from, 0, 100) - speed(0.0, 0, 100)).abs() < 1e-3, "the same speed as before");
        assert_eq!(next_glide_from(1.0), 0.0, "a finished glide starts the next at 0");
        assert_eq!(next_glide_from(-0.9), -0.5, "samples bunched up: snap half way");
    }

    #[test]
    fn frames_only_while_something_moves() {
        assert_eq!(pace_of(Moving::default()), None, "nothing moves: no frames, no redraws");
        assert_eq!(pace_of(Moving { transition: true, ..Default::default() }), Some(Pace::Display));
        assert_eq!(pace_of(Moving { overview: true, ..Default::default() }), Some(Pace::Display), "charts and fans: every display frame");
        assert_eq!(pace_of(Moving { history: Some(Range::Min1), ..Default::default() }), Some(Pace::Display));
        assert_eq!(pace_of(Moving { history: Some(Range::Min5), ..Default::default() }), Some(Pace::Every(60)));
        assert_eq!(pace_of(Moving { history: Some(Range::Min30), ..Default::default() }), Some(Pace::Every(250)));
        assert_eq!(
            pace_of(Moving { history: Some(Range::Min30), transition: true, ..Default::default() }),
            Some(Pace::Display),
            "a menu opening over a slow chart"
        );
    }
}
