//! Reusable slippy map: pan, smooth zoom, tiles, labels and projection.
//!
//! The "Night" and "Day" styles are drawn on this computer from public-domain Natural Earth data
//! (see `assets/map/build_map_data.py`), so they need no tile server and work offline. The other
//! styles use USGS National Map tiles, which are also public domain.
//!
//! Using it from a page:
//!
//! ```ignore
//! let frame = self.my_map.show(ui, rect);            // draws the base map, handles pan and zoom
//! self.my_map.draw_tiles(&frame, 0.7, 300, 9, |z, x, y| Some(format!("https://…/{z}/{x}/{y}.png")));
//! draw_path(&frame, &[(31.0, -97.7), (32.9, -97.0)], stroke);
//! self.my_map.draw_labels(&frame, &mut taken);       // cities, skipping anything in `taken`
//! let p = frame.proj.to_screen(lat, lon);            // place your own markers
//! if frame.response.clicked() { … }
//! map_controls(ui, &mut self.my_map, &frame, right_inset, "data credit");
//! ```
//!
//! Panels placed over the map should call [`shield`] so that the map ignores the pointer there.

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MIN_ZOOM: f64 = 2.0;
pub const MAX_ZOOM: f64 = 13.0;
const TILE_PT: f64 = 256.0;
/// Locally drawn tiles are rendered at twice their size so that they stay sharp on dense screens.
const VECTOR_PX: usize = 512;
const MAX_TEXTURES: usize = 180;

// ------------------------------------------------------------ projection

/// Web Mercator, normalised so that the whole world is 0..1 on both axes.
pub fn mercator(lat: f64, lon: f64) -> (f64, f64) {
    let r = lat.clamp(-85.0511, 85.0511).to_radians();
    ((lon + 180.0) / 360.0, (1.0 - (r.tan() + 1.0 / r.cos()).ln() / PI) / 2.0)
}

pub fn inverse_mercator(x: f64, y: f64) -> (f64, f64) {
    let lon = (x * 360.0 - 180.0 + 180.0).rem_euclid(360.0) - 180.0;
    ((PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees(), lon)
}

#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub rect: Rect,
    pub cx: f64,
    pub cy: f64,
    /// Screen points per world width.
    pub scale: f64,
}

impl Projection {
    /// Screen position of a place, on whichever copy of the world is nearest the centre.
    pub fn to_screen(&self, lat: f64, lon: f64) -> Pos2 {
        let (x, y) = mercator(lat, lon);
        let mut dx = x - self.cx;
        dx -= dx.round();
        let c = self.rect.center();
        pos2(c.x + (dx * self.scale) as f32, c.y + ((y - self.cy) * self.scale) as f32)
    }

    /// Like [`to_screen`](Self::to_screen) but without wrapping: `world` 0 is the copy that spans
    /// longitude -180..180 around the centre's own world, 1 the copy to its right, and so on. For
    /// shapes wider than half the world, such as the night side, draw one per [`worlds`](Self::worlds).
    pub fn to_screen_in(&self, world: i32, lat: f64, lon: f64) -> Pos2 {
        let (x, y) = mercator(lat, lon);
        let c = self.rect.center();
        pos2(c.x + ((x + world as f64 - self.cx) * self.scale) as f32, c.y + ((y - self.cy) * self.scale) as f32)
    }

    /// The copies of the world that are in view.
    pub fn worlds(&self) -> std::ops::RangeInclusive<i32> {
        let half = self.rect.width() as f64 / 2.0 / self.scale;
        (self.cx - half).floor() as i32..=(self.cx + half).floor() as i32
    }

    pub fn to_geo(&self, p: Pos2) -> (f64, f64) {
        let c = self.rect.center();
        inverse_mercator(self.cx + (p.x - c.x) as f64 / self.scale, self.cy + (p.y - c.y) as f64 / self.scale)
    }

    pub fn meters_per_point(&self) -> f64 {
        let (lat, _) = inverse_mercator(self.cx, self.cy);
        40_075_016.686 * lat.to_radians().cos() / self.scale
    }

    /// Visible latitude range `(south, north)`.
    pub fn lat_range(&self) -> (f64, f64) {
        (self.to_geo(self.rect.left_bottom()).0, self.to_geo(self.rect.left_top()).0)
    }

    /// Visible longitude span in degrees, at most 360.
    pub fn lon_span(&self) -> f64 {
        (self.rect.width() as f64 / self.scale * 360.0).min(360.0)
    }
}

/// Points along the great circle between two places, for drawing routes.
pub fn great_circle(a: (f64, f64), b: (f64, f64), steps: usize) -> Vec<(f64, f64)> {
    let v = |(lat, lon): (f64, f64)| {
        let (la, lo) = (lat.to_radians(), lon.to_radians());
        [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
    };
    let (p, q) = (v(a), v(b));
    let w = (p[0] * q[0] + p[1] * q[1] + p[2] * q[2]).clamp(-1.0, 1.0).acos();
    if w < 1e-6 || (PI - w) < 1e-6 {
        return vec![a, b];
    }
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let (s0, s1) = (((1.0 - t) * w).sin() / w.sin(), (t * w).sin() / w.sin());
            let r = [0, 1, 2].map(|k| s0 * p[k] + s1 * q[k]);
            (r[2].atan2((r[0] * r[0] + r[1] * r[1]).sqrt()).to_degrees(), r[1].atan2(r[0]).to_degrees())
        })
        .collect()
}

/// Draws a line through `(lat, lon)` points, breaking it where it wraps around the world.
pub fn draw_path(frame: &MapFrame, pts: &[(f64, f64)], stroke: Stroke) {
    let half = (frame.proj.scale / 2.0) as f32;
    let mut run: Vec<Pos2> = Vec::new();
    for &(la, lo) in pts {
        let p = frame.proj.to_screen(la, lo);
        if run.last().is_some_and(|l| (l.x - p.x).abs() > half) {
            frame.painter.add(Shape::line(std::mem::take(&mut run), stroke));
        }
        run.push(p);
    }
    if run.len() > 1 {
        frame.painter.add(Shape::line(run, stroke));
    }
}

// ------------------------------------------------------------ embedded map data

struct GeoPath {
    pts: Vec<(f64, f64)>,
    min: (f64, f64),
    max: (f64, f64),
}

struct World {
    /// Land, lakes, country borders, state and province borders.
    layers: [Vec<GeoPath>; 4],
}

pub struct Place {
    pub min_zoom: f64,
    pub lat: f64,
    pub lon: f64,
    pub name: &'static str,
}

pub struct Airport {
    /// `L` large, `M` with scheduled flights, `S` the rest.
    pub size: char,
    pub iata: &'static str,
    pub icao: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub name: &'static str,
    pub city: &'static str,
    pub country: &'static str,
}

fn parse_world(b: &[u8]) -> Option<World> {
    struct Rd<'a>(&'a [u8]);
    impl Rd<'_> {
        fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
            let (a, rest) = self.0.split_at_checked(N)?;
            self.0 = rest;
            a.try_into().ok()
        }
    }
    let mut r = Rd(b);
    if &r.take::<4>()? != b"NCW1" {
        return None;
    }
    let mut layers: [Vec<GeoPath>; 4] = Default::default();
    for layer in &mut layers {
        for _ in 0..u32::from_le_bytes(r.take()?) {
            let n = u32::from_le_bytes(r.take()?);
            let mut lon = i32::from_le_bytes(r.take()?);
            let mut lat = i32::from_le_bytes(r.take()?);
            let mut p = GeoPath { pts: Vec::with_capacity(n as usize), min: (9.0, 9.0), max: (-9.0, -9.0) };
            for i in 0..n {
                if i > 0 {
                    lon += i16::from_le_bytes(r.take()?) as i32;
                    lat += i16::from_le_bytes(r.take()?) as i32;
                }
                let m = mercator(lat as f64 / 1e4, lon as f64 / 1e4);
                p.min = (p.min.0.min(m.0), p.min.1.min(m.1));
                p.max = (p.max.0.max(m.0), p.max.1.max(m.1));
                p.pts.push(m);
            }
            layer.push(p);
        }
    }
    Some(World { layers })
}

fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| parse_world(include_bytes!("../assets/map/world.bin")).unwrap_or(World { layers: Default::default() }))
}

/// Cities, most important first.
pub fn places() -> &'static [Place] {
    static P: OnceLock<Vec<Place>> = OnceLock::new();
    P.get_or_init(|| {
        include_str!("../assets/map/places.tsv")
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                Some(Place { min_zoom: f.next()?.parse().ok()?, lat: f.next()?.parse().ok()?, lon: f.next()?.parse().ok()?, name: f.next()? })
            })
            .collect()
    })
}

/// Airports that have an IATA code, largest first.
pub fn airports() -> &'static [Airport] {
    static A: OnceLock<Vec<Airport>> = OnceLock::new();
    A.get_or_init(|| {
        include_str!("../assets/map/airports.tsv")
            .lines()
            .filter_map(|l| {
                let f: Vec<&'static str> = l.split('\t').collect();
                let [size, iata, icao, lat, lon, name, city, country] = f[..] else { return None };
                Some(Airport { size: size.chars().next()?, iata, icao, lat: lat.parse().ok()?, lon: lon.parse().ok()?, name, city, country })
            })
            .collect()
    })
}

// ------------------------------------------------------------ small software rasteriser

/// Antialiased polygon and line drawing into an RGBA image. Used for tiles and marker icons.
pub struct Raster {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Color32>,
}

impl Raster {
    pub fn new(w: usize, h: usize, fill: Color32) -> Self {
        Self { w, h, px: vec![fill; w * h] }
    }

    fn composite(&mut self, mask: &[f32], c: Color32) {
        // Color32 is premultiplied, so "over" is a plain weighted sum.
        for (d, &m) in self.px.iter_mut().zip(mask) {
            if m <= 0.002 {
                continue;
            }
            let m = m.min(1.0);
            let keep = 1.0 - m * c.a() as f32 / 255.0;
            let mix = |s: u8, d: u8| (s as f32 * m + d as f32 * keep + 0.5) as u8;
            *d = Color32::from_rgba_premultiplied(mix(c.r(), d.r()), mix(c.g(), d.g()), mix(c.b(), d.b()), mix(c.a(), d.a()));
        }
    }

    /// Even-odd fill of all rings together.
    pub fn fill(&mut self, rings: &[Vec<(f32, f32)>], c: Color32) {
        const SUB: usize = 4;
        let mut rows: Vec<Vec<f32>> = vec![Vec::new(); self.h * SUB];
        for ring in rings {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let (t, b) = if a.1 < b.1 { (a, b) } else { (b, a) };
                if t.1 == b.1 {
                    continue;
                }
                // Sub-row k samples y = (k + 0.5) / SUB.
                let k0 = (t.1 * SUB as f32 - 0.5).ceil().max(0.0) as usize;
                let k1 = (b.1 * SUB as f32 - 0.5).ceil().clamp(0.0, rows.len() as f32) as usize;
                for (k, row) in rows.iter_mut().enumerate().take(k1).skip(k0) {
                    let y = (k as f32 + 0.5) / SUB as f32;
                    row.push(t.0 + (b.0 - t.0) * (y - t.1) / (b.1 - t.1));
                }
            }
        }
        let mut mask = vec![0.0f32; self.w * self.h];
        for (k, row) in rows.iter_mut().enumerate() {
            row.sort_by(f32::total_cmp);
            let line = &mut mask[(k / SUB) * self.w..(k / SUB + 1) * self.w];
            for s in row.chunks_exact(2) {
                let (x0, x1) = (s[0].clamp(0.0, self.w as f32), s[1].clamp(0.0, self.w as f32));
                if x1 <= x0 {
                    continue;
                }
                let (i0, i1) = (x0 as usize, (x1.ceil() as usize).min(self.w));
                for (i, m) in line.iter_mut().enumerate().take(i1).skip(i0) {
                    *m += (x1.min(i as f32 + 1.0) - x0.max(i as f32)) / SUB as f32;
                }
            }
        }
        self.composite(&mask, c);
    }

    /// Strokes open paths. Overlapping segments don't darken each other.
    pub fn stroke(&mut self, paths: &[Vec<(f32, f32)>], width: f32, c: Color32) {
        let mut mask = vec![0.0f32; self.w * self.h];
        let r = width / 2.0 + 0.5;
        for path in paths {
            for s in path.windows(2) {
                let (a, b) = (s[0], s[1]);
                let (x0, x1) = (a.0.min(b.0) - r, a.0.max(b.0) + r);
                let (y0, y1) = (a.1.min(b.1) - r, a.1.max(b.1) + r);
                if x1 < 0.0 || y1 < 0.0 || x0 > self.w as f32 || y0 > self.h as f32 {
                    continue;
                }
                let d = (b.0 - a.0, b.1 - a.1);
                let len2 = d.0 * d.0 + d.1 * d.1;
                for y in y0.max(0.0) as usize..(y1.ceil() as usize).min(self.h) {
                    let py = y as f32 + 0.5;
                    // Only the part of the row that the segment can reach.
                    let (mut rx0, mut rx1) = (x0, x1);
                    if d.1.abs() > 1.0 {
                        let slope = d.0 / d.1;
                        let xm = a.0 + (py - a.1) * slope;
                        let reach = r * (1.0 + slope * slope).sqrt();
                        rx0 = rx0.max(xm - reach);
                        rx1 = rx1.min(xm + reach);
                    }
                    for x in rx0.max(0.0) as usize..(rx1.max(0.0).ceil() as usize).min(self.w) {
                        let (qx, qy) = (x as f32 + 0.5 - a.0, py - a.1);
                        let t = if len2 > 0.0 { ((qx * d.0 + qy * d.1) / len2).clamp(0.0, 1.0) } else { 0.0 };
                        let dist = ((qx - t * d.0).powi(2) + (qy - t * d.1).powi(2)).sqrt();
                        let m = &mut mask[y * self.w + x];
                        *m = m.max((r - dist).clamp(0.0, 1.0));
                    }
                }
            }
        }
        self.composite(&mask, c);
    }

    pub fn into_image(self) -> egui::ColorImage {
        egui::ColorImage { size: [self.w, self.h], pixels: self.px }
    }
}

struct Ink {
    sea: Color32,
    land: Color32,
    coast: Color32,
    border: Color32,
    state: Color32,
}

fn ink(night: bool) -> Ink {
    let c = Color32::from_rgb;
    if night {
        Ink { sea: c(12, 18, 29), land: c(27, 35, 48), coast: c(62, 84, 108), border: c(92, 110, 134), state: c(58, 72, 93) }
    } else {
        Ink { sea: c(201, 221, 234), land: c(246, 244, 238), coast: c(139, 172, 194), border: c(140, 138, 150), state: c(208, 205, 200) }
    }
}

/// Draws one tile of the built-in map.
fn vector_tile(night: bool, z: u8, x: i64, y: i64) -> egui::ColorImage {
    let k = ink(night);
    let n = (1u64 << z) as f64;
    let s = VECTOR_PX as f64;
    let (ox, oy) = (x as f64 / n, y as f64 / n);
    let pad = 4.0 / s / n;
    let near = |p: &&GeoPath| p.max.0 >= ox - pad && p.min.0 <= ox + 1.0 / n + pad && p.max.1 >= oy - pad && p.min.1 <= oy + 1.0 / n + pad;
    let local = |layer: usize| -> Vec<Vec<(f32, f32)>> {
        world().layers[layer].iter().filter(near).map(|p| p.pts.iter().map(|m| (((m.0 - ox) * n * s) as f32, ((m.1 - oy) * n * s) as f32)).collect()).collect()
    };
    let mut r = Raster::new(VECTOR_PX, VECTOR_PX, k.sea);
    let land = local(0);
    let lakes = local(1);
    r.fill(&land, k.land);
    r.fill(&lakes, k.sea);
    // Shapes that cross the date line are cut there. The cut isn't a coast, so it isn't drawn.
    let (w, e) = ((-ox * n * s) as f32, ((1.0 - ox) * n * s) as f32);
    let cut = |a: (f32, f32), b: (f32, f32)| [w, e].iter().any(|&m| (a.0 - m).abs() < 0.5 && (b.0 - m).abs() < 0.5);
    let mut coast = Vec::new();
    for ring in &land {
        let mut run = vec![ring[0]];
        for s in ring.windows(2) {
            if cut(s[0], s[1]) {
                coast.push(std::mem::take(&mut run));
            }
            run.push(s[1]);
        }
        coast.push(run);
    }
    coast.extend(lakes);
    if z >= 3 {
        r.stroke(&local(3), 1.4, k.state);
    }
    r.stroke(&coast, 1.6, k.coast);
    r.stroke(&local(2), 2.0, k.border);
    r.into_image()
}

// ------------------------------------------------------------ tile loading

type Loaded = (String, Option<egui::ColorImage>);

#[derive(Default)]
struct Queue {
    jobs: Vec<String>,
    done: Vec<Loaded>,
    closed: bool,
}

/// Loads tiles on a few worker threads and keeps the most recent ones as textures.
/// Keys are URLs, or `vector:<night|day>/<z>/<x>/<y>` for tiles drawn here.
struct TileStore {
    q: Arc<(Mutex<Queue>, Condvar)>,
    started: bool,
    tex: HashMap<String, (egui::TextureHandle, u64, Instant)>,
    pending: HashSet<String>,
    failed: HashMap<String, Instant>,
    tick: u64,
}

impl Default for TileStore {
    fn default() -> Self {
        Self { q: Default::default(), started: false, tex: HashMap::new(), pending: HashSet::new(), failed: HashMap::new(), tick: 0 }
    }
}

impl Drop for TileStore {
    fn drop(&mut self) {
        if let Ok(mut q) = self.q.0.lock() {
            q.closed = true;
        }
        self.q.1.notify_all();
    }
}

fn load_tile(agent: &ureq::Agent, key: &str) -> Option<egui::ColorImage> {
    if let Some(v) = key.strip_prefix("vector:") {
        let mut f = v.split('/');
        let night = f.next()? == "night";
        return Some(vector_tile(night, f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?.parse().ok()?));
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    agent.get(key).call().ok()?.into_reader().take(4 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

impl TileStore {
    fn start(&mut self, ctx: &egui::Context) {
        self.started = true;
        for _ in 0..4 {
            let (q, ctx) = (self.q.clone(), ctx.clone());
            std::thread::spawn(move || {
                let agent = crate::weather_pro::agent();
                loop {
                    let key = {
                        let Ok(mut g) = q.0.lock() else { return };
                        loop {
                            if g.closed {
                                return;
                            }
                            // Newest first: that's what is on screen now.
                            if let Some(k) = g.jobs.pop() {
                                break k;
                            }
                            g = match q.1.wait(g) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                    };
                    let img = load_tile(&agent, &key);
                    if let Ok(mut g) = q.0.lock() {
                        g.done.push((key, img));
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    /// Call once per frame: uploads finished tiles and drops old ones.
    fn begin(&mut self, ctx: &egui::Context) {
        if !self.started {
            self.start(ctx);
        }
        self.tick += 1;
        let done = self.q.0.lock().map(|mut g| std::mem::take(&mut g.done)).unwrap_or_default();
        for (key, img) in done {
            self.pending.remove(&key);
            match img {
                Some(img) => {
                    let t = ctx.load_texture(&key, img, egui::TextureOptions::LINEAR);
                    self.tex.insert(key, (t, self.tick, Instant::now()));
                }
                None => {
                    self.failed.insert(key, Instant::now());
                }
            }
        }
        if self.tex.len() > MAX_TEXTURES {
            let mut ages: Vec<u64> = self.tex.values().map(|t| t.1).collect();
            ages.sort_unstable();
            // Never drop what was drawn in the last couple of frames.
            let cutoff = ages[self.tex.len() / 3].min(self.tick.saturating_sub(3));
            self.tex.retain(|_, t| t.1 > cutoff);
        }
        self.failed.retain(|_, t| t.elapsed() < Duration::from_secs(60));
    }

    fn cached(&mut self, key: &str) -> Option<egui::TextureId> {
        let tick = self.tick;
        self.tex.get_mut(key).map(|t| {
            t.1 = tick;
            t.0.id()
        })
    }

    /// The tile if it's loaded. Otherwise asks for it. Tiles older than `ttl` are fetched again
    /// while the old one stays on screen.
    fn get(&mut self, key: &str, ttl: Option<Duration>) -> Option<egui::TextureId> {
        let have = self.cached(key);
        let stale = match (self.tex.get(key), ttl) {
            (Some(t), Some(ttl)) => t.2.elapsed() > ttl,
            (Some(_), None) => false,
            (None, _) => true,
        };
        if stale && !self.failed.contains_key(key) && self.pending.insert(key.to_string()) {
            if let Ok(mut g) = self.q.0.lock() {
                g.jobs.push(key.to_string());
                // Tiles that scrolled away before they loaded aren't worth fetching.
                if g.jobs.len() > 120 {
                    for k in g.jobs.drain(..40) {
                        self.pending.remove(&k);
                    }
                }
            }
            self.q.1.notify_one();
        }
        have
    }
}

// ------------------------------------------------------------ the map

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapStyle {
    Night,
    Day,
    Satellite,
    Topo,
}

impl MapStyle {
    pub const ALL: [MapStyle; 4] = [MapStyle::Night, MapStyle::Day, MapStyle::Satellite, MapStyle::Topo];

    pub fn label(self) -> &'static str {
        match self {
            MapStyle::Night => "Night",
            MapStyle::Day => "Day",
            MapStyle::Satellite => "Satellite",
            MapStyle::Topo => "Terrain",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            MapStyle::Night | MapStyle::Day => "Drawn on your computer. Works offline.",
            MapStyle::Satellite | MapStyle::Topo => "From the US Geological Survey. Close-up detail covers the United States.",
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, MapStyle::Night | MapStyle::Satellite)
    }

    pub fn credit(self) -> &'static str {
        match self {
            MapStyle::Night | MapStyle::Day => "Natural Earth",
            MapStyle::Satellite | MapStyle::Topo => "USGS The National Map",
        }
    }

    fn key(self, z: u8, x: i64, y: i64) -> String {
        match self {
            MapStyle::Night => format!("vector:night/{z}/{x}/{y}"),
            MapStyle::Day => format!("vector:day/{z}/{x}/{y}"),
            MapStyle::Satellite => format!("https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}"),
            MapStyle::Topo => format!("https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{x}"),
        }
    }
}

pub struct MapView {
    pub style: MapStyle,
    pub show_labels: bool,
    /// Centre in normalised Mercator, and zoom. Use [`MapView::jump`] and [`MapView::fly_to`].
    cx: f64,
    cy: f64,
    zoom: f64,
    zoom_goal: f64,
    /// Offset from the centre, in points, that stays put while zooming.
    anchor: egui::Vec2,
    pan_goal: Option<(f64, f64)>,
    /// True once the person has dragged the map, so that a page knows to stop following something.
    pub dragged: bool,
    tiles: TileStore,
}

/// One frame of the map: where things are, how it was clicked, and a painter clipped to it.
pub struct MapFrame {
    pub proj: Projection,
    pub zoom: f64,
    pub painter: egui::Painter,
    pub response: egui::Response,
}

impl MapView {
    pub fn new(lat: f64, lon: f64, zoom: f64) -> Self {
        let (cx, cy) = mercator(lat, lon);
        Self {
            style: MapStyle::Night,
            show_labels: true,
            cx,
            cy,
            zoom,
            zoom_goal: zoom,
            anchor: egui::Vec2::ZERO,
            pan_goal: None,
            dragged: false,
            tiles: TileStore::default(),
        }
    }

    pub fn center(&self) -> (f64, f64) {
        inverse_mercator(self.cx, self.cy)
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// Moves at once, for the first view of a page.
    pub fn jump(&mut self, lat: f64, lon: f64, zoom: f64) {
        (self.cx, self.cy) = mercator(lat, lon);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom_goal = self.zoom;
        self.pan_goal = None;
    }

    /// Glides to a place. `zoom` of `None` keeps the current zoom.
    pub fn fly_to(&mut self, lat: f64, lon: f64, zoom: Option<f64>) {
        self.pan_goal = Some(mercator(lat, lon));
        self.anchor = egui::Vec2::ZERO;
        if let Some(z) = zoom {
            self.zoom_goal = z.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    pub fn zoom_by(&mut self, d: f64) {
        self.anchor = egui::Vec2::ZERO;
        self.zoom_goal = (self.zoom_goal + d).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    fn scale(&self) -> f64 {
        TILE_PT * self.zoom.exp2()
    }

    fn handle_input(&mut self, ui: &egui::Ui, rect: Rect, resp: &egui::Response) {
        if resp.dragged() {
            let d = resp.drag_delta();
            if d != egui::Vec2::ZERO {
                self.cx -= d.x as f64 / self.scale();
                self.cy -= d.y as f64 / self.scale();
                self.pan_goal = None;
                self.dragged = true;
            }
        }
        if resp.hovered() {
            let (scroll, pinch, pointer) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos()));
            let dz = scroll as f64 / 160.0 + (pinch as f64).log2();
            if dz.abs() > 1e-4 {
                self.anchor = pointer.map(|p| p - rect.center()).unwrap_or_default();
                self.zoom_goal = (self.zoom_goal + dz).clamp(MIN_ZOOM, MAX_ZOOM);
            }
        }
        if response_wants_keys(ui, resp) {
            let mut pan = egui::Vec2::ZERO;
            let mut dz = 0.0;
            ui.input(|i| {
                use egui::Key::*;
                for (k, v) in [(ArrowLeft, vec2(-1.0, 0.0)), (ArrowRight, vec2(1.0, 0.0)), (ArrowUp, vec2(0.0, -1.0)), (ArrowDown, vec2(0.0, 1.0))] {
                    if i.key_pressed(k) {
                        pan += v * 120.0;
                    }
                }
                if i.key_pressed(Plus) || i.key_pressed(Equals) {
                    dz += 1.0;
                }
                if i.key_pressed(Minus) {
                    dz -= 1.0;
                }
            });
            if pan != egui::Vec2::ZERO {
                let from = self.pan_goal.unwrap_or((self.cx, self.cy));
                self.pan_goal = Some((from.0 + pan.x as f64 / self.scale(), from.1 + pan.y as f64 / self.scale()));
                self.dragged = true;
            }
            if dz != 0.0 {
                self.zoom_by(dz);
            }
        }
        if resp.double_clicked() {
            self.anchor = resp.interact_pointer_pos().map(|p| p - rect.center()).unwrap_or_default();
            self.zoom_goal = (self.zoom_goal.round() + 1.0).min(MAX_ZOOM);
        }
    }

    fn animate(&mut self, ctx: &egui::Context, rect: Rect) {
        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        let ease = if crate::theme::reduce_motion() { 1.0 } else { 1.0 - (-dt * 12.0).exp() };
        let mut moving = false;
        if (self.zoom_goal - self.zoom).abs() > 1e-3 {
            let before = self.scale();
            self.zoom += (self.zoom_goal - self.zoom) * ease;
            let after = self.scale();
            self.cx += self.anchor.x as f64 * (1.0 / before - 1.0 / after);
            self.cy += self.anchor.y as f64 * (1.0 / before - 1.0 / after);
            moving = true;
        } else {
            self.zoom = self.zoom_goal;
        }
        if let Some((gx, gy)) = self.pan_goal {
            let mut dx = gx - self.cx;
            dx -= dx.round();
            let dy = gy - self.cy;
            if dx.hypot(dy) * self.scale() < 0.5 {
                self.pan_goal = None;
                self.cx = gx;
                self.cy = gy;
            } else {
                self.cx += dx * ease;
                self.cy += dy * ease;
                moving = true;
            }
        }
        // Keep the poles at the edges of the view, and don't zoom out past one world height.
        let min_zoom = (rect.height() as f64 / TILE_PT).log2().max(MIN_ZOOM);
        self.zoom_goal = self.zoom_goal.max(min_zoom);
        self.zoom = self.zoom.max(min_zoom);
        let half = (rect.height() as f64 / self.scale() / 2.0).min(0.5);
        self.cy = self.cy.clamp(half, 1.0 - half);
        self.cx = self.cx.rem_euclid(1.0);
        if moving {
            ctx.request_repaint();
        }
    }

    /// Draws the base map in `rect` and handles panning and zooming.
    pub fn show(&mut self, ui: &mut egui::Ui, rect: Rect) -> MapFrame {
        let ctx = ui.ctx().clone();
        let response = ui.interact(rect, ui.id().with("map_view"), Sense::click_and_drag());
        crate::theme::name_field(&response, "Map. The arrow keys move it, plus and minus zoom.");
        crate::theme::keep_arrows(ui, &response);
        self.handle_input(ui, rect, &response);
        self.animate(&ctx, rect);
        self.tiles.begin(&ctx);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, ink(self.style.is_dark()).sea);
        let frame = MapFrame { proj: Projection { rect, cx: self.cx, cy: self.cy, scale: self.scale() }, zoom: self.zoom, painter, response };
        let style = self.style;
        self.draw_layer(&frame, Color32::WHITE, None, |z, x, y| Some(style.key(z, x, y)));
        if response_grabbing(&frame.response) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        frame
    }

    /// Draws an extra tile layer over the map, such as radar. `ttl_secs` is how long a tile stays
    /// current, and `max_zoom` is the closest zoom that the source serves.
    pub fn draw_tiles(&mut self, frame: &MapFrame, opacity: f32, ttl_secs: u64, max_zoom: u8, url: impl Fn(u8, i64, i64) -> Option<String>) {
        let tint = Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0));
        self.draw_layer(frame, tint, Some(Duration::from_secs(ttl_secs)), |z, x, y| if z > max_zoom { None } else { url(z, x, y) });
    }

    fn draw_layer(&mut self, frame: &MapFrame, tint: Color32, ttl: Option<Duration>, key: impl Fn(u8, i64, i64) -> Option<String>) {
        let p = &frame.proj;
        let z = frame.zoom.round().clamp(0.0, 16.0) as u8;
        let n = 1i64 << z;
        let size = p.scale / n as f64;
        let c = p.rect.center();
        let (hw, hh) = (p.rect.width() as f64 / 2.0 / size, p.rect.height() as f64 / 2.0 / size);
        let (tcx, tcy) = (p.cx * n as f64, p.cy * n as f64);
        for ty in ((tcy - hh).floor() as i64).max(0)..=((tcy + hh).floor() as i64).min(n - 1) {
            for tx in (tcx - hw).floor() as i64..=(tcx + hw).floor() as i64 {
                let min = pos2(c.x + ((tx as f64 - tcx) * size) as f32, c.y + ((ty as f64 - tcy) * size) as f32);
                let max = pos2(c.x + ((tx as f64 + 1.0 - tcx) * size) as f32, c.y + ((ty as f64 + 1.0 - tcy) * size) as f32);
                let wx = tx.rem_euclid(n);
                let mut uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                let mut tex = key(z, wx, ty).and_then(|k| self.tiles.get(&k, ttl));
                // Until it loads, or past the source's closest zoom, stretch a coarser tile.
                for up in 1..=4u8 {
                    if tex.is_some() || up > z {
                        break;
                    }
                    let f = 1i64 << up;
                    let Some(k) = key(z - up, wx / f, ty / f) else { continue };
                    let beyond_source = key(z - up + 1, wx * 2 / f, ty * 2 / f).is_none();
                    tex = if beyond_source { self.tiles.get(&k, ttl) } else { self.tiles.cached(&k) };
                    let s = 1.0 / f as f32;
                    uv = Rect::from_min_size(pos2((wx % f) as f32 * s, (ty % f) as f32 * s), vec2(s, s));
                }
                if let Some(t) = tex {
                    frame.painter.image(t, Rect::from_min_max(min, max), uv, tint);
                }
            }
        }
    }

    /// City names. `taken` holds areas to keep clear, and gains the area of each label drawn.
    pub fn draw_labels(&self, frame: &MapFrame, taken: &mut Vec<Rect>) {
        if !self.show_labels || self.style == MapStyle::Topo {
            return;
        }
        let dark = self.style.is_dark();
        let (fg, halo) = if dark { (Color32::from_rgb(168, 182, 202), Color32::from_black_alpha(170)) } else { (Color32::from_rgb(78, 84, 98), Color32::from_white_alpha(200)) };
        let mut n = 0;
        for pl in places() {
            if pl.min_zoom > frame.zoom - 0.2 || n >= 70 {
                break;
            }
            let at = frame.proj.to_screen(pl.lat, pl.lon);
            if !frame.proj.rect.contains(at) {
                continue;
            }
            let g = frame.painter.layout_no_wrap(pl.name.to_string(), FontId::proportional(if pl.min_zoom < 4.0 { 12.0 } else { 10.5 }), fg);
            let r = Rect::from_min_size(at + vec2(6.0, -g.size().y / 2.0), g.size());
            if taken.iter().any(|t| t.intersects(r.expand2(vec2(8.0, 2.0)))) {
                continue;
            }
            taken.push(r);
            n += 1;
            frame.painter.circle_filled(at, 1.8, fg);
            label_with_halo(&frame.painter, r.min, g, halo);
        }
    }
}

/// The keys go to a map the keyboard is on, or to the one under the pointer when nothing else has them.
fn response_wants_keys(ui: &egui::Ui, resp: &egui::Response) -> bool {
    !ui.input(|i| i.modifiers.command) && (resp.has_focus() || resp.hovered() && ui.memory(|m| m.focused().is_none()))
}

fn response_grabbing(r: &egui::Response) -> bool {
    r.dragged()
}

fn label_with_halo(p: &egui::Painter, at: Pos2, g: Arc<egui::Galley>, halo: Color32) {
    for o in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
        p.galley_with_override_text_color(at + o, g.clone(), halo);
    }
    p.galley(at, g, Color32::PLACEHOLDER);
}

/// Text with an outline, readable over any map style.
pub fn map_text(frame: &MapFrame, at: Pos2, align: Align2, text: &str, size: f32, color: Color32, dark: bool) -> Rect {
    let g = frame.painter.layout_no_wrap(text.to_string(), FontId::proportional(size), color);
    let r = align.anchor_size(at, g.size());
    label_with_halo(&frame.painter, r.min, g, if dark { Color32::from_black_alpha(180) } else { Color32::from_white_alpha(210) });
    r
}

/// Makes an area over the map its own: clicks, drags and scrolling there don't reach the map.
/// Call it before adding the panel's widgets.
pub fn shield(ui: &egui::Ui, rect: Rect, id: &str) {
    // Not `click_and_drag()`, which would make an empty stop for the keyboard
    ui.interact(rect, ui.id().with(id), Sense::CLICK | Sense::DRAG);
}

/// Zoom buttons, scale bar and credits along the bottom right. `right_inset` leaves room for a
/// side panel. Returns the area used.
pub fn map_controls(ui: &mut egui::Ui, map: &mut MapView, frame: &MapFrame, right_inset: f32, credit: &str) -> Rect {
    let rect = frame.proj.rect;
    let right = rect.right() - right_inset - 12.0;
    let (bg, fg, line) = (crate::theme::card_bg(), crate::theme::text(), crate::theme::card_border());
    let stack = Rect::from_min_max(pos2(right - 34.0, rect.bottom() - 108.0), pos2(right, rect.bottom() - 40.0));
    ui.painter().rect_filled(stack, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(stack, CornerRadius::same(8), Stroke::new(1.0_f32, line), StrokeKind::Inside);
    for (i, (sign, tip)) in [("+", "Zoom in"), ("−", "Zoom out")].into_iter().enumerate() {
        let r = Rect::from_min_size(stack.min + vec2(0.0, 34.0 * i as f32), vec2(34.0, 34.0));
        let b = ui.interact(r, ui.id().with(("map_zoom", i)), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        let b = crate::theme::named(b, egui::WidgetType::Button, tip);
        if b.hovered() {
            ui.painter().rect_filled(r.shrink(3.0), CornerRadius::same(6), crate::theme::subtle_hover());
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, sign, FontId::proportional(18.0), fg);
        if b.clicked() {
            map.zoom_by(if i == 0 { 1.0 } else { -1.0 });
        }
    }

    // Scale bar: the longest round distance that fits in 90 points.
    let mpp = frame.proj.meters_per_point();
    let max_km = mpp * 90.0 / 1000.0;
    let mag = 10f64.powf(max_km.log10().floor());
    let km = [5.0, 2.0, 1.0].iter().map(|m| m * mag).find(|k| *k <= max_km).unwrap_or(mag);
    let bar = (km * 1000.0 / mpp) as f32;
    let dark = map.style.is_dark();
    let c = if dark { Color32::from_rgb(200, 210, 224) } else { Color32::from_rgb(60, 66, 80) };
    let y = rect.bottom() - 24.0;
    let credit = if credit.is_empty() { map.style.credit().to_string() } else { format!("{credit} · Map: {}", map.style.credit()) };
    let cg = frame.painter.layout_no_wrap(credit, FontId::proportional(10.0), c);
    let back = if dark { Color32::from_black_alpha(130) } else { Color32::from_white_alpha(190) };
    let cr = Rect::from_min_max(pos2(right - cg.size().x - 6.0, rect.bottom() - 18.0), pos2(right + 6.0, rect.bottom() - 3.0));
    frame.painter.rect_filled(cr, CornerRadius::same(4), back);
    frame.painter.rect_filled(Rect::from_min_max(pos2(right - bar - 58.0, y - 13.0), pos2(right + 6.0, y + 4.0)), CornerRadius::same(4), back);
    frame.painter.galley(cr.min + vec2(6.0, 2.0), cg, c);
    let s = Stroke::new(1.5_f32, c);
    frame.painter.line_segment([pos2(right - bar, y), pos2(right, y)], s);
    frame.painter.line_segment([pos2(right - bar, y - 4.0), pos2(right - bar, y)], s);
    frame.painter.line_segment([pos2(right, y - 4.0), pos2(right, y)], s);
    let txt = if km >= 1.0 { format!("{km:.0} km") } else { format!("{:.0} m", km * 1000.0) };
    map_text(frame, pos2(right - bar - 6.0, y + 2.0), Align2::RIGHT_BOTTOM, &txt, 10.5, c, dark);
    stack.union(cr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_data_loads() {
        assert!(world().layers.iter().all(|l| l.len() > 100));
        assert!(places().len() > 7000);
        let dfw = airports().iter().find(|a| a.iata == "DFW").unwrap();
        assert_eq!((dfw.icao, dfw.size), ("KDFW", 'L'));
        assert!((dfw.lat - 32.9).abs() < 0.1);
    }

    #[test]
    fn projection_round_trips_and_wraps() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 600.0));
        let (cx, cy) = mercator(31.0, 179.0);
        let p = Projection { rect, cx, cy, scale: 256.0 * 64.0 };
        let s = p.to_screen(30.0, -178.0);
        assert!(s.x > rect.center().x && s.x < rect.right(), "a place across the date line stays nearby, got {s:?}");
        let (lat, lon) = p.to_geo(s);
        assert!((lat - 30.0).abs() < 1e-3 && (lon + 178.0).abs() < 1e-3);
    }

    #[test]
    fn vector_tiles_have_land_and_sea() {
        // Zoom 3 tile over the western US, Mexico and the eastern Pacific.
        let img = vector_tile(true, 3, 1, 3);
        let k = ink(true);
        let count = |c: Color32| img.pixels.iter().filter(|p| **p == c).count();
        let all = VECTOR_PX * VECTOR_PX;
        assert!(count(k.land) > all / 5, "land {}", count(k.land));
        assert!(count(k.sea) > all / 5, "sea {}", count(k.sea));
        // South Pacific, far from any island.
        assert!(vector_tile(true, 5, 5, 20).pixels.iter().all(|p| *p == k.sea));
    }

    #[test]
    fn great_circle_bows_toward_the_pole() {
        let pts = great_circle((40.6, -73.8), (51.5, -0.5), 32);
        assert_eq!(pts.len(), 33);
        assert!(pts.iter().any(|p| p.0 > 52.0));
        assert!((pts[32].1 + 0.5).abs() < 1e-6);
    }

    #[test]
    fn raster_fill_is_even_odd() {
        let sq = |a: f32, b: f32| vec![(a, a), (b, a), (b, b), (a, b)];
        let mut r = Raster::new(16, 16, Color32::BLACK);
        r.fill(&[sq(2.0, 14.0), sq(6.0, 10.0)], Color32::WHITE);
        assert_eq!(r.px[4 * 16 + 4], Color32::WHITE);
        assert_eq!(r.px[8 * 16 + 8], Color32::BLACK);
    }
}
