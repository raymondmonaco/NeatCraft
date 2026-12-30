//! Module pages, the shared scan → results → clean flow used by most tools, Cloud Cleanup and
//! Free Up RAM.

use crate::app::{hover_card, App, Page, Phase, Sort, ToolView};
use crate::fsutil::{self, human_bytes};
use crate::scan::ScanOutput;
use crate::theme::*;
use crate::tools::{Module, ToolId};
use crate::ui_home::{centered_title, trim};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, RichText, Sense, Stroke, StrokeKind};

pub fn kind_color(kind: &str) -> Color32 {
    match kind {
        "Pictures" => Color32::from_rgb(255, 170, 110),
        "Videos" => Color32::from_rgb(255, 110, 140),
        "Audio" => Color32::from_rgb(200, 130, 255),
        "Archives" => Color32::from_rgb(255, 210, 90),
        "Documents" => Color32::from_rgb(110, 170, 255),
        "Applications" => Color32::from_rgb(120, 220, 160),
        _ => Color32::from_rgb(150, 150, 190),
    }
}

fn group_check(ui: &mut egui::Ui, g: &mut crate::scan::Group) -> bool {
    let n = g.items.len();
    let sel = g.items.iter().filter(|i| i.selected).count();
    let mut all = sel == n && n > 0;
    let resp = ui.add(egui::Checkbox::without_text(&mut all).indeterminate(sel > 0 && sel < n));
    name_field(&resp, &format!("Select everything in {}", g.name));
    if resp.clicked() {
        let v = sel < n;
        for it in &mut g.items {
            it.selected = v;
        }
        return true;
    }
    false
}

/// Two-pane results: groups on the left, the chosen group's items on the right.
pub fn results_list(ui: &mut egui::Ui, v: &mut ToolView, _t: Tint) {
    let Some(out) = v.out.as_mut() else { return };
    if out.groups.is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(140.0, 140.0), Sense::hover());
            hero_orb(ui.painter(), r.center(), 46.0, tint((110, 240, 160), (40, 170, 140)), "smart", 0.0);
            ui.label(RichText::new("All clear").size(22.0).strong());
            ui.label(RichText::new(out.message.clone().unwrap_or_else(|| "Nothing needs your attention here.".into())).color(text_dim()));
        });
        return;
    }
    if v.group >= out.groups.len() {
        v.group = 0;
    }
    let h = ui.available_height();
    ui.horizontal_top(|ui| {
        // left: groups
        egui::Frame::new()
            .fill(card_bg())
            .stroke(Stroke::new(1.0_f32, card_border()))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
            ui.set_width(270.0);
            ui.set_height(h - 16.0);
            egui::ScrollArea::vertical().id_salt("groups").auto_shrink([false, false]).show_following(ui, |ui| ui.vertical(|ui| {
                for (gi, g) in out.groups.iter_mut().enumerate() {
                    let active = gi == v.group;
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                    let resp = named_on(resp, egui::WidgetType::SelectableLabel, format!("{}, {}", g.name, count(g.items.len(), "item")), active).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if active {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), with_alpha(accent(), if is_dark() { 48 } else { 26 }));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), subtle_hover());
                    }
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(rect.min + vec2(6.0, 14.0), vec2(24.0, 24.0))));
                    group_check(&mut child, g);
                    let p = ui.painter();
                    p.text(pos2(rect.left() + 36.0, rect.top() + 17.0), Align2::LEFT_CENTER, trim(&g.name, 28), FontId::proportional(13.5), text());
                    let sel = g.items.iter().filter(|i| i.selected).count();
                    p.text(pos2(rect.left() + 36.0, rect.top() + 34.0), Align2::LEFT_CENTER, format!("{} of {} selected", sel, g.items.len()), FontId::proportional(11.0), text_dim());
                    let size = g.size();
                    if size > 0 {
                        p.text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, human_bytes(size), FontId::proportional(12.5), text_dim());
                    }
                    if resp.clicked() {
                        v.group = gi;
                    }
                }
            }));
        });
        ui.add_space(6.0);
        // right: items
        let g = &mut out.groups[v.group];
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                // A long title gives way to the buttons
                let room = (ui.available_width() - 360.0).max(80.0);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(RichText::new(&g.name).size(18.0).strong()).truncate()).on_hover_text(&g.name);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("sort")
                        .selected_text(match v.sort {
                            Sort::Size => "By size",
                            Sort::Name => "By name",
                            Sort::Age => "By age",
                        })
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut v.sort, Sort::Size, "By size");
                            ui.selectable_value(&mut v.sort, Sort::Name, "By name");
                            ui.selectable_value(&mut v.sort, Sort::Age, "By age");
                        }).response.called("Sort by");
                    ui.add(field(&mut v.filter, "Filter").desired_width(140.0));
                    if ui.button("None").clicked() {
                        for it in &mut g.items {
                            it.selected = false;
                        }
                    }
                    if ui.button("All").clicked() {
                        for it in &mut g.items {
                            it.selected = true;
                        }
                    }
                });
            });
            if !g.note.is_empty() {
                ui.label(RichText::new(&g.note).size(12.5).color(text_dim()));
            }
            ui.add_space(4.0);
            match v.sort {
                Sort::Size => g.items.sort_by(|a, b| b.size.cmp(&a.size)),
                Sort::Name => g.items.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase())),
                Sort::Age => g.items.sort_by(|a, b| b.age_days.partial_cmp(&a.age_days).unwrap_or(std::cmp::Ordering::Equal)),
            }
            let f = v.filter.to_lowercase();
            let idx: Vec<usize> = (0..g.items.len()).filter(|i| f.is_empty() || g.items[*i].label.to_lowercase().contains(&f) || g.items[*i].detail.to_lowercase().contains(&f)).collect();
            let row_h = 46.0;
            egui::ScrollArea::vertical().id_salt(("items", v.group)).auto_shrink([false, false]).show_rows_following(ui, row_h, idx.len(), |ui, range| {
                for k in range {
                    let it = &mut g.items[idx[k]];
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h - 4.0), Sense::hover().union(Sense::CLICK));
                    let fill = if it.selected {
                        with_alpha(accent(), if is_dark() { 38 } else { 22 })
                    } else if resp.hovered() {
                        card_hover()
                    } else {
                        card_bg()
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
                    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, card_border()), StrokeKind::Inside);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(rect.min + vec2(8.0, 10.0), vec2(24.0, 24.0))));
                    let tick = child.checkbox(&mut it.selected, "");
                    name_field(&tick, &format!("{}, {}{}", it.label, it.detail, it.warn.as_ref().map(|w| format!(", {w}")).unwrap_or_default()));
                    let p = ui.painter();
                    p.circle_filled(pos2(rect.left() + 44.0, rect.center().y), 9.0, with_alpha(kind_color(&it.kind), 200));
                    let (tag, ink) = tag_colors(warn());
                    let note = it.warn.as_ref().map(|w| p.layout_no_wrap(trim(w, 30), FontId::proportional(11.0), ink));
                    let label_w = (rect.width() - 190.0 - note.as_ref().map_or(0.0, |n| n.size().x + 20.0)).max(80.0);
                    let lg = p.layout_no_wrap(trim(&it.label, (label_w / 7.5) as usize), FontId::proportional(13.5), text());
                    p.galley(pos2(rect.left() + 62.0, rect.top() + 5.0), lg, text());
                    let dg = p.layout_no_wrap(trim(&it.detail, (label_w / 6.3) as usize), FontId::proportional(11.5), text_dim());
                    p.galley(pos2(rect.left() + 62.0, rect.top() + 23.0), dg, text_dim());
                    if it.size > 0 {
                        p.text(pos2(rect.right() - 44.0, rect.center().y), Align2::RIGHT_CENTER, human_bytes(it.size), FontId::proportional(12.5), text_dim());
                    }
                    if let Some(wg) = note {
                        let wr = egui::Rect::from_min_size(pos2(rect.right() - 54.0 - 80.0 - wg.size().x, rect.center().y - 9.0), vec2(wg.size().x + 12.0, 18.0));
                        p.rect_filled(wr, CornerRadius::same(9), tag);
                        p.galley(wr.min + vec2(6.0, 2.5), wg, ink);
                    }
                    if let Some(path) = it.path.clone() {
                        let rr = egui::Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(26.0, 26.0));
                        let r2 = ui.interact(rr, ui.id().with(("reveal", idx[k])), Sense::click());
                        let r2 = named(r2, egui::WidgetType::Button, format!("{}: {}", crate::platform::os().reveal(), it.label)).on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().circle_stroke(rr.center(), 7.0, Stroke::new(1.3_f32, if r2.hovered() { text() } else { text_faint() }));
                        ui.painter().line_segment([rr.center() + vec2(5.0, 5.0), rr.center() + vec2(9.0, 9.0)], Stroke::new(1.3_f32, if r2.hovered() { text() } else { text_faint() }));
                        if r2.on_hover_text(crate::platform::os().reveal()).clicked() {
                            fsutil::reveal(&path);
                        } else if resp.clicked() {
                            it.selected = !it.selected;
                        }
                    } else if resp.clicked() {
                        it.selected = !it.selected;
                    }
                }
            });
        });
    });
}

fn summary_line(out: &ScanOutput) -> String {
    let total = out.total();
    if total > 0 {
        format!("Found {} in {} · {} selected", human_bytes(total), count(out.count(), "item"), human_bytes(out.selected_size()))
    } else {
        format!("Found {} · {} selected", count(out.count(), "item"), out.selected_count())
    }
}

impl App {
    pub fn page_tool(&mut self, ui: &mut egui::Ui, t: ToolId) {
        let ctx = ui.ctx().clone();
        match t {
            ToolId::Monitor => return self.page_monitor(ui),
            ToolId::SpaceLens => return self.page_space_lens(ui),
            ToolId::Vault => return self.page_vault(ui, &ctx),
            ToolId::Weather => return self.page_weather_studio(ui, &ctx),
            ToolId::Intel => return self.page_intel(ui, &ctx),
            ToolId::ScreenClean => return self.page_screen(ui),
            ToolId::FreeRam => return self.page_free_ram(ui),
            ToolId::WindowManager => return self.page_window_manager(ui),
            ToolId::CaptureStudio => return self.page_capture_studio(ui, &ctx),
            ToolId::NetGuard => return self.page_net_guard(ui),
            ToolId::DevPackages => return self.page_dev_packages(ui),
            ToolId::Tasks => return self.page_tasks(ui),
            _ => {}
        }
        let tn = t.tint();
        let time = self.t0.elapsed().as_secs_f32();
        let phase = self.view(t).phase;
        // breadcrumb back to the module
        if let Some(m) = t.module() {
            if back_link(ui, m.name()).clicked() {
                self.page = Page::Module(m);
            }
        }
        match phase {
            Phase::Idle => {
                ui.add_space(ui.available_height() * 0.05);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
                hero_orb(ui.painter(), r.center(), 82.0, tn, t.glyph(), 0.0);
                ui.add_space(10.0);
                centered_title(ui, t.name(), t.blurb());
                ui.add_space(14.0);
                self.tool_options(ui, t);
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    if big_round_button(ui, "Scan", tn, None).clicked() {
                        self.start_scan(t, false);
                    }
                });
            }
            Phase::Scanning | Phase::Cleaning => {
                let (frac, status) = self.view(t).progress();
                ui.add_space(ui.available_height() * 0.05);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
                hero_orb(ui.painter(), r.center(), 80.0, tn, t.glyph(), time * 2.0);
                ring_gauge(ui.painter(), r.center(), 108.0, 4.0, frac, accent());
                ui.add_space(10.0);
                centered_title(ui, if phase == Phase::Scanning { "Scanning…" } else { "Working…" }, &trim(&status, 90));
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    if big_round_button(ui, "Stop", tint((255, 120, 140), (190, 60, 110)), Some(frac)).clicked() {
                        self.stop_job(t);
                    }
                });
            }
            Phase::Results => {
                let line = self.view(t).out.as_ref().map(summary_line).unwrap_or_default();
                let msg = self.view(t).out.as_ref().and_then(|o| o.message.clone());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t.name()).size(24.0).strong());
                    ui.label(RichText::new(line).color(text_dim()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Start Over").clicked() {
                            let v = self.view(t);
                            v.phase = Phase::Idle;
                            v.out = None;
                        }
                    });
                });
                if let Some(m) = msg {
                    ui.label(RichText::new(m).size(12.5).color(warn()));
                }
                ui.add_space(6.0);
                let bottom = 112.0;
                let avail = ui.available_height() - bottom;
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(w, avail.max(120.0)), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                results_list(&mut child, self.view(t), tn);
                let has_groups = self.view(t).out.as_ref().map(|o| !o.groups.is_empty()).unwrap_or(false);
                if has_groups {
                    let (sel, size) = self.view(t).out.as_ref().map(|o| (o.selected_count(), o.selected_size())).unwrap_or((0, 0));
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        if big_round_button(ui, t.action_word(), tn, None).clicked() {
                            if sel == 0 {
                                self.toast("Select something first.");
                            } else {
                                self.start_clean(t);
                            }
                        }
                        ui.label(RichText::new(if size > 0 { format!("{} · {}", count(sel, "item"), human_bytes(size)) } else { format!("{sel} selected") }).color(text_dim()));
                    });
                }
            }
            Phase::Done => {
                let (bytes, items, errors) = self.view(t).clean.as_ref().map(|c| (c.bytes, c.items, c.errors.clone())).unwrap_or_default();
                ui.add_space(ui.available_height() * 0.05);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
                hero_orb(ui.painter(), r.center(), 80.0, tint((110, 240, 160), (40, 170, 140)), t.glyph(), 0.0);
                ui.add_space(10.0);
                let sub = if bytes > 0 { format!("{} done · {} freed", count(items, "item"), human_bytes(bytes)) } else { format!("{} done", count(items, "item")) };
                centered_title(ui, "Done!", &sub);
                if !errors.is_empty() {
                    ui.add_space(8.0);
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(640.0);
                        egui::CollapsingHeader::new(RichText::new(format!("{} couldn't be finished", count(errors.len(), "item"))).color(warn())).show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(140.0).show_following(ui, |ui| {
                                for e in &errors {
                                    ui.label(RichText::new(e).size(12.0).color(text_dim()));
                                }
                            });
                        });
                    });
                }
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    if big_round_button(ui, "Scan Again", tn, None).clicked() {
                        self.start_scan(t, false);
                    }
                });
            }
        }
    }

    fn tool_options(&mut self, ui: &mut egui::Ui, t: ToolId) {
        match t {
            ToolId::Malware => {
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        let w = 3.0 * 190.0 + 16.0;
                        ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                        for (i, name) in crate::malware::MODE_NAMES.iter().enumerate() {
                            let active = self.p.settings.malware_mode as usize == i;
                            let (rect, resp) = hover_card(ui, vec2(190.0, 86.0));
                            let resp = named_on(resp, egui::WidgetType::RadioButton, format!("{name} scan. {}", crate::malware::mode_blurb(i)), active);
                            if active {
                                ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(2.0_f32, readable(t.tint().a)), StrokeKind::Inside);
                            }
                            ui.painter().text(rect.left_top() + vec2(14.0, 18.0), Align2::LEFT_CENTER, format!("{name} scan"), FontId::proportional(14.5), text());
                            let g = ui.painter().layout(crate::malware::mode_blurb(i).to_string(), FontId::proportional(11.5), text_dim(), 166.0);
                            ui.painter().galley(rect.left_top() + vec2(14.0, 34.0), g, text_dim());
                            if resp.clicked() {
                                self.p.settings.malware_mode = i as u8;
                                self.dirty = true;
                            }
                        }
                    });
                });
            }
            ToolId::LargeOld | ToolId::Duplicates => {
                ui.vertical_centered(|ui| {
                    let root = if self.p.settings.large_file_root.is_empty() { crate::platform::os().home_folder().to_string() } else { fsutil::display_path(std::path::Path::new(&self.p.settings.large_file_root)) };
                    ui.horizontal(|ui| {
                        ui.add_space(ui.available_width() / 2.0 - 170.0);
                        ui.label(RichText::new(format!("Looking in {root}")).color(text_dim()));
                        if ui.button("Change…").clicked() {
                            if let Some(p) = choose_folder() {
                                self.p.settings.large_file_root = p;
                                self.dirty = true;
                            }
                        }
                        if !self.p.settings.large_file_root.is_empty() && ui.button("Home").clicked() {
                            self.p.settings.large_file_root.clear();
                            self.dirty = true;
                        }
                    });
                    if t == ToolId::LargeOld {
                        ui.label(RichText::new("Files over 50 MB, grouped as Huge (over 1 GB), Average (500 MB–1 GB) and Small. Nothing is selected for you.").size(12.0).color(text_faint()));
                    }
                });
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ modules

    pub fn page_module(&mut self, ui: &mut egui::Ui, m: Module) {
        let t = m.tint();
        let time = self.t0.elapsed().as_secs_f32();
        let scan_tools = m.scan_tools();
        let busy = scan_tools.iter().any(|x| self.views.get(x).map(|v| matches!(v.phase, Phase::Scanning | Phase::Cleaning)).unwrap_or(false));
        let ready = scan_tools.iter().any(|x| self.views.get(x).map(|v| v.phase == Phase::Results).unwrap_or(false));
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(150.0, 150.0), Sense::hover());
            hero_orb(ui.painter(), r.center(), 50.0, t, m.glyph(), if busy { time * 2.0 } else { 0.0 });
            ui.vertical(|ui| {
                ui.add_space(36.0);
                ui.label(RichText::new(m.name()).size(30.0).strong());
                ui.label(RichText::new(m.blurb()).size(15.0).color(text_dim()));
                let sel: u64 = scan_tools.iter().filter_map(|x| self.views.get(x)).filter_map(|v| v.out.as_ref()).map(|o| o.selected_size()).sum();
                if ready && sel > 0 {
                    ui.label(RichText::new(format!("{} selected to clean across {} tools", human_bytes(sel), scan_tools.len())).color(readable(t.a)));
                }
            });
        });
        ui.add_space(10.0);
        let tools = m.tools();
        let gap = 14.0;
        let cols = ((ui.available_width() + gap) / (260.0 + gap)).floor().clamp(1.0, 4.0) as usize;
        let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut open: Option<ToolId> = None;
        egui::ScrollArea::vertical().max_height(ui.available_height() - 120.0).auto_shrink([false, true]).show_following(ui, |ui| {
            for row in tools.chunks(cols) {
                ui.horizontal(|ui| {
                    for tl in row {
                        let (rect, resp) = hover_card(ui, vec2(w, 132.0));
                        let resp = named(resp, egui::WidgetType::Button, format!("{}. {}", tl.name(), tl.blurb()));
                        let p = ui.painter();
                        let c = pos2(rect.left() + 32.0, rect.top() + 32.0);
                        shaded_disc(p, c, 17.0, tl.tint().a, tl.tint().b);
                        glyph(p, tl.glyph(), c, 19.0, Color32::WHITE);
                        p.text(pos2(rect.left() + 58.0, rect.top() + 32.0), Align2::LEFT_CENTER, tl.name(), FontId::proportional(15.0), text());
                        if scan_tools.contains(tl) {
                            p.text(pos2(rect.right() - 14.0, rect.top() + 32.0), Align2::RIGHT_CENTER, "in Scan", FontId::proportional(11.0), text_faint());
                        }
                        let v = self.views.get(tl);
                        let (line, col) = match v.map(|v| v.phase) {
                            Some(Phase::Scanning) | Some(Phase::Cleaning) => {
                                let (f, s) = v.map(|v| v.progress()).unwrap_or_default();
                                p.rect_filled(egui::Rect::from_min_size(pos2(rect.left() + 16.0, rect.bottom() - 22.0), vec2((w - 32.0) * f, 4.0)), CornerRadius::same(2), t.a);
                                (trim(&s, 40), text_dim())
                            }
                            Some(Phase::Results) => {
                                let o = v.and_then(|v| v.out.as_ref());
                                let s = o.map(|o| if o.total() > 0 { format!("{} found · {} selected", human_bytes(o.total()), human_bytes(o.selected_size())) } else { format!("{} found", count(o.count(), "item")) }).unwrap_or_default();
                                (s, readable(t.a))
                            }
                            Some(Phase::Done) => (v.and_then(|v| v.clean.as_ref()).map(|c| format!("Done · {}", count(c.items, "item"))).unwrap_or_default(), good()),
                            _ => (tl.blurb().to_string(), text_dim()),
                        };
                        let g = p.layout(line, FontId::proportional(12.0), col, w - 32.0);
                        p.galley(pos2(rect.left() + 16.0, rect.top() + 62.0), g, col);
                        if resp.clicked() {
                            open = Some(*tl);
                        }
                        ui.add_space(gap - 8.0);
                    }
                });
                ui.add_space(gap - 4.0);
            }
        });
        if let Some(o) = open {
            self.page = Page::Tool(o);
        }
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            if busy {
                let frac = scan_tools.iter().filter_map(|x| self.views.get(x)).map(|v| if v.job.is_some() { v.progress().0 } else { 1.0 }).sum::<f32>() / scan_tools.len() as f32;
                if big_round_button(ui, "Stop", tint((255, 120, 140), (190, 60, 110)), Some(frac)).clicked() {
                    for x in &scan_tools {
                        self.stop_job(*x);
                    }
                }
            } else if ready {
                if big_round_button(ui, "Run", t, None).clicked() && !self.module_run(m) {
                    self.toast("Nothing is selected. Open a tool to choose what to clean.");
                }
            } else if big_round_button(ui, "Scan", t, None).clicked() {
                self.module_scan(m);
            }
        });
    }

    // ------------------------------------------------------------ Free Up RAM

    pub fn page_free_ram(&mut self, ui: &mut egui::Ui) {
        let t = ToolId::FreeRam.tint();
        let s = self.snap.clone();
        if back_link(ui, Module::Performance.name()).clicked() {
            self.page = Page::Module(Module::Performance);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(280.0, 280.0), Sense::hover());
            let c = r.center();
            let p = ui.painter();
            glow(p, c, 150.0, with_alpha(t.b, 50));
            let frac = s.mem_pct() / 100.0;
            let col = match s.pressure_level {
                4 => bad(),
                2 => warn(),
                _ => good(),
            };
            ring_gauge(p, c, 110.0, 16.0, frac, lerp_color(t.a, col, 0.4));
            p.text(c - vec2(0.0, 14.0), Align2::CENTER_CENTER, format!("{:.0}%", s.mem_pct()), FontId::proportional(40.0), text());
            p.text(c + vec2(0.0, 22.0), Align2::CENTER_CENTER, format!("{} of {}", human_bytes(s.mem_used), human_bytes(s.mem_total)), FontId::proportional(13.0), text_dim());
            p.circle_filled(c + vec2(-40.0, 50.0), 5.0, col);
            p.text(c + vec2(-30.0, 50.0), Align2::LEFT_CENTER, format!("Pressure: {}", s.pressure_name()), FontId::proportional(13.0), text());
            ui.vertical(|ui| {
                ui.add_space(30.0);
                ui.label(RichText::new("Free Up RAM").size(30.0).strong());
                ui.label(RichText::new("Fills spare memory for a moment so the system lets go of cached data, then hands it back to your apps.").color(text_dim()));
                ui.add_space(10.0);
                for (name, v, c) in [
                    ("App memory", s.mem_app, Color32::from_rgb(120, 170, 255)),
                    ("Wired", s.mem_wired, Color32::from_rgb(255, 170, 110)),
                    ("Compressed", s.mem_compressed, Color32::from_rgb(200, 130, 255)),
                    ("Cached files", s.mem_cached, Color32::from_rgb(120, 220, 170)),
                    ("Free", s.mem_free, Color32::from_rgb(170, 170, 190)),
                ] {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.5, c);
                        left_label(ui, 110.0, RichText::new(name).color(text_dim()));
                        usage_bar(ui, 200.0, v as f32 / s.mem_total.max(1) as f32, c);
                        ui.label(human_bytes(v));
                    });
                }
                ui.label(RichText::new(format!("Swap used: {} of {}", human_bytes(s.swap_used), human_bytes(s.swap_total))).color(text_dim()));
                if let Some(b) = self.ram_result {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("Done! {} of memory is free now that wasn't before.", human_bytes(b))).color(good()));
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(ui.available_width() / 2.0 - 46.0);
            let prog = self.ram_job.as_ref().and_then(|j| j.lock().ok().map(|g| g.frac));
            if big_round_button(ui, if prog.is_some() { "Freeing" } else { "Free Up" }, t, prog).clicked() {
                self.start_free_ram();
            }
        });
        ui.add_space(12.0);
        vpanel(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Using the most memory");
            for r in s.top_mem.iter().take(6) {
                ui.horizontal(|ui| {
                    left_label(ui, 260.0, trim(&r.name, 36));
                    usage_bar(ui, 220.0, r.mem as f32 / s.mem_total.max(1) as f32 * 4.0, t.a);
                    ui.label(RichText::new(human_bytes(r.mem)).color(text_dim()));
                });
            }
        });
    }
}

/// Asks the OS for a folder (standard picker). Returns its path.
pub fn choose_folder() -> Option<String> {
    #[cfg(target_os = "macos")]
    let s = fsutil::osascript("POSIX path of (choose folder with prompt \"Choose a folder for NeatCraft to look in\")").ok()?;
    #[cfg(target_os = "windows")]
    let s = fsutil::run(
        "powershell",
        &[
            "-NoProfile",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.FolderBrowserDialog; if ($f.ShowDialog() -eq 'OK') { $f.SelectedPath }",
        ],
    )?;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let s = fsutil::run("zenity", &["--file-selection", "--directory", "--title=Choose a folder for NeatCraft to look in"]).or_else(|| fsutil::run("kdialog", &["--getexistingdirectory", "."]))?;
    let s = s.trim().trim_end_matches('/').trim_end_matches('\\').to_string();
    (!s.is_empty()).then_some(s)
}

/// Asks the OS for one file (standard picker).
pub fn choose_file(prompt: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    let s = fsutil::osascript(&format!("POSIX path of (choose file with prompt \"{prompt}\")")).ok()?;
    #[cfg(target_os = "windows")]
    let s = fsutil::run(
        "powershell",
        &[
            "-NoProfile",
            "-Command",
            &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.OpenFileDialog; $f.Title = '{prompt}'; if ($f.ShowDialog() -eq 'OK') {{ $f.FileName }}"),
        ],
    )?;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let s = fsutil::run("zenity", &["--file-selection", &format!("--title={prompt}")]).or_else(|| fsutil::run("kdialog", &["--getopenfilename", "."]))?;
    let s = s.trim_end_matches(['\r', '\n']);
    (!s.is_empty()).then(|| s.into())
}
