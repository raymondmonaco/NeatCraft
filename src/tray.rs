//! Menu bar items: wide, high-contrast Retina live visual graphs (no app logo clutter) —
//! left-clicking any graph opens a context-aware floating telemetry dropdown directly underneath
//! that menu bar graph; right-clicking opens quick actions.

use crate::fsutil::{human_bytes, human_rate};
use crate::monitor::Snapshot;
use crate::state::{BarEntry, BarItem, BarMode, Settings};
use crate::ui_menu::TopMenuTab;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayAction {
    Open,
    LiveMenu,
    ToggleDropdown {
        tab: TopMenuTab,
        /// Screen coordinates (x_anchor, y_below_bar)
        x: f64,
        y: f64,
        /// True when (x, y) are already in logical screen points (macOS); false when physical pixels (Windows)
        logical: bool,
        /// Visible screen bounds [left, top, right, bottom] in logical points, if available
        screen_bounds: Option<[f32; 4]>,
    },
    FreeRam,
    SmartCare,
    ScreenClean,
    Monitor,
    Quit,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct Slot {
    key: String,
    icon: TrayIcon,
    info: Vec<MenuItem>,
    last_title: String,
    last_icon_sig: u64,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct Tray {
    slots: Vec<Slot>,
    layout_sig: String,
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub struct Tray;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl Tray {
    pub fn new() -> Tray {
        Tray
    }
    pub fn update(&mut self, _s: &Snapshot, _set: &Settings, _weather: Option<(f64, &str)>) {}
}

const INFO_LINES: usize = 8;

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn build_menu() -> (Menu, Vec<MenuItem>) {
    let menu = Menu::new();
    let mut info = vec![];
    for _ in 0..INFO_LINES {
        let it = MenuItem::new("", false, None);
        let _ = menu.append(&it);
        info.push(it);
    }
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("live_menu", "Open Live Telemetry Menu…", true, None));
    #[cfg(target_os = "macos")]
    let _ = menu.append(&MenuItem::with_id("free_ram", "Free Up RAM", true, None));
    let _ = menu.append(&MenuItem::with_id("smart_care", "Run Smart Care…", true, None));
    let _ = menu.append(&MenuItem::with_id("monitor", "System Monitor…", true, None));
    let _ = menu.append(&MenuItem::with_id("screen", "Screen Cleaning Mode", true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("open", "Open NeatCraft", true, None));
    let _ = menu.append(&MenuItem::with_id("quit", "Quit NeatCraft", true, None));
    (menu, info)
}

pub fn label(item: BarItem) -> &'static str {
    match item {
        BarItem::Cpu => "CPU",
        BarItem::Gpu => "GPU",
        BarItem::Memory => "MEM",
        BarItem::Disk => "SSD",
        BarItem::Network => "NET",
        BarItem::Battery => "BAT",
        BarItem::Sensors => "TMP",
        BarItem::Weather => "OUT",
        BarItem::Time => "",
        BarItem::WifiName => "WIFI",
    }
}

fn short_rate(b: f64) -> String {
    if b < 1000.0 {
        format!("{:.0}B", b)
    } else if b < 1e6 {
        format!("{:.0}K", b / 1e3)
    } else if b < 1e9 {
        format!("{:.1}M", b / 1e6)
    } else {
        format!("{:.1}G", b / 1e9)
    }
}

pub fn temp_text(c: f64, use_f: bool) -> String {
    if use_f {
        format!("{:.0}°F", c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.0}°C", c)
    }
}

/// The text value shown for one item.
pub fn value(item: BarItem, s: &Snapshot, set: &Settings, weather: Option<(f64, &str)>) -> String {
    match item {
        BarItem::Cpu => format!("{:.0}%", s.cpu),
        BarItem::Gpu => s.gpu.map(|g| format!("{:.0}%", g)).unwrap_or_else(|| "—".into()),
        BarItem::Memory => format!("{:.0}%", s.mem_pct()),
        BarItem::Disk => s.startup_disk().map(|d| format!("{:.0}G", d.free as f64 / 1e9)).unwrap_or_else(|| "—".into()),
        BarItem::Network => format!("↓{} ↑{}", short_rate(s.net_down), short_rate(s.net_up)),
        BarItem::Battery => {
            if s.battery.present {
                format!("{:.0}%{}", s.battery.percent, if s.battery.charging { "+" } else { "" })
            } else {
                "AC".into()
            }
        }
        BarItem::Sensors => s.sensors.cpu_temp.or(s.hottest().map(|h| h.1)).map(|t| temp_text(t, set.weather_use_f)).unwrap_or_else(|| "—".into()),
        BarItem::Weather => weather.map(|(t, d)| format!("{} {}", temp_text(t, set.weather_use_f), d)).unwrap_or_else(|| "—".into()),
        BarItem::Time => {
            let now = chrono::Local::now();
            let mut f = String::new();
            if set.clock_show_date {
                f.push_str("%a %-d %b  ");
            }
            f.push_str(if set.clock_24h { "%H:%M" } else { "%-I:%M" });
            if set.clock_seconds {
                f.push_str(":%S");
            }
            if !set.clock_24h {
                f.push_str(" %p");
            }
            now.format(&f).to_string()
        }
        BarItem::WifiName => s.net.wifi_name.clone().unwrap_or_else(|| if s.net.iface.is_empty() { "Offline".into() } else { s.net.iface.clone() }),
    }
}

/// Text lines for the right-click fallback menu.
pub fn info_lines(s: &Snapshot, set: &Settings, weather: Option<(f64, &str)>) -> Vec<String> {
    let mut v = vec![
        format!("CPU {:.0}% (User {:.0}% · Sys {:.0}%) · load {:.2} · up {}", s.cpu, s.cpu_user, s.cpu_system, s.load[0], crate::fsutil::human_duration(s.uptime)),
        format!("Memory {} of {} · pressure {}", human_bytes(s.mem_used), human_bytes(s.mem_total), s.pressure_name().to_lowercase()),
    ];
    if let Some(d) = s.startup_disk() {
        v.push(format!("Disk {} free of {}", human_bytes(d.free), human_bytes(d.total)));
    }
    v.push(format!("Network ↓ {}  ↑ {} (Peak ↓ {} ↑ {})", human_rate(s.net_down), human_rate(s.net_up), human_rate(s.net_peak_down), human_rate(s.net_peak_up)));
    if let Some(g) = s.gpu {
        v.push(format!("GPU {:.0}%", g));
    }
    if let Some(t) = s.sensors.cpu_temp {
        v.push(format!("CPU temperature {}", temp_text(t, set.weather_use_f)));
    }
    if s.battery.present {
        v.push(format!("Battery {:.0}% · {} · health {:.0}%", s.battery.percent, s.battery.status().to_lowercase(), s.battery.health_pct));
    }
    if let Some((t, d)) = weather {
        v.push(format!("Outside {} · {}", temp_text(t, set.weather_use_f), d));
    }
    v.truncate(INFO_LINES);
    v
}

// ---------------------------------------------------------------- Wide, Clear Retina @2x Menu Bar Graphs
// tray-icon on macOS maps icon height to 18.0 logical points (36px @2x Retina) and scales width
// proportionally: icon_pt_w = width * 18.0 / H. Using H = 36 with wide boxes gives razor-sharp,
// ultra-visible, generous menu bar graphs (CPU ~126pt wide, MEM/SSD ~24pt, NET ~64pt).

pub const H: usize = 36;
const SCALE: usize = 2;

fn glyph(c: char) -> [u8; 5] {
    match c.to_ascii_uppercase() {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [6, 5, 5, 5, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 6, 3],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        '%' => [5, 1, 2, 4, 5],
        '°' => [2, 5, 2, 0, 0],
        '.' => [0, 0, 0, 0, 2],
        '/' => [1, 1, 2, 4, 4],
        '-' => [0, 0, 7, 0, 0],
        '+' => [0, 2, 7, 2, 0],
        ':' => [0, 2, 0, 2, 0],
        '↑' => [2, 7, 2, 2, 2],
        '↓' => [2, 2, 2, 7, 2],
        _ => [0, 0, 0, 0, 0],
    }
}

/// Crisp 5x5 bold micro-glyphs for vertical 3-letter labels (C/P/U, M/E/M, S/S/D, N/E/T).
fn vglyph(c: char) -> [u8; 5] {
    match c.to_ascii_uppercase() {
        'C' => [0b01110, 0b10000, 0b10000, 0b10000, 0b01110],
        'P' => [0b11110, 0b10001, 0b11110, 0b10000, 0b10000],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'M' => [0b10001, 0b11011, 0b10101, 0b10001, 0b10001],
        'E' => [0b11111, 0b10000, 0b11110, 0b10000, 0b11111],
        'S' => [0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b11110],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100],
        'G' => [0b01111, 0b10000, 0b10111, 0b10001, 0b01110],
        'B' => [0b11110, 0b10001, 0b11110, 0b10001, 0b11110],
        'A' => [0b01110, 0b10001, 0b11111, 0b10001, 0b10001],
        _ => [0, 0, 0, 0, 0],
    }
}

fn blend_px(buf: &mut [u8], w: usize, x: usize, y: usize, rgba: [u8; 4]) {
    if x >= w || y >= H || rgba[3] == 0 {
        return;
    }
    let i = (y * w + x) * 4;
    let sa = rgba[3] as u32;
    let da = buf[i + 3] as u32;
    let inv = 255 - sa;
    let out_a = sa + (da * inv + 127) / 255;
    if out_a == 0 {
        return;
    }
    for c in 0..3 {
        let sc = rgba[c] as u32 * sa;
        let dc = buf[i + c] as u32 * da * inv / 255;
        buf[i + c] = ((sc + dc) / out_a).min(255) as u8;
    }
    buf[i + 3] = out_a.min(255) as u8;
}

fn fill_rect(buf: &mut [u8], w: usize, x0: usize, y0: usize, rw: usize, rh: usize, rgba: [u8; 4]) {
    for y in y0..(y0 + rh).min(H) {
        for x in x0..(x0 + rw).min(w) {
            blend_px(buf, w, x, y, rgba);
        }
    }
}

fn draw_box_well(buf: &mut [u8], w: usize, x0: usize, y0: usize, bw: usize, bh: usize) {
    // High-contrast deep well with crisp visible 2px border — reads effortlessly on light & dark menu bars.
    fill_rect(buf, w, x0 + 2, y0 + 2, bw.saturating_sub(4), bh.saturating_sub(4), [10, 13, 20, 215]);
    let border = [205, 214, 230, 175];
    fill_rect(buf, w, x0 + 1, y0, bw.saturating_sub(2), 2, border);
    fill_rect(buf, w, x0 + 1, y0 + bh - 2, bw.saturating_sub(2), 2, border);
    fill_rect(buf, w, x0, y0 + 1, 2, bh.saturating_sub(2), border);
    fill_rect(buf, w, x0 + bw - 2, y0 + 1, 2, bh.saturating_sub(2), border);
}

/// Draws a bold 3-letter vertical label (C/P/U, M/E/M, S/S/D, N/E/T) with crisp shadow halo.
fn draw_vertical_label(buf: &mut [u8], w: usize, x0: usize, text: &str) {
    let ys = [1usize, 13usize, 25usize];
    for (idx, ch) in text.chars().take(3).enumerate() {
        let g = vglyph(ch);
        let y0 = ys[idx];
        for (row, bits) in g.iter().enumerate() {
            for col in 0..5 {
                if bits & (16 >> col) != 0 {
                    let px = x0 + col * 2;
                    let py = y0 + row * 2;
                    // crisp dark drop shadow so white letters pop even on a bright light menu bar
                    fill_rect(buf, w, px + 1, py + 1, 2, 2, [0, 0, 0, 170]);
                    fill_rect(buf, w, px, py, 2, 2, [250, 252, 255, 255]);
                }
            }
        }
    }
}

/// Draws a crisp bold diagonal up-right (↗) or down-left (↙) activity arrow (12x12).
fn draw_diag_arrow(buf: &mut [u8], w: usize, x0: usize, y0: usize, up_right: bool, rgba: [u8; 4]) {
    let pat: [&str; 6] = if up_right {
        ["..####", "...###", "..####", ".##..#", "##....", "#....."]
    } else {
        [".....#", "....##", "#..##.", "####..", "###...", "####.."]
    };
    for (r, row) in pat.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == '#' {
                fill_rect(buf, w, x0 + c * 2 + 1, y0 + r * 2 + 1, 2, 2, [0, 0, 0, 150]);
                fill_rect(buf, w, x0 + c * 2, y0 + r * 2, 2, 2, rgba);
            }
        }
    }
}

/// Pixel width (@2x) for each menu bar graph widget — generous, wide, and crystal clear!
pub fn widget_width(item: BarItem) -> usize {
    match item {
        BarItem::Cpu => 12 + 6 + 224,          // V-label + gap + wide 24-core spectrum box (~121pt)
        BarItem::Memory => 12 + 6 + 32,        // V-label + gap + clear segmented memory bar (~25pt)
        BarItem::Disk => 12 + 6 + 32,          // V-label + gap + clear disk fill bar (~25pt)
        BarItem::Network => 12 + 6 + 96 + 6 + 14, // V-label + gap + wide mirrored wave + ↗↙ (~67pt)
        BarItem::Gpu => 12 + 6 + 88,           // V-label + gap + wide GPU graph (~53pt)
        BarItem::Sensors => 12 + 6 + 32,       // V-label + gap + thermal gauge (~25pt)
        BarItem::Battery => 12 + 6 + 32,       // V-label + gap + battery gauge (~25pt)
        _ => 0,
    }
}

fn draw_widget(buf: &mut [u8], w: usize, x0: usize, item: BarItem, s: &Snapshot, accent_rgb: [u8; 3]) {
    let y0 = 0usize;
    let bh = H; // full 36px (18pt) tall for maximum visibility!
    let inner_h = bh - 6; // 30px fillable interior
    let inner_bottom = y0 + bh - 3; // 33
    let bx = x0 + 18;

    match item {
        BarItem::Cpu => {
            draw_vertical_label(buf, w, x0, "CPU");
            let bw = 224usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            if !s.cores.is_empty() {
                let n = s.cores.len().min(24);
                let inner_w = bw - 8; // 216px -> 9px per core on 24-core!
                let step = (inner_w / n).max(4);
                let bar_w = (step - 2).clamp(3, 14);
                let used_w = n * step;
                let start_x = bx + 4 + (inner_w.saturating_sub(used_w)) / 2;
                for i in 0..n {
                    let v = (s.cores[i] / 100.0).clamp(0.0, 1.0);
                    // Minimum 3px baseline bar so every core slot is cleanly visible like a studio meter
                    let fh = ((v * inner_h as f32).round() as usize).max(3).min(inner_h);
                    let col = if v > 0.80 {
                        [255, 92, 92, 255]
                    } else if v > 0.55 {
                        [250, 178, 42, 255]
                    } else if i < s.p_cores {
                        [accent_rgb[0].max(48), accent_rgb[1].max(148), 255, 255]
                    } else {
                        [24, 214, 200, 255]
                    };
                    let px = start_x + i * step;
                    fill_rect(buf, w, px, inner_bottom - fh, bar_w, fh, col);
                    // crisp top highlight cap
                    fill_rect(buf, w, px, inner_bottom - fh, bar_w, 2, [235, 248, 255, 220]);
                }
            } else {
                let bars = 24usize;
                let tot_tail: Vec<f32> = s.cpu_hist.iter().rev().take(bars).rev().copied().collect();
                let offset = bars.saturating_sub(tot_tail.len());
                for (k, v) in tot_tail.iter().enumerate() {
                    let fh = ((v / 100.0).clamp(0.0, 1.0) * inner_h as f32).round().max(3.0) as usize;
                    fill_rect(buf, w, bx + 4 + (offset + k) * 9, inner_bottom - fh.min(inner_h), 7, fh.min(inner_h), [55, 152, 255, 255]);
                }
            }
        }
        BarItem::Memory => {
            draw_vertical_label(buf, w, x0, "MEM");
            let bw = 32usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            let tot = s.mem_total.max(1) as f32;
            let app_h = ((s.mem_app as f32 / tot).clamp(0.0, 1.0) * inner_h as f32).round() as usize;
            let wir_h = ((s.mem_wired as f32 / tot).clamp(0.0, 1.0) * inner_h as f32).round() as usize;
            let cmp_h = ((s.mem_compressed as f32 / tot).clamp(0.0, 1.0) * inner_h as f32).round() as usize;
            let mut cur_y = inner_bottom;
            for (seg_h, col) in [
                (app_h, [55, 152, 255, 255]),
                (wir_h, [250, 178, 42, 255]),
                (cmp_h, [255, 96, 102, 255]),
            ] {
                let draw_h = seg_h.min(cur_y.saturating_sub(y0 + 3));
                if draw_h > 0 {
                    fill_rect(buf, w, bx + 3, cur_y - draw_h, bw - 6, draw_h, col);
                    cur_y -= draw_h;
                }
            }
            if cur_y == inner_bottom && s.mem_pct() > 0.5 {
                let fb = ((s.mem_pct() / 100.0) * inner_h as f32).round().max(4.0) as usize;
                fill_rect(buf, w, bx + 3, inner_bottom - fb.min(inner_h), bw - 6, fb.min(inner_h), [55, 152, 255, 255]);
                cur_y = inner_bottom.saturating_sub(fb.min(inner_h));
            }
            if cur_y < inner_bottom {
                fill_rect(buf, w, bx + 3, cur_y, bw - 6, 2, [235, 248, 255, 215]);
            }
        }
        BarItem::Disk => {
            draw_vertical_label(buf, w, x0, "SSD");
            let bw = 32usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            let frac = s.startup_disk().map(|d| 1.0 - (d.free as f32 / d.total.max(1) as f32)).unwrap_or(0.0).clamp(0.0, 1.0);
            let fh = ((frac * inner_h as f32).round() as usize).max(if frac > 0.01 { 4 } else { 0 }).min(inner_h);
            let col = if frac > 0.90 {
                [255, 96, 102, 255]
            } else if frac > 0.80 {
                [250, 178, 42, 255]
            } else {
                [55, 152, 255, 255]
            };
            if fh > 0 {
                fill_rect(buf, w, bx + 3, inner_bottom - fh, bw - 6, fh, col);
                fill_rect(buf, w, bx + 3, inner_bottom - fh, bw - 6, 2, [235, 248, 255, 220]);
            }
        }
        BarItem::Network => {
            draw_vertical_label(buf, w, x0, "NET");
            let bw = 96usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            let mid = y0 + bh / 2; // 18
            let half_h = (inner_h / 2).saturating_sub(1); // 14px up, 14px down
            // Crisp center axis
            fill_rect(buf, w, bx + 3, mid, bw - 6, 1, [195, 206, 226, 145]);
            let bars = 18usize;
            let up_t: Vec<f32> = s.up_hist.iter().rev().take(bars).rev().copied().collect();
            let dn_t: Vec<f32> = s.down_hist.iter().rev().take(bars).rev().copied().collect();
            let max_v = up_t.iter().chain(dn_t.iter()).copied().fold(2048.0_f32, f32::max);
            let count = up_t.len().max(dn_t.len());
            let offset = bars.saturating_sub(count);
            for k in 0..count {
                let u = up_t.get(k).copied().unwrap_or(0.0);
                let d = dn_t.get(k).copied().unwrap_or(0.0);
                let uh = ((u / max_v).clamp(0.0, 1.0) * half_h as f32).round() as usize;
                let dh = ((d / max_v).clamp(0.0, 1.0) * half_h as f32).round() as usize;
                let uh = if u > 64.0 { uh.max(2) } else { uh };
                let dh = if d > 64.0 { dh.max(2) } else { dh };
                let px = bx + 3 + (offset + k) * 5;
                if uh > 0 {
                    fill_rect(buf, w, px, mid - uh, 4, uh, [255, 114, 62, 255]);
                }
                if dh > 0 {
                    fill_rect(buf, w, px, mid + 1, 4, dh, [24, 216, 204, 255]);
                }
            }
            let ax = bx + bw + 6;
            let up_col = if s.net_up > 300.0 { [255, 132, 72, 255] } else { [180, 188, 204, 185] };
            let dn_col = if s.net_down > 300.0 { [40, 224, 212, 255] } else { [180, 188, 204, 185] };
            draw_diag_arrow(buf, w, ax, 3, true, up_col);
            draw_diag_arrow(buf, w, ax, 21, false, dn_col);
        }
        BarItem::Gpu => {
            draw_vertical_label(buf, w, x0, "GPU");
            let bw = 88usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            let bars = 16usize;
            let tail: Vec<f32> = s.gpu_hist.iter().rev().take(bars).rev().copied().collect();
            let offset = bars.saturating_sub(tail.len());
            for (k, v) in tail.iter().enumerate() {
                let fh = ((v / 100.0).clamp(0.0, 1.0) * inner_h as f32).round().max(2.0) as usize;
                fill_rect(buf, w, bx + 4 + (offset + k) * 5, inner_bottom - fh.min(inner_h), 4, fh.min(inner_h), [255, 96, 102, 255]);
            }
        }
        BarItem::Sensors => {
            draw_vertical_label(buf, w, x0, "TMP");
            let bw = 32usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            let temp = s.sensors.cpu_temp.or(s.hottest().map(|h| h.1)).unwrap_or(0.0);
            let frac = ((temp - 20.0) / 85.0).clamp(0.0, 1.0) as f32;
            let fh = ((frac * inner_h as f32).round() as usize).max(if temp > 1.0 { 4 } else { 0 });
            let col = if temp >= 85.0 { [255, 96, 102, 255] } else if temp >= 65.0 { [250, 178, 42, 255] } else { [133, 224, 108, 255] };
            if fh > 0 {
                fill_rect(buf, w, bx + 3, inner_bottom - fh, bw - 6, fh, col);
            }
        }
        BarItem::Battery => {
            draw_vertical_label(buf, w, x0, "BAT");
            let bw = 32usize;
            draw_box_well(buf, w, bx, y0, bw, bh);
            let frac = if s.battery.present { (s.battery.percent / 100.0).clamp(0.0, 1.0) as f32 } else { 1.0 };
            let fh = ((frac * inner_h as f32).round() as usize).max(4);
            let col = if frac < 0.2 { [255, 96, 102, 255] } else { [133, 224, 108, 255] };
            fill_rect(buf, w, bx + 3, inner_bottom - fh, bw - 6, fh, col);
        }
        _ => {}
    }
}

/// Renders the wide, high-contrast Retina (@2x, 36px high) graph strip WITHOUT any app logo.
pub fn render_graph_strip_rgba(entries: &[&BarEntry], s: &Snapshot, _include_app_icon: bool) -> (Vec<u8>, u32, u32) {
    let graph_entries: Vec<&BarEntry> = entries.iter().copied().filter(|e| widget_width(e.item) > 0).collect();
    let gap = 14usize;
    let mut total_w = 2usize;
    for (i, e) in graph_entries.iter().enumerate() {
        total_w += widget_width(e.item);
        if i + 1 < graph_entries.len() {
            total_w += gap;
        }
    }
    total_w = total_w.max(24) + 2;
    let mut buf = vec![0u8; total_w * H * 4];
    let mut x = 2usize;
    for (i, e) in graph_entries.iter().enumerate() {
        draw_widget(&mut buf, total_w, x, e.item, s, e.color);
        x += widget_width(e.item);
        if i + 1 < graph_entries.len() {
            x += gap;
        }
    }
    (buf, total_w as u32, H as u32)
}

/// Maps a BarItem to the dropdown tab opened when clicked.
pub fn tab_for_item(item: BarItem) -> TopMenuTab {
    match item {
        BarItem::Cpu | BarItem::Gpu => TopMenuTab::Overview,
        BarItem::Memory => TopMenuTab::Memory,
        BarItem::Disk => TopMenuTab::Disks,
        BarItem::Network | BarItem::WifiName => TopMenuTab::Network,
        BarItem::Sensors | BarItem::Battery | BarItem::Weather | BarItem::Time => TopMenuTab::Sensors,
    }
}

/// Resolves which dropdown tab corresponds to a clicked tray slot ID (or horizontal offset in combined mode).
pub fn tab_for_click(id: &str, rel_frac: f64, enabled: &[&BarEntry]) -> TopMenuTab {
    match id {
        "Cpu" | "Gpu" => TopMenuTab::Overview,
        "Memory" => TopMenuTab::Memory,
        "Disk" => TopMenuTab::Disks,
        "Network" | "WifiName" => TopMenuTab::Network,
        "Sensors" | "Battery" | "Weather" | "Time" => TopMenuTab::Sensors,
        _ => {
            // Combined strip: map click fraction along width to exact widget!
            let graph_entries: Vec<&BarEntry> = enabled.iter().copied().filter(|e| widget_width(e.item) > 0).collect();
            let gap = 14usize;
            let total: usize = graph_entries.iter().map(|e| widget_width(e.item)).sum::<usize>()
                + gap * graph_entries.len().saturating_sub(1);
            if total == 0 {
                return TopMenuTab::Overview;
            }
            let px = (rel_frac.clamp(0.0, 1.0) * total as f64) as usize;
            let mut cursor = 0usize;
            for e in &graph_entries {
                let w = widget_width(e.item);
                if px <= cursor + w + gap / 2 {
                    return tab_for_item(e.item);
                }
                cursor += w + gap;
            }
            TopMenuTab::Overview
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_tray {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    struct QueuedTrayClick {
        event: TrayIconEvent,
        /// Optional pre-resolved logical (anchor_x, anchor_y) and [vis_left, vis_top, vis_right, vis_bottom]
        macos_anchor: Option<(f64, f64, [f32; 4])>,
    }

    static TRAY_CLICKS: OnceLock<Mutex<Vec<QueuedTrayClick>>> = OnceLock::new();
    static MENU_CLICKS: OnceLock<Mutex<Vec<MenuEvent>>> = OnceLock::new();
    static HANDLERS_INSTALLED: OnceLock<()> = OnceLock::new();

    #[cfg(target_os = "macos")]
    fn macos_click_anchor() -> Option<(f64, f64, [f32; 4])> {
        use objc2_app_kit::{NSEvent, NSScreen};
        use objc2_foundation::MainThreadMarker;
        let mtm = MainThreadMarker::new()?;
        let mouse = NSEvent::mouseLocation();
        let screens = NSScreen::screens(mtm);
        if screens.count() == 0 {
            return None;
        }
        let primary = screens.objectAtIndex(0);
        let primary_h = primary.frame().size.height;
        let mut chosen = primary;
        for i in 0..screens.count() {
            let sc = screens.objectAtIndex(i);
            let f = sc.frame();
            if mouse.x >= f.origin.x
                && mouse.x <= f.origin.x + f.size.width
                && mouse.y >= f.origin.y
                && mouse.y <= f.origin.y + f.size.height
            {
                chosen = sc;
                break;
            }
        }
        let vf = chosen.visibleFrame();
        let vis_left = vf.origin.x as f32;
        let vis_right = (vf.origin.x + vf.size.width) as f32;
        let vis_top = (primary_h - (vf.origin.y + vf.size.height)) as f32;
        let vis_bottom = (primary_h - vf.origin.y) as f32;
        let anchor_x = mouse.x;
        let anchor_y = (vis_top as f64) + 4.0;
        Some((anchor_x, anchor_y, [vis_left, vis_top, vis_right, vis_bottom]))
    }

    #[cfg(not(target_os = "macos"))]
    fn macos_click_anchor() -> Option<(f64, f64, [f32; 4])> {
        None
    }

    /// Installs immediate wake handlers so clicking a menu bar item wakes eframe right away,
    /// even when NeatCraft's main window is in the background, occluded, or minimized.
    pub fn install_wake_handlers(ctx: eframe::egui::Context) {
        let tray_q = TRAY_CLICKS.get_or_init(|| Mutex::new(Vec::new()));
        let menu_q = MENU_CLICKS.get_or_init(|| Mutex::new(Vec::new()));
        HANDLERS_INSTALLED.get_or_init(|| {
            let ctx1 = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                // Only queue actual left-button clicks so mouse-move events never spam wakeups!
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Down,
                    ..
                } = &ev
                {
                    let macos_anchor = macos_click_anchor();
                    if let Ok(mut q) = tray_q.lock() {
                        q.push(QueuedTrayClick { event: ev, macos_anchor });
                    }
                    ctx1.request_repaint();
                }
            }));
            let ctx2 = ctx.clone();
            MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
                if let Ok(mut q) = menu_q.lock() {
                    q.push(ev);
                }
                ctx2.request_repaint();
            }));
        });
    }

    fn text_width(t: &str) -> usize {
        t.chars().count() * (3 * SCALE + 2)
    }

    fn draw_text(buf: &mut [u8], w: usize, x0: usize, y0: usize, t: &str, rgb: [u8; 3]) {
        let mut x = x0;
        for c in t.chars() {
            let g = glyph(c);
            for (row, bits) in g.iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        for dy in 0..SCALE {
                            for dx in 0..SCALE {
                                let px = x + col * SCALE + dx;
                                let py = y0 + row * SCALE + dy;
                                if px < w && py < H {
                                    let i = (py * w + px) * 4;
                                    buf[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                                }
                            }
                        }
                    }
                }
            }
            x += 3 * SCALE + 2;
        }
    }

    fn stacked_icon(top: &str, bottom: &str, rgb: [u8; 3]) -> Option<Icon> {
        let bottom: String = bottom.chars().filter(|c| c.is_ascii_alphanumeric() || "%°./-+:↑↓".contains(*c)).collect();
        let w = text_width(top).max(text_width(&bottom)).max(8) + 2;
        let mut buf = vec![0u8; w * H * 4];
        let dim = [rgb[0] / 4 * 3, rgb[1] / 4 * 3, rgb[2] / 4 * 3];
        draw_text(&mut buf, w, 1, 4, top, dim);
        draw_text(&mut buf, w, 1, 21, &bottom, rgb);
        Icon::from_rgba(buf, w as u32, H as u32).ok()
    }

    fn dot_icon(rgb: [u8; 3]) -> Option<Icon> {
        let (w, h) = (14usize, 36usize);
        let mut buf = vec![0u8; w * h * 4];
        let (cx, cy, r) = (7.0f32, 18.0f32, 4.5f32);
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let a = ((r - d + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                let i = (y * w + x) * 4;
                buf[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
            }
        }
        Icon::from_rgba(buf, w as u32, h as u32).ok()
    }

    fn strip_sig(entries: &[&BarEntry], s: &Snapshot) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for e in entries {
            e.item.hash(&mut h);
            e.color.hash(&mut h);
        }
        for c in s.cores.iter().take(24) {
            ((*c * 2.0) as i64).hash(&mut h);
        }
        for x in s.cpu_hist.iter().rev().take(18) {
            ((x * 4.0) as i64).hash(&mut h);
        }
        for x in s.up_hist.iter().rev().take(18) {
            ((x / 256.0) as i64).hash(&mut h);
        }
        for x in s.down_hist.iter().rev().take(18) {
            ((x / 256.0) as i64).hash(&mut h);
        }
        ((s.mem_pct() * 2.0) as i64).hash(&mut h);
        (s.net_up as i64 / 256).hash(&mut h);
        (s.net_down as i64 / 256).hash(&mut h);
        s.startup_disk().map(|d| d.free / 1_000_000_000).hash(&mut h);
        h.finish()
    }

    fn sig(v: &[f32], text: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for x in v.iter().rev().take(24) {
            ((x * 10.0) as i64).hash(&mut h);
        }
        text.hash(&mut h);
        h.finish()
    }

    impl Tray {
        pub fn new() -> Tray {
            Tray { slots: vec![], layout_sig: String::new() }
        }

        fn rebuild(&mut self, s: &Snapshot, set: &Settings) {
            self.slots.clear();
            let enabled: Vec<&BarEntry> = set.bar_entries.iter().filter(|e| e.enabled).collect();
            let mut keys: Vec<(String, [u8; 3])> = vec![];
            if !set.menu_bar_enabled {
                return;
            }
            if enabled.is_empty() || set.bar_combined {
                keys.push(("combined".into(), set.theme_accent));
            } else {
                for e in &enabled {
                    keys.push((format!("{:?}", e.item), e.color));
                }
            }
            for (key, rgb) in keys.into_iter().rev() {
                let (menu, info) = build_menu();
                let entries: Vec<&BarEntry> = if key == "combined" {
                    if enabled.is_empty() {
                        set.bar_entries.iter().filter(|e| e.item == BarItem::Cpu).collect()
                    } else {
                        enabled.clone()
                    }
                } else {
                    enabled.iter().filter(|e| format!("{:?}", e.item) == key).copied().collect()
                };
                // Render the full-width graph icon right at creation so NSStatusBarButton & TrayTarget
                // immediately size their clickable hit-rect to the entire wide graph on frame 0.
                let (init_icon, init_sig) = if set.bar_mode == BarMode::Graph && entries.iter().any(|e| widget_width(e.item) > 0) {
                    let (rgba, iw, ih) = render_graph_strip_rgba(&entries, s, false);
                    (Icon::from_rgba(rgba, iw, ih).ok(), strip_sig(&entries, s))
                } else {
                    (dot_icon(rgb), 1)
                };
                let b = TrayIconBuilder::new()
                    .with_id(&key)
                    .with_menu(Box::new(menu))
                    .with_menu_on_left_click(false)
                    .with_tooltip("NeatCraft · Click for live telemetry dropdown, right-click for actions")
                    .with_title("")
                    .with_icon_as_template(false);
                let b = match init_icon {
                    Some(i) => b.with_icon(i),
                    None => b,
                };
                if let Ok(icon) = b.build() {
                    self.slots.insert(0, Slot { key, icon, info, last_title: String::new(), last_icon_sig: init_sig });
                }
            }
        }

        pub fn update(&mut self, s: &Snapshot, set: &Settings, weather: Option<(f64, &str)>) {
            let layout = format!(
                "{}{}{:?}{:?}{:?}",
                set.menu_bar_enabled,
                set.bar_combined,
                set.bar_mode,
                set.bar_entries.iter().map(|e| (e.item, e.enabled, e.color)).collect::<Vec<_>>(),
                set.theme_accent
            );
            if layout != self.layout_sig {
                self.layout_sig = layout;
                self.rebuild(s, set);
            }
            let lines = info_lines(s, set, weather);
            let enabled: Vec<&BarEntry> = set.bar_entries.iter().filter(|e| e.enabled).collect();
            for slot in &mut self.slots {
                for (i, it) in slot.info.iter().enumerate() {
                    let t = lines.get(i).cloned().unwrap_or_default();
                    if it.text() != t {
                        it.set_text(&t);
                    }
                }
                let entries: Vec<&BarEntry> = if slot.key == "combined" {
                    if enabled.is_empty() {
                        set.bar_entries.iter().filter(|e| e.item == BarItem::Cpu).collect()
                    } else {
                        enabled.clone()
                    }
                } else {
                    enabled.iter().filter(|e| format!("{:?}", e.item) == slot.key).copied().collect()
                };

                let mut title;
                let mut icon: Option<(u64, Option<Icon>)> = None;

                if set.bar_mode == BarMode::Graph {
                    let has_graphs = entries.iter().any(|e| widget_width(e.item) > 0);
                    if has_graphs {
                        let sg = strip_sig(&entries, s);
                        let new_icon = if sg != slot.last_icon_sig {
                            let (rgba, iw, ih) = render_graph_strip_rgba(&entries, s, false);
                            Icon::from_rgba(rgba, iw, ih).ok()
                        } else {
                            None
                        };
                        icon = Some((sg, new_icon));
                        let extra: Vec<String> = entries
                            .iter()
                            .filter(|e| widget_width(e.item) == 0)
                            .map(|e| value(e.item, s, set, weather))
                            .collect();
                        title = extra.join("  ");
                    } else {
                        title = entries.iter().map(|e| value(e.item, s, set, weather)).collect::<Vec<_>>().join("  ");
                    }
                } else {
                    let parts: Vec<String> = entries
                        .iter()
                        .map(|e| {
                            let v = value(e.item, s, set, weather);
                            match set.bar_mode {
                                BarMode::ValueOnly | BarMode::Graph | BarMode::Stacked => v,
                                BarMode::LabelAndValue => {
                                    let l = label(e.item);
                                    if l.is_empty() { v } else { format!("{l} {v}") }
                                }
                            }
                        })
                        .collect();
                    title = parts.join("  ");
                    if entries.len() == 1 && set.bar_mode == BarMode::Stacked {
                        let e = entries[0];
                        if !matches!(e.item, BarItem::Time | BarItem::WifiName | BarItem::Weather) {
                            let v = value(e.item, s, set, weather);
                            let sg = sig(&[], &format!("{}{}{:?}", label(e.item), v, e.color));
                            icon = Some((sg, if sg != slot.last_icon_sig { stacked_icon(label(e.item), &v, e.color) } else { None }));
                            title = String::new();
                        }
                    }
                }

                if let Some((sg, new_icon)) = icon {
                    if sg != slot.last_icon_sig {
                        if let Some(i) = new_icon {
                            let _ = slot.icon.set_icon(Some(i));
                        }
                        slot.last_icon_sig = sg;
                    }
                } else if slot.last_icon_sig != 1 {
                    let rgb = entries.first().map(|e| e.color).unwrap_or(set.theme_accent);
                    let _ = slot.icon.set_icon(dot_icon(rgb));
                    slot.last_icon_sig = 1;
                }
                if title != slot.last_title {
                    slot.icon.set_title(if title.is_empty() { None } else { Some(&title) });
                    slot.last_title = title;
                }
            }
        }
    }

    pub fn poll(set: &Settings) -> Vec<TrayAction> {
        let mut v = vec![];
        let mut menu_events = vec![];
        if let Some(q) = MENU_CLICKS.get() {
            if let Ok(mut g) = q.lock() {
                menu_events.append(&mut *g);
            }
        }
        while let Ok(e) = MenuEvent::receiver().try_recv() {
            menu_events.push(e);
        }
        for e in menu_events {
            v.push(match e.id.0.as_str() {
                "live_menu" => TrayAction::LiveMenu,
                "free_ram" => TrayAction::FreeRam,
                "smart_care" => TrayAction::SmartCare,
                "screen" => TrayAction::ScreenClean,
                "monitor" => TrayAction::Monitor,
                "quit" => TrayAction::Quit,
                _ => TrayAction::Open,
            });
        }

        let enabled: Vec<&BarEntry> = set.bar_entries.iter().filter(|e| e.enabled).collect();
        let mut click_events: Vec<QueuedTrayClick> = vec![];
        if let Some(q) = TRAY_CLICKS.get() {
            if let Ok(mut g) = q.lock() {
                click_events.append(&mut *g);
            }
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
                ..
            } = &ev
            {
                click_events.push(QueuedTrayClick { event: ev, macos_anchor: macos_click_anchor() });
            }
        }
        for queued in click_events {
            if let TrayIconEvent::Click {
                id,
                position,
                rect,
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
            } = queued.event
            {
                let rel_w = rect.size.width.max(1) as f64;
                let rel_frac = (position.x - rect.position.x) / rel_w;
                let tab = tab_for_click(&id.0, rel_frac, &enabled);
                if let Some((ax, ay, bounds)) = queued.macos_anchor {
                    v.push(TrayAction::ToggleDropdown {
                        tab,
                        x: ax,
                        y: ay,
                        logical: true,
                        screen_bounds: Some(bounds),
                    });
                } else {
                    let cx = rect.position.x + rel_w * 0.5;
                    let by = rect.position.y + rect.size.height as f64;
                    v.push(TrayAction::ToggleDropdown {
                        tab,
                        x: cx,
                        y: by,
                        logical: false,
                        screen_bounds: None,
                    });
                }
            }
        }
        v
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use native_tray::{install_wake_handlers, poll};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn install_wake_handlers(_ctx: eframe::egui::Context) {}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn poll(_set: &Settings) -> Vec<TrayAction> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::DiskInfo;

    #[test]
    fn graph_strip_renders_wide_clear_rgba() {
        let mut s = Snapshot::default();
        s.cpu = 28.0;
        s.cpu_user = 20.0;
        s.cpu_system = 8.0;
        s.p_cores = 16;
        s.cores = vec![24.0, 18.0, 42.0, 12.0, 65.0, 30.0, 15.0, 8.0, 50.0, 22.0, 10.0, 5.0];
        s.mem_total = 1000;
        s.mem_app = 380;
        s.mem_wired = 120;
        s.mem_compressed = 60;
        s.mem_used = 560;
        s.disks.push(DiskInfo { name: "Macintosh HD".into(), mount: "/".into(), total: 1000, free: 450, removable: false, fs: "apfs".into() });
        s.net_down = 42_000.0;
        s.net_up = 12_000.0;
        for (u, d) in [(2000.0, 14000.0), (8000.0, 32000.0), (5000.0, 21000.0), (16000.0, 48000.0), (12000.0, 42000.0)] {
            s.up_hist.push_back(u);
            s.down_hist.push_back(d);
        }
        let set = Settings::default();
        let enabled: Vec<&BarEntry> = set.bar_entries.iter().filter(|e| e.enabled).collect();
        let (rgba, w, h) = render_graph_strip_rgba(&enabled, &s, false);
        assert!(w > 450, "expected wide clear strip, got {w}");
        assert_eq!(h, H as u32);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert_eq!(tab_for_click("Memory", 0.5, &enabled), TopMenuTab::Memory);
        assert_eq!(tab_for_click("Disk", 0.5, &enabled), TopMenuTab::Disks);
        assert_eq!(tab_for_click("Network", 0.5, &enabled), TopMenuTab::Network);
        assert_eq!(tab_for_click("Cpu", 0.5, &enabled), TopMenuTab::Overview);
    }
}
