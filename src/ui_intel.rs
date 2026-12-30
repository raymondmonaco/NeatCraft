//! The Intel section: one world map with day and night, undersea cables, earthquakes and satellites
//! as layers that switch on and off. The data comes from [`crate::intel`], the map from
//! [`crate::map_view`].

use crate::app::App;
use crate::fsutil;
use crate::intel::{self, LiveSat, Quake, QuakeWindow, Sat, SatGroup, SharedFeed, SharedSky};
use crate::map_view::{draw_path, map_controls, map_text, shield, MapFrame, MapStyle, MapView};
use crate::theme::*;
use crate::ui_home::{ago, trim};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntelLayer {
    DayNight,
    Cables,
    Quakes,
    Sats,
}

impl IntelLayer {
    pub const ALL: [IntelLayer; 4] = [IntelLayer::DayNight, IntelLayer::Cables, IntelLayer::Quakes, IntelLayer::Sats];

    /// Used in saved settings and in `--page intel:quakes,satellites`.
    pub fn key(self) -> &'static str {
        match self {
            IntelLayer::DayNight => "daynight",
            IntelLayer::Cables => "cables",
            IntelLayer::Quakes => "quakes",
            IntelLayer::Sats => "satellites",
        }
    }

    fn name(self) -> &'static str {
        match self {
            IntelLayer::DayNight => "Day and night",
            IntelLayer::Cables => "Undersea cables",
            IntelLayer::Quakes => "Earthquakes",
            IntelLayer::Sats => "Satellites",
        }
    }

    fn color(self) -> Color32 {
        match self {
            IntelLayer::DayNight => Color32::from_rgb(244, 190, 84),
            IntelLayer::Cables => CABLE,
            IntelLayer::Quakes => Color32::from_rgb(240, 98, 72),
            IntelLayer::Sats => Color32::from_rgb(150, 160, 246),
        }
    }
}

const CABLE: Color32 = Color32::from_rgb(46, 176, 172);

#[derive(Clone, Debug, PartialEq)]
enum Picked {
    Quake(String),
    Sat(u64),
    Cable(usize),
}

pub struct IntelUiState {
    map: MapView,
    framed: bool,
    quakes: [SharedFeed<Quake>; 3],
    window: QuakeWindow,
    sats: [SharedFeed<Sat>; 6],
    groups: Vec<SatGroup>,
    sky: SharedSky,
    picked: Option<Picked>,
    /// Keep the map centred on the picked satellite.
    follow: bool,
    /// Ground track of a satellite, and when it was computed.
    track: Option<(u64, f64, Vec<(f64, f64)>)>,
    search: String,
}

impl Default for IntelUiState {
    fn default() -> Self {
        Self {
            map: MapView::new(22.0, -30.0, 2.0),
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
        }
    }
}

fn snapshot<T>(f: &SharedFeed<T>) -> intel::Feed<T> {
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

fn coords(lat: f64, lon: f64) -> String {
    format!("{:.2}°{}, {:.2}°{}", lat.abs(), if lat >= 0.0 { "N" } else { "S" }, lon.abs(), if lon >= 0.0 { "E" } else { "W" })
}

fn thousands(n: f64) -> String {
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

fn km_mi(km: f64) -> String {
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

fn draw_quakes(frame: &MapFrame, quakes: &[Quake], unix: f64, dark_map: bool, pointer: Option<Pos2>, picked: Option<&str>) -> Option<usize> {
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
        if unix - (q.time as f64) < 3600.0 {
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

/// A layer row: colour, name, status and a switch. Returns true when clicked.
fn layer_row(ui: &mut egui::Ui, name: &str, color: Color32, on: bool, status: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, name));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(6), subtle_hover());
    }
    p.rect_filled(Rect::from_min_size(r.left_top() + vec2(4.0, 8.0), vec2(3.0, 20.0)), CornerRadius::same(2), if on { color } else { track_bg() });
    p.text(pos2(r.left() + 15.0, r.center().y - 7.0), Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), if on { text() } else { text_dim() });
    p.text(pos2(r.left() + 15.0, r.center().y + 8.0), Align2::LEFT_CENTER, status, egui::FontId::proportional(10.5), text_dim());
    let sw = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(28.0, 16.0));
    p.rect_filled(sw, CornerRadius::same(8), if on { accent() } else { track_bg() });
    let knob = pos2(if on { sw.right() - 8.0 } else { sw.left() + 8.0 }, sw.center().y);
    p.circle_filled(knob, 6.0, Color32::WHITE);
    resp.clicked()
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
            ui.label(RichText::new(*t).size(10.5).color(text_dim()));
            ui.add_space(3.0);
        }
    });
}

fn overlay_panel(ui: &mut egui::Ui, rect: Rect, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    shield(ui, rect, id);
    ui.painter().rect_filled(rect, CornerRadius::same(10), card_bg());
    ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
    let inner = rect.shrink(12.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)).id_salt(id));
    child.set_clip_rect(rect.shrink(2.0).intersect(ui.clip_rect()));
    add(&mut child);
}

// ------------------------------------------------------------ the page

fn inspector_height(p: &Picked) -> f32 {
    match p {
        Picked::Quake(_) => 330.0,
        Picked::Sat(_) => 352.0,
        Picked::Cable(_) => 230.0,
    }
}

struct View {
    quakes: intel::Feed<Quake>,
    sats: Vec<(SatGroup, intel::Feed<Sat>)>,
    live: Arc<Vec<LiveSat>>,
    unix: f64,
}

impl App {
    fn intel_on(&self, l: IntelLayer) -> bool {
        self.p.settings.intel_layers.iter().any(|k| k == l.key())
    }

    /// Shows only the named layers, for `--page intel:quakes,satellites`.
    pub fn set_intel_layers(&mut self, names: &str) {
        let on: Vec<String> = IntelLayer::ALL.iter().map(|l| l.key().to_string()).filter(|k| names.split(',').any(|n| n.trim() == k)).collect();
        if !on.is_empty() {
            self.p.settings.intel_layers = on;
        }
    }

    pub fn page_intel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let unix = unix_now();
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());

        // Ask for what the visible layers need. Each call returns at once unless the data is due.
        let win = QuakeWindow::ALL.iter().position(|w| *w == self.intel_ui.window).unwrap_or(0);
        if self.intel_on(IntelLayer::Quakes) {
            intel::refresh_quakes(&self.intel_ui.quakes[win], self.intel_ui.window);
        }
        let mut sats = vec![];
        if self.intel_on(IntelLayer::Sats) {
            for (g, feed) in SatGroup::ALL.iter().zip(&self.intel_ui.sats) {
                if self.intel_ui.groups.contains(g) {
                    intel::refresh_sats(feed, *g);
                    sats.push((*g, snapshot(feed)));
                }
            }
        }
        let live = if sats.is_empty() {
            Arc::new(vec![])
        } else {
            // Up close a satellite crosses the screen quickly, so move it more often there.
            let step = if self.intel_ui.map.zoom() > 5.0 { 0.2 } else { 1.0 };
            let (live, at) = self.intel_ui.sky.lock().map(|s| (s.live.clone(), s.at)).unwrap_or_default();
            if unix - at >= step || at > unix {
                intel::propagate(&self.intel_ui.sky, sats.iter().map(|s| s.1.data.clone()).collect(), unix);
            }
            // The last computed list can hold a group that was just switched off.
            let groups = &self.intel_ui.groups;
            if live.iter().all(|l| groups.contains(&l.sat().group)) {
                live
            } else {
                Arc::new(live.iter().filter(|l| groups.contains(&l.sat().group)).cloned().collect())
            }
        };
        let v = View { quakes: snapshot(&self.intel_ui.quakes[win]), sats, live, unix };

        let panel_w = 262.0;
        if !self.intel_ui.framed {
            self.intel_ui.framed = true;
            self.intel_ui.map.style = if is_dark() { MapStyle::Night } else { MapStyle::Day };
        }
        self.intel_map(ui, rect, &v);
        ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);

        let left = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(panel_w, (rect.height() - 24.0).max(200.0)));
        self.intel_layers_panel(ui, left, &v);
        self.intel_inspector(ui, rect, &v);

        // Positions, the night side and the pulse on new earthquakes all move with time.
        let pulsing = self.intel_on(IntelLayer::Quakes) && v.quakes.data.iter().any(|q| unix - (q.time as f64) < 3600.0);
        ctx.request_repaint_after(Duration::from_millis(if self.intel_ui.follow { 50 } else if pulsing { 100 } else if self.intel_ui.map.zoom() > 5.0 { 200 } else { 1000 }));
    }

    fn intel_map(&mut self, ui: &mut egui::Ui, rect: Rect, v: &View) {
        // Following: keep the satellite in the middle until the person drags the map.
        if self.intel_ui.map.dragged {
            self.intel_ui.follow = false;
            self.intel_ui.map.dragged = false;
        }
        if let (true, Some(Picked::Sat(id))) = (self.intel_ui.follow, &self.intel_ui.picked) {
            if let Some(l) = v.live.iter().find(|l| l.sat().norad == *id) {
                self.intel_ui.map.fly_to(l.pos.lat, l.pos.lon, None);
            }
        }

        let frame = self.intel_ui.map.show(ui, rect);
        let dark_map = self.intel_ui.map.style.is_dark();
        let pointer = frame.response.hover_pos();
        let picked = self.intel_ui.picked.clone();

        if self.intel_on(IntelLayer::DayNight) {
            draw_day_night(&frame, v.unix, dark_map);
        }
        let mut hit: Option<(Picked, String)> = None;
        if self.intel_on(IntelLayer::Cables) {
            let sel = if let Some(Picked::Cable(i)) = &picked { Some(*i) } else { None };
            if let Some(i) = draw_cables(&frame, dark_map, pointer, sel) {
                hit = Some((Picked::Cable(i), intel::cables()[i].name.clone()));
            }
        }
        let mut taken = vec![];
        self.intel_ui.map.draw_labels(&frame, &mut taken);
        if self.intel_on(IntelLayer::Quakes) {
            let sel = if let Some(Picked::Quake(id)) = &picked { Some(id.as_str()) } else { None };
            if let Some(i) = draw_quakes(&frame, &v.quakes.data, v.unix, dark_map, pointer, sel) {
                let q = &v.quakes.data[i];
                hit = Some((Picked::Quake(q.id.clone()), format!("M{:.1} · {}", q.mag, q.place)));
            }
        }
        if self.intel_on(IntelLayer::Sats) {
            let sel = if let Some(Picked::Sat(id)) = &picked { Some(*id) } else { None };
            if let Some(l) = sel.and_then(|id| v.live.iter().find(|l| l.sat().norad == id)) {
                let c = if dark_map { sat_color(l.sat().group) } else { accent() };
                let fresh = matches!(&self.intel_ui.track, Some((id, at, _)) if *id == l.sat().norad && (v.unix - at).abs() < 60.0);
                if !fresh {
                    self.intel_ui.track = Some((l.sat().norad, v.unix, l.sat().ground_track(v.unix)));
                }
                if let Some((_, _, pts)) = &self.intel_ui.track {
                    draw_path(&frame, pts, Stroke::new(1.6_f32, with_alpha(c, 190)));
                }
                let area = intel::ground_circle(l.pos.lat, l.pos.lon, intel::footprint_km(l.pos.alt_km));
                draw_path(&frame, &area, Stroke::new(1.2_f32, with_alpha(c, 120)));
            }
            if let Some(i) = draw_sats(&frame, &v.live, dark_map, pointer, sel) {
                let s = v.live[i].sat();
                hit = Some((Picked::Sat(s.norad), s.name.clone()));
            }
        }

        if let (Some((_, name)), Some(p)) = (&hit, pointer) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let c = if dark_map { Color32::WHITE } else { Color32::from_rgb(24, 28, 38) };
            let right_half = p.x > rect.center().x;
            let (align, off) = if right_half { (Align2::RIGHT_BOTTOM, vec2(-10.0, -8.0)) } else { (Align2::LEFT_BOTTOM, vec2(10.0, -8.0)) };
            map_text(&frame, p + off, align, &trim(name, 60), 13.0, c, dark_map);
        }
        if frame.response.clicked() {
            self.intel_ui.follow = false;
            self.intel_ui.picked = hit.map(|h| h.0);
        }

        let mut credit = vec![];
        if self.intel_on(IntelLayer::Quakes) {
            credit.push("Earthquakes: USGS");
        }
        if self.intel_on(IntelLayer::Sats) {
            credit.push("Orbits: CelesTrak");
        }
        if self.intel_on(IntelLayer::Cables) {
            credit.push("Cables: © OpenStreetMap contributors");
        }
        // The details panel sits above the zoom buttons unless the window is too short for both.
        let covered = self.intel_ui.picked.as_ref().is_some_and(|p| rect.height() < inspector_height(p) + 130.0);
        let inset = if covered { 312.0 } else { 0.0 };
        map_controls(ui, &mut self.intel_ui.map, &frame, inset, &credit.join(" · "));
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
            ui.add(egui::TextEdit::singleline(&mut self.intel_ui.search).hint_text("Find a satellite, cable or place").desired_width(f32::INFINITY));
            egui::ScrollArea::vertical().id_salt("intel_scroll").auto_shrink([false, false]).show(ui, |ui| {
                let q = self.intel_ui.search.trim().to_lowercase();
                if q.len() >= 2 {
                    self.intel_results(ui, &q, v);
                    return;
                }
                for l in IntelLayer::ALL {
                    let on = self.intel_on(l);
                    let status = if on { self.intel_status(l, v) } else { "Off".into() };
                    if layer_row(ui, l.name(), l.color(), on, &status) {
                        let keys = &mut self.p.settings.intel_layers;
                        if on {
                            keys.retain(|k| k != l.key());
                        } else {
                            keys.push(l.key().into());
                        }
                        self.dirty = true;
                    }
                    if on {
                        ui.indent(l.key(), |ui| self.intel_layer_options(ui, l, v));
                        ui.add_space(4.0);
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
                } else if !v.live.is_empty() {
                    format!("{} tracked", thousands(v.live.len() as f64))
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
            IntelLayer::DayNight | IntelLayer::Cables => {}
            IntelLayer::Quakes => {
                egui::ComboBox::from_id_salt("intel_quake_window").selected_text(self.intel_ui.window.label()).width(190.0).show_ui(ui, |ui| {
                    for w in QuakeWindow::ALL {
                        ui.selectable_value(&mut self.intel_ui.window, w, w.label());
                    }
                });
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
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(6), subtle_hover());
            }
            ui.painter().circle_filled(pos2(r.left() + 9.0, r.center().y), 4.0, color);
            ui.painter().text(pos2(r.left() + 20.0, r.center().y - 7.0), Align2::LEFT_CENTER, trim(name, 32), egui::FontId::proportional(12.5), text());
            ui.painter().text(pos2(r.left() + 20.0, r.center().y + 7.0), Align2::LEFT_CENTER, trim(sub, 38), egui::FontId::proportional(10.5), text_dim());
            resp.clicked()
        };
        for l in v.live.iter().filter(|l| l.sat().name.to_lowercase().contains(q) || l.sat().norad.to_string() == q).take(12) {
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
        let rect = Rect::from_min_size(pos2(map.right() - 312.0, map.top() + 12.0), vec2(300.0, inspector_height(&picked).min(map.height() - 24.0)));
        overlay_panel(ui, rect, "intel_inspector", |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            let close: bool;
            let head = |ui: &mut egui::Ui, kind: &str, color: Color32, title: &str| {
                let mut x = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(kind).size(11.0).strong().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        x = ui.add(egui::Button::new(RichText::new("×").size(16.0)).frame(false)).on_hover_text("Close").clicked();
                    });
                });
                ui.add(egui::Label::new(RichText::new(title).size(16.0).strong()).wrap());
                ui.add_space(4.0);
                x
            };
            match &picked {
                Picked::Quake(id) => {
                    let Some(q) = v.quakes.data.iter().find(|q| q.id == *id) else {
                        if head(ui, "Earthquake", IntelLayer::Quakes.color(), "No longer in this list") {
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
                    let Some(l) = v.live.iter().find(|l| l.sat().norad == *id) else {
                        if head(ui, "Satellite", IntelLayer::Sats.color(), "Not in the groups that are on") {
                            self.intel_ui.picked = None;
                        }
                        return;
                    };
                    let s = l.sat();
                    close = head(ui, "Satellite", IntelLayer::Sats.color(), &s.name);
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
            if close {
                self.intel_ui.picked = None;
                self.intel_ui.follow = false;
            }
        });
    }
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
    fn segment_distance() {
        assert_eq!(distance_to_segment(pos2(5.0, 3.0), pos2(0.0, 0.0), pos2(10.0, 0.0)), 3.0);
        assert_eq!(distance_to_segment(pos2(-3.0, 4.0), pos2(0.0, 0.0), pos2(0.0, 0.0)), 5.0);
    }
}
