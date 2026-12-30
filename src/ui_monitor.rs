//! System Monitor: CPU, GPU, memory, disks, network, sensors, battery, weather, stargazing,
//! date & time, rules and the menu bar layout.

use crate::app::{hover_card, App, MonTab, Page};
use crate::fsutil::{human_bytes, human_duration, human_rate, now_secs};
use crate::monitor::{self, ProcRow, Snapshot};
use crate::state::{BarMode, CalEvent, Cmp, FanProfile, Metric, Rule, WorldClock};
use crate::theme::*;
use crate::tools::ToolId;
use crate::ui_home::trim;
use crate::weather::{self, Weather};
use chrono::{Datelike, Duration as CDur, Local, NaiveDate, Offset, TimeZone, Timelike};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind};

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn vals(h: &std::collections::VecDeque<f32>) -> Vec<f32> {
    h.iter().copied().collect()
}

fn pressure_color(level: u32) -> Color32 {
    match level {
        4 => bad(),
        2 => warn(),
        _ => good(),
    }
}

/// Draws a small weather picture (shapes only).
pub fn weather_icon(p: &egui::Painter, kind: &str, c: Pos2, s: f32) {
    let sun = Color32::from_rgb(255, 205, 90);
    let cloud = Color32::from_rgb(225, 230, 245);
    let dark = Color32::from_rgb(160, 170, 195);
    let draw_cloud = |p: &egui::Painter, c: Pos2, s: f32, col: Color32| {
        p.circle_filled(c + vec2(-0.18, 0.05) * s, 0.2 * s, col);
        p.circle_filled(c + vec2(0.05, -0.08) * s, 0.27 * s, col);
        p.circle_filled(c + vec2(0.26, 0.07) * s, 0.18 * s, col);
        p.rect_filled(Rect::from_min_max(c + vec2(-0.18, 0.05) * s, c + vec2(0.26, 0.25) * s), CornerRadius::ZERO, col);
    };
    match kind {
        "sun" => {
            p.circle_filled(c, 0.24 * s, sun);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 0.33 * s, c + d * 0.45 * s], Stroke::new(0.06 * s, sun));
            }
        }
        "moon" => {
            p.circle_filled(c, 0.28 * s, Color32::from_rgb(235, 230, 200));
            p.circle_filled(c + vec2(0.13, -0.1) * s, 0.24 * s, bg2());
        }
        "partly" => {
            p.circle_filled(c + vec2(-0.12, -0.12) * s, 0.22 * s, sun);
            draw_cloud(p, c + vec2(0.06, 0.08) * s, s * 0.85, cloud);
        }
        "rain" | "storm" | "snow" => {
            draw_cloud(p, c - vec2(0.0, 0.1) * s, s * 0.9, dark);
            for i in 0..3 {
                let x = -0.18 + i as f32 * 0.18;
                let a = c + vec2(x, 0.24) * s;
                match kind {
                    "snow" => {
                        p.circle_filled(a + vec2(0.0, 0.06 * s), 0.04 * s, Color32::WHITE);
                    }
                    _ => {
                        p.line_segment([a, a + vec2(-0.05, 0.16) * s], Stroke::new(0.05 * s, Color32::from_rgb(120, 180, 255)));
                    }
                }
            }
            if kind == "storm" {
                let pts = vec![c + vec2(0.02, 0.12) * s, c + vec2(-0.07, 0.3) * s, c + vec2(0.04, 0.3) * s, c + vec2(-0.04, 0.45) * s];
                p.add(Shape::line(pts, Stroke::new(0.05 * s, sun)));
            }
        }
        _ => draw_cloud(p, c, s, cloud),
    }
}

fn fmt_time(ts: i64, tz: Option<chrono_tz::Tz>, h24: bool) -> String {
    let f = if h24 { "%H:%M" } else { "%-I:%M %p" };
    match tz {
        Some(z) => z.timestamp_opt(ts, 0).single().map(|d| d.format(f).to_string()).unwrap_or_default(),
        None => Local.timestamp_opt(ts, 0).single().map(|d| d.format(f).to_string()).unwrap_or_default(),
    }
}

fn info_row(ui: &mut egui::Ui, k: &str, v: impl Into<String>) {
    ui.horizontal(|ui| {
        left_label(ui, 150.0, RichText::new(k).color(text_dim()));
        ui.label(RichText::new(v.into()).color(text()));
    });
}

fn proc_table(ui: &mut egui::Ui, rows: &[ProcRow], value: impl Fn(&ProcRow) -> (f32, String), color: Color32, width: f32) {
    if rows.is_empty() {
        ui.label(RichText::new("Collecting…").color(text_faint()));
    }
    for r in rows.iter().take(8) {
        let (frac, txt) = value(r);
        ui.horizontal(|ui| {
            left_label(ui, (width - 220.0).max(120.0), trim(&r.name, 34));
            usage_bar(ui, 110.0, frac, color);
            ui.label(RichText::new(txt).color(text_dim()));
        });
    }
}

/// A card with a title, a big value, a note and a history chart.
fn tile(ui: &mut egui::Ui, w: f32, title: &str, value: &str, note: &str, hist: &[f32], max: f32, color: Color32) -> egui::Response {
    let (rect, resp) = hover_card(ui, vec2(w, 132.0));
    let resp = named(resp, egui::WidgetType::Button, format!("{title}: {value}. {note}"));
    let p = ui.painter();
    p.text(rect.left_top() + vec2(14.0, 18.0), Align2::LEFT_CENTER, title, FontId::proportional(12.5), text_dim());
    p.text(rect.left_top() + vec2(14.0, 46.0), Align2::LEFT_CENTER, value, FontId::proportional(24.0), text());
    p.text(rect.left_top() + vec2(14.0, 72.0), Align2::LEFT_CENTER, trim(note, (w / 6.5) as usize), FontId::proportional(11.5), text_faint());
    let chart = Rect::from_min_max(pos2(rect.left() + 10.0, rect.bottom() - 42.0), pos2(rect.right() - 10.0, rect.bottom() - 8.0));
    let m = if max > 0.0 { max } else { hist.iter().copied().fold(0.0f32, f32::max).max(1.0) * 1.15 };
    sparkline(p, chart, hist, m, color, true);
    resp
}

fn chart_card(ui: &mut egui::Ui, w: f32, h: f32, title: &str, series: &[(&[f32], Color32, &str)], max: f32, unit: &dyn Fn(f32) -> String) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), card_bg());
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
    p.text(rect.left_top() + vec2(14.0, 16.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), text_dim());
    let mut x = rect.right() - 14.0;
    for (vals, col, name) in series.iter().rev() {
        let last = vals.last().copied().unwrap_or(0.0);
        let ink = readable(*col);
        let g = p.layout_no_wrap(format!("{name} {}", unit(last)), FontId::proportional(12.0), ink);
        x -= g.size().x;
        p.galley(pos2(x, rect.top() + 9.0), g, ink);
        x -= 14.0;
    }
    let chart = Rect::from_min_max(rect.left_top() + vec2(12.0, 34.0), rect.right_bottom() - vec2(12.0, 10.0));
    dot_matrix_well(p, chart);
    let inner = chart.shrink2(vec2(4.0, 4.0));
    let m = if max > 0.0 { max } else { series.iter().flat_map(|s| s.0.iter().copied()).fold(1.0f32, f32::max) * 1.15 };
    for (i, (vals, col, _)) in series.iter().enumerate() {
        neatcraft_spline(p, inner, vals, m, *col, i == 0, true);
    }
    p.text(chart.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, unit(m), FontId::proportional(11.0), text_faint());
}

/// The moon as it looks from the northern half of the world. `phase` runs from 0 (new) to 1.
fn moon(p: &egui::Painter, c: egui::Pos2, r: f32, phase: f32) {
    let (lit, dark) = (Color32::from_rgb(235, 230, 205), Color32::from_rgb(58, 56, 80));
    p.circle_filled(c, r, dark);
    // Rows between the bright edge and the line where day ends
    let waxing = phase < 0.5;
    let end = (phase * std::f32::consts::TAU).cos();
    let mut m = egui::Mesh::default();
    let rows = 48;
    for i in 0..=rows {
        let y = -1.0 + 2.0 * i as f32 / rows as f32;
        let half = (1.0 - y * y).max(0.0).sqrt();
        let (from, to) = if waxing { (half * end, half) } else { (-half, -half * end) };
        m.colored_vertex(c + vec2(from, y) * r, lit);
        m.colored_vertex(c + vec2(to, y) * r, lit);
        if i > 0 {
            let n = i * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n, n + 1);
        }
    }
    p.add(Shape::mesh(m));
    p.circle_stroke(c, r, Stroke::new(1.0_f32, card_border()));
}

fn dots(ui: &mut egui::Ui, n: u8, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(70.0, 14.0), Sense::hover());
    for i in 0..5 {
        let c = pos2(r.left() + 6.0 + i as f32 * 13.0, r.center().y);
        if i < n {
            ui.painter().circle_filled(c, 4.5, color);
        } else {
            ui.painter().circle_stroke(c, 4.0, Stroke::new(1.0_f32, text_faint()));
        }
    }
}

impl App {
    pub fn page_monitor(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("System Monitor").size(28.0).strong());
            ui.add_space(10.0);
            if !self.snap.ready {
                ui.spinner();
                ui.label(RichText::new("Taking the first readings…").color(text_dim()));
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for tab in MonTab::available() {
                if tab_pill(ui, tab.name(), self.mon_tab == tab).clicked() {
                    self.mon_tab = tab;
                }
            }
        });
        ui.add_space(8.0);
        let s = self.snap.clone();
        egui::ScrollArea::vertical().id_salt(("mon", self.mon_tab as u8)).auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            match self.mon_tab {
                MonTab::Overview => self.mon_overview(ui, &s, w),
                MonTab::Cpu => self.mon_cpu(ui, &s, w),
                MonTab::Gpu => self.mon_gpu(ui, &s, w),
                MonTab::Memory => self.mon_memory(ui, &s, w),
                MonTab::Disks => self.mon_disks(ui, &s, w),
                MonTab::Network => self.mon_network(ui, &s, w),
                MonTab::Sensors => self.mon_sensors(ui, &s, w),
                MonTab::Battery => self.mon_battery(ui, &s, w),
                MonTab::Weather => self.mon_weather(ui, w),
                MonTab::Astronomy => self.mon_sky(ui),
                MonTab::Time => self.mon_time(ui, w),
                MonTab::Rules => self.mon_rules(ui, &s),
                MonTab::MenuBar => self.mon_bar(ui, &s, w),
            }
        });
    }

    fn mon_overview(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let gap = 12.0;
        let cols = ((w + gap) / (250.0 + gap)).floor().clamp(1.0, 4.0) as usize;
        let tw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        let use_f = self.p.settings.weather_use_f;
        let disk = s.startup_disk().cloned().unwrap_or_default();
        let wb = self.weather_brief();
        let tiles: Vec<(MonTab, String, String, String, Vec<f32>, f32, Color32)> = vec![
            (MonTab::Cpu, "CPU".into(), format!("{:.0}%", s.cpu), format!("Load {:.2} · up {}", s.load[0], human_duration(s.uptime)), vals(&s.cpu_hist), 100.0, Color32::from_rgb(120, 200, 255)),
            (MonTab::Gpu, "GPU".into(), s.gpu.map(|g| format!("{g:.0}%")).unwrap_or("—".into()), s.gpu_name.clone(), vals(&s.gpu_hist), 100.0, Color32::from_rgb(255, 140, 170)),
            (MonTab::Memory, "Memory".into(), format!("{:.0}%", s.mem_pct()), format!("Pressure {} · swap {}", s.pressure_name(), human_bytes(s.swap_used)), vals(&s.mem_hist), 100.0, pressure_color(s.pressure_level)),
            (MonTab::Disks, crate::platform::os().startup_disk().into(), format!("{} free", human_bytes(disk.free)), format!("of {} · read {} · write {}", human_bytes(disk.total), human_rate(s.disk_read), human_rate(s.disk_write)), vals(&s.disk_read_hist), 0.0, Color32::from_rgb(200, 160, 255)),
            (MonTab::Network, "Network".into(), format!("↓ {}", human_rate(s.net_down)), format!("↑ {} · {}", human_rate(s.net_up), if s.net.online { "online" } else if s.net.checked { "offline" } else { "checking" }), vals(&s.down_hist), 0.0, Color32::from_rgb(255, 200, 110)),
            (MonTab::Sensors, "Hottest sensor".into(), s.hottest().map(|(_, c)| crate::tray::temp_text(c, use_f)).unwrap_or("—".into()), s.hottest().map(|(n, _)| n).unwrap_or_else(|| "No readings".into()), vals(&s.temp_hist), 0.0, Color32::from_rgb(255, 150, 110)),
            (MonTab::Battery, "Battery".into(), if s.battery.present { format!("{:.0}%", s.battery.percent) } else { "—".into() }, format!("{} · {}", s.battery.status(), s.battery.condition()), vec![], 0.0, good()),
            (MonTab::Weather, "Weather".into(), wb.as_ref().map(|(tc, _)| weather::fmt_temp(*tc, use_f)).unwrap_or("—".into()), wb.as_ref().map(|(_, d)| d.clone()).unwrap_or_else(|| "Loading forecast".into()), vec![], 0.0, Color32::from_rgb(160, 210, 255)),
        ];
        let mut go: Option<MonTab> = None;
        for row in tiles.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (tab, title, value, note, hist, max, col) in row {
                    if tile(ui, tw, title, value, note, hist, *max, *col).clicked() {
                        go = Some(*tab);
                    }
                }
            });
            ui.add_space(gap);
        }
        if let Some(g) = go {
            self.mon_tab = g;
        }
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, "Connection");
            let n = &s.net;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, if n.online { good() } else if n.checked { bad() } else { text_faint() });
                ui.label(if n.online { "Connected to the internet" } else if n.checked { "No internet connection" } else { "Checking…" });
                if let Some(l) = n.latency_ms {
                    ui.label(RichText::new(format!("· {l:.0} ms")).color(text_dim()));
                }
                if n.vpn {
                    badge(ui, "VPN on", good());
                }
            });
            info_row(ui, "Public IP", n.public_ip.clone().unwrap_or("—".into()));
            info_row(ui, "Location", match (&n.city, &n.country) {
                (Some(c), Some(k)) => format!("{c}, {k}"),
                (None, Some(k)) => k.clone(),
                _ => "—".into(),
            });
        });
    }

    fn mon_cpu(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let set = &self.p.settings;
        let (pc, ec) = (rgb(set.perf_core_color), rgb(set.eff_core_color));
        chart_card(ui, w, 190.0, "CPU usage", &[(&vals(&s.cpu_hist), Color32::from_rgb(120, 200, 255), "Total")], 100.0, &|v| format!("{v:.0}%"));
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width(w * 0.42 - 28.0);
                section_title(ui, "Processor");
                info_row(ui, "Chip", if s.cpu_name.is_empty() { "—".to_string() } else { s.cpu_name.clone() });
                info_row(ui, "Cores", if s.e_cores + s.p_cores > 0 { format!("{} performance · {} efficiency", s.p_cores, s.e_cores) } else { format!("{}", s.cores.len()) });
                info_row(ui, "Usage", format!("{:.0}% (user {:.0}%, system {:.0}%)", s.cpu, s.cpu_user, s.cpu_system));
                info_row(ui, "Load averages", format!("{:.2} · {:.2} · {:.2}", s.load[0], s.load[1], s.load[2]));
                info_row(ui, "Frequency", if s.freq_mhz > 0 { format!("{:.2} GHz", s.freq_mhz as f64 / 1000.0) } else { "Not reported".into() });
                info_row(ui, "Uptime", human_duration(s.uptime));
                if let Some(c) = s.sensors.cpu_temp {
                    info_row(ui, "Temperature", crate::tray::temp_text(c, self.p.settings.weather_use_f));
                }
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Using the most CPU");
                proc_table(ui, &s.top_cpu, |r| (r.cpu / 100.0, format!("{:.1}%", r.cpu)), Color32::from_rgb(120, 200, 255), w * 0.58 - 38.0);
            });
        });
        ui.add_space(10.0);
        section_title(ui, "Each core");
        if self.p.settings.core_style_split && s.e_cores > 0 {
            ui.horizontal(|ui| {
                badge(ui, "Performance", pc);
                badge(ui, "Efficiency", ec);
            });
        }
        let gap = 10.0;
        let cols = ((w + gap) / (150.0 + gap)).floor().clamp(2.0, 8.0) as usize;
        let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        let idx: Vec<usize> = (0..s.cores.len()).collect();
        for row in idx.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &i in row {
                    let eff = i < s.e_cores;
                    let col = if self.p.settings.core_style_split && s.e_cores > 0 { if eff { ec } else { pc } } else { Color32::from_rgb(120, 200, 255) };
                    let (rect, _) = ui.allocate_exact_size(vec2(cw, 84.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, CornerRadius::same(12), card_bg());
                    let kind = if s.e_cores > 0 { if eff { "E" } else { "P" } } else { "" };
                    p.text(rect.left_top() + vec2(10.0, 14.0), Align2::LEFT_CENTER, format!("Core {} {kind}", i + 1), FontId::proportional(11.5), text_dim());
                    p.text(rect.right_top() + vec2(-10.0, 14.0), Align2::RIGHT_CENTER, format!("{:.0}%", s.cores[i]), FontId::proportional(13.0), col);
                    if let Some(h) = s.core_hist.get(i) {
                        sparkline(p, Rect::from_min_max(rect.left_top() + vec2(8.0, 28.0), rect.right_bottom() - vec2(8.0, 8.0)), &vals(h), 100.0, col, true);
                    }
                }
            });
            ui.add_space(gap);
        }
    }

    fn mon_gpu(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        chart_card(ui, w, 190.0, "GPU load", &[(&vals(&s.gpu_hist), Color32::from_rgb(255, 140, 170), "Load")], 100.0, &|v| format!("{v:.0}%"));
        ui.add_space(10.0);
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, "Graphics");
            info_row(ui, "Graphics", if s.gpu_name.is_empty() { "—".to_string() } else { s.gpu_name.clone() });
            if !s.gpu_cores.is_empty() {
                info_row(ui, "Cores", s.gpu_cores.clone());
            }
            info_row(ui, "Load", s.gpu.map(|g| format!("{g:.0}%")).unwrap_or("Not reported".into()));
            info_row(ui, "Memory in use", if s.gpu_mem_used > 0 { format!("{} (allocated {})", human_bytes(s.gpu_mem_used), human_bytes(s.gpu_mem_alloc)) } else { "Not reported".into() });
            info_row(ui, "Temperature", s.sensors.gpu_temp.map(|c| crate::tray::temp_text(c, self.p.settings.weather_use_f)).unwrap_or("Not reported".into()));
            info_row(ui, "Frequency", "Not reported without administrator access");
            if let Some(note) = crate::platform::os().gpu_note() {
                ui.label(RichText::new(note).size(12.0).color(text_faint()));
            }
        });
    }

    fn mon_memory(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let pc = pressure_color(s.pressure_level);
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(240.0, 240.0), Sense::hover());
            let c = r.center();
            let p = ui.painter();
            ring_gauge(p, c, 96.0, 14.0, s.mem_pct() / 100.0, pc);
            p.text(c - vec2(0.0, 10.0), Align2::CENTER_CENTER, format!("{:.0}%", s.mem_pct()), FontId::proportional(34.0), text());
            p.text(c + vec2(0.0, 22.0), Align2::CENTER_CENTER, format!("Pressure: {}", s.pressure_name()), FontId::proportional(13.0), readable(pc));
            ui.vertical(|ui| {
                chart_card(ui, w - 260.0, 150.0, "Memory used", &[(&vals(&s.mem_hist), pc, "Used")], 100.0, &|v| format!("{v:.0}%"));
                ui.label(RichText::new(crate::platform::os().pressure_note()).size(12.0).color(text_dim()));
                ui.horizontal(|ui| {
                    if crate::platform::os().has_tool(ToolId::FreeRam) && ui.button("Free Up RAM").clicked() {
                        self.page = Page::Tool(ToolId::FreeRam);
                    }
                });
            });
        });
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width(w * 0.45 - 28.0);
                section_title(ui, "Breakdown");
                info_row(ui, "Physical memory", human_bytes(s.mem_total));
                info_row(ui, "Used", human_bytes(s.mem_used));
                info_row(ui, "App memory", human_bytes(s.mem_app));
                // only some systems break memory down this far
                for (label, bytes) in [("Wired", s.mem_wired), ("Compressed", s.mem_compressed), ("Cached files", s.mem_cached)] {
                    if bytes > 0 {
                        info_row(ui, label, human_bytes(bytes));
                    }
                }
                info_row(ui, "Free", human_bytes(s.mem_free));
                info_row(ui, "Swap used", format!("{} of {}", human_bytes(s.swap_used), human_bytes(s.swap_total)));
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Using the most memory");
                let total = s.mem_total.max(1) as f32;
                proc_table(ui, &s.top_mem, |r| (r.mem as f32 / total * 4.0, human_bytes(r.mem)), pc, w * 0.55 - 38.0);
            });
        });
    }

    fn mon_disks(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        chart_card(
            ui,
            w,
            170.0,
            "Disk activity",
            &[(&vals(&s.disk_read_hist), Color32::from_rgb(120, 200, 255), "Read"), (&vals(&s.disk_write_hist), Color32::from_rgb(255, 150, 110), "Write")],
            0.0,
            &|v| human_rate(v as f64),
        );
        ui.add_space(10.0);
        section_title(ui, "Volumes");
        for d in &s.disks {
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if d.name.is_empty() { d.mount.clone() } else { d.name.clone() }).strong());
                    ui.label(RichText::new(format!("{} · {}{}", d.mount, d.fs, if d.removable { " · removable" } else { "" })).color(text_faint()));
                });
                let used = d.total.saturating_sub(d.free);
                ui.horizontal(|ui| {
                    usage_bar(ui, (w - 320.0).max(200.0), used as f32 / d.total.max(1) as f32, Color32::from_rgb(200, 160, 255));
                    ui.label(format!("{} used · {} free of {}", human_bytes(used), human_bytes(d.free), human_bytes(d.total)));
                });
            });
            ui.add_space(6.0);
        }
        ui.add_space(6.0);
        vpanel(ui, |ui| {
            fill_width(ui);
            ui.horizontal(|ui| {
                section_title(ui, "SSD Read / Write Totals");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Print Storage & SSD Report…").clicked() {
                        match crate::reports::save_and_open_report(
                            crate::reports::ReportKind::StorageSsd,
                            s,
                            &self.p.battery_history,
                        ) {
                            Ok(p) => self.toast(format!("Report opened: {}", crate::fsutil::display_path(&p))),
                            Err(e) => self.toast(e),
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                info_row(ui, "Session Read", human_bytes(s.session_disk_read));
                ui.add_space(24.0);
                info_row(ui, "Session Written", human_bytes(s.session_disk_write));
            });
            match (s.ssd_lifetime_read, s.ssd_lifetime_write) {
                (Some(lr), Some(lw)) => {
                    ui.horizontal(|ui| {
                        info_row(ui, "NVMe Lifetime Read", human_bytes(lr));
                        ui.add_space(24.0);
                        info_row(ui, "NVMe Lifetime Written", human_bytes(lw));
                    });
                }
                _ => {
                    ui.label(RichText::new(crate::platform::os().smart_totals_note()).size(11.5).color(text_faint()));
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width(w * 0.5 - 28.0);
                section_title(ui, "Drives and health (S.M.A.R.T.)");
                if s.phys.is_empty() {
                    ui.label(RichText::new("Reading drive details…").color(text_faint()));
                }
                for d in &s.phys {
                    ui.horizontal(|ui| {
                        let ok = d.smart.eq_ignore_ascii_case("verified");
                        let col = if ok { good() } else if d.smart.is_empty() || d.smart.contains("Not") { text_faint() } else { warn() };
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 5.0, col);
                        ui.vertical(|ui| {
                            ui.label(format!("{} ({})", trim(&d.name, 34), d.id));
                            ui.label(RichText::new(format!("{} · {} · {} · {} · health: {}", d.size, d.protocol, if d.ssd { "SSD" } else { "disk" }, if d.internal { "internal" } else { "external" }, if d.smart.is_empty() { "not reported" } else { &d.smart })).size(11.5).color(text_dim()));
                        });
                    });
                }
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Reading and writing the most");
                let max = s.top_disk.iter().map(|r| r.disk_read + r.disk_write).max().unwrap_or(1).max(1) as f32;
                proc_table(ui, &s.top_disk, |r| ((r.disk_read + r.disk_write) as f32 / max, format!("{}/s", human_bytes((r.disk_read + r.disk_write) / 2))), Color32::from_rgb(200, 160, 255), w * 0.5 - 38.0);
            });
        });
    }

    fn mon_network(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        chart_card(
            ui,
            w,
            190.0,
            "Bandwidth",
            &[(&vals(&s.down_hist), Color32::from_rgb(110, 210, 255), "↓"), (&vals(&s.up_hist), Color32::from_rgb(255, 170, 110), "↑")],
            0.0,
            &|v| human_rate(v as f64),
        );
        ui.add_space(10.0);
        let n = &s.net;
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width(w * 0.5 - 28.0);
                section_title(ui, "Connection");
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, if n.online { good() } else if n.checked { bad() } else { text_faint() });
                    ui.label(if n.online { "Online" } else if n.checked { "Offline" } else { "Checking…" });
                    if let Some(l) = n.latency_ms {
                        ui.label(RichText::new(format!("{l:.0} ms to the internet")).color(text_dim()));
                    }
                });
                info_row(ui, "Interface", if n.iface.is_empty() { "—".into() } else { n.iface.clone() });
                info_row(ui, "Wi-Fi network", n.wifi_name.clone().unwrap_or_else(|| "Not on Wi-Fi (or name hidden)".into()));
                info_row(ui, "Private IP", if n.private_ip.is_empty() { "—".into() } else { n.private_ip.clone() });
                info_row(ui, "Router", if n.router.is_empty() { "—".into() } else { n.router.clone() });
                info_row(ui, "Public IP", n.public_ip.clone().unwrap_or("—".into()));
                info_row(ui, "Provider", n.isp.clone().unwrap_or("—".into()));
                info_row(ui, "Seen from", match (&n.city, &n.country) {
                    (Some(c), Some(k)) => format!("{c}, {k}"),
                    (None, Some(k)) => k.clone(),
                    _ => "—".into(),
                });
                info_row(ui, "VPN", if n.vpn { format!("On · exits in {}", n.country.clone().unwrap_or("an unknown country".into())) } else { "Off".into() });
                info_row(ui, "This session", format!("↓ {} · ↑ {}", human_bytes(s.session_down), human_bytes(s.session_up)));
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Using the network the most");
                if s.top_net.is_empty() {
                    ui.label(RichText::new("Collecting…").color(text_faint()));
                }
                let max = s.top_net.iter().map(|x| x.1 + x.2).fold(1.0, f64::max);
                for (name, down, up) in s.top_net.iter().take(8) {
                    ui.horizontal(|ui| {
                        left_label(ui, 180.0, trim(name, 26));
                        usage_bar(ui, 90.0, ((down + up) / max) as f32, Color32::from_rgb(110, 210, 255));
                        ui.label(RichText::new(format!("↓ {} ↑ {}", human_rate(*down), human_rate(*up))).size(11.5).color(text_dim()));
                    });
                }
            });
        });
    }

    fn mon_sensors(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let use_f = self.p.settings.weather_use_f;
        let r = &s.sensors;
        ui.label(RichText::new("Raw readings straight from the sensors. NeatCraft doesn't color them as good or bad: add a rule if you want a warning.").color(text_dim()));
        ui.add_space(6.0);
        if !r.temps.is_empty() {
            chart_card(ui, w, 150.0, "Hottest sensor", &[(&vals(&s.temp_hist), Color32::from_rgb(255, 150, 110), "")], 0.0, &|v| crate::tray::temp_text(v as f64, use_f));
            ui.add_space(10.0);
        }
        let col_w = (w - 20.0 - 4.0 * ui.spacing().item_spacing.x) / 3.0;
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width(col_w - 28.0);
                section_title(ui, "Temperatures");
                if r.temps.is_empty() {
                    ui.label(RichText::new("No temperature sensors answered.").color(text_faint()));
                }
                egui::ScrollArea::vertical().id_salt("temps").max_height(320.0).show_following(ui, |ui| {
                    for (n, c) in &r.temps {
                        ui.horizontal(|ui| {
                            left_label(ui, col_w - 110.0, RichText::new(trim(n, 30)).size(12.0));
                            ui.label(RichText::new(crate::tray::temp_text(*c, use_f)).size(12.0));
                        });
                    }
                });
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                ui.set_width(col_w - 28.0);
                section_title(ui, "Power");
                if let Some(wt) = r.system_watts {
                    info_row(ui, "System power", format!("{wt:.1} W"));
                }
                if s.battery.present {
                    info_row(ui, "Battery", format!("{:.2} V · {:.2} A · {:.1} W", s.battery.voltage, s.battery.amps, s.battery.watts));
                }
                if !r.voltages.is_empty() {
                    ui.label(RichText::new("Voltage").color(text_dim()));
                }
                for (n, v) in r.voltages.iter().take(10) {
                    ui.label(RichText::new(format!("{}: {v:.3} V", trim(n, 26))).size(12.0));
                }
                if !r.currents.is_empty() {
                    ui.label(RichText::new("Current").color(text_dim()));
                }
                for (n, v) in r.currents.iter().take(10) {
                    ui.label(RichText::new(format!("{}: {v:.3} A", trim(n, 26))).size(12.0));
                }
                if r.voltages.is_empty() && r.currents.is_empty() && r.system_watts.is_none() {
                    ui.label(RichText::new(format!("Not reported by this {}.", crate::platform::os().computer())).color(text_faint()));
                }
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Fans");
                if r.fans.is_empty() {
                    ui.label(RichText::new(if crate::platform::os() == crate::platform::Os::Mac { "This Mac has no fans, or they're off." } else { "No fan speeds reported." }).color(text_faint()));
                }
                for f in &r.fans {
                    ui.label(format!("{}: {:.0} rpm", f.name, f.rpm));
                    let frac = if f.max > f.min { ((f.rpm - f.min) / (f.max - f.min)) as f32 } else { 0.0 };
                    ui.horizontal(|ui| {
                        usage_bar(ui, col_w - 120.0, frac, Color32::from_rgb(120, 200, 255));
                        ui.label(RichText::new(format!("{:.0}–{:.0}", f.min, f.max)).size(11.0).color(text_faint()));
                    });
                }
            });
        });
        ui.add_space(10.0);
        self.fan_profiles(ui, s, w);
    }

    fn fan_profiles(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let use_f = self.p.settings.weather_use_f;
        let mut changed = false;
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, "Fan profiles");
            ui.label(RichText::new("Plan how fast the fans should run at each temperature. NeatCraft shows what a profile would ask for right now; it doesn't change your fans.").size(12.0).color(text_dim()));
            let set = &mut self.p.settings;
            ui.horizontal(|ui| {
                for i in 0..set.fan_profiles.len() {
                    if ui.selectable_label(set.active_fan_profile == i, &set.fan_profiles[i].name).clicked() {
                        set.active_fan_profile = i;
                        changed = true;
                    }
                }
                if ui.button("+ New").clicked() {
                    set.fan_profiles.push(FanProfile { name: format!("Profile {}", set.fan_profiles.len() + 1), points: vec![(40.0, 0.0), (70.0, 50.0), (90.0, 100.0)], boost_on_battery: false });
                    set.active_fan_profile = set.fan_profiles.len() - 1;
                    changed = true;
                }
            });
            let n = set.fan_profiles.len();
            if n == 0 {
                return;
            }
            let ai = set.active_fan_profile.min(n - 1);
            let prof = &mut set.fan_profiles[ai];
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        changed |= ui.add(field(&mut prof.name, "").named("Profile name").desired_width(180.0)).changed();
                    });
                    let mut del: Option<usize> = None;
                    for (i, pt) in prof.points.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            changed |= ui.add(egui::DragValue::new(&mut pt.0).range(20.0..=110.0).suffix(" °C")).called("Temperature").changed();
                            ui.label("→");
                            changed |= ui.add(egui::DragValue::new(&mut pt.1).range(0.0..=100.0).suffix(" %")).called("Fan speed").changed();
                            if named(ui.button("✕").on_hover_text("Remove"), egui::WidgetType::Button, "Remove this point").clicked() {
                                del = Some(i);
                            }
                        });
                    }
                    if let Some(d) = del {
                        prof.points.remove(d);
                        changed = true;
                    }
                    if ui.button("+ Point").clicked() {
                        let last = prof.points.last().copied().unwrap_or((50.0, 30.0));
                        prof.points.push(((last.0 + 10.0).min(110.0), (last.1 + 20.0).min(100.0)));
                        changed = true;
                    }
                    changed |= ui.checkbox(&mut prof.boost_on_battery, "Allow full speed on battery").changed();
                    prof.points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    if let Some(c) = s.sensors.cpu_temp.or(s.hottest().map(|h| h.1)) {
                        let pct = crate::sensors::profile_fan_percent(&prof.points, c as f32);
                        ui.label(RichText::new(format!("At {} now, this profile asks for {:.0}% fan speed.", crate::tray::temp_text(c, use_f), pct)).color(text()));
                    }
                });
                // curve
                let (rect, _) = ui.allocate_exact_size(vec2((w - 380.0).max(200.0), 180.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, CornerRadius::same(10), well_bg());
                p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
                let map = |t: f32, f: f32| pos2(rect.left() + (t - 20.0) / 90.0 * rect.width(), rect.bottom() - f / 100.0 * rect.height());
                for k in [40.0, 60.0, 80.0, 100.0] {
                    let a = map(k, 0.0);
                    p.line_segment([a, pos2(a.x, rect.top())], Stroke::new(1.0_f32, grid_line()));
                    p.text(a + vec2(2.0, -12.0), Align2::LEFT_CENTER, crate::tray::temp_text(k as f64, use_f), FontId::proportional(11.0), text_faint());
                }
                let mut pts = vec![map(20.0, prof.points.first().map(|x| x.1).unwrap_or(0.0))];
                pts.extend(prof.points.iter().map(|(t, f)| map(*t, *f)));
                pts.push(map(110.0, prof.points.last().map(|x| x.1).unwrap_or(100.0)));
                p.add(Shape::line(pts.clone(), Stroke::new(2.5_f32, accent())));
                for q in &pts[1..pts.len() - 1] {
                    p.circle_filled(*q, 4.0, accent());
                }
                if let Some(c) = s.sensors.cpu_temp.or(s.hottest().map(|h| h.1)) {
                    let x = map((c as f32).clamp(20.0, 110.0), 0.0).x;
                    p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.5_f32, with_alpha(Color32::from_rgb(255, 150, 110), 180)));
                }
            });
            if n > 1 && ui.button("Delete this profile").clicked() {
                set.fan_profiles.remove(ai);
                set.active_fan_profile = 0;
                changed = true;
            }
        });
        if changed {
            self.dirty = true;
        }
    }

    fn mon_battery(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let b = &s.battery;
        let use_f = self.p.settings.weather_use_f;
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(230.0, 230.0), Sense::hover());
            let c = r.center();
            let p = ui.painter();
            let col = if b.percent < 20.0 { warn() } else { good() };
            ring_gauge(p, c, 92.0, 14.0, (b.percent / 100.0) as f32, col);
            p.text(c - vec2(0.0, 8.0), Align2::CENTER_CENTER, if b.present { format!("{:.0}%", b.percent) } else { "—".into() }, FontId::proportional(36.0), text());
            p.text(c + vec2(0.0, 24.0), Align2::CENTER_CENTER, b.status(), FontId::proportional(13.0), text_dim());
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Battery");
                if !b.present {
                    ui.label(RichText::new(format!("This {} has no battery.", crate::platform::os().computer())).color(text_dim()));
                    return;
                }
                ui.horizontal(|ui| {
                    left_label(ui, 150.0, RichText::new("Condition").color(text_dim()));
                    let cond = b.condition();
                    ui.label(RichText::new(cond).color(if cond == "Service Recommended" { warn() } else { text() }));
                });
                if b.design_mah > 0.0 {
                info_row(ui, "Health", format!("{:.0}% of its original capacity", b.health_pct));
                info_row(ui, "Capacity", format!("{:.0} mAh now · {:.0} mAh full · {:.0} mAh when new", b.current_mah, b.max_mah, b.design_mah));
                info_row(ui, "Charge cycles", format!("{}", b.cycles));
                }
                if let Some(m) = b.minutes_left {
                    info_row(ui, if b.charging { "Until full" } else { "Time left" }, format!("{}h {:02}m", m / 60, m % 60));
                }
                if b.temp_c > 0.0 {
                    info_row(ui, "Temperature", crate::tray::temp_text(b.temp_c, use_f));
                }
                if b.voltage > 0.0 {
                    info_row(ui, "Power", format!("{:.2} V · {:.2} A · {:.1} W", b.voltage, b.amps, b.watts));
                }
                if let Some(a) = b.adapter_watts {
                    info_row(ui, "Power adapter", format!("{a:.0} W"));
                }
                ui.label(RichText::new(format!("Service Recommended shows when health falls below {:.0}% of the original capacity.", monitor::SERVICE_BELOW_PCT)).size(11.5).color(text_faint()));
            });
        });
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width(w * 0.56 - 28.0);
                ui.horizontal(|ui| {
                    section_title(ui, "Lifetime Capacity History");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Print Battery Report…").clicked() {
                            match crate::reports::save_and_open_report(
                                crate::reports::ReportKind::BatteryLifetime,
                                s,
                                &self.p.battery_history,
                            ) {
                                Ok(p) => self.toast(format!("Report opened: {}", crate::fsutil::display_path(&p))),
                                Err(e) => self.toast(e),
                            }
                        }
                    });
                });
                let hist: Vec<f32> = self.p.battery_history.iter().map(|x| x.health_pct as f32).collect();
                if hist.len() >= 2 {
                    let (hr, _) = ui.allocate_exact_size(vec2(w * 0.56 - 56.0, 96.0), Sense::hover());
                    dot_matrix_well(ui.painter(), hr);
                    neatcraft_spline(ui.painter(), hr.shrink(4.0), &hist, 105.0, good(), true, true);
                } else {
                    ui.label(RichText::new("NeatCraft logs battery health & cycle milestones automatically over time to chart long-term capacity.").size(12.0).color(text_dim()));
                }
                if !self.p.battery_history.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("{} recorded samples · Latest cycle count: {}", self.p.battery_history.len(), b.cycles)).size(11.5).color(text_faint()));
                }
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Charge Threshold & Low-Battery Alerts");
                let mut changed = false;
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut self.p.settings.battery_charge_limit_alert, "Unplug reminder at").changed();
                    changed |= ui.add(egui::DragValue::new(&mut self.p.settings.battery_charge_limit_pct).range(50..=95).suffix("%")).called("Unplug reminder level").changed();
                });
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut self.p.settings.battery_low_alert, "Low battery alert below").changed();
                    changed |= ui.add(egui::DragValue::new(&mut self.p.settings.battery_low_pct).range(5..=40).suffix("%")).called("Low battery level").changed();
                });
                ui.label(RichText::new("Helps preserve long-term lithium battery health by alerting you at your ideal charge range.").size(11.5).color(text_faint()));
                if changed {
                    self.dirty = true;
                }
            });
        });
        ui.add_space(10.0);
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, "Bluetooth devices");
            if s.bt.is_empty() {
                ui.label(RichText::new("No connected Bluetooth devices report a battery level.").color(text_faint()));
            }
            for d in &s.bt {
                ui.horizontal(|ui| {
                    left_label(ui, 220.0, trim(&d.name, 30));
                    for (part, lvl) in &d.levels {
                        ui.label(RichText::new(part).color(text_dim()));
                        usage_bar(ui, 70.0, *lvl as f32 / 100.0, if *lvl < 20 { warn() } else { good() });
                        ui.label(format!("{lvl}%"));
                        ui.add_space(8.0);
                    }
                });
            }
        });
    }

    // ------------------------------------------------------------ weather

    fn place_search(&mut self, ui: &mut egui::Ui, for_clock: bool) {
        let (results, searching) = self.weather.lock().map(|w| (w.search.clone(), w.searching)).unwrap_or_default();
        let q = if for_clock { &mut self.clock_query } else { &mut self.place_query };
        let mut go = false;
        ui.horizontal(|ui| {
            let r = ui.add(field(q, if for_clock { "Add a city…" } else { "Search for a place…" }).desired_width(240.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
            if ui.button("Search").clicked() {
                go = true;
            }
            if searching {
                ui.spinner();
            }
        });
        if go && q.trim().len() >= 2 {
            weather::start_search(&self.weather, q.trim().to_string());
        }
        if !results.is_empty() && !(for_clock && self.clock_query.is_empty()) && !(!for_clock && self.place_query.is_empty()) {
            let mut pick: Option<weather::Place> = None;
            ui.horizontal_wrapped(|ui| {
                for pl in results.iter().take(8) {
                    if ui.button(trim(&pl.name, 40)).clicked() {
                        pick = Some(pl.clone());
                    }
                }
            });
            if let Some(pl) = pick {
                if for_clock {
                    let name = pl.name.split(',').next().unwrap_or(&pl.name).trim().to_string();
                    self.p.settings.world_clocks.push(WorldClock { name, tz: pl.timezone.clone(), lat: pl.lat, lon: pl.lon });
                    self.clock_query.clear();
                } else {
                    self.p.settings.weather_place = pl.name.clone();
                    self.p.settings.weather_lat = pl.lat;
                    self.p.settings.weather_lon = pl.lon;
                    weather::refresh(&self.weather, pl.lat, pl.lon, pl.name.clone());
                    self.place_query.clear();
                }
                if let Ok(mut w) = self.weather.lock() {
                    w.search.clear();
                }
                self.dirty = true;
            }
        }
    }

    fn mon_weather(&mut self, ui: &mut egui::Ui, w: f32) {
        let use_f = self.p.settings.weather_use_f;
        ui.horizontal(|ui| {
            self.place_search(ui, false);
            if ui.button("Use My Location").clicked() {
                self.p.settings.weather_place.clear();
                self.p.settings.weather_lat = 0.0;
                self.p.settings.weather_lon = 0.0;
                weather::refresh(&self.weather, 0.0, 0.0, String::new());
                self.dirty = true;
            }
            ui.radio_value(&mut self.p.settings.weather_use_f, false, "°C");
            ui.radio_value(&mut self.p.settings.weather_use_f, true, "°F");
        });
        let (data, loading, err) = self.weather.lock().map(|g| (g.data.clone(), g.loading, g.error.clone())).unwrap_or_default();
        if let Some(e) = err {
            ui.label(RichText::new(e).color(warn()));
        }
        let Some(d) = data else {
            ui.horizontal(|ui| {
                if loading {
                    ui.spinner();
                }
                ui.label(RichText::new("Getting the forecast…").color(text_dim()));
            });
            return;
        };
        let cur = &d.current;
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(320.0, 200.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(16), card_bg());
            weather_icon(p, weather::icon(cur.code, cur.is_day), rect.left_top() + vec2(70.0, 90.0), 110.0);
            p.text(rect.left_top() + vec2(16.0, 20.0), Align2::LEFT_CENTER, trim(&d.place, 36), FontId::proportional(14.0), text_dim());
            p.text(rect.left_top() + vec2(150.0, 82.0), Align2::LEFT_CENTER, weather::fmt_temp(cur.temp, use_f), FontId::proportional(48.0), text());
            p.text(rect.left_top() + vec2(150.0, 124.0), Align2::LEFT_CENTER, weather::describe(cur.code), FontId::proportional(15.0), text());
            p.text(rect.left_top() + vec2(150.0, 146.0), Align2::LEFT_CENTER, format!("Feels like {}", weather::fmt_temp(cur.feels, use_f)), FontId::proportional(12.5), text_dim());
            if let Some(day) = d.days.first() {
                p.text(rect.left_top() + vec2(16.0, 180.0), Align2::LEFT_CENTER, format!("High {} · Low {} · Rain {:.0}%", weather::fmt_temp(day.max, use_f), weather::fmt_temp(day.min, use_f), day.rain), FontId::proportional(12.5), text_dim());
            }
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Right now");
                let wind = if use_f { format!("{:.0} mph", cur.wind * 0.621) } else { format!("{:.0} km/h", cur.wind) };
                egui::Grid::new("wx").num_columns(4).spacing([24.0, 6.0]).show(ui, |ui| {
                    let cell = |ui: &mut egui::Ui, k: &str, v: String| {
                        ui.label(RichText::new(k).color(text_dim()));
                        ui.label(v);
                    };
                    cell(ui, "Wind", format!("{wind} {}", weather::wind_dir_name(cur.wind_dir)));
                    cell(ui, "Humidity", format!("{:.0}%", cur.humidity));
                    ui.end_row();
                    cell(ui, "Dew point", weather::fmt_temp(cur.dew_point, use_f));
                    cell(ui, "UV index", format!("{:.1}", cur.uv));
                    ui.end_row();
                    cell(ui, "Pressure", format!("{:.0} hPa", cur.pressure));
                    cell(ui, "Visibility", if use_f { format!("{:.1} mi", cur.visibility_km * 0.621) } else { format!("{:.1} km", cur.visibility_km) });
                    ui.end_row();
                    cell(ui, "Cloud cover", format!("{:.0}%", cur.cloud));
                    cell(ui, "Rain chance", d.hours.first().map(|h| format!("{:.0}%", h.rain)).unwrap_or("—".into()));
                    ui.end_row();
                });
            });
        });
        ui.add_space(10.0);
        section_title(ui, "Next 24 hours");
        let now_key = Local::now().format("%Y-%m-%dT%H").to_string();
        let start = d.hours.iter().position(|h| h.time.starts_with(&now_key)).unwrap_or(0);
        egui::ScrollArea::horizontal().id_salt("hours").show_following(ui, |ui| {
            ui.horizontal(|ui| {
                for h in d.hours.iter().skip(start).take(24) {
                    let (rect, _) = ui.allocate_exact_size(vec2(66.0, 128.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, CornerRadius::same(12), card_bg());
                    let hour = h.time.get(11..13).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
                    let label = if self.p.settings.clock_24h { format!("{hour:02}:00") } else { format!("{} {}", if hour % 12 == 0 { 12 } else { hour % 12 }, if hour < 12 { "AM" } else { "PM" }) };
                    p.text(rect.center_top() + vec2(0.0, 14.0), Align2::CENTER_CENTER, label, FontId::proportional(11.5), text_dim());
                    weather_icon(p, weather::icon(h.code, h.is_day), rect.center_top() + vec2(0.0, 48.0), 40.0);
                    p.text(rect.center_top() + vec2(0.0, 84.0), Align2::CENTER_CENTER, weather::fmt_temp(h.temp, use_f), FontId::proportional(15.0), text());
                    p.text(rect.center_top() + vec2(0.0, 106.0), Align2::CENTER_CENTER, format!("{:.0}%", h.rain), FontId::proportional(11.0), readable(Color32::from_rgb(120, 180, 255)));
                }
            });
        });
        ui.add_space(10.0);
        section_title(ui, "This week");
        let lo = d.days.iter().map(|x| x.min).fold(f64::MAX, f64::min);
        let hi = d.days.iter().map(|x| x.max).fold(f64::MIN, f64::max);
        for day in d.days.iter().take(7) {
            let name = NaiveDate::parse_from_str(&day.date, "%Y-%m-%d").map(|dt| if dt == Local::now().date_naive() { "Today".to_string() } else { dt.format("%A").to_string() }).unwrap_or(day.date.clone());
            ui.horizontal(|ui| {
                left_label(ui, 100.0, name);
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                weather_icon(ui.painter(), weather::icon(day.code, true), r.center(), 26.0);
                left_label(ui, 46.0, RichText::new(format!("{:.0}%", day.rain)).color(readable_on(Color32::from_rgb(120, 180, 255), bg())));
                left_label(ui, 40.0, RichText::new(weather::fmt_temp(day.min, use_f)).color(text_dim()));
                let (r, _) = ui.allocate_exact_size(vec2((w - 520.0).max(120.0), 30.0), Sense::hover());
                let bar = Rect::from_center_size(r.center(), vec2(r.width(), 6.0));
                ui.painter().rect_filled(bar, CornerRadius::same(3), track_bg());
                let span = (hi - lo).max(1.0);
                let a = bar.left() + bar.width() * ((day.min - lo) / span) as f32;
                let b = bar.left() + bar.width() * ((day.max - lo) / span) as f32;
                ui.painter().rect_filled(Rect::from_min_max(pos2(a, bar.top()), pos2(b.max(a + 4.0), bar.bottom())), CornerRadius::same(3), Color32::from_rgb(255, 190, 110));
                left_label(ui, 40.0, weather::fmt_temp(day.max, use_f));
                ui.label(RichText::new(format!("UV {:.0} · wind {}", day.uv, weather::fmt_wind(day.wind, use_f))).size(11.5).color(text_faint()));
            });
        }
    }

    fn mon_sky(&mut self, ui: &mut egui::Ui) {
        let data: Option<Weather> = self.weather.lock().ok().and_then(|g| g.data.clone());
        let now = now_secs();
        let (phase, illum) = weather::moon_phase(now);
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(220.0, 200.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(16), card_bg());
            let c = rect.center() - vec2(0.0, 18.0);
            let r = 50.0;
            moon(p, c, r, phase as f32);
            p.text(rect.center_bottom() - vec2(0.0, 40.0), Align2::CENTER_CENTER, weather::moon_name(phase), FontId::proportional(15.0), text());
            p.text(rect.center_bottom() - vec2(0.0, 20.0), Align2::CENTER_CENTER, format!("{:.0}% lit", illum * 100.0), FontId::proportional(12.0), text_dim());
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, "Tonight's sky");
                ui.label(RichText::new("Seeing is how steady the air is (sharp stars and planets). Transparency is how clear it is (faint galaxies). Both run from 1 to 5.").size(12.0).color(text_dim()));
                if let Some(d) = &data {
                    if let Some((rise, set)) = weather::sun_times(d.lat, d.lon, now) {
                        info_row(ui, "Sunset", fmt_time(set, None, self.p.settings.clock_24h));
                        info_row(ui, "Next sunrise", fmt_time(if rise > now { rise } else { rise + 86400 }, None, self.p.settings.clock_24h));
                    }
                    let skies: Vec<(usize, weather::SkyHour)> = d.hours.iter().enumerate().filter(|(_, h)| !h.is_day).map(|(i, h)| (i, weather::sky(h))).collect();
                    let now_key = Local::now().format("%Y-%m-%dT%H").to_string();
                    let start = d.hours.iter().position(|h| h.time.starts_with(&now_key)).unwrap_or(0);
                    if let Some((_, best)) = skies.iter().filter(|(i, _)| *i >= start && *i < start + 24).max_by_key(|(_, s)| s.score) {
                        info_row(ui, "Best hour tonight", format!("{} · {}", best.time.get(11..16).unwrap_or(""), weather::rating_word(best.score)));
                    }
                } else {
                    ui.label(RichText::new("Waiting for the forecast…").color(text_faint()));
                }
            });
        });
        ui.add_space(10.0);
        let Some(d) = data else { return };
        let now_key = Local::now().format("%Y-%m-%dT%H").to_string();
        let start = d.hours.iter().position(|h| h.time.starts_with(&now_key)).unwrap_or(0);
        vpanel(ui, |ui| {
            fill_width(ui);
            section_title(ui, "Hour by hour (night hours)");
            egui::Grid::new("sky").num_columns(6).spacing([22.0, 6.0]).striped(true).show(ui, |ui| {
                for h in ["Time", "Cloud cover", "Seeing", "Transparency", "Overall", ""] {
                    ui.label(RichText::new(h).color(text_dim()));
                }
                ui.end_row();
                let mut shown = 0;
                for h in d.hours.iter().skip(start).take(48) {
                    if h.is_day {
                        continue;
                    }
                    let sk = weather::sky(h);
                    ui.label(format!("{} {}", h.time.get(5..10).unwrap_or(""), h.time.get(11..16).unwrap_or("")));
                    ui.label(format!("{:.0}% (low {:.0} · mid {:.0} · high {:.0})", h.cloud, h.cloud_low, h.cloud_mid, h.cloud_high));
                    dots(ui, sk.seeing, Color32::from_rgb(140, 200, 255));
                    dots(ui, sk.transparency, Color32::from_rgb(190, 160, 255));
                    dots(ui, sk.score, good());
                    ui.label(RichText::new(weather::rating_word(sk.score)).color(text_dim()));
                    ui.end_row();
                    shown += 1;
                    if shown >= 16 {
                        break;
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------ date & time

    fn mon_time(&mut self, ui: &mut egui::Ui, w: f32) {
        let now = Local::now();
        let h24 = self.p.settings.clock_24h;
        let secs = self.p.settings.clock_seconds;
        let fmt = match (h24, secs) {
            (true, true) => "%H:%M:%S",
            (true, false) => "%H:%M",
            (false, true) => "%-I:%M:%S %p",
            (false, false) => "%-I:%M %p",
        };
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(320.0, 150.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(16), card_bg());
            p.text(rect.left_top() + vec2(18.0, 62.0), Align2::LEFT_CENTER, now.format(fmt).to_string(), FontId::proportional(44.0), text());
            p.text(rect.left_top() + vec2(18.0, 108.0), Align2::LEFT_CENTER, now.format("%A, %B %-d, %Y").to_string(), FontId::proportional(14.0), text_dim());
            p.text(rect.left_top() + vec2(18.0, 130.0), Align2::LEFT_CENTER, format!("Week {} · day {} of the year", now.iso_week().week(), now.ordinal()), FontId::proportional(11.5), text_faint());
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                fill_width(ui);
                section_title(ui, &if crate::platform::os().has_bar() { format!("Clock here and in the {}", crate::platform::os().bar()) } else { "Clock".to_string() });
                let s = &mut self.p.settings;
                let mut ch = false;
                ui.horizontal(|ui| {
                    ch |= ui.checkbox(&mut s.clock_24h, "24-hour").changed();
                    ch |= ui.checkbox(&mut s.clock_seconds, "Seconds").changed();
                    ch |= ui.checkbox(&mut s.clock_show_date, "Date").changed();
                });
                if let Some((when, hours)) = monitor::upcoming_dst_change(now_secs()) {
                    ui.label(RichText::new(format!("Clocks go {} {} hour on {}.", if hours > 0.0 { "forward" } else { "back" }, hours.abs(), Local.timestamp_opt(when, 0).single().map(|d| d.format("%A, %B %-d").to_string()).unwrap_or_default())).color(warn()));
                } else {
                    ui.label(RichText::new("No daylight saving change in the next 7 days.").color(text_faint()));
                }
                if ch {
                    self.dirty = true;
                }
            });
        });
        ui.add_space(10.0);
        // rolling calendar
        let days = self.p.settings.calendar_days.clamp(7, 14) as i64;
        ui.horizontal(|ui| {
            section_title(ui, "Coming up");
            ui.add_space(10.0);
            if ui.selectable_label(days == 7, "7 days").clicked() {
                self.p.settings.calendar_days = 7;
                self.dirty = true;
            }
            if ui.selectable_label(days == 14, "14 days").clicked() {
                self.p.settings.calendar_days = 14;
                self.dirty = true;
            }
        });
        let today = now.date_naive();
        let per_row = 7usize;
        let gap = 8.0;
        let cw = (w - gap * 6.0) / 7.0;
        let mut del: Option<u64> = None;
        for row in 0..(days as usize / per_row) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for k in 0..per_row {
                    let date = today + CDur::days((row * per_row + k) as i64);
                    let key = date.format("%Y-%m-%d").to_string();
                    let mut evs: Vec<&CalEvent> = self.p.settings.events.iter().filter(|e| e.date == key).collect();
                    evs.sort_by(|a, b| a.time.cmp(&b.time));
                    let is_today = date == today;
                    egui::Frame::new()
                        .fill(if is_today { with_alpha(accent(), 50) } else { card_bg() })
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(cw - 16.0);
                            ui.set_min_height(96.0);
                            ui.label(RichText::new(date.format("%a %-d").to_string()).strong().color(if is_today { text() } else { text_dim() }));
                            for e in evs {
                                ui.horizontal(|ui| {
                                    let txt = if e.time.is_empty() { trim(&e.title, 18) } else { format!("{} {}", e.time, trim(&e.title, 14)) };
                                    ui.label(RichText::new(txt).size(11.5));
                                    if icon_button(ui, "✕", &format!("Delete {}", e.title)).clicked() {
                                        del = Some(e.id);
                                    }
                                });
                            }
                        });
                }
            });
            ui.add_space(gap);
        }
        if let Some(id) = del {
            self.p.settings.events.retain(|e| e.id != id);
            self.dirty = true;
        }
        ui.horizontal(|ui| {
            ui.label("New event");
            ui.add(field(&mut self.new_event.0, "YYYY-MM-DD").desired_width(96.0));
            ui.add(field(&mut self.new_event.1, "HH:MM").desired_width(60.0));
            ui.add(field(&mut self.new_event.2, "What's happening").desired_width(220.0));
            if ui.button("Add").clicked() {
                let ok_date = NaiveDate::parse_from_str(self.new_event.0.trim(), "%Y-%m-%d").is_ok();
                let tm = self.new_event.1.trim().to_string();
                let ok_time = tm.is_empty() || chrono::NaiveTime::parse_from_str(&tm, "%H:%M").is_ok();
                if !ok_date || !ok_time || self.new_event.2.trim().is_empty() {
                    self.toast("Give the event a date (YYYY-MM-DD), an optional time (HH:MM) and a title.");
                } else {
                    let id = self.p.new_id();
                    self.p.settings.events.push(CalEvent { id, date: self.new_event.0.trim().into(), time: tm, title: self.new_event.2.trim().into() });
                    self.new_event.2.clear();
                    self.new_event.1.clear();
                    self.dirty = true;
                }
            }
        });
        ui.add_space(12.0);
        section_title(ui, "World clocks");
        let mut remove: Option<usize> = None;
        let mut moved: Option<(usize, bool)> = None;
        let n = self.p.settings.world_clocks.len();
        for i in 0..n {
            let wc = &mut self.p.settings.world_clocks[i];
            let tz: Option<chrono_tz::Tz> = wc.tz.parse().ok();
            let local = tz.map(|z| now.with_timezone(&z));
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    if ui.add(field(&mut wc.name, "").named("Clock name").desired_width(150.0)).changed() {
                        self.dirty = true;
                    }
                    if let Some(l) = local {
                        ui.label(RichText::new(l.format(if h24 { "%H:%M" } else { "%-I:%M %p" }).to_string()).size(22.0).strong());
                        let diff = (l.offset().fix().local_minus_utc() - now.offset().local_minus_utc()) as f64 / 3600.0;
                        let day = if l.date_naive() > now.date_naive() {
                            " · tomorrow"
                        } else if l.date_naive() < now.date_naive() {
                            " · yesterday"
                        } else {
                            ""
                        };
                        ui.label(RichText::new(format!("{}{} · {}", if diff == 0.0 { "same time".to_string() } else { format!("{diff:+} h") }, day, wc.tz)).color(text_dim()));
                        let _ = l.hour();
                    } else {
                        ui.label(RichText::new(format!("Unknown time zone {}", wc.tz)).color(warn()));
                    }
                    if wc.lat != 0.0 || wc.lon != 0.0 {
                        if let Some((rise, set)) = weather::sun_times(wc.lat, wc.lon, now_secs()) {
                            ui.label(RichText::new(format!("☀ {} – {}", fmt_time(rise, tz, h24), fmt_time(set, tz, h24))).color(text_dim()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if named(ui.button("✕").on_hover_text("Remove"), egui::WidgetType::Button, format!("Remove {}", wc.name)).clicked() {
                            remove = Some(i);
                        }
                        if i + 1 < n && named(ui.button("↓").on_hover_text("Move down"), egui::WidgetType::Button, format!("Move {} down", wc.name)).clicked() {
                            moved = Some((i, false));
                        }
                        if i > 0 && named(ui.button("↑").on_hover_text("Move up"), egui::WidgetType::Button, format!("Move {} up", wc.name)).clicked() {
                            moved = Some((i, true));
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            self.p.settings.world_clocks.remove(i);
            self.dirty = true;
        }
        if let Some((i, up)) = moved {
            let j = if up { i - 1 } else { i + 1 };
            self.p.settings.world_clocks.swap(i, j);
            self.dirty = true;
        }
        self.place_search(ui, true);
    }

    // ------------------------------------------------------------ rules

    fn mon_rules(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        ui.label(RichText::new("NeatCraft checks these every second and sends a notification when one is met. Sustain is how long it must hold; cooldown is the shortest gap between two alerts.").color(text_dim()));
        ui.add_space(6.0);
        let input = self.monitor.rules_in.lock().map(|g| g.clone()).unwrap_or_default();
        let use_f = self.p.settings.weather_use_f;
        let now = now_secs();
        let mut del: Option<u64> = None;
        let mut changed = false;
        for r in self.p.settings.rules.iter_mut() {
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    let on = ui.checkbox(&mut r.enabled, "");
                    name_field(&on, &format!("Rule on: {}", r.metric.label()));
                    changed |= on.changed();
                    egui::ComboBox::from_id_salt(("metric", r.id)).width(250.0).selected_text(r.metric.label()).show_ui(ui, |ui| {
                        for m in Metric::ALL {
                            changed |= ui.selectable_value(&mut r.metric, m, m.label()).changed();
                        }
                    }).response.called("What to watch");
                    if r.metric == Metric::DailyWeatherReport {
                        ui.label("at");
                        changed |= ui.add(egui::DragValue::new(&mut r.value).range(0.0..=23.0).speed(0.1).custom_formatter(|v, _| format!("{:02}:00", v as u32))).called("Hour of the report").changed();
                    } else if !r.metric.is_event() {
                        egui::ComboBox::from_id_salt(("cmp", r.id)).width(80.0).selected_text(if r.cmp == Cmp::Above { "above" } else { "below" }).show_ui(ui, |ui| {
                            changed |= ui.selectable_value(&mut r.cmp, Cmp::Above, "above").changed();
                            changed |= ui.selectable_value(&mut r.cmp, Cmp::Below, "below").changed();
                        }).response.called("Above or below");
                        changed |= ui.add(egui::DragValue::new(&mut r.value).speed(0.5)).called("Alert level").changed();
                    }
                    if let Some(v) = monitor::metric_value(r.metric, s, &input) {
                        if !r.metric.is_event() && r.metric != Metric::DailyWeatherReport {
                            ui.label(RichText::new(format!("now {}", monitor::fmt_value(r.metric, v, use_f))).color(text_faint()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Delete").clicked() {
                            del = Some(r.id);
                        }
                        if r.snooze_until > now {
                            if ui.button("Unsnooze").clicked() {
                                r.snooze_until = 0;
                                changed = true;
                            }
                            ui.label(RichText::new(format!("snoozed until {}", Local.timestamp_opt(r.snooze_until, 0).single().map(|d| d.format("%a %H:%M").to_string()).unwrap_or_default())).color(warn()));
                        } else {
                            ui.menu_button("Snooze", |ui| {
                                let tomorrow = Local::now().date_naive().succ_opt().and_then(|d| d.and_hms_opt(0, 0, 0)).and_then(|d| Local.from_local_datetime(&d).single()).map(|d| d.timestamp()).unwrap_or(now + 86400);
                                for (label, until) in [("For 1 hour", now + 3600), ("Until tomorrow", tomorrow), ("For 1 day", now + 86400), ("For 3 days", now + 3 * 86400), ("For 1 week", now + 7 * 86400)] {
                                    if ui.button(label).clicked() {
                                        r.snooze_until = until;
                                        changed = true;
                                        ui.close_menu();
                                    }
                                }
                                if ui.button("Forever (turn off)").clicked() {
                                    r.enabled = false;
                                    changed = true;
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    ui.label(RichText::new("Sustain").color(text_dim()));
                    changed |= ui.add(egui::DragValue::new(&mut r.sustain_secs).range(0..=86400).suffix(" s")).called("Sustain in seconds").changed();
                    ui.label(RichText::new("Cooldown").color(text_dim()));
                    let mut mins = r.cooldown_secs / 60;
                    if ui.add(egui::DragValue::new(&mut mins).range(1..=10080).suffix(" min")).called("Cooldown in minutes").changed() {
                        r.cooldown_secs = mins * 60;
                        changed = true;
                    }
                    if r.last_fired > 0 {
                        ui.label(RichText::new(format!("last alert {}", crate::ui_home::ago(r.last_fired))).size(11.5).color(text_faint()));
                    }
                });
            });
            ui.add_space(4.0);
        }
        if let Some(id) = del {
            self.p.settings.rules.retain(|r| r.id != id);
            changed = true;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let i = self.new_rule_metric.min(Metric::ALL.len() - 1);
            egui::ComboBox::from_id_salt("newrule").width(260.0).selected_text(Metric::ALL[i].label()).show_ui(ui, |ui| {
                for (k, m) in Metric::ALL.iter().enumerate() {
                    ui.selectable_value(&mut self.new_rule_metric, k, m.label());
                }
            }).response.called("New rule");
            if ui.button("Add Rule").clicked() {
                let m = Metric::ALL[i];
                let (cmp, value) = match m {
                    Metric::DiskFreePercent | Metric::BatteryPercent | Metric::BatteryHealthPercent => (Cmp::Below, 20.0),
                    Metric::DiskFreeGb => (Cmp::Below, 50.0),
                    Metric::CpuTempC | Metric::AnySensorC => (Cmp::Above, 90.0),
                    Metric::WeatherTempC => (Cmp::Below, 0.0),
                    Metric::RainChance => (Cmp::Above, 60.0),
                    Metric::DailyWeatherReport => (Cmp::Above, 7.0),
                    Metric::MemoryPressure => (Cmp::Above, 1.0),
                    _ => (Cmp::Above, 80.0),
                };
                let id = self.p.new_id();
                self.p.settings.rules.push(Rule { id, enabled: true, metric: m, cmp, value, sustain_secs: if m.is_event() { 0 } else { 30 }, cooldown_secs: 3600, last_fired: 0, snooze_until: 0 });
                changed = true;
            }
            if ui.button("Restore Defaults").clicked() {
                self.p.settings.rules = crate::state::default_rules();
                changed = true;
            }
        });
        if changed {
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------ menu bar

    fn mon_bar(&mut self, ui: &mut egui::Ui, s: &Snapshot, w: f32) {
        let wb = self.weather_brief();
        let wref = wb.as_ref().map(|(t, d)| (*t, d.as_str()));
        let mut changed = false;
        // preview (renders the exact live menu bar graph strip when Live graphs mode is active!)
        {
            let set = &self.p.settings;
            let items: Vec<_> = set.bar_entries.iter().filter(|e| e.enabled).collect();
            let tex_info = if set.bar_mode == BarMode::Graph {
                let (rgba, iw, ih) = crate::tray::render_graph_strip_rgba(&items, s, false);
                let ci = egui::ColorImage::from_rgba_unmultiplied([iw as usize, ih as usize], &rgba);
                let tex = ui.ctx().load_texture("tray_bar_preview", ci, egui::TextureOptions::NEAREST);
                let id = tex.id();
                self.tray_preview_tex = Some(tex);
                Some((id, iw as f32, ih as f32))
            } else {
                None
            };
            let (rect, _) = ui.allocate_exact_size(vec2(w, 50.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(16, 18, 24));
            p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
            if let Some((tid, iw, ih)) = tex_info {
                let max_w = (rect.width() - 150.0).max(120.0);
                let scale = (30.0 / ih.max(1.0)).min(max_w / iw.max(1.0));
                let dw = iw * scale;
                let dh = ih * scale;
                let dest = Rect::from_min_size(pos2(rect.right() - dw - 14.0, rect.center().y - dh * 0.5), vec2(dw, dh));
                p.image(tid, dest, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                let mut x = rect.right() - 14.0;
                let texts: Vec<(String, Color32)> = if set.bar_combined {
                    vec![(items.iter().map(|e| crate::tray::value(e.item, s, set, wref)).collect::<Vec<_>>().join("  "), Color32::from_rgb(235, 240, 250))]
                } else {
                    items
                        .iter()
                        .map(|e| {
                            let v = crate::tray::value(e.item, s, set, wref);
                            let t = match set.bar_mode {
                                BarMode::LabelAndValue | BarMode::Stacked => format!("{} {}", crate::tray::label(e.item), v),
                                _ => v,
                            };
                            (t, rgb(e.color))
                        })
                        .collect()
                };
                for (t, c) in texts.iter().rev() {
                    let g = p.layout_no_wrap(t.clone(), FontId::monospace(12.5), *c);
                    x -= g.size().x;
                    p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, *c);
                    x -= 18.0;
                }
            }
            p.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, format!("Live {} Preview", crate::platform::os().bar_title()), FontId::proportional(11.0), Color32::from_rgb(155, 162, 178));
        }
        ui.add_space(10.0);
        let set = &mut self.p.settings;
        vpanel(ui, |ui| {
            fill_width(ui);
            changed |= ui.checkbox(&mut set.menu_bar_enabled, format!("Show NeatCraft in the {}", crate::platform::os().bar())).changed();
            changed |= ui.checkbox(&mut set.bar_combined, format!("Combined: one {} item showing everything", crate::platform::os().bar())).changed();
            ui.horizontal(|ui| {
                ui.label("Style");
                changed |= ui.radio_value(&mut set.bar_mode, BarMode::ValueOnly, "Value only").changed();
                changed |= ui.radio_value(&mut set.bar_mode, BarMode::LabelAndValue, "Label and value").changed();
                changed |= ui.radio_value(&mut set.bar_mode, BarMode::Stacked, "Stacked label over value").changed();
                changed |= ui.radio_value(&mut set.bar_mode, BarMode::Graph, "Live graphs").changed();
            });
            ui.label(RichText::new(format!("Live graphs render compact vertical labels, stacked CPU/Memory/Disk bars, and a mirrored upload/download network wave directly in the {}.", crate::platform::os().bar())).size(12.0).color(text_faint()));
        });
        ui.add_space(8.0);
        let n = set.bar_entries.len();
        let mut mv: Option<(usize, usize)> = None;
        for i in 0..n {
            let preview = {
                let e = &set.bar_entries[i];
                crate::tray::value(e.item, s, set, wref)
            };
            let e = &mut set.bar_entries[i];
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    let on = ui.checkbox(&mut e.enabled, "");
                    name_field(&on, &format!("Show {}", e.item.label()));
                    changed |= on.changed();
                    left_label(ui, 110.0, RichText::new(e.item.label()).strong());
                    changed |= ui.color_edit_button_srgb(&mut e.color).called(&format!("{} color", e.item.label())).changed();
                    ui.label(RichText::new(preview).monospace().color(readable(rgb(e.color))));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if i + 1 < n && named(ui.button("↓").on_hover_text("Move down"), egui::WidgetType::Button, format!("Move {} down", e.item.label())).clicked() {
                            mv = Some((i, i + 1));
                        }
                        if i > 0 && named(ui.button("↑").on_hover_text("Move up"), egui::WidgetType::Button, format!("Move {} up", e.item.label())).clicked() {
                            mv = Some((i, i - 1));
                        }
                    });
                });
            });
            ui.add_space(3.0);
        }
        if let Some((a, b)) = mv {
            set.bar_entries.swap(a, b);
            changed = true;
        }
        if changed {
            self.dirty = true;
            self.last_tray = std::time::Instant::now() - std::time::Duration::from_secs(5);
        }
    }
}
