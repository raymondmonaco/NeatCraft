//! Space Lens, Screen Cleaning Mode and Settings.

use crate::app::{App, Page, ScreenClean, SCREEN_CLEAN_SECS, SCREEN_EXIT_HOLD};
use crate::fsutil::{self, human_bytes, now_secs};
use crate::scan::{Action, Item};
use crate::spacelens::{self, Node};
use crate::state::ThemeMode;
use crate::stats::Cat;
use crate::theme::*;
use crate::tools::ToolId;
use crate::ui_home::{centered_title, trim};
use crate::ui_tool::{choose_folder, kind_color};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, RichText, Sense, Stroke};
use std::path::PathBuf;
use std::time::Instant;

fn bubble_color(n: &Node, i: usize) -> Color32 {
    if n.is_dir {
        let palette = [(120, 170, 255), (160, 130, 255), (110, 210, 230), (140, 150, 255), (190, 140, 250)];
        let (r, g, b) = palette[i % palette.len()];
        Color32::from_rgb(r, g, b)
    } else {
        kind_color(fsutil::file_kind(&n.path))
    }
}

impl App {
    // ------------------------------------------------------------ Space Lens

    fn lens_poll(&mut self) {
        if let Some(j) = &self.lens.job {
            let got = j.lock().ok().and_then(|mut g| if g.done { Some(g.root.take()) } else { None });
            if let Some(root) = got {
                self.lens.job = None;
                if let Some(r) = root {
                    self.lens.at = r.path.clone();
                    self.lens.tree = Some(r);
                }
            }
        }
        if let Some((path, j)) = &self.lens.sub_job {
            let got = j.lock().ok().and_then(|mut g| if g.done { Some(g.root.take()) } else { None });
            if let Some(n) = got {
                let path = path.clone();
                self.lens.sub_job = None;
                if let (Some(tree), Some(n)) = (self.lens.tree.as_mut(), n) {
                    if let Some(slot) = spacelens::find_mut(tree, &path) {
                        let (old_size, old_files) = (slot.size, slot.files);
                        *slot = n;
                        // sizes above were already counted; keep them in step if the folder changed
                        let _ = (old_size, old_files);
                    }
                }
                self.lens.at = path;
            }
        }
        if let Some(j) = &self.lens.removing {
            let got = j.lock().ok().and_then(|mut g| if g.done { g.clean.take() } else { None });
            if let Some(c) = got {
                self.lens.removing = None;
                let failed: Vec<String> = c.errors.clone();
                let sel = std::mem::take(&mut self.lens.selected);
                let mut removed = 0u64;
                if let Some(tree) = self.lens.tree.as_mut() {
                    for p in &sel {
                        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        if failed.iter().any(|e| e.contains(&name)) {
                            continue;
                        }
                        removed += spacelens::remove(tree, p);
                    }
                }
                self.p.stats.record(Cat::SpaceLens, c.items, removed.max(c.bytes));
                self.dirty = true;
                if failed.is_empty() {
                    self.toast(format!("Moved {} items to the {} · {}", c.items, crate::platform::os().trash(), human_bytes(removed.max(c.bytes))));
                } else {
                    self.toast(format!("{} items couldn't be moved: {}", failed.len(), trim(&failed[0], 80)));
                }
            }
        }
    }

    pub fn page_space_lens(&mut self, ui: &mut egui::Ui) {
        self.lens_poll();
        let t = ToolId::SpaceLens.tint();
        let time = self.t0.elapsed().as_secs_f32();
        if back_link(ui, crate::tools::Module::Clutter.name()).clicked() {
            self.page = Page::Module(crate::tools::Module::Clutter);
        }
        if let Some(j) = self.lens.job.clone() {
            let (files, bytes, status) = j.lock().map(|g| (g.files, g.bytes, g.status.clone())).unwrap_or_default();
            ui.add_space(40.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
            hero_orb(ui.painter(), r.center(), 80.0, t, "spacelens", time * 2.0);
            centered_title(ui, "Measuring…", &format!("{} files · {} · {}", files, human_bytes(bytes), trim(&status, 60)));
            ui.add_space(16.0);
            ui.vertical_centered(|ui| {
                if big_round_button(ui, "Stop", tint((255, 120, 140), (190, 60, 110)), None).clicked() {
                    if let Ok(mut g) = j.lock() {
                        g.cancel = true;
                    }
                }
            });
            return;
        }
        if self.lens.tree.is_none() {
            ui.add_space(30.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
            hero_orb(ui.painter(), r.center(), 82.0, t, "spacelens", 0.0);
            centered_title(ui, "Space Lens", "See what takes up space as a map of bubbles, then remove what you don't need.");
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    ui.add_space(ui.available_width() / 2.0 - 150.0);
                    ui.label(RichText::new(format!("Folder: {}", fsutil::display_path(&self.lens.root))).color(text_dim()));
                    if ui.button("Change…").clicked() {
                        if let Some(p) = choose_folder() {
                            self.lens.root = PathBuf::from(p);
                        }
                    }
                });
                ui.add_space(16.0);
                if big_round_button(ui, "Scan", t, None).clicked() {
                    self.lens.job = Some(spacelens::spawn(self.lens.root.clone()));
                    self.lens.selected.clear();
                }
            });
            return;
        }
        // breadcrumb
        let root_path = self.lens.tree.as_ref().map(|n| n.path.clone()).unwrap_or_default();
        let at = self.lens.at.clone();
        let mut crumbs: Vec<PathBuf> = vec![];
        let mut c = at.clone();
        loop {
            crumbs.push(c.clone());
            if c == root_path || !c.starts_with(&root_path) {
                break;
            }
            match c.parent() {
                Some(p) => c = p.to_path_buf(),
                None => break,
            }
        }
        crumbs.reverse();
        ui.horizontal(|ui| {
            for (i, p) in crumbs.iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("›").color(text_faint()));
                }
                let name = if i == 0 { fsutil::display_path(p) } else { p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() };
                if ui.add(egui::Button::new(RichText::new(trim(&name, 30)).color(if i + 1 == crumbs.len() { text() } else { text_dim() })).frame(false).min_size(vec2(24.0, 24.0))).clicked() {
                    self.lens.at = p.clone();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("New Scan").clicked() {
                    self.lens.tree = None;
                    self.lens.selected.clear();
                }
            });
        });
        let Some(node) = self.lens.tree.as_ref().and_then(|tr| spacelens::find(tr, &at)).cloned() else {
            self.lens.at = root_path;
            return;
        };
        ui.label(RichText::new(format!("{} · {} files", human_bytes(node.size), node.files)).color(text_dim()));
        ui.add_space(6.0);
        let mut kids: Vec<&Node> = node.children.iter().collect();
        kids.sort_by(|a, b| b.size.cmp(&a.size));
        let shown: Vec<&Node> = kids.iter().take(spacelens::MAX_BUBBLES).copied().collect();
        let avail_h = ui.available_height() - 70.0;
        let mut drill: Option<PathBuf> = None;
        let mut toggle: Option<PathBuf> = None;
        ui.horizontal_top(|ui| {
            // list
            egui::Frame::new()
                .fill(card_bg())
                .stroke(Stroke::new(1.0_f32, card_border()))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                ui.set_width(330.0);
                ui.set_height(avail_h - 16.0);
                egui::ScrollArea::vertical().id_salt("lens_list").auto_shrink([false, false]).show_following(ui, |ui| ui.vertical(|ui| {
                    for (i, k) in kids.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover().union(Sense::CLICK));
                        let selected = self.lens.selected.contains(&k.path);
                        let hovered = self.lens.hover.as_ref() == Some(&k.path) || resp.hovered();
                        if selected {
                            ui.painter().rect_filled(rect, CornerRadius::same(7), with_alpha(accent(), if is_dark() { 55 } else { 28 }));
                        } else if hovered {
                            ui.painter().rect_filled(rect, CornerRadius::same(7), subtle_hover());
                        }
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(rect.min + vec2(4.0, 6.0), vec2(22.0, 22.0))));
                        let mut s = selected;
                        let tick = child.checkbox(&mut s, "");
                        name_field(&tick, &format!("{}, {}", k.name, human_bytes(k.size)));
                        if tick.changed() {
                            toggle = Some(k.path.clone());
                        }
                        let p = ui.painter();
                        p.circle_filled(pos2(rect.left() + 36.0, rect.center().y), 6.0, bubble_color(k, i));
                        p.text(pos2(rect.left() + 48.0, rect.center().y), Align2::LEFT_CENTER, trim(&k.name, 24), FontId::proportional(13.0), text());
                        p.text(pos2(rect.right() - 32.0, rect.center().y), Align2::RIGHT_CENTER, human_bytes(k.size), FontId::proportional(12.0), text_dim());
                        if k.is_dir {
                            let or = egui::Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(26.0, 26.0));
                            let o = ui.interact(or, ui.id().with(("open", &k.path)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            let o = named(o, egui::WidgetType::Button, format!("Open {}", k.name)).on_hover_text("Open folder");
                            if o.hovered() {
                                ui.painter().rect_filled(or, CornerRadius::same(5), subtle_hover());
                            }
                            ui.painter().text(or.center(), Align2::CENTER_CENTER, "›", FontId::proportional(18.0), text_dim());
                            if o.clicked() {
                                drill = Some(k.path.clone());
                            }
                        }
                        if resp.hovered() {
                            self.lens.hover = Some(k.path.clone());
                        }
                        if resp.double_clicked() && k.is_dir {
                            drill = Some(k.path.clone());
                        } else if resp.clicked() {
                            toggle = Some(k.path.clone());
                        }
                    }
                    if kids.is_empty() {
                        ui.label(RichText::new("This folder is empty.").color(text_dim()));
                    }
                }));
            });
            ui.add_space(8.0);
            // bubbles
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), avail_h), Sense::hover());
            let center = rect.center();
            let scale = rect.width().min(rect.height()) * 0.46;
            let sizes: Vec<u64> = shown.iter().map(|n| n.size.max(1)).collect();
            let packed = spacelens::pack(&sizes);
            let p = ui.painter().clone();
            glow(&p, center, scale * 1.2, with_alpha(t.b, 30));
            let mut any_hover = false;
            for (i, (n, (x, y, r))) in shown.iter().zip(packed.iter()).enumerate() {
                let c = center + vec2(*x, *y) * scale;
                let rr = (*r * scale).max(6.0);
                let col = bubble_color(n, i);
                let selected = self.lens.selected.contains(&n.path);
                let id = ui.id().with(("bubble", &n.path));
                let resp = ui.interact(egui::Rect::from_center_size(c, vec2(rr * 1.6, rr * 1.6)), id, Sense::hover().union(Sense::CLICK));
                let hovered = resp.hovered() || self.lens.hover.as_ref() == Some(&n.path);
                if resp.hovered() {
                    any_hover = true;
                    self.lens.hover = Some(n.path.clone());
                }
                shaded_disc(&p, c, rr, lerp_color(col, Color32::WHITE, if hovered { 0.35 } else { 0.15 }), lerp_color(col, Color32::BLACK, 0.35));
                if selected {
                    p.circle_stroke(c, rr + 2.0, Stroke::new(3.0_f32, Color32::WHITE));
                }
                if rr > 26.0 {
                    p.text(c - vec2(0.0, 7.0), Align2::CENTER_CENTER, trim(&n.name, ((rr / 4.0) as usize).max(4)), FontId::proportional((rr / 4.5).clamp(10.0, 15.0)), Color32::WHITE);
                    p.text(c + vec2(0.0, 9.0), Align2::CENTER_CENTER, human_bytes(n.size), FontId::proportional((rr / 5.5).clamp(9.0, 13.0)), with_alpha(Color32::WHITE, 200));
                }
                let resp = resp.on_hover_text(format!("{}\n{}{}", n.name, human_bytes(n.size), if n.is_dir { " · double-click to open" } else { "" }));
                if resp.double_clicked() && n.is_dir {
                    drill = Some(n.path.clone());
                } else if resp.clicked() {
                    toggle = Some(n.path.clone());
                }
            }
            if kids.len() > shown.len() {
                let rest: u64 = kids.iter().skip(shown.len()).map(|n| n.size).sum();
                p.text(rect.right_bottom() - vec2(8.0, 8.0), Align2::RIGHT_BOTTOM, format!("+{} smaller items · {}", kids.len() - shown.len(), human_bytes(rest)), FontId::proportional(11.5), text_faint());
            }
            if !any_hover && !ui.rect_contains_pointer(rect) {
                // keep list hover only while pointer is over the list
            }
        });
        if let Some(pth) = toggle {
            if let Some(i) = self.lens.selected.iter().position(|x| *x == pth) {
                self.lens.selected.remove(i);
            } else {
                self.lens.selected.push(pth);
            }
        }
        if let Some(d) = drill {
            let partial = self.lens.tree.as_ref().and_then(|tr| spacelens::find(tr, &d)).map(|n| n.partial).unwrap_or(false);
            if partial && self.lens.sub_job.is_none() {
                self.lens.sub_job = Some((d.clone(), spacelens::spawn(d)));
            } else {
                self.lens.at = d;
            }
        }
        // bottom bar
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let sel_size: u64 = self.lens.selected.iter().filter_map(|p| self.lens.tree.as_ref().and_then(|tr| spacelens::find(tr, p))).map(|n| n.size).sum();
            if let Some((p, _)) = &self.lens.sub_job {
                ui.spinner();
                ui.label(RichText::new(format!("Opening {}…", trim(&p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), 30))).color(text_dim()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let busy = self.lens.removing.is_some();
                if busy {
                    ui.spinner();
                } else if pill_button(ui, &format!("Move to {}", crate::platform::os().trash()), t).clicked() {
                    if self.lens.selected.is_empty() {
                        self.toast("Select bubbles or rows first.");
                    } else {
                        let items: Vec<Item> = self
                            .lens
                            .selected
                            .iter()
                            .map(|p| {
                                let size = self.lens.tree.as_ref().and_then(|tr| spacelens::find(tr, p)).map(|n| n.size).unwrap_or(0);
                                Item::file(p.clone(), size, Action::Trash, true)
                            })
                            .collect();
                        self.lens.removing = Some(crate::scan::spawn_clean(items));
                    }
                }
                ui.label(RichText::new(format!("{} selected · {}", self.lens.selected.len(), human_bytes(sel_size))).color(text_dim()));
                if !self.lens.selected.is_empty() && ui.button("Clear").clicked() {
                    self.lens.selected.clear();
                }
            });
        });
        if !ui.ui_contains_pointer() {
            self.lens.hover = None;
        }
    }

    // ------------------------------------------------------------ Screen Cleaning Mode

    pub fn page_screen(&mut self, ui: &mut egui::Ui) {
        let t = ToolId::ScreenClean.tint();
        ui.add_space(30.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 240.0), Sense::hover());
        hero_orb(ui.painter(), r.center(), 84.0, t, "screen", 0.0);
        centered_title(ui, "Screen Cleaning Mode", "Covers the screen and ignores clicks and typing for two minutes so you can wipe your display and keyboard.");
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(format!("To finish early, hold {} for half a second.", crate::platform::os().exit_keys())).color(text_dim()));
            if let Some(ts) = self.p.last_screen_clean {
                ui.label(RichText::new(format!("Last cleaned {}", crate::ui_home::ago(ts))).size(12.0).color(text_faint()));
            }
            ui.add_space(18.0);
            if big_round_button(ui, "Start", t, None).clicked() {
                self.screen = Some(ScreenClean { start: Instant::now(), held: None });
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        });
    }

    pub fn screen_clean_overlay(&mut self, ctx: &egui::Context) {
        let Some(sc) = self.screen.as_mut() else { return };
        let elapsed = sc.start.elapsed().as_secs_f32();
        let holding = ctx.input(|i| crate::platform::os().exit_modifier(&i.modifiers) && i.key_down(egui::Key::Escape));
        if holding {
            if sc.held.is_none() {
                sc.held = Some(Instant::now());
            }
        } else {
            sc.held = None;
        }
        let hold = sc.held.map(|h| h.elapsed().as_secs_f32()).unwrap_or(0.0);
        let finished = elapsed >= SCREEN_CLEAN_SECS || hold >= SCREEN_EXIT_HOLD;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(6, 5, 12))).show(ctx, |ui| {
            let rect = ui.max_rect();
            // swallow every click
            ui.interact(rect, ui.id().with("screen_block"), Sense::click_and_drag());
            let c = rect.center();
            let p = ui.painter();
            let left = (SCREEN_CLEAN_SECS - elapsed).max(0.0);
            glow(p, c, 260.0, with_alpha(Color32::from_rgb(70, 120, 255), 26));
            ring_gauge(p, c, 120.0, 5.0, left / SCREEN_CLEAN_SECS, with_alpha(Color32::WHITE, 160));
            let secs = left.ceil() as u32;
            p.text(c, Align2::CENTER_CENTER, format!("{:02}:{:02}", secs / 60, secs % 60), FontId::proportional(54.0), with_alpha(Color32::WHITE, 230));
            p.text(c + vec2(0.0, 170.0), Align2::CENTER_CENTER, "Screen cleaning in progress · clicks and keys are ignored", FontId::proportional(16.0), with_alpha(Color32::WHITE, 150));
            p.text(c + vec2(0.0, 196.0), Align2::CENTER_CENTER, format!("Hold {} to finish early", crate::platform::os().exit_keys()), FontId::proportional(13.0), with_alpha(Color32::WHITE, 100));
            if hold > 0.0 {
                ring_gauge(p, c, 134.0, 3.0, (hold / SCREEN_EXIT_HOLD).min(1.0), good());
            }
        });
        if finished {
            self.screen = None;
            self.p.last_screen_clean = Some(now_secs());
            self.dirty = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            self.toast("Screen cleaning finished.");
        }
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ Settings

    pub fn page_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Settings").size(30.0).strong());
        ui.add_space(8.0);
        let before = serde_json::to_string(&self.p.settings).unwrap_or_default();
        let icon_id = self.app_icon.as_ref().map(|t| t.id());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_following(ui, |ui| {
            let w = (ui.available_width() - 30.0).min(820.0);
            let s = &mut self.p.settings;
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Appearance");
                ui.label(RichText::new("You can also switch between light and dark from the top bar.").color(text_dim()));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.theme_mode, ThemeMode::Light, "ArtCraft Light (Default)");
                    ui.add_space(12.0);
                    ui.radio_value(&mut s.theme_mode, ThemeMode::Dark, "ArtCraft Dark");
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Studio accent:").color(text_dim()));
                    for (name, rgb) in [
                        ("Cobalt", [55u8, 142, 240]),
                        ("Emerald", [36, 174, 132]),
                        ("Amber", [224, 146, 36]),
                        ("Violet", [124, 96, 238]),
                        ("Coral", [228, 92, 74]),
                    ] {
                        let sel = s.theme_accent == rgb;
                        if ui.selectable_label(sel, name).clicked() {
                            s.theme_accent = rgb;
                            crate::theme::set_accent(rgb);
                        }
                    }
                    if ui.color_edit_button_srgb(&mut s.theme_accent).called("Your own accent color").changed() {
                        crate::theme::set_accent(s.theme_accent);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Text size:").color(text_dim()));
                    for pct in [90, 100, 110, 125, 150] {
                        let size = pct as f32 / 100.0;
                        if ui.selectable_label((s.text_size - size).abs() < 0.01, format!("{pct}%")).clicked() {
                            s.text_size = size;
                        }
                    }
                });
                ui.checkbox(&mut s.reduce_motion, "Reduce motion").on_hover_text("Leaves out animations that only decorate, such as drifting wind lines and glides on the map.");
            });
            ui.add_space(10.0);
            let mut export_profile = false;
            let mut import_profile = false;
            let mut apply_preset: Option<&str> = None;
            let mut pick_sync_folder = false;
            let mut do_sync_now = false;
            let mut set_detected_sync: Option<String> = None;
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Sync Between Your Computers");
                ui.label(RichText::new("Keeps your theme, saved weather locations (up to 2,000), tasks, network rules, battery history and encrypted Password Vault the same on every computer that uses this folder.").size(12.0).color(text_dim()));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let cur = if s.cross_sync_folder.is_empty() { "Not configured".into() } else { fsutil::display_path(std::path::Path::new(&s.cross_sync_folder)) };
                    ui.label(RichText::new(format!("Sync folder: {cur}")).strong());
                    if ui.button("Choose Folder…").clicked() {
                        pick_sync_folder = true;
                    }
                    if !s.cross_sync_folder.is_empty() && action_button(ui, "Sync Now", true).clicked() {
                        do_sync_now = true;
                    }
                    ui.checkbox(&mut s.cross_sync_auto, "Auto-sync on startup & save");
                });
                let detected = crate::sync::detect_sync_folders();
                if !detected.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Detected cloud folders:").size(11.5).color(text_faint()));
                        for d in detected {
                            if ui.button(format!("Use {}", d.provider)).clicked() {
                                set_detected_sync = Some(d.path.to_string_lossy().to_string());
                            }
                        }
                    });
                }
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Profiles, Import/Export & Automation");
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Active profile: {}", s.active_profile)).strong());
                    for prof in ["Default", "Work / Focused", "Performance / Clean"] {
                        if ui.selectable_label(s.active_profile == prof, prof).clicked() {
                            apply_preset = Some(prof);
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Export Profile JSON…").clicked() {
                        export_profile = true;
                    }
                    if ui.button("Import Profile JSON…").clicked() {
                        import_profile = true;
                    }
                    ui.label(RichText::new(crate::platform::os().drop_hint()).size(11.5).color(text_faint()));
                });
                ui.add_space(4.0);
                ui.label(RichText::new("CLI / URL Scheme Automation: neatcraft --cmd snap:left | snap:max | capture:area | report   or   neatcraft://snap/left").size(11.5).color(text_dim()));
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Shortcuts");
                ui.label(RichText::new("Remappable shortcut bindings used across Window Manager, Capture Studio and Quick Tasks.").size(12.0).color(text_dim()));
                for sc in &mut s.shortcuts {
                    ui.horizontal(|ui| {
                        let on = ui.checkbox(&mut sc.enabled, "");
                        name_field(&on, &format!("{} shortcut", sc.label));
                        left_label(ui, 210.0, RichText::new(&sc.label).size(12.0));
                        ui.add(field(&mut sc.keys, "").named(&format!("Keys for {}", sc.label)).desired_width(150.0));
                        ui.label(RichText::new(&sc.action).size(11.0).color(text_faint()));
                    });
                }
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Smart Care");
                ui.label(RichText::new("Choose what one click of Smart Care checks.").color(text_dim()));
                ui.checkbox(&mut s.smart_care_cleanup, "Cleanup: system junk");
                ui.checkbox(&mut s.smart_care_protection, "Protection: quick malware scan");
                ui.checkbox(&mut s.smart_care_performance, "Performance: maintenance tasks and startup items");
                ui.checkbox(&mut s.smart_care_applications, "Applications: app updates");
                ui.checkbox(&mut s.smart_care_clutter, "Clutter: duplicate downloads and large files");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.smart_care_reminder, "Remind me to run Smart Care every");
                    egui::ComboBox::from_id_salt("rem").selected_text(format!("{} days", s.smart_care_reminder_days)).show_ui(ui, |ui| {
                        for d in [3u32, 7, 14, 30] {
                            ui.selectable_value(&mut s.smart_care_reminder_days, d, format!("{d} days"));
                        }
                    }).response.called("Days between reminders");
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.screen_clean_reminder, "Remind me to clean my screen every");
                    egui::ComboBox::from_id_salt("srem").selected_text(format!("{} days", s.screen_clean_reminder_days)).show_ui(ui, |ui| {
                        for d in [7u32, 14, 30] {
                            ui.selectable_value(&mut s.screen_clean_reminder_days, d, format!("{d} days"));
                        }
                    }).response.called("Days between screen cleaning reminders");
                });
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, &if crate::platform::os().has_bar() { format!("{} and monitor", crate::platform::os().bar_title()) } else { "Monitor".to_string() });
                if crate::platform::os().has_bar() {
                    ui.checkbox(&mut s.menu_bar_enabled, format!("Show NeatCraft in the {}", crate::platform::os().bar()));
                }
                ui.checkbox(&mut s.core_style_split, "Color performance and efficiency cores differently");
                ui.horizontal(|ui| {
                    ui.label("Performance cores");
                    ui.color_edit_button_srgb(&mut s.perf_core_color).called("Performance core color");
                    ui.add_space(10.0);
                    ui.label("Efficiency cores");
                    ui.color_edit_button_srgb(&mut s.eff_core_color).called("Efficiency core color");
                });
                ui.horizontal(|ui| {
                    ui.label("Temperatures in");
                    ui.radio_value(&mut s.weather_use_f, false, "°C");
                    ui.radio_value(&mut s.weather_use_f, true, "°F");
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.clock_24h, "24-hour clock");
                    ui.checkbox(&mut s.clock_seconds, "Show seconds");
                    ui.checkbox(&mut s.clock_show_date, "Show date");
                });
            });
            ui.add_space(10.0);
            let mut open_bar = false;
            let mut open_rules = false;
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Alerts");
                ui.label(RichText::new("Low disk, heavy memory, high CPU, dropped connections, public IP changes and more are rules you can change. Temperatures have no built-in warnings: add your own rule if you want one.").color(text_dim()));
                ui.horizontal(|ui| {
                    if ui.button("Edit Rules…").clicked() {
                        open_rules = true;
                    }
                    if crate::platform::os().has_bar() && ui.button(format!("Customize {}…", crate::platform::os().bar_title())).clicked() {
                        open_bar = true;
                    }
                });
            });
            ui.add_space(10.0);
            let mut reset_stats = false;
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "Your data");
                ui.label(RichText::new(format!("Settings and activity are kept on this {} in {}.", crate::platform::os().computer(), fsutil::display_path(&crate::state::Persisted::path()))).color(text_dim()));
                ui.label(RichText::new("NeatCraft asks the internet only for weather, your public IP address, app updates, and zero-knowledge k-anonymity password breach prefix checks.").color(text_dim()));
                ui.horizontal(|ui| {
                    if ui.button(crate::platform::os().reveal()).clicked() {
                        fsutil::reveal(&crate::state::Persisted::path());
                    }
                    if ui.button("Reset My Activity").clicked() {
                        reset_stats = true;
                    }
                });
            });
            ui.add_space(10.0);
            let mut print_full_report = false;
            let mut check_updates = false;
            vpanel(ui, |ui| {
                ui.set_width(w);
                section_title(ui, "About & Reports");
                ui.horizontal(|ui| {
                    if let Some(tex_id) = icon_id {
                        let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                        ui.painter().image(
                            tex_id,
                            r,
                            egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.add_space(6.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new("NeatCraft").size(16.0).strong());
                        ui.label(RichText::new(format!("Version {} · Part of the ArtCraft suite", env!("CARGO_PKG_VERSION"))).color(text_dim()));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Print Full System Report…").clicked() {
                            print_full_report = true;
                        }
                        if ui.button("Check for Updates").clicked() {
                            check_updates = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.checkbox(&mut self.p.settings.auto_update_check, "Check for NeatCraft updates automatically (NeatCraft always asks before downloading)");
                if let Some((line, col)) = self.update_summary() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(line).size(12.0).color(col));
                }
            });
            if let Some(dir) = set_detected_sync {
                self.p.settings.cross_sync_folder = dir.clone();
                match crate::sync::sync_now(&mut self.p, std::path::Path::new(&dir)) {
                    Ok(rep) => {
                        self.dirty = true;
                        self.toast(format!("Cross-device sync active ({} locations, {} tasks merged{}).", rep.merged_locations, rep.merged_tasks, match &rep.vault_problem { Some(p) => format!(". {p}"), None if rep.vault_synced => ", Vault synced".into(), None => String::new() }));
                    }
                    Err(e) => self.toast(e),
                }
            }
            if pick_sync_folder {
                if let Some(dir) = choose_folder() {
                    self.p.settings.cross_sync_folder = dir.clone();
                    match crate::sync::sync_now(&mut self.p, std::path::Path::new(&dir)) {
                        Ok(rep) => {
                            self.dirty = true;
                            self.toast(format!("Synced with {} ({} locations, {} tasks merged).", if rep.peer_os.is_some() { "your other computer" } else { "the shared folder" }, rep.merged_locations, rep.merged_tasks));
                        }
                        Err(e) => self.toast(e),
                    }
                }
            }
            if do_sync_now && !self.p.settings.cross_sync_folder.trim().is_empty() {
                let dir = self.p.settings.cross_sync_folder.clone();
                match crate::sync::sync_now(&mut self.p, std::path::Path::new(&dir)) {
                    Ok(rep) => {
                        crate::theme::set_accent(self.p.settings.theme_accent);
                        self.dirty = true;
                        self.toast(format!("Synced across devices ({} locations, {} tasks merged{}).", rep.merged_locations, rep.merged_tasks, match &rep.vault_problem { Some(p) => format!(". {p}"), None if rep.vault_synced => ", Vault synced".into(), None => String::new() }));
                    }
                    Err(e) => self.toast(e),
                }
            }
            if let Some(prof) = apply_preset {
                self.p.settings.active_profile = prof.into();
                match prof {
                    "Work / Focused" => {
                        self.p.settings.net_silent_mode = true;
                        self.p.settings.smart_care_reminder = false;
                    }
                    "Performance / Clean" => {
                        self.p.settings.net_silent_mode = false;
                        self.p.settings.smart_care_reminder = true;
                        self.p.settings.smart_care_reminder_days = 7;
                    }
                    _ => {}
                }
                self.dirty = true;
                self.toast(format!("Switched to {prof} profile."));
            }
            if export_profile {
                match self.p.export_profile_json() {
                    Ok(json) => {
                        let dst = crate::platform::desktop_dir().join("NeatCraft-Profile.json");
                        if std::fs::write(&dst, json).is_ok() {
                            self.toast(format!("Exported profile to {}", fsutil::display_path(&dst)));
                            fsutil::reveal(&dst);
                        }
                    }
                    Err(e) => self.toast(e),
                }
            }
            if import_profile {
                let src = crate::platform::desktop_dir().join("NeatCraft-Profile.json");
                match std::fs::read_to_string(&src) {
                    Ok(raw) => match self.p.import_profile_json(&raw) {
                        Ok(()) => {
                            crate::theme::set_accent(self.p.settings.theme_accent);
                            self.dirty = true;
                            self.toast("Imported NeatCraft-Profile.json from your desktop.");
                        }
                        Err(e) => self.toast(e),
                    },
                    Err(_) => self.toast("Place a NeatCraft-Profile.json on your Desktop or drag & drop any .json profile onto the window."),
                }
            }
            if print_full_report {
                match crate::reports::save_and_open_report(
                    crate::reports::ReportKind::FullHealth,
                    &self.snap,
                    &self.p.battery_history,
                ) {
                    Ok(p) => self.toast(format!("Report opened: {}", fsutil::display_path(&p))),
                    Err(e) => self.toast(e),
                }
            }
            if check_updates {
                self.show_update();
            }
            if open_rules {
                self.page = Page::Tool(ToolId::Monitor);
                self.mon_tab = crate::app::MonTab::Rules;
            }
            if open_bar {
                self.page = Page::Tool(ToolId::Monitor);
                self.mon_tab = crate::app::MonTab::MenuBar;
            }
            if reset_stats {
                self.p.stats = Default::default();
                self.dirty = true;
                self.toast("My Activity was reset.");
            }
        });
        let after = serde_json::to_string(&self.p.settings).unwrap_or_default();
        if before != after {
            self.dirty = true;
        }
    }
}
