//! Weather Studio → Live Flights: aircraft over the shared map, with a detail panel.

use crate::app::App;
use crate::flights::{self, airline, cells_for_view, Aircraft, Feed, Kind, Lookup, RouteState};
use crate::map_view::{airports, draw_path, great_circle, map_controls, map_text, shield, Airport, MapFrame, MapStyle, MapView, Raster};
use crate::theme::*;
use crate::weather_pro::{haversine_km, overlay_tile_url, RadarLayer, NEXRAD_LOOP_FRAMES};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind};

const PANEL_W: f32 = 316.0;
const MAX_ALT: f32 = 45_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    All,
    Airline,
    Light,
    Helicopter,
    Military,
}

impl Show {
    const ALL: [Show; 5] = [Show::All, Show::Airline, Show::Light, Show::Helicopter, Show::Military];

    fn label(self) -> &'static str {
        match self {
            Show::All => "All",
            Show::Airline => "Airlines",
            Show::Light => "Light",
            Show::Helicopter => "Helicopters",
            Show::Military => "Military",
        }
    }

    fn keeps(self, a: &Aircraft) -> bool {
        match self {
            Show::All => true,
            Show::Airline => airline(&a.callsign).is_some(),
            Show::Light => matches!(a.kind, Kind::Light | Kind::Glider),
            Show::Helicopter => a.kind == Kind::Helicopter,
            Show::Military => a.military,
        }
    }
}

pub struct FlightsUi {
    map: MapView,
    feed: Feed,
    selected: Option<String>,
    /// Last known state of the selected aircraft, kept if it drops off the feed.
    last_seen: Option<Aircraft>,
    follow: bool,
    query: String,
    show: Show,
    alt: (f32, f32),
    ground: bool,
    radar: bool,
    radar_opacity: f32,
    show_airports: bool,
    options_open: bool,
    icons: Option<egui::TextureHandle>,
    /// Where the map was first centred. It moves with the Weather location until the person moves the map.
    home: Option<(f64, f64)>,
    moved: bool,
}

impl Default for FlightsUi {
    fn default() -> Self {
        let mut map = MapView::new(39.8, -98.6, 5.0);
        map.style = if is_dark() { MapStyle::Night } else { MapStyle::Day };
        Self {
            map,
            feed: Feed::default(),
            selected: None,
            last_seen: None,
            follow: false,
            query: String::new(),
            show: Show::All,
            alt: (0.0, MAX_ALT),
            ground: true,
            radar: false,
            radar_opacity: 0.6,
            show_airports: true,
            options_open: false,
            icons: None,
            home: None,
            moved: false,
        }
    }
}

impl FlightsUi {
    /// Finds a flight anywhere in the world and opens it.
    pub fn find(&mut self, q: &str) {
        self.query = q.to_uppercase();
        self.feed.lookup(q);
    }

    fn select(&mut self, a: &Aircraft, fly: bool) {
        self.selected = Some(a.hex.clone());
        self.last_seen = Some(a.clone());
        self.follow = false;
        self.map.dragged = false;
        if fly {
            let (la, lo) = a.position_at(flights::now());
            self.map.fly_to(la, lo, Some(self.map.zoom().max(7.0)));
        }
    }

    fn deselect(&mut self) {
        self.selected = None;
        self.last_seen = None;
        self.follow = false;
    }
}

// ------------------------------------------------------------ marker icons

const ICON_PX: usize = 96;
const KINDS: [Kind; 6] = [Kind::Jet, Kind::Heavy, Kind::Light, Kind::Helicopter, Kind::Glider, Kind::Vehicle];

/// Right half of each outline, nose up, from the nose to the tail in a -1..1 box.
fn half_outline(k: Kind) -> &'static [(f32, f32)] {
    match k {
        Kind::Jet => &[(0.0, -0.92), (0.09, -0.78), (0.11, -0.3), (0.86, 0.26), (0.86, 0.42), (0.11, 0.18), (0.08, 0.6), (0.34, 0.8), (0.34, 0.92), (0.0, 0.82)],
        Kind::Heavy => &[(0.0, -0.98), (0.13, -0.84), (0.15, -0.34), (0.4, -0.14), (0.4, -0.26), (0.52, -0.26), (0.52, -0.05), (0.97, 0.28), (0.97, 0.44), (0.15, 0.2), (0.11, 0.62), (0.42, 0.82), (0.42, 0.95), (0.0, 0.86)],
        Kind::Light => &[(0.0, -0.72), (0.1, -0.62), (0.12, -0.32), (0.88, -0.27), (0.88, -0.03), (0.11, 0.02), (0.06, 0.5), (0.34, 0.54), (0.34, 0.7), (0.0, 0.72)],
        Kind::Helicopter => &[(0.0, -0.5), (0.17, -0.4), (0.22, -0.1), (0.15, 0.16), (0.05, 0.28), (0.05, 0.72), (0.2, 0.72), (0.2, 0.84), (0.0, 0.84)],
        Kind::Glider => &[(0.0, -0.6), (0.06, -0.5), (0.07, -0.2), (0.98, -0.12), (0.98, -0.02), (0.06, 0.02), (0.04, 0.5), (0.24, 0.54), (0.24, 0.64), (0.0, 0.66)],
        Kind::Vehicle => &[(0.0, -0.42), (0.26, -0.32), (0.26, 0.42), (0.0, 0.42)],
    }
}

/// All markers side by side, white with a dark edge, so that one texture and one mesh draw them all.
pub(crate) fn icon_atlas() -> egui::ColorImage {
    let (n, s) = (KINDS.len(), ICON_PX as f32);
    let mut out = Raster::new(ICON_PX * n, ICON_PX, Color32::TRANSPARENT);
    for (i, k) in KINDS.into_iter().enumerate() {
        let at = |x: f32, y: f32| (s * (i as f32 + 0.5) + x * s * 0.44, s * 0.5 + y * s * 0.44);
        let half = half_outline(k);
        let mut ring: Vec<(f32, f32)> = half.iter().map(|p| at(p.0, p.1)).collect();
        ring.extend(half.iter().rev().filter(|p| p.0 > 0.0).map(|p| at(-p.0, p.1)));
        let mut closed = ring.clone();
        closed.push(ring[0]);
        let mut lines = vec![closed];
        let mut white = Vec::new();
        if k == Kind::Helicopter {
            white = vec![vec![at(-0.62, -0.72), at(0.62, 0.52)], vec![at(0.62, -0.72), at(-0.62, 0.52)]];
            lines.extend(white.iter().cloned());
        }
        out.stroke(&lines, 11.0, Color32::from_black_alpha(205));
        out.fill(&[ring], Color32::WHITE);
        out.stroke(&white, 5.0, Color32::WHITE);
    }
    out.into_image()
}

pub(crate) fn add_icon(mesh: &mut egui::Mesh, at: Pos2, size: f32, heading: f64, kind: Kind, color: Color32) {
    let i = KINDS.iter().position(|k| *k == kind).unwrap_or(0) as f32;
    let n = KINDS.len() as f32;
    let (s, c) = (heading.to_radians().sin() as f32, heading.to_radians().cos() as f32);
    let base = mesh.vertices.len() as u32;
    for (x, y) in [(-0.5f32, -0.5f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
        let p = vec2(x * size, y * size);
        mesh.vertices.push(egui::epaint::Vertex { pos: at + vec2(p.x * c - p.y * s, p.x * s + p.y * c), uv: pos2((i + x + 0.5) / n, y + 0.5), color });
    }
    mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

pub(crate) fn icon_size(kind: Kind, zoom: f64) -> f32 {
    let base = (14.0 + (zoom - 5.0) * 3.0).clamp(7.0, 32.0) as f32;
    base * match kind {
        Kind::Heavy => 1.22,
        Kind::Jet | Kind::Helicopter => 1.0,
        Kind::Light | Kind::Glider => 0.86,
        Kind::Vehicle => 0.6,
    }
}

/// Altitude color scale: warm near the ground, cool at cruise.
const ALT_STOPS: [(f32, [u8; 3]); 6] = [(0.0, [255, 138, 76]), (5_000.0, [255, 190, 70]), (12_000.0, [168, 220, 92]), (22_000.0, [64, 208, 178]), (32_000.0, [84, 172, 255]), (42_000.0, [178, 136, 255])];

fn alt_color(alt: Option<f64>, dark: bool) -> Color32 {
    let c = match alt {
        None => Color32::from_rgb(150, 160, 174),
        Some(a) => {
            let a = a as f32;
            let i = ALT_STOPS.iter().rposition(|s| s.0 <= a).unwrap_or(0);
            let (lo, hi) = (ALT_STOPS[i], ALT_STOPS[(i + 1).min(ALT_STOPS.len() - 1)]);
            let t = if hi.0 > lo.0 { ((a - lo.0) / (hi.0 - lo.0)).clamp(0.0, 1.0) } else { 0.0 };
            let rgb = |s: [u8; 3]| Color32::from_rgb(s[0], s[1], s[2]);
            lerp_color(rgb(lo.1), rgb(hi.1), t)
        }
    };
    if dark { c } else { lerp_color(c, Color32::BLACK, 0.16) }
}

// ------------------------------------------------------------ text helpers

fn thousands(v: f64) -> String {
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if v <= -0.5 { format!("-{out}") } else { out }
}

fn alt_text(a: &Aircraft) -> String {
    match (a.on_ground, a.alt_ft) {
        (true, _) => "On the ground".into(),
        (_, Some(v)) => format!("{} ft", thousands(v)),
        _ => "Unknown".into(),
    }
}

fn dist_text(km: f64, miles: bool) -> String {
    if miles { format!("{} mi", thousands(km * 0.621371)) } else { format!("{} km", thousands(km)) }
}

fn compass8(deg: f64) -> &'static str {
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][(deg.rem_euclid(360.0) / 45.0).round() as usize % 8]
}

fn nice_type(a: &Aircraft) -> String {
    if a.type_name.is_empty() {
        return if a.type_code.is_empty() { "Aircraft type not reported".into() } else { a.type_code.clone() };
    }
    a.type_name.clone()
}

fn matches(a: &Aircraft, q: &str) -> bool {
    let has = |s: &str| s.to_uppercase().contains(q);
    has(&a.callsign) || has(&a.reg) || a.hex.to_uppercase() == q || a.type_code.to_uppercase() == q || airline(&a.callsign).is_some_and(|n| q.len() > 2 && has(n))
}

fn float_panel(ui: &egui::Ui, r: Rect, id: &str) {
    shield(ui, r, id);
    ui.painter().rect_filled(r, CornerRadius::same(10), card_bg());
    ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
}

fn row(ui: &mut egui::Ui, title: &str, sub: &str, icon: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let resp = named(resp, egui::WidgetType::Button, format!("{title}. {sub}")).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(6), subtle_hover());
    }
    ui.painter().circle_filled(pos2(r.left() + 12.0, r.center().y), 4.0, icon);
    let p = ui.painter_at(r);
    p.text(r.min + vec2(24.0, 3.0), Align2::LEFT_TOP, title, FontId::proportional(13.0), text());
    p.text(r.min + vec2(24.0, 19.0), Align2::LEFT_TOP, sub, FontId::proportional(11.0), text_dim());
    resp
}

// ------------------------------------------------------------ the page

impl App {
    pub fn wtab_flights(&mut self, ui: &mut egui::Ui, home: (f64, f64)) {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let miles = self.p.settings.weather_use_f;
        let f = &mut self.weather_ui.flights;
        if !f.moved && f.home != Some(home) {
            f.home = Some(home);
            f.map.jump(home.0, home.1, 6.6);
        }
        let now = flights::now();

        if let Lookup::Found(hex) = f.feed.lookup_state() {
            f.feed.clear_lookup();
            if let Some(a) = f.feed.snapshot().list.iter().find(|a| a.hex == hex).cloned() {
                f.query.clear();
                f.select(&a, true);
            }
        }

        let snap = f.feed.snapshot();
        if let Some(h) = &f.selected {
            if let Some(a) = snap.list.iter().find(|a| a.hex == *h) {
                f.last_seen = Some(a.clone());
            }
        }
        if f.follow {
            if f.map.dragged {
                f.follow = false;
            } else if let Some(a) = &f.last_seen {
                let (la, lo) = a.position_at(now);
                f.map.fly_to(la, lo, None);
            }
        }
        f.map.dragged = false;

        let zoom_before = f.map.zoom();
        let frame = f.map.show(ui, rect);
        f.moved |= f.map.dragged || f.selected.is_some() || (f.home.is_some() && (frame.zoom - zoom_before).abs() > 0.01);
        let dark = f.map.style.is_dark();
        let (s, n) = frame.proj.lat_range();
        let (cells, covered) = cells_for_view(f.map.center(), s, n, frame.proj.lon_span());
        f.feed.watch(cells, f.selected.clone());

        if f.radar {
            // A new image comes out every five minutes.
            f.map.draw_tiles(&frame, f.radar_opacity, 300, 9, |z, x, y| overlay_tile_url(RadarLayer::NoaaNexradLoop, z, x, y, NEXRAD_LOOP_FRAMES.len() - 1));
        }

        let shown: Vec<&Aircraft> = snap
            .list
            .iter()
            .filter(|a| f.selected.as_ref() == Some(&a.hex) || (f.show.keeps(a) && if a.on_ground { f.ground } else { a.alt_ft.is_none_or(|v| v as f32 >= f.alt.0 && (f.alt.1 >= MAX_ALT || v as f32 <= f.alt.1)) }))
            .collect();

        // Selected flight: its route, then the track seen so far.
        let sel = f.last_seen.clone();
        let route = sel.as_ref().map(|a| f.feed.route(a));
        let mut ends: Vec<String> = Vec::new();
        let mut taken = Vec::new();
        if let Some(a) = &sel {
            let here = a.position_at(now);
            if let Some(RouteState::Known(r)) = &route {
                if let Some((from, to)) = r.leg(here) {
                    let c = if dark { Color32::from_rgb(150, 164, 186) } else { Color32::from_rgb(110, 118, 136) };
                    draw_path(&frame, &great_circle((from.lat, from.lon), here, 48), Stroke::new(1.8_f32, with_alpha(c, 170)));
                    let ahead: Vec<Pos2> = great_circle(here, (to.lat, to.lon), 96).iter().map(|p| frame.proj.to_screen(p.0, p.1)).collect();
                    // Dash whole stretches, so that the pattern doesn't restart at every point.
                    let half = (frame.proj.scale / 2.0) as f32;
                    for part in ahead.chunk_by(|a, b| (a.x - b.x).abs() < half) {
                        frame.painter.extend(Shape::dashed_line(part, Stroke::new(1.8_f32, c), 7.0, 5.0));
                    }
                    ends = [from, to].map(|s| s.code.clone()).to_vec();
                    for st in [from, to] {
                        let p = frame.proj.to_screen(st.lat, st.lon);
                        frame.painter.circle(p, 5.0, card_bg(), Stroke::new(2.0_f32, accent()));
                        taken.push(map_text(&frame, p + vec2(9.0, 0.0), Align2::LEFT_CENTER, &st.code, 13.0, if dark { Color32::WHITE } else { Color32::BLACK }, dark));
                    }
                }
            }
            let trail = f.feed.trail(&a.hex);
            for w in trail.windows(2) {
                draw_path(&frame, &[(w[0].lat, w[0].lon), (w[1].lat, w[1].lon)], Stroke::new(3.0_f32, alt_color(Some(w[1].alt_ft), dark)));
            }
            if let Some(l) = trail.last() {
                draw_path(&frame, &[(l.lat, l.lon), here], Stroke::new(3.0_f32, alt_color(a.alt_ft, dark)));
            }
        }

        let hovered_airport = if f.show_airports { draw_airports(&frame, &mut taken, &ends, dark) } else { None };
        f.map.draw_labels(&frame, &mut taken);

        // Aircraft, in one mesh.
        let icons = f.icons.get_or_insert_with(|| ui.ctx().load_texture("flight_icons", icon_atlas(), egui::TextureOptions::LINEAR)).id();
        let mut mesh = egui::Mesh::with_texture(icons);
        let pointer = frame.response.hover_pos().filter(|_| frame.response.hovered());
        let view = rect.expand(20.0);
        let mut near: Option<(f32, &Aircraft, Pos2)> = None;
        let mut in_view = 0;
        let mut fastest = 0.0f64;
        let mut labels: Vec<(&Aircraft, Pos2)> = Vec::new();
        let mut sel_at = None;
        let pulse = (now * 3.0).sin() as f32 * 0.5 + 0.5;
        for &a in &shown {
            let (la, lo) = a.position_at(now);
            let p = frame.proj.to_screen(la, lo);
            if !view.contains(p) {
                continue;
            }
            in_view += 1;
            fastest = fastest.max(if a.on_ground { 0.0 } else { a.gs_kt.unwrap_or(0.0) });
            if a.emergency().is_some() {
                frame.painter.circle(p, 14.0 + pulse * 8.0, with_alpha(bad(), 40), Stroke::new(1.5_f32, bad()));
            }
            if f.selected.as_ref() == Some(&a.hex) {
                sel_at = Some((a, p));
            } else {
                let c = if a.emergency().is_some() { bad() } else { alt_color(a.alt_ft, dark) };
                add_icon(&mut mesh, p, icon_size(a.kind, frame.zoom), a.track.unwrap_or(0.0), a.kind, c);
                if labels.len() <= 60 {
                    labels.push((a, p));
                }
            }
            if let Some(d) = pointer.map(|m| m.distance(p)).filter(|d| *d < 18.0) {
                if near.as_ref().is_none_or(|n| d < n.0) {
                    near = Some((d, a, p));
                }
            }
        }
        if let Some((a, p)) = sel_at {
            frame.painter.circle(p, 22.0, with_alpha(accent(), 46), Stroke::new(1.6_f32, accent()));
            add_icon(&mut mesh, p, icon_size(a.kind, frame.zoom) * 1.25, a.track.unwrap_or(0.0), a.kind, if dark { Color32::WHITE } else { accent() });
        }
        frame.painter.add(Shape::mesh(mesh));
        // Names appear once there's room for them.
        if frame.zoom >= 7.5 && labels.len() <= 60 {
            let c = if dark { Color32::from_rgb(222, 230, 242) } else { Color32::from_rgb(40, 46, 60) };
            for (a, p) in &labels {
                map_text(&frame, *p + vec2(0.0, 13.0), Align2::CENTER_TOP, a.title(), 10.0, c, dark);
            }
        }

        // Clicks and hover.
        if let Some((_, a, p)) = near {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if f.selected.as_ref() != Some(&a.hex) {
                hover_card_at(&frame, p, a);
            }
        } else if let (Some(ap), Some(m)) = (hovered_airport, pointer) {
            hover_text(&frame, m, &[(&format!("{} · {}", ap.iata, ap.icao), true), (ap.name, false)]);
        }
        if frame.response.clicked() {
            match near {
                Some((_, a, _)) => {
                    let a = a.clone();
                    f.select(&a, false);
                }
                None => f.deselect(),
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && ui.memory(|m| m.focused().is_none()) {
            f.deselect();
        }

        let inset = if f.last_seen.is_some() { PANEL_W + 12.0 } else { 0.0 };
        let mut credit = flights::CREDIT.to_string();
        if f.radar {
            credit += " · Radar: NOAA NEXRAD via Iowa State IEM";
        }
        map_controls(ui, &mut f.map, &frame, inset, &credit);

        search_box(ui, f, &snap.list, rect);
        let status = match (&snap.error, snap.last_ok) {
            (Some(e), _) => (e.clone(), warn()),
            (None, None) => ("Connecting to adsb.lol…".to_string(), text_dim()),
            (None, Some(_)) if !covered => (format!("{} aircraft · zoom in to see more", thousands(in_view as f64)), good()),
            (None, Some(_)) => (format!("{} aircraft in view", thousands(in_view as f64)), good()),
        };
        status_pill(ui, rect, inset, &status.0, status.1);
        options(ui, f, rect);
        if let Some(a) = f.last_seen.clone() {
            detail_panel(ui, f, rect, &a, route.as_ref(), miles, now);
        }

        // Redraw often enough for motion to look smooth at this scale, and no more than that.
        let px_per_s = fastest * 0.5144 / frame.proj.meters_per_point();
        let wait = if shown.iter().any(|a| a.emergency().is_some()) { 0.06 } else { (0.5 / px_per_s.max(0.01)).clamp(0.05, 0.5) };
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }
}

fn draw_airports(frame: &MapFrame, taken: &mut Vec<Rect>, already: &[String], dark: bool) -> Option<&'static Airport> {
    let c = if dark { Color32::from_rgb(126, 160, 204) } else { Color32::from_rgb(52, 92, 148) };
    let pointer = frame.response.hover_pos().filter(|_| frame.response.hovered());
    let mut hit = None;
    for a in airports() {
        let from = match a.size {
            'L' => 5.4,
            'M' => 7.4,
            _ => 8.6,
        };
        // Largest first, so nothing after this one shows either.
        if frame.zoom < from {
            break;
        }
        let p = frame.proj.to_screen(a.lat, a.lon);
        if !frame.proj.rect.contains(p) || already.iter().any(|c| c == a.iata) {
            continue;
        }
        let r = if a.size == 'L' { 3.6 } else { 2.8 };
        frame.painter.rect(Rect::from_center_size(p, vec2(r * 2.0, r * 2.0)), CornerRadius::same(2), with_alpha(c, 90), Stroke::new(1.2_f32, c), StrokeKind::Middle);
        let g = frame.painter.layout_no_wrap(a.iata.into(), FontId::proportional(10.5), c);
        let lr = Rect::from_min_size(p + vec2(6.0, -g.size().y / 2.0), g.size());
        if !taken.iter().any(|t| t.intersects(lr.expand(2.0))) {
            map_text(frame, p + vec2(6.0, 0.0), Align2::LEFT_CENTER, a.iata, 10.5, c, dark);
            taken.push(lr);
        }
        if pointer.is_some_and(|m| m.distance(p) < 10.0) {
            hit = Some(a);
        }
    }
    hit
}

fn hover_text(frame: &MapFrame, at: Pos2, lines: &[(&str, bool)]) {
    let gs: Vec<_> = lines.iter().map(|(t, strong)| frame.painter.layout_no_wrap(t.to_string(), FontId::proportional(if *strong { 13.0 } else { 11.5 }), if *strong { text() } else { text_dim() })).collect();
    let size = gs.iter().fold(vec2(0.0, 0.0), |s, g| vec2(s.x.max(g.size().x), s.y + g.size().y + 1.0));
    let mut r = Rect::from_min_size(at + vec2(16.0, -size.y / 2.0 - 6.0), size + vec2(20.0, 12.0));
    let b = frame.proj.rect.shrink(6.0);
    if r.right() > b.right() {
        r = r.translate(vec2(-r.width() - 32.0, 0.0));
    }
    r = r.translate(vec2(0.0, (b.top() - r.top()).max(0.0) - (r.bottom() - b.bottom()).max(0.0)));
    frame.painter.rect(r, CornerRadius::same(8), card_bg(), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
    let mut y = r.top() + 6.0;
    for g in gs {
        let h = g.size().y;
        frame.painter.galley(pos2(r.left() + 10.0, y), g, text());
        y += h + 1.0;
    }
}

fn hover_card_at(frame: &MapFrame, p: Pos2, a: &Aircraft) {
    let speed = a.gs_kt.map(|g| format!(" · {g:.0} kt")).unwrap_or_default();
    let who = airline(&a.callsign).map(String::from).unwrap_or_else(|| nice_type(a));
    hover_text(frame, p, &[(a.title(), true), (&who, false), (&format!("{}{speed}", alt_text(a)), false)]);
}

fn status_pill(ui: &mut egui::Ui, rect: Rect, inset: f32, msg: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(msg.to_string(), FontId::proportional(12.0), text());
    let r = Rect::from_min_size(pos2(rect.right() - inset - 12.0 - g.size().x - 34.0, rect.top() + 12.0), vec2(g.size().x + 34.0, 30.0));
    float_panel(ui, r, "flight_status");
    ui.painter().circle_filled(pos2(r.left() + 14.0, r.center().y), 4.0, color);
    ui.painter().galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, text());
}

fn search_box(ui: &mut egui::Ui, f: &mut FlightsUi, list: &[Aircraft], rect: Rect) {
    let r = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(264.0, 36.0));
    float_panel(ui, r, "flight_search");
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let has_text = !f.query.is_empty();
    let edit = c.add(field(&mut f.query, "Flight, tail number or airport").bare().desired_width(if has_text { 204.0 } else { 238.0 }));
    if has_text && icon_button(&mut c, "×", "Clear").clicked() {
        f.query.clear();
        f.feed.clear_lookup();
        return;
    }
    if edit.changed() {
        f.feed.clear_lookup();
    }
    let q = f.query.trim().to_uppercase();
    if q.len() < 2 {
        return;
    }
    let planes: Vec<&Aircraft> = list.iter().filter(|a| matches(a, &q)).take(5).collect();
    let mut ports: Vec<&Airport> = airports().iter().filter(|a| a.iata == q || a.icao == q).collect();
    if q.len() > 2 {
        ports.extend(airports().iter().filter(|a| a.iata != q && a.icao != q && (a.city.to_uppercase().starts_with(&q) || a.name.to_uppercase().contains(&q))).take(4));
    }
    let look = f.feed.lookup_state();
    let h = (planes.len() + ports.len()) as f32 * 38.0 + 46.0;
    let dr = Rect::from_min_size(r.left_bottom() + vec2(0.0, 6.0), vec2(r.width(), h.min(rect.height() - 70.0)));
    float_panel(ui, dr, "flight_results");
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(dr.shrink(6.0)));
    c.spacing_mut().item_spacing.y = 2.0;
    let mut pick = None;
    let mut port = None;
    for a in planes {
        let sub = airline(&a.callsign).map(String::from).unwrap_or_else(|| nice_type(a));
        if row(&mut c, a.title(), &format!("{sub} · {}", alt_text(a)), alt_color(a.alt_ft, is_dark())).clicked() {
            pick = Some(a.clone());
        }
    }
    for a in ports {
        if row(&mut c, &format!("{} · {}", a.iata, a.name), &format!("{}, {}", a.city, a.country), accent()).clicked() {
            port = Some(a);
        }
    }
    let msg = match &look {
        Lookup::Searching => "Searching worldwide…".to_string(),
        Lookup::NotFound(q) => format!("{q} isn't broadcasting right now"),
        Lookup::Failed => "Couldn't reach adsb.lol. Try again".to_string(),
        _ => format!("Search worldwide for {q}"),
    };
    let enter = edit.lost_focus() && c.input(|i| i.key_pressed(egui::Key::Enter));
    let resp = row(&mut c, &msg, if matches!(look, Lookup::NotFound(_)) { "Airlines use codes like SWA123 for WN 123" } else { "Callsign or tail number · press Enter" }, text_faint());
    if let Some(a) = pick {
        f.query.clear();
        f.select(&a, true);
    } else if let Some(a) = port {
        f.query.clear();
        f.deselect();
        f.moved = true;
        f.map.fly_to(a.lat, a.lon, Some(9.5));
    } else if (resp.clicked() || enter) && look != Lookup::Searching {
        f.feed.lookup(&q);
    }
}

/// Map and filter options, bottom left, with the altitude scale.
fn options(ui: &mut egui::Ui, f: &mut FlightsUi, rect: Rect) {
    let bar = Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 48.0), vec2(300.0, 36.0));
    float_panel(ui, bar, "flight_bar");
    let btn = Rect::from_min_size(bar.min, vec2(92.0, 36.0));
    let b = ui.interact(btn, ui.id().with("flight_options"), Sense::click());
    let b = named_on(b, egui::WidgetType::Button, "Map and filter", f.options_open).on_hover_cursor(egui::CursorIcon::PointingHand);
    if b.clicked() {
        f.options_open = !f.options_open;
    }
    if b.hovered() || f.options_open {
        ui.painter().rect_filled(btn.shrink(4.0), CornerRadius::same(7), subtle_hover());
    }
    let filtered = f.show != Show::All || !f.ground || f.alt != (0.0, MAX_ALT);
    ui.painter().text(btn.center(), Align2::CENTER_CENTER, "Map & filter", FontId::proportional(12.5), if filtered { accent() } else { text() });
    // Altitude scale.
    let sc = Rect::from_min_size(pos2(btn.right() + 10.0, bar.top() + 8.0), vec2(186.0, 6.0));
    let steps = 48;
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let r = Rect::from_min_size(pos2(sc.left() + t * sc.width(), sc.top()), vec2(sc.width() / steps as f32 + 0.5, sc.height()));
        ui.painter().rect_filled(r, CornerRadius::ZERO, alt_color(Some((t * 42_000.0) as f64), f.map.style.is_dark()));
    }
    for (ft, l, al) in [(0.0, "0", Align2::LEFT_TOP), (10_000.0, "10", Align2::CENTER_TOP), (20_000.0, "20", Align2::CENTER_TOP), (30_000.0, "30", Align2::CENTER_TOP), (42_000.0, "42k ft", Align2::RIGHT_TOP)] {
        ui.painter().text(pos2(sc.left() + ft / 42_000.0 * sc.width(), sc.bottom() + 3.0), al, l, FontId::proportional(9.5), text_dim());
    }

    if !f.options_open {
        return;
    }
    let h = 350.0f32.min(rect.height() - 110.0);
    let r = Rect::from_min_size(pos2(bar.left(), bar.top() - h - 8.0), vec2(300.0, h));
    float_panel(ui, r, "flight_options_panel");
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(14.0)));
    egui::ScrollArea::vertical().id_salt("flight_options_scroll").auto_shrink([false, false]).show_following(&mut c, |ui| {
        ui.label(RichText::new("Map").strong());
        ui.horizontal_wrapped(|ui| {
            for s in MapStyle::ALL {
                ui.selectable_value(&mut f.map.style, s, s.label()).on_hover_text(s.hint());
            }
        });
        ui.checkbox(&mut f.radar, "Rain radar (US)");
        if f.radar {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Strength").size(12.0).color(text_dim()));
                ui.add(egui::Slider::new(&mut f.radar_opacity, 0.2..=1.0).show_value(false)).called("Rain radar strength");
            });
        }
        ui.checkbox(&mut f.show_airports, "Airports");
        ui.checkbox(&mut f.map.show_labels, "City names");
        ui.add_space(8.0);
        ui.label(RichText::new("Aircraft").strong());
        ui.horizontal_wrapped(|ui| {
            for s in Show::ALL {
                ui.selectable_value(&mut f.show, s, s.label());
            }
        });
        ui.checkbox(&mut f.ground, "Include aircraft on the ground");
        let top = |v: f32| if v >= MAX_ALT { "no limit".to_string() } else { format!("{} ft", thousands(v as f64)) };
        egui::Grid::new("flight_alt").num_columns(2).show(ui, |ui| {
            ui.label(RichText::new("Lowest").size(12.0).color(text_dim()));
            ui.add(egui::Slider::new(&mut f.alt.0, 0.0..=MAX_ALT).step_by(1000.0).custom_formatter(|v, _| format!("{} ft", thousands(v)))).called("Lowest altitude");
            ui.end_row();
            ui.label(RichText::new("Highest").size(12.0).color(text_dim()));
            ui.add(egui::Slider::new(&mut f.alt.1, 0.0..=MAX_ALT).step_by(1000.0).custom_formatter(|v, _| top(v as f32))).called("Highest altitude");
            ui.end_row();
        });
        f.alt.1 = f.alt.1.max(f.alt.0);
        if filtered && ui.button("Reset filters").clicked() {
            f.show = Show::All;
            f.ground = true;
            f.alt = (0.0, MAX_ALT);
        }
    });
}

fn detail_panel(ui: &mut egui::Ui, f: &mut FlightsUi, rect: Rect, a: &Aircraft, route: Option<&RouteState>, miles: bool, now: f64) {
    let r = Rect::from_min_max(pos2(rect.right() - PANEL_W - 12.0, rect.top() + 12.0), pos2(rect.right() - 12.0, rect.bottom() - 12.0));
    float_panel(ui, r, "flight_detail");
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(16.0)));
    let mut close = false;
    c.horizontal(|ui| {
        ui.label(RichText::new(a.title()).size(24.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = icon_button(ui, "×", "Close (Esc)").clicked();
        });
    });
    egui::ScrollArea::vertical().id_salt("flight_detail_scroll").auto_shrink([false, false]).show_following(&mut c, |ui| {
        let w = ui.available_width();
        if let Some(n) = airline(&a.callsign) {
            ui.label(RichText::new(n).size(14.0).color(text_dim()));
        }
        let tagged = a.emergency().is_some() || a.military || a.on_ground;
        if tagged {
            ui.horizontal_wrapped(|ui| {
                if let Some(e) = a.emergency() {
                    badge(ui, &format!("{} · {e}", a.squawk), bad());
                }
                if a.military {
                    badge(ui, "Military", warn());
                }
                if a.on_ground {
                    badge(ui, "On the ground", text_dim());
                }
            });
        }
        ui.add_space(6.0);
        let here = a.position_at(now);
        ui.horizontal(|ui| {
            if action_button(ui, if f.follow { "Stop following" } else { "Follow" }, !f.follow).clicked() {
                f.follow = !f.follow;
                if f.follow {
                    f.map.fly_to(here.0, here.1, Some(f.map.zoom().max(8.0)));
                }
            }
            if action_button(ui, "Center", false).clicked() {
                f.map.fly_to(here.0, here.1, None);
            }
        });
        ui.add_space(12.0);

        // Route
        match route {
            Some(RouteState::Known(rt)) if rt.leg(a.position_at(now)).is_some() => {
                let here = a.position_at(now);
                if let Some((from, to)) = rt.leg(here) {
                    let done = haversine_km(from.lat, from.lon, here.0, here.1);
                    let left = haversine_km(here.0, here.1, to.lat, to.lon);
                    let t = (done / (done + left).max(1.0)) as f32;
                    let (rr, _) = ui.allocate_exact_size(vec2(w, 74.0), Sense::hover());
                    let p = ui.painter_at(rr);
                    p.text(rr.left_top(), Align2::LEFT_TOP, &from.code, FontId::proportional(24.0), text());
                    p.text(rr.right_top(), Align2::RIGHT_TOP, &to.code, FontId::proportional(24.0), text());
                    p.text(rr.left_top() + vec2(0.0, 28.0), Align2::LEFT_TOP, crate::ui_home::trim(&from.city, 20), FontId::proportional(11.5), text_dim());
                    p.text(rr.right_top() + vec2(0.0, 28.0), Align2::RIGHT_TOP, crate::ui_home::trim(&to.city, 20), FontId::proportional(11.5), text_dim());
                    let y = rr.bottom() - 14.0;
                    let x = rr.left() + 8.0 + t * (w - 16.0);
                    p.line_segment([pos2(rr.left(), y), pos2(rr.right(), y)], Stroke::new(3.0_f32, track_bg()));
                    p.line_segment([pos2(rr.left(), y), pos2(x, y)], Stroke::new(3.0_f32, accent()));
                    if let Some(tex) = &f.icons {
                        let mut m = egui::Mesh::with_texture(tex.id());
                        add_icon(&mut m, pos2(x, y), 22.0, 90.0, a.kind, if is_dark() { Color32::WHITE } else { accent() });
                        p.add(Shape::mesh(m));
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(dist_text(done, miles)).size(12.0).color(text_dim()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let eta = a.gs_kt.filter(|g| *g > 100.0 && !a.on_ground).map(|g| {
                                let m = (left / (g * 1.852) * 60.0).round() as i64;
                                if m >= 60 { format!(" · about {} h {} min", m / 60, m % 60) } else { format!(" · about {m} min") }
                            });
                            ui.label(RichText::new(format!("{} left{}", dist_text(left, miles), eta.unwrap_or_default())).size(12.0).color(text_dim()));
                        });
                    });
                    ui.label(RichText::new("Usual route for this flight number. Time left assumes a straight path at the current speed.").size(11.0).color(text_faint()));
                }
            }
            Some(RouteState::Loading) => {
                ui.label(RichText::new("Looking up the route…").size(12.0).color(text_dim()));
            }
            Some(RouteState::Known(_)) => {
                ui.label(RichText::new("The route on file doesn't match where this flight is, so it isn't shown.").size(12.0).color(text_dim()));
            }
            Some(RouteState::Failed(_)) => {
                ui.label(RichText::new("Couldn't load the route. Trying again in a minute.").size(12.0).color(text_dim()));
            }
            _ => {
                ui.label(RichText::new("No known route for this flight.").size(12.0).color(text_dim()));
            }
        }
        ui.add_space(12.0);

        // Live telemetry
        let trend = match a.vs_fpm {
            _ if a.on_ground => "—".to_string(),
            Some(v) if v > 200.0 => format!("Climbing {} ft/min", thousands(v)),
            Some(v) if v < -200.0 => format!("Descending {} ft/min", thousands(-v)),
            Some(_) => "Level".into(),
            None => "Unknown".into(),
        };
        let speed = a.gs_kt.map(|g| if miles { format!("{g:.0} kt · {:.0} mph", g * 1.15078) } else { format!("{g:.0} kt · {:.0} km/h", g * 1.852) });
        let dash = || "Unknown".to_string();
        let here = a.position_at(now);
        let mut facts = vec![
            ("Altitude", alt_text(a)),
            ("Vertical", trend),
            ("Ground speed", speed.unwrap_or_else(dash)),
            ("Heading", a.track.map(|t| format!("{t:.0}° {}", compass8(t))).unwrap_or_else(dash)),
            ("Squawk", if a.squawk.is_empty() { dash() } else { a.squawk.clone() }),
            ("Position", format!("{:.3}, {:.3}", here.0, here.1)),
        ];
        if let Some(m) = a.mach {
            facts.push(("Mach", format!("{m:.2}")));
        }
        if let Some(s) = a.selected_alt_ft {
            facts.push(("Autopilot set to", format!("{} ft", thousands((s / 100.0).round() * 100.0))));
        }
        if let Some((d, s)) = a.wind {
            facts.push(("Wind up there", format!("{s:.0} kt from {}", compass8(d))));
        }
        if let Some(t) = a.oat_c {
            facts.push(("Outside air", crate::tray::temp_text(t, miles)));
        }
        fact_list(ui, "Now", &facts);

        let trail = f.feed.trail(&a.hex);
        if trail.len() > 3 && !a.on_ground {
            ui.add_space(12.0);
            ui.label(RichText::new("Altitude since you opened the map").size(11.5).color(text_dim()));
            let (g, _) = ui.allocate_exact_size(vec2(w, 54.0), Sense::hover());
            let (t0, t1) = (trail[0].at, trail[trail.len() - 1].at.max(trail[0].at + 1.0));
            let (lo, hi) = trail.iter().fold((f64::MAX, f64::MIN), |r, p| (r.0.min(p.alt_ft), r.1.max(p.alt_ft)));
            // At least 2,000 ft tall, so that level flight looks level.
            let (mid, span) = ((lo + hi) / 2.0, (hi - lo).max(2000.0));
            let pts: Vec<Pos2> = trail.iter().map(|p| pos2(g.left() + ((p.at - t0) / (t1 - t0)) as f32 * w, g.center().y - ((p.alt_ft - mid) / span) as f32 * (g.height() - 10.0))).collect();
            ui.painter().rect_filled(g, CornerRadius::same(6), well_bg());
            ui.painter().add(Shape::line(pts, Stroke::new(2.0_f32, alt_color(a.alt_ft, is_dark()))));
        }

        ui.add_space(12.0);
        let mut facts = vec![("Type", nice_type(a)), ("Tail number", if a.reg.is_empty() { dash() } else { a.reg.clone() })];
        if !a.year.is_empty() {
            facts.push(("Built", a.year.clone()));
        }
        if !a.owner.is_empty() {
            facts.push(("Owner", a.owner.clone()));
        }
        facts.push(("Transponder", a.hex.to_uppercase()));
        fact_list(ui, "Aircraft", &facts);

        ui.add_space(8.0);
        let age = (now - a.pos_at).max(0.0);
        let how = if a.source.contains("mlat") { "Position worked out from several receivers" } else { "Reported by the aircraft" };
        ui.label(RichText::new(if age > 60.0 { format!("Signal lost {age:.0} seconds ago. This is its last position.") } else { format!("{how}, {age:.0} s ago") }).size(11.0).color(if age > 60.0 { warn() } else { text_faint() }));
        if ui.link(RichText::new("Data from adsb.lol").size(11.0)).clicked() {
            crate::fsutil::open_url(flights::CREDIT_URL);
        }
    });
    if close {
        f.deselect();
    }
}

fn fact_list(ui: &mut egui::Ui, title: &str, facts: &[(&str, String)]) {
    ui.scope(|ui| fact_rows(ui, title, facts));
}

fn fact_rows(ui: &mut egui::Ui, title: &str, facts: &[(&str, String)]) {
    ui.label(RichText::new(title).strong());
    ui.add_space(2.0);
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.spacing_mut().interact_size.y = 18.0;
    for (k, v) in facts {
        ui.horizontal(|ui| {
            left_label(ui, 104.0, RichText::new(*k).size(12.0).color(text_dim()));
            ui.add(egui::Label::new(RichText::new(v).size(12.5)).truncate());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_naturally() {
        assert_eq!(thousands(34000.0), "34,000");
        assert_eq!(thousands(-1200.0), "-1,200");
        assert_eq!(thousands(999.0), "999");
        assert_eq!(thousands(-0.2), "0");
    }

    #[test]
    fn icons_fill_every_slot() {
        let img = icon_atlas();
        for i in 0..KINDS.len() {
            let solid = (0..ICON_PX * ICON_PX).filter(|p| img.pixels[(p / ICON_PX) * img.size[0] + i * ICON_PX + p % ICON_PX] == Color32::WHITE).count();
            assert!(solid > 200, "{:?} has {solid} white pixels", KINDS[i]);
        }
    }

    #[test]
    fn altitude_colors_run_from_warm_to_cool() {
        let (low, high) = (alt_color(Some(500.0), true), alt_color(Some(60_000.0), true));
        assert!(low.r() > low.b() && high.b() > high.g());
    }
}
