//! Draws every page without a window and checks what a person would meet there: controls a
//! screen reader can name, text that stands out from what is behind it, targets big enough to
//! hit, and text that doesn't run into other text.
//!
//! `cargo test ui_audit` runs the checks. Set `NEATCRAFT_AUDIT=1` to print every finding.

use crate::app::{App, MonTab};
use crate::theme::{self, contrast};
use crate::tools::ToolId;
use eframe::egui::{self, accesskit, epaint, Color32, Pos2, Rect, Shape};
use std::path::PathBuf;

/// The size it opens at, and the smallest it can be made.
const SIZES: [egui::Vec2; 2] = [egui::vec2(1240.0, 800.0), egui::vec2(980.0, 640.0)];

/// Every page the sidebar, the tool grid and the tabs can open.
fn pages() -> Vec<String> {
    let mut v: Vec<String> = ["smartcare", "activity", "tools", "notifications", "settings", "cleanup", "protection", "performance", "applications", "clutter"].map(String::from).to_vec();
    v.extend(ToolId::available().map(|t| t.key().to_string()));
    v.extend(MonTab::available().map(|t| format!("monitor:{}", t.name().to_lowercase().replace(' ', ""))));
    v.extend(["radar", "layers", "flights", "alerts", "models", "ground", "sources", "locations"].map(|t| format!("weather:{t}")));
    // Pages as they look once there is something to show
    v.extend(["junk+results", "malware+results", "uninstaller+results", "junk+done", "tasks+filled", "tasks+board", "vault+0", "vault+1", "vault+2", "vault+3", "vault+4", "vault+5", "notifications+filled", "weather:alerts+down", "weather+data", "weather:layers+data", "weather:alerts+data", "weather:models+data", "weather:ground+data", "weather:sources+data", "weather:locations+data", "monitor:weather+data", "monitor:stargazing+data", "smartcare+data", "activity+data"].map(String::from));
    v
}

/// Fills a page with things to show, named by what follows the plus sign.
fn fill(app: &mut App, page: &str, how: &str) {
    use crate::scan::{Action, CleanOutput, Group, Item, ScanOutput};
    use std::path::Path;
    match how {
        "results" | "done" => {
            let tool = ToolId::from_key(page).unwrap();
            let mut out = ScanOutput { examined: 1200, ..Default::default() };
            for name in ["Caches", "Threats", "A group with quite a long name to fit in the list"] {
                let mut g = Group::new(name, "What this group holds and why it is safe to remove.");
                for i in 0..30_u64 {
                    let mut it = Item::file(Path::new("/home/someone/a folder/with a rather long name/inside another").join(format!("file number {i} with a long name of its own.cache")), i * 9_000_000, Action::Trash, i % 2 == 0);
                    it.warn = (i % 3 == 0).then(|| "Close the app first".to_string());
                    g.items.push(it);
                }
                out.groups.push(g);
            }
            let v = app.view(tool);
            v.out = Some(out);
            v.group = if page == "uninstaller" { 2 } else { 0 };
            v.phase = if how == "done" { crate::app::Phase::Done } else { crate::app::Phase::Results };
            v.clean = (how == "done").then(|| CleanOutput { bytes: 5_000_000_000, items: 42, errors: vec!["Couldn't remove one file.".into()], ..Default::default() });
        }
        "filled" if page == "notifications" => {
            for k in [crate::state::NoticeKind::Update, crate::state::NoticeKind::Reminder, crate::state::NoticeKind::Alert] {
                app.p.push(k, "The disk is nearly full", "Less than 10% of the startup disk is free. Open Space Lens to see what takes up the room.", Some("monitor"));
            }
        }
        "data" => {
            fill_weather(app);
            for (i, cat) in [crate::stats::Cat::Privacy, crate::stats::Cat::AppPermissions].into_iter().enumerate() {
                app.p.stats.events.push(crate::stats::Event { ts: crate::fsutil::now_secs() - 86_400 * i as i64, cat, bytes: 3_000_000_000, items: 1200, cloud_service: None });
            }
        }
        "filled" | "board" => {
            let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
            for (i, t) in ["Clean Downloads every friday p1 #Home @maintenance", "Back up the photos p2", "Read a much longer task title that has to fit in a narrow column p3 #Work", "Call back p4"].iter().enumerate() {
                let mut t = crate::tasks::parse_natural_task(t, i as u64 + 1, day);
                t.status = i as u8 % 3;
                app.p.tasks.push(t);
            }
            if how == "board" {
                app.tasks_ui.view = crate::tasks::TaskViewMode::Board;
            }
        }
        tab if page == "vault" && !tab.is_empty() => {
            use crate::vault::{ItemKind, VaultData, VaultItem};
            let mut data = VaultData::default();
            for i in 0..3 {
                data.items.push(VaultItem {
                    id: format!("i{i}"),
                    vault_id: "personal".into(),
                    title: "A shop with quite a long name".into(),
                    notes: "Something to remember".into(),
                    favorite: i == 0,
                    tags: vec!["shopping".into()],
                    created_ts: 1_700_000_000,
                    updated_ts: 1_700_000_000,
                    kind: ItemKind::Login { username: "someone@example.com".into(), password: "short".into(), url: "https://example.com/a/long/address/to/sign/in".into(), totp_secret: "JBSWY3DPEHPK3PXP".into(), history: vec![], breach_count: Some(i) },
                });
            }
            app.vault_ui.unlocked = Some(data);
            app.vault_ui.selected_item_id = Some("i0".into());
            app.vault_ui.tab = crate::ui_vault::VaultTab::ALL[tab.parse::<usize>().unwrap()];
        }
        "down" => {
            if let Ok(mut g) = app.weather_ui.pro.lock() {
                g.fetched_at = 1;
                g.sources = ["api.weather.gov", "www.spc.noaa.gov", "www.nhc.noaa.gov"].map(|h| crate::weather_pro::SourceStatus { host: h.into(), ..Default::default() }).to_vec();
            }
        }
        _ => {}
    }
}

/// A week of made-up weather with every section filled.
fn fill_weather(app: &mut App) {
    use crate::weather::{Current, Day, Hour, NwsPeriod, Weather};
    use crate::weather_pro::*;
    let now = chrono::Local::now();
    let hours: Vec<Hour> = (0..72)
        .map(|i| {
            let t = now + chrono::Duration::hours(i);
            let h: i64 = t.format("%H").to_string().parse().unwrap();
            Hour { time: t.format("%Y-%m-%dT%H:00").to_string(), temp: -12.0 + (i % 24) as f64, rain: 100.0, code: [0, 2, 3, 61, 73, 95][i as usize % 6], cloud: 40.0, cloud_low: 10.0, cloud_mid: 20.0, cloud_high: 30.0, humidity: 60.0, dew_point: 2.0, wind: 32.0, jet: 90.0, visibility_km: 16.0, uv: 3.0, is_day: (7..18).contains(&h) }
        })
        .collect();
    let days: Vec<Day> = (0..7).map(|i| Day { date: (now + chrono::Duration::days(i)).format("%Y-%m-%d").to_string(), code: 61, max: 21.0 + i as f64, min: -12.0, rain: 100.0, sunrise: "07:20".into(), sunset: "17:10".into(), uv: 11.0, wind: 45.0 }).collect();
    let detailed_periods = (0..6).map(|i| NwsPeriod { name: "Wednesday Night".into(), is_daytime: i % 2 == 0, temp_c: 4.0, wind: "SW 10 to 15 mph".into(), precip_prob: 60.0, short_forecast: "Chance Showers And Thunderstorms then Mostly Cloudy".into(), detailed_forecast: "A chance of showers and thunderstorms before midnight. Mostly cloudy, with a low around 39. Southwest wind 10 to 15 mph, with gusts as high as 25 mph.".into() }).collect();
    let data = Weather { place: "Oklahoma City, Oklahoma, United States".into(), lat: 35.47, lon: -97.52, timezone: "America/Chicago".into(), source: "NOAA / National Weather Service, Norman, Oklahoma".into(), source_short: "NOAA / NWS · OUN".into(), office: "OUN".into(), radar_station: "KTLX".into(), detailed_periods, current: Current { temp: 21.0, humidity: 60.0, dew_point: 12.0, wind: 32.0, wind_dir: 220.0, pressure: 1012.0, visibility_km: 16.0, uv: 5.0, cloud: 40.0, code: 95, is_day: true, ..Default::default() }, hours, days };
    if let Ok(mut w) = app.weather.lock() {
        w.data = Some(data);
        w.fetched_at = crate::fsutil::now_secs();
    }
    let alert = |event: &str, severity: &str| AlertItem { event: event.into(), severity: severity.into(), headline: format!("{event} issued December 30 at 3:12PM CST until December 30 at 9:00PM CST by NWS Norman OK"), area: "Oklahoma, OK; Cleveland, OK; Canadian, OK; McClain, OK; Grady, OK; Pottawatomie, OK".into(), instruction: "Take shelter now. Move to a basement or an interior room on the lowest floor of a sturdy building.".into(), ..Default::default() };
    let curve: Vec<f32> = (0..48).map(|i| 10.0 + (i as f32 / 4.0).sin() * 8.0).collect();
    let source = |host: &str, online, on_demand| SourceStatus { agency: "NOAA National Hurricane Center (NHC)".into(), feed: "Active Atlantic & Pacific Tropical Cyclones".into(), host: host.into(), online, on_demand, detail: "2 active systems".into(), portal_url: String::new() };
    if let Ok(mut g) = app.weather_ui.pro.lock() {
        *g = ProWeatherData {
            last_lat: 35.47,
            last_lon: -97.52,
            fetched_at: crate::fsutil::now_secs(),
            local_alerts: vec![alert("Tornado Warning", "Extreme"), alert("Severe Thunderstorm Watch", "Severe"), alert("Wind Advisory", "Moderate")],
            national_alerts: vec![alert("Flash Flood Warning", "Severe")],
            afd: Some(AfdProduct { office: "Norman OK".into(), issued_at: "Dec 30 3:12 PM".into(), text: "SHORT TERM\nShowers and storms develop along the dryline this afternoon.\n".repeat(20) }),
            spc_day1: vec![SpcOutlookArea { day: 1, code: "MDT".into(), label: "Moderate Risk".into(), color: [255, 127, 127], polygons: vec![] }, SpcOutlookArea { day: 1, code: "MRGL".into(), label: "Marginal Risk".into(), color: [127, 197, 127], polygons: vec![] }, SpcOutlookArea { day: 1, code: "SLGT".into(), label: "Slight Risk".into(), color: [246, 246, 127], polygons: vec![] }],
            awc: Some(AwcObservation { icao: "KOKC".into(), name: "Oklahoma City/Will Rogers World Arpt, OK, US".into(), raw_metar: "KOKC 302152Z 21018G27KT 10SM FEW045 BKN250 21/12 A2989 RMK AO2 SLP112 T02110122".into(), raw_taf: "TAF KOKC 302320Z 3100/3206 20015G25KT P6SM SCT050 FM310600 19012KT P6SM VCTS BKN040".into(), flight_cat: "VFR".into(), visib: "10+".into(), temp_c: Some(21.0), wind_kt: Some(18.0), ..Default::default() }),
            space: Some(SpaceWeather { r_scale: "1".into(), r_text: "minor".into(), s_scale: "0".into(), s_text: "none".into(), g_scale: "2".into(), g_text: "moderate".into(), kp_latest: 5.67, kp_history: vec![2.0, 3.0, 5.7, 4.0], aurora_note: "Aurora may be visible at higher latitudes.".into(), ..Default::default() }),
            aqi: Some(AirQuality { us_aqi: 82.0, eu_aqi: 40.0, pm25: 22.0, pm10: 30.0, ozone: 70.0, hourly_aqi: curve.clone(), ..Default::default() }),
            sounding: Some(SoundingProfile { levels: (0..8).map(|i| SoundingLevel { pressure_hpa: 1000 - i * 100, altitude_m: i as f64 * 1500.0, temp_c: 20.0 - i as f64 * 9.0, dew_c: 12.0 - i as f64 * 10.0, wind_kmh: 30.0 + i as f64 * 12.0, wind_dir: 220.0, ..Default::default() }).collect(), cape_jkg: 2400.0, freezing_level_m: 3600.0, bulk_shear_0_6km_kt: 45.0, lapse_rate_mid: 7.4, lcl_m: 900.0, storm_mode_hint: "Supercells possible".into() }),
            models: ["NOAA GFS", "NOAA HRRR", "ECMWF IFS", "DWD ICON", "ECCC GEM"].iter().zip([[55, 142, 240], [245, 166, 35], [18, 194, 185], [236, 91, 98], [162, 108, 240]]).map(|(n, color)| ModelSeries { name: n.to_string(), agency: "Agency".into(), temps: curve.clone(), precip: curve.clone(), wind: curve.clone(), color }).collect(),
            winter: (0..12).map(|i| WinterHour { time: format!("2026-12-31T{i:02}:00"), temp_c: -2.0, rain_mm: 1.0, snowfall_cm: 1.2, snow_depth_m: 0.1, freezing_m: 800.0, ptype: "Snow".into() }).collect(),
            hurricanes: vec![HurricaneItem { name: "Hurricane Example".into(), classification: "HU".into(), wind_kt: "110 kt".into(), pressure_mb: "945 mb".into(), movement: "NW at 12 kt".into(), ..Default::default() }],
            sources: vec![source("api.weather.gov", true, false), source("www.spc.noaa.gov", false, false), source("www.nhc.noaa.gov", true, false), source("opengeo.ncep.noaa.gov", false, true)],
            archive_days: (0..5).map(|_| ArchiveDay { date: "2020-01-05".into(), max_c: 12.0, min_c: 2.0, precip_mm: 3.0, snowfall_cm: 0.0, max_wind_kmh: 40.0 }).collect(),
            ..Default::default()
        };
    }
    for name in ["Oklahoma City, Oklahoma, United States", "Reykjavík, Capital Region, Iceland"] {
        app.p.settings.saved_locations.push(crate::state::SavedLocation { name: name.into(), lat: 35.47, lon: -97.52, pinned: name.starts_with('O') });
    }
}

struct Page {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    time: f64,
    size: egui::Vec2,
}

impl Page {
    fn open(key: &str, dark: bool, size: egui::Vec2) -> Page {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        // A screenshot path keeps the app from saving, notifying or adding a tray icon.
        let (page, how) = key.split_once('+').unwrap_or((key, ""));
        let mut app = App::new(&cc, Some(PathBuf::from("unused.png")), Some(page.into()), Some(if dark { "dark" } else { "light" }.into()), None);
        fill(&mut app, page, how);
        Page { ctx, app, frame: eframe::Frame::_new_kittest(), time: 0.0, size }
    }

    fn draw(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.1;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.time), focused: true, events, ..Default::default() };
        let ctx = self.ctx.clone();
        ctx.run(input, |ctx| eframe::App::update(&mut self.app, ctx, &mut self.frame))
    }

    fn settle(&mut self) -> egui::FullOutput {
        for _ in 0..4 {
            self.draw(vec![]);
        }
        self.draw(vec![])
    }
}

/// `top` is premultiplied, as egui keeps it.
fn over(top: Color32, under: Color32) -> Color32 {
    let k = 1.0 - top.a() as f32 / 255.0;
    let f = |t: u8, u: u8| (t as f32 + u as f32 * k).round().min(255.0) as u8;
    Color32::from_rgb(f(top.r(), under.r()), f(top.g(), under.g()), f(top.b(), under.b()))
}

fn flatten(shape: &Shape, clip: Rect, out: &mut Vec<(Rect, Shape)>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| flatten(s, clip, out)),
        s => out.push((clip, s.clone())),
    }
}

/// What a shape paints at a point, when it is a fill.
fn fill_at(s: &Shape, p: Pos2) -> Option<Color32> {
    match s {
        Shape::Rect(r) if r.rect.contains(p) => Some(r.fill),
        Shape::Circle(c) if c.center.distance(p) <= c.radius => Some(c.fill),
        // Gradients are close to flat; the nearest corner is good enough. Images have no colour here.
        Shape::Mesh(m) if m.texture_id == epaint::TextureId::default() && m.calc_bounds().contains(p) => m.vertices.iter().min_by(|a, b| a.pos.distance(p).total_cmp(&b.pos.distance(p))).map(|v| v.color),
        Shape::Path(sh) if sh.closed && sh.visual_bounding_rect().contains(p) => Some(sh.fill),
        _ => None,
    }
}

struct Drawn {
    text: String,
    rect: Rect,
    rows: Vec<Rect>,
    clip: Rect,
    size: f32,
    ratio: f32,
    /// Drawn over its own outline, as names on a map are, so it stands out from anything.
    halo: bool,
}

fn texts(out: &egui::FullOutput) -> Vec<Drawn> {
    let mut flat = vec![];
    for c in &out.shapes {
        flatten(&c.shape, c.clip_rect, &mut flat);
    }
    let mut found = vec![];
    for (i, (clip, s)) in flat.iter().enumerate() {
        let Shape::Text(t) = s else { continue };
        let rect = t.visual_bounding_rect();
        if t.galley.text().trim().is_empty() || !clip.intersects(rect) || t.opacity_factor < 0.99 {
            continue;
        }
        let at = rect.intersect(*clip).center();
        let mut under = theme::bg();
        for (c, b) in &flat[..i] {
            if c.contains(at) {
                if let Some(f) = fill_at(b, at) {
                    under = over(f, under);
                }
            }
        }
        let mut worst = f32::MAX;
        let mut size = 0.0_f32;
        for sec in &t.galley.job.sections {
            let c = t.override_text_color.unwrap_or(if sec.format.color == Color32::PLACEHOLDER { t.fallback_color } else { sec.format.color });
            worst = worst.min(contrast(over(c, under), under));
            size = size.max(sec.format.font_id.size);
        }
        let halo = flat.iter().enumerate().any(|(j, (_, o))| i != j && matches!(o, Shape::Text(o) if o.galley.text() == t.galley.text() && o.pos.distance(t.pos) < 3.0));
        found.push(Drawn { halo, rows: t.galley.rows.iter().map(|r| r.rect.translate(t.pos.to_vec2()).intersect(*clip)).filter(|r| r.is_positive()).collect(), text: t.galley.text().chars().take(48).collect(), rect, clip: *clip, size, ratio: worst });
    }
    found
}

struct Control {
    role: accesskit::Role,
    name: String,
    rect: Rect,
}

fn controls(out: &egui::FullOutput) -> Vec<Control> {
    let Some(u) = &out.platform_output.accesskit_update else { return vec![] };
    let named = |id: &accesskit::NodeId| u.nodes.iter().find(|n| n.0 == *id).and_then(|n| n.1.label().or(n.1.value())).unwrap_or("").to_string();
    u.nodes
        .iter()
        .filter(|(_, n)| n.supports_action(accesskit::Action::Focus))
        .map(|(_, n)| {
            let mut name = n.label().unwrap_or("").to_string();
            if name.is_empty() {
                name = n.labelled_by().iter().map(named).collect::<Vec<_>>().join(" ");
            }
            if name.is_empty() && matches!(n.role(), accesskit::Role::Label | accesskit::Role::Link) {
                name = n.value().unwrap_or("").to_string();
            }
            let b = n.bounds().unwrap_or_default();
            Control { role: n.role(), name, rect: Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32)) }
        })
        .collect()
}

#[derive(Default)]
struct Findings {
    unnamed: Vec<String>,
    faint: Vec<String>,
    small: Vec<String>,
    overlap: Vec<String>,
    cut: Vec<String>,
}

fn audit(key: &str, dark: bool, size: egui::Vec2) -> Findings {
    let mut page = Page::open(key, dark, size);
    let out = page.settle();
    let mode = if dark { "dark" } else { "light" };
    let mut f = Findings::default();
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let key = &format!("{key}@{}", size.x);
    for c in controls(&out) {
        if !c.name.chars().any(char::is_alphanumeric) {
            f.unnamed.push(format!("{key} {:?} {:?} at {:?}", c.role, c.name, c.rect));
        }
        // A scroll bar gets wide when the pointer is near it, and the wheel and keys do the same job
        if c.role != accesskit::Role::ScrollBar && screen.intersects(c.rect) && (c.rect.width() < 23.5 || c.rect.height() < 23.5) {
            f.small.push(format!("{key} {:?} {:?} is {:.0}x{:.0}", c.role, c.name, c.rect.width(), c.rect.height()));
        }
    }
    let all = texts(&out);
    for t in &all {
        if !t.halo && t.ratio < if t.size >= 18.0 { 3.0 } else { 4.5 } {
            f.faint.push(format!("{key} {mode} {:.2} {:?} size {}", t.ratio, t.text, t.size));
        }
    }
    for (i, a) in all.iter().enumerate() {
        if a.halo {
            continue;
        }
        for b in &all[i + 1..] {
            let touch = |(ra, rb): (&Rect, &Rect)| ra.intersect(*rb).width() > 3.0 && ra.intersect(*rb).height() > 4.0;
            if !b.halo && a.text != b.text && a.rows.iter().flat_map(|r| b.rows.iter().map(move |q| (r, q))).any(touch) {
                f.overlap.push(format!("{key} {:?} runs into {:?}", a.text, b.text));
            }
        }
    }
    // Cards and controls that run past the right edge of what holds them
    let mut flat = vec![];
    for c in &out.shapes {
        flatten(&c.shape, c.clip_rect, &mut flat);
    }
    for (clip, s) in &flat {
        if let Shape::Rect(r) = s {
            let edge = clip.right().min(size.x - 10.0);
            // The next 24 hours scroll sideways, and the cut-off one says so
            if key.starts_with("monitor:weather+") {
                continue;
            }
            if r.rect.width() > 30.0 && r.rect.width() < size.x - 220.0 && r.rect.left() < edge && r.rect.right() > edge + 1.0 && r.rect.left() > 210.0 && clip.intersects(r.rect) {
                f.cut.push(format!("{key} box {:?} past {edge:.0}", r.rect));
            }
        }
    }
    for t in all.iter().filter(|t| !t.halo && !key.starts_with("monitor:weather+")) {
        let edge = t.clip.right().min(size.x);
        if t.rect.left() > 210.0 && t.rect.right() > edge + 2.0 && t.rect.left() < edge {
            f.cut.push(format!("{key} text {:?} past {edge:.0}", t.text));
        }
    }
    f
}

fn report(title: &str, mut list: Vec<String>) -> usize {
    list.sort();
    list.dedup();
    if std::env::var("NEATCRAFT_AUDIT").is_ok() {
        println!("\n## {title}: {}", list.len());
        list.iter().for_each(|l| println!("  {l}"));
    }
    list.len()
}

#[test]
fn ui_audit() {
    let _turn = theme::ONE_AT_A_TIME.lock();
    // Such as NEATCRAFT_AUDIT_OS=mac, to check the pages another system gets
    if let Ok(os) = std::env::var("NEATCRAFT_AUDIT_OS") {
        crate::platform::preview_as(&os);
    }
    let mut all = Findings::default();
    for dark in [false, true] {
        for (key, size) in pages().into_iter().flat_map(|k| SIZES.map(|s| (k.clone(), s))) {
            let f = audit(&key, dark, size);
            all.unnamed.extend(f.unnamed);
            all.faint.extend(f.faint);
            all.small.extend(f.small);
            all.overlap.extend(f.overlap);
            all.cut.extend(f.cut);
        }
    }
    let counts = [report("Controls without a name", all.unnamed), report("Text too faint", all.faint), report("Targets under 24 points", all.small), report("Text running into text", all.overlap), report("Cut off at the edge", all.cut)];
    assert_eq!(counts, [0; 5], "names, faint text, small targets, overlaps, cut off: run with NEATCRAFT_AUDIT=1 to list them");
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }).to_vec()
}

impl Page {
    fn press(&mut self, k: egui::Key) {
        self.draw(key(k, egui::Modifiers::NONE));
        self.draw(vec![]);
    }

    /// Moves the keyboard to the first control whose name starts like this.
    fn tab_to(&mut self, name: &str) {
        for _ in 0..200 {
            self.press(egui::Key::Tab);
            let out = self.draw(vec![]);
            let on = out.platform_output.accesskit_update.map(|u| (u.focus, u.nodes)).unwrap();
            if on.1.iter().any(|(id, n)| *id == on.0 && n.label().is_some_and(|l| l.starts_with(name))) {
                return;
            }
        }
        panic!("Tab never reached {name:?}");
    }
}

/// Tab has to get round every page and come back, with what it is on in view.
#[test]
fn tab_reaches_everything_in_view() {
    let _turn = theme::ONE_AT_A_TIME.lock();
    let mut lost = vec![];
    for name in pages() {
        let mut page = Page::open(&name, false, SIZES[1]);
        page.settle();
        let mut first = None;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..700 {
            page.press(egui::Key::Tab);
            // Scrolling to it takes a few frames
            for _ in 0..10 {
                page.draw(vec![]);
            }
            let Some(id) = page.ctx.memory(|m| m.focused()) else { continue };
            if first == Some(id) {
                break;
            }
            first.get_or_insert(id);
            if !seen.insert(id) {
                lost.push(format!("{name}: Tab goes in circles before it reaches the start"));
                break;
            }
            let Some(r) = page.ctx.read_response(id) else { continue };
            if r.interact_rect.width() < r.rect.width().min(20.0) || r.interact_rect.height() < r.rect.height().min(20.0) {
                lost.push(format!("{name}: focus out of view at {:?}, shown {:?}", r.rect, r.interact_rect));
            }
        }
        if seen.len() < 20 {
            lost.push(format!("{name}: only {} stops", seen.len()));
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn keys_work_the_controls() {
    let _turn = theme::ONE_AT_A_TIME.lock();
    let mut page = Page::open("smartcare", false, SIZES[0]);
    page.settle();
    page.tab_to("My Tools");
    page.press(egui::Key::Enter);
    assert!(matches!(page.app.page, crate::app::Page::Tools), "Enter opens a page");
    page.tab_to("Settings");
    page.press(egui::Key::Space);
    assert!(matches!(page.app.page, crate::app::Page::Settings), "Space opens a page");
    page.tab_to("Reduce motion");
    page.press(egui::Key::Space);
    assert!(page.app.p.settings.reduce_motion);

    let mut page = Page::open("intel", false, SIZES[0]);
    page.settle();
    page.tab_to("Time shown");
    page.press(egui::Key::ArrowLeft);
    page.press(egui::Key::ArrowLeft);
    assert_eq!(page.app.intel_ui.x.back, 1.0, "the arrow keys move the time");
    page.tab_to("Map");
    let before = page.app.intel_ui.map.center();
    page.press(egui::Key::ArrowRight);
    page.settle();
    assert_ne!(page.app.intel_ui.map.center(), before, "the arrow keys move the map");

    let mut page = Page::open("settings", false, SIZES[1]);
    page.settle();
    page.tab_to("Scrollable area");
    page.tab_to("Scrollable area");
    let top = page.settle();
    page.press(egui::Key::PageDown);
    let down = page.settle();
    let first = |o: &egui::FullOutput| texts(o).iter().find(|t| t.text == "Appearance").map(|t| t.rect.top());
    assert_ne!(first(&top), first(&down), "Page Down scrolls");
}
