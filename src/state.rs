//! Everything the app remembers between launches (saved as JSON in Application Support).

use crate::stats::Stats;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub ts: i64,
    pub kind: NoticeKind,
    pub title: String,
    pub body: String,
    pub read: bool,
    #[serde(default)]
    pub action: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum NoticeKind {
    Update,
    Reminder,
    Alert,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    pub id: u64,
    pub enabled: bool,
    pub metric: Metric,
    pub cmp: Cmp,
    pub value: f64,
    /// seconds the condition must hold before alerting
    pub sustain_secs: u64,
    /// minimum seconds between two alerts of this rule
    pub cooldown_secs: u64,
    #[serde(default)]
    pub last_fired: i64,
    #[serde(default)]
    pub snooze_until: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Metric {
    CpuPercent,
    GpuPercent,
    MemoryPercent,
    MemoryPressure,
    SwapGb,
    DiskFreePercent,
    DiskFreeGb,
    NetDownMbps,
    NetUpMbps,
    InternetDown,
    PublicIpChanged,
    CpuTempC,
    AnySensorC,
    BatteryPercent,
    BatteryHealthPercent,
    PowerWatts,
    WeatherTempC,
    RainChance,
    DaylightSavingChange,
    DailyWeatherReport,
}

impl Metric {
    pub const ALL: [Metric; 20] = [
        Metric::CpuPercent,
        Metric::GpuPercent,
        Metric::MemoryPercent,
        Metric::MemoryPressure,
        Metric::SwapGb,
        Metric::DiskFreePercent,
        Metric::DiskFreeGb,
        Metric::NetDownMbps,
        Metric::NetUpMbps,
        Metric::InternetDown,
        Metric::PublicIpChanged,
        Metric::CpuTempC,
        Metric::AnySensorC,
        Metric::BatteryPercent,
        Metric::BatteryHealthPercent,
        Metric::PowerWatts,
        Metric::WeatherTempC,
        Metric::RainChance,
        Metric::DaylightSavingChange,
        Metric::DailyWeatherReport,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Metric::CpuPercent => "CPU usage (%)",
            Metric::GpuPercent => "GPU usage (%)",
            Metric::MemoryPercent => "Memory used (%)",
            Metric::MemoryPressure => "Memory pressure (1 green, 2 yellow, 4 red)",
            Metric::SwapGb => "Swap used (GB)",
            Metric::DiskFreePercent => match crate::platform::os() { crate::platform::Os::Mac => "Startup disk free (%)", _ => "System drive free (%)" },
            Metric::DiskFreeGb => match crate::platform::os() { crate::platform::Os::Mac => "Startup disk free (GB)", _ => "System drive free (GB)" },
            Metric::NetDownMbps => "Download speed (Mbit/s)",
            Metric::NetUpMbps => "Upload speed (Mbit/s)",
            Metric::InternetDown => "Internet connection dropped",
            Metric::PublicIpChanged => "Public IP address changed",
            Metric::CpuTempC => "CPU temperature (°C)",
            Metric::AnySensorC => "Hottest sensor (°C)",
            Metric::BatteryPercent => "Battery charge (%)",
            Metric::BatteryHealthPercent => "Battery health (%)",
            Metric::PowerWatts => "System power (W)",
            Metric::WeatherTempC => "Outside temperature (°C)",
            Metric::RainChance => "Chance of rain today (%)",
            Metric::DaylightSavingChange => "Daylight saving time changes this week",
            Metric::DailyWeatherReport => "Daily weather report (hour of day)",
        }
    }
    /// Metrics that are events rather than numbers (no comparison needed).
    pub fn is_event(self) -> bool {
        matches!(self, Metric::InternetDown | Metric::PublicIpChanged | Metric::DaylightSavingChange)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Cmp {
    Above,
    Below,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorldClock {
    pub name: String,
    pub tz: String,
    #[serde(default)]
    pub lat: f64,
    #[serde(default)]
    pub lon: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CalEvent {
    pub id: u64,
    pub date: String, // YYYY-MM-DD
    pub time: String, // HH:MM or empty
    pub title: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum BarItem {
    Cpu,
    Gpu,
    Memory,
    Disk,
    Network,
    Battery,
    Sensors,
    Weather,
    Time,
    WifiName,
}

impl BarItem {
    pub const ALL: [BarItem; 10] = [
        BarItem::Cpu,
        BarItem::Gpu,
        BarItem::Memory,
        BarItem::Disk,
        BarItem::Network,
        BarItem::Battery,
        BarItem::Sensors,
        BarItem::Weather,
        BarItem::Time,
        BarItem::WifiName,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BarItem::Cpu => "CPU",
            BarItem::Gpu => "GPU",
            BarItem::Memory => "Memory",
            BarItem::Disk => "Disk",
            BarItem::Network => "Network",
            BarItem::Battery => "Battery",
            BarItem::Sensors => "Sensors",
            BarItem::Weather => "Weather",
            BarItem::Time => "Clock",
            BarItem::WifiName => "Wi-Fi name",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BarEntry {
    pub item: BarItem,
    pub enabled: bool,
    pub color: [u8; 3],
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BarMode {
    ValueOnly,
    LabelAndValue,
    Stacked,
    Graph,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FanProfile {
    pub name: String,
    /// (temperature °C, fan %) points
    pub points: Vec<(f32, f32)>,
    pub boost_on_battery: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        ThemeMode::Light
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BatterySample {
    pub ts: i64,
    pub health_pct: f64,
    pub cycles: u32,
    pub max_mah: u32,
    pub design_mah: u32,
    pub percent: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShortcutBinding {
    pub action: String,
    pub label: String,
    pub keys: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NetRule {
    pub id: u64,
    pub pattern: String,
    pub allow: bool,
    pub note: String,
    #[serde(default)]
    pub expires_ts: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SubTask {
    pub title: String,
    pub done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TaskItem {
    pub id: u64,
    pub title: String,
    pub project: String,
    /// 1 = Urgent (P1), 2 = High (P2), 3 = Medium (P3), 4 = Normal (P4)
    pub priority: u8,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub recur: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    /// 0 = To Do, 1 = In Progress, 2 = Done
    pub status: u8,
    #[serde(default)]
    pub subtasks: Vec<SubTask>,
    #[serde(default)]
    pub notes: String,
    pub created_ts: i64,
}

pub fn default_shortcuts() -> Vec<ShortcutBinding> {
    let b = |action: &str, label: &str| ShortcutBinding {
        action: action.into(),
        label: label.into(),
        keys: crate::platform::os().shortcut(action).unwrap_or("").into(),
        enabled: true,
    };
    vec![
        b("snap:left", "Snap Window Left Half"),
        b("snap:right", "Snap Window Right Half"),
        b("snap:max", "Maximize Window"),
        b("snap:center", "Center Window"),
        b("snap:next_display", "Send to Next Display"),
        b("capture:area", "Capture Area"),
        b("capture:full", "Capture Full Screen"),
        b("capture:ocr", "Capture & OCR Text"),
        b("tasks:quick", "Quick Add Task"),
    ]
}

/// A circle on the Intel map. NeatCraft sends a notice when something new happens inside it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct IntelZone {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub km: f64,
    /// Keys of the layers to watch.
    pub watch: Vec<String>,
}

impl Default for IntelZone {
    fn default() -> Self {
        Self { name: String::new(), lat: 0.0, lon: 0.0, km: 300.0, watch: ["quakes", "disasters", "alerts"].map(String::from).to_vec() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedLocation {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme_mode: ThemeMode,
    pub active_profile: String,
    pub app_exceptions: Vec<String>,
    pub shortcuts: Vec<ShortcutBinding>,
    pub capture_dir: String,
    pub capture_template: String,
    pub capture_auto_copy: bool,
    pub capture_auto_save: bool,
    pub battery_charge_limit_alert: bool,
    pub battery_charge_limit_pct: u32,
    pub battery_low_alert: bool,
    pub battery_low_pct: u32,
    pub net_silent_mode: bool,
    pub net_watch_enabled: bool,
    pub smart_care_cleanup: bool,
    pub smart_care_protection: bool,
    pub smart_care_performance: bool,
    pub smart_care_applications: bool,
    pub smart_care_clutter: bool,
    pub smart_care_reminder: bool,
    pub smart_care_reminder_days: u32,
    pub screen_clean_reminder: bool,
    pub screen_clean_reminder_days: u32,
    pub menu_bar_enabled: bool,
    pub bar_entries: Vec<BarEntry>,
    pub bar_combined: bool,
    pub bar_mode: BarMode,
    pub theme_accent: [u8; 3],
    /// 1.0 is the normal size.
    pub text_size: f32,
    /// Leaves out movement that only decorates.
    pub reduce_motion: bool,
    pub core_style_split: bool,
    pub perf_core_color: [u8; 3],
    pub eff_core_color: [u8; 3],
    pub weather_place: String,
    pub weather_lat: f64,
    pub weather_lon: f64,
    pub weather_use_f: bool,
    pub saved_locations: Vec<SavedLocation>,
    #[serde(alias = "weather_yall_mode")] // name used before the rename, still found in saved settings
    pub weather_storm_mode: bool,
    /// Layers switched on in the Intel section, by key.
    pub intel_layers: Vec<String>,
    pub intel_zones: Vec<IntelZone>,
    /// Web addresses or files with the person's own map data.
    pub intel_custom: Vec<String>,
    /// When the Intel section was last opened, to mark what is new.
    pub intel_last_visit: i64,
    pub cross_sync_folder: String,
    pub cross_sync_auto: bool,
    pub clock_24h: bool,
    pub clock_seconds: bool,
    pub clock_show_date: bool,
    pub calendar_days: u32,
    pub world_clocks: Vec<WorldClock>,
    pub events: Vec<CalEvent>,
    pub rules: Vec<Rule>,
    pub fan_profiles: Vec<FanProfile>,
    pub active_fan_profile: usize,
    pub gmail_address: String,
    pub large_file_root: String,
    pub malware_mode: u8,
    /// Look for a new NeatCraft version at launch and once a day
    pub auto_update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let bar = |item, enabled, color| BarEntry { item, enabled, color };
        Settings {
            theme_mode: ThemeMode::Light,
            active_profile: "Default".into(),
            app_exceptions: vec![],
            shortcuts: default_shortcuts(),
            capture_dir: String::new(),
            capture_template: "NeatCraft_{date}_{time}".into(),
            capture_auto_copy: true,
            capture_auto_save: true,
            battery_charge_limit_alert: false,
            battery_charge_limit_pct: 80,
            battery_low_alert: true,
            battery_low_pct: 20,
            net_silent_mode: false,
            net_watch_enabled: true,
            smart_care_cleanup: true,
            smart_care_protection: true,
            smart_care_performance: true,
            smart_care_applications: true,
            smart_care_clutter: true,
            smart_care_reminder: true,
            smart_care_reminder_days: 14,
            screen_clean_reminder: false,
            screen_clean_reminder_days: 14,
            menu_bar_enabled: true,
            bar_entries: vec![
                bar(BarItem::Cpu, true, [55, 142, 240]),
                bar(BarItem::Memory, true, [133, 220, 106]),
                bar(BarItem::Disk, true, [55, 142, 240]),
                bar(BarItem::Network, true, [18, 194, 185]),
                bar(BarItem::Battery, false, [133, 220, 106]),
                bar(BarItem::Gpu, false, [236, 91, 98]),
                bar(BarItem::Sensors, false, [232, 176, 70]),
                bar(BarItem::Weather, false, [120, 173, 246]),
                bar(BarItem::Time, false, [238, 238, 238]),
                bar(BarItem::WifiName, false, [186, 186, 186]),
            ],
            bar_combined: false,
            bar_mode: BarMode::Graph,
            theme_accent: [55, 142, 240],
            text_size: 1.0,
            reduce_motion: false,
            core_style_split: true,
            perf_core_color: [255, 130, 90],
            eff_core_color: [90, 200, 255],
            weather_place: String::new(),
            weather_lat: 0.0,
            weather_lon: 0.0,
            weather_use_f: false,
            saved_locations: vec![],
            weather_storm_mode: false,
            intel_layers: ["daynight", "cables", "quakes", "satellites", "disasters", "alerts", "military"].map(String::from).to_vec(),
            intel_zones: vec![],
            intel_custom: vec![],
            intel_last_visit: 0,
            cross_sync_folder: String::new(),
            cross_sync_auto: true,
            clock_24h: false,
            clock_seconds: false,
            clock_show_date: true,
            calendar_days: 7,
            world_clocks: vec![
                WorldClock { name: "London".into(), tz: "Europe/London".into(), lat: 51.507, lon: -0.128 },
                WorldClock { name: "Tokyo".into(), tz: "Asia/Tokyo".into(), lat: 35.676, lon: 139.65 },
            ],
            events: vec![],
            rules: default_rules(),
            fan_profiles: vec![
                FanProfile { name: "Quiet".into(), points: vec![(40.0, 0.0), (70.0, 30.0), (90.0, 100.0)], boost_on_battery: false },
                FanProfile { name: "Cool".into(), points: vec![(35.0, 20.0), (60.0, 60.0), (80.0, 100.0)], boost_on_battery: true },
            ],
            active_fan_profile: 0,
            gmail_address: String::new(),
            large_file_root: String::new(),
            malware_mode: 1,
            auto_update_check: true,
        }
    }
}

impl Settings {
    /// Settings can come from another system, through a profile file or an older version.
    pub fn fit_this_system(&mut self) {
        for sc in &mut self.shortcuts {
            sc.keys = crate::platform::os().localize_keys(&sc.action, &sc.keys);
        }
    }
}

pub fn default_rules() -> Vec<Rule> {
    let r = |id, metric, cmp, value, sustain_secs, cooldown_secs| Rule {
        id,
        enabled: true,
        metric,
        cmp,
        value,
        sustain_secs,
        cooldown_secs,
        last_fired: 0,
        snooze_until: 0,
    };
    vec![
        r(1, Metric::DiskFreePercent, Cmp::Below, 10.0, 0, 6 * 3600),
        r(2, Metric::MemoryPercent, Cmp::Above, 80.0, 30, 3600),
        r(3, Metric::CpuPercent, Cmp::Above, 90.0, 120, 3600),
        r(4, Metric::InternetDown, Cmp::Above, 0.0, 10, 600),
        r(5, Metric::PublicIpChanged, Cmp::Above, 0.0, 0, 60),
        r(6, Metric::DaylightSavingChange, Cmp::Above, 0.0, 0, 86400),
    ]
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Persisted {
    pub settings: Settings,
    pub stats: Stats,
    pub favorites: Vec<String>,
    pub notices: Vec<Notice>,
    pub next_id: u64,
    pub last_smart_care: Option<i64>,
    pub last_screen_clean: Option<i64>,
    pub last_task_run: std::collections::HashMap<String, i64>,
    pub public_ip: Option<String>,
    pub welcomed: bool,
    pub bar_graph_migrated: bool,
    pub bar_wide_migrated: bool,
    pub accent_cobalt_migrated: bool,
    pub last_daily_report: i64,
    pub battery_history: Vec<BatterySample>,
    pub net_rules: Vec<NetRule>,
    pub tasks: Vec<TaskItem>,
    pub last_update_check: Option<i64>,
    /// Newest version the user was already told about
    pub update_notified: Option<String>,
    /// Version the user chose to skip
    pub update_skipped: Option<String>,
    /// Don't open the update window by itself before this time
    pub update_remind_at: i64,
    /// Version being installed when NeatCraft closed, so the next launch can say how it went
    pub update_installing: Option<String>,
    pub last_sync_ts: Option<i64>,
}

impl Persisted {
    pub fn path() -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            crate::fsutil::hp("Library/Application Support/NeatCraft/state.json")
        }
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(crate::fsutil::home)
                .join("NeatCraft")
                .join("state.json")
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| crate::fsutil::hp(".config"))
                .join("neatcraft")
                .join("state.json")
        }
    }

    pub fn load() -> Self {
        let primary = Self::path();
        let legacy_neatly = crate::fsutil::hp("Library/Application Support/Neatly/state.json");
        let legacy_spruce = crate::fsutil::hp("Library/Application Support/Spruce/state.json");
        let raw = std::fs::read_to_string(&primary)
            .or_else(|_| std::fs::read_to_string(&legacy_neatly))
            .or_else(|_| std::fs::read_to_string(&legacy_spruce))
            .ok();
        let mut p: Persisted = raw.map(|s| read_or_set_aside(&s, &primary)).unwrap_or_default();
        p.settings.fit_this_system();
        for n in &mut p.notices {
            if n.title == "Welcome to Spruce" || n.title == "Welcome to Neatly" {
                n.title = "Welcome to NeatCraft".into();
            }
        }
        if !p.bar_graph_migrated {
            p.bar_graph_migrated = true;
            if p.settings.bar_mode == BarMode::LabelAndValue {
                p.settings.bar_mode = BarMode::Graph;
            }
            if let Some(d) = p.settings.bar_entries.iter_mut().find(|e| e.item == BarItem::Disk) {
                d.enabled = true;
            }
        }
        if !p.bar_wide_migrated {
            p.bar_wide_migrated = true;
            p.settings.bar_mode = BarMode::Graph;
            p.settings.bar_combined = false;
            // Ensure CPU, Memory, Disk, Network are enabled and ordered cleanly (CPU, MEM, SSD, NET)
            for item in [BarItem::Cpu, BarItem::Memory, BarItem::Disk, BarItem::Network] {
                if let Some(e) = p.settings.bar_entries.iter_mut().find(|e| e.item == item) {
                    e.enabled = true;
                }
            }
            // Place Disk right after Memory if it was after Network
            let disk_idx = p.settings.bar_entries.iter().position(|e| e.item == BarItem::Disk);
            let net_idx = p.settings.bar_entries.iter().position(|e| e.item == BarItem::Network);
            if let (Some(di), Some(ni)) = (disk_idx, net_idx) {
                if di > ni {
                    let entry = p.settings.bar_entries.remove(di);
                    p.settings.bar_entries.insert(ni, entry);
                }
            }
        }
        if !p.accent_cobalt_migrated {
            p.accent_cobalt_migrated = true;
            if matches!(p.settings.theme_accent, [132, 104, 255] | [140, 110, 240] | [124, 96, 238]) {
                p.settings.theme_accent = [55, 142, 240];
            }
        }
        if p.favorites.is_empty() && !p.welcomed {
            p.favorites = vec!["junk".into(), "spacelens".into(), "malware".into(), "maintenance".into()];
        }
        if !p.welcomed {
            p.welcomed = true;
            p.push(
                NoticeKind::Update,
                "Welcome to NeatCraft",
                "Run Smart Care for a quick, complete checkup. Your activity and time saved will add up in My Activity.",
                Some("smartcare"),
            );
            p.push(
                NoticeKind::Update,
                "New: Screen Cleaning Mode",
                "Lock the keyboard and pointer for two minutes and wipe your screen without accidental clicks.",
                Some("screen"),
            );
        }
        p
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = crate::fsutil::write_atomic(&path, s.as_bytes());
        }
    }

    pub fn push(&mut self, kind: NoticeKind, title: &str, body: &str, action: Option<&str>) {
        self.next_id += 1;
        self.notices.push(Notice {
            id: self.next_id,
            ts: crate::fsutil::now_secs(),
            kind,
            title: title.to_string(),
            body: body.to_string(),
            read: false,
            action: action.map(|s| s.to_string()),
        });
        if self.notices.len() > 200 {
            self.notices.remove(0);
        }
    }

    pub fn unread(&self) -> usize {
        self.notices.iter().filter(|n| !n.read).count()
    }

    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn export_profile_json(&self) -> Result<String, String> {
        #[derive(Serialize)]
        struct ProfileExport<'a> {
            version: u32,
            app: &'static str,
            settings: &'a Settings,
            net_rules: &'a [NetRule],
            favorites: &'a [String],
        }
        serde_json::to_string_pretty(&ProfileExport {
            version: 1,
            app: "NeatCraft",
            settings: &self.settings,
            net_rules: &self.net_rules,
            favorites: &self.favorites,
        })
        .map_err(|e| e.to_string())
    }

    pub fn import_profile_json(&mut self, json: &str) -> Result<(), String> {
        #[derive(Deserialize)]
        struct ProfileImport {
            settings: Settings,
            #[serde(default)]
            net_rules: Vec<NetRule>,
            #[serde(default)]
            favorites: Vec<String>,
        }
        let parsed: ProfileImport = serde_json::from_str(json).map_err(|e| format!("Invalid profile file: {e}"))?;
        self.settings = parsed.settings;
        self.settings.fit_this_system();
        if !parsed.net_rules.is_empty() {
            self.net_rules = parsed.net_rules;
        }
        if !parsed.favorites.is_empty() {
            self.favorites = parsed.favorites;
        }
        Ok(())
    }

    pub fn record_battery_sample(&mut self, b: &crate::monitor::Battery) {
        if !b.present || b.design_mah <= 0.0 {
            return;
        }
        let now = crate::fsutil::now_secs();
        let cycles = b.cycles as u32;
        if let Some(last) = self.battery_history.last() {
            if now - last.ts < 1800 && last.cycles == cycles && (last.health_pct - b.health_pct).abs() < 0.5 {
                return;
            }
        }
        self.battery_history.push(BatterySample {
            ts: now,
            health_pct: b.health_pct,
            cycles,
            max_mah: b.max_mah.round() as u32,
            design_mah: b.design_mah.round() as u32,
            percent: b.percent,
        });
        if self.battery_history.len() > 365 {
            self.battery_history.remove(0);
        }
    }
}
/// Reads saved data. If it can't be read, a copy is set aside first, because the next save would
/// otherwise replace someone's tasks, places and settings with an empty file.
fn read_or_set_aside(raw: &str, path: &std::path::Path) -> Persisted {
    serde_json::from_str(raw).unwrap_or_else(|e| {
        let copy = path.with_extension(format!("unreadable-{}.json", crate::fsutil::now_secs()));
        eprintln!("neatcraft: couldn't read {}: {e}. Kept a copy as {}", path.display(), copy.display());
        let _ = crate::fsutil::write_atomic(&copy, raw.as_bytes());
        Persisted::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_data_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("neatcraft-state-{}", std::process::id()));
        read_or_set_aside("{\"tasks\": oops", &dir.join("state.json"));
        let kept: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(kept[0].path()).unwrap(), "{\"tasks\": oops");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
