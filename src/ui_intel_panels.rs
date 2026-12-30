//! What makes the Intel map more than a stack of layers: the 24-hour time bar, the briefing, links
//! between nearby things, the camera wall, watch zones and the measuring tool. Also draws the
//! layers that come from [`crate::intel_feeds`]. The page itself is in [`crate::ui_intel`].

use crate::app::App;
use crate::flights;
use crate::intel::{self, Quake, QuakeWindow, SharedFeed};
use crate::intel_feeds::{self as feeds, Aurora, Fire, IntelLayer, SpaceWeather, Spot, CAMERA_AREAS};
use crate::intel_wind::{WindField, WindLevel, Winds};
use crate::map_view::{draw_path, map_text, mercator, shield, MapFrame};
use crate::state::{IntelZone, NoticeKind};
use crate::theme::*;
use crate::ui_flights::{add_icon, icon_atlas, icon_size};
use crate::ui_home::{ago, trim};
use crate::ui_intel::{km_mi, overlay_panel, snapshot, thousands, Picked, View};
use crate::weather_pro::haversine_km;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// How far back the time bar goes, in hours.
pub const HOURS: f64 = 24.0;
const PLAY_SECS: f64 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideTab {
    Brief,
    Cameras,
    Tools,
}

/// One particle that the wind carries along.
struct Dot {
    trail: Vec<(f64, f64)>,
    left: f32,
    since: f32,
}

type AirCache = Option<(Arc<Vec<flights::Aircraft>>, bool, Arc<Vec<Spot>>)>;

pub struct Extras {
    /// Feeds that hold a plain list of spots, by layer.
    pub feeds: HashMap<IntelLayer, SharedFeed<Spot>>,
    pub cams: [SharedFeed<Spot>; CAMERA_AREAS.len()],
    pub fires: SharedFeed<Fire>,
    pub aurora: SharedFeed<Aurora>,
    pub rain_at: SharedFeed<i64>,
    pub space: SharedFeed<SpaceWeather>,
    pub custom: Vec<(String, SharedFeed<Spot>)>,
    pub winds: Arc<Winds>,
    pub wind_level: WindLevel,
    pub wind_here: Option<(f32, f32)>,
    dots: Vec<Dot>,
    pub rain_opacity: f32,
    pub us_radar: bool,
    pub air: flights::Feed,
    air_cache: AirCache,
    icons: Option<egui::TextureHandle>,
    /// Kinds switched off, such as "Tug" or "Hydro plant".
    pub hidden: HashSet<String>,
    /// The layer whose options are open in the panel.
    pub open: Option<IntelLayer>,
    /// Hours before now that the map shows. 0 is live.
    pub back: f64,
    pub playing: bool,
    pub tab: SideTab,
    pub side_open: bool,
    side_h: f32,
    pub panels_hidden: bool,
    pub everywhere: bool,
    pub wall: bool,
    pub pics: PicStore,
    /// Things that began after this moment are marked as new.
    pub since: i64,
    pub measure: Option<Vec<(f64, f64)>>,
    pub zone_name: String,
    pub zone_km: f64,
    pub custom_new: String,
    links: Option<(String, Instant, Vec<Link>)>,
    fills: HashMap<String, Arc<Vec<Tri>>>,
    /// What each zone and layer already held when watching began, or has been told about since.
    told: HashMap<String, HashSet<String>>,
    last_watch: Option<Instant>,
}

impl Default for Extras {
    fn default() -> Self {
        Self {
            feeds: HashMap::new(),
            cams: Default::default(),
            fires: Default::default(),
            aurora: Default::default(),
            rain_at: Default::default(),
            space: Default::default(),
            custom: vec![],
            winds: Default::default(),
            wind_level: WindLevel::Ground,
            wind_here: None,
            dots: vec![],
            rain_opacity: 0.75,
            us_radar: true,
            air: Default::default(),
            air_cache: None,
            icons: None,
            hidden: HashSet::new(),
            open: None,
            back: 0.0,
            playing: false,
            tab: SideTab::Brief,
            side_open: true,
            side_h: 0.0,
            panels_hidden: false,
            everywhere: true,
            wall: false,
            pics: Default::default(),
            since: 0,
            measure: None,
            zone_name: String::new(),
            zone_km: 300.0,
            custom_new: String::new(),
            links: None,
            fills: HashMap::new(),
            told: HashMap::new(),
            last_watch: None,
        }
    }
}

impl Extras {
    pub fn feed(&mut self, l: IntelLayer) -> SharedFeed<Spot> {
        self.feeds.entry(l).or_default().clone()
    }

    pub fn live(&self) -> bool {
        self.back <= 0.0
    }

    /// Aircraft from the flights feed as spots, rebuilt only when the feed has new positions.
    pub fn aircraft(&mut self, without_military: bool) -> Arc<Vec<Spot>> {
        let list = self.air.snapshot().list;
        if let Some((l, m, s)) = &self.air_cache {
            if Arc::ptr_eq(l, &list) && *m == without_military {
                return s.clone();
            }
        }
        let s = Arc::new(list.iter().filter(|a| !(without_military && a.military)).map(|a| feeds::aircraft_spot(a, IntelLayer::Aircraft)).collect::<Vec<_>>());
        self.air_cache = Some((list, without_military, s.clone()));
        s
    }

    /// Moves the time bar while it plays. Stops at the present.
    pub fn tick(&mut self, dt: f64) {
        if self.playing {
            self.back -= dt * HOURS / PLAY_SECS;
            if self.back <= 0.0 {
                self.back = 0.0;
                self.playing = false;
            }
        }
    }
}

pub fn color(l: IntelLayer) -> Color32 {
    let [r, g, b] = l.rgb();
    Color32::from_rgb(r, g, b)
}

pub fn level_color(level: u8) -> Color32 {
    match level {
        0 => Color32::from_rgb(120, 170, 210),
        1 => Color32::from_rgb(232, 190, 60),
        2 => Color32::from_rgb(246, 136, 44),
        _ => Color32::from_rgb(232, 62, 62),
    }
}

fn kind_color(s: &Spot) -> Color32 {
    let c = Color32::from_rgb;
    match (s.layer, s.kind.as_str()) {
        (IntelLayer::Disasters | IntelLayer::Alerts, _) => level_color(s.level),
        (IntelLayer::Ships, "Navy" | "Law enforcement") => c(238, 80, 110),
        (IntelLayer::Ships, "Tanker") => c(240, 150, 60),
        (IntelLayer::Ships, "Cargo ship") => c(96, 200, 130),
        (IntelLayer::Ships, "Passenger ship" | "High-speed craft") => c(100, 150, 250),
        (IntelLayer::Ships, _) => c(150, 170, 190),
        (IntelLayer::Sites, "Nuclear plant") => c(240, 210, 60),
        (IntelLayer::Sites, "Hydro plant") => c(80, 160, 240),
        (IntelLayer::Sites, "Spaceport") => c(236, 130, 220),
        (IntelLayer::Sites, "Naval base") => c(236, 96, 110),
        (IntelLayer::Sites, "Port") => c(90, 206, 190),
        (IntelLayer::Sites, _) => c(240, 160, 90),
        (_, _) if s.level >= 3 => level_color(3),
        (l, _) => color(l),
    }
}

// ------------------------------------------------------------ pictures from cameras

enum Pic {
    Loading,
    Ready { tex: egui::TextureHandle, taken: Option<i64> },
    Failed,
}

struct PicEntry {
    pic: Pic,
    asked: Instant,
    used: Instant,
}

type Fetched = (String, Option<(egui::ColorImage, Option<i64>)>);

/// Camera pictures. Loads a few at a time and gets a new one every minute while it is on screen.
#[derive(Default)]
pub struct PicStore {
    pics: HashMap<String, PicEntry>,
    done: Arc<Mutex<Vec<Fetched>>>,
    busy: HashSet<String>,
}

const PICS_AT_ONCE: usize = 6;
const PICS_KEPT: usize = 60;

fn load_pic(url: &str) -> Option<(egui::ColorImage, Option<i64>)> {
    let (b, taken) = feeds::get_bytes(url, None, 6 << 20).ok()?;
    // The reader's default limits refuse pictures that would unpack to a huge size.
    let img = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?.decode().ok()?;
    let img = if img.width() > 960 { img.thumbnail(960, 960) } else { img }.to_rgba8();
    if is_notice(&img) {
        return None;
    }
    Some((egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), taken))
}

/// A camera that is off answers with a card in one flat colour and a few words. A real picture,
/// even of fog or snow, is never this even. Dark ones are let through: a night sky can be.
fn is_notice(img: &image::RgbaImage) -> bool {
    let mut seen: HashMap<[u8; 3], usize> = HashMap::new();
    let mut n = 0;
    for p in img.pixels().step_by(7) {
        *seen.entry([p.0[0] / 4, p.0[1] / 4, p.0[2] / 4]).or_default() += 1;
        n += 1;
    }
    seen.into_iter().any(|(c, k)| k * 2 > n && c.iter().all(|v| *v > 20))
}

impl PicStore {
    /// Whether the last try gave no picture.
    fn off(&self, url: &str) -> bool {
        self.pics.get(url).is_some_and(|e| matches!(e.pic, Pic::Failed) && e.asked.elapsed().as_secs() < 300)
    }

    fn poll(&mut self, ctx: &egui::Context) {
        for (url, got) in self.done.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default() {
            self.busy.remove(&url);
            let Some(e) = self.pics.get_mut(&url) else { continue };
            match got {
                Some((img, taken)) => e.pic = Pic::Ready { tex: ctx.load_texture(&url, img, egui::TextureOptions::LINEAR), taken },
                // Keep the last good picture. Its age shows that it is old.
                None if !matches!(&e.pic, Pic::Ready { .. }) => e.pic = Pic::Failed,
                None => {}
            }
        }
        if self.pics.len() > PICS_KEPT {
            let busy = &self.busy;
            self.pics.retain(|u, e| busy.contains(u) || e.used.elapsed().as_secs() < 20 || matches!(e.pic, Pic::Failed) && e.asked.elapsed().as_secs() < 300);
        }
    }

    /// Draws a picture to fill `r`, with its age, and asks for it when it is due.
    fn draw(&mut self, ui: &egui::Ui, r: Rect, url: &str) {
        self.poll(ui.ctx());
        let due = self.pics.get(url).is_none_or(|e| e.asked.elapsed().as_secs() >= 60);
        if due && self.busy.len() < PICS_AT_ONCE && !self.busy.contains(url) {
            let now = Instant::now();
            self.pics.entry(url.to_string()).or_insert(PicEntry { pic: Pic::Loading, asked: now, used: now }).asked = now;
            self.busy.insert(url.to_string());
            let (url, done, ctx) = (url.to_string(), self.done.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                let got = std::panic::catch_unwind(|| load_pic(&url)).unwrap_or(None);
                if let Ok(mut d) = done.lock() {
                    d.push((url, got));
                }
                ctx.request_repaint();
            });
        }
        let p = ui.painter_at(r);
        p.rect_filled(r, CornerRadius::same(5), track_bg());
        let words = |t: &str| p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(11.0), text_dim());
        match self.pics.get_mut(url) {
            Some(e) => {
                e.used = Instant::now();
                match &e.pic {
                    Pic::Loading => _ = words("Loading"),
                    Pic::Failed => _ = words("No picture right now"),
                    Pic::Ready { tex, taken } => {
                        // Fill the frame and cut off what doesn't fit.
                        let s = tex.size_vec2();
                        let (a, b) = (s.x / s.y, r.width() / r.height());
                        let (w, h) = if a > b { (b / a, 1.0) } else { (1.0, a / b) };
                        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(w, h));
                        p.image(tex.id(), r, uv, Color32::WHITE);
                        if let Some(t) = taken {
                            let old = crate::fsutil::now_secs() - t > 3600;
                            let g = p.layout_no_wrap(ago(*t), FontId::proportional(10.0), if old { Color32::from_rgb(255, 190, 90) } else { Color32::WHITE });
                            let b = Rect::from_min_size(r.left_bottom() + vec2(4.0, -g.size().y - 6.0), g.size() + vec2(8.0, 3.0));
                            p.rect_filled(b, CornerRadius::same(3), Color32::from_black_alpha(170));
                            p.galley(b.min + vec2(4.0, 1.5), g, Color32::WHITE);
                        }
                    }
                }
            }
            None => _ = words("Waiting"),
        }
    }
}

// ------------------------------------------------------------ drawing the layers

type Tri = [(f64, f64); 3];

/// Splits an outline into triangles by cutting off its corners, for areas that aren't convex.
/// Works on `(x, y)` pairs. Gives up on outlines that cross themselves and returns what it has.
fn triangulate(ring: &[(f64, f64)]) -> Vec<Tri> {
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    // Triangulating takes time with the square of the length, so thin very detailed outlines.
    let step = ring.len().div_ceil(240).max(1);
    let mut p: Vec<(f64, f64)> = ring.iter().step_by(step).copied().collect();
    p.dedup();
    if p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    if p.len() < 3 {
        return vec![];
    }
    let area: f64 = (0..p.len()).map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1).sum();
    if area < 0.0 {
        p.reverse();
    }
    let mut out = vec![];
    while p.len() > 3 {
        let n = p.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            cross(a, b, c) > 0.0 && !p.iter().any(|&q| q != a && q != b && q != c && cross(a, b, q) >= 0.0 && cross(b, c, q) >= 0.0 && cross(c, a, q) >= 0.0)
        });
        // A straight run of points has no ear, but its middle point can go.
        let flat = || (0..n).find(|&i| cross(p[(i + n - 1) % n], p[i], p[(i + 1) % n]).abs() < 1e-14);
        match ear {
            Some(i) => {
                out.push([p[(i + n - 1) % n], p[i], p[(i + 1) % n]]);
                p.remove(i);
            }
            None => match flat() {
                Some(i) => _ = p.remove(i),
                None => return out,
            },
        }
    }
    out.push([p[0], p[1], p[2]]);
    out
}

/// Nearest item under the pointer so far, with its distance.
type Near = Option<(f32, Spot)>;

fn consider(near: &mut Near, pointer: Option<Pos2>, at: Pos2, reach: f32, s: &Spot) {
    if let Some(d) = pointer.map(|p| p.distance(at)).filter(|d| *d < reach) {
        if near.as_ref().is_none_or(|n| d < n.0) {
            *near = Some((d, s.clone()));
        }
    }
}

fn ring_if(frame: &MapFrame, on: bool, at: Pos2, r: f32, dark: bool) {
    if on {
        frame.painter.circle_stroke(at, r, Stroke::new(2.0_f32, if dark { Color32::WHITE } else { accent() }));
    }
}

impl Extras {
    /// Draws one layer of spots. Returns what is under the pointer.
    pub fn draw_spots(&mut self, ui: &egui::Ui, frame: &MapFrame, spots: &[Spot], v: &View, dark: bool, pointer: Option<Pos2>, picked: Option<&Spot>) -> Near {
        let mut near: Near = None;
        let edge = Stroke::new(1.0_f32, if dark { Color32::from_black_alpha(170) } else { Color32::from_rgb(52, 58, 84) });
        let icons = self.icons.get_or_insert_with(|| ui.ctx().load_texture("intel_aircraft", icon_atlas(), egui::TextureOptions::LINEAR)).id();
        let mut planes = Mesh::with_texture(icons);
        let mut groups: HashMap<(i32, i32), (usize, Pos2)> = HashMap::new();
        let cluster = frame.zoom < 9.0;
        let mut names: Vec<Rect> = vec![];
        // News comes most reported first, and the rest gives way where it is crowded.
        let mut full: HashSet<(i32, i32)> = HashSet::new();
        for s in spots {
            if !s.current(v.t, v.live) || self.hidden.contains(&s.kind) {
                continue;
            }
            let (la, lo) = s.at(v.unix);
            let at = frame.proj.to_screen(la, lo);
            let sel = picked.is_some_and(|p| p.id == s.id && p.layer == s.layer);
            let c = kind_color(s);
            if !s.shape.is_empty() {
                if let Some(n) = self.draw_shape(frame, s, c, sel, dark, pointer) {
                    if near.is_none() {
                        near = Some((n, s.clone()));
                    }
                }
                if s.filled || s.shape.iter().any(|l| l.len() > 1) && s.layer == IntelLayer::Custom {
                    continue;
                }
            }
            if !frame.proj.rect.expand(16.0).contains(at) {
                continue;
            }
            if s.layer == IntelLayer::News && !sel && !full.insert(((at.x / 22.0).floor() as i32, (at.y / 22.0).floor() as i32)) {
                continue;
            }
            let p = &frame.painter;
            let mut reach = 9.0;
            match s.layer {
                IntelLayer::Aircraft | IntelLayer::Military => {
                    let kind = if s.facts.iter().any(|f| f.0 == "Type" && f.1.to_lowercase().contains("helicopter")) { flights::Kind::Helicopter } else { flights::Kind::Jet };
                    let size = icon_size(kind, frame.zoom).max(if s.layer == IntelLayer::Military { 13.0 } else { 8.0 }) * if sel { 1.4 } else { 1.0 };
                    add_icon(&mut planes, at, size, s.motion.map_or(0.0, |m| m.1), kind, if sel && dark { Color32::WHITE } else { c });
                    reach = (size * 0.6).max(8.0);
                }
                IntelLayer::Ships => {
                    let (kt, dir, _) = s.motion.unwrap_or_default();
                    let k = ((frame.zoom - 3.0) * 1.0 + 3.0).clamp(3.0, 9.0) as f32;
                    if kt > 0.5 {
                        let (sn, cs) = (dir.to_radians().sin() as f32, dir.to_radians().cos() as f32);
                        let hull = [(0.0, -1.5), (0.6, -0.5), (0.6, 1.1), (-0.6, 1.1), (-0.6, -0.5)].map(|(x, y): (f32, f32)| at + vec2((x * cs - y * sn) * k, (x * sn + y * cs) * k));
                        p.add(Shape::convex_polygon(hull.to_vec(), c, edge));
                    } else {
                        p.circle(at, k * 0.6, c.gamma_multiply(0.85), edge);
                    }
                    ring_if(frame, sel, at, k * 1.5 + 4.0, dark);
                }
                IntelLayer::Cameras => {
                    if cluster && !sel {
                        let g = groups.entry(((at.x / 46.0).floor() as i32, (at.y / 46.0).floor() as i32)).or_insert((0, Pos2::ZERO));
                        g.0 += 1;
                        g.1 += at.to_vec2();
                        continue;
                    }
                    let r = Rect::from_center_size(at, vec2(13.0, 9.0));
                    p.rect(r, CornerRadius::same(2), c, edge, StrokeKind::Outside);
                    p.circle(at, 2.6, Color32::WHITE, edge);
                    ring_if(frame, sel, at, 11.0, dark);
                }
                IntelLayer::Channels => {
                    p.rect(Rect::from_center_size(at, vec2(16.0, 12.0)), CornerRadius::same(3), c, edge, StrokeKind::Outside);
                    p.add(Shape::convex_polygon(vec![at + vec2(-2.5, -3.5), at + vec2(4.0, 0.0), at + vec2(-2.5, 3.5)], Color32::WHITE, Stroke::NONE));
                    ring_if(frame, sel, at, 12.0, dark);
                    reach = 11.0;
                }
                IntelLayer::Sites => {
                    let k = if frame.zoom < 4.0 { 3.2 } else { 4.6 };
                    let poly = |pts: &[(f32, f32)]| Shape::convex_polygon(pts.iter().map(|q| at + vec2(q.0, q.1) * k).collect(), c, edge);
                    match s.kind.as_str() {
                        "Nuclear plant" => _ = p.add(poly(&[(0.0, -1.2), (1.1, 0.8), (-1.1, 0.8)])),
                        "Hydro plant" => _ = p.add(poly(&[(0.0, -1.2), (1.0, 0.0), (0.0, 1.2), (-1.0, 0.0)])),
                        "Spaceport" => _ = p.add(poly(&[(0.0, -1.5), (0.6, -0.4), (0.6, 1.2), (-0.6, 1.2), (-0.6, -0.4)])),
                        "Naval base" => star(p, at, k * 1.4, c, true),
                        "Port" => _ = p.rect(Rect::from_center_size(at, vec2(k, k) * 1.8), CornerRadius::same(1), c, edge, StrokeKind::Outside),
                        _ => _ = p.circle(at, k * 1.3, Color32::TRANSPARENT, Stroke::new(2.0_f32, c)),
                    }
                    ring_if(frame, sel, at, 10.0, dark);
                }
                IntelLayer::Disasters => {
                    let r = if s.level == 0 { 5.5 } else { 8.0 };
                    p.circle(at, r, c, edge);
                    p.text(at, Align2::CENTER_CENTER, &s.kind[..1], FontId::proportional(if s.level == 0 { 8.5 } else { 11.0 }), if s.level == 1 { Color32::BLACK } else { Color32::WHITE });
                    ring_if(frame, sel, at, r + 4.0, dark);
                    reach = 11.0;
                }
                IntelLayer::News => {
                    let r = 2.2 + s.level as f32 * 1.8;
                    p.circle(at, r, with_alpha(c, if s.level == 0 { 70 } else { 130 }), Stroke::new(1.0_f32, with_alpha(c, if s.level == 0 { 120 } else { 255 })));
                    // A short pulse for what came in during the last half hour of the time shown.
                    if v.t - (s.from as f64) < 1800.0 && s.level > 1 {
                        let k = (v.unix % 2.0 / 2.0) as f32;
                        p.circle_stroke(at, r + 12.0 * k, Stroke::new(1.2_f32, c.gamma_multiply(1.0 - k)));
                    }
                    ring_if(frame, sel, at, r + 4.0, dark);
                }
                _ => {
                    p.circle(at, 4.0, c, edge);
                    ring_if(frame, sel, at, 8.0, dark);
                }
            }
            consider(&mut near, pointer, at, reach, s);
            // Names, once there is room for them.
            let from = match s.layer {
                IntelLayer::Sites => 6.0,
                IntelLayer::Ships | IntelLayer::Cameras => 11.0,
                IntelLayer::Military | IntelLayer::Aircraft => 8.0,
                IntelLayer::Channels => 5.0,
                _ => f64::INFINITY,
            };
            // About as wide as the text will be, so that names don't run over each other.
            let room = Rect::from_center_size(at + vec2(0.0, 15.0), vec2(s.title.chars().count().min(26) as f32 * 5.4, 12.0));
            if frame.zoom >= from && names.len() < 60 && (sel || !names.iter().any(|n| n.intersects(room))) {
                names.push(room);
                map_text(frame, at + vec2(0.0, 9.0), Align2::CENTER_TOP, &trim(&s.title, 26), 10.0, if dark { Color32::from_gray(225) } else { Color32::from_gray(40) }, dark);
            }
        }
        if !planes.is_empty() {
            frame.painter.add(Shape::mesh(planes));
        }
        for (n, sum) in groups.into_values() {
            let at = (sum.to_vec2() / n as f32).to_pos2();
            let r = 6.0 + (n as f32).ln() * 2.4;
            let c = color(IntelLayer::Cameras);
            frame.painter.circle(at, r, with_alpha(c, 200), Stroke::new(1.0_f32, Color32::WHITE));
            if n > 1 {
                frame.painter.text(at, Align2::CENTER_CENTER, n.to_string(), FontId::proportional(10.0), Color32::WHITE);
            }
            let (la, lo) = frame.proj.to_geo(at);
            let mut s = Spot::new(IntelLayer::Cameras, "", "group", format!("{n} camera{}. Click to zoom in", if n == 1 { "" } else { "s" }), la, lo);
            s.level = 0;
            consider(&mut near, pointer, at, r.max(9.0), &s);
        }
        near
    }

    /// Outline of an area, or a track. Returns 0 when the pointer is inside the area.
    fn draw_shape(&mut self, frame: &MapFrame, s: &Spot, c: Color32, sel: bool, dark: bool, pointer: Option<Pos2>) -> Option<f32> {
        if !s.filled {
            for l in &s.shape {
                draw_path(frame, l, Stroke::new(if sel { 2.6_f32 } else { 1.4 }, with_alpha(c, if sel { 240 } else { 150 })));
            }
            return None;
        }
        let half = (frame.proj.scale / 2.0) as f32;
        let mut inside = None;
        for (k, l) in s.shape.iter().enumerate() {
            let pts: Vec<Pos2> = l.iter().map(|p| frame.proj.to_screen(p.0, p.1)).collect();
            let b = Rect::from_points(&pts);
            // Skip what is out of view, and what the edge of the world would tear apart.
            if !b.intersects(frame.proj.rect) || b.width() > half {
                continue;
            }
            // Too small to fill, so a dot stands in for it.
            if b.width().max(b.height()) < 4.0 {
                frame.painter.circle_filled(b.center(), 2.2, c);
                if pointer.is_some_and(|p| p.distance(b.center()) < 6.0) {
                    inside = Some(5.0);
                }
                continue;
            }
            let tris = self.fills.entry(format!("{}#{k}#{}", s.id, l.len())).or_insert_with(|| Arc::new(triangulate(&l.iter().map(|p| mercator(p.0, p.1)).collect::<Vec<_>>()))).clone();
            let mut m = Mesh::default();
            let mid = frame.proj.rect.center();
            // Unproject once and shift, so that the triangles stay on the same copy of the world.
            let shift = (((b.center().x - mid.x) as f64 / frame.proj.scale + frame.proj.cx) - tris.first().map_or(0.0, |t| t[0].0)).round();
            for t in tris.iter() {
                let i = m.vertices.len() as u32;
                for q in t {
                    let at = pos2(mid.x + ((q.0 + shift - frame.proj.cx) * frame.proj.scale) as f32, mid.y + ((q.1 - frame.proj.cy) * frame.proj.scale) as f32);
                    m.colored_vertex(at, c.gamma_multiply(if sel { 0.42 } else { 0.22 }));
                }
                m.add_triangle(i, i + 1, i + 2);
                if let Some(p) = pointer.filter(|p| b.contains(*p)) {
                    let v = &m.vertices[i as usize..];
                    let side = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
                    let d = [side(v[0].pos, v[1].pos), side(v[1].pos, v[2].pos), side(v[2].pos, v[0].pos)];
                    if d.iter().all(|x| *x >= 0.0) || d.iter().all(|x| *x <= 0.0) {
                        inside = Some(6.0);
                    }
                }
            }
            frame.painter.add(Shape::mesh(m));
            // Separate pieces, because joined ones grow long spikes where an outline turns back sharply.
            let line = Stroke::new(if sel { 2.4_f32 } else { 1.1 }, if sel && dark { Color32::WHITE } else { c });
            let mut from = pts[pts.len() - 1];
            for to in pts {
                if from.distance(to) >= 2.0 {
                    frame.painter.line_segment([from, to], line);
                    from = to;
                }
            }
        }
        if self.fills.len() > 4000 {
            self.fills.clear();
        }
        inside
    }

    /// Fires, strongest first, up to a number that stays smooth to draw.
    pub fn draw_fires(&self, frame: &MapFrame, fires: &[Fire], v: &View, pointer: Option<Pos2>, picked: Option<&Spot>, dark: bool) -> Near {
        let mut m = Mesh::default();
        let mut near: Near = None;
        let mut n = 0;
        for f in fires {
            if f.first as f64 > v.t {
                continue;
            }
            let at = frame.proj.to_screen(f.lat, f.lon);
            if !frame.proj.rect.contains(at) {
                continue;
            }
            n += 1;
            if n > if frame.zoom < 4.0 { 1500 } else { 4000 } {
                break;
            }
            let heat = ((f.mw / 5.0).ln_1p() / 5.0).clamp(0.0, 1.0) as f32;
            let r = 1.3 + heat * 4.5 * (frame.zoom as f32 / 4.0).clamp(0.6, 1.6);
            let c = lerp_color(Color32::from_rgb(255, 170, 60), Color32::from_rgb(255, 52, 24), heat);
            if heat > 0.55 {
                frame.painter.circle_filled(at, r * 2.0, with_alpha(c, 40));
            }
            if r < 2.0 {
                m.add_colored_rect(Rect::from_center_size(at, vec2(r, r) * 1.7), c);
            } else {
                frame.painter.circle_filled(at, r, c);
            }
            if pointer.is_some_and(|p| p.distance(at) < 7.0) {
                consider(&mut near, pointer, at, 7.0, &f.spot());
            }
        }
        frame.painter.add(Shape::mesh(m));
        if let Some(p) = picked.filter(|p| p.layer == IntelLayer::Fires) {
            ring_if(frame, true, frame.proj.to_screen(p.lat, p.lon), 11.0, dark);
        }
        near
    }

    pub fn draw_aurora(&self, frame: &MapFrame, a: &Aurora) {
        let r = frame.proj.rect;
        const NX: usize = 110;
        const NY: usize = 80;
        let mut m = Mesh::default();
        for j in 0..=NY {
            for i in 0..=NX {
                let p = pos2(r.left() + r.width() * i as f32 / NX as f32, r.top() + r.height() * j as f32 / NY as f32);
                let (la, lo) = frame.proj.to_geo(p);
                let k = ((a.chance(la, lo) - 3.0) / 60.0).clamp(0.0, 1.0);
                let c = lerp_color(Color32::from_rgb(60, 230, 130), Color32::from_rgb(210, 90, 240), (k * 1.4 - 0.4).max(0.0));
                m.colored_vertex(p, c.gamma_multiply(k.sqrt() * 0.62));
            }
        }
        let w = (NX + 1) as u32;
        for j in 0..NY as u32 {
            for i in 0..NX as u32 {
                let q = j * w + i;
                m.add_triangle(q, q + 1, q + w);
                m.add_triangle(q + 1, q + w + 1, q + w);
            }
        }
        frame.painter.add(Shape::mesh(m));
    }

    /// Streaks that drift with the wind.
    pub fn draw_wind(&mut self, frame: &MapFrame, w: &WindField, dark: bool, dt: f32) {
        let r = frame.proj.rect;
        let want = ((r.width() * r.height() / 850.0) as usize).clamp(200, 1500);
        let mut seed = (frame.painter.ctx().cumulative_pass_nr() as u32).wrapping_mul(2_654_435_761) | 1;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        self.dots.truncate(want);
        while self.dots.len() < want {
            self.dots.push(Dot { trail: vec![], left: rnd() * 3.0, since: 0.0 });
        }
        let top = self.wind_level.top_speed();
        for d in &mut self.dots {
            // With reduced motion each streak is drawn out once and then holds still
            let dt = if !reduce_motion() { dt } else if d.trail.len() < 12 { 0.07 } else { 0.0 };
            d.left -= dt;
            let head = d.trail.last().map(|p| frame.proj.to_screen(p.0, p.1)).filter(|p| r.contains(*p));
            let Some(p) = head.filter(|_| d.left > 0.0) else {
                let p = pos2(r.left() + rnd() * r.width(), r.top() + rnd() * r.height());
                d.trail = vec![frame.proj.to_geo(p)];
                d.left = 1.0 + rnd() * 3.0;
                continue;
            };
            let (la, lo) = d.trail[d.trail.len() - 1];
            let (u, v) = w.at(la, lo);
            // Screen speed grows with wind speed, whatever the zoom, so that calm and storm differ.
            let next = p + vec2(u, -v) / top * 110.0 * dt;
            // The head moves every frame, and leaves a point behind sixteen times a second, so that
            // streaks are as long on a slow screen as on a fast one.
            let next = frame.proj.to_geo(next);
            d.since += dt;
            if d.trail.len() < 2 || d.since > 0.06 {
                d.trail.push(next);
                d.since = 0.0;
            } else if let Some(l) = d.trail.last_mut() {
                *l = next;
            }
            if d.trail.len() > 14 {
                d.trail.remove(0);
            }
            let pts: Vec<Pos2> = d.trail.iter().map(|q| frame.proj.to_screen(q.0, q.1)).collect();
            if pts.windows(2).any(|s| s[0].distance(s[1]) > 60.0) {
                continue;
            }
            let c = wind_color(u.hypot(v) / top, dark);
            let fade = d.left.min(0.6) / 0.6;
            let n = pts.len();
            frame.painter.add(Shape::line(pts[..n / 2 + 1].to_vec(), Stroke::new(1.0_f32, c.gamma_multiply(0.35 * fade))));
            frame.painter.add(Shape::line(pts[n / 2..].to_vec(), Stroke::new(1.5_f32, c.gamma_multiply(0.95 * fade))));
        }
    }
}

pub fn wind_color(k: f32, dark: bool) -> Color32 {
    let stops = if dark {
        [Color32::from_rgb(110, 150, 200), Color32::from_rgb(110, 226, 200), Color32::from_rgb(250, 220, 90), Color32::from_rgb(255, 110, 90)]
    } else {
        [Color32::from_rgb(90, 120, 170), Color32::from_rgb(0, 130, 120), Color32::from_rgb(190, 120, 0), Color32::from_rgb(200, 30, 40)]
    };
    let x = k.clamp(0.0, 1.0) * 3.0;
    let i = (x as usize).min(2);
    lerp_color(stops[i], stops[i + 1], x - i as f32)
}

// ------------------------------------------------------------ links between nearby things

/// Something close to the picked item.
#[derive(Clone, Debug)]
pub struct Link {
    pub km: f64,
    pub name: String,
    pub kind: String,
    pub color: Color32,
    pub pick: Picked,
    pub at: (f64, f64),
}

/// Distance in km from a place to a line of `[lon, lat]` points, on a flat map around the place.
fn km_to_line(lat: f64, lon: f64, line: &[[f64; 2]]) -> f64 {
    let kx = 111.32 * lat.to_radians().cos();
    let flat = |p: &[f64; 2]| (intel::wrap_lon(p[0] - lon) * kx, (p[1] - lat) * 110.57);
    line.windows(2)
        .map(|s| {
            let (a, b) = (flat(&s[0]), flat(&s[1]));
            // The two ends lie on either side of the far side of the world.
            if (a.0 - b.0).abs() > 180.0 * kx {
                return f64::INFINITY;
            }
            let d = (b.0 - a.0, b.1 - a.1);
            let l2 = d.0 * d.0 + d.1 * d.1;
            let t = if l2 > 0.0 { (-(a.0 * d.0 + a.1 * d.1) / l2).clamp(0.0, 1.0) } else { 0.0 };
            (a.0 + d.0 * t).hypot(a.1 + d.1 * t)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Whether a place is inside an outline of `(lat, lon)` points.
fn inside(lat: f64, lon: f64, ring: &[(f64, f64)]) -> bool {
    let n = ring.len();
    (0..n).filter(|&i| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        (a.0 > lat) != (b.0 > lat) && lon < (b.1 - a.1) * (lat - a.0) / (b.0 - a.0) + a.1
    }).count() % 2 == 1
}

/// Distance in km to a spot. 0 when the place is inside its area.
pub fn km_to_spot(lat: f64, lon: f64, s: &Spot) -> f64 {
    let mut d = haversine_km(lat, lon, s.lat, s.lon);
    if s.filled {
        for r in &s.shape {
            if inside(lat, lon, r) {
                return 0.0;
            }
            d = r.iter().map(|p| haversine_km(lat, lon, p.0, p.1)).fold(d, f64::min);
        }
    }
    d
}

const LINK_KM: f64 = 250.0;

/// The closest things of each kind, nearest first. Bundled layers count even when they are off.
pub fn find_links(v: &View, me: &Picked, lat: f64, lon: f64) -> Vec<Link> {
    let mut all: Vec<Link> = vec![];
    let mut add = |mut found: Vec<Link>| {
        found.retain(|l| l.km <= LINK_KM && l.pick != *me);
        found.sort_by(|a, b| a.km.total_cmp(&b.km));
        found.truncate(2);
        all.extend(found);
    };
    let spot = |s: &Spot| Link { km: km_to_spot(lat, lon, s), name: s.title.clone(), kind: if s.layer == IntelLayer::News { "In the news".into() } else { s.kind.clone() }, color: kind_color(s), pick: Picked::Spot(Arc::new(s.clone())), at: s.at(v.unix) };
    add(feeds::sites().iter().filter(|s| (s.lat - lat).abs() < 3.0).map(spot).collect());
    add(intel::cables()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.bbox.1 < lat + 3.0 && c.bbox.3 > lat - 3.0)
        .map(|(i, c)| Link { km: c.parts.iter().map(|p| km_to_line(lat, lon, p)).fold(f64::INFINITY, f64::min), name: c.name.clone(), kind: "Undersea cable".into(), color: color(IntelLayer::Cables), pick: Picked::Cable(i), at: (lat, lon) })
        .collect());
    add(v.quakes.data.iter().map(|q| Link { km: haversine_km(lat, lon, q.lat, q.lon), name: format!("M{:.1} {}", q.mag, q.place), kind: format!("Earthquake, {}", ago(q.time)), color: color(IntelLayer::Quakes), pick: Picked::Quake(q.id.clone()), at: (q.lat, q.lon) }).collect());
    for (l, f) in &v.spots {
        // Anything flies near anything, so all aircraft would only add noise.
        if !matches!(l, IntelLayer::Aircraft | IntelLayer::Sites) {
            add(f.data.iter().filter(|s| s.current(v.t, v.live) && (s.lat - lat).abs() < 8.0).map(spot).collect());
        }
    }
    all.sort_by(|a, b| a.km.total_cmp(&b.km));
    all.truncate(7);
    all
}

impl Extras {
    /// Links for the picked item, worked out again every few seconds.
    pub fn links_for(&mut self, v: &View, me: &Picked, lat: f64, lon: f64) -> Vec<Link> {
        let key = format!("{me:?}").chars().take(160).collect::<String>() + &v.spots.len().to_string();
        if let Some((k, at, l)) = &self.links {
            if *k == key && at.elapsed().as_secs() < 5 {
                return l.clone();
            }
        }
        let l = find_links(v, me, lat, lon);
        self.links = Some((key, Instant::now(), l.clone()));
        l
    }
}

// ------------------------------------------------------------ the briefing

pub struct Item {
    pub level: u8,
    pub at: i64,
    pub title: String,
    pub layer: IntelLayer,
    pub color: Color32,
    pub pick: Picked,
    pub place: (f64, f64),
}

fn quake_level(q: &Quake) -> u8 {
    match (q.alert.as_deref(), q.mag) {
        (Some("red" | "orange"), _) => 3,
        (_, m) if m >= 6.5 => 3,
        (_, m) if m >= 5.5 => 2,
        (_, m) if m >= 4.5 => 1,
        _ => 0,
    }
}

/// What matters most at the time shown: the most serious first, then the newest, with no more than
/// a few from one layer so that a busy one doesn't push out the rest.
pub fn briefing(v: &View, hidden: &HashSet<String>, view: Option<&crate::map_view::Projection>) -> Vec<Item> {
    let seen = |la: f64, lo: f64| view.is_none_or(|p| p.rect.contains(p.to_screen(la, lo)));
    let mut all: Vec<Item> = vec![];
    for q in v.quakes.data.iter().filter(|q| q.time as f64 <= v.t && seen(q.lat, q.lon)) {
        all.push(Item { level: quake_level(q), at: q.time, title: format!("M{:.1} {}", q.mag, q.place), layer: IntelLayer::Quakes, color: color(IntelLayer::Quakes), pick: Picked::Quake(q.id.clone()), place: (q.lat, q.lon) });
    }
    for (l, f) in &v.spots {
        let events = matches!(l, IntelLayer::Disasters | IntelLayer::Alerts | IntelLayer::News);
        for s in f.data.iter().filter(|s| (events || s.level >= 3) && s.current(v.t, v.live) && !hidden.contains(&s.kind)) {
            if s.level > 0 && seen(s.lat, s.lon) {
                all.push(Item { level: s.level, at: if s.from > 0 { s.from } else { v.t as i64 }, title: s.title.clone(), layer: *l, color: kind_color(s), pick: Picked::Spot(Arc::new(s.clone())), place: (s.lat, s.lon) });
            }
        }
    }
    for f in v.fires.data.iter().filter(|f| f.first as f64 <= v.t && f.mw > 500.0 && seen(f.lat, f.lon)).take(4) {
        let s = f.spot();
        all.push(Item { level: 2, at: f.last.min(v.t as i64), title: format!("Strong fire near {}", nearest_city(f.lat, f.lon)), layer: IntelLayer::Fires, color: color(IntelLayer::Fires), pick: Picked::Spot(Arc::new(s)), place: (f.lat, f.lon) });
    }
    all.sort_by(|a, b| b.level.cmp(&a.level).then(b.at.cmp(&a.at)));
    let mut count: HashMap<IntelLayer, usize> = HashMap::new();
    // One storm often brings many alerts with the same name.
    let mut names = HashSet::new();
    all.retain(|i| {
        let n = count.entry(i.layer).or_default();
        let name = i.title.split(':').next().filter(|_| i.layer == IntelLayer::Alerts).unwrap_or(&i.title);
        let keep = *n < if i.layer == IntelLayer::News { 4 } else { 5 } && names.insert((i.layer, name.to_string()));
        *n += keep as usize;
        keep
    });
    all.truncate(18);
    all
}

/// One line that says what the map holds, such as "42 earthquakes, 6 disasters and 318 ships".
pub fn headline(v: &View) -> String {
    let mut parts: Vec<String> = vec![];
    let mut add = |n: usize, one: &str, many: &str| {
        if n > 0 {
            parts.push(format!("{} {}", thousands(n as f64), if n == 1 { one } else { many }));
        }
    };
    add(v.quakes.data.iter().filter(|q| q.time as f64 <= v.t).count(), "earthquake", "earthquakes");
    for (l, f) in &v.spots {
        let n = f.data.iter().filter(|s| s.current(v.t, v.live) && (s.level > 0 || *l != IntelLayer::Disasters)).count();
        match l {
            IntelLayer::Disasters => add(n, "disaster", "disasters"),
            IntelLayer::Alerts => add(n, "mapped US alert", "mapped US alerts"),
            IntelLayer::News => add(n, "news report", "news reports"),
            IntelLayer::Military => add(n, "military aircraft", "military aircraft"),
            IntelLayer::Ships => add(n, "ship", "ships"),
            _ => {}
        }
    }
    match parts.len() {
        0 => "Turn on a layer to see what is happening.".into(),
        1 => format!("{}.", parts[0]),
        n => format!("{} and {}.", parts[..n - 1].join(", "), parts[n - 1]),
    }
}

/// A one-line button with a coloured dot, a title and small text under it.
pub fn item_row(ui: &mut egui::Ui, dot: Color32, title: &str, sub: &str, fresh: bool) -> egui::Response {
    let w = ui.available_width();
    let g = ui.painter().layout(title.to_string(), FontId::proportional(12.5), text(), w - 26.0);
    let lines = g.rows.len().min(2);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 20.0 + 15.0 * lines as f32), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(6), subtle_hover());
    }
    ui.painter().circle_filled(pos2(r.left() + 9.0, r.top() + 11.0), 4.0, dot);
    if fresh {
        ui.painter().circle_stroke(pos2(r.left() + 9.0, r.top() + 11.0), 6.5, Stroke::new(1.2_f32, accent()));
    }
    let clip = Rect::from_min_size(r.min + vec2(20.0, 3.0), vec2(w - 22.0, 15.5 * lines as f32));
    ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).galley(clip.min, g, text());
    ui.painter().text(pos2(r.left() + 20.0, r.bottom() - 9.0), Align2::LEFT_CENTER, sub, FontId::proportional(10.5), text_dim());
    resp
}

fn tab(ui: &mut egui::Ui, on: bool, name: &str) -> bool {
    let g = ui.painter().layout_no_wrap(name.into(), FontId::proportional(12.5), if on { text() } else { text_dim() });
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name));
    if on || resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(6), if on { with_alpha(accent(), 50) } else { subtle_hover() });
    }
    ui.painter().galley(r.center() - g.size() / 2.0, g, text());
    resp.clicked()
}

/// Places with cameras, for when none are in view.
const CAMERA_CITIES: [(&str, f64, f64, f64); 6] = [("London", 51.507, -0.128, 10.5), ("Helsinki", 60.2, 24.95, 9.0), ("Los Angeles", 34.05, -118.25, 9.5), ("San Francisco", 37.77, -122.35, 9.5), ("San Diego", 32.75, -117.15, 9.5), ("Lapland", 68.4, 25.5, 7.0)];

impl App {
    pub(crate) fn intel_pick(&mut self, pick: Picked, at: (f64, f64), zoom: Option<f64>) {
        let ui = &mut self.intel_ui;
        ui.follow = false;
        // Fly closer when the map is far out, and never back out.
        let z = zoom.map(|z| z.max(ui.map.zoom()));
        (ui.picked, ui.view_no) = (Some(pick), 0);
        ui.map.fly_to(at.0, at.1, z);
    }

    /// The panel on the right when nothing is picked.
    pub(crate) fn intel_side(&mut self, ui: &mut egui::Ui, map: Rect, v: &View) {
        let x = &mut self.intel_ui.x;
        if !x.side_open {
            let r = Rect::from_min_size(pos2(map.right() - 104.0, map.top() + 12.0), vec2(92.0, 32.0));
            shield(ui, r, "intel_side_closed");
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r));
            if action_button(&mut c, "Briefing", false).clicked() {
                x.side_open = true;
            }
            return;
        }
        let wide = x.tab == SideTab::Cameras && x.wall;
        let room = (map.width() - 300.0).max(300.0);
        let w = if wide { room.min(760.0) } else { 300.0 };
        let most = (map.height() - 24.0 - if wide { 0.0 } else { 118.0 }).max(200.0);
        // As tall as its content was in the last frame.
        let h = if wide || x.side_h == 0.0 { most } else { (x.side_h + 58.0).clamp(200.0, most) };
        let rect = Rect::from_min_size(pos2(map.right() - 12.0 - w, map.top() + 12.0), vec2(w, h));
        overlay_panel(ui, rect, "intel_side", |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (t, name) in [(SideTab::Brief, "Briefing"), (SideTab::Cameras, "Cameras"), (SideTab::Tools, "Watch and tools")] {
                    if tab(ui, self.intel_ui.x.tab == t, name) {
                        self.intel_ui.x.tab = t;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, "×", "Close").clicked() {
                        self.intel_ui.x.side_open = false;
                    }
                });
            });
            ui.add_space(2.0);
            let out = egui::ScrollArea::vertical().id_salt("intel_side_scroll").auto_shrink([false, false]).show_following(ui, |ui| match self.intel_ui.x.tab {
                SideTab::Brief => self.intel_brief(ui, v),
                SideTab::Cameras => self.intel_cameras(ui, v),
                SideTab::Tools => self.intel_tools(ui),
            });
            self.intel_ui.x.side_h = out.content_size.y;
        });
    }

    fn intel_brief(&mut self, ui: &mut egui::Ui, v: &View) {
        ui.add(egui::Label::new(RichText::new(headline(v)).size(12.5).color(text())).wrap());
        if let Some(s) = v.space.data.first() {
            let storm = match s.g {
                0 => "quiet".to_string(),
                g => format!("G{g} geomagnetic storm"),
            };
            let mut t = format!("Space weather: Kp {:.1}, {storm}", s.kp);
            if s.r > 0 {
                t += &format!(", R{} radio blackout", s.r);
            }
            if s.s > 0 {
                t += &format!(", S{} radiation storm", s.s);
            }
            ui.add(egui::Label::new(RichText::new(t).size(11.5).color(if s.g > 2 || s.r > 2 || s.s > 2 { bad() } else { text_dim() })).wrap()).on_hover_text(format!("NOAA SWPC, {}", ago(s.at)));
        }
        ui.horizontal(|ui| {
            if tab(ui, self.intel_ui.x.everywhere, "World") {
                self.intel_ui.x.everywhere = true;
            }
            if tab(ui, !self.intel_ui.x.everywhere, "In view") {
                self.intel_ui.x.everywhere = false;
            }
        });
        let proj = if self.intel_ui.x.everywhere { None } else { self.intel_ui.proj };
        let items = briefing(v, &self.intel_ui.x.hidden, proj.as_ref());
        if items.is_empty() {
            ui.label(RichText::new("Nothing serious in the layers that are on.").size(12.0).color(text_dim()));
        }
        let since = self.intel_ui.x.since;
        for i in &items {
            let fresh = since > 0 && i.at > since;
            let when = if i.at > crate::fsutil::now_secs() { "starts soon".into() } else { ago(i.at) };
            if item_row(ui, i.color, &i.title, &format!("{} · {when}{}", i.layer.name(), if fresh { " · new" } else { "" }), fresh).clicked() {
                self.intel_pick(i.pick.clone(), i.place, Some(4.5));
            }
        }
        if since > 0 {
            ui.add_space(4.0);
            ui.label(RichText::new(format!("A ring marks what is new since you last opened Intel, {}.", ago(since))).size(11.0).color(text_dim()));
        }
    }

    fn intel_cameras(&mut self, ui: &mut egui::Ui, v: &View) {
        if !self.intel_on(IntelLayer::Cameras) {
            ui.label(RichText::new("Public road cameras in London, Finland and California.").size(12.0).color(text_dim()));
            if action_button(ui, "Turn on cameras", true).clicked() {
                self.intel_toggle(IntelLayer::Cameras);
            }
            return;
        }
        let center = self.intel_ui.map.center();
        let proj = self.intel_ui.proj;
        let mut near: Vec<(f64, &Spot)> = v
            .spots
            .iter()
            .filter(|s| s.0 == IntelLayer::Cameras)
            .flat_map(|s| s.1.data.iter())
            .filter(|s| proj.is_none_or(|p| p.rect.contains(p.to_screen(s.lat, s.lon))))
            .map(|s| (haversine_km(center.0, center.1, s.lat, s.lon), s))
            .collect();
        ui.horizontal_wrapped(|ui| {
            for (name, la, lo, z) in CAMERA_CITIES {
                if ui.add(egui::Button::new(RichText::new(name).size(11.0)).small()).clicked() {
                    self.intel_ui.map.fly_to(la, lo, Some(z));
                }
            }
        });
        if near.is_empty() {
            ui.label(RichText::new("No cameras in view. Pick a place above, or move the map.").size(12.0).color(text_dim()));
            return;
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let wall = self.intel_ui.x.wall;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} in view, nearest to the middle first", thousands(near.len() as f64))).size(11.0).color(text_dim()));
        });
        if ui.checkbox(&mut self.intel_ui.x.wall, "Large wall").changed() {
            ui.ctx().request_repaint();
        }
        // Cameras that are off give way to the next ones.
        near.retain(|n| !self.intel_ui.x.pics.off(&n.1.images[0]));
        let (cols, count) = if wall { (3, 12) } else { (2, 8) };
        let w = (ui.available_width() - 8.0 * (cols - 1) as f32) / cols as f32;
        let mut open = None;
        for row in near.iter().take(count).collect::<Vec<_>>().chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (_, s) in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.62 + 16.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&s.title);
                    self.intel_ui.x.pics.draw(ui, Rect::from_min_size(r.min, vec2(w, w * 0.62)), &s.images[0]);
                    ui.painter().text(r.left_bottom() + vec2(1.0, -7.0), Align2::LEFT_CENTER, trim(&s.title, (w / 6.0) as usize), FontId::proportional(10.5), text_dim());
                    if resp.clicked() {
                        open = Some((*s).clone());
                    }
                }
            });
        }
        ui.label(RichText::new("Each picture shows its age and is replaced every minute.").size(11.0).color(text_dim()));
        if let Some(s) = open {
            let at = (s.lat, s.lon);
            self.intel_pick(Picked::Spot(Arc::new(s)), at, None);
        }
    }

    fn intel_tools(&mut self, ui: &mut egui::Ui) {
        let head = |ui: &mut egui::Ui, t: &str| ui.label(RichText::new(t).size(13.0).strong());
        head(ui, "Watch zones");
        ui.label(RichText::new("Get a notice when something new happens inside a circle. This works while NeatCraft is running.").size(11.0).color(text_dim()));
        let mut gone = None;
        let mut fly = None;
        for (i, z) in self.p.settings.intel_zones.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(trim(&z.name, 22)).size(12.5)).frame(false)).on_hover_text("Show on the map").clicked() {
                        fly = Some((z.lat, z.lon, z.km));
                    }
                    ui.label(RichText::new(format!("{:.0} km", z.km)).size(11.0).color(text_dim()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("Remove").small()).clicked() {
                            gone = Some(i);
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    for l in WATCHABLE {
                        let mut on = z.watch.iter().any(|k| k == l.key());
                        if ui.checkbox(&mut on, RichText::new(l.name()).size(11.0)).changed() {
                            if on {
                                z.watch.push(l.key().into());
                            } else {
                                z.watch.retain(|k| k != l.key());
                            }
                            self.dirty = true;
                        }
                    }
                });
            });
        }
        if let Some(i) = gone {
            let z = self.p.settings.intel_zones.remove(i);
            self.intel_ui.x.told.retain(|k, _| !k.starts_with(&zone_key(&z)));
            self.dirty = true;
        }
        if let Some((la, lo, km)) = fly {
            self.intel_ui.map.fly_to(la, lo, Some((20_000.0 / km).log2().clamp(2.0, 9.0)));
        }
        ui.add(field(&mut self.intel_ui.x.zone_name, "Name, such as Home").desired_width(f32::INFINITY));
        ui.add(egui::Slider::new(&mut self.intel_ui.x.zone_km, 25.0..=2000.0).logarithmic(true).suffix(" km").fixed_decimals(0)).called("Zone size");
        if action_button(ui, "Add at the middle of the map", true).clicked() {
            let (lat, lon) = self.intel_ui.map.center();
            let x = &mut self.intel_ui.x;
            let name = if x.zone_name.trim().is_empty() { nearest_city(lat, lon) } else { x.zone_name.trim().to_string() };
            self.p.settings.intel_zones.push(IntelZone { name: trim(&name, 40), lat, lon, km: x.zone_km.round(), ..Default::default() });
            x.zone_name.clear();
            self.dirty = true;
        }

        ui.separator();
        head(ui, "Measure");
        let on = self.intel_ui.x.measure.is_some();
        ui.horizontal(|ui| {
            if action_button(ui, if on { "Stop measuring" } else { "Measure a distance" }, false).clicked() {
                self.intel_ui.x.measure = if on { None } else { Some(vec![]) };
            }
        });
        if let Some(p) = &self.intel_ui.x.measure {
            let km: f64 = p.windows(2).map(|w| haversine_km(w[0].0, w[0].1, w[1].0, w[1].1)).sum();
            ui.label(RichText::new(if p.len() < 2 { "Click places on the map.".into() } else { km_mi(km) }).size(12.0));
        }

        ui.separator();
        head(ui, "Your own data");
        ui.label(RichText::new("Add a GeoJSON file or web address. ArcGIS, QGIS and most city data sites offer it.").size(11.0).color(text_dim()));
        ui.add(field(&mut self.intel_ui.x.custom_new, "https://… or a file path").desired_width(f32::INFINITY));
        if action_button(ui, "Add", false).clicked() {
            let t = self.intel_ui.x.custom_new.trim().trim_matches('"').to_string();
            if !t.is_empty() && !self.p.settings.intel_custom.contains(&t) {
                self.p.settings.intel_custom.push(t);
                if !self.intel_on(IntelLayer::Custom) {
                    self.intel_toggle(IntelLayer::Custom);
                }
                self.dirty = true;
            }
            self.intel_ui.x.custom_new.clear();
        }
        let mut drop = None;
        for (i, c) in self.p.settings.intel_custom.iter().enumerate() {
            let f = self.intel_ui.x.custom.iter().find(|x| x.0 == *c).map(|x| snapshot(&x.1));
            ui.horizontal(|ui| {
                let note = match &f {
                    Some(f) if f.error.is_some() => f.error.clone().unwrap_or_default(),
                    Some(f) if f.at > 0 => format!("{} items", f.data.len()),
                    None => "Layer is off".into(),
                    _ => "Loading".into(),
                };
                ui.label(RichText::new(trim(c.rsplit(['/', '\\']).next().unwrap_or(c), 22)).size(11.5)).on_hover_text(c);
                ui.label(RichText::new(trim(&note, 24)).size(11.0).color(text_dim())).on_hover_text(note);
                if icon_button(ui, "×", "Remove").clicked() {
                    drop = Some(i);
                }
            });
        }
        if let Some(i) = drop {
            let c = self.p.settings.intel_custom.remove(i);
            self.intel_ui.x.custom.retain(|x| x.0 != c);
            self.dirty = true;
        }

        ui.separator();
        head(ui, "Share this view");
        ui.label(RichText::new("Copies the place and layers as text. Paste it in the search box to come back, or send it to someone with NeatCraft.").size(11.0).color(text_dim()));
        if action_button(ui, "Copy view", false).clicked() {
            ui.ctx().copy_text(self.intel_view_code());
            self.toast("View copied");
        }
        ui.separator();
        head(ui, "Keyboard");
        ui.label(RichText::new("Space plays the last 24 hours. L goes live. H hides the panels. R shows the world. The arrow keys move, plus and minus zoom.").size(11.0).color(text_dim()));
    }

    // ------------------------------------------------------------ time bar

    /// The last 24 hours along the bottom: news as bars, earthquakes as dots, and a handle to drag.
    pub(crate) fn intel_time_bar(&mut self, ui: &mut egui::Ui, map: Rect, left: f32, v: &View) {
        let right = map.right() - 12.0 - 176.0;
        let r = Rect::from_min_max(pos2(left, map.bottom() - 86.0), pos2(right, map.bottom() - 26.0));
        if r.width() < 260.0 {
            return;
        }
        shield(ui, r, "intel_time");
        let p = ui.painter().clone();
        p.rect_filled(r, CornerRadius::same(10), card_bg());
        p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);

        let b = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), vec2(30.0, 30.0));
        let play = ui.interact(b, ui.id().with("intel_play"), Sense::click()).on_hover_text("Play the last 24 hours").on_hover_cursor(egui::CursorIcon::PointingHand);
        play.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Play the last 24 hours"));
        p.circle_filled(b.center(), 14.0, if play.hovered() { pal().accent_hover } else { accent_fill() });
        if self.intel_ui.x.playing {
            for dx in [-4.0, 2.0] {
                p.rect_filled(Rect::from_min_size(b.center() + vec2(dx, -5.0), vec2(3.0, 10.0)), CornerRadius::same(1), Color32::WHITE);
            }
        } else {
            p.add(Shape::convex_polygon(vec![b.center() + vec2(-3.5, -6.0), b.center() + vec2(6.5, 0.0), b.center() + vec2(-3.5, 6.0)], Color32::WHITE, Stroke::NONE));
        }
        if play.clicked() {
            self.intel_play();
        }

        let label_w = 92.0;
        let track = Rect::from_min_max(pos2(r.left() + 50.0, r.top() + 8.0), pos2(r.right() - label_w - 10.0, r.bottom() - 16.0));
        let x_of = |t: f64| track.right() - ((v.unix - t) / 3600.0 / HOURS) as f32 * track.width();
        let bins = 48;
        let mut bars = vec![[0f32; 2]; bins];
        for (l, f) in &v.spots {
            let k = match l {
                IntelLayer::News => 0,
                IntelLayer::Disasters | IntelLayer::Alerts => 1,
                _ => continue,
            };
            for s in f.data.iter().filter(|s| s.from > 0 && !self.intel_ui.x.hidden.contains(&s.kind)) {
                let h = (v.unix - s.from as f64) / 3600.0;
                if (0.0..HOURS).contains(&h) {
                    bars[bins - 1 - (h / HOURS * bins as f64) as usize][k] += 1.0;
                }
            }
        }
        let top = bars.iter().map(|b| b[0] + b[1]).fold(4.0, f32::max);
        let w = track.width() / bins as f32;
        for (i, b) in bars.iter().enumerate() {
            let past = track.left() + w * (i as f32 + 0.5) <= x_of(v.t);
            let mut y = track.bottom();
            for (n, l) in b.iter().zip([IntelLayer::News, IntelLayer::Alerts]) {
                let h = n / top * (track.height() - 12.0);
                if h > 0.0 {
                    p.rect_filled(Rect::from_min_max(pos2(track.left() + w * i as f32 + 1.0, y - h), pos2(track.left() + w * (i + 1) as f32 - 1.0, y)), CornerRadius::ZERO, with_alpha(color(l), if past { 170 } else { 60 }));
                    y -= h;
                }
            }
        }
        for q in v.quakes.data.iter() {
            let x = x_of(q.time as f64);
            if x >= track.left() {
                let c = color(IntelLayer::Quakes);
                p.circle_filled(pos2(x, track.top() + 6.0), (q.mag as f32 - 1.5).clamp(1.2, 5.5), if q.time as f64 <= v.t { c } else { with_alpha(c, 70) });
            }
        }
        p.line_segment([track.left_bottom(), track.right_bottom()], Stroke::new(1.0_f32, card_border()));
        let ink = FontId::proportional(9.5);
        let hours: &[i32] = if track.width() < 260.0 { &[24, 12] } else { &[24, 18, 12, 6] };
        for h in hours {
            let t = v.unix - *h as f64 * 3600.0;
            let x = x_of(t);
            p.line_segment([pos2(x, track.bottom()), pos2(x, track.bottom() + 3.0)], Stroke::new(1.0_f32, text_faint()));
            p.text(pos2(x, track.bottom() + 8.0), if *h == 24 { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER }, local(t, "%H:%M"), ink.clone(), text_dim());
        }
        p.text(pos2(track.right(), track.bottom() + 8.0), Align2::RIGHT_CENTER, "Now", ink, text_dim());

        let drag = ui.interact(track.expand2(vec2(6.0, 8.0)), ui.id().with("intel_scrub"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        name_field(&drag, "Time shown. The left and right arrows move it by half an hour.");
        keep_arrows(ui, &drag);
        if drag.has_focus() {
            let step = ui.input(|i| i.num_presses(egui::Key::ArrowLeft) as f64 - i.num_presses(egui::Key::ArrowRight) as f64) * 0.5;
            if step != 0.0 {
                self.intel_ui.x.back = (self.intel_ui.x.back + step).clamp(0.0, HOURS);
                self.intel_ui.x.playing = false;
            }
        }
        if let Some(at) = drag.interact_pointer_pos().filter(|_| drag.dragged() || drag.clicked()) {
            let back = ((track.right() - at.x) / track.width()) as f64 * HOURS;
            let x = &mut self.intel_ui.x;
            x.back = if back < 0.12 { 0.0 } else { back.min(HOURS) };
            x.playing = false;
        }
        let x = x_of(v.t);
        p.line_segment([pos2(x, track.top() - 4.0), pos2(x, track.bottom())], Stroke::new(2.0_f32, accent()));
        p.circle(pos2(x, track.top() - 3.0), 5.0, accent(), Stroke::new(1.5_f32, Color32::WHITE));

        let side = Rect::from_min_max(pos2(r.right() - label_w, r.top()), r.right_bottom());
        if v.live {
            p.circle_filled(pos2(side.left() + 12.0, side.center().y - 8.0), 4.0, good());
            p.text(pos2(side.left() + 21.0, side.center().y - 8.0), Align2::LEFT_CENTER, "Live", FontId::proportional(14.0), text());
            p.text(pos2(side.left() + 8.0, side.center().y + 9.0), Align2::LEFT_CENTER, local(v.unix, "%H:%M:%S"), FontId::proportional(11.0), text_dim());
        } else {
            p.text(pos2(side.left() + 8.0, side.center().y - 15.0), Align2::LEFT_CENTER, local(v.t, "%a %H:%M"), FontId::proportional(14.0), text());
            let g = Rect::from_min_size(pos2(side.left() + 6.0, side.center().y - 2.0), vec2(74.0, 22.0));
            let go = ui.interact(g, ui.id().with("intel_go_live"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            go.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Go live"));
            p.rect_filled(g, CornerRadius::same(5), if go.hovered() { with_alpha(accent(), 110) } else { with_alpha(accent(), 60) });
            p.text(g.center(), Align2::CENTER_CENTER, "Go live", FontId::proportional(11.5), text());
            if go.clicked() {
                self.intel_ui.x.back = 0.0;
                self.intel_ui.x.playing = false;
            }
        }
    }

    pub(crate) fn intel_play(&mut self) {
        let x = &mut self.intel_ui.x;
        x.playing = !x.playing;
        if x.playing && x.live() {
            x.back = HOURS;
        }
    }

    // ------------------------------------------------------------ watch zones

    /// Looks for new things inside the watch zones. Runs on every page, a few times a minute.
    pub(crate) fn intel_watch(&mut self) {
        let x = &mut self.intel_ui.x;
        if self.p.settings.intel_zones.is_empty() || x.last_watch.is_some_and(|t| t.elapsed().as_secs() < 5) {
            return;
        }
        x.last_watch = Some(Instant::now());
        let zones = self.p.settings.intel_zones.clone();
        let mut news = vec![];
        for l in WATCHABLE {
            if !zones.iter().any(|z| z.watch.iter().any(|k| k == l.key())) {
                continue;
            }
            // (id, title, distance to a place)
            type Found = (String, String, Box<dyn Fn(f64, f64) -> f64>);
            let (at, list): (i64, Vec<Found>) = if l == IntelLayer::Quakes {
                let f = &self.intel_ui.quakes[0];
                intel::refresh_quakes(f, QuakeWindow::Day);
                let s = snapshot(f);
                (s.at, s.data.iter().map(|q| { let (la, lo) = (q.lat, q.lon); (q.id.clone(), format!("Earthquake, M{:.1} {}", q.mag, q.place), Box::new(move |a, b| haversine_km(a, b, la, lo)) as Box<dyn Fn(f64, f64) -> f64>) }).collect())
            } else {
                let f = self.intel_ui.x.feed(l);
                match l {
                    IntelLayer::Disasters => feeds::refresh_disasters(&f),
                    IntelLayer::Alerts => feeds::refresh_alerts(&f),
                    _ => feeds::refresh_military(&f),
                }
                let s = snapshot(&f);
                let list = s.data.iter().filter(|s| s.level > 0 || l == IntelLayer::Military).map(|s| { let c = s.clone(); (s.id.clone(), format!("{}: {}", s.kind, s.title), Box::new(move |a, b| km_to_spot(a, b, &c)) as Box<dyn Fn(f64, f64) -> f64>) }).collect();
                (s.at, list)
            };
            if at == 0 {
                continue;
            }
            for z in zones.iter().filter(|z| z.watch.iter().any(|k| k == l.key())) {
                let inside: Vec<(String, String)> = list.iter().filter(|f| (f.2)(z.lat, z.lon) <= z.km).map(|f| (f.0.clone(), f.1.clone())).collect();
                news.extend(note_new(&mut self.intel_ui.x.told, &format!("{}{}", zone_key(z), l.key()), inside).into_iter().map(|t| (z.name.clone(), t)));
            }
        }
        // A burst becomes one notice, so that it can't flood the desktop.
        for (zone, n) in news.iter().fold(HashMap::<String, Vec<&String>>::new(), |mut m, (z, t)| {
            m.entry(z.clone()).or_default().push(t);
            m
        }) {
            let title = format!("New in {}", feeds::plain_text(&zone));
            let mut body = n.iter().take(3).map(|t| feeds::plain_text(t)).collect::<Vec<_>>().join(". ");
            if n.len() > 3 {
                body += &format!(". And {} more", n.len() - 3);
            }
            self.p.push(NoticeKind::Alert, &title, &body, Some("intel"));
            if self.shot.is_none() {
                crate::monitor::notify(&title, &body);
            }
            self.dirty = true;
        }
    }
}

pub const WATCHABLE: [IntelLayer; 4] = [IntelLayer::Quakes, IntelLayer::Disasters, IntelLayer::Alerts, IntelLayer::Military];

fn zone_key(z: &IntelZone) -> String {
    format!("{:.4},{:.4},{:.0}|", z.lat, z.lon, z.km)
}

/// Titles of things not seen before under `key`. The first look only takes note of what is there.
fn note_new(told: &mut HashMap<String, HashSet<String>>, key: &str, now: Vec<(String, String)>) -> Vec<String> {
    match told.get_mut(key) {
        None => {
            told.insert(key.into(), now.into_iter().map(|n| n.0).collect());
            vec![]
        }
        Some(seen) => now.into_iter().filter(|n| seen.insert(n.0.clone())).map(|n| n.1).collect(),
    }
}

pub fn local(t: f64, f: &str) -> String {
    chrono::DateTime::from_timestamp(t as i64, 0).map(|d| d.with_timezone(&chrono::Local).format(f).to_string()).unwrap_or_default()
}

pub fn nearest_city(lat: f64, lon: f64) -> String {
    crate::map_view::places()
        .iter()
        .filter(|p| p.min_zoom < 6.5 && (p.lat - lat).abs() < 6.0)
        .map(|p| (haversine_km(lat, lon, p.lat, p.lon), p.name))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|p| p.0 < 400.0)
        .map_or_else(|| crate::ui_intel::coords(lat, lon), |p| p.1.to_string())
}

pub fn draw_zones(frame: &MapFrame, zones: &[IntelZone], dark: bool) {
    let c = if dark { Color32::from_rgb(140, 200, 255) } else { accent() };
    let half = (frame.proj.scale / 2.0) as f32;
    for z in zones {
        let pts: Vec<Pos2> = intel::ground_circle(z.lat, z.lon, z.km).iter().map(|p| frame.proj.to_screen(p.0, p.1)).collect();
        for part in pts.chunk_by(|a, b| (a.x - b.x).abs() < half) {
            frame.painter.extend(Shape::dashed_line(part, Stroke::new(1.5_f32, c), 6.0, 5.0));
        }
        if let Some(top) = pts.iter().min_by(|a, b| a.y.total_cmp(&b.y)).filter(|p| frame.proj.rect.contains(**p)) {
            map_text(frame, *top + vec2(0.0, -3.0), Align2::CENTER_BOTTOM, &z.name, 11.0, c, dark);
        }
    }
}

pub fn draw_measure(frame: &MapFrame, pts: &[(f64, f64)], dark: bool) {
    let c = if dark { Color32::WHITE } else { Color32::from_rgb(20, 24, 34) };
    let mut sum = 0.0;
    for w in pts.windows(2) {
        draw_path(frame, &crate::map_view::great_circle(w[0], w[1], 48), Stroke::new(2.0_f32, c));
        sum += haversine_km(w[0].0, w[0].1, w[1].0, w[1].1);
    }
    for p in pts {
        frame.painter.circle(frame.proj.to_screen(p.0, p.1), 4.0, accent(), Stroke::new(1.5_f32, c));
    }
    if let (Some(l), true) = (pts.last(), sum > 0.0) {
        map_text(frame, frame.proj.to_screen(l.0, l.1) + vec2(9.0, 0.0), Align2::LEFT_CENTER, &km_mi(sum), 13.0, c, dark);
    }
}

pub fn draw_pic(x: &mut Extras, ui: &mut egui::Ui, url: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.62), Sense::hover());
    x.pics.draw(ui, r, url);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(t: &[Tri]) -> f64 {
        t.iter().map(|t| ((t[1].0 - t[0].0) * (t[2].1 - t[0].1) - (t[1].1 - t[0].1) * (t[2].0 - t[0].0)).abs() / 2.0).sum()
    }

    #[test]
    fn areas_split_into_triangles() {
        // An L shape, both ways round, closed and with an extra point on a straight side.
        let mut l = vec![(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0), (0.0, 0.0)];
        assert!((area(&triangulate(&l)) - 3.0).abs() < 1e-9);
        l.reverse();
        assert!((area(&triangulate(&l)) - 3.0).abs() < 1e-9);
        assert!(triangulate(&[(0.0, 0.0), (1.0, 1.0)]).is_empty());
        // A bow tie crosses itself. It must end, whatever it returns.
        let _ = triangulate(&[(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 2.0)]);
        let round: Vec<(f64, f64)> = (0..2000).map(|i| (i as f64 / 2000.0 * std::f64::consts::TAU).sin_cos()).collect();
        assert!((area(&triangulate(&round)) - std::f64::consts::PI).abs() < 0.01);
    }

    #[test]
    fn offline_cards_are_spotted() {
        let mut img = image::RgbaImage::from_pixel(320, 240, image::Rgba([255, 255, 255, 255]));
        assert!(is_notice(&img));
        for (i, p) in img.pixels_mut().enumerate() {
            let v = 200 + (i * 7919 % 41) as u8;
            *p = image::Rgba([v, v, v, 255]);
        }
        assert!(!is_notice(&img), "fog is not a notice");
    }

    #[test]
    fn distances_to_lines_and_areas() {
        assert!((km_to_line(1.0, 0.5, &[[0.0, 0.0], [1.0, 0.0]]) - 110.57).abs() < 0.1);
        assert!(km_to_line(0.0, 179.9, &[[179.8, 1.0], [-179.8, 1.0]]) < 111.0, "a line across the date line");
        let mut s = Spot::new(IntelLayer::Alerts, "a", "", "", 5.0, 5.0);
        (s.filled, s.shape) = (true, vec![vec![(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)]]);
        assert_eq!(km_to_spot(9.0, 9.0, &s), 0.0);
        assert!(km_to_spot(11.0, 10.0, &s) < 120.0);
    }

    #[test]
    fn zones_only_tell_what_is_new() {
        let mut told = HashMap::new();
        let n = |ids: &[&str]| ids.iter().map(|i| (i.to_string(), format!("t{i}"))).collect::<Vec<_>>();
        assert!(note_new(&mut told, "z", n(&["a", "b"])).is_empty(), "the first look stays quiet");
        assert_eq!(note_new(&mut told, "z", n(&["a", "c"])), ["tc"]);
        assert!(note_new(&mut told, "z", n(&["b", "c"])).is_empty());
    }

    #[test]
    fn briefing_ranks_and_spreads() {
        let mut v = View::empty(10_000.0);
        let mut spots = vec![];
        for i in 0..9 {
            let mut s = Spot::new(IntelLayer::News, i.to_string(), "Reports of armed violence", format!("n{i}"), 1.0, 1.0);
            (s.level, s.from) = (3, 100 + i);
            spots.push(s);
        }
        let mut d = Spot::new(IntelLayer::Disasters, "d", "Flood", "flood", 1.0, 1.0);
        (d.level, d.from) = (2, 5_000);
        let mut later = d.clone();
        (later.title, later.from) = ("later".into(), 20_000);
        v.spots = vec![(IntelLayer::News, intel::Feed { data: Arc::new(spots), ..Default::default() }), (IntelLayer::Disasters, intel::Feed { data: Arc::new(vec![d, later]), ..Default::default() })];
        let b = briefing(&v, &HashSet::new(), None);
        assert_eq!(b.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["n8", "n7", "n6", "n5", "flood"]);
        assert_eq!(headline(&v), "9 news reports and 1 disaster.");
    }

    #[test]
    fn time_bar_plays_to_the_present() {
        let mut x = Extras { back: HOURS, playing: true, ..Default::default() };
        x.tick(PLAY_SECS / 2.0);
        assert!((x.back - HOURS / 2.0).abs() < 1e-9 && x.playing);
        x.tick(PLAY_SECS);
        assert!(x.live() && !x.playing);
    }
}
