//! The Intel section: one world map with 18 layers that switch on and off, from earthquakes and
//! satellites to ships, cameras and wind. The data comes from [`crate::intel`], [`crate::intel_feeds`]
//! and [`crate::intel_wind`], the map from [`crate::map_view`]. The time bar, briefing and tools are in
//! [`crate::ui_intel_panels`].

use crate::app::App;
use crate::fsutil;
use crate::intel::{self, LiveSat, Quake, QuakeWindow, Sat, SatGroup, SharedFeed, SharedSky};
use crate::intel_feeds::{self as feeds, layers_from_names, Fire, IntelLayer, SpaceWeather, Spot, CAMERA_AREAS};
use crate::intel_wind::{WindField, WindLevel};
use crate::map_view::{draw_path, map_controls, map_text, shield, MapFrame, MapStyle, MapView, Projection};
use crate::theme::*;
use crate::ui_home::{ago, trim};
use crate::ui_intel_panels::{self as panels, color, level_color, local, Extras};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CABLE: Color32 = Color32::from_rgb(46, 176, 172);

#[derive(Clone, Debug, PartialEq)]
pub enum Picked {
    Quake(String),
    Sat(u64),
    Cable(usize),
    /// Anything else, as it was when it was picked. The page looks up its newest state by id.
    Spot(Arc<Spot>),
}

pub struct IntelUiState {
    pub map: MapView,
    /// The part of the world on screen in the last frame.
    pub proj: Option<Projection>,
    framed: bool,
    pub quakes: [SharedFeed<Quake>; 3],
    window: QuakeWindow,
    sats: [SharedFeed<Sat>; 6],
    groups: Vec<SatGroup>,
    sky: SharedSky,
    pub picked: Option<Picked>,
    /// Keep the map centred on what is picked, when it moves.
    pub follow: bool,
    /// Ground track of a satellite, and when it was computed.
    track: Option<(u64, f64, Vec<(f64, f64)>)>,
    search: String,
    /// Which picture of a camera with several is showing.
    pub view_no: usize,
    inspect_h: f32,
    pub x: Extras,
}

impl Default for IntelUiState {
    fn default() -> Self {
        Self {
            map: MapView::new(22.0, -30.0, 2.0),
            proj: None,
            framed: false,
            quakes: Default::default(),
            window: QuakeWindow::Day,
            sats: Default::default(),
            groups: vec![SatGroup::Stations, SatGroup::Bright, SatGroup::Weather, SatGroup::Navigation],
            sky: Default::default(),
            picked: None,
            follow: false,
            track: None,
            search: String::new(),
            view_no: 0,
            inspect_h: 0.0,
            x: Extras::default(),
        }
    }
}

pub fn snapshot<T>(f: &SharedFeed<T>) -> intel::Feed<T> {
    f.lock().map(|g| g.clone()).unwrap_or_default()
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn quake_color(depth_km: f64) -> Color32 {
    if depth_km < 70.0 {
        Color32::from_rgb(240, 90, 66)
    } else if depth_km < 300.0 {
        Color32::from_rgb(244, 178, 62)
    } else {
        Color32::from_rgb(88, 150, 246)
    }
}

fn quake_radius(mag: f64) -> f32 {
    (1.6_f64.powf(mag - 2.5) * 2.6).clamp(2.5, 30.0) as f32
}

fn sat_color(g: SatGroup) -> Color32 {
    let [r, gr, b] = g.color();
    Color32::from_rgb(r, gr, b)
}

pub fn coords(lat: f64, lon: f64) -> String {
    format!("{:.2}°{}, {:.2}°{}", lat.abs(), if lat >= 0.0 { "N" } else { "S" }, lon.abs(), if lon >= 0.0 { "E" } else { "W" })
}

pub fn thousands(n: f64) -> String {
    let s = format!("{:.0}", n.abs());
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n <= -0.5 {
        out.insert(0, '-');
    }
    out
}

pub fn km_mi(km: f64) -> String {
    format!("{} km ({} mi)", thousands(km), thousands(km * 0.621_371))
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let len = d.length_sq();
    let t = if len > 0.0 { ((p - a).dot(d) / len).clamp(0.0, 1.0) } else { 0.0 };
    (p - (a + d * t)).length()
}

// ------------------------------------------------------------ layers

/// Shades the night side with a soft twilight edge, and draws the sunrise/sunset line and the sun.
fn draw_day_night(frame: &MapFrame, unix: f64, dark_map: bool) {
    let sun = intel::subsolar_point(unix);
    let r = frame.proj.rect;
    const NX: usize = 72;
    const NY: usize = 44;
    let (shade, strength) = if dark_map { (Color32::from_rgb(0, 2, 10), 0.48) } else { (Color32::from_rgb(18, 28, 66), 0.36) };
    let mut m = Mesh::default();
    for j in 0..=NY {
        for i in 0..=NX {
            let p = pos2(r.left() + r.width() * i as f32 / NX as f32, r.top() + r.height() * j as f32 / NY as f32);
            let (la, lo) = frame.proj.to_geo(p);
            let d = intel::darkness(intel::sun_altitude(la, lo, sun));
            m.colored_vertex(p, shade.gamma_multiply(d * strength));
        }
    }
    let w = (NX + 1) as u32;
    for j in 0..NY as u32 {
        for i in 0..NX as u32 {
            let a = j * w + i;
            m.add_triangle(a, a + 1, a + w);
            m.add_triangle(a + 1, a + w + 1, a + w);
        }
    }
    frame.painter.add(Shape::mesh(m));

    let gold = if dark_map { Color32::from_rgb(244, 190, 84) } else { Color32::from_rgb(206, 132, 12) };
    for world in frame.proj.worlds() {
        let line: Vec<Pos2> = (-180..=180).step_by(2).map(|lo| frame.proj.to_screen_in(world, intel::terminator_lat(lo as f64, sun), lo as f64)).collect();
        frame.painter.add(Shape::line(line, Stroke::new(1.2_f32, with_alpha(gold, 150))));
        let c = frame.proj.to_screen_in(world, sun.0, sun.1);
        if r.expand(20.0).contains(c) {
            frame.painter.circle_filled(c, 13.0, with_alpha(gold, 40));
            frame.painter.circle_filled(c, 6.0, gold);
            for k in 0..8 {
                let v = egui::Vec2::angled(k as f32 * std::f32::consts::TAU / 8.0);
                frame.painter.line_segment([c + v * 9.0, c + v * 12.0], Stroke::new(1.5_f32, gold));
            }
        }
    }
}

/// Screen lines of a cable, one per part, or nothing when it is out of view.
fn cable_lines(frame: &MapFrame, c: &intel::Cable) -> Vec<Vec<Pos2>> {
    let r = frame.proj.rect.expand(4.0);
    let mut out = vec![];
    for world in frame.proj.worlds() {
        let a = frame.proj.to_screen_in(world, c.bbox.3, c.bbox.0);
        let b = frame.proj.to_screen_in(world, c.bbox.1, c.bbox.2);
        if !Rect::from_two_pos(a, b).intersects(r) {
            continue;
        }
        for part in &c.parts {
            out.push(part.iter().map(|p| frame.proj.to_screen_in(world, p[1], p[0])).collect());
        }
    }
    out
}

/// Draws the cables and returns the one under the pointer.
fn draw_cables(frame: &MapFrame, dark_map: bool, pointer: Option<Pos2>, picked: Option<usize>) -> Option<usize> {
    let base = if dark_map { CABLE } else { Color32::from_rgb(8, 116, 124) };
    let mut near: Option<(f32, usize)> = None;
    let mut chosen = vec![];
    for (i, c) in intel::cables().iter().enumerate() {
        for line in cable_lines(frame, c) {
            if let Some(p) = pointer {
                for s in line.windows(2) {
                    let d = distance_to_segment(p, s[0], s[1]);
                    if d < 6.0 && near.is_none_or(|n| d < n.0) {
                        near = Some((d, i));
                    }
                }
            }
            if picked == Some(i) {
                chosen.push(line);
            } else {
                frame.painter.add(Shape::line(line, Stroke::new(1.2_f32, with_alpha(base, 170))));
            }
        }
    }
    for line in chosen {
        frame.painter.add(Shape::line(line.clone(), Stroke::new(6.0_f32, with_alpha(base, 70))));
        frame.painter.add(Shape::line(line, Stroke::new(2.6_f32, if dark_map { Color32::WHITE } else { base })));
    }
    near.map(|n| n.1)
}

/// Draws the earthquakes up to `t`. Those of the last hour before it pulse.
fn draw_quakes(frame: &MapFrame, quakes: &[Quake], t: f64, unix: f64, dark_map: bool, pointer: Option<Pos2>, picked: Option<&str>) -> Option<usize> {
    let mut near: Option<(f32, usize)> = None;
    let mut order: Vec<usize> = (0..quakes.len()).collect();
    // Small ones last, so that a large circle never hides them.
    order.sort_by(|a, b| quakes[*b].mag.total_cmp(&quakes[*a].mag));
    for i in order {
        let q = &quakes[i];
        let at = frame.proj.to_screen(q.lat, q.lon);
        let r = quake_radius(q.mag);
        if !frame.proj.rect.expand(r).contains(at) {
            continue;
        }
        let c = quake_color(q.depth_km);
        frame.painter.circle(at, r, with_alpha(c, 80), Stroke::new(1.4_f32, c));
        frame.painter.circle_filled(at, 1.6, c);
        if t - (q.time as f64) < 3600.0 {
            let t = (unix % 2.0 / 2.0) as f32;
            frame.painter.circle_stroke(at, r + 16.0 * t, Stroke::new(1.5_f32, c.gamma_multiply(1.0 - t)));
        }
        if picked == Some(q.id.as_str()) {
            frame.painter.circle_stroke(at, r + 4.0, Stroke::new(2.0_f32, if dark_map { Color32::WHITE } else { accent() }));
        }
        if let Some(d) = pointer.map(|p| p.distance(at)).filter(|d| *d < r.max(7.0)) {
            if near.is_none_or(|n| d < n.0) {
                near = Some((d, i));
            }
        }
    }
    near.map(|n| n.1)
}

fn draw_sats(frame: &MapFrame, live: &[LiveSat], dark_map: bool, pointer: Option<Pos2>, picked: Option<u64>) -> Option<usize> {
    let mut near: Option<(f32, usize)> = None;
    let edge = Stroke::new(1.0_f32, if dark_map { Color32::from_black_alpha(140) } else { Color32::from_rgb(52, 58, 84) });
    for (i, l) in live.iter().enumerate() {
        let at = frame.proj.to_screen(l.pos.lat, l.pos.lon);
        if !frame.proj.rect.contains(at) {
            continue;
        }
        let s = l.sat();
        let c = sat_color(s.group);
        match s.group {
            SatGroup::Starlink => {
                frame.painter.circle_filled(at, 1.4, if dark_map { c } else { Color32::from_rgb(104, 76, 196) });
            }
            SatGroup::Stations => {
                let d = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)];
                frame.painter.circle_filled(at, 10.0, with_alpha(c, 50));
                frame.painter.add(Shape::convex_polygon(d.map(|v| at + v).to_vec(), c, edge));
            }
            _ => {
                frame.painter.circle(at, 2.6, c, edge);
            }
        }
        if picked == Some(s.norad) {
            frame.painter.circle_stroke(at, 8.0, Stroke::new(2.0_f32, if dark_map { Color32::WHITE } else { accent() }));
        }
        if let Some(d) = pointer.map(|p| p.distance(at)).filter(|d| *d < 8.0) {
            if near.is_none_or(|n| d < n.0) {
                near = Some((d, i));
            }
        }
    }
    near.map(|n| n.1)
}

// ------------------------------------------------------------ small widgets

/// A layer row: colour, name, status and a switch. Returns whether the switch and the name were
/// clicked. The name opens the options of a layer that is on.
fn layer_row(ui: &mut egui::Ui, name: &str, color: Color32, on: bool, open: bool, status: &str) -> (bool, bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, name));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(6), subtle_hover());
    }
    p.rect_filled(Rect::from_min_size(r.left_top() + vec2(4.0, 8.0), vec2(3.0, 20.0)), CornerRadius::same(2), if on { color } else { track_bg() });
    p.text(pos2(r.left() + 15.0, r.center().y - 7.0), Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), if on { text() } else { text_dim() });
    // Stops short of the arrow and the switch
    let room = Rect::from_min_max(r.min, pos2(r.right() - if on { 62.0 } else { 40.0 }, r.bottom()));
    let line = p.layout_job(egui::text::LayoutJob {
        wrap: egui::text::TextWrapping::truncate_at_width(room.width() - 15.0),
        ..egui::text::LayoutJob::simple_singleline(status.into(), egui::FontId::proportional(11.0), text_dim())
    });
    let cut = line.elided;
    p.galley(pos2(r.left() + 15.0, r.center().y + 8.0 - line.size().y / 2.0), line, text_dim());
    let sw = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(28.0, 16.0));
    p.rect_filled(sw, CornerRadius::same(8), if on { accent_fill() } else { pal().control_border });
    let knob = pos2(if on { sw.right() - 8.0 } else { sw.left() + 8.0 }, sw.center().y);
    p.circle_filled(knob, 6.0, Color32::WHITE);
    let mut options = false;
    if on {
        // Its own control, so the keyboard can reach a layer's options too
        let c = pos2(r.right() - 48.0, r.center().y);
        let b = ui.interact(Rect::from_center_size(c, vec2(24.0, 30.0)), ui.id().with(("layer_options", name)), Sense::click());
        let b = named_on(b, egui::WidgetType::Button, format!("Options for {name}"), open).on_hover_cursor(egui::CursorIcon::PointingHand);
        options = b.clicked();
        let pts = if open { [vec2(-4.0, 2.0), vec2(0.0, -2.0), vec2(4.0, 2.0)] } else { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] };
        ui.painter().add(Shape::line(pts.map(|v| c + v).to_vec(), Stroke::new(1.4_f32, text_dim())));
    }
    let at_switch = resp.interact_pointer_pos().is_none_or(|p| p.x > sw.left() - 8.0);
    let clicked = resp.clicked();
    if cut {
        resp.on_hover_text(status);
    }
    (clicked && (!on || at_switch), options || (clicked && on && !at_switch))
}

fn fact(ui: &mut egui::Ui, label: &str, value: impl Into<String>) {
    ui.horizontal(|ui| {
        left_label(ui, 92.0, RichText::new(label).size(11.5).color(text_dim()));
        ui.add(egui::Label::new(RichText::new(value).size(12.5).color(text())).wrap());
    });
}

fn legend(ui: &mut egui::Ui, items: &[(Color32, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (c, t) in items {
            let (r, _) = ui.allocate_exact_size(vec2(9.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, *c);
            ui.label(RichText::new(*t).size(11.0).color(text_dim()));
            ui.add_space(3.0);
        }
    });
}

pub fn overlay_panel(ui: &mut egui::Ui, rect: Rect, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    shield(ui, rect, id);
    ui.painter().rect_filled(rect, CornerRadius::same(10), card_bg());
    ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
    let inner = rect.shrink(12.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)).id_salt(id));
    child.set_clip_rect(rect.shrink(2.0).intersect(ui.clip_rect()));
    add(&mut child);
}

// ------------------------------------------------------------ the page

/// Everything that one frame shows.
pub struct View {
    pub quakes: intel::Feed<Quake>,
    pub sats: Vec<(SatGroup, intel::Feed<Sat>)>,
    pub live_sats: Arc<Vec<LiveSat>>,
    /// Lists of spots, one per layer that is on. Cameras and the person's own data have several.
    pub spots: Vec<(IntelLayer, intel::Feed<Spot>)>,
    pub fires: intel::Feed<Fire>,
    pub space: intel::Feed<SpaceWeather>,
    pub wind: Option<Arc<WindField>>,
    /// When the newest satellite rain picture was taken, 0 if not known yet.
    pub rain_at: i64,
    pub unix: f64,
    /// The moment that the map shows, set by the time bar.
    pub t: f64,
    pub live: bool,
}

impl View {
    pub fn empty(unix: f64) -> View {
        View { quakes: Default::default(), sats: vec![], live_sats: Default::default(), spots: vec![], fires: Default::default(), space: Default::default(), wind: None, rain_at: 0, unix, t: unix, live: true }
    }
}

/// Sets of layers that go well together.
const SCENES: [(&str, &str); 6] = [
    ("World now", "quakes,disasters,fires,alerts,news,daynight"),
    ("Weather", "wind,rain,alerts,disasters,daynight"),
    ("Air and sea", "aircraft,military,ships,sites,cables"),
    ("Space", "satellites,aurora,daynight"),
    ("On camera", "cameras,livenews,news"),
    ("Everything", "quakes,disasters,fires,alerts,news,aircraft,military,ships,satellites,daynight,wind,rain,aurora,cameras,livenews,sites,cables"),
];

impl App {
    pub(crate) fn intel_on(&self, l: IntelLayer) -> bool {
        self.p.settings.intel_layers.iter().any(|k| k == l.key())
    }

    pub(crate) fn intel_toggle(&mut self, l: IntelLayer) {
        let keys = &mut self.p.settings.intel_layers;
        if keys.iter().any(|k| k == l.key()) {
            keys.retain(|k| k != l.key());
        } else {
            keys.push(l.key().into());
        }
        self.dirty = true;
    }

    /// Shows only the named layers, for `--page intel:quakes,satellites`. A place can follow, as
    /// in `quakes,ships@60.1,24.9,7`: latitude, longitude and zoom.
    pub fn set_intel_layers(&mut self, view: &str) {
        let (names, place) = view.split_once('@').unwrap_or((view, ""));
        let on = layers_from_names(names);
        if !on.is_empty() {
            self.p.settings.intel_layers = on.iter().map(|l| l.key().to_string()).collect();
        }
        if let Some((la, lo, z)) = parse_place(place) {
            self.intel_ui.map.jump(la, lo, z);
        }
    }

    pub(crate) fn intel_view_code(&self) -> String {
        let (la, lo) = self.intel_ui.map.center();
        format!("intel:{}@{la:.3},{lo:.3},{:.1}", self.p.settings.intel_layers.join(","), self.intel_ui.map.zoom())
    }

    /// Asks for what the visible layers need and collects what has arrived. Each request returns at
    /// once unless its data is due.
    fn intel_collect(&mut self, unix: f64) -> View {
        let on: Vec<IntelLayer> = IntelLayer::all().filter(|l| self.intel_on(*l)).collect();
        let has = |l: IntelLayer| on.contains(&l);
        let x = &mut self.intel_ui.x;
        let t = unix - x.back * 3600.0;
        let mut v = View { t, live: x.live(), ..View::empty(unix) };

        let win = QuakeWindow::ALL.iter().position(|w| *w == self.intel_ui.window).unwrap_or(0);
        if has(IntelLayer::Quakes) {
            intel::refresh_quakes(&self.intel_ui.quakes[win], self.intel_ui.window);
            v.quakes = snapshot(&self.intel_ui.quakes[win]);
        }
        if has(IntelLayer::Sats) {
            for (g, feed) in SatGroup::ALL.iter().zip(&self.intel_ui.sats) {
                if self.intel_ui.groups.contains(g) {
                    intel::refresh_sats(feed, *g);
                    v.sats.push((*g, snapshot(feed)));
                }
            }
        }
        if !v.sats.is_empty() {
            // Up close a satellite crosses the screen quickly, so move it more often there.
            let step = if self.intel_ui.map.zoom() > 5.0 { 0.2 } else { 1.0 };
            let (live, at) = self.intel_ui.sky.lock().map(|s| (s.live.clone(), s.at)).unwrap_or_default();
            if (t - at).abs() >= step {
                intel::propagate(&self.intel_ui.sky, v.sats.iter().map(|s| s.1.data.clone()).collect(), t);
            }
            // The last computed list can hold a group that was just switched off.
            let groups = &self.intel_ui.groups;
            v.live_sats = if live.iter().all(|l| groups.contains(&l.sat().group)) { live } else { Arc::new(live.iter().filter(|l| groups.contains(&l.sat().group)).cloned().collect()) };
        }

        for l in on.iter().copied() {
            match l {
                IntelLayer::Military | IntelLayer::Ships | IntelLayer::Disasters | IntelLayer::Alerts | IntelLayer::News => {
                    let f = x.feed(l);
                    match l {
                        IntelLayer::Military => feeds::refresh_military(&f),
                        IntelLayer::Ships => feeds::refresh_ships(&f),
                        IntelLayer::Disasters => feeds::refresh_disasters(&f),
                        IntelLayer::Alerts => feeds::refresh_alerts(&f),
                        _ => feeds::refresh_news(&f),
                    }
                    v.spots.push((l, snapshot(&f)));
                }
                IntelLayer::Aircraft => {
                    if let Some(p) = &self.intel_ui.proj {
                        let (s, n) = p.lat_range();
                        x.air.watch(crate::flights::cells_for_view(self.intel_ui.map.center(), s, n, p.lon_span()).0, None);
                    }
                    let snap = x.air.snapshot();
                    let at = snap.last_ok.map_or(0, |t| unix as i64 - t.elapsed().as_secs() as i64);
                    let data = x.aircraft(on.contains(&IntelLayer::Military));
                    v.spots.push((l, intel::Feed { data, at, error: snap.error, ..Default::default() }));
                }
                IntelLayer::Cameras => {
                    for (i, (_, d, b)) in CAMERA_AREAS.iter().enumerate() {
                        // California comes as twelve large files, so each loads only once it is in view.
                        let show = *d == 0 || self.intel_ui.proj.is_some_and(|p| p.scale > 256.0 * 2f64.powf(5.2) && sees(&p, *b));
                        if show {
                            feeds::refresh_cameras(&x.cams[i], i);
                        }
                        let s = snapshot(&x.cams[i]);
                        if s.at > 0 || s.error.is_some() || (show && s.loading) {
                            v.spots.push((l, s));
                        }
                    }
                }
                IntelLayer::Sites | IntelLayer::Channels => {
                    static LISTS: std::sync::OnceLock<[Arc<Vec<Spot>>; 2]> = std::sync::OnceLock::new();
                    let both = LISTS.get_or_init(|| [Arc::new(feeds::sites().to_vec()), Arc::new(feeds::channels().to_vec())]);
                    v.spots.push((l, intel::Feed { data: both[(l == IntelLayer::Channels) as usize].clone(), at: unix as i64, ..Default::default() }));
                }
                IntelLayer::Custom => {
                    for c in &self.p.settings.intel_custom {
                        if !x.custom.iter().any(|f| f.0 == *c) {
                            x.custom.push((c.clone(), Default::default()));
                        }
                    }
                    for (from, f) in &x.custom {
                        feeds::refresh_custom(f, from.clone());
                        v.spots.push((l, snapshot(f)));
                    }
                }
                IntelLayer::Fires => {
                    feeds::refresh_fires(&x.fires);
                    v.fires = snapshot(&x.fires);
                }
                IntelLayer::Aurora => feeds::refresh_aurora(&x.aurora),
                IntelLayer::Wind => v.wind = x.winds.get(x.wind_level, t as i64),
                IntelLayer::Rain => {
                    feeds::refresh_rain_time(&x.rain_at);
                    v.rain_at = snapshot(&x.rain_at).data.first().copied().unwrap_or(0);
                }
                _ => {}
            }
        }
        feeds::refresh_space(&x.space);
        v.space = snapshot(&x.space);
        v
    }

    pub fn page_intel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let unix = unix_now();
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        if !self.intel_ui.framed {
            self.intel_ui.framed = true;
            self.intel_ui.map.style = if is_dark() { MapStyle::Night } else { MapStyle::Day };
            self.intel_ui.x.since = self.p.settings.intel_last_visit;
            self.p.settings.intel_last_visit = unix as i64;
            self.dirty = true;
        }
        self.intel_keys(ctx);
        self.intel_ui.x.tick(dt as f64);
        let v = self.intel_collect(unix);

        // Keep the details of something that moves or changes up to date.
        if let Some(Picked::Spot(s)) = &self.intel_ui.picked {
            let new = v.spots.iter().filter(|l| l.0 == s.layer).flat_map(|l| l.1.data.iter()).find(|n| n.id == s.id);
            if let Some(n) = new.filter(|n| *n != &**s) {
                self.intel_ui.picked = Some(Picked::Spot(Arc::new(n.clone())));
            }
        }

        self.intel_map(ui, rect, &v, dt);
        ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);

        let hidden = self.intel_ui.x.panels_hidden;
        let panel_w = 262.0;
        if !hidden {
            let left = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(panel_w, (rect.height() - 24.0).max(200.0)));
            self.intel_layers_panel(ui, left, &v);
        }
        self.intel_time_bar(ui, rect, rect.left() + if hidden { 12.0 } else { panel_w + 24.0 }, &v);
        if self.intel_ui.picked.is_some() {
            self.intel_inspector(ui, rect, &v);
        } else if !hidden {
            self.intel_side(ui, rect, &v);
        }

        // Positions, the night side, the wind and the pulse on new events all move with time.
        let pulsing = self.intel_on(IntelLayer::Quakes) && v.quakes.data.iter().any(|q| (0.0..3600.0).contains(&(v.t - q.time as f64)));
        let wait = if self.intel_ui.x.playing || v.wind.is_some() {
            33
        } else if self.intel_ui.follow {
            50
        } else if pulsing || self.intel_on(IntelLayer::News) {
            100
        } else if self.intel_ui.map.zoom() > 5.0 {
            200
        } else {
            1000
        };
        ctx.request_repaint_after(Duration::from_millis(wait));
    }

    fn intel_keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        use egui::Key;
        let hit = |k| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(k));
        if hit(Key::Space) {
            self.intel_play();
        }
        if hit(Key::L) {
            (self.intel_ui.x.back, self.intel_ui.x.playing) = (0.0, false);
        }
        if hit(Key::H) {
            self.intel_ui.x.panels_hidden = !self.intel_ui.x.panels_hidden;
        }
        if hit(Key::R) {
            self.intel_ui.follow = false;
            self.intel_ui.map.fly_to(22.0, 0.0, Some(2.0));
        }
        if hit(Key::Escape) {
            self.intel_ui.picked = None;
            self.intel_ui.follow = false;
            self.intel_ui.x.measure = None;
        }
    }

    fn intel_map(&mut self, ui: &mut egui::Ui, rect: Rect, v: &View, dt: f32) {
        // Following: keep what is picked in the middle until the person drags the map.
        if self.intel_ui.map.dragged {
            self.intel_ui.follow = false;
            self.intel_ui.map.dragged = false;
        }
        if self.intel_ui.follow {
            let at = match &self.intel_ui.picked {
                Some(Picked::Sat(id)) => v.live_sats.iter().find(|l| l.sat().norad == *id).map(|l| (l.pos.lat, l.pos.lon)),
                Some(Picked::Spot(s)) => Some(s.at(v.unix)),
                _ => None,
            };
            if let Some((la, lo)) = at {
                self.intel_ui.map.fly_to(la, lo, None);
            }
        }

        let frame = self.intel_ui.map.show(ui, rect);
        self.intel_ui.proj = Some(frame.proj);
        let dark_map = self.intel_ui.map.style.is_dark();
        let pointer = frame.response.hover_pos();
        let picked = self.intel_ui.picked.clone();
        let spot = if let Some(Picked::Spot(s)) = &picked { Some(s.clone()) } else { None };

        // From the ground up: weather, then areas, then lines, then things.
        if self.intel_on(IntelLayer::Rain) {
            let alpha = self.intel_ui.x.rain_opacity;
            if v.rain_at > 0 {
                let t = (v.t as i64).min(v.rain_at);
                self.intel_ui.map.draw_tiles(&frame, alpha, 6 * 3600, 6, |z, x, y| feeds::rain_tile(t, z, x, y));
            }
            if v.live && self.intel_ui.x.us_radar {
                use crate::weather_pro::{overlay_tile_url, RadarLayer, NEXRAD_LOOP_FRAMES};
                self.intel_ui.map.draw_tiles(&frame, alpha, 300, 9, |z, x, y| overlay_tile_url(RadarLayer::NoaaNexradLoop, z, x, y, NEXRAD_LOOP_FRAMES.len() - 1));
            }
        }
        if self.intel_on(IntelLayer::DayNight) {
            draw_day_night(&frame, v.t, dark_map);
        }
        if self.intel_on(IntelLayer::Aurora) && v.live {
            if let Some(a) = snapshot(&self.intel_ui.x.aurora).data.first() {
                self.intel_ui.x.draw_aurora(&frame, a);
            }
        }
        self.intel_ui.x.wind_here = None;
        if let Some(w) = &v.wind {
            self.intel_ui.x.draw_wind(&frame, w, dark_map, dt);
            self.intel_ui.x.wind_here = pointer.map(|p| {
                let (la, lo) = frame.proj.to_geo(p);
                w.at(la, lo)
            });
        }

        let mut hit: Option<(Picked, String)> = None;
        // Areas lie under everything else, and anything drawn over them wins the pointer.
        let as_hit = |s: Spot| (Picked::Spot(Arc::new(s.clone())), s.title);
        for (l, f) in v.spots.iter().filter(|s| s.0 == IntelLayer::Alerts) {
            let _ = l;
            if let Some((_, s)) = self.intel_ui.x.draw_spots(ui, &frame, &f.data, v, dark_map, pointer, spot.as_deref()) {
                hit = Some(as_hit(s));
            }
        }
        if self.intel_on(IntelLayer::Cables) {
            let sel = if let Some(Picked::Cable(i)) = &picked { Some(*i) } else { None };
            if let Some(i) = draw_cables(&frame, dark_map, pointer, sel) {
                hit = Some((Picked::Cable(i), intel::cables()[i].name.clone()));
            }
        }
        let mut taken = vec![];
        self.intel_ui.map.draw_labels(&frame, &mut taken);
        if self.intel_on(IntelLayer::Fires) {
            if let Some((_, s)) = self.intel_ui.x.draw_fires(&frame, &v.fires.data, v, pointer, spot.as_deref(), dark_map) {
                hit = Some(as_hit(s));
            }
        }
        if self.intel_on(IntelLayer::Quakes) {
            let sel = if let Some(Picked::Quake(id)) = &picked { Some(id.as_str()) } else { None };
            let shown: Vec<Quake> = v.quakes.data.iter().filter(|q| q.time as f64 <= v.t).cloned().collect();
            if let Some(i) = draw_quakes(&frame, &shown, v.t, v.unix, dark_map, pointer, sel) {
                let q = &shown[i];
                hit = Some((Picked::Quake(q.id.clone()), format!("M{:.1} · {}", q.mag, q.place)));
            }
        }
        if self.intel_on(IntelLayer::Sats) {
            let sel = if let Some(Picked::Sat(id)) = &picked { Some(*id) } else { None };
            if let Some(l) = sel.and_then(|id| v.live_sats.iter().find(|l| l.sat().norad == id)) {
                let c = if dark_map { sat_color(l.sat().group) } else { accent() };
                let fresh = matches!(&self.intel_ui.track, Some((id, at, _)) if *id == l.sat().norad && (v.t - at).abs() < 60.0);
                if !fresh {
                    self.intel_ui.track = Some((l.sat().norad, v.t, l.sat().ground_track(v.t)));
                }
                if let Some((_, _, pts)) = &self.intel_ui.track {
                    draw_path(&frame, pts, Stroke::new(1.6_f32, with_alpha(c, 190)));
                }
                let area = intel::ground_circle(l.pos.lat, l.pos.lon, intel::footprint_km(l.pos.alt_km));
                draw_path(&frame, &area, Stroke::new(1.2_f32, with_alpha(c, 120)));
            }
            if let Some(i) = draw_sats(&frame, &v.live_sats, dark_map, pointer, sel) {
                let s = v.live_sats[i].sat();
                hit = Some((Picked::Sat(s.norad), s.name.clone()));
            }
        }
        // Still things first, so that ships and aircraft stay on top of them.
        for l in [IntelLayer::Custom, IntelLayer::Sites, IntelLayer::Cameras, IntelLayer::News, IntelLayer::Channels, IntelLayer::Disasters, IntelLayer::Ships, IntelLayer::Aircraft, IntelLayer::Military] {
            // Feeds of the same layer are drawn together, so that camera groups can join.
            let lists: Vec<_> = v.spots.iter().filter(|s| s.0 == l).collect();
            for (_, f) in lists {
                if let Some((_, s)) = self.intel_ui.x.draw_spots(ui, &frame, &f.data, v, dark_map, pointer, spot.as_deref()) {
                    hit = Some(as_hit(s));
                }
            }
        }
        if self.intel_on(IntelLayer::Cameras) && frame.zoom < 5.2 {
            // California's cameras load up close. Until then one marker stands for all of them.
            let mut s = Spot::new(IntelLayer::Cameras, "", "group", "California cameras. Click to zoom in", 36.2, -119.8);
            s.level = 0;
            let at = frame.proj.to_screen(s.lat, s.lon);
            frame.painter.circle(at, 11.0, with_alpha(color(IntelLayer::Cameras), 200), Stroke::new(1.0_f32, Color32::WHITE));
            frame.painter.text(at, Align2::CENTER_CENTER, "CA", egui::FontId::proportional(10.0), Color32::WHITE);
            if pointer.is_some_and(|p| p.distance(at) < 11.0) {
                hit = Some(as_hit(s));
            }
        }
        panels::draw_zones(&frame, &self.p.settings.intel_zones, dark_map);

        if let Some(m) = &mut self.intel_ui.x.measure {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if let (true, Some(p)) = (frame.response.clicked(), pointer) {
                m.push(frame.proj.to_geo(p));
            }
            panels::draw_measure(&frame, m, dark_map);
        } else {
            if let (Some((_, name)), Some(p)) = (&hit, pointer) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                let c = if dark_map { Color32::WHITE } else { Color32::from_rgb(24, 28, 38) };
                let right_half = p.x > rect.center().x;
                let (align, off) = if right_half { (Align2::RIGHT_BOTTOM, vec2(-10.0, -8.0)) } else { (Align2::LEFT_BOTTOM, vec2(10.0, -8.0)) };
                map_text(&frame, p + off, align, &trim(name, 60), 13.0, c, dark_map);
            }
            if frame.response.clicked() {
                self.intel_ui.follow = false;
                match hit {
                    // A group of cameras opens up instead of showing details.
                    Some((Picked::Spot(s), _)) if s.kind == "group" => {
                        let z = (self.intel_ui.map.zoom() + 2.0).max(6.0);
                        self.intel_ui.map.fly_to(s.lat, s.lon, Some(z));
                    }
                    h => (self.intel_ui.picked, self.intel_ui.view_no) = (h.map(|h| h.0), 0),
                }
            }
        }

        // The line is cut off on the left when it is too long, so the sources whose licenses ask for
        // credit come last. Every layer also names its source in its options.
        let mut credit: Vec<&str> = vec![];
        const NAMES: [(&[IntelLayer], &str); 14] = [
            (&[IntelLayer::Quakes], "USGS"),
            (&[IntelLayer::Disasters, IntelLayer::Fires, IntelLayer::Rain], "NASA"),
            (&[IntelLayer::Aurora, IntelLayer::Wind], "NOAA"),
            (&[IntelLayer::Alerts], "NWS"),
            (&[IntelLayer::Rain], "Iowa State IEM"),
            (&[IntelLayer::Sites], "Wikidata"),
            (&[IntelLayer::Cameras], "Caltrans"),
            (&[IntelLayer::Sats], "CelesTrak"),
            (&[IntelLayer::Disasters], "GDACS"),
            (&[IntelLayer::News], "GDELT Project"),
            (&[IntelLayer::Cameras], "Powered by TfL Open Data"),
            (&[IntelLayer::Aircraft, IntelLayer::Military], "adsb.lol (ODbL)"),
            (&[IntelLayer::Ships, IntelLayer::Cameras], "Fintraffic / digitraffic.fi (CC BY 4.0)"),
            (&[IntelLayer::Cables], "© OpenStreetMap contributors"),
        ];
        for (layers, name) in NAMES {
            if layers.iter().any(|l| self.intel_on(*l)) {
                credit.push(name);
            }
        }
        let wall = self.intel_ui.picked.is_none() && self.intel_ui.x.side_open && self.intel_ui.x.wall && self.intel_ui.x.tab == panels::SideTab::Cameras;
        if !wall {
            map_controls(ui, &mut self.intel_ui.map, &frame, 0.0, &credit.join(" · "));
        }
    }

    fn intel_layers_panel(&mut self, ui: &mut egui::Ui, rect: Rect, v: &View) {
        overlay_panel(ui, rect, "intel_layers", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Intel").size(20.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(chrono::Utc::now().format("%H:%M UTC").to_string()).size(11.5).color(text_dim()));
                });
            });
            let box_ = ui.add(field(&mut self.intel_ui.search, "Find a ship, flight, place or satellite").desired_width(f32::INFINITY));
            if box_.changed() {
                // A pasted view, from Copy view or from an osirisai.live link, opens at once.
                let t = self.intel_ui.search.trim().to_string();
                let view = t.strip_prefix("intel:").map(str::to_string).or_else(|| Some(t.split_once("osirisai.live/")?.1.split_once("layers=")?.1.split('&').next()?.replace("%2C", ",")));
                if let Some(view) = view {
                    self.set_intel_layers(&view);
                    self.intel_ui.search.clear();
                    self.dirty = true;
                }
            }
            egui::ScrollArea::vertical().id_salt("intel_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
                let q = self.intel_ui.search.trim().to_lowercase();
                if q.len() >= 2 {
                    self.intel_results(ui, &q, v);
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (name, layers) in SCENES {
                        let want = layers_from_names(layers);
                        let on = self.p.settings.intel_layers.len() == want.len() && want.iter().all(|l| self.intel_on(*l));
                        if ui.selectable_label(on, RichText::new(name).size(11.5)).clicked() {
                            self.set_intel_layers(layers);
                            self.dirty = true;
                        }
                    }
                });
                for (group, layers) in IntelLayer::GROUPS {
                    ui.add_space(4.0);
                    ui.label(RichText::new(group).size(11.5).color(text_dim()));
                    for l in layers.iter().copied() {
                        let on = self.intel_on(l);
                        let open = on && self.intel_ui.x.open == Some(l);
                        let status = if on { self.intel_status(l, v) } else { "Off".into() };
                        let (switch, name) = layer_row(ui, l.name(), color(l), on, open, &status);
                        if switch {
                            self.intel_toggle(l);
                            self.intel_ui.x.open = if on { None } else { Some(l) };
                        }
                        if name {
                            self.intel_ui.x.open = if open { None } else { Some(l) };
                        }
                        if open {
                            ui.indent(l.key(), |ui| {
                                self.intel_layer_options(ui, l, v);
                                ui.add(egui::Label::new(RichText::new(format!("Source: {}", l.source())).size(11.0).color(text_dim())).wrap());
                            });
                            ui.add_space(4.0);
                        }
                    }
                }
                ui.separator();
                ui.label(RichText::new("Map").size(11.5).color(text_dim()));
                ui.horizontal_wrapped(|ui| {
                    for s in MapStyle::ALL {
                        if ui.selectable_label(self.intel_ui.map.style == s, s.label()).on_hover_text(s.hint()).clicked() {
                            self.intel_ui.map.style = s;
                        }
                    }
                });
                ui.checkbox(&mut self.intel_ui.map.show_labels, "City names");
            });
        });
    }

    fn intel_status(&self, l: IntelLayer, v: &View) -> String {
        match l {
            IntelLayer::DayNight => {
                let s = intel::subsolar_point(v.unix);
                format!("Sun overhead at {}", coords(s.0, s.1))
            }
            IntelLayer::Aurora => match snapshot(&self.intel_ui.x.aurora) {
                f if f.at == 0 => f.error.unwrap_or_else(|| "Loading".into()),
                _ if !v.live => "Only known for right now".into(),
                f => format!("Forecast for {}", local(f.data[0].at as f64, "%H:%M")),
            },
            IntelLayer::Wind => match (&v.wind, self.intel_ui.x.wind_here, self.intel_ui.x.winds.error()) {
                (None, _, Some(e)) => e,
                (None, ..) => "Loading".into(),
                (Some(_), Some((u, w)), _) => {
                    let (kmh, from) = (u.hypot(w) * 3.6, (-u).atan2(-w).to_degrees().rem_euclid(360.0));
                    format!("{kmh:.0} km/h ({:.0} mph) from {} here", kmh * 0.6214, compass(from))
                }
                (Some(w), None, _) => format!("Forecast for {}", local(w.valid as f64, "%a %H:%M")),
            },
            IntelLayer::Rain => match (v.rain_at, snapshot(&self.intel_ui.x.rain_at).error) {
                (0, Some(e)) => e,
                (0, None) => "Loading".into(),
                (at, _) => {
                    let t = (v.t as i64).min(at);
                    let t = t - t.rem_euclid(1800);
                    format!("Seen from space at {}, {}", local(t as f64, "%H:%M"), ago(t))
                }
            },
            IntelLayer::Fires => match (&v.fires.error, v.fires.at) {
                (Some(e), 0) => e.clone(),
                (None, 0) => "Loading".into(),
                (_, at) => format!("{} hot spots, updated {}", thousands(v.fires.data.len() as f64), ago(at)),
            },
            IntelLayer::Aircraft | IntelLayer::Military | IntelLayer::Ships if !v.live => "Only known for right now".into(),
            IntelLayer::Sites => format!("{} places", feeds::sites().len()),
            IntelLayer::Channels => format!("{} broadcasters", feeds::channels().len()),
            IntelLayer::Custom if v.spots.iter().all(|s| s.0 != l) => "Add a file under Watch and tools".into(),
            IntelLayer::Aircraft | IntelLayer::Military | IntelLayer::Ships | IntelLayer::Cameras | IntelLayer::Disasters | IntelLayer::Alerts | IntelLayer::News | IntelLayer::Custom => {
                let mine = || v.spots.iter().filter(|s| s.0 == l).map(|s| &s.1);
                let n: usize = mine().map(|f| f.data.iter().filter(|s| s.current(v.t, v.live)).count()).sum();
                let at = mine().map(|f| f.at).max().unwrap_or(0);
                let what = match l {
                    IntelLayer::Aircraft => "in view",
                    IntelLayer::Ships => "around Finland",
                    IntelLayer::Alerts => "mapped",
                    IntelLayer::Cameras => "cameras",
                    _ => "shown",
                };
                match mine().find_map(|f| f.error.clone()) {
                    Some(e) if at == 0 => e,
                    Some(_) => format!("Offline. Last updated {}", ago(at)),
                    None if at == 0 => "Loading".into(),
                    None if l == IntelLayer::Aircraft && self.intel_ui.map.zoom() < 4.5 => format!("{} loaded, zoom in for more", thousands(n as f64)),
                    None => format!("{} {what}, {}", thousands(n as f64), ago(at)),
                }
            }
            IntelLayer::Cables => format!("{} cables, not every one is mapped", thousands(intel::cables().len() as f64)),
            IntelLayer::Quakes => match (&v.quakes.error, v.quakes.at) {
                (Some(e), 0) => e.clone(),
                (Some(_), at) => format!("Offline. Last updated {}", ago(at)),
                (None, 0) => "Loading".into(),
                (None, at) => format!("{} shown, updated {}", v.quakes.data.len(), ago(at)),
            },
            IntelLayer::Sats => {
                if v.sats.is_empty() {
                    "Pick a group below".into()
                } else if !v.live_sats.is_empty() {
                    format!("{} tracked", thousands(v.live_sats.len() as f64))
                } else if let Some(e) = v.sats.iter().find_map(|s| s.1.error.clone()) {
                    e
                } else {
                    "Loading".into()
                }
            }
        }
    }

    fn intel_layer_options(&mut self, ui: &mut egui::Ui, l: IntelLayer, v: &View) {
        match l {
            IntelLayer::DayNight | IntelLayer::Cables | IntelLayer::Custom => {}
            IntelLayer::Aurora => {
                ui.label(RichText::new("The chance of seeing the northern or southern lights, where the sky is dark and clear.").size(11.0).color(text_dim()));
            }
            IntelLayer::Wind => {
                for w in WindLevel::ALL {
                    ui.radio_value(&mut self.intel_ui.x.wind_level, w, RichText::new(w.label()).size(12.0));
                }
                let top = self.intel_ui.x.wind_level.top_speed() * 3.6;
                let dark = self.intel_ui.map.style.is_dark();
                legend(ui, &[(panels::wind_color(0.05, dark), "Calm"), (panels::wind_color(0.4, dark), &format!("{:.0}", top * 0.4)), (panels::wind_color(0.7, dark), &format!("{:.0}", top * 0.7)), (panels::wind_color(1.0, dark), &format!("{top:.0} km/h"))]);
            }
            IntelLayer::Rain => {
                ui.add(egui::Slider::new(&mut self.intel_ui.x.rain_opacity, 0.2..=1.0).show_value(false).text(RichText::new("Strength").size(11.0))).called("Rain strength");
                ui.checkbox(&mut self.intel_ui.x.us_radar, RichText::new("Live radar over the US").size(12.0));
                ui.label(RichText::new("Satellite rain covers the world but arrives several hours late. Move the time bar to replay it.").size(11.0).color(text_dim()));
            }
            IntelLayer::Ships | IntelLayer::Sites | IntelLayer::News | IntelLayer::Disasters => {
                let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
                for s in v.spots.iter().filter(|s| s.0 == l).flat_map(|s| s.1.data.iter()) {
                    *kinds.entry(&s.kind).or_default() += 1;
                }
                for (k, n) in kinds {
                    let mut on = !self.intel_ui.x.hidden.contains(k);
                    if ui.checkbox(&mut on, RichText::new(format!("{k} ({n})")).size(12.0)).changed() {
                        if on {
                            self.intel_ui.x.hidden.remove(k);
                        } else {
                            self.intel_ui.x.hidden.insert(k.to_string());
                        }
                    }
                }
                let note = match l {
                    IntelLayer::Ships => "Free live ship data covers the waters around Finland. Other seas need a paid service.",
                    IntelLayer::News => "Software reads the articles and can misjudge them. Open the source before you rely on it.",
                    _ => "",
                };
                if !note.is_empty() {
                    ui.label(RichText::new(note).size(11.0).color(text_dim()));
                }
            }
            IntelLayer::Aircraft | IntelLayer::Military => {
                ui.label(RichText::new(if l == IntelLayer::Aircraft { "Loads what is in view, area by area. Live Flights in Weather has routes and more detail." } else { "Worldwide. Shows only aircraft that send their position openly." }).size(11.0).color(text_dim()));
            }
            IntelLayer::Fires => {
                ui.label(RichText::new("Heat seen by the NOAA-20 satellite in the last day. Gas flares and volcanoes show up too.").size(11.0).color(text_dim()));
            }
            IntelLayer::Alerts => {
                legend(ui, &[(level_color(3), "Extreme"), (level_color(2), "Severe"), (level_color(1), "Moderate"), (level_color(0), "Minor")]);
            }
            IntelLayer::Cameras => {
                if ui.button(RichText::new("Open the camera wall").size(12.0)).clicked() {
                    (self.intel_ui.x.tab, self.intel_ui.x.side_open, self.intel_ui.picked) = (panels::SideTab::Cameras, true, None);
                }
            }
            IntelLayer::Channels => {
                ui.label(RichText::new("Pick one to open its own live page in your browser.").size(11.0).color(text_dim()));
            }
            IntelLayer::Quakes => {
                egui::ComboBox::from_id_salt("intel_quake_window").selected_text(self.intel_ui.window.label()).width(190.0).show_ui(ui, |ui| {
                    for w in QuakeWindow::ALL {
                        ui.selectable_value(&mut self.intel_ui.window, w, w.label());
                    }
                }).response.called("Earthquakes from");
                legend(ui, &[(quake_color(10.0), "<70 km deep"), (quake_color(100.0), "70–300"), (quake_color(400.0), ">300")]);
                for q in v.quakes.data.iter().take(3) {
                    let label = RichText::new(trim(&format!("M{:.1}  {}", q.mag, q.place), 34)).size(11.5);
                    if ui.add(egui::Button::new(label).frame(false)).on_hover_text(format!("{} · {}", q.place, ago(q.time))).clicked() {
                        self.intel_ui.follow = false;
                        self.intel_ui.picked = Some(Picked::Quake(q.id.clone()));
                        self.intel_ui.map.fly_to(q.lat, q.lon, Some(4.5));
                    }
                }
            }
            IntelLayer::Sats => {
                for g in SatGroup::ALL {
                    let mut on = self.intel_ui.groups.contains(&g);
                    let feed = v.sats.iter().find(|s| s.0 == g).map(|s| &s.1);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(9.0, 14.0), Sense::hover());
                        ui.painter().circle(r.center(), 4.0, sat_color(g), Stroke::new(1.0_f32, text_faint()));
                        if ui.checkbox(&mut on, RichText::new(g.label()).size(12.0)).changed() {
                            if on {
                                self.intel_ui.groups.push(g);
                            } else {
                                self.intel_ui.groups.retain(|x| *x != g);
                            }
                        }
                        if let Some(e) = feed.and_then(|f| f.error.as_ref()) {
                            let age = feed.filter(|f| f.at > 0).map(|f| format!(". Using orbits from {}.", ago(f.at))).unwrap_or_default();
                            ui.label(RichText::new("!").color(warn()).strong()).on_hover_text(format!("{e}{age}"));
                        }
                    });
                }
            }
        }
    }

    /// Search results in place of the layer list. Picking one switches its layer on.
    fn intel_results(&mut self, ui: &mut egui::Ui, q: &str, v: &View) {
        let mut go: Option<(IntelLayer, Picked, f64, f64, Option<f64>)> = None;
        let mut any = false;
        let mut row = |ui: &mut egui::Ui, color: Color32, name: &str, sub: &str| -> bool {
            any = true;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
            let resp = named(resp, egui::WidgetType::Button, format!("{name}. {sub}"));
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(6), subtle_hover());
            }
            ui.painter().circle_filled(pos2(r.left() + 9.0, r.center().y), 4.0, color);
            ui.painter().text(pos2(r.left() + 20.0, r.center().y - 7.0), Align2::LEFT_CENTER, trim(name, 32), egui::FontId::proportional(12.5), text());
            ui.painter().text(pos2(r.left() + 20.0, r.center().y + 7.0), Align2::LEFT_CENTER, trim(sub, 38), egui::FontId::proportional(10.5), text_dim());
            resp.clicked()
        };
        for l in v.live_sats.iter().filter(|l| l.sat().name.to_lowercase().contains(q) || l.sat().norad.to_string() == q).take(12) {
            if row(ui, sat_color(l.sat().group), &l.sat().name, l.sat().group.label()) {
                go = Some((IntelLayer::Sats, Picked::Sat(l.sat().norad), l.pos.lat, l.pos.lon, None));
            }
        }
        for (i, c) in intel::cables().iter().enumerate().filter(|(_, c)| c.name.to_lowercase().contains(q)).take(12) {
            if row(ui, CABLE, &c.name, "Undersea cable") {
                let span = (c.bbox.2 - c.bbox.0).max((c.bbox.3 - c.bbox.1) * 1.6).max(1.0);
                let zoom = (360.0 / span).log2() + 0.8;
                go = Some((IntelLayer::Cables, Picked::Cable(i), (c.bbox.1 + c.bbox.3) / 2.0, (c.bbox.0 + c.bbox.2) / 2.0, Some(zoom.clamp(2.0, 7.0))));
            }
        }
        for e in v.quakes.data.iter().filter(|e| e.place.to_lowercase().contains(q)).take(12) {
            if row(ui, quake_color(e.depth_km), &format!("M{:.1} {}", e.mag, e.place), &format!("Earthquake, {}", ago(e.time))) {
                go = Some((IntelLayer::Quakes, Picked::Quake(e.id.clone()), e.lat, e.lon, Some(4.5)));
            }
        }
        for s in v.spots.iter().flat_map(|s| s.1.data.iter()).chain(if self.intel_on(IntelLayer::Sites) { &[][..] } else { feeds::sites() }).filter(|s| s.title.to_lowercase().contains(q) || s.facts.iter().any(|f| matches!(f.0, "Tail number" | "MMSI" | "Call sign") && f.1.to_lowercase() == *q)).take(20) {
            if row(ui, color(s.layer), &s.title, &s.kind) {
                let (la, lo) = s.at(v.unix);
                go = Some((s.layer, Picked::Spot(Arc::new(s.clone())), la, lo, Some(7.0)));
            }
        }
        let mut cities = 0;
        for p in crate::map_view::places().iter().filter(|p| p.name.to_lowercase().starts_with(q)).take(6) {
            cities += 1;
            if row(ui, text_faint(), p.name, &coords(p.lat, p.lon)) {
                self.intel_ui.follow = false;
                self.intel_ui.map.fly_to(p.lat, p.lon, Some(6.0));
                self.intel_ui.search.clear();
            }
        }
        if !any && cities == 0 {
            ui.label(RichText::new("Nothing found in the layers that are on.").size(12.0).color(text_dim()));
        }
        if let Some((layer, pick, lat, lon, zoom)) = go {
            if !self.intel_on(layer) {
                self.p.settings.intel_layers.push(layer.key().into());
                self.dirty = true;
            }
            self.intel_ui.follow = false;
            self.intel_ui.picked = Some(pick);
            self.intel_ui.map.fly_to(lat, lon, zoom);
            self.intel_ui.search.clear();
        }
    }

    /// Details of the picked object, on the right.
    fn intel_inspector(&mut self, ui: &mut egui::Ui, map: Rect, v: &View) {
        let Some(picked) = self.intel_ui.picked.clone() else { return };
        let links = self.intel_place(&picked, v).map(|(la, lo)| self.intel_ui.x.links_for(v, &picked, la, lo)).unwrap_or_default();
        // As tall as its content was in the last frame, but clear of the zoom buttons.
        let tall = if self.intel_ui.inspect_h > 0.0 { self.intel_ui.inspect_h } else { 330.0 };
        let rect = Rect::from_min_size(pos2(map.right() - 312.0, map.top() + 12.0), vec2(300.0, (tall + 26.0).min(map.height() - 130.0).max(160.0)));
        overlay_panel(ui, rect, "intel_inspector", |ui| {
            let out = egui::ScrollArea::vertical().id_salt("intel_inspect_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            let close: bool;
            let head = |ui: &mut egui::Ui, kind: &str, color: Color32, title: &str| {
                let mut x = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(kind).size(11.0).strong().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        x = icon_button(ui, "×", "Close").clicked();
                    });
                });
                ui.add(egui::Label::new(RichText::new(title).size(16.0).strong()).wrap());
                ui.add_space(4.0);
                x
            };
            match &picked {
                Picked::Quake(id) => {
                    let Some(q) = v.quakes.data.iter().find(|q| q.id == *id) else {
                        if head(ui, "Earthquake", color(IntelLayer::Quakes), "No longer in this list") {
                            self.intel_ui.picked = None;
                        }
                        return;
                    };
                    close = head(ui, "Earthquake", quake_color(q.depth_km), &format!("M{:.1} · {}", q.mag, q.place));
                    let when = chrono::DateTime::from_timestamp(q.time, 0).map(|t| t.with_timezone(&chrono::Local).format("%b %-d, %H:%M").to_string()).unwrap_or_default();
                    fact(ui, "When", format!("{when} ({})", ago(q.time)));
                    fact(ui, "Depth", km_mi(q.depth_km));
                    fact(ui, "Location", coords(q.lat, q.lon));
                    if !q.mag_type.is_empty() {
                        fact(ui, "Magnitude", format!("{:.1} ({})", q.mag, q.mag_type));
                    }
                    if q.felt > 0 {
                        fact(ui, "Felt reports", thousands(q.felt as f64));
                    }
                    if let Some(a) = &q.alert {
                        fact(ui, "Impact alert", format!("{a} (USGS PAGER)"));
                    }
                    fact(ui, "Status", if q.reviewed { "Reviewed by a seismologist" } else { "Automatic, not yet reviewed" });
                    ui.add_space(4.0);
                    if !q.url.is_empty() && action_button(ui, "Open the USGS page", true).clicked() {
                        fsutil::open_url(&q.url);
                    }
                    if q.tsunami {
                        // The flag marks large events at sea. It doesn't say that there is a tsunami.
                        ui.label(RichText::new("Large enough at sea to be checked for a tsunami. See tsunami.gov.").size(11.0).color(text_dim()));
                    }
                }
                Picked::Sat(id) => {
                    let Some(l) = v.live_sats.iter().find(|l| l.sat().norad == *id) else {
                        if head(ui, "Satellite", color(IntelLayer::Sats), "Not in the groups that are on") {
                            self.intel_ui.picked = None;
                        }
                        return;
                    };
                    let s = l.sat();
                    close = head(ui, "Satellite", color(IntelLayer::Sats), &s.name);
                    fact(ui, "Group", s.group.label());
                    fact(ui, "Over", coords(l.pos.lat, l.pos.lon));
                    fact(ui, "Altitude", km_mi(l.pos.alt_km));
                    fact(ui, "Speed", format!("{:.2} km/s ({} mph)", l.pos.speed_kms, thousands(l.pos.speed_kms * 2236.936)));
                    fact(ui, "Orbit", format!("{:.0} min, inclined {:.1}°", s.period_min, s.inclination));
                    fact(ui, "Catalog", if s.intl.is_empty() { s.norad.to_string() } else { format!("{} · {}", s.norad, s.intl) });
                    fact(ui, "Orbit data", ago(s.epoch as i64));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if action_button(ui, if self.intel_ui.follow { "Stop following" } else { "Follow" }, !self.intel_ui.follow).clicked() {
                            self.intel_ui.follow = !self.intel_ui.follow;
                        }
                    });
                    ui.label(RichText::new("The line is one orbit over the ground. The ring is where it is above the horizon.").size(11.0).color(text_dim()));
                }
                Picked::Spot(s) => {
                    let label = if s.layer == IntelLayer::Alerts { "US weather alert" } else { s.kind.as_str() };
                    close = head(ui, label, color(s.layer), &s.title);
                    if !s.images.is_empty() {
                        let n = s.images.len();
                        self.intel_ui.view_no = self.intel_ui.view_no.min(n - 1);
                        panels::draw_pic(&mut self.intel_ui.x, ui, &s.images[self.intel_ui.view_no]);
                        if n > 1 {
                            ui.horizontal(|ui| {
                                for i in 0..n.min(8) {
                                    ui.selectable_value(&mut self.intel_ui.view_no, i, RichText::new(format!("View {}", i + 1)).size(11.0));
                                }
                            });
                        }
                    }
                    if s.from > 0 {
                        let word = if s.from as f64 > v.unix { "Starts" } else if s.layer == IntelLayer::News { "First seen" } else { "Since" };
                        let when = local(s.from as f64, "%b %-d, %H:%M");
                        fact(ui, word, if s.from as f64 > v.unix { when } else { format!("{when} ({})", ago(s.from)) });
                    }
                    if s.until > 0 && s.layer == IntelLayer::Alerts {
                        fact(ui, "Until", local(s.until as f64, "%b %-d, %H:%M"));
                    }
                    for (k, t) in &s.facts {
                        fact(ui, k, t.clone());
                    }
                    let (la, lo) = s.at(v.unix);
                    fact(ui, "Location", coords(la, lo));
                    if let Some((_, _, at)) = s.motion {
                        fact(ui, "Position", format!("Reported {}", ago(at as i64)));
                    }
                    ui.horizontal(|ui| {
                        if s.motion.is_some() && action_button(ui, if self.intel_ui.follow { "Stop following" } else { "Follow" }, !self.intel_ui.follow).clicked() {
                            self.intel_ui.follow = !self.intel_ui.follow;
                        }
                        let link = match s.layer {
                            IntelLayer::Channels => "Watch live",
                            IntelLayer::Cameras => "Play the video clip",
                            IntelLayer::News => "Open the article",
                            IntelLayer::Sites => "Open on Wikidata",
                            _ => "Open the source",
                        };
                        if !s.url.is_empty() && action_button(ui, link, true).clicked() {
                            fsutil::open_url(&s.url);
                        }
                    });
                    if !s.note.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&s.note).size(11.0).color(text_dim())).wrap());
                    }
                    ui.add(egui::Label::new(RichText::new(format!("Source: {}", s.layer.source())).size(11.0).color(text_dim())).wrap());
                }
                Picked::Cable(i) => {
                    let Some(c) = intel::cables().get(*i) else { return };
                    close = head(ui, "Undersea cable", CABLE, &c.name);
                    if !c.operator.is_empty() {
                        fact(ui, "Operator", c.operator.clone());
                    }
                    if c.year > 0 {
                        fact(ui, "In service", c.year.to_string());
                    }
                    fact(ui, "Mapped length", km_mi(c.length_km()));
                    let route = if c.guessed { "Part of this route is a guess." } else { "The route is approximate." };
                    ui.label(RichText::new(format!("{route} Mapped by OpenStreetMap volunteers, who haven't mapped every cable.")).size(11.0).color(text_dim()));
                    if ui.link(RichText::new("OpenStreetMap copyright and license").size(11.0)).clicked() {
                        fsutil::open_url("https://www.openstreetmap.org/copyright");
                    }
                }
            }
            if !links.is_empty() {
                ui.add_space(4.0);
                ui.separator();
                ui.label(RichText::new("Nearby").size(12.5).strong());
                for l in &links {
                    let km = if l.km < 0.5 { "Here".to_string() } else { km_mi(l.km) };
                    if panels::item_row(ui, l.color, &l.name, &format!("{} · {km}", l.kind), false).clicked() {
                        self.intel_show_layer(&l.pick);
                        self.intel_pick(l.pick.clone(), l.at, Some(5.0));
                    }
                }
            }
            if close {
                self.intel_ui.picked = None;
                self.intel_ui.follow = false;
            }
            });
            self.intel_ui.inspect_h = out.content_size.y;
        });
    }

    /// Where the picked thing is now.
    fn intel_place(&self, p: &Picked, v: &View) -> Option<(f64, f64)> {
        match p {
            Picked::Quake(id) => v.quakes.data.iter().find(|q| q.id == *id).map(|q| (q.lat, q.lon)),
            Picked::Spot(s) => Some(s.at(v.unix)),
            // A satellite passes over everything, and a cable is too long for "nearby" to mean much.
            Picked::Sat(_) | Picked::Cable(_) => None,
        }
    }

    /// Switches on the layer of something that is about to be shown.
    fn intel_show_layer(&mut self, p: &Picked) {
        let l = match p {
            Picked::Quake(_) => IntelLayer::Quakes,
            Picked::Sat(_) => IntelLayer::Sats,
            Picked::Cable(_) => IntelLayer::Cables,
            Picked::Spot(s) => s.layer,
        };
        if !self.intel_on(l) {
            self.intel_toggle(l);
        }
    }
}

/// Whether a box of `[south, north, west, east]` touches the view.
fn sees(p: &Projection, b: [f64; 4]) -> bool {
    Rect::from_two_pos(p.to_screen(b[1], b[2]), p.to_screen(b[0], b[3])).intersects(p.rect)
}

/// Reads "60.1,24.9,7" as latitude, longitude and zoom.
fn parse_place(s: &str) -> Option<(f64, f64, f64)> {
    let n: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    match n[..] {
        [la, lo, z] if la.abs() <= 85.0 && lo.abs() <= 180.0 && z.is_finite() => Some((la, lo, z)),
        _ => None,
    }
}

fn compass(deg: f32) -> &'static str {
    ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"][((deg / 45.0).round() as usize) % 8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!(thousands(1234567.0), "1,234,567");
        assert_eq!(thousands(999.6), "1,000");
        assert_eq!(thousands(-0.2), "0");
        assert_eq!(coords(-33.5, 151.25), "33.50°S, 151.25°E");
    }

    #[test]
    fn quake_circles_grow_with_magnitude() {
        assert!(quake_radius(2.5) < quake_radius(5.0) && quake_radius(5.0) < quake_radius(7.5));
        assert!(quake_radius(9.5) <= 30.0);
    }

    #[test]
    fn view_codes() {
        assert_eq!(parse_place("60.1,24.9,7"), Some((60.1, 24.9, 7.0)));
        for bad in ["", "1,2", "95,0,3", "a,b,c", "1,2,NaN"] {
            assert_eq!(parse_place(bad), None, "{bad}");
        }
        for (_, layers) in SCENES {
            assert_eq!(layers_from_names(layers).len(), layers.split(',').count());
        }
        assert_eq!((compass(0.0), compass(350.0), compass(134.0)), ("north", "north", "southeast"));
    }

    #[test]
    fn segment_distance() {
        assert_eq!(distance_to_segment(pos2(5.0, 3.0), pos2(0.0, 0.0), pos2(10.0, 0.0)), 3.0);
        assert_eq!(distance_to_segment(pos2(-3.0, 4.0), pos2(0.0, 0.0), pos2(0.0, 0.0)), 5.0);
    }
}
