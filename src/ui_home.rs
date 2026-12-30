//! Smart Care dashboard, My Activity, My Tools and the Notification Center.

use crate::app::{hover_card, App, Page, Phase};
use crate::fsutil::{human_bytes, human_rate, now_secs};
use crate::state::NoticeKind;
use crate::stats::{fmt_hours, month_start, StorageBucket};
use crate::theme::*;
use crate::tools::{Module, ToolId};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, RichText, Sense, Stroke, StrokeKind};

pub fn ago(ts: i64) -> String {
    let d = now_secs() - ts;
    if d < 90 {
        "just now".into()
    } else if d < 3600 {
        format!("{} min ago", d / 60)
    } else if d < 86400 {
        format!("{} h ago", d / 3600)
    } else if d < 86400 * 60 {
        format!("{} days ago", d / 86400)
    } else {
        format!("{} months ago", d / (86400 * 30))
    }
}

pub fn centered_title(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).size(26.0).strong().color(text()));
        ui.add_space(2.0);
        ui.label(RichText::new(sub).size(14.0).color(text_dim()));
    });
}

/// Draws a KPI card modeled after the top row of the reference dashboard.
fn kpi_card(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    icon_kind: &str,
    icon_col: Color32,
    label: &str,
    big: &str,
    sub_left_k: &str,
    sub_left_v: &str,
    sub_right_k: &str,
    sub_right_v: &str,
) -> egui::Response {
    let (rect, resp) = hover_card(ui, vec2(w, h));
    let resp = named(resp, egui::WidgetType::Button, format!("{label}: {big}. {sub_left_k}: {sub_left_v}. {sub_right_k}: {sub_right_v}"));
    let p = ui.painter();
    let pal = pal();
    // Clean ArtCraft 4px square studio icon well
    let box_rect = egui::Rect::from_center_size(pos2(rect.left() + 28.0, rect.top() + 34.0), vec2(32.0, 32.0));
    p.rect_filled(box_rect, CornerRadius::same(4), with_alpha(icon_col, if is_dark() { 30 } else { 20 }));
    p.rect_stroke(box_rect, CornerRadius::same(4), Stroke::new(1.0_f32, with_alpha(icon_col, 70)), StrokeKind::Inside);
    glyph(p, icon_kind, box_rect.center(), 18.0, icon_col);
    // Uppercase label + large stat
    p.text(pos2(rect.left() + 54.0, rect.top() + 23.0), Align2::LEFT_CENTER, label, FontId::proportional(11.0), pal.text_faint);
    p.text(pos2(rect.left() + 54.0, rect.top() + 44.0), Align2::LEFT_CENTER, big, FontId::proportional(20.0), pal.text);
    // Subtle hairline separator
    p.line_segment(
        [pos2(rect.left() + 14.0, rect.top() + 72.0), pos2(rect.right() - 14.0, rect.top() + 72.0)],
        Stroke::new(1.0_f32, pal.grid),
    );
    // Two bottom sub-metrics
    let mid = rect.left() + rect.width() * 0.52;
    p.text(pos2(rect.left() + 16.0, rect.top() + 86.0), Align2::LEFT_CENTER, sub_left_k, FontId::proportional(11.0), pal.text_faint);
    p.text(pos2(rect.left() + 16.0, rect.top() + 104.0), Align2::LEFT_CENTER, sub_left_v, FontId::proportional(13.5), pal.text);
    p.text(pos2(mid, rect.top() + 86.0), Align2::LEFT_CENTER, sub_right_k, FontId::proportional(11.0), pal.text_faint);
    p.text(pos2(mid, rect.top() + 104.0), Align2::LEFT_CENTER, sub_right_v, FontId::proportional(13.5), pal.text);
    resp
}

/// Draws NeatCraft's unique dot-matrix smooth dual-spline telemetry chart.
fn dual_chart(
    p: &egui::Painter,
    rect: egui::Rect,
    a: &[f32],
    b: &[f32],
    max_val: f32,
    col_a: Color32,
    col_b: Color32,
) {
    dot_matrix_well(p, rect);
    let inner = rect.shrink2(vec2(5.0, 5.0));
    if a.len() < 2 || b.len() < 2 {
        p.text(rect.center(), Align2::CENTER_CENTER, "Collecting…", FontId::proportional(12.0), text_faint());
        return;
    }
    let (sa, sb) = (a, b);
    let mut m = max_val;
    if m <= 0.0 {
        m = sa.iter().chain(sb.iter()).copied().fold(1.0f32, f32::max);
    }
    neatcraft_spline(p, inner, sa, m, col_a, true, true);
    neatcraft_spline(p, inner, sb, m, col_b, false, true);
}

impl App {
    fn smart_module_of(t: ToolId) -> Module {
        t.module().unwrap_or(Module::Cleanup)
    }

    fn smart_summary(&self, m: Module) -> (String, String, bool) {
        let tools: Vec<ToolId> = self.smart_tools.iter().copied().filter(|t| Self::smart_module_of(*t) == m).collect();
        let out = |t: ToolId| self.views.get(&t).and_then(|v| v.out.as_ref());
        match m {
            Module::Cleanup => {
                let s: u64 = tools.iter().filter_map(|t| out(*t)).map(|o| o.selected_size()).sum();
                (human_bytes(s), "of junk to clean".into(), s > 0)
            }
            Module::Protection => {
                let n: usize = tools.iter().filter_map(|t| out(*t)).map(|o| o.groups.iter().filter(|g| g.name == "Threats").map(|g| g.items.len()).sum::<usize>()).sum();
                if n == 0 {
                    ("No threats".into(), format!("found on your {}", crate::platform::os().computer()), false)
                } else {
                    (format!("{n} threats"), "to remove".into(), true)
                }
            }
            Module::Performance => {
                let tasks = out(ToolId::Maintenance).map(|o| o.selected_count()).unwrap_or(0);
                let login = out(ToolId::LoginItems).map(|o| o.count()).unwrap_or(0);
                (format!("{tasks} tasks"), format!("to run · {login} startup items to review"), tasks > 0)
            }
            Module::Applications => {
                let n = out(ToolId::Updater).map(|o| o.count()).unwrap_or(0);
                if n == 0 {
                    ("Up to date".into(), "all apps checked".into(), false)
                } else {
                    (format!("{n} updates"), "available".into(), true)
                }
            }
            Module::Clutter => {
                let dup = out(ToolId::DuplicateDownloads).map(|o| o.selected_size()).unwrap_or(0);
                let large = out(ToolId::LargeOld).map(|o| o.count()).unwrap_or(0);
                (human_bytes(dup), format!("of duplicate downloads · {large} large files to review"), dup > 0)
            }
        }
    }

    pub fn page_smart_care(&mut self, ui: &mut egui::Ui) {
        let t = tint((36, 119, 255), (22, 102, 236));
        let phase = self.smart_phase;
        let time = self.t0.elapsed().as_secs_f32();
        let pal = pal();
        match phase {
            Phase::Idle => {
                let now = now_secs();
                let ms = month_start(now);
                let free_disk = self.snap.startup_disk().map(|d| human_bytes(d.free)).unwrap_or_else(|| "—".into());
                let total_disk = self.snap.startup_disk().map(|d| human_bytes(d.total)).unwrap_or_else(|| "—".into());
                let cleaned_total = human_bytes(self.p.stats.local_total(0));
                let cleaned_month = human_bytes(self.p.stats.local_total(ms));
                let cpu_txt = format!("{:.0}%", self.snap.cpu);
                let mem_txt = format!("{:.0}%", self.snap.mem_pct());
                let pressure_txt = self.snap.pressure_name().to_string();
                let threats = self.p.stats.malware.threats_found;
                let prot_big = if self.p.stats.malware.scans == 0 { "Not checked".into() } else if threats == 0 { "No threats".into() } else { format!("{threats} found") };
                let scans_txt = format!("{}", self.p.stats.malware.scans);
                let checked_txt = format!("{}", self.p.stats.malware.scanned_items);
                let time_saved = fmt_hours(self.p.stats.total_time_secs(0));
                let last_check = self.p.last_smart_care.map(ago).unwrap_or_else(|| "Not yet".into());
                let favs_txt = format!("{} pinned", self.p.favorites.len());

                let mut action_smart_scan = false;
                let mut open_page: Option<Page> = None;
                let mut start_screen = false;

                egui::ScrollArea::vertical().auto_shrink([false, false]).show_following(ui, |ui| {
                    let avail = ui.available_width();
                    let gap = 14.0;

                    // ── Row 1: 4 KPI Summary Cards ────────────────────────────────
                    let kw = ((avail - gap * 3.0) / 4.0).max(170.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        if kpi_card(
                            ui, kw, 120.0, "cleanup", pal.accent,
                            "STORAGE CLEANED", &cleaned_total,
                            "Disk Free", &free_disk,
                            "This Month", &cleaned_month,
                        ).clicked() {
                            open_page = Some(Page::Activity);
                        }
                        if kpi_card(
                            ui, kw, 120.0, "performance", pal.good,
                            "SYSTEM LOAD", &cpu_txt,
                            "Memory", &mem_txt,
                            "Pressure", &pressure_txt,
                        ).clicked() {
                            open_page = Some(Page::Tool(ToolId::Monitor));
                        }
                        if kpi_card(
                            ui, kw, 120.0, "protection", if threats > 0 { pal.warn } else { Color32::from_rgb(106, 130, 251) },
                            "PROTECTION", &prot_big,
                            "Scans Run", &scans_txt,
                            "Checked", &checked_txt,
                        ).clicked() {
                            open_page = Some(Page::Module(Module::Protection));
                        }
                        if kpi_card(
                            ui, kw, 120.0, "clock", pal.coral,
                            "TIME SAVED", &time_saved,
                            "Last Checkup", &last_check,
                            "Quick Hub", &favs_txt,
                        ).clicked() {
                            open_page = Some(Page::Tools);
                        }
                    });

                    ui.add_space(gap);

                    // ── Row 2: Smart Care + System Overview (2-column analytics) ──
                    let left_w = ((avail - gap) * 0.56).max(340.0);
                    let right_w = (avail - gap - left_w).max(280.0);
                    let row2_h = 276.0;

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;

                        // Left: Smart Care Card + CPU/Memory Dual-Line Chart
                        let (lrect, _) = card(ui, vec2(left_w, row2_h), false);
                        let inner_l = lrect.shrink2(vec2(18.0, 14.0));
                        let mut lui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner_l)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        lui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Smart Care").size(12.0).color(pal.text_dim));
                                ui.label(RichText::new(format!("One-Click {} Checkup", crate::platform::os().computer_title())).size(18.0).strong().color(pal.text));
                            });
                            ui.add_space(18.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Last Run").size(12.0).color(pal.text_dim));
                                ui.label(RichText::new(&last_check).size(15.0).strong().color(pal.text));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                badge(ui, "5 SCANS", pal.accent);
                            });
                        });
                        lui.add_space(6.0);
                        lui.label(
                            RichText::new("Combines deep system junk cleanup, threat scanning, performance tune-ups, app updates, and duplicate download removal in one pass.")
                                .size(12.5)
                                .color(pal.text_dim),
                        );
                        lui.add_space(10.0);
                        lui.horizontal(|ui| {
                            if action_button(ui, "Run Smart Care", true).clicked() {
                                action_smart_scan = true;
                            }
                            if action_button(ui, "Customize", false).clicked() {
                                open_page = Some(Page::Settings);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new("● Memory").size(11.0).color(pal.good));
                                ui.add_space(6.0);
                                ui.label(RichText::new("● CPU").size(11.0).color(pal.accent));
                            });
                        });
                        lui.add_space(10.0);
                        let chart_h = (inner_l.bottom() - lui.cursor().top()).max(76.0);
                        let (crect, _) = lui.allocate_exact_size(vec2(inner_l.width(), chart_h), Sense::hover());
                        let cpu_h: Vec<f32> = self.snap.cpu_hist.iter().copied().collect();
                        let mem_h: Vec<f32> = self.snap.mem_hist.iter().copied().collect();
                        dual_chart(lui.painter(), crect, &cpu_h, &mem_h, 100.0, pal.accent, pal.good);

                        // Right: System Overview + Network Dual-Line Chart
                        let (rrect, rresp) = card(ui, vec2(right_w, row2_h), true);
                        let rresp = named(rresp, egui::WidgetType::Button, "System Overview, open System Monitor");
                        let inner_r = rrect.shrink2(vec2(18.0, 14.0));
                        let mut rui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner_r)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        rui.horizontal(|ui| {
                            ui.label(RichText::new("System Overview").size(17.0).strong().color(pal.text));
                            let (pr, _) = ui.allocate_exact_size(vec2(46.0, 18.0), Sense::hover());
                            solid_pill(ui.painter(), pos2(pr.left(), pr.center().y), "LIVE", pal.coral);
                        });
                        rui.label(RichText::new("Live storage, memory and network telemetry").size(12.0).color(pal.text_dim));
                        rui.add_space(10.0);
                        let col_w = inner_r.width() / 3.0;
                        rui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(col_w - 6.0);
                                ui.label(RichText::new(crate::platform::os().startup_disk()).size(11.5).color(pal.text_faint));
                                ui.label(RichText::new(format!("{free_disk} free")).size(13.5).strong().color(pal.text));
                                ui.label(RichText::new(format!("of {total_disk}")).size(11.0).color(pal.text_dim));
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w - 6.0);
                                ui.label(RichText::new("Memory Used").size(11.5).color(pal.text_faint));
                                ui.label(RichText::new(human_bytes(self.snap.mem_used)).size(13.5).strong().color(pal.text));
                                ui.label(RichText::new(format!("of {}", human_bytes(self.snap.mem_total))).size(11.0).color(pal.text_dim));
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w - 6.0);
                                ui.label(RichText::new("Network").size(11.5).color(pal.text_faint));
                                ui.label(RichText::new(format!("↓ {}", human_rate(self.snap.net_down))).size(13.0).strong().color(pal.good));
                                ui.label(RichText::new(format!("↑ {}", human_rate(self.snap.net_up))).size(11.5).color(pal.coral));
                            });
                        });
                        rui.add_space(10.0);
                        let rchart_h = (inner_r.bottom() - rui.cursor().top()).max(82.0);
                        let (nrect, _) = rui.allocate_exact_size(vec2(inner_r.width(), rchart_h), Sense::hover());
                        let down_h: Vec<f32> = self.snap.down_hist.iter().copied().collect();
                        let up_h: Vec<f32> = self.snap.up_hist.iter().copied().collect();
                        mirror_wave_graph(rui.painter(), nrect, &up_h, &down_h, pal.coral, Color32::from_rgb(18, 194, 185));
                        if rresp.clicked() {
                            open_page = Some(Page::Tool(ToolId::Monitor));
                        }
                    });

                    ui.add_space(gap);

                    // ── Row 3: 3 Cohesive ArtCraft Studio Tool Cards ──
                    let fw = ((avail - gap * 2.0) / 3.0).max(220.0);
                    let fh = 156.0;
                    let studio_tool_card = |ui: &mut egui::Ui,
                                            accent_col: Color32,
                                            icon_kind: &str,
                                            tag: &str,
                                            title: &str,
                                            desc: &str,
                                            cta: &str|
                     -> egui::Response {
                        let (r, resp) = hover_card(ui, vec2(fw, fh));
                        let resp = named(resp, egui::WidgetType::Button, format!("{title}. {desc}"));
                        let p = ui.painter();
                        p.rect_filled(
                            egui::Rect::from_min_size(r.left_top(), vec2(r.width(), 3.0)),
                            CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 },
                            accent_col,
                        );
                        let ibox = egui::Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 18.0), vec2(26.0, 26.0));
                        p.rect_filled(ibox, CornerRadius::same(4), with_alpha(accent_col, if is_dark() { 32 } else { 22 }));
                        glyph(p, icon_kind, ibox.center(), 15.0, accent_col);
                        p.text(pos2(r.left() + 50.0, r.top() + 31.0), Align2::LEFT_CENTER, tag, FontId::proportional(11.0), pal.text_faint);
                        p.text(pos2(r.left() + 16.0, r.top() + 60.0), Align2::LEFT_CENTER, title, FontId::proportional(15.5), pal.text);
                        let g = p.layout(desc.into(), FontId::proportional(12.0), pal.text_dim, fw - 32.0);
                        p.galley(pos2(r.left() + 16.0, r.top() + 76.0), g, pal.text_dim);
                        p.text(pos2(r.left() + 16.0, r.bottom() - 18.0), Align2::LEFT_CENTER, cta, FontId::proportional(12.0), accent_col);
                        resp
                    };

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        if studio_tool_card(
                            ui,
                            pal.accent,
                            "spacelens",
                            "STORAGE & CLEANUP",
                            "Space Lens & System Junk",
                            "Build an interactive drive map and safely wipe outdated caches, logs, and deleted files.",
                            "Open Space Lens ›",
                        )
                        .clicked()
                        {
                            open_page = Some(Page::Tool(ToolId::SpaceLens));
                        }
                        if studio_tool_card(
                            ui,
                            pal.good,
                            "protection",
                            "PROTECTION & PRIVACY",
                            "Malware & Privacy Shield",
                            if crate::platform::os().has_tool(ToolId::Permissions) { "Run Quick, Normal, or Deep threat scans, clear browser traces, and audit app permissions." } else { "Run Quick, Normal, or Deep threat scans, clear browser traces, and review network connections." },
                            "Open Protection ›",
                        )
                        .clicked()
                        {
                            open_page = Some(Page::Module(Module::Protection));
                        }
                        if studio_tool_card(
                            ui,
                            pal.warn,
                            "screen",
                            "HARDWARE CARE",
                            "Screen Cleaning Mode",
                            "Lock your keyboard and pointer for 2 minutes with a dark smudge-finder overlay.",
                            "Start 2-Minute Lock ›",
                        )
                        .clicked()
                        {
                            start_screen = true;
                        }
                    });
                });

                if action_smart_scan {
                    self.smart_scan();
                } else if start_screen {
                    self.page = Page::Tool(ToolId::ScreenClean);
                } else if let Some(pg) = open_page {
                    self.page = pg;
                }
            }
            Phase::Scanning | Phase::Cleaning => {
                let tools = self.smart_tools.clone();
                let mut frac = 0.0;
                for tl in &tools {
                    let v = self.views.get(tl);
                    let f = match v.map(|v| v.phase) {
                        Some(Phase::Scanning) | Some(Phase::Cleaning) => v.map(|v| v.progress().0).unwrap_or(0.0),
                        _ => 1.0,
                    };
                    frac += f / tools.len().max(1) as f32;
                }
                ui.add_space(16.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), egui::Sense::hover());
                hero_orb(ui.painter(), r.center(), 70.0, t, "smart", time * 2.0);
                ring_gauge(ui.painter(), r.center(), 92.0, 4.0, frac, pal.accent);
                ui.add_space(8.0);
                centered_title(ui, &if phase == Phase::Scanning { format!("Checking your {}…", crate::platform::os().computer()) } else { "Running your tasks…".to_string() }, &format!("{:.0}%", frac * 100.0));
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    vpanel(ui, |ui| {
                        ui.set_max_width(520.0);
                        for m in Module::ALL {
                            let mt: Vec<ToolId> = tools.iter().copied().filter(|x| Self::smart_module_of(*x) == m).collect();
                            if mt.is_empty() {
                                continue;
                            }
                            let busy = mt.iter().find(|x| self.views.get(x).map(|v| matches!(v.phase, Phase::Scanning | Phase::Cleaning)).unwrap_or(false));
                            let status = match busy {
                                Some(x) => self.views.get(x).map(|v| v.progress().1).unwrap_or_default(),
                                None => "Done".into(),
                            };
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
                                let col = lerp_color(m.tint().a, m.tint().b, 0.5);
                                ui.painter().circle_filled(r.center(), 12.0, with_alpha(col, 32));
                                glyph(ui.painter(), m.glyph(), r.center(), 14.0, col);
                                ui.label(RichText::new(m.name()).strong().color(pal.text));
                                ui.label(RichText::new(trim(&status, 58)).color(if busy.is_some() { pal.text_dim } else { pal.good }));
                            });
                        }
                    });
                });
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    if big_round_button(ui, "Stop", tint((240, 90, 40), (210, 60, 48)), Some(frac)).clicked() {
                        for tl in tools {
                            self.stop_job(tl);
                        }
                    }
                });
            }
            Phase::Results => {
                ui.add_space(4.0);
                centered_title(ui, "Your tasks are ready to run", "Review anything you like, then run everything at once.");
                ui.add_space(18.0);
                let mods: Vec<Module> = Module::ALL.iter().copied().filter(|m| self.smart_tools.iter().any(|x| Self::smart_module_of(*x) == *m)).collect();
                let cols = 3usize;
                let gap = 14.0;
                let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).min(320.0);
                let total_w = w * cols as f32 + gap * (cols as f32 - 1.0);
                for row in mods.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - total_w) / 2.0).max(0.0) + (cols - row.len()) as f32 * (w + gap) / 2.0);
                        for m in row {
                            let (big, small, act) = self.smart_summary(*m);
                            let (rect, resp) = hover_card(ui, vec2(w, 168.0));
                            let resp = named(resp, egui::WidgetType::Button, format!("{}: {big} {small}. Review", m.name()));
                            let p = ui.painter();
                            let col = lerp_color(m.tint().a, m.tint().b, 0.5);
                            let c = pos2(rect.left() + 34.0, rect.top() + 36.0);
                            p.circle_filled(c, 18.0, with_alpha(col, 28));
                            glyph(p, m.glyph(), c, 20.0, col);
                            p.text(pos2(rect.left() + 62.0, rect.top() + 36.0), Align2::LEFT_CENTER, m.name(), FontId::proportional(15.5), pal.text);
                            p.text(pos2(rect.left() + 18.0, rect.top() + 88.0), Align2::LEFT_CENTER, &big, FontId::proportional(24.0), if act { pal.text } else { pal.good });
                            let g = p.layout(small.clone(), FontId::proportional(12.5), pal.text_dim, w - 36.0);
                            p.galley(pos2(rect.left() + 18.0, rect.top() + 108.0), g, pal.text_dim);
                            p.text(pos2(rect.right() - 18.0, rect.bottom() - 18.0), Align2::RIGHT_CENTER, "Review ›", FontId::proportional(13.0), pal.accent);
                            if resp.clicked() {
                                let first = self.smart_tools.iter().copied().find(|x| Self::smart_module_of(*x) == *m);
                                if let Some(f) = first {
                                    self.page = Page::Tool(f);
                                }
                            }
                            ui.add_space(gap - ui.spacing().item_spacing.x);
                        }
                    });
                    ui.add_space(gap);
                }
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 260.0).max(0.0) / 2.0);
                        if action_button(ui, "Run All Tasks", true).clicked() {
                            self.smart_run();
                        }
                        if action_button(ui, "Back to Dashboard", false).clicked() {
                            self.smart_phase = Phase::Idle;
                        }
                    });
                });
            }
            Phase::Done => {
                ui.add_space(28.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), egui::Sense::hover());
                hero_orb(ui.painter(), r.center(), 72.0, tint((24, 184, 124), (20, 150, 110)), "smart", time * 0.6);
                ui.add_space(12.0);
                let (bytes, items, secs) = self.smart_run;
                centered_title(ui, "Well done!", &format!("Cleaned {} and completed {} tasks. About {} saved.", human_bytes(bytes), items, fmt_hours(secs)));
                let errors: Vec<String> = self.smart_tools.iter().filter_map(|x| self.views.get(x)).filter_map(|v| v.clean.as_ref()).flat_map(|c| c.errors.clone()).collect();
                if !errors.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(format!("{} items couldn't be finished — see each tool for details.", errors.len())).color(pal.warn));
                    });
                }
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    if action_button(ui, "Back to Dashboard", true).clicked() {
                        self.smart_phase = Phase::Idle;
                    }
                });
            }
        }
    }

    // ------------------------------------------------------------ My Activity

    pub fn page_activity(&mut self, ui: &mut egui::Ui) {
        let now = now_secs();
        let ms = month_start(now);
        let st = &self.p.stats;
        let pal = pal();
        heading(ui, "My Activity");
        subtle(ui, "Everything NeatCraft has done for you, with this month's progress.");
        ui.add_space(14.0);
        let gap = 14.0;
        let w = (ui.available_width() - gap) / 2.0;
        let h = 200.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_following(ui, |ui| {
            ui.horizontal(|ui| {
                // Local storage
                let (rect, _) = card(ui, vec2(w, h), false);
                let p = ui.painter();
                p.text(rect.left_top() + vec2(18.0, 22.0), Align2::LEFT_CENTER, "LOCAL STORAGE CLEANED", FontId::proportional(11.0), pal.text_faint);
                p.text(rect.left_top() + vec2(18.0, 56.0), Align2::LEFT_CENTER, human_bytes(st.local_total(0)), FontId::proportional(30.0), pal.text);
                let month = st.local_total(ms);
                p.text(rect.left_top() + vec2(18.0, 88.0), Align2::LEFT_CENTER, format!("+{} this month", human_bytes(month)), FontId::proportional(13.0), pal.good);
                let buckets = [
                    ("System Junk", StorageBucket::SystemJunk, pal.good),
                    ("Applications", StorageBucket::Applications, pal.accent),
                    ("Personal Files", StorageBucket::PersonalFiles, pal.coral),
                ];
                let total = st.local_total(0).max(1) as f32;
                let mut x = rect.left() + 18.0;
                let bar_w = rect.width() - 36.0;
                let by = rect.top() + 116.0;
                p.rect_filled(egui::Rect::from_min_size(pos2(x, by), vec2(bar_w, 8.0)), CornerRadius::same(4), pal.track);
                for (_, b, c) in buckets {
                    let fw = bar_w * st.storage(0, b) as f32 / total;
                    if fw > 0.5 {
                        p.rect_filled(egui::Rect::from_min_size(pos2(x, by), vec2(fw, 8.0)), CornerRadius::same(4), c);
                        x += fw;
                    }
                }
                for (i, (name, b, c)) in buckets.iter().enumerate() {
                    let y = rect.top() + 146.0 + i as f32 * 17.0;
                    p.circle_filled(pos2(rect.left() + 24.0, y), 4.0, *c);
                    p.text(pos2(rect.left() + 36.0, y), Align2::LEFT_CENTER, *name, FontId::proportional(12.5), pal.text_dim);
                    p.text(pos2(rect.right() - 18.0, y), Align2::RIGHT_CENTER, human_bytes(st.storage(0, *b)), FontId::proportional(12.5), pal.text);
                }
                ui.add_space(gap - ui.spacing().item_spacing.x);
                // Time saved
                let (rect, _) = card(ui, vec2(w, h), false);
                let p = ui.painter();
                p.text(rect.left_top() + vec2(18.0, 22.0), Align2::LEFT_CENTER, "TOTAL TIME SAVED", FontId::proportional(11.0), pal.text_faint);
                p.text(rect.left_top() + vec2(18.0, 56.0), Align2::LEFT_CENTER, fmt_hours(st.total_time_secs(0)), FontId::proportional(30.0), pal.text);
                p.text(rect.left_top() + vec2(18.0, 88.0), Align2::LEFT_CENTER, format!("+{} this month", fmt_hours(st.total_time_secs(ms))), FontId::proportional(13.0), pal.good);
                let hint = p.layout(st.time_hint(now).to_string(), FontId::proportional(13.0), pal.text_dim, rect.width() - 150.0);
                p.galley(rect.left_top() + vec2(18.0, 118.0), hint, pal.text_dim);
                let c = pos2(rect.right() - 62.0, rect.center().y + 10.0);
                let frac = (st.total_time_secs(ms) / 3600.0 / 7.0).clamp(0.0, 1.0) as f32 + 0.0;
                ring_gauge(p, c, 40.0, 8.0, frac, pal.coral);
                p.text(c, Align2::CENTER_CENTER, format!("{:.0}%", frac * 100.0), FontId::proportional(14.0), pal.text);
                p.text(c + vec2(0.0, 56.0), Align2::CENTER_CENTER, "of 7 h goal", FontId::proportional(11.0), pal.text_faint);
            });
            ui.add_space(gap);
            ui.horizontal(|ui| {
                let m = &st.malware;
                let (rect, _) = card(ui, vec2(w, h), false);
                let p = ui.painter();
                p.text(rect.left_top() + vec2(18.0, 22.0), Align2::LEFT_CENTER, "SCANNED FOR MALWARE", FontId::proportional(11.0), pal.text_faint);
                p.text(rect.left_top() + vec2(18.0, 56.0), Align2::LEFT_CENTER, format!("{} items", m.scanned_items), FontId::proportional(30.0), pal.text);
                p.text(rect.left_top() + vec2(18.0, 88.0), Align2::LEFT_CENTER, format!("{} threats found in {} scans", m.threats_found, m.scans), FontId::proportional(13.0), if m.threats_found > 0 { pal.warn } else if m.scans == 0 { pal.text_dim } else { pal.good });
                let last = m.last_scan.map(|t| format!("Last scan {}", ago(t))).unwrap_or_else(|| "No scans yet".into());
                p.text(rect.left_top() + vec2(18.0, 122.0), Align2::LEFT_CENTER, last, FontId::proportional(13.0), pal.text_dim);
                let c = pos2(rect.right() - 62.0, rect.center().y + 6.0);
                hero_orb(p, c, 30.0, Module::Protection.tint(), "protection", 0.0);
                ui.add_space(gap - ui.spacing().item_spacing.x);
                let (rect, vresp) = card(ui, vec2(w, h), true);
                let vresp = named(vresp, egui::WidgetType::Button, "Open Password Vault");
                let p = ui.painter();
                p.text(rect.left_top() + vec2(18.0, 22.0), Align2::LEFT_CENTER, "PASSWORD VAULT", FontId::proportional(11.0), pal.text_faint);
                let vault_state = if self.vault_ui.unlocked.is_some() {
                    let cnt = self.vault_ui.unlocked.as_ref().map(|v| v.items.len()).unwrap_or(0);
                    (format!("{cnt} items"), "Unlocked · AES-256-GCM", pal.good)
                } else if crate::vault::vault_exists() {
                    ("Locked".into(), "Zero-knowledge encrypted", pal.accent)
                } else {
                    ("Set Up".into(), "Create encrypted vault", pal.text_dim)
                };
                p.text(rect.left_top() + vec2(18.0, 56.0), Align2::LEFT_CENTER, vault_state.0, FontId::proportional(30.0), pal.text);
                p.text(rect.left_top() + vec2(18.0, 88.0), Align2::LEFT_CENTER, vault_state.1, FontId::proportional(13.0), vault_state.2);
                let g = p.layout("Logins, passkeys, 2FA codes, SSH keys, secrets, breach & phishing protection.".into(), FontId::proportional(12.5), pal.text_dim, w - 90.0);
                p.galley(rect.left_top() + vec2(18.0, 114.0), g, pal.text_dim);
                let vc = pos2(rect.right() - 52.0, rect.center().y + 6.0);
                hero_orb(p, vc, 28.0, ToolId::Vault.tint(), "vault", 0.0);
                if vresp.clicked() {
                    self.page = Page::Tool(ToolId::Vault);
                }
            });
            ui.add_space(gap);
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width(w - 30.0);
                    ui.set_min_height(175.0);
                    section_title(ui, "Time saved by task");
                    let cats = self.p.stats.time_by_category();
                    if cats.is_empty() {
                        subtle(ui, "Run any cleanup to start counting.");
                    }
                    let max = cats.first().map(|c| c.1).unwrap_or(1.0).max(1.0);
                    for (c, secs) in cats.iter().take(6) {
                        ui.horizontal(|ui| {
                            left_label(ui, 170.0, RichText::new(c.label()).size(12.5).color(pal.text_dim));
                            usage_bar(ui, (w - 320.0).max(60.0), (*secs / max) as f32, pal.coral);
                            ui.label(RichText::new(fmt_hours(*secs)).size(12.5).color(pal.text));
                        });
                    }
                });
                ui.add_space(gap - ui.spacing().item_spacing.x);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    ui.set_min_height(175.0);
                    section_title(ui, "Recent activity");
                    let recent = self.p.stats.recent(7);
                    if recent.is_empty() {
                        subtle(ui, "Nothing yet. Smart Care is a great place to start.");
                    }
                    for e in recent {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(e.cat.label()).size(12.5).color(pal.text));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(ago(e.ts)).size(11.5).color(pal.text_faint));
                                if e.bytes > 0 {
                                    ui.label(RichText::new(human_bytes(e.bytes)).size(12.0).color(pal.text_dim));
                                }
                            });
                        });
                    }
                });
            });
            ui.add_space(gap);
            vpanel(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Protection insights");
                let m = &self.p.stats.malware;
                let since = m.last_scan.map(|t| (now - t) / 86400);
                let advice = match since {
                    None => "You haven't checked for malware yet. A Quick scan takes about a minute.".to_string(),
                    Some(d) if d > 14 => format!("Your last malware check was {d} days ago. Consider a Normal scan."),
                    Some(_) => "Your recent malware checks are up to date.".to_string(),
                };
                ui.label(RichText::new(advice).color(pal.text_dim));
                let privacy: u64 = self.p.stats.events.iter().filter(|e| e.cat == crate::stats::Cat::Privacy).map(|e| e.items).sum();
                let perms: u64 = self.p.stats.events.iter().filter(|e| e.cat == crate::stats::Cat::AppPermissions).map(|e| e.items).sum();
                ui.label(RichText::new(format!("{privacy} privacy traces removed · {perms} app permissions taken back")).color(pal.text_dim));
            });
        });
    }

    // ------------------------------------------------------------ My Tools

    pub fn page_tools(&mut self, ui: &mut egui::Ui) {
        heading(ui, "My Tools");
        subtle(ui, "Every tool in one place. Star the ones you use most.");
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add(field(&mut self.tool_search, "Search tools").desired_width(320.0));
            if !self.tool_search.is_empty() && ui.button("Clear").clicked() {
                self.tool_search.clear();
            }
        });
        ui.add_space(12.0);
        let q = self.tool_search.to_lowercase();
        let matches = |t: &ToolId| q.is_empty() || t.name().to_lowercase().contains(&q) || t.blurb().to_lowercase().contains(&q);
        let favs: Vec<ToolId> = self.p.favorites.iter().filter_map(|k| ToolId::from_key(k)).filter(|t| matches(t)).collect();
        let others: Vec<ToolId> = ToolId::available().filter(|t| !favs.contains(t) && matches(t)).collect();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_following(ui, |ui| {
            if !favs.is_empty() {
                section_title(ui, "Favorites");
                ui.add_space(6.0);
                self.tool_grid(ui, &favs);
                ui.add_space(14.0);
            }
            section_title(ui, if favs.is_empty() && q.is_empty() { "All Tools" } else { "Other Tools" });
            ui.add_space(6.0);
            if others.is_empty() && favs.is_empty() {
                subtle(ui, "No tools match your search.");
            }
            self.tool_grid(ui, &others);
        });
    }

    fn tool_grid(&mut self, ui: &mut egui::Ui, tools: &[ToolId]) {
        let pal = pal();
        let gap = 14.0;
        let cols = ((ui.available_width() + gap) / (250.0 + gap)).floor().max(1.0) as usize;
        let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in tools.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for t in row {
                    let (rect, resp) = hover_card(ui, vec2(w, 104.0));
                    let resp = named(resp, egui::WidgetType::Button, format!("{}. {}", t.name(), t.blurb()));
                    let p = ui.painter();
                    let col = lerp_color(t.tint().a, t.tint().b, 0.5);
                    let c = pos2(rect.left() + 32.0, rect.top() + 34.0);
                    p.circle_filled(c, 16.0, with_alpha(col, if is_dark() { 34 } else { 24 }));
                    glyph(p, t.glyph(), c, 18.0, col);
                    p.text(pos2(rect.left() + 58.0, rect.top() + 34.0), Align2::LEFT_CENTER, t.name(), FontId::proportional(14.5), pal.text);
                    let g = p.layout(t.blurb().to_string(), FontId::proportional(12.0), pal.text_dim, w - 32.0);
                    p.galley(pos2(rect.left() + 16.0, rect.top() + 60.0), g, pal.text_dim);
                    let fav = self.p.favorites.iter().any(|k| k == t.key());
                    let sc = pos2(rect.right() - 22.0, rect.top() + 22.0);
                    let star_rect = egui::Rect::from_center_size(sc, vec2(26.0, 26.0));
                    let star_resp = ui.interact(star_rect, ui.id().with(("star", t.key())), egui::Sense::click());
                    let star_resp = named_on(star_resp, egui::WidgetType::Checkbox, format!("{} is a favorite", t.name()), fav).on_hover_cursor(egui::CursorIcon::PointingHand);
                    star(ui.painter(), sc, 8.0, if fav { pal.warn } else if star_resp.hovered() { pal.text } else { pal.text_faint }, fav);
                    if star_resp.on_hover_text(if fav { "Remove from Favorites" } else { "Save to Favorites" }).clicked() {
                        if fav {
                            self.p.favorites.retain(|k| k != t.key());
                        } else {
                            self.p.favorites.push(t.key().to_string());
                        }
                        self.dirty = true;
                    } else if resp.clicked() {
                        self.page = Page::Tool(*t);
                    }
                }
            });
            ui.add_space(gap - 4.0);
        }
    }

    // ------------------------------------------------------------ Notifications

    pub fn page_notifications(&mut self, ui: &mut egui::Ui) {
        let pal = pal();
        ui.horizontal(|ui| {
            heading(ui, "Notifications");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Clear All").clicked() {
                    self.p.notices.clear();
                    self.dirty = true;
                }
                if ui.button("Mark All as Read").clicked() {
                    for n in &mut self.p.notices {
                        n.read = true;
                    }
                    self.dirty = true;
                }
            });
        });
        subtle(ui, "Updates from NeatCraft, reminders and alerts from your rules.");
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            for (i, name) in ["All", "Updates", "Reminders", "Alerts"].iter().enumerate() {
                if tab_pill(ui, name, self.notice_tab == i).clicked() {
                    self.notice_tab = i;
                }
            }
        });
        ui.add_space(10.0);
        let tab = self.notice_tab;
        let mut open: Option<String> = None;
        let list: Vec<usize> = (0..self.p.notices.len())
            .rev()
            .filter(|i| {
                let k = self.p.notices[*i].kind;
                match tab {
                    1 => k == NoticeKind::Update,
                    2 => k == NoticeKind::Reminder,
                    3 => k == NoticeKind::Alert,
                    _ => true,
                }
            })
            .collect();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_following(ui, |ui| {
            if list.is_empty() {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(80.0, 80.0), egui::Sense::hover());
                    glyph(ui.painter(), "bell", r.center(), 54.0, pal.text_faint);
                    ui.label(RichText::new("You're all caught up").size(18.0).color(pal.text));
                });
            }
            for i in list {
                let n = self.p.notices[i].clone();
                let (rect, resp) = hover_card(ui, vec2(ui.available_width(), 74.0));
                let resp = named(resp, egui::WidgetType::Button, format!("{}{}. {}", if n.read { "" } else { "Unread. " }, n.title, n.body));
                let p = ui.painter();
                let (col, kind) = match n.kind {
                    NoticeKind::Update => (pal.accent, "smart"),
                    NoticeKind::Reminder => (pal.warn, "bell"),
                    NoticeKind::Alert => (pal.coral, "monitor"),
                };
                let c = pos2(rect.left() + 34.0, rect.center().y);
                p.circle_filled(c, 18.0, with_alpha(col, if is_dark() { 38 } else { 26 }));
                glyph(p, kind, c, 20.0, col);
                p.text(pos2(rect.left() + 64.0, rect.top() + 24.0), Align2::LEFT_CENTER, &n.title, FontId::proportional(14.5), pal.text);
                p.text(pos2(rect.left() + 64.0, rect.top() + 48.0), Align2::LEFT_CENTER, trim(&n.body, 120), FontId::proportional(12.5), pal.text_dim);
                p.text(pos2(rect.right() - 16.0, rect.top() + 24.0), Align2::RIGHT_CENTER, ago(n.ts), FontId::proportional(11.5), pal.text_faint);
                if !n.read {
                    p.circle_filled(pos2(rect.left() + 10.0, rect.center().y), 4.0, pal.accent);
                }
                if resp.clicked() {
                    self.p.notices[i].read = true;
                    self.dirty = true;
                    open = n.action.clone();
                }
                ui.add_space(6.0);
            }
        });
        if let Some(a) = open {
            self.open_key(&a);
        }
        let _ = Stroke::NONE;
    }
}

pub fn trim(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n.saturating_sub(1)).collect::<String>())
    }
}
