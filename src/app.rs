//! The main window: navigation, background jobs, statistics, rules, menu bar and screenshots.

use crate::fsutil::{self, now_secs};
use crate::monitor::{Monitor, RuleInput, Snapshot};
use crate::scan::{self, CleanOutput, Item, ScanOutput, ScanParams, Shared};
use crate::state::{NoticeKind, Persisted, ThemeMode};
use crate::stats::Cat;
use crate::theme::{self, *};
use crate::tools::{Module, ToolId};
use crate::weather::{self, SharedWeather, WeatherState};
use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    SmartCare,
    Activity,
    Tools,
    Notifications,
    Settings,
    Module(Module),
    Tool(ToolId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Scanning,
    Results,
    Cleaning,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Size,
    Name,
    Age,
}

pub struct ToolView {
    pub phase: Phase,
    pub job: Option<Shared>,
    pub out: Option<ScanOutput>,
    pub clean: Option<CleanOutput>,
    pub group: usize,
    pub filter: String,
    pub sort: Sort,
    pub pending_cats: Vec<(Cat, u64, u64)>,
    pub pending_bytes: u64,
    pub pending_items: u64,
}

impl ToolView {
    pub fn new() -> Self {
        ToolView { phase: Phase::Idle, job: None, out: None, clean: None, group: 0, filter: String::new(), sort: Sort::Size, pending_cats: vec![], pending_bytes: 0, pending_items: 0 }
    }
    pub fn progress(&self) -> (f32, String) {
        self.job.as_ref().and_then(|j| j.lock().ok().map(|g| (g.frac, g.status.clone()))).unwrap_or((0.0, String::new()))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MonTab {
    Overview,
    Cpu,
    Gpu,
    Memory,
    Disks,
    Network,
    Sensors,
    Battery,
    Weather,
    Astronomy,
    Time,
    Rules,
    MenuBar,
}

impl MonTab {
    /// The tabs this system has something to show for.
    pub fn available() -> impl Iterator<Item = MonTab> {
        MonTab::ALL.into_iter().filter(|t| *t != MonTab::MenuBar || crate::platform::os().has_bar())
    }
    pub const ALL: [MonTab; 13] = [
        MonTab::Overview,
        MonTab::Cpu,
        MonTab::Gpu,
        MonTab::Memory,
        MonTab::Disks,
        MonTab::Network,
        MonTab::Sensors,
        MonTab::Battery,
        MonTab::Weather,
        MonTab::Astronomy,
        MonTab::Time,
        MonTab::Rules,
        MonTab::MenuBar,
    ];
    pub fn name(self) -> &'static str {
        match self {
            MonTab::Overview => "Overview",
            MonTab::Cpu => "CPU",
            MonTab::Gpu => "GPU",
            MonTab::Memory => "Memory",
            MonTab::Disks => "Disks",
            MonTab::Network => "Network",
            MonTab::Sensors => "Sensors",
            MonTab::Battery => "Battery",
            MonTab::Weather => "Weather",
            MonTab::Astronomy => "Stargazing",
            MonTab::Time => "Date & Time",
            MonTab::Rules => "Rules",
            MonTab::MenuBar => crate::platform::os().bar_title(),
        }
    }
}

pub struct ScreenClean {
    pub start: Instant,
    pub held: Option<Instant>,
}

pub const SCREEN_CLEAN_SECS: f32 = 120.0;
pub const SCREEN_EXIT_HOLD: f32 = 0.5;

pub struct LensState {
    pub root: PathBuf,
    pub job: Option<crate::spacelens::SharedLens>,
    pub tree: Option<crate::spacelens::Node>,
    pub at: PathBuf,
    pub selected: Vec<PathBuf>,
    pub sub_job: Option<(PathBuf, crate::spacelens::SharedLens)>,
    pub hover: Option<PathBuf>,
    pub removing: Option<Shared>,
}

pub struct ShotState {
    pub path: PathBuf,
    pub requested: bool,
    pub delay: f32,
}

const ICON_256_PNG: &[u8] = include_bytes!("../assets/icon_256.png");
const ICON_128_PNG: &[u8] = include_bytes!("../assets/icon_128.png");

/// Decodes the embedded NeatCraft icon for the window/taskbar icon.
pub fn window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_256_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

/// Sets the macOS Dock and App Switcher icon to the embedded NeatCraft icon.
#[cfg(target_os = "macos")]
fn set_macos_dock_icon() {
    use objc2::AnyThread;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{MainThreadMarker, NSData};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let data = NSData::with_bytes(ICON_256_PNG);
    if let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) {
        let app = NSApplication::sharedApplication(mtm);
        unsafe { app.setApplicationIconImage(Some(&img)) };
    }
}

fn load_app_icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(ICON_128_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture("neatcraft_app_icon", ci, egui::TextureOptions::LINEAR))
}

pub struct App {
    pub p: Persisted,
    pub app_icon: Option<egui::TextureHandle>,
    pub tray_preview_tex: Option<egui::TextureHandle>,
    pub applied_dark: bool,
    pub applied_zoom: f32,
    pub page: Page,
    pub views: HashMap<ToolId, ToolView>,
    pub smart_tools: Vec<ToolId>,
    pub smart_phase: Phase,
    pub smart_run: (u64, u64, f64),
    pub monitor: Monitor,
    pub snap: Snapshot,
    pub weather: SharedWeather,
    pub tray: Option<crate::tray::Tray>,
    pub screen: Option<ScreenClean>,
    pub lens: LensState,
    pub shot: Option<ShotState>,
    pub frame: u64,
    pub tool_search: String,
    pub mon_tab: MonTab,
    pub top_menu: Option<crate::ui_menu::TopMenuTab>,
    pub tray_dropdown: Option<crate::ui_menu::TrayDropdown>,
    pub notice_tab: usize,
    pub toast: Option<(String, Instant)>,
    pub t0: Instant,
    pub dirty: bool,
    pub last_save: Instant,
    pub last_sync: Instant,
    pub last_tray: Instant,
    pub ram_job: Option<Shared>,
    pub ram_result: Option<u64>,
    pub place_query: String,
    pub clock_query: String,
    pub new_event: (String, String, String),
    pub new_rule_metric: usize,
    pub win_mgr: crate::windows_mgr::WindowManagerState,
    pub capture: crate::capture_studio::CaptureStudioState,
    pub net_guard: crate::net_audit::NetGuardState,
    pub dev_pkg: crate::dev_pkg::DevPkgState,
    pub tasks_ui: crate::tasks::TasksUiState,
    pub vault_ui: crate::ui_vault::VaultUiState,
    pub weather_ui: crate::ui_weather::WeatherUiState,
    pub intel_ui: crate::ui_intel::IntelUiState,
    pub seen_weather_alerts: std::collections::HashSet<String>,
    pub bat_limit_notified: bool,
    pub bat_low_notified: bool,
    pub updater: crate::updater::Updater,
    pub update_seen: crate::updater::Phase,
    pub quit: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<PathBuf>, start_page: Option<String>, theme_override: Option<String>, menu_override: Option<String>) -> Self {
        #[cfg(target_os = "macos")]
        set_macos_dock_icon();
        let app_icon = load_app_icon_texture(&cc.egui_ctx);
        // Tests start from the defaults, not from what is saved on the computer they run on
        let mut p = if cfg!(test) { Persisted::default() } else { Persisted::load() };
        if shot.is_none() && p.settings.cross_sync_auto && !p.settings.cross_sync_folder.trim().is_empty() {
            let sync_dir = p.settings.cross_sync_folder.trim().to_string();
            let _ = crate::sync::sync_now(&mut p, std::path::Path::new(&sync_dir));
        }
        if let Some(ov) = theme_override {
            match ov.to_lowercase().as_str() {
                "dark" => p.settings.theme_mode = ThemeMode::Dark,
                "light" => p.settings.theme_mode = ThemeMode::Light,
                _ => {}
            }
        }
        let dark = p.settings.theme_mode == ThemeMode::Dark;
        theme::set_accent(p.settings.theme_accent);
        theme::setup_style(&cc.egui_ctx, dark);
        let screenshot = shot.is_some();
        let monitor = Monitor::start(!screenshot);
        let weather: SharedWeather = Arc::new(Mutex::new(WeatherState::default()));
        weather::refresh(&weather, p.settings.weather_lat, p.settings.weather_lon, p.settings.weather_place.clone());
        if !screenshot {
            crate::tray::install_wake_handlers(cc.egui_ctx.clone());
        }
        let tray = if !screenshot && p.settings.menu_bar_enabled { Some(crate::tray::Tray::new()) } else { None };
        let root = if p.settings.large_file_root.is_empty() { fsutil::home() } else { PathBuf::from(&p.settings.large_file_root) };
        let mut app = App {
            app_icon,
            tray_preview_tex: None,
            applied_dark: dark,
            applied_zoom: 1.0,
            page: Page::SmartCare,
            views: HashMap::new(),
            smart_tools: vec![],
            smart_phase: Phase::Idle,
            smart_run: (0, 0, 0.0),
            monitor,
            snap: Snapshot::default(),
            weather,
            tray,
            screen: None,
            lens: LensState { root: fsutil::home(), job: None, tree: None, at: fsutil::home(), selected: vec![], sub_job: None, hover: None, removing: None },
            shot: shot.map(|path| ShotState {
                path,
                requested: false,
                delay: std::env::var("NEATCRAFT_SHOT_DELAY")
                    .or_else(|_| std::env::var("NEATLY_SHOT_DELAY"))
                    .or_else(|_| std::env::var("SPRUCE_SHOT_DELAY"))
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(2.5),
            }),
            frame: 0,
            tool_search: String::new(),
            mon_tab: MonTab::Overview,
            top_menu: menu_override.as_deref().map(crate::ui_menu::TopMenuTab::from_str),
            tray_dropdown: None,
            notice_tab: 0,
            toast: None,
            t0: Instant::now(),
            dirty: false,
            last_save: Instant::now(),
            last_sync: Instant::now() - std::time::Duration::from_secs(10),
            last_tray: Instant::now() - std::time::Duration::from_secs(10),
            ram_job: None,
            ram_result: None,
            place_query: String::new(),
            clock_query: String::new(),
            new_event: (chrono::Local::now().format("%Y-%m-%d").to_string(), String::new(), String::new()),
            new_rule_metric: 0,
            win_mgr: Default::default(),
            capture: Default::default(),
            net_guard: Default::default(),
            dev_pkg: Default::default(),
            tasks_ui: Default::default(),
            vault_ui: Default::default(),
            weather_ui: Default::default(),
            intel_ui: Default::default(),
            seen_weather_alerts: std::collections::HashSet::new(),
            bat_limit_notified: false,
            bat_low_notified: false,
            updater: crate::updater::Updater::new(),
            update_seen: crate::updater::Phase::Idle,
            quit: false,
            p,
        };
        let _ = root;
        if let Some(pg) = start_page {
            // `<tool>+scan` opens a tool and starts its scan (used for testing screenshots)
            let (key, scan) = match pg.strip_suffix("+scan") {
                Some(k) => (k.to_string(), true),
                None => (pg.clone(), false),
            };
            app.open_key(&key);
            if scan {
                match app.page {
                    Page::Tool(t) if !t.has_own_screen() => app.start_scan(t, false),
                    Page::Module(m) => app.module_scan(m),
                    Page::SmartCare => app.smart_scan(),
                    _ => {}
                }
            }
        }
        app.reminders();
        if app.shot.is_none() {
            app.finish_last_update();
        }
        app
    }

    /// Opens a page by key (sidebar names, tool keys, `module:<name>`, `monitor:<tab>`).
    pub fn open_key(&mut self, k: &str) {
        let k = k.to_lowercase();
        if let Some(rest) = k.strip_prefix("weather:") {
            self.page = Page::Tool(ToolId::Weather);
            self.weather_ui.tab = match rest {
                "radar" => crate::ui_weather::WeatherTab::Radar,
                "layers" => {
                    self.weather_ui.layers_drawer_open = true;
                    crate::ui_weather::WeatherTab::Radar
                }
                "flights" => crate::ui_weather::WeatherTab::Flights,
                // `weather:flights:DAL123` opens a flight wherever it is.
                r if r.starts_with("flights:") => {
                    self.weather_ui.flights.find(&r["flights:".len()..]);
                    crate::ui_weather::WeatherTab::Flights
                }
                "alerts" | "spc" | "nhc" => crate::ui_weather::WeatherTab::Alerts,
                "models" | "soundings" => crate::ui_weather::WeatherTab::Models,
                "ground" | "aviation" | "space" => crate::ui_weather::WeatherTab::Ground,
                "sources" => crate::ui_weather::WeatherTab::Sources,
                "locations" => crate::ui_weather::WeatherTab::Locations,
                _ => crate::ui_weather::WeatherTab::Home,
            };
            return;
        }
        if let Some(rest) = k.strip_prefix("intel:") {
            self.page = Page::Tool(ToolId::Intel);
            self.set_intel_layers(rest);
            return;
        }
        if let Some(rest) = k.strip_prefix("monitor:") {
            self.page = Page::Tool(ToolId::Monitor);
            if let Some(t) = MonTab::available().find(|t| t.name().to_lowercase().replace(' ', "").starts_with(&rest.replace(' ', "")) || (*t == MonTab::MenuBar && rest == "menubar")) {
                self.mon_tab = t;
            }
            return;
        }
        if k == "update" {
            self.show_update();
            return;
        }
        self.page = match k.as_str() {
            "smartcare" | "smart" => Page::SmartCare,
            "activity" => Page::Activity,
            "tools" => Page::Tools,
            "notifications" => Page::Notifications,
            "settings" => Page::Settings,
            "cleanup" => Page::Module(Module::Cleanup),
            "protection" => Page::Module(Module::Protection),
            "performance" => Page::Module(Module::Performance),
            "applications" => Page::Module(Module::Applications),
            "clutter" => Page::Module(Module::Clutter),
            other => match ToolId::from_key(other) {
                Some(t) => Page::Tool(t),
                None => Page::SmartCare,
            },
        };
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    pub fn view(&mut self, t: ToolId) -> &mut ToolView {
        self.views.entry(t).or_insert_with(ToolView::new)
    }

    pub fn params_for(&self, t: ToolId, smart: bool) -> ScanParams {
        ScanParams {
            root: if t == ToolId::LargeOld && !self.p.settings.large_file_root.is_empty() { Some(PathBuf::from(&self.p.settings.large_file_root)) } else { None },
            malware_mode: if smart { 0 } else { self.p.settings.malware_mode },
            quick: smart,
        }
    }

    pub fn start_scan(&mut self, t: ToolId, smart: bool) {
        let params = self.params_for(t, smart);
        let v = self.view(t);
        if matches!(v.phase, Phase::Scanning | Phase::Cleaning) {
            return;
        }
        v.job = Some(scan::spawn_scan(t, params));
        v.phase = Phase::Scanning;
        v.out = None;
        v.clean = None;
        v.group = 0;
    }

    pub fn stop_job(&mut self, t: ToolId) {
        if let Some(v) = self.views.get_mut(&t) {
            if let Some(j) = &v.job {
                if let Ok(mut g) = j.lock() {
                    g.cancel = true;
                }
            }
        }
    }

    /// Starts cleaning what is selected in a tool's results.
    pub fn start_clean(&mut self, t: ToolId) -> bool {
        let v = self.view(t);
        let Some(out) = &v.out else { return false };
        let mut cats: HashMap<Cat, (u64, u64)> = HashMap::new();
        let mut items: Vec<Item> = vec![];
        for g in &out.groups {
            for it in g.items.iter().filter(|i| i.selected) {
                let e = cats.entry(t.stat_cat(&g.name)).or_default();
                e.0 += 1;
                e.1 += it.size;
                items.push(it.clone());
            }
        }
        if items.is_empty() {
            return false;
        }
        v.pending_items = items.len() as u64;
        v.pending_bytes = items.iter().map(|i| i.size).sum();
        v.pending_cats = cats.into_iter().map(|(c, (n, b))| (c, n, b)).collect();
        v.job = Some(scan::spawn_clean(items));
        v.phase = Phase::Cleaning;
        true
    }

    fn record_clean(&mut self, t: ToolId) {
        let Some(v) = self.views.get(&t) else { return };
        let Some(out) = v.clean.clone() else { return };
        let cats = v.pending_cats.clone();
        let (pi, pb) = (v.pending_items.max(1), v.pending_bytes.max(1));
        let ratio = (out.items as f64 / pi as f64).min(1.0);
        let byte_ratio = if out.bytes > 0 { (out.bytes as f64 / pb as f64).min(1.0) } else { ratio };
        for (c, n, b) in cats {
            let items = (n as f64 * ratio).round() as u64;
            let bytes = (b as f64 * byte_ratio) as u64;
            if items > 0 {
                self.p.stats.record(c, items, bytes);
            }
        }
        let now = now_secs();
        for k in &out.tasks_run {
            self.p.last_task_run.insert(k.clone(), now);
        }
        self.dirty = true;
    }

    /// Moves finished background work into the views.
    fn poll_jobs(&mut self) {
        let keys: Vec<ToolId> = self.views.keys().copied().collect();
        for t in keys {
            let (done, scan, clean) = {
                let v = &self.views[&t];
                match &v.job {
                    Some(j) => match j.lock() {
                        Ok(mut g) if g.done => (true, g.scan.take(), g.clean.take()),
                        _ => (false, None, None),
                    },
                    None => (false, None, None),
                }
            };
            if !done {
                continue;
            }
            let mut record = false;
            let mut malware: Option<(u64, u64)> = None;
            if let Some(v) = self.views.get_mut(&t) {
                v.job = None;
                if let Some(s) = scan {
                    if t == ToolId::Malware {
                        let threats = s.groups.iter().filter(|g| g.name == "Threats").map(|g| g.items.len() as u64).sum();
                        malware = Some((s.examined, threats));
                    }
                    v.out = Some(s);
                    v.phase = Phase::Results;
                }
                if let Some(c) = clean {
                    v.clean = Some(c);
                    v.phase = Phase::Done;
                    record = true;
                }
            }
            if let Some((n, th)) = malware {
                let m = &mut self.p.stats.malware;
                m.scanned_items += n;
                m.threats_found += th;
                m.scans += 1;
                m.last_scan = Some(now_secs());
                if self.p.stats.first_use.is_none() {
                    self.p.stats.first_use = Some(now_secs());
                }
                self.dirty = true;
            }
            if record {
                self.record_clean(t);
            }
        }
        // Smart Care phase follows its tools
        match self.smart_phase {
            Phase::Scanning if self.smart_tools.iter().all(|t| self.views.get(t).map(|v| v.phase != Phase::Scanning).unwrap_or(true)) => {
                self.smart_phase = Phase::Results;
            }
            Phase::Cleaning if self.smart_tools.iter().all(|t| self.views.get(t).map(|v| v.phase != Phase::Cleaning).unwrap_or(true)) => {
                let mut bytes = 0;
                let mut items = 0;
                for t in &self.smart_tools {
                    if let Some(c) = self.views.get(t).and_then(|v| v.clean.as_ref()) {
                        bytes += c.bytes;
                        items += c.items;
                    }
                }
                let after = self.p.stats.total_time_secs(0);
                self.smart_run = (bytes, items, (after - self.smart_run.2).max(0.0));
                self.smart_phase = Phase::Done;
                self.p.last_smart_care = Some(now_secs());
                self.dirty = true;
            }
            _ => {}
        }
        // Free RAM
        if let Some(j) = &self.ram_job {
            let r = j.lock().ok().and_then(|g| if g.done { g.clean.clone() } else { None });
            if let Some(c) = r {
                self.ram_job = None;
                self.ram_result = Some(c.bytes);
                self.p.stats.record(Cat::FreeUpRam, 1, 0);
                self.p.last_task_run.insert("freeram".into(), now_secs());
                self.dirty = true;
            }
        }
    }

    pub fn start_free_ram(&mut self) {
        if self.ram_job.is_none() {
            self.ram_result = None;
            self.ram_job = Some(crate::monitor::spawn_free_ram());
        }
    }

    pub fn smart_scan(&mut self) {
        let s = &self.p.settings;
        let mut tools = vec![];
        if s.smart_care_cleanup {
            tools.push(ToolId::Junk);
        }
        if s.smart_care_protection {
            tools.push(ToolId::Malware);
        }
        if s.smart_care_performance {
            tools.push(ToolId::Maintenance);
            tools.push(ToolId::LoginItems);
        }
        if s.smart_care_applications {
            tools.push(ToolId::Updater);
        }
        if s.smart_care_clutter {
            tools.push(ToolId::DuplicateDownloads);
            tools.push(ToolId::LargeOld);
        }
        if tools.is_empty() {
            self.toast("Every Smart Care task is switched off. Turn some on in Settings.");
            return;
        }
        for t in &tools {
            self.start_scan(*t, true);
        }
        self.smart_tools = tools;
        self.smart_phase = Phase::Scanning;
    }

    pub fn smart_run(&mut self) {
        self.smart_run = (0, 0, self.p.stats.total_time_secs(0));
        let mut any = false;
        for t in self.smart_tools.clone() {
            if self.view(t).phase == Phase::Results {
                any |= self.start_clean(t);
            }
        }
        if any {
            self.smart_phase = Phase::Cleaning;
        } else {
            self.smart_phase = Phase::Done;
            self.p.last_smart_care = Some(now_secs());
            self.dirty = true;
        }
    }

    pub fn module_scan(&mut self, m: Module) {
        for t in m.scan_tools() {
            self.start_scan(t, false);
        }
    }

    pub fn module_run(&mut self, m: Module) -> bool {
        let mut any = false;
        for t in m.scan_tools() {
            if self.view(t).phase == Phase::Results {
                any |= self.start_clean(t);
            }
        }
        any
    }

    fn reminders(&mut self) {
        let now = now_secs();
        let s = self.p.settings.clone();
        let last_rem = self.p.last_task_run.get("smartcare_reminder").copied().unwrap_or(0);
        if s.smart_care_reminder {
            let due = self.p.last_smart_care.map(|t| now - t > s.smart_care_reminder_days as i64 * 86400).unwrap_or(self.p.stats.first_use.is_some());
            if due && now - last_rem > s.smart_care_reminder_days as i64 * 86400 {
                self.p.push(NoticeKind::Reminder, "Time for Smart Care", &format!("It's been a while since your last checkup. One click clears junk, checks for threats and tunes your {}.", crate::platform::os().computer()), Some("smartcare"));
                self.p.last_task_run.insert("smartcare_reminder".into(), now);
                self.dirty = true;
            }
        }
        let last_screen_rem = self.p.last_task_run.get("screen_reminder").copied().unwrap_or(0);
        if s.screen_clean_reminder {
            let due = self.p.last_screen_clean.map(|t| now - t > s.screen_clean_reminder_days as i64 * 86400).unwrap_or(true);
            if due && now - last_screen_rem > s.screen_clean_reminder_days as i64 * 86400 {
                self.p.push(NoticeKind::Reminder, "Give your screen a wipe", "Screen Cleaning Mode locks input for two minutes so you can clean without clicking anything.", Some("screen"));
                self.p.last_task_run.insert("screen_reminder".into(), now);
                self.dirty = true;
            }
        }
    }

    pub fn weather_brief(&self) -> Option<(f64, String)> {
        let w = self.weather.lock().ok()?;
        let d = w.data.as_ref()?;
        Some((d.current.temp, weather::describe(d.current.code).to_string()))
    }

    fn sync_rules(&mut self) {
        let (temp, rain, text) = match self.weather.lock() {
            Ok(w) => match &w.data {
                Some(d) => (Some(d.current.temp), d.days.first().map(|x| x.rain), weather::summary(d, self.p.settings.weather_use_f)),
                None => (None, None, String::new()),
            },
            Err(_) => (None, None, String::new()),
        };
        if let Ok(mut r) = self.monitor.rules_in.lock() {
            *r = RuleInput { rules: self.p.settings.rules.clone(), weather_temp: temp, rain_chance: rain, weather_text: text, last_daily_report: self.p.last_daily_report, use_f: self.p.settings.weather_use_f };
        }
        let fired: Vec<_> = self.monitor.fired.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        for f in fired {
            if f.daily_report {
                self.p.last_daily_report = now_secs();
            }
            if let Some(r) = self.p.settings.rules.iter_mut().find(|r| r.id == f.rule_id) {
                r.last_fired = now_secs();
            }
            self.p.push(NoticeKind::Alert, &f.title, &f.body, Some("monitor"));
            self.dirty = true;
        }
        // weather refresh
        let stale = self.weather.lock().map(|w| !w.loading && now_secs() - w.fetched_at > weather::REFRESH_SECS).unwrap_or(false);
        if stale {
            let s = &self.p.settings;
            weather::refresh(&self.weather, s.weather_lat, s.weather_lon, s.weather_place.clone());
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let scale = ctx.pixels_per_point().max(1.0) as f64;
        for a in crate::tray::poll(&self.p.settings) {
            use crate::tray::TrayAction::*;
            match a {
                ToggleDropdown { tab, x, y, logical, screen_bounds } => {
                    let already_same = self.tray_dropdown.as_ref().map(|d| {
                        let same_tab = d.tab == tab
                            || (tab == crate::ui_menu::TopMenuTab::Overview && d.tab == crate::ui_menu::TopMenuTab::Cpu);
                        same_tab && d.opened_at.elapsed().as_millis() > 180
                    }).unwrap_or(false);
                    if already_same {
                        self.tray_dropdown = None;
                    } else {
                        let (lx, ly) = if logical {
                            (x as f32, y as f32)
                        } else {
                            ((x / scale) as f32, (y / scale) as f32 + 4.0)
                        };
                        self.tray_dropdown = Some(crate::ui_menu::TrayDropdown {
                            tab,
                            anchor: egui::pos2(lx, ly),
                            screen_bounds,
                            opened_at: Instant::now(),
                            seen_focus: false,
                            lost_focus_at: None,
                            native_configured: false,
                        });
                    }
                    ctx.request_repaint();
                    continue;
                }
                Open => {}
                LiveMenu => {
                    self.top_menu = Some(crate::ui_menu::TopMenuTab::Overview);
                }
                FreeRam => {
                    self.page = Page::Tool(ToolId::FreeRam);
                    self.start_free_ram();
                }
                SmartCare => self.page = Page::SmartCare,
                Monitor => self.page = Page::Tool(ToolId::Monitor),
                ScreenClean => self.page = Page::Tool(ToolId::ScreenClean),
                Quit => {
                    self.quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            crate::ui_menu::activate_macos_main_app();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    // ------------------------------------------------------------ header & sidebar

    fn breadcrumbs(&self) -> Vec<(&'static str, Option<Page>)> {
        let mut v = vec![("NeatCraft", Some(Page::SmartCare))];
        match self.page {
            Page::SmartCare => v.push(("Smart Care", None)),
            Page::Activity => v.push(("My Activity", None)),
            Page::Tools => v.push(("My Tools", None)),
            Page::Notifications => v.push(("Notifications", None)),
            Page::Settings => v.push(("Settings", None)),
            Page::Module(m) => {
                v.push(("Modules", None));
                v.push((m.name(), None));
            }
            Page::Tool(tl) => {
                if let Some(m) = tl.module() {
                    v.push((m.name(), Some(Page::Module(m))));
                }
                v.push((tl.name(), None));
            }
        }
        v
    }

    fn topbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = pal();
        let full = ui.max_rect();
        ui.painter().line_segment(
            [egui::pos2(full.left(), full.bottom()), egui::pos2(full.right(), full.bottom())],
            Stroke::new(1.0_f32, p.sidebar_border),
        );
        ui.horizontal_centered(|ui| {
            ui.add_space(12.0);
            // Interactive Top Menu telemetry chips with live inline mini-graphs (click to open full dropdown!)
            let free = self.snap.startup_disk().map(|d| fsutil::human_bytes(d.free)).unwrap_or_else(|| "—".into());
            let temp_val = self.snap.sensors.cpu_temp.or(self.snap.hottest().map(|h| h.1));
            let temp_txt = temp_val.map(|t| crate::tray::temp_text(t, self.p.settings.weather_use_f)).unwrap_or_else(|| "—".into());
            let disk_used = self.snap.startup_disk().map(|d| 1.0 - (d.free as f32 / d.total.max(1) as f32)).unwrap_or(0.0);

            let chips: [(crate::ui_menu::TopMenuTab, String, f32); 5] = [
                (crate::ui_menu::TopMenuTab::Overview, format!("CPU {:.0}%", self.snap.cpu), 48.0),
                (crate::ui_menu::TopMenuTab::Memory, format!("MEM {:.0}%", self.snap.mem_pct()), 14.0),
                (crate::ui_menu::TopMenuTab::Disks, format!("SSD {free}"), 14.0),
                (crate::ui_menu::TopMenuTab::Network, "NET".into(), 42.0),
                (crate::ui_menu::TopMenuTab::Sensors, temp_txt, 14.0),
            ];
            for (tab, label, gw) in chips {
                let open = self.top_menu == Some(tab)
                    || (tab == crate::ui_menu::TopMenuTab::Overview && self.top_menu == Some(crate::ui_menu::TopMenuTab::Cpu));
                let fg = if open { Color32::WHITE } else { p.text };
                let spoken = match tab {
                    crate::ui_menu::TopMenuTab::Overview => format!("Processor, {:.0}%", self.snap.cpu),
                    crate::ui_menu::TopMenuTab::Memory => format!("Memory, {:.0}%", self.snap.mem_pct()),
                    crate::ui_menu::TopMenuTab::Disks => format!("Storage, {free} free"),
                    crate::ui_menu::TopMenuTab::Network => format!("Network, {} down, {} up", fsutil::human_rate(self.snap.net_down), fsutil::human_rate(self.snap.net_up)),
                    _ => format!("Temperature, {}", if temp_val.is_some() { label.as_str() } else { "not reported" }),
                };
                let g = ui.painter().layout_no_wrap(label, FontId::proportional(11.0), fg);
                let sz = vec2(g.size().x + gw + 18.0, 26.0);
                let (r, resp) = ui.allocate_exact_size(sz, Sense::click());
                let resp = named_on(resp, egui::WidgetType::SelectableLabel, spoken, open);
                let fill = if open { p.accent_fill } else if resp.hovered() { p.subtle_hover } else { p.well };
                ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                if !open {
                    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0_f32, p.card_border), StrokeKind::Inside);
                }
                // Mini graph box on left of chip
                let gr = Rect::from_min_size(egui::pos2(r.left() + 5.0, r.top() + 4.0), vec2(gw, r.height() - 8.0));
                let well_bg = if open { with_alpha(Color32::BLACK, 75) } else if is_dark() { Color32::from_rgb(24, 24, 24) } else { Color32::from_rgb(234, 236, 240) };
                ui.painter().rect_filled(gr, CornerRadius::same(2), well_bg);
                let inner = gr.shrink(1.0);
                match tab {
                    crate::ui_menu::TopMenuTab::Overview => {
                        if !self.snap.cores.is_empty() {
                            let n = self.snap.cores.len().min(12);
                            let bw = (inner.width() / n as f32).max(1.5);
                            for i in 0..n {
                                let v = (self.snap.cores[i] / 100.0).clamp(0.0, 1.0);
                                let h = (v * inner.height()).max(1.5);
                                let x = inner.left() + i as f32 * bw;
                                let col = if open {
                                    Color32::WHITE
                                } else if v > 0.75 {
                                    p.bad
                                } else if i < self.snap.p_cores {
                                    p.accent
                                } else {
                                    Color32::from_rgb(18, 200, 188)
                                };
                                ui.painter().rect_filled(
                                    Rect::from_min_max(egui::pos2(x, inner.bottom() - h), egui::pos2((x + bw - 0.6).max(x + 1.0), inner.bottom())),
                                    CornerRadius::ZERO,
                                    col,
                                );
                            }
                        }
                    }
                    crate::ui_menu::TopMenuTab::Memory => {
                        let tot = self.snap.mem_total.max(1) as f32;
                        let mut y = inner.bottom();
                        for (frac, col) in [
                            (self.snap.mem_app as f32 / tot, if open { Color32::WHITE } else { p.accent }),
                            (self.snap.mem_wired as f32 / tot, Color32::from_rgb(245, 166, 35)),
                            (self.snap.mem_compressed as f32 / tot, Color32::from_rgb(236, 91, 98)),
                        ] {
                            let h = (frac.clamp(0.0, 1.0) * inner.height()).min(y - inner.top());
                            if h > 0.8 {
                                ui.painter().rect_filled(Rect::from_min_max(egui::pos2(inner.left(), y - h), egui::pos2(inner.right(), y)), CornerRadius::ZERO, col);
                                y -= h;
                            }
                        }
                    }
                    crate::ui_menu::TopMenuTab::Disks => {
                        let h = (disk_used.clamp(0.0, 1.0) * inner.height()).max(2.0);
                        let col = if open { Color32::WHITE } else if disk_used > 0.9 { p.bad } else { p.accent };
                        ui.painter().rect_filled(Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - h), egui::pos2(inner.right(), inner.bottom())), CornerRadius::ZERO, col);
                    }
                    crate::ui_menu::TopMenuTab::Network => {
                        let mid = inner.center().y;
                        let half = (inner.height() * 0.5 - 0.5).max(2.0);
                        ui.painter().line_segment([egui::pos2(inner.left(), mid), egui::pos2(inner.right(), mid)], Stroke::new(0.8_f32, with_alpha(p.text_faint, 110)));
                        let bars = 9usize;
                        let up_t: Vec<f32> = self.snap.up_hist.iter().rev().take(bars).rev().copied().collect();
                        let dn_t: Vec<f32> = self.snap.down_hist.iter().rev().take(bars).rev().copied().collect();
                        let mx = up_t.iter().chain(dn_t.iter()).copied().fold(2048.0_f32, f32::max);
                        let cnt = up_t.len().max(dn_t.len());
                        let off = bars.saturating_sub(cnt);
                        let bw = (inner.width() / bars as f32).max(2.0);
                        for k in 0..cnt {
                            let uh = (up_t.get(k).copied().unwrap_or(0.0) / mx).clamp(0.0, 1.0) * half;
                            let dh = (dn_t.get(k).copied().unwrap_or(0.0) / mx).clamp(0.0, 1.0) * half;
                            let x = inner.left() + (off + k) as f32 * bw;
                            if uh > 0.6 {
                                ui.painter().rect_filled(Rect::from_min_max(egui::pos2(x, mid - uh), egui::pos2(x + bw - 0.8, mid)), CornerRadius::ZERO, Color32::from_rgb(240, 112, 56));
                            }
                            if dh > 0.6 {
                                ui.painter().rect_filled(Rect::from_min_max(egui::pos2(x, mid + 0.5), egui::pos2(x + bw - 0.8, mid + 0.5 + dh)), CornerRadius::ZERO, Color32::from_rgb(18, 200, 188));
                            }
                        }
                    }
                    crate::ui_menu::TopMenuTab::Sensors => {
                        let frac = temp_val.map(|t| ((t - 20.0) / 85.0).clamp(0.0, 1.0) as f32).unwrap_or(0.0);
                        let h = (frac * inner.height()).max(2.0);
                        let col = if open { Color32::WHITE } else if frac > 0.75 { p.bad } else if frac > 0.5 { p.warn } else { p.good };
                        ui.painter().rect_filled(Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - h), egui::pos2(inner.right(), inner.bottom())), CornerRadius::ZERO, col);
                    }
                    _ => {}
                }
                ui.painter().galley(egui::pos2(gr.right() + 6.0, r.center().y - g.size().y / 2.0), g, fg);
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.on_hover_text("See live details").clicked() {
                    self.top_menu = if open { None } else { Some(tab) };
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                // Settings icon button
                let (sr, sresp) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
                let sresp = named_on(sresp, egui::WidgetType::SelectableLabel, "Settings", self.page == Page::Settings).on_hover_cursor(egui::CursorIcon::PointingHand);
                if sresp.hovered() || self.page == Page::Settings {
                    ui.painter().rect_filled(sr, CornerRadius::same(4), p.subtle_hover);
                }
                glyph(ui.painter(), "gear", sr.center(), 14.0, if self.page == Page::Settings { p.accent } else { p.text_dim });
                if sresp.on_hover_text("Settings").clicked() {
                    self.page = Page::Settings;
                }

                // Notifications icon button
                let unread = self.p.unread();
                let (nr, nresp) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
                let spoken = if unread > 0 { format!("Notifications, {unread} unread") } else { "Notifications".into() };
                let nresp = named_on(nresp, egui::WidgetType::SelectableLabel, spoken, self.page == Page::Notifications).on_hover_cursor(egui::CursorIcon::PointingHand);
                if nresp.hovered() || self.page == Page::Notifications {
                    ui.painter().rect_filled(nr, CornerRadius::same(4), p.subtle_hover);
                }
                glyph(ui.painter(), "bell", nr.center(), 14.0, if self.page == Page::Notifications { p.accent } else { p.text_dim });
                if unread > 0 {
                    let bc = egui::pos2(nr.right() - 6.0, nr.top() + 7.0);
                    ui.painter().circle_filled(bc, 7.0, p.accent_fill);
                    ui.painter().text(bc, Align2::CENTER_CENTER, unread.min(99).to_string(), FontId::proportional(10.0), Color32::WHITE);
                }
                if nresp.on_hover_text("Notifications").clicked() {
                    self.page = Page::Notifications;
                }

                ui.add_space(4.0);
                // ArtCraft Light / Dark studio theme toggle
                let dark = self.p.settings.theme_mode == ThemeMode::Dark;
                let mode_label = if dark { "Dark" } else { "Light" };
                let mg = ui.painter().layout_no_wrap(mode_label.to_string(), FontId::proportional(11.5), p.text);
                let (tr, tresp) = ui.allocate_exact_size(vec2(mg.size().x + 32.0, 26.0), Sense::click());
                let switch_to = if dark { "Switch to light mode" } else { "Switch to dark mode" };
                let tresp = named(tresp, egui::WidgetType::Button, switch_to);
                ui.painter().rect_filled(tr, CornerRadius::same(4), if tresp.hovered() { p.subtle_hover } else { p.well });
                ui.painter().rect_stroke(tr, CornerRadius::same(4), Stroke::new(1.0_f32, p.card_border), StrokeKind::Inside);
                glyph(ui.painter(), if dark { "moon" } else { "sun" }, egui::pos2(tr.left() + 12.0, tr.center().y), 12.5, if dark { p.accent } else { p.warn });
                ui.painter().galley(egui::pos2(tr.left() + 23.0, tr.center().y - mg.size().y / 2.0), mg, p.text);
                if tresp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if tresp.on_hover_text(switch_to).clicked() {
                    self.p.settings.theme_mode = if dark { ThemeMode::Light } else { ThemeMode::Dark };
                    self.applied_dark = !dark;
                    theme::apply_theme(ctx, !dark);
                    self.dirty = true;
                }

                ui.add_space(6.0);
                // Search. Takes what room is left, up to a comfortable width.
                let w = (ui.available_width() - 8.0).min(230.0);
                if w > 90.0 {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(4), p.well);
                    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0_f32, p.control_border), StrokeKind::Inside);
                    glyph(ui.painter(), "search", egui::pos2(r.left() + 14.0, r.center().y), 13.0, p.text_dim);
                    let inner = Rect::from_min_max(r.min + vec2(24.0, 2.0), r.max - vec2(6.0, 2.0));
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    let resp = c.add(field(&mut self.tool_search, "Search tools…").bare().desired_width(inner.width() - 4.0));
                    if resp.changed() && !self.tool_search.is_empty() {
                        self.page = Page::Tools;
                    }
                }
            });
        });
    }

    fn statusbar(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        let full = ui.max_rect();
        ui.painter().line_segment(
            [egui::pos2(full.left(), full.top()), egui::pos2(full.right(), full.top())],
            Stroke::new(1.0_f32, p.sidebar_border),
        );
        ui.horizontal_centered(|ui| {
            ui.add_space(12.0);
            let busy = self.views.values().any(|v| v.job.is_some()) || self.ram_job.is_some() || self.lens.job.is_some();
            let (dr, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(dr.center(), 3.5, if busy { p.accent } else { p.good });
            let crumbs = self.breadcrumbs();
            let trail: String = crumbs.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(" › ");
            ui.label(egui::RichText::new(trail).size(11.0).color(p.text_dim));
            if busy {
                ui.label(egui::RichText::new("· Working…").size(11.0).color(p.accent));
            }
            self.update_statusbar(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                let dark = self.p.settings.theme_mode == ThemeMode::Dark;
                ui.label(egui::RichText::new(if dark { "ArtCraft Dark" } else { "ArtCraft Light" }).size(11.0).color(p.text_dim));
                let (bar, _) = ui.allocate_exact_size(vec2(1.0, 12.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::ZERO, p.sidebar_border);
                let free = self.snap.startup_disk().map(|d| fsutil::human_bytes(d.free)).unwrap_or_else(|| "—".into());
                ui.label(egui::RichText::new(format!("CPU {:.0}%  ·  MEM {:.0}%  ·  {} free", self.snap.cpu, self.snap.mem_pct(), free)).size(11.0).color(p.text_faint));
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        let full = ui.max_rect();
        ui.painter().line_segment(
            [egui::pos2(full.right(), full.top()), egui::pos2(full.right(), full.bottom())],
            Stroke::new(1.0_f32, p.sidebar_border),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            let resp = named(resp, egui::WidgetType::Button, "NeatCraft, go to Smart Care").on_hover_cursor(egui::CursorIcon::PointingHand);
            if let Some(tex) = &self.app_icon {
                ui.painter().image(
                    tex.id(),
                    r,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                let t = tint((253, 208, 47), (235, 175, 25));
                shaded_disc(ui.painter(), r.center(), 13.0, t.a, t.b);
            }
            ui.add_space(3.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(egui::RichText::new("NeatCraft").size(15.5).strong().color(p.text));
                ui.label(egui::RichText::new("ARTCRAFT SUITE").size(11.0).color(p.text_faint));
            });
            if resp.clicked() {
                self.page = Page::SmartCare;
            }
        });
        ui.add_space(8.0);
        let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().line_segment([egui::pos2(sep.left(), sep.center().y), egui::pos2(sep.right(), sep.center().y)], Stroke::new(1.0_f32, p.sidebar_border));
        ui.add_space(8.0);
        let unread = self.p.unread();
        let nav = |ui: &mut egui::Ui, app: &mut App, page: Page, label: &str, glyph_kind: &str, badge_n: usize, tag: Option<(&str, Color32)>| {
            let p = pal();
            let active = app.page == page || matches!((app.page, page), (Page::Tool(tl), Page::Module(m)) if tl.module() == Some(m));
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 29.0), Sense::click());
            let spoken = if badge_n > 0 { format!("{label}, {badge_n} unread") } else { label.to_string() };
            let resp = named_on(resp, egui::WidgetType::SelectableLabel, spoken, active);
            let r = rect.shrink2(vec2(8.0, 1.0));
            if active {
                ui.painter().rect_filled(r, CornerRadius::same(4), p.nav_active);
                let bar = Rect::from_min_size(egui::pos2(r.left(), r.top() + 4.0), vec2(2.5, r.height() - 8.0));
                ui.painter().rect_filled(bar, CornerRadius::same(1), p.accent);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(4), p.subtle);
            }
            let ic = egui::pos2(r.left() + 17.0, r.center().y);
            let icon_col = if active { p.accent } else { p.text_dim };
            glyph(ui.painter(), glyph_kind, ic, 13.5, icon_col);
            let label_col = if active { p.text } else { p.text_dim };
            ui.painter().text(
                egui::pos2(r.left() + 33.0, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.5),
                label_col,
            );
            if badge_n > 0 {
                let bc = egui::pos2(r.right() - 14.0, r.center().y);
                ui.painter().circle_filled(bc, 8.5, p.accent_fill);
                ui.painter().text(bc, Align2::CENTER_CENTER, badge_n.min(99).to_string(), FontId::proportional(11.0), Color32::WHITE);
            } else if let Some((txt, col)) = tag {
                let g = ui.painter().layout_no_wrap(txt.to_string(), FontId::proportional(10.0), Color32::WHITE);
                let tw = g.size().x + 8.0;
                let tr = Rect::from_min_size(egui::pos2(r.right() - tw - 5.0, r.center().y - 7.5), vec2(tw, 16.0));
                ui.painter().rect_filled(tr, CornerRadius::same(3), fill_for_white(col));
                ui.painter().galley(tr.center() - g.size() / 2.0, g, Color32::WHITE);
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                app.page = page;
            }
        };
        // Short windows scroll the list. Notifications and Settings stay at the bottom.
        ui.spacing_mut().item_spacing.y = 3.0;
        let list_h = (ui.available_height() - 80.0).max(80.0);
        egui::ScrollArea::vertical().id_salt("nav_list").max_height(list_h).auto_shrink([false, false]).show_following(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("WORKSPACE").size(11.0).color(p.text_faint));
            });
            ui.add_space(2.0);
            nav(ui, self, Page::SmartCare, "Smart Care", "smart", 0, None);
            nav(ui, self, Page::Activity, "My Activity", "activity", 0, None);
            nav(ui, self, Page::Tools, "My Tools", "tools", 0, None);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("MODULES").size(11.0).color(p.text_faint));
            });
            ui.add_space(2.0);
            for m in Module::ALL {
                nav(ui, self, Page::Module(m), m.name(), m.glyph(), 0, None);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("UTILITIES").size(11.0).color(p.text_faint));
            });
            ui.add_space(2.0);
            nav(ui, self, Page::Tool(ToolId::Vault), ToolId::Vault.name(), ToolId::Vault.glyph(), 0, None);
            nav(ui, self, Page::Tool(ToolId::Weather), ToolId::Weather.name(), ToolId::Weather.glyph(), 0, Some(("RADAR", p.accent)));
            nav(ui, self, Page::Tool(ToolId::Intel), ToolId::Intel.name(), ToolId::Intel.glyph(), 0, None);
            if crate::platform::os().has_tool(ToolId::Browser) {
                nav(ui, self, Page::Tool(ToolId::Browser), ToolId::Browser.name(), ToolId::Browser.glyph(), 0, None);
            }
            nav(ui, self, Page::Tool(ToolId::WindowManager), ToolId::WindowManager.name(), ToolId::WindowManager.glyph(), 0, None);
            nav(ui, self, Page::Tool(ToolId::CaptureStudio), ToolId::CaptureStudio.name(), ToolId::CaptureStudio.glyph(), 0, None);
            nav(ui, self, Page::Tool(ToolId::Tasks), ToolId::Tasks.name(), ToolId::Tasks.glyph(), 0, None);
            nav(ui, self, Page::Tool(ToolId::Monitor), ToolId::Monitor.name(), ToolId::Monitor.glyph(), 0, Some(("LIVE", p.good)));
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            nav(ui, self, Page::Settings, "Settings", "gear", 0, None);
            nav(ui, self, Page::Notifications, "Notifications", "bell", unread, None);
        });
    }

    fn page_tint(&self) -> Tint {
        match self.page {
            Page::SmartCare => tint((90, 200, 170), (70, 90, 220)),
            Page::Activity => tint((240, 140, 120), (130, 70, 200)),
            Page::Tools | Page::Notifications | Page::Settings => tint((140, 110, 240), (70, 60, 170)),
            Page::Module(m) => m.tint(),
            Page::Tool(t) => t.tint(),
        }
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        if !shot.requested && self.frame >= 120 && self.t0.elapsed().as_secs_f32() > shot.delay {
            shot.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let path = shot.path.clone();
        let got = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None })
        });
        if let Some(img) = got {
            let [w, h] = img.size;
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), p.a()]);
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                Some(im) => {
                    if let Err(e) = im.save(&path) {
                        eprintln!("couldn't save screenshot: {e}");
                    } else {
                        eprintln!("saved screenshot to {}", path.display());
                    }
                }
                None => eprintln!("couldn't build screenshot image"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame += 1;
        self.poll_jobs();
        self.update_tick(ctx);
        self.snap = self.monitor.get();
        if self.last_sync.elapsed().as_secs_f32() > 2.0 {
            self.last_sync = Instant::now();
            self.sync_rules();
            self.intel_watch();
            // Push alerts for official US severe/extreme weather warnings
            if let Ok(pro) = self.weather_ui.pro.lock() {
                let alerts: Vec<_> = pro.local_alerts.iter().filter(|a| a.severity == "Extreme" || a.severity == "Severe" || a.event.contains("Tornado") || a.event.contains("Hurricane") || a.event.contains("Tsunami")).cloned().collect();
                drop(pro);
                for a in alerts {
                    if !a.id.is_empty() && self.seen_weather_alerts.insert(a.id.clone()) {
                        let body = if a.headline.is_empty() { a.area.clone() } else { a.headline.clone() };
                        self.p.push(NoticeKind::Alert, &format!("Weather Alert: {}", a.event), &body, Some("weather"));
                        if self.shot.is_none() {
                            crate::monitor::notify(&format!("Weather Alert: {}", a.event), &body);
                        }
                        self.dirty = true;
                    }
                }
            }
            if self.snap.battery.present {
                let prev_len = self.p.battery_history.len();
                self.p.record_battery_sample(&self.snap.battery);
                if self.p.battery_history.len() != prev_len {
                    self.dirty = true;
                }
                let bp = self.snap.battery.percent;
                if self.p.settings.battery_charge_limit_alert && self.snap.battery.charging && bp >= self.p.settings.battery_charge_limit_pct as f64 {
                    if !self.bat_limit_notified {
                        self.bat_limit_notified = true;
                        let msg = format!("Battery reached {:.0}% — unplug to extend battery lifespan.", bp);
                        self.p.push(NoticeKind::Alert, "Charge threshold reached", &msg, Some("monitor:battery"));
                        if self.shot.is_none() {
                            crate::monitor::notify("Charge threshold reached", &msg);
                        }
                        self.dirty = true;
                    }
                } else if bp < (self.p.settings.battery_charge_limit_pct as f64 - 3.0) {
                    self.bat_limit_notified = false;
                }
                if self.p.settings.battery_low_alert && !self.snap.battery.charging && bp <= self.p.settings.battery_low_pct as f64 && bp > 0.0 {
                    if !self.bat_low_notified {
                        self.bat_low_notified = true;
                        let msg = format!("Battery is at {:.0}% — connect power soon.", bp);
                        self.p.push(NoticeKind::Alert, "Low battery warning", &msg, Some("monitor:battery"));
                        if self.shot.is_none() {
                            crate::monitor::notify("Low battery warning", &msg);
                        }
                        self.dirty = true;
                    }
                } else if bp > (self.p.settings.battery_low_pct as f64 + 5.0) {
                    self.bat_low_notified = false;
                }
            }
        }
        if self.tray.is_some() && self.last_tray.elapsed().as_secs_f32() >= 1.0 {
            self.last_tray = Instant::now();
            let wb = self.weather_brief();
            let wref = wb.as_ref().map(|(t, d)| (*t, d.as_str()));
            if let Some(tr) = &mut self.tray {
                tr.update(&self.snap, &self.p.settings, wref);
            }
        }
        if self.tray.is_none() && self.p.settings.menu_bar_enabled && self.shot.is_none() {
            self.tray = Some(crate::tray::Tray::new());
        }
        if !self.p.settings.menu_bar_enabled && self.tray.is_some() {
            self.tray = None;
        }
        self.handle_tray(ctx);
        self.vault_ui.tick_security(ctx);

        if theme::reduce_motion() != self.p.settings.reduce_motion {
            theme::set_reduce_motion(self.p.settings.reduce_motion);
            theme::apply_theme(ctx, self.applied_dark);
        }
        let want_dark = self.p.settings.theme_mode == ThemeMode::Dark;
        if theme::current_accent_rgb() != self.p.settings.theme_accent {
            theme::set_accent(self.p.settings.theme_accent);
            theme::apply_theme(ctx, want_dark);
        }
        if want_dark != self.applied_dark {
            self.applied_dark = want_dark;
            theme::apply_theme(ctx, want_dark);
        }
        self.handle_dropped_files(ctx);

        if self.screen.is_some() {
            self.screen_clean_overlay(ctx);
        } else {
            egui::TopBottomPanel::bottom("statusbar")
                .exact_height(26.0)
                .frame(egui::Frame::new().fill(sidebar()))
                .show(ctx, |ui| self.statusbar(ui));
            egui::SidePanel::left("nav")
                .exact_width(208.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(sidebar()))
                .show(ctx, |ui| self.sidebar(ui));
            egui::TopBottomPanel::top("topbar")
                .exact_height(42.0)
                .frame(egui::Frame::new().fill(topbar()))
                .show(ctx, |ui| self.topbar(ui, ctx));
            let t = self.page_tint();
            egui::CentralPanel::default().frame(egui::Frame::new().fill(bg())).show(ctx, |ui| {
                page_background(ui.painter(), ui.max_rect(), t);
                let inner = ui.max_rect().shrink2(vec2(18.0, 14.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                match self.page {
                    Page::SmartCare => self.page_smart_care(&mut child),
                    Page::Activity => self.page_activity(&mut child),
                    Page::Tools => self.page_tools(&mut child),
                    Page::Notifications => self.page_notifications(&mut child),
                    Page::Settings => self.page_settings(&mut child),
                    Page::Module(m) => self.page_module(&mut child, m),
                    Page::Tool(tl) => self.page_tool(&mut child, tl),
                }
            });
            self.top_menu_popover(ctx);
            self.tray_dropdown_viewport(ctx);
            self.pinned_shot_viewports(ctx);
            self.update_window(ctx);
            if let Some((msg, at)) = self.toast.clone() {
                if at.elapsed().as_secs_f32() < 4.0 {
                    egui::Area::new(egui::Id::new("toast")).anchor(Align2::CENTER_BOTTOM, vec2(110.0, -24.0)).show(ctx, |ui| {
                        egui::Frame::new().fill(bg2()).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(16, 10)).stroke(Stroke::new(1.0_f32, card_border())).show(ui, |ui| {
                            let said = ui.label(msg);
                            // Screen readers read it out when it appears
                            ui.ctx().accesskit_node_builder(said.id, |n| n.set_live(egui::accesskit::Live::Polite));
                        });
                    });
                } else {
                    self.toast = None;
                }
            }
        }

        if self.dirty && self.shot.is_none() && self.last_save.elapsed().as_secs_f32() > 1.5 {
            self.p.save();
            if self.p.settings.cross_sync_auto && !self.p.settings.cross_sync_folder.trim().is_empty() {
                let sync_dir = self.p.settings.cross_sync_folder.trim().to_string();
                let _ = crate::sync::sync_now(&mut self.p, std::path::Path::new(&sync_dir));
            }
            self.dirty = false;
            self.last_save = Instant::now();
        }
        let zoom = ctx.zoom_factor();
        if self.p.settings.text_size != self.applied_zoom {
            self.applied_zoom = self.p.settings.text_size.clamp(0.8, 2.0);
            self.p.settings.text_size = self.applied_zoom;
            ctx.set_zoom_factor(self.applied_zoom);
        } else if zoom != self.applied_zoom && self.frame > 1 {
            // Changed with the keyboard, so remember it
            self.p.settings.text_size = zoom;
            self.dirty = true;
        }
        theme::focus_ring(ctx);
        self.screenshot_tick(ctx);
        let busy = self.views.values().any(|v| v.job.is_some()) || self.ram_job.is_some() || self.lens.job.is_some() || self.screen.is_some() || self.tray_dropdown.is_some();
        ctx.request_repaint_after(std::time::Duration::from_millis(if busy { 50 } else { 200 }));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.shot.is_none() {
            self.p.save();
        }
        // After saving, so the new version reads this one's data
        if let Some(next) = self.updater.relaunch.take() {
            if let Err(e) = next.start() {
                eprintln!("neatcraft: couldn't reopen after the update: {e}");
            }
        }
    }
}

/// A rounded card with subtle hover border, used for clickable cards.
pub fn hover_card(ui: &mut egui::Ui, size: egui::Vec2) -> (Rect, egui::Response) {
    card(ui, size, true)
}
