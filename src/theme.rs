//! Light & Dark ("Light Blue") dashboard theme, palette and shared drawing helpers.

use eframe::egui::{
    self, epaint::Mesh, pos2, vec2, Color32, CornerRadius, FontId, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static DARK_MODE: AtomicBool = AtomicBool::new(false);
static CUSTOM_ACCENT: AtomicU32 = AtomicU32::new(0x378EF0);

pub fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

pub fn set_accent(rgb: [u8; 3]) {
    let v = ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32);
    CUSTOM_ACCENT.store(v, Ordering::Relaxed);
}

pub fn current_accent_rgb() -> [u8; 3] {
    let v = CUSTOM_ACCENT.load(Ordering::Relaxed);
    [((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8]
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub bg_tl: Color32,
    pub bg_tr: Color32,
    pub bg_bl: Color32,
    pub bg_br: Color32,
    pub bg2: Color32,
    pub sidebar: Color32,
    pub sidebar_border: Color32,
    pub topbar: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub card_border: Color32,
    pub card_border_hover: Color32,
    pub well: Color32,
    pub subtle: Color32,
    pub subtle_hover: Color32,
    pub nav_active: Color32,
    pub grid: Color32,
    pub track: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub coral: Color32,
    pub slate_btn: Color32,
    pub slate_btn_hover: Color32,
    pub slate_btn_text: Color32,
}

const LIGHT: Palette = Palette {
    // Official ArtCraft Light (craft.artcraft / craft.pro) neutral studio grays
    bg: Color32::from_rgb(232, 232, 232),
    bg_tl: Color32::from_rgb(236, 236, 236),
    bg_tr: Color32::from_rgb(233, 233, 233),
    bg_bl: Color32::from_rgb(231, 231, 231),
    bg_br: Color32::from_rgb(228, 228, 228),
    bg2: Color32::from_rgb(245, 245, 245),
    sidebar: Color32::from_rgb(242, 242, 242),
    sidebar_border: Color32::from_rgb(212, 212, 212),
    topbar: Color32::from_rgb(242, 242, 242),
    card: Color32::from_rgb(255, 255, 255),
    card_hover: Color32::from_rgb(250, 250, 250),
    card_border: Color32::from_rgb(212, 212, 212),
    card_border_hover: Color32::from_rgb(154, 190, 236),
    well: Color32::from_rgb(246, 246, 246),
    subtle: Color32::from_rgb(232, 232, 232),
    subtle_hover: Color32::from_rgb(220, 220, 220),
    nav_active: Color32::from_rgb(220, 235, 252),
    grid: Color32::from_rgb(226, 226, 226),
    track: Color32::from_rgb(222, 222, 222),
    text: Color32::from_rgb(20, 20, 20),
    text_dim: Color32::from_rgb(72, 72, 72),
    text_faint: Color32::from_rgb(120, 120, 120),
    good: Color32::from_rgb(66, 134, 52),
    warn: Color32::from_rgb(208, 142, 28),
    bad: Color32::from_rgb(212, 68, 72),
    accent: Color32::from_rgb(55, 142, 240),
    accent_hover: Color32::from_rgb(36, 122, 224),
    coral: Color32::from_rgb(224, 108, 56),
    slate_btn: Color32::from_rgb(236, 236, 236),
    slate_btn_hover: Color32::from_rgb(222, 222, 222),
    slate_btn_text: Color32::from_rgb(24, 24, 24),
};

const DARK: Palette = Palette {
    // Official ArtCraft Dark (craft.pro / craft.artcraft) neutral studio charcoal
    bg: Color32::from_rgb(38, 38, 38),
    bg_tl: Color32::from_rgb(41, 41, 41),
    bg_tr: Color32::from_rgb(39, 39, 39),
    bg_bl: Color32::from_rgb(37, 37, 37),
    bg_br: Color32::from_rgb(34, 34, 34),
    bg2: Color32::from_rgb(48, 48, 48),
    sidebar: Color32::from_rgb(48, 48, 48),
    sidebar_border: Color32::from_rgb(66, 66, 66),
    topbar: Color32::from_rgb(48, 48, 48),
    card: Color32::from_rgb(52, 52, 52),
    card_hover: Color32::from_rgb(60, 60, 60),
    card_border: Color32::from_rgb(70, 70, 70),
    card_border_hover: Color32::from_rgb(98, 152, 224),
    well: Color32::from_rgb(34, 34, 34),
    subtle: Color32::from_rgb(62, 62, 62),
    subtle_hover: Color32::from_rgb(74, 74, 74),
    nav_active: Color32::from_rgb(64, 64, 64),
    grid: Color32::from_rgb(64, 64, 64),
    track: Color32::from_rgb(66, 66, 66),
    text: Color32::from_rgb(238, 238, 238),
    text_dim: Color32::from_rgb(186, 186, 186),
    text_faint: Color32::from_rgb(132, 132, 132),
    good: Color32::from_rgb(133, 220, 106),
    warn: Color32::from_rgb(232, 176, 70),
    bad: Color32::from_rgb(236, 91, 98),
    accent: Color32::from_rgb(55, 142, 240),
    accent_hover: Color32::from_rgb(82, 160, 247),
    coral: Color32::from_rgb(232, 132, 70),
    slate_btn: Color32::from_rgb(64, 64, 64),
    slate_btn_hover: Color32::from_rgb(78, 78, 78),
    slate_btn_text: Color32::from_rgb(238, 238, 238),
};

#[inline]
pub fn pal() -> Palette {
    let dark = is_dark();
    let mut p = if dark { DARK } else { LIGHT };
    let [r, g, b] = current_accent_rgb();
    let acc = Color32::from_rgb(r, g, b);
    p.accent = acc;
    p.accent_hover = if dark {
        lerp_color(acc, Color32::WHITE, 0.16)
    } else {
        lerp_color(acc, Color32::BLACK, 0.14)
    };
    p.card_border_hover = if dark {
        lerp_color(acc, Color32::from_rgb(90, 90, 90), 0.35)
    } else {
        lerp_color(acc, Color32::WHITE, 0.42)
    };
    if !dark {
        p.nav_active = lerp_color(acc, Color32::WHITE, 0.84);
    }
    p
}

#[inline]
pub fn bg() -> Color32 { pal().bg }
#[inline]
pub fn bg2() -> Color32 { pal().bg2 }
#[inline]
pub fn sidebar() -> Color32 { pal().sidebar }
#[inline]
pub fn topbar() -> Color32 { pal().topbar }
#[inline]
pub fn card_bg() -> Color32 { pal().card }
#[inline]
pub fn card_hover() -> Color32 { pal().card_hover }
#[inline]
pub fn card_border() -> Color32 { pal().card_border }
#[inline]
pub fn well_bg() -> Color32 { pal().well }
#[inline]
pub fn subtle_bg() -> Color32 { pal().subtle }
#[inline]
pub fn subtle_hover() -> Color32 { pal().subtle_hover }
#[inline]
pub fn grid_line() -> Color32 { pal().grid }
#[inline]
pub fn track_bg() -> Color32 { pal().track }
#[inline]
pub fn text() -> Color32 { pal().text }
#[inline]
pub fn text_dim() -> Color32 { pal().text_dim }
#[inline]
pub fn text_faint() -> Color32 { pal().text_faint }
#[inline]
pub fn good() -> Color32 { pal().good }
#[inline]
pub fn warn() -> Color32 { pal().warn }
#[inline]
pub fn bad() -> Color32 { pal().bad }
#[inline]
pub fn accent() -> Color32 { pal().accent }
#[inline]
pub fn coral() -> Color32 { pal().coral }

/// A pair of colours that gives each module its own accent.
#[derive(Clone, Copy)]
pub struct Tint {
    pub a: Color32,
    pub b: Color32,
}

pub const fn tint(a: (u8, u8, u8), b: (u8, u8, u8)) -> Tint {
    Tint {
        a: Color32::from_rgb(a.0, a.1, a.2),
        b: Color32::from_rgb(b.0, b.1, b.2),
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Adds system fonts as fallbacks so arrows, symbols and other scripts draw on macOS, Windows and Linux.
pub fn init_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut added = vec![];
    for (name, path) in [
        ("arial_unicode", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
        ("apple_symbols", "/System/Library/Fonts/Apple Symbols.ttf"),
        ("segoe_ui", "C:\\Windows\\Fonts\\segoeui.ttf"),
        ("segoe_sym", "C:\\Windows\\Fonts\\seguisym.ttf"),
        ("dejavu", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        ("noto_sans", "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(name.to_owned(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            added.push(name.to_owned());
        }
    }
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&fam) {
            list.extend(added.iter().cloned());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
    // Otherwise egui follows the system's light or dark mode and swaps in its own colors
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let p = pal();
    let mut style = (*ctx.style()).clone();
    style.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    style.visuals.panel_fill = p.bg;
    style.visuals.window_fill = p.bg2;
    style.visuals.extreme_bg_color = p.well;
    style.visuals.faint_bg_color = p.subtle;
    style.visuals.override_text_color = Some(p.text);
    style.visuals.selection.bg_fill = with_alpha(p.accent, if dark { 170 } else { 65 });
    style.visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    style.visuals.hyperlink_color = p.accent;
    let r = CornerRadius::same(4);
    style.visuals.widgets.noninteractive.corner_radius = r;
    style.visuals.widgets.inactive.corner_radius = r;
    style.visuals.widgets.hovered.corner_radius = r;
    style.visuals.widgets.active.corner_radius = r;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.card_border);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.inactive.weak_bg_fill = p.subtle;
    style.visuals.widgets.inactive.bg_fill = p.subtle;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.card_border);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.hovered.weak_bg_fill = p.subtle_hover;
    style.visuals.widgets.hovered.bg_fill = p.subtle_hover;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.card_border_hover);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.active.weak_bg_fill = p.accent;
    style.visuals.widgets.active.bg_fill = p.accent;
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.window_corner_radius = CornerRadius::same(6);
    style.spacing.item_spacing = vec2(7.0, 6.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    style.spacing.interact_size.y = 24.0;
    style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.0));
    style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    style.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.0));
    ctx.set_style(style);
}

pub fn setup_style(ctx: &egui::Context, dark: bool) {
    init_fonts(ctx);
    apply_theme(ctx, dark);
}

/// Diagonal-ish gradient made of a horizontal and vertical blend.
pub fn quad_gradient(painter: &egui::Painter, rect: Rect, tl: Color32, tr: Color32, bl: Color32, br: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), tl);
    mesh.colored_vertex(rect.right_top(), tr);
    mesh.colored_vertex(rect.left_bottom(), bl);
    mesh.colored_vertex(rect.right_bottom(), br);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Soft radial glow: a disc that fades to transparent at its rim.
pub fn glow(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let n = 48;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    let edge = with_alpha(color, 0);
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(center + vec2(a.cos(), a.sin()) * radius, edge);
    }
    for i in 1..=n as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(Shape::mesh(mesh));
}

/// A filled disc shaded from colour `a` (top-left) to `b` (bottom-right).
pub fn shaded_disc(painter: &egui::Painter, center: Pos2, radius: f32, a: Color32, b: Color32) {
    let n = 64;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, lerp_color(a, b, 0.5));
    for i in 0..=n {
        let ang = i as f32 / n as f32 * std::f32::consts::TAU;
        let dir = vec2(ang.cos(), ang.sin());
        let t = ((dir.x + dir.y) * 0.3535 + 0.5).clamp(0.0, 1.0);
        mesh.colored_vertex(center + dir * radius, lerp_color(a, b, t));
    }
    for i in 1..=n as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(Shape::mesh(mesh));
}

/// Arc stroke from angle a0 to a1 (radians, 0 = right, clockwise in screen space).
pub fn arc(painter: &egui::Painter, center: Pos2, radius: f32, a0: f32, a1: f32, stroke: Stroke) {
    let steps = ((a1 - a0).abs() * radius / 4.0).clamp(4.0, 160.0) as usize;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(Shape::line(pts, stroke));
}

/// Ring gauge (0..1) with a track.
pub fn ring_gauge(painter: &egui::Painter, center: Pos2, radius: f32, width: f32, value: f32, color: Color32) {
    painter.circle_stroke(center, radius, Stroke::new(width, track_bg()));
    let start = -std::f32::consts::FRAC_PI_2;
    let v = value.clamp(0.0, 1.0);
    if v > 0.002 {
        arc(painter, center, radius, start, start + v * std::f32::consts::TAU, Stroke::new(width, color));
    }
}

/// Crisp ArtCraft studio card surface; returns inner rect.
pub fn card(ui: &mut Ui, size: Vec2, hover: bool) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = pal();
    let hovered = hover && resp.hovered();
    let fill = if hovered { p.card_hover } else { p.card };
    let border = if hovered { p.card_border_hover } else { p.card_border };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (rect, resp)
}

/// A frame for grouping content in ArtCraft studio panels.
pub fn panel_frame() -> egui::Frame {
    let p = pal();
    egui::Frame::new()
        .fill(p.card)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0_f32, p.card_border))
        .inner_margin(egui::Margin::same(14))
}

/// A left-aligned label in a fixed-width slot (cut short with … when too long).
pub fn left_label(ui: &mut Ui, w: f32, text: impl Into<egui::WidgetText>) {
    ui.allocate_ui_with_layout(vec2(w, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(w);
        ui.add(egui::Label::new(text).truncate());
    });
}

/// A panel whose contents always stack vertically, even inside a horizontal row.
pub fn vpanel<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    panel_frame().show(ui, |ui| ui.vertical(f).inner).inner
}

/// Crisp studio action button (4px ArtCraft radius; solid ArtCraft Blue or bordered neutral chrome).
pub fn action_button(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let p = pal();
    let fg = if primary { Color32::WHITE } else { p.slate_btn_text };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(13.0), fg);
    let size = vec2(galley.size().x + 24.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    // Painted by hand, so screen readers need to be told what it is
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let bg = if primary {
        if resp.hovered() { p.accent_hover } else { p.accent }
    } else if resp.hovered() {
        p.slate_btn_hover
    } else {
        p.slate_btn
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    if !primary {
        let edge = if is_dark() { Color32::from_rgb(92, 92, 92) } else { Color32::from_rgb(186, 186, 186) };
        ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// The main action button (Scan / Run / Stop) used on tool & module pages.
pub fn big_round_button(ui: &mut Ui, label: &str, t: Tint, busy_progress: Option<f32>) -> Response {
    let base = lerp_color(t.a, t.b, 0.55);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(14.5), Color32::WHITE);
    let size = vec2((galley.size().x + 48.0).max(140.0), 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    let fill = if hovered { lerp_color(base, Color32::WHITE, 0.10) } else { base };
    p.rect_filled(rect, CornerRadius::same(4), fill);
    if let Some(prog) = busy_progress {
        let mut bar = rect;
        bar.set_width(rect.width() * prog.clamp(0.0, 1.0));
        p.rect_filled(bar, CornerRadius::same(4), with_alpha(Color32::WHITE, 45));
    }
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 36)), StrokeKind::Inside);
    p.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Studio button with accent colour.
pub fn pill_button(ui: &mut Ui, label: &str, t: Tint) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(13.0), Color32::WHITE);
    let size = vec2(galley.size().x + 24.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let base = lerp_color(t.a, t.b, 0.5);
    let fill = if resp.hovered() { lerp_color(base, Color32::WHITE, 0.12) } else { base };
    p.rect_filled(rect, CornerRadius::same(4), fill);
    p.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Compact studio badge.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(10.5), color);
    let size = vec2(galley.size().x + 12.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), with_alpha(color, if is_dark() { 36 } else { 24 }));
    ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, with_alpha(color, 70)), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// Compact solid-color studio tag.
pub fn solid_pill(painter: &egui::Painter, pos: Pos2, label: &str, fill: Color32) -> f32 {
    let g = painter.layout_no_wrap(label.to_owned(), FontId::proportional(10.0), Color32::WHITE);
    let size = vec2(g.size().x + 10.0, 17.0);
    let rect = Rect::from_min_size(pos2(pos.x, pos.y - size.y / 2.0), size);
    painter.rect_filled(rect, CornerRadius::same(3), fill);
    painter.galley(rect.center() - g.size() / 2.0, g, Color32::WHITE);
    size.x
}

/// Draws a recessed telemetry well with a subtle precision dot-matrix grid.
pub fn dot_matrix_well(painter: &egui::Painter, rect: Rect) {
    let p = pal();
    painter.rect_filled(rect, CornerRadius::same(4), p.well);
    painter.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, p.card_border), StrokeKind::Inside);
    let dot_col = with_alpha(p.text_faint, if is_dark() { 42 } else { 52 });
    let step_x = 18.0_f32;
    let step_y = (rect.height() / 4.0).clamp(12.0, 22.0);
    let mut y = rect.top() + step_y;
    while y < rect.bottom() - 4.0 {
        let mut x = rect.left() + 12.0;
        while x < rect.right() - 6.0 {
            painter.circle_filled(pos2(x, y), 1.0, dot_col);
            x += step_x;
        }
        y += step_y;
    }
}

/// Evaluates a smooth Catmull-Rom spline through raw points, clamped to [y_min, y_max].
fn catmull_rom(pts: &[Pos2], y_min: f32, y_max: f32) -> Vec<Pos2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let subdiv = 4usize;
    let mut out = Vec::with_capacity(pts.len() * subdiv);
    let n = pts.len();
    for i in 0..(n - 1) {
        let p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[(i + 2).min(n - 1)];
        for s in 0..subdiv {
            let t = s as f32 / subdiv as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5 * ((2.0 * p1.x) + (-p0.x + p2.x) * t + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2 + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
            let y = 0.5 * ((2.0 * p1.y) + (-p0.y + p2.y) * t + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2 + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
            out.push(pos2(x, y.clamp(y_min, y_max)));
        }
    }
    if let Some(&last) = pts.last() {
        out.push(last);
    }
    out
}

/// Draws a live glowing pulse bead at the latest telemetry point.
pub fn live_bead(painter: &egui::Painter, pt: Pos2, color: Color32) {
    painter.circle_filled(pt, 5.5, with_alpha(color, if is_dark() { 65 } else { 45 }));
    painter.circle_filled(pt, 2.8, color);
    painter.circle_filled(pt, 1.1, Color32::WHITE);
}

/// NeatCraft's signature smooth spline + gradient ribbon + luminous stroke + live pulse bead.
pub fn neatcraft_spline(painter: &egui::Painter, rect: Rect, values: &[f32], max: f32, color: Color32, fill: bool, show_bead: bool) {
    if values.len() < 2 {
        return;
    }
    let max = if max <= 0.0 { 1.0 } else { max };
    let n = values.len();
    let pad_y = 3.0;
    let h = (rect.height() - pad_y * 2.0).max(4.0);
    let raw: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + rect.width() * i as f32 / (n - 1) as f32;
            let y = rect.bottom() - pad_y - h * (v / max).clamp(0.0, 1.0);
            pos2(x, y)
        })
        .collect();
    let pts = catmull_rom(&raw, rect.top() + pad_y, rect.bottom() - pad_y);
    if fill && pts.len() >= 2 {
        let mut mesh = Mesh::default();
        let top = with_alpha(color, if is_dark() { 82 } else { 52 });
        let bot = with_alpha(color, 4);
        for p in &pts {
            mesh.colored_vertex(*p, top);
            mesh.colored_vertex(pos2(p.x, rect.bottom() - 1.0), bot);
        }
        for i in 0..(pts.len() as u32 - 1) {
            let a = i * 2;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 2, a + 3);
        }
        painter.add(Shape::mesh(mesh));
    }
    // Soft luminous outer halo + crisp spline stroke
    painter.add(Shape::line(pts.clone(), Stroke::new(3.8_f32, with_alpha(color, if is_dark() { 48 } else { 32 }))));
    painter.add(Shape::line(pts.clone(), Stroke::new(1.8_f32, color)));
    if show_bead {
        if let Some(&last) = pts.last() {
            live_bead(painter, last, color);
        }
    }
}

/// Stacked dual-layer spline graph (e.g. User CPU on bottom, System CPU stacked above).
pub fn stacked_spline_graph(
    painter: &egui::Painter,
    rect: Rect,
    bottom_vals: &[f32],
    top_vals: &[f32],
    max: f32,
    col_bottom: Color32,
    col_top: Color32,
) {
    dot_matrix_well(painter, rect);
    let inner = rect.shrink2(vec2(4.0, 4.0));
    let n = bottom_vals.len().min(top_vals.len());
    if n < 2 {
        return;
    }
    let combined: Vec<f32> = (0..n).map(|i| (bottom_vals[i] + top_vals[i]).min(max)).collect();
    neatcraft_spline(painter, inner, &combined, max, col_top, true, false);
    neatcraft_spline(painter, inner, &bottom_vals[..n], max, col_bottom, true, true);
}

/// Rounded capsule per-core spectrum bars (paired beside the CPU history graph).
pub fn core_spectrum_bars(painter: &egui::Painter, rect: Rect, cores: &[f32], p_cores: usize) {
    dot_matrix_well(painter, rect);
    if cores.is_empty() {
        return;
    }
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let n = cores.len().min(24);
    let gap = 2.0_f32;
    let bw = ((inner.width() - gap * (n.saturating_sub(1) as f32)) / n as f32).clamp(2.0, 8.0);
    let total_w = bw * n as f32 + gap * (n.saturating_sub(1) as f32);
    let start_x = inner.left() + (inner.width() - total_w) * 0.5;
    let track = track_bg();
    let col_p = Color32::from_rgb(245, 166, 35); // warm NeatCraft gold for P-cores
    let col_e = Color32::from_rgb(18, 194, 185); // crisp teal for E-cores
    let col_hi = Color32::from_rgb(240, 90, 40); // coral cap on hot cores
    for i in 0..n {
        let v = (cores[i] / 100.0).clamp(0.0, 1.0);
        let x = start_x + i as f32 * (bw + gap);
        let full_bar = Rect::from_min_size(pos2(x, inner.top()), vec2(bw, inner.height()));
        let r = CornerRadius::same((bw * 0.5).clamp(1.0, 4.0) as u8);
        painter.rect_filled(full_bar, r, with_alpha(track, if is_dark() { 110 } else { 150 }));
        let fh = (inner.height() * v).max(if v > 0.01 { 3.0 } else { 0.0 });
        if fh > 0.5 {
            let col = if v > 0.80 {
                col_hi
            } else if i < p_cores {
                col_p
            } else {
                col_e
            };
            let fill_rect = Rect::from_min_max(pos2(x, inner.bottom() - fh), pos2(x + bw, inner.bottom()));
            painter.rect_filled(fill_rect, r, col);
            // signature bright top cap dot
            painter.circle_filled(pos2(x + bw * 0.5, inner.bottom() - fh + (bw * 0.4).min(2.0)), (bw * 0.35).clamp(0.8, 2.0), Color32::WHITE);
        }
    }
}

/// Unique bidirectional mirrored wave graph: Upload rises above center axis, Download mirrors below.
pub fn mirror_wave_graph(
    painter: &egui::Painter,
    rect: Rect,
    up_vals: &[f32],
    down_vals: &[f32],
    col_up: Color32,
    col_down: Color32,
) {
    dot_matrix_well(painter, rect);
    let inner = rect.shrink2(vec2(5.0, 5.0));
    let mid_y = inner.center().y;
    let half_h = (inner.height() * 0.5 - 2.0).max(6.0);
    // Dashed center baseline
    let axis_col = with_alpha(text_faint(), if is_dark() { 95 } else { 110 });
    let mut dx = inner.left();
    while dx < inner.right() {
        let ex = (dx + 5.0).min(inner.right());
        painter.line_segment([pos2(dx, mid_y), pos2(ex, mid_y)], Stroke::new(1.0_f32, axis_col));
        dx += 9.0;
    }
    let max_up = up_vals.iter().copied().fold(1024.0_f32, f32::max);
    let max_dn = down_vals.iter().copied().fold(1024.0_f32, f32::max);
    let max_all = max_up.max(max_dn) * 1.1;

    // Upload: rising upward from mid_y
    if up_vals.len() >= 2 {
        let n = up_vals.len();
        let raw: Vec<Pos2> = up_vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = inner.left() + inner.width() * i as f32 / (n - 1) as f32;
                let y = mid_y - 1.5 - half_h * (v / max_all).clamp(0.0, 1.0);
                pos2(x, y)
            })
            .collect();
        let pts = catmull_rom(&raw, inner.top(), mid_y - 1.5);
        let mut mesh = Mesh::default();
        let top_c = with_alpha(col_up, if is_dark() { 95 } else { 64 });
        let base_c = with_alpha(col_up, 10);
        for p in &pts {
            mesh.colored_vertex(*p, top_c);
            mesh.colored_vertex(pos2(p.x, mid_y - 1.0), base_c);
        }
        for i in 0..(pts.len() as u32 - 1) {
            let a = i * 2;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 2, a + 3);
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(pts.clone(), Stroke::new(3.2_f32, with_alpha(col_up, 42))));
        painter.add(Shape::line(pts.clone(), Stroke::new(1.7_f32, col_up)));
        if let Some(&last) = pts.last() {
            live_bead(painter, last, col_up);
        }
    }

    // Download: mirrored downward from mid_y
    if down_vals.len() >= 2 {
        let n = down_vals.len();
        let raw: Vec<Pos2> = down_vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = inner.left() + inner.width() * i as f32 / (n - 1) as f32;
                let y = mid_y + 1.5 + half_h * (v / max_all).clamp(0.0, 1.0);
                pos2(x, y)
            })
            .collect();
        let pts = catmull_rom(&raw, mid_y + 1.5, inner.bottom());
        let mut mesh = Mesh::default();
        let bot_c = with_alpha(col_down, if is_dark() { 95 } else { 64 });
        let base_c = with_alpha(col_down, 10);
        for p in &pts {
            mesh.colored_vertex(pos2(p.x, mid_y + 1.0), base_c);
            mesh.colored_vertex(*p, bot_c);
        }
        for i in 0..(pts.len() as u32 - 1) {
            let a = i * 2;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 2, a + 3);
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(pts.clone(), Stroke::new(3.2_f32, with_alpha(col_down, 42))));
        painter.add(Shape::line(pts.clone(), Stroke::new(1.7_f32, col_down)));
        if let Some(&last) = pts.last() {
            live_bead(painter, last, col_down);
        }
    }
}

/// Multi-segment pill progress meter (for Memory Pressure, Memory Breakdown, Disks).
pub fn segmented_meter(painter: &egui::Painter, rect: Rect, segments: &[(f32, Color32)]) {
    let r = CornerRadius::same((rect.height() * 0.5).clamp(2.0, 6.0) as u8);
    painter.rect_filled(rect, r, track_bg());
    let mut x = rect.left();
    for (frac, col) in segments {
        let fw = rect.width() * frac.clamp(0.0, 1.0);
        if fw > 1.5 {
            let end = (x + fw).min(rect.right());
            let seg = Rect::from_min_max(pos2(x, rect.top()), pos2(end, rect.bottom()));
            painter.rect_filled(seg, r, *col);
            x = end + 1.5;
            if x >= rect.right() {
                break;
            }
        }
    }
}

/// Draws a smooth sparkline/area chart of values in 0..max into rect.
pub fn sparkline(painter: &egui::Painter, rect: Rect, values: &[f32], max: f32, color: Color32, fill: bool) {
    neatcraft_spline(painter, rect, values, max, color, fill, true);
}

/// Horizontal usage bar.
pub fn usage_bar(ui: &mut Ui, width: f32, frac: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 7.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), track_bg());
    let mut r = rect;
    r.set_width(rect.width() * frac.clamp(0.0, 1.0));
    if r.width() > 1.0 {
        ui.painter().rect_filled(r, CornerRadius::same(4), color);
    }
}

pub fn heading(ui: &mut Ui, text_str: &str) {
    ui.label(egui::RichText::new(text_str).size(24.0).strong().color(text()));
}

pub fn subtle(ui: &mut Ui, text_str: &str) {
    ui.label(egui::RichText::new(text_str).color(text_dim()));
}

pub fn section_title(ui: &mut Ui, text_str: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(text_str).size(15.5).strong().color(text()));
}

/// Paints a clean outline glyph for a module/tool. Shapes only.
pub fn glyph(painter: &egui::Painter, kind: &str, c: Pos2, s: f32, color: Color32) {
    let st = Stroke::new((s * 0.085).max(1.4), color);
    match kind {
        "smart" => {
            painter.circle_stroke(c, s * 0.42, st);
            let pts = vec![c + vec2(-0.2, 0.0) * s, c + vec2(-0.04, 0.17) * s, c + vec2(0.24, -0.16) * s];
            painter.add(Shape::line(pts, st));
        }
        "activity" => {
            let pts = vec![
                c + vec2(-0.45, 0.05) * s,
                c + vec2(-0.2, 0.05) * s,
                c + vec2(-0.08, -0.3) * s,
                c + vec2(0.08, 0.3) * s,
                c + vec2(0.2, 0.05) * s,
                c + vec2(0.45, 0.05) * s,
            ];
            painter.add(Shape::line(pts, st));
        }
        "tools" => {
            for (dx, dy) in [(-0.2, -0.2), (0.2, -0.2), (-0.2, 0.2), (0.2, 0.2)] {
                let r = Rect::from_center_size(c + vec2(dx, dy) * s, vec2(0.28, 0.28) * s);
                painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            }
        }
        "cleanup" => {
            painter.line_segment([c + vec2(0.3, -0.42) * s, c + vec2(-0.05, 0.12) * s], st);
            let pts = vec![
                c + vec2(-0.25, 0.05) * s,
                c + vec2(0.12, 0.2) * s,
                c + vec2(0.0, 0.45) * s,
                c + vec2(-0.42, 0.3) * s,
                c + vec2(-0.25, 0.05) * s,
            ];
            painter.add(Shape::line(pts, st));
        }
        "protection" => {
            let pts = vec![
                c + vec2(0.0, -0.45) * s,
                c + vec2(0.36, -0.3) * s,
                c + vec2(0.3, 0.15) * s,
                c + vec2(0.0, 0.45) * s,
                c + vec2(-0.3, 0.15) * s,
                c + vec2(-0.36, -0.3) * s,
                c + vec2(0.0, -0.45) * s,
            ];
            painter.add(Shape::line(pts, st));
        }
        "performance" => {
            arc(painter, c + vec2(0.0, 0.1) * s, s * 0.4, std::f32::consts::PI, std::f32::consts::TAU, st);
            painter.line_segment([c + vec2(0.0, 0.1) * s, c + vec2(0.22, -0.18) * s], st);
        }
        "applications" => {
            let r = Rect::from_center_size(c, vec2(0.8, 0.8) * s);
            painter.rect_stroke(r, CornerRadius::same((s * 0.18) as u8), st, StrokeKind::Middle);
            painter.line_segment([c + vec2(-0.18, 0.2) * s, c + vec2(0.0, -0.2) * s], st);
            painter.line_segment([c + vec2(0.18, 0.2) * s, c + vec2(0.0, -0.2) * s], st);
            painter.line_segment([c + vec2(-0.12, 0.06) * s, c + vec2(0.12, 0.06) * s], st);
        }
        "clutter" => {
            for i in 0..3 {
                let off = i as f32 * 0.12;
                let r = Rect::from_center_size(c + vec2(-0.12 + off, -0.12 + off) * s, vec2(0.5, 0.4) * s);
                painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            }
        }
        "spacelens" => {
            painter.circle_stroke(c + vec2(-0.12, -0.08) * s, s * 0.22, st);
            painter.circle_stroke(c + vec2(0.18, 0.12) * s, s * 0.15, st);
            painter.circle_stroke(c + vec2(-0.08, 0.3) * s, s * 0.1, st);
        }
        "cloud" => {
            painter.circle_stroke(c + vec2(-0.15, 0.05) * s, s * 0.2, st);
            painter.circle_stroke(c + vec2(0.12, -0.05) * s, s * 0.26, st);
            painter.line_segment([c + vec2(-0.35, 0.25) * s, c + vec2(0.38, 0.25) * s], st);
        }
        "email" => {
            let r = Rect::from_center_size(c, vec2(0.84, 0.6) * s);
            painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            let pts = vec![r.left_top(), c + vec2(0.0, 0.05) * s, r.right_top()];
            painter.add(Shape::line(pts, st));
        }
        "browser" => {
            painter.circle_stroke(c, s * 0.4, st);
            painter.line_segment([c + vec2(-0.4, 0.0) * s, c + vec2(0.4, 0.0) * s], st);
            painter.line_segment([c + vec2(0.0, -0.4) * s, c + vec2(0.0, 0.4) * s], st);
        }
        "monitor" => {
            let r = Rect::from_center_size(c + vec2(0.0, -0.06) * s, vec2(0.86, 0.56) * s);
            painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            painter.line_segment([c + vec2(-0.18, 0.36) * s, c + vec2(0.18, 0.36) * s], st);
            let pts = vec![
                c + vec2(-0.3, 0.0) * s,
                c + vec2(-0.1, -0.12) * s,
                c + vec2(0.05, 0.04) * s,
                c + vec2(0.3, -0.18) * s,
            ];
            painter.add(Shape::line(pts, st));
        }
        "screen" => {
            let r = Rect::from_center_size(c, vec2(0.86, 0.6) * s);
            painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            painter.circle_filled(c + vec2(0.22, -0.12) * s, s * 0.06, color);
            painter.circle_filled(c + vec2(0.08, -0.2) * s, s * 0.035, color);
        }
        "bell" => {
            arc(painter, c + vec2(0.0, 0.02) * s, s * 0.3, std::f32::consts::PI, std::f32::consts::TAU, st);
            painter.line_segment([c + vec2(-0.3, 0.02) * s, c + vec2(-0.36, 0.28) * s], st);
            painter.line_segment([c + vec2(0.3, 0.02) * s, c + vec2(0.36, 0.28) * s], st);
            painter.line_segment([c + vec2(-0.42, 0.28) * s, c + vec2(0.42, 0.28) * s], st);
            painter.circle_filled(c + vec2(0.0, 0.4) * s, s * 0.07, color);
        }
        "gear" => {
            painter.circle_stroke(c, s * 0.2, st);
            for i in 0..8 {
                let a = i as f32 / 8.0 * std::f32::consts::TAU;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([c + d * s * 0.28, c + d * s * 0.42], st);
            }
        }
        "sun" => {
            painter.circle_stroke(c, s * 0.22, st);
            for i in 0..8 {
                let a = i as f32 / 8.0 * std::f32::consts::TAU;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([c + d * s * 0.32, c + d * s * 0.45], st);
            }
        }
        "moon" => {
            arc(painter, c, s * 0.36, 0.55, 4.95, st);
            arc(painter, c + vec2(0.14, -0.10) * s, s * 0.28, 1.0, 4.3, st);
        }
        "search" => {
            painter.circle_stroke(c + vec2(-0.08, -0.08) * s, s * 0.28, st);
            painter.line_segment([c + vec2(0.13, 0.13) * s, c + vec2(0.38, 0.38) * s], st);
        }
        "clock" => {
            painter.circle_stroke(c, s * 0.4, st);
            painter.line_segment([c, c + vec2(0.0, -0.24) * s], st);
            painter.line_segment([c, c + vec2(0.18, 0.1) * s], st);
        }
        "windows" => {
            let r = Rect::from_center_size(c, vec2(0.84, 0.66) * s);
            painter.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment([pos2(r.center().x, r.top()), pos2(r.center().x, r.bottom())], st);
            painter.line_segment([pos2(r.center().x, r.center().y), pos2(r.right(), r.center().y)], st);
        }
        "capture" => {
            let r = Rect::from_center_size(c, vec2(0.82, 0.62) * s);
            painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            painter.circle_stroke(c, s * 0.16, st);
            painter.circle_filled(pos2(r.right() - s * 0.14, r.top() + s * 0.14), s * 0.045, color);
        }
        "firewall" => {
            let pts = vec![
                c + vec2(0.0, -0.44) * s,
                c + vec2(0.36, -0.28) * s,
                c + vec2(0.30, 0.16) * s,
                c + vec2(0.0, 0.44) * s,
                c + vec2(-0.30, 0.16) * s,
                c + vec2(-0.36, -0.28) * s,
                c + vec2(0.0, -0.44) * s,
            ];
            painter.add(Shape::line(pts, st));
            painter.line_segment([c + vec2(-0.18, 0.0) * s, c + vec2(0.18, 0.0) * s], st);
            painter.line_segment([c + vec2(0.0, -0.18) * s, c + vec2(0.0, 0.18) * s], st);
        }
        "dev" => {
            let l = vec![c + vec2(-0.16, -0.22) * s, c + vec2(-0.38, 0.0) * s, c + vec2(-0.16, 0.22) * s];
            let r = vec![c + vec2(0.16, -0.22) * s, c + vec2(0.38, 0.0) * s, c + vec2(0.16, 0.22) * s];
            painter.add(Shape::line(l, st));
            painter.add(Shape::line(r, st));
            painter.line_segment([c + vec2(0.08, -0.28) * s, c + vec2(-0.08, 0.28) * s], st);
        }
        "weather" => {
            painter.circle_stroke(c + vec2(-0.14, -0.14) * s, s * 0.16, st);
            painter.circle_stroke(c + vec2(-0.10, 0.12) * s, s * 0.18, st);
            painter.circle_stroke(c + vec2(0.14, 0.06) * s, s * 0.22, st);
            painter.line_segment([c + vec2(-0.28, 0.30) * s, c + vec2(0.36, 0.30) * s], st);
        }
        "intel" => {
            painter.circle_stroke(c, s * 0.40, st);
            painter.line_segment([c + vec2(-0.40, 0.0) * s, c + vec2(0.40, 0.0) * s], st);
            let side = |k: f32| (0..=12).map(|i| { let a = std::f32::consts::PI * i as f32 / 12.0; c + vec2(k * a.sin(), -a.cos()) * 0.40 * s }).collect::<Vec<_>>();
            painter.add(Shape::line(side(0.45), st));
            painter.add(Shape::line(side(-0.45), st));
        }
        "vault" => {
            let body = Rect::from_center_size(c + vec2(0.0, 0.14) * s, vec2(0.68, 0.50) * s);
            painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Middle);
            arc(painter, c + vec2(0.0, -0.10) * s, s * 0.21, std::f32::consts::PI, std::f32::consts::TAU, st);
            painter.circle_filled(c + vec2(0.0, 0.14) * s, s * 0.065, color);
        }
        "tasks" => {
            let r = Rect::from_center_size(c, vec2(0.76, 0.76) * s);
            painter.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            let chk = vec![c + vec2(-0.18, 0.02) * s, c + vec2(-0.04, 0.16) * s, c + vec2(0.22, -0.16) * s];
            painter.add(Shape::line(chk, st));
        }
        "star" => star(painter, c, s * 0.42, color, true),
        "star_empty" => star(painter, c, s * 0.42, color, false),
        _ => {
            painter.circle_stroke(c, s * 0.38, st);
        }
    }
}

pub fn star(painter: &egui::Painter, c: Pos2, r: f32, color: Color32, filled: bool) {
    let mut pts = Vec::new();
    for i in 0..10 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rr = if i % 2 == 0 { r } else { r * 0.45 };
        pts.push(c + vec2(a.cos(), a.sin()) * rr);
    }
    if filled {
        painter.add(Shape::convex_polygon(pts.clone(), color, Stroke::NONE));
        painter.circle_filled(c, r * 0.45, color);
    }
    let mut closed = pts;
    closed.push(closed[0]);
    painter.add(Shape::line(closed, Stroke::new(1.3_f32, color)));
}

/// Clean modern hero emblem (replaces heavy neon orbs with crisp dashboard styling).
pub fn hero_orb(painter: &egui::Painter, center: Pos2, radius: f32, t: Tint, kind: &str, phase: f32) {
    let base = lerp_color(t.a, t.b, 0.5);
    let halo_alpha = if is_dark() { 38 } else { 22 };
    glow(painter, center, radius * 1.45, with_alpha(base, halo_alpha));
    painter.circle_filled(center, radius, with_alpha(base, if is_dark() { 32 } else { 24 }));
    painter.circle_stroke(center, radius, Stroke::new(2.0_f32, with_alpha(base, 140)));
    let ring_r = radius * 1.18;
    painter.circle_stroke(center, ring_r, Stroke::new(1.0_f32, with_alpha(base, 60)));
    if phase != 0.0 {
        painter.circle_filled(center + vec2(phase.cos(), phase.sin()) * ring_r, 3.5, base);
    }
    glyph(painter, kind, center, radius * 0.88, base);
}

/// Paint the clean Light or Dark ("Light Blue") dashboard canvas background.
pub fn page_background(painter: &egui::Painter, rect: Rect, _t: Tint) {
    let p = pal();
    quad_gradient(painter, rect, p.bg_tl, p.bg_tr, p.bg_bl, p.bg_br);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_theme_wins_over_the_system() {
        for (dark, system) in [(true, egui::Theme::Light), (false, egui::Theme::Dark)] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, dark);
            let input = egui::RawInput { system_theme: Some(system), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                assert_eq!(ctx.style().visuals.dark_mode, dark);
                assert_eq!(ctx.style().visuals.override_text_color, Some(if dark { DARK.text } else { LIGHT.text }));
            });
        }
    }
}
