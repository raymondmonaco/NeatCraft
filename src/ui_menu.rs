//! Interactive Top-Menu Telemetry Popover (inspired by dense menu bar telemetry panels,
//! rendered with NeatCraft's unique dot-matrix spline, capsule-core and mirrored wave graphs).

use crate::app::{App, MonTab, Page};
use crate::fsutil::{human_bytes, human_duration, human_rate};
use crate::theme::*;
use crate::tools::ToolId;
use crate::ui_home::trim;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TopMenuTab {
    Overview,
    Cpu,
    Memory,
    Disks,
    Network,
    Sensors,
}

impl TopMenuTab {
    pub const ALL: [TopMenuTab; 6] = [
        TopMenuTab::Overview,
        TopMenuTab::Cpu,
        TopMenuTab::Memory,
        TopMenuTab::Disks,
        TopMenuTab::Network,
        TopMenuTab::Sensors,
    ];
    pub fn label(self) -> &'static str {
        match self {
            TopMenuTab::Overview => "Overview",
            TopMenuTab::Cpu => "CPU",
            TopMenuTab::Memory => "Memory",
            TopMenuTab::Disks => "Disks",
            TopMenuTab::Network => "Network",
            TopMenuTab::Sensors => "Sensors",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "cpu" => TopMenuTab::Cpu,
            "mem" | "memory" | "ram" => TopMenuTab::Memory,
            "disk" | "disks" | "ssd" => TopMenuTab::Disks,
            "net" | "network" => TopMenuTab::Network,
            "sensor" | "sensors" | "temp" => TopMenuTab::Sensors,
            _ => TopMenuTab::Overview,
        }
    }
}

// NeatCraft's signature telemetry color roles (distinct from generic sky/red).
const COL_USER: Color32 = Color32::from_rgb(18, 194, 185);   // electric cyan-teal
const COL_SYS: Color32 = Color32::from_rgb(245, 166, 35);    // warm NeatCraft gold
const COL_CORAL: Color32 = Color32::from_rgb(240, 90, 40);   // vibrant coral
const COL_COBALT: Color32 = Color32::from_rgb(36, 119, 255); // signature cobalt
const COL_VIOLET: Color32 = Color32::from_rgb(132, 112, 250);

fn vals(h: &std::collections::VecDeque<f32>) -> Vec<f32> {
    h.iter().copied().collect()
}

fn menu_section(ui: &mut egui::Ui, title: &str) {
    let p = pal();
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(11.0).strong().color(p.accent));
    });
    ui.add_space(3.0);
}

fn divider(ui: &mut egui::Ui) {
    let p = pal();
    ui.add_space(5.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], Stroke::new(1.0_f32, p.grid));
    ui.add_space(5.0);
}

fn kv_row(ui: &mut egui::Ui, k: &str, v: &str, v_col: Option<Color32>) {
    let p = pal();
    ui.horizontal(|ui| {
        ui.label(RichText::new(k).size(12.0).color(p.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(v).size(12.0).strong().color(v_col.unwrap_or(p.text)));
        });
    });
}

fn dot_kv_row(ui: &mut egui::Ui, dot_col: Color32, k: &str, v: &str) {
    let p = pal();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
        ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(8.0, 8.0)), CornerRadius::same(2), dot_col);
        ui.label(RichText::new(k).size(12.0).color(p.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(v).size(12.0).strong().color(p.text));
        });
    });
}

fn cpu_combo_graph(ui: &mut egui::Ui, w: f32, h: f32, u_hist: &[f32], s_hist: &[f32], cores: &[f32], p_cores: usize) {
    let core_w = (w * 0.30).clamp(64.0, 96.0);
    let wave_w = (w - core_w - 6.0).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (wr, _) = ui.allocate_exact_size(vec2(wave_w, h), Sense::hover());
        let fallback_u = [5.0f32, 7.0, 6.0, 9.0, 8.0, 10.0, 7.0, 8.0];
        let fallback_s = [2.0f32, 3.0, 2.5, 4.0, 3.0, 3.5, 2.5, 3.0];
        let uh = if u_hist.len() >= 2 { u_hist } else { &fallback_u };
        let sh = if s_hist.len() >= 2 { s_hist } else { &fallback_s };
        stacked_spline_graph(ui.painter(), wr, uh, sh, 100.0, COL_USER, COL_SYS);

        let (cr, _) = ui.allocate_exact_size(vec2(core_w, h), Sense::hover());
        core_spectrum_bars(ui.painter(), cr, cores, p_cores);
    });
}

fn load_waveform(ui: &mut egui::Ui, w: f32, h: f32, l1: &[f32], l5: &[f32], l15: &[f32], current: [f64; 3]) {
    let p = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    dot_matrix_well(ui.painter(), rect);
    let inner = rect.shrink2(vec2(4.0, 4.0));
    let fb1 = [current[0] as f32; 6];
    let fb5 = [current[1] as f32; 6];
    let fb15 = [current[2] as f32; 6];
    let s1 = if l1.len() >= 2 { l1 } else { &fb1 };
    let s5 = if l5.len() >= 2 { l5 } else { &fb5 };
    let s15 = if l15.len() >= 2 { l15 } else { &fb15 };
    let peak = s1.iter().chain(s5.iter()).chain(s15.iter()).copied().fold(1.0_f32, f32::max);
    let max_y = (peak * 1.3).max(4.0);
    neatcraft_spline(ui.painter(), inner, s1, max_y, COL_COBALT, true, true);
    neatcraft_spline(ui.painter(), inner, s5, max_y, COL_SYS, false, false);
    neatcraft_spline(ui.painter(), inner, s15, max_y, COL_VIOLET, false, false);
    // Peak badge anchored at bottom center
    let peak_txt = format!("Peak Load: {:.2}", peak);
    let g = ui.painter().layout_no_wrap(peak_txt, FontId::proportional(11.0), p.text_dim);
    let bg_r = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 12.0), vec2(g.size().x + 14.0, 16.0));
    ui.painter().rect_filled(bg_r, CornerRadius::same(8), with_alpha(p.card, 225));
    ui.painter().rect_stroke(bg_r, CornerRadius::same(8), Stroke::new(1.0_f32, p.card_border), StrokeKind::Inside);
    ui.painter().galley(bg_r.center() - g.size() / 2.0, g, p.text_dim);
}

pub struct TrayDropdown {
    pub tab: TopMenuTab,
    /// Logical screen position (anchor_x centered on clicked icon, anchor_y directly below menu bar)
    pub anchor: egui::Pos2,
    /// Visible screen bounds [left, top, right, bottom] in logical points (if known)
    pub screen_bounds: Option<[f32; 4]>,
    pub opened_at: std::time::Instant,
    pub seen_focus: bool,
    pub lost_focus_at: Option<std::time::Instant>,
    pub native_configured: bool,
}

const TRAY_DROPDOWN_TITLE: &str = "NeatCraft Telemetry";

/// Computes clamped logical (pos_x, pos_y, win_w, win_h, caret_x) so the floating menu-bar dropdown
/// stays centered beneath the clicked graph without ever clipping past screen edges or the Dock.
pub fn compute_dropdown_rect(
    tab: TopMenuTab,
    anchor: egui::Pos2,
    screen_bounds: Option<[f32; 4]>,
) -> (egui::Pos2, f32, f32, f32) {
    let (pop_w, desired_h) = App::dropdown_size(tab);
    let win_w = pop_w + 26.0;
    let (pos_x, pos_y, win_h) = if let Some([left, top, right, bottom]) = screen_bounds {
        let avail_h = (bottom - anchor.y - 10.0).max(340.0);
        let win_h = desired_h.min(avail_h);
        let max_x = (right - win_w - 8.0).max(left + 8.0);
        let pos_x = (anchor.x - win_w * 0.5).clamp(left + 8.0, max_x);
        let max_y = (bottom - win_h - 8.0).max(top + 2.0);
        let pos_y = anchor.y.clamp(top + 2.0, max_y);
        (pos_x, pos_y, win_h)
    } else {
        ((anchor.x - win_w * 0.5).max(8.0), anchor.y.max(26.0), desired_h)
    };
    let caret_x = (anchor.x - pos_x).clamp(24.0, (win_w - 24.0).max(24.0));
    (pos2(pos_x, pos_y), win_w, win_h, caret_x)
}

#[cfg(target_os = "macos")]
fn configure_macos_dropdown_window() -> bool {
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSRunningApplication,
        NSWindowCollectionBehavior,
    };
    use objc2_foundation::MainThreadMarker;

    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(mtm);
    let windows = app.windows();
    for i in 0..windows.count() {
        let win = windows.objectAtIndex(i);
        if win.title().to_string() == TRAY_DROPDOWN_TITLE {
            // NSPopUpMenuWindowLevel (101) floats cleanly beneath the menu bar and above all windows.
            win.setLevel(101);
            win.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Transient,
            );
            win.setHasShadow(true);
            // Activate only the key/dropdown window (no ActivateAllWindows) so we don't yank
            // the main NeatCraft window over the user's current app!
            #[allow(deprecated)]
            {
                let cur = NSRunningApplication::currentApplication();
                let _ = cur.activateWithOptions(
                    NSApplicationActivationOptions::ActivateIgnoringOtherApps,
                );
            }
            win.makeKeyAndOrderFront(None);
            win.orderFrontRegardless();
            return true;
        }
    }
    false
}

#[cfg(not(target_os = "macos"))]
fn configure_macos_dropdown_window() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn activate_macos_main_app() {
    use objc2_app_kit::NSApplication;
    use objc2_foundation::MainThreadMarker;
    if let Some(mtm) = MainThreadMarker::new() {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn activate_macos_main_app() {}

enum DropdownEvent {
    None,
    Switch(TopMenuTab),
    Close,
    CloseAndFocusMain,
}

impl App {
    pub fn dropdown_size(tab: TopMenuTab) -> (f32, f32) {
        if matches!(tab, TopMenuTab::Overview | TopMenuTab::Cpu) {
            (654.0, 624.0)
        } else {
            (418.0, 500.0)
        }
    }

    fn render_dropdown_contents(
        &mut self,
        ui: &mut egui::Ui,
        active_tab: TopMenuTab,
        pop_w: f32,
        scroll_max_h: f32,
    ) -> DropdownEvent {
        let p = pal();
        let mut next_tab = active_tab;
        let mut close_now = false;
        ui.horizontal(|ui| {
            for tab in TopMenuTab::ALL {
                let sel = tab == active_tab;
                let g = ui.painter().layout_no_wrap(tab.label().to_string(), FontId::proportional(11.5), if sel { Color32::WHITE } else { p.text_dim });
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 24.0), Sense::click());
                let resp = named_on(resp, egui::WidgetType::SelectableLabel, tab.label(), sel);
                let fill = if sel { p.accent_fill } else if resp.hovered() { p.subtle_hover } else { p.well };
                ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                ui.painter().galley(r.center() - g.size() / 2.0, g, if sel { Color32::WHITE } else { p.text_dim });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    next_tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (cr, cresp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                let cresp = named(cresp, egui::WidgetType::Button, "Close").on_hover_cursor(egui::CursorIcon::PointingHand);
                if cresp.hovered() {
                    ui.painter().rect_filled(cr, CornerRadius::same(4), p.subtle_hover);
                }
                ui.painter().text(cr.center(), Align2::CENTER_CENTER, "✕", FontId::proportional(11.0), p.text_dim);
                if cresp.clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            return DropdownEvent::Close;
        }
        if next_tab != active_tab {
            return DropdownEvent::Switch(next_tab);
        }
        divider(ui);

        let s = self.snap.clone();
        let use_f = self.p.settings.weather_use_f;
        let mut open_page: Option<(Page, Option<MonTab>)> = None;
        let mut do_free_ram = false;
        let mut do_smart_care = false;

        egui::ScrollArea::vertical()
            .id_salt(("top_menu_scroll", active_tab as u8))
            .max_height(scroll_max_h)
            .auto_shrink([false, true])
            .show_following(ui, |ui| {
                match active_tab {
                    TopMenuTab::Overview | TopMenuTab::Cpu => {
                        let col_w = (pop_w - 18.0) * 0.5;
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                menu_section(ui, "CPU");
                                cpu_combo_graph(ui, col_w, 64.0, &vals(&s.cpu_user_hist), &vals(&s.cpu_sys_hist), &s.cores, s.p_cores);
                                ui.add_space(4.0);
                                kv_row(ui, "CPU", &format!("{:.0}%", s.cpu), None);
                                kv_row(ui, "Load Average", &format!("{:.2}", s.load[0]), None);
                                kv_row(ui, "Uptime", &human_duration(s.uptime), None);

                                divider(ui);
                                menu_section(ui, "MEMORY");
                                let press_frac = match s.pressure_level { 4 => 0.85, 2 => 0.45, _ => 0.12 };
                                let press_col = match s.pressure_level { 4 => p.bad, 2 => p.warn, _ => COL_USER };
                                ui.horizontal(|ui| {
                                    left_label(ui, 68.0, RichText::new("Pressure").size(12.0).color(p.text_dim));
                                    left_label(ui, 42.0, RichText::new(format!("{:.0}%", press_frac * 100.0)).size(12.0).strong().color(p.text));
                                    let (mr, _) = ui.allocate_exact_size(vec2((col_w - 126.0).max(60.0), 10.0), Sense::hover());
                                    segmented_meter(ui.painter(), mr, &[(press_frac, press_col)]);
                                });
                                let tot = s.mem_total.max(1) as f32;
                                ui.horizontal(|ui| {
                                    left_label(ui, 68.0, RichText::new("Memory").size(12.0).color(p.text_dim));
                                    left_label(ui, 42.0, RichText::new(format!("{:.0}%", s.mem_pct())).size(12.0).strong().color(p.text));
                                    let (mr, _) = ui.allocate_exact_size(vec2((col_w - 126.0).max(60.0), 10.0), Sense::hover());
                                    segmented_meter(ui.painter(), mr, &[
                                        (s.mem_app as f32 / tot, COL_COBALT),
                                        (s.mem_wired as f32 / tot, COL_SYS),
                                        (s.mem_compressed as f32 / tot, COL_CORAL),
                                    ]);
                                });

                                divider(ui);
                                menu_section(ui, "DISKS");
                                for d in s.disks.iter().take(3) {
                                    let used = 1.0 - (d.free as f32 / d.total.max(1) as f32);
                                    ui.horizontal(|ui| {
                                        left_label(ui, 108.0, RichText::new(trim(&d.name, 15)).size(12.0).color(p.text));
                                        left_label(ui, 78.0, RichText::new(format!("{} free", human_bytes(d.free))).size(11.5).color(p.text_dim));
                                        let (dr, _) = ui.allocate_exact_size(vec2((col_w - 202.0).max(48.0), 10.0), Sense::hover());
                                        segmented_meter(ui.painter(), dr, &[(used, if used > 0.9 { p.bad } else { COL_USER })]);
                                    });
                                }

                                divider(ui);
                                menu_section(ui, "NETWORK");
                                let (nr, _) = ui.allocate_exact_size(vec2(col_w, 72.0), Sense::hover());
                                let up_h = vals(&s.up_hist);
                                let dn_h = vals(&s.down_hist);
                                mirror_wave_graph(ui.painter(), nr, &up_h, &dn_h, COL_CORAL, COL_USER);
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let (r1, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                                    ui.painter().rect_filled(Rect::from_center_size(r1.center(), vec2(7.0, 7.0)), CornerRadius::same(2), COL_CORAL);
                                    ui.label(RichText::new(format!("Peak ↑ {}", human_rate(s.net_peak_up))).size(11.0).color(p.text_dim));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(format!("Peak ↓ {}", human_rate(s.net_peak_down))).size(11.0).color(p.text_dim));
                                        let (r2, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                                        ui.painter().rect_filled(Rect::from_center_size(r2.center(), vec2(7.0, 7.0)), CornerRadius::same(2), COL_USER);
                                    });
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("↑ {}", human_rate(s.net_up))).size(11.5).strong().color(COL_CORAL));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(format!("↓ {}", human_rate(s.net_down))).size(11.5).strong().color(COL_USER));
                                    });
                                });

                                divider(ui);
                                menu_section(ui, "SENSORS");
                                if let Some((name, temp)) = s.hottest() {
                                    kv_row(ui, &trim(&name, 22), &crate::tray::temp_text(temp, use_f), None);
                                } else {
                                    ui.label(RichText::new("No hardware temperature sensors available").size(11.5).color(p.text_faint));
                                }
                            });

                            let (sep, _) = ui.allocate_exact_size(vec2(1.0, 420.0), Sense::hover());
                            ui.painter().line_segment([pos2(sep.center().x, sep.top()), pos2(sep.center().x, sep.bottom())], Stroke::new(1.0_f32, p.grid));

                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                menu_section(ui, "CPU BREAKDOWN");
                                let idle = (100.0 - s.cpu).max(0.0);
                                dot_kv_row(ui, COL_USER, "User", &format!("{:.0}%", s.cpu_user));
                                dot_kv_row(ui, COL_SYS, "System", &format!("{:.0}%", s.cpu_system));
                                dot_kv_row(ui, p.text_faint, "Idle", &format!("{:.0}%", idle));

                                divider(ui);
                                menu_section(ui, "PROCESSES");
                                if s.top_cpu.is_empty() {
                                    ui.label(RichText::new("Sampling active processes…").size(11.5).color(p.text_faint));
                                }
                                for (idx, pr) in s.top_cpu.iter().take(5).enumerate() {
                                    let c = match idx {
                                        0 => COL_COBALT,
                                        1 => COL_USER,
                                        2 => COL_SYS,
                                        3 => COL_VIOLET,
                                        _ => p.text_faint,
                                    };
                                    dot_kv_row(ui, c, &trim(&pr.name, 22), &format!("{:.1}%", pr.cpu));
                                }

                                divider(ui);
                                let chip = if s.cpu_name.is_empty() { "HARDWARE".to_string() } else { trim(&s.cpu_name, 26).to_uppercase() };
                                menu_section(ui, &chip);
                                ui.horizontal(|ui| {
                                    left_label(ui, 82.0, RichText::new("Memory").size(12.0).color(p.text_dim));
                                    let (mr, _) = ui.allocate_exact_size(vec2((col_w - 94.0).max(70.0), 10.0), Sense::hover());
                                    segmented_meter(ui.painter(), mr, &[(s.mem_pct() / 100.0, COL_USER)]);
                                });
                                ui.horizontal(|ui| {
                                    left_label(ui, 82.0, RichText::new("Processor").size(12.0).color(p.text_dim));
                                    let (pr, _) = ui.allocate_exact_size(vec2((col_w - 94.0).max(70.0), 10.0), Sense::hover());
                                    segmented_meter(ui.painter(), pr, &[(s.cpu_user / 100.0, COL_USER), (s.cpu_system / 100.0, COL_SYS)]);
                                });

                                divider(ui);
                                menu_section(ui, "LOAD AVERAGE");
                                load_waveform(ui, col_w, 72.0, &vals(&s.load1_hist), &vals(&s.load5_hist), &vals(&s.load15_hist), s.load);
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    for (col, val, lbl) in [
                                        (COL_COBALT, s.load[0], "1m"),
                                        (COL_SYS, s.load[1], "5m"),
                                        (COL_VIOLET, s.load[2], "15m"),
                                    ] {
                                        let (dr, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                                        ui.painter().rect_filled(Rect::from_center_size(dr.center(), vec2(7.0, 7.0)), CornerRadius::same(2), col);
                                        ui.label(RichText::new(format!("{:.2} ({lbl})", val)).size(11.0).color(p.text_dim));
                                        ui.add_space(6.0);
                                    }
                                });

                                divider(ui);
                                menu_section(ui, "UPTIME");
                                ui.label(RichText::new(human_duration(s.uptime)).size(13.0).strong().color(p.text));
                            });
                        });
                    }
                    TopMenuTab::Memory => {
                        menu_section(ui, "MEMORY USAGE");
                        let (gr, _) = ui.allocate_exact_size(vec2(pop_w, 86.0), Sense::hover());
                        dot_matrix_well(ui.painter(), gr);
                        let mh = vals(&s.mem_hist);
                        if mh.len() >= 2 {
                            neatcraft_spline(ui.painter(), gr.shrink2(vec2(4.0, 4.0)), &mh, 100.0, COL_COBALT, true, true);
                        }
                        ui.add_space(6.0);
                        let tot = s.mem_total.max(1) as f32;
                        let (mr, _) = ui.allocate_exact_size(vec2(pop_w, 12.0), Sense::hover());
                        segmented_meter(ui.painter(), mr, &[
                            (s.mem_app as f32 / tot, COL_COBALT),
                            (s.mem_wired as f32 / tot, COL_SYS),
                            (s.mem_compressed as f32 / tot, COL_CORAL),
                            (s.mem_cached as f32 / tot, COL_USER),
                        ]);
                        ui.add_space(6.0);
                        dot_kv_row(ui, COL_COBALT, "App Memory", &human_bytes(s.mem_app));
                        if s.mem_wired + s.mem_compressed > 0 {
                            dot_kv_row(ui, COL_SYS, "Wired Memory", &human_bytes(s.mem_wired));
                            dot_kv_row(ui, COL_CORAL, "Compressed", &human_bytes(s.mem_compressed));
                        }
                        dot_kv_row(ui, COL_USER, "Cached Files", &human_bytes(s.mem_cached));
                        kv_row(ui, "Memory Pressure", s.pressure_name(), None);
                        kv_row(ui, "Swap Used", &human_bytes(s.swap_used), None);
                        divider(ui);
                        menu_section(ui, "TOP MEMORY PROCESSES");
                        for pr in s.top_mem.iter().take(5) {
                            kv_row(ui, &trim(&pr.name, 26), &human_bytes(pr.mem), None);
                        }
                    }
                    TopMenuTab::Disks => {
                        menu_section(ui, "DISK ACTIVITY (WRITE ↑ / READ ↓)");
                        let (gr, _) = ui.allocate_exact_size(vec2(pop_w, 88.0), Sense::hover());
                        mirror_wave_graph(ui.painter(), gr, &vals(&s.disk_write_hist), &vals(&s.disk_read_hist), COL_SYS, COL_USER);
                        ui.add_space(4.0);
                        kv_row(ui, "Write Speed", &human_rate(s.disk_write), Some(COL_SYS));
                        kv_row(ui, "Read Speed", &human_rate(s.disk_read), Some(COL_USER));
                        divider(ui);
                        menu_section(ui, "MOUNTED VOLUMES");
                        for d in &s.disks {
                            let used = 1.0 - (d.free as f32 / d.total.max(1) as f32);
                            kv_row(ui, &trim(&d.name, 22), &format!("{} free of {}", human_bytes(d.free), human_bytes(d.total)), None);
                            let (dr, _) = ui.allocate_exact_size(vec2(pop_w, 9.0), Sense::hover());
                            segmented_meter(ui.painter(), dr, &[(used, if used > 0.9 { p.bad } else { COL_COBALT })]);
                            ui.add_space(4.0);
                        }
                    }
                    TopMenuTab::Network => {
                        menu_section(ui, "BIDIRECTIONAL THROUGHPUT (↑ UP / ↓ DOWN)");
                        let (gr, _) = ui.allocate_exact_size(vec2(pop_w, 100.0), Sense::hover());
                        mirror_wave_graph(ui.painter(), gr, &vals(&s.up_hist), &vals(&s.down_hist), COL_CORAL, COL_USER);
                        ui.add_space(6.0);
                        dot_kv_row(ui, COL_CORAL, "Upload Now", &human_rate(s.net_up));
                        dot_kv_row(ui, COL_USER, "Download Now", &human_rate(s.net_down));
                        kv_row(ui, "Peak Upload", &human_rate(s.net_peak_up), None);
                        kv_row(ui, "Peak Download", &human_rate(s.net_peak_down), None);
                        divider(ui);
                        menu_section(ui, "CONNECTION");
                        kv_row(ui, "Status", if s.net.online { "Online" } else { "Checking…" }, Some(if s.net.online { p.good } else { p.text_dim }));
                        if let Some(w) = &s.net.wifi_name {
                            kv_row(ui, "Wi-Fi", w, None);
                        }
                        if let Some(ip) = &s.net.public_ip {
                            kv_row(ui, "Public IP", ip, None);
                        }
                        if let Some(ms) = s.net.latency_ms {
                            kv_row(ui, "Latency", &format!("{ms:.0} ms"), None);
                        }
                    }
                    TopMenuTab::Sensors => {
                        menu_section(ui, "TEMPERATURE & POWER");
                        let (gr, _) = ui.allocate_exact_size(vec2(pop_w, 80.0), Sense::hover());
                        dot_matrix_well(ui.painter(), gr);
                        let th = vals(&s.temp_hist);
                        if th.len() >= 2 {
                            neatcraft_spline(ui.painter(), gr.shrink2(vec2(4.0, 4.0)), &th, 110.0, COL_CORAL, true, true);
                        }
                        ui.add_space(6.0);
                        if s.sensors.temps.is_empty() {
                            ui.label(RichText::new(format!("No hardware temperature sensors exposed on this {}.", crate::platform::os().computer())).size(12.0).color(p.text_dim));
                        } else {
                            for (name, val) in s.sensors.temps.iter().take(6) {
                                kv_row(ui, &trim(name, 26), &crate::tray::temp_text(*val, use_f), None);
                            }
                        }
                        divider(ui);
                        menu_section(ui, "BATTERY");
                        if s.battery.present {
                            kv_row(ui, "Charge", &format!("{:.0}% · {}", s.battery.percent, s.battery.status()), None);
                            if s.battery.design_mah > 0.0 {
                                kv_row(ui, "Health", &format!("{:.0}% · {}", s.battery.health_pct, s.battery.condition()), None);
                            }
                        } else {
                            ui.label(RichText::new(crate::platform::os().no_battery()).size(12.0).color(p.text_dim));
                        }
                    }
                }
            });

        divider(ui);
        ui.horizontal(|ui| {
            if crate::platform::os().has_tool(ToolId::FreeRam) && action_button(ui, "Free Up RAM", true).clicked() {
                do_free_ram = true;
            }
            if action_button(ui, "Smart Care", false).clicked() {
                do_smart_care = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.link(RichText::new("Open Full Monitor ›").size(12.0).color(p.accent)).clicked() {
                    let mt = match active_tab {
                        TopMenuTab::Overview => MonTab::Overview,
                        TopMenuTab::Cpu => MonTab::Cpu,
                        TopMenuTab::Memory => MonTab::Memory,
                        TopMenuTab::Disks => MonTab::Disks,
                        TopMenuTab::Network => MonTab::Network,
                        TopMenuTab::Sensors => MonTab::Sensors,
                    };
                    open_page = Some((Page::Tool(ToolId::Monitor), Some(mt)));
                }
            });
        });

        if do_free_ram {
            self.page = Page::Tool(ToolId::FreeRam);
            self.start_free_ram();
            return DropdownEvent::CloseAndFocusMain;
        }
        if do_smart_care {
            self.page = Page::SmartCare;
            self.smart_scan();
            return DropdownEvent::CloseAndFocusMain;
        }
        if let Some((pg, mt)) = open_page {
            self.page = pg;
            if let Some(m) = mt {
                self.mon_tab = m;
            }
            return DropdownEvent::CloseAndFocusMain;
        }
        DropdownEvent::None
    }

    /// Renders the in-app top-bar floating popover when active.
    pub fn top_menu_popover(&mut self, ctx: &egui::Context) {
        let Some(active_tab) = self.top_menu else { return };
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.top_menu = None;
            return;
        }
        let p = pal();
        let (pop_w, _) = Self::dropdown_size(active_tab);
        let anchor_x = 220.0_f32;
        let anchor_y = 46.0_f32;
        let screen = ctx.screen_rect();
        let scroll_max_h = (screen.height() - anchor_y - 134.0).max(350.0);

        let mut outcome = DropdownEvent::None;
        let pop_area = egui::Area::new(egui::Id::new("top_menu_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(anchor_x, anchor_y))
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(CornerRadius::same(6))
                    .stroke(Stroke::new(1.0_f32, p.card_border_hover))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 1,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, if is_dark() { 130 } else { 36 }),
                    })
                    .inner_margin(egui::Margin::same(12));
                frame.show(ui, |ui| {
                    ui.set_width(pop_w);
                    outcome = self.render_dropdown_contents(ui, active_tab, pop_w, scroll_max_h);
                });
            });

        match outcome {
            DropdownEvent::Switch(t) => self.top_menu = Some(t),
            DropdownEvent::Close | DropdownEvent::CloseAndFocusMain => self.top_menu = None,
            DropdownEvent::None => {
                let clicked_outside = ctx.input(|i| {
                    if i.pointer.any_pressed() {
                        if let Some(pos) = i.pointer.interact_pos() {
                            pos.y > 42.0 && !pop_area.response.rect.contains(pos)
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                });
                if clicked_outside {
                    self.top_menu = None;
                }
            }
        }
    }

    /// Renders a real floating macOS menu-bar dropdown window anchored directly under the clicked menu bar graph!
    pub fn tray_dropdown_viewport(&mut self, ctx: &egui::Context) {
        let Some(dd) = self.tray_dropdown.as_ref() else { return };
        let active_tab = dd.tab;
        let opened_at = dd.opened_at;
        let mut seen_focus = dd.seen_focus;
        let mut lost_focus_at = dd.lost_focus_at;
        let mut native_configured = dd.native_configured;
        let (pos, win_w, win_h, caret_x) = compute_dropdown_rect(active_tab, dd.anchor, dd.screen_bounds);
        let pop_w = (win_w - 26.0).max(320.0);
        let p = pal();

        let builder = egui::ViewportBuilder::default()
            .with_title(TRAY_DROPDOWN_TITLE)
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_position(pos)
            .with_inner_size([win_w, win_h])
            .with_active(true);

        let mut outcome = DropdownEvent::None;
        let mut close_req = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("neatcraft_tray_dropdown"),
            builder,
            |vctx, _class| {
                if !native_configured {
                    if configure_macos_dropdown_window() {
                        native_configured = true;
                    }
                    vctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }

                let focused = vctx.input(|i| i.focused);
                if focused {
                    seen_focus = true;
                    lost_focus_at = None;
                } else if seen_focus {
                    let lost = *lost_focus_at.get_or_insert_with(std::time::Instant::now);
                    if lost.elapsed().as_millis() > 140 && opened_at.elapsed().as_millis() > 260 {
                        close_req = true;
                    }
                }

                if vctx.input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested()) {
                    close_req = true;
                }

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(p.card)
                            .stroke(Stroke::new(1.0_f32, p.card_border_hover))
                            .inner_margin(egui::Margin::same(12)),
                    )
                    .show(vctx, |ui| {
                        // Subtle top-edge accent indicator pointing up toward the clicked menu bar graph
                        let top_r = vctx.screen_rect();
                        let bar = Rect::from_min_size(
                            pos2((caret_x - 18.0).clamp(10.0, (top_r.width() - 46.0).max(10.0)), 1.0),
                            vec2(36.0, 3.0),
                        );
                        ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
                        outcome = self.render_dropdown_contents(ui, active_tab, pop_w, (win_h - 108.0).max(260.0));
                    });
            },
        );

        if close_req {
            self.tray_dropdown = None;
            return;
        }
        if let Some(dd) = &mut self.tray_dropdown {
            dd.seen_focus = seen_focus;
            dd.lost_focus_at = lost_focus_at;
            dd.native_configured = native_configured;
        }
        match outcome {
            DropdownEvent::Switch(t) => {
                if let Some(dd) = &mut self.tray_dropdown {
                    dd.tab = t;
                }
            }
            DropdownEvent::Close => {
                self.tray_dropdown = None;
            }
            DropdownEvent::CloseAndFocusMain => {
                self.tray_dropdown = None;
                activate_macos_main_app();
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            DropdownEvent::None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_clamps_inside_right_edge_and_dock() {
        // Simulated 1512x982 MacBook Pro visible frame (37pt notch menu bar, 64pt dock)
        let bounds = Some([0.0, 37.0, 1512.0, 918.0]);
        // Clicking rightmost NET icon near x=1470
        let (pos, w, h, caret) = compute_dropdown_rect(TopMenuTab::Overview, pos2(1470.0, 41.0), bounds);
        assert!(pos.x >= 8.0);
        assert!(pos.x + w <= 1504.5, "right edge overflow: {} + {}", pos.x, w);
        assert!(pos.y >= 39.0);
        assert!(pos.y + h <= 910.5, "bottom dock overflow: {} + {}", pos.y, h);
        assert!(caret >= 24.0 && caret <= w - 24.0);
    }
}
