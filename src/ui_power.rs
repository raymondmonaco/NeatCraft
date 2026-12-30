//! Power-user ArtCraft screens for NeatCraft:
//! - Window Manager & Switcher
//! - Capture Studio + Pinned Floating Screenshots
//! - Network Guard & Outgoing Connection Inspector
//! - Dev & Packages Manager (Homebrew / App Slimming)
//! - Quick Tasks & Checklists

use crate::app::{App, Page};
use crate::capture_studio::{self, Annotation, BackdropPreset, CaptureMode, PinnedShot, ToolKind};
use crate::dev_pkg;
use crate::fsutil::{self, human_bytes, now_secs};
use crate::net_audit;
use crate::state::{NetRule, SubTask};
use crate::tasks::{self, TaskFilter, TaskViewMode};
use crate::theme::*;
use crate::tools::Module;
use crate::ui_home::trim;
use crate::windows_mgr::{self, SnapLayout};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind};
use std::path::PathBuf;

fn snap_mini_button(ui: &mut egui::Ui, label: &str, fill_frac: Rect) -> egui::Response {
    let p = pal();
    let (r, resp) = ui.allocate_exact_size(vec2(88.0, 56.0), Sense::click());
    let resp = named(resp, egui::WidgetType::Button, label);
    let bg = if resp.hovered() { p.card_hover } else { p.well };
    let border = if resp.hovered() { p.accent } else { p.card_border };
    ui.painter().rect_filled(r, CornerRadius::same(5), bg);
    ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(1.0_f32, border), StrokeKind::Inside);
    // Mini monitor frame
    let mon = Rect::from_min_size(pos2(r.left() + 18.0, r.top() + 7.0), vec2(52.0, 28.0));
    ui.painter().rect_filled(mon, CornerRadius::same(2), with_alpha(p.track, 160));
    let sub = Rect::from_min_max(
        pos2(mon.left() + mon.width() * fill_frac.left(), mon.top() + mon.height() * fill_frac.top()),
        pos2(mon.left() + mon.width() * fill_frac.right(), mon.top() + mon.height() * fill_frac.bottom()),
    )
    .shrink(1.0);
    ui.painter().rect_filled(sub, CornerRadius::same(2), if resp.hovered() { p.accent } else { with_alpha(p.accent, 210) });
    ui.painter().text(pos2(r.center().x, r.bottom() - 10.0), Align2::CENTER_CENTER, label, FontId::proportional(11.0), p.text);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

impl App {
    // ------------------------------------------------------------ 1. Window Manager & Switcher

    pub fn page_window_manager(&mut self, ui: &mut egui::Ui) {
        if self.win_mgr.displays.is_empty() {
            self.win_mgr.displays = windows_mgr::list_displays();
        }
        if self.win_mgr.last_refresh.elapsed().as_secs() > 15 && self.win_mgr.windows.is_empty() && self.shot.is_none() {
            self.win_mgr.last_refresh = std::time::Instant::now();
            match windows_mgr::list_open_windows(&self.p.settings.app_exceptions) {
                Ok(w) => self.win_mgr.windows = w,
                Err(e) => self.win_mgr.status_msg = e,
            }
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new("Window Manager").size(26.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Refresh Windows", true).clicked() {
                    self.win_mgr.displays = windows_mgr::list_displays();
                    self.win_mgr.last_refresh = std::time::Instant::now();
                    match windows_mgr::list_open_windows(&self.p.settings.app_exceptions) {
                        Ok(w) => {
                            self.win_mgr.status_msg = format!("Found {} windows across {} display(s).", w.len(), self.win_mgr.displays.len());
                            self.win_mgr.windows = w;
                        }
                        Err(e) => self.win_mgr.status_msg = e,
                    }
                }
                if action_button(ui, "Tile Columns", false).clicked() {
                    match windows_mgr::auto_tile(&mut self.win_mgr, false) {
                        Ok(m) => self.toast(m),
                        Err(e) => self.win_mgr.status_msg = e,
                    }
                }
                if action_button(ui, "Tile Rows", false).clicked() {
                    match windows_mgr::auto_tile(&mut self.win_mgr, true) {
                        Ok(m) => self.toast(m),
                        Err(e) => self.win_mgr.status_msg = e,
                    }
                }
            });
        });
        ui.label(RichText::new("Snap windows into halves, quarters, thirds or ninths, auto-tile, send across displays, and switch or close open windows.").size(12.5).color(text_dim()));
        if !self.win_mgr.status_msg.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(&self.win_mgr.status_msg).size(12.0).color(if self.win_mgr.status_msg.contains("Accessibility") { warn() } else { text_dim() }));
        }
        ui.add_space(8.0);

        egui::ScrollArea::vertical().id_salt("win_mgr_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            // Snap layout presets
            vpanel(ui, |ui| {
                fill_width(ui);
                ui.horizontal(|ui| {
                    section_title(ui, "Snap & Layout Grid");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::DragValue::new(&mut self.win_mgr.gap_px).range(0..=32).suffix(" px gap")).called("Gap between windows");
                        ui.checkbox(&mut self.win_mgr.show_ninths, "Show Sixths & Ninths");
                        if ui.button("Restore Previous").clicked() {
                            match windows_mgr::restore_window(&mut self.win_mgr) {
                                Ok(m) => self.toast(m),
                                Err(e) => self.win_mgr.status_msg = e,
                            }
                        }
                    });
                });
                let presets: &[(&str, SnapLayout, Rect)] = &[
                    ("Left Half", SnapLayout::LeftHalf, Rect::from_min_max(pos2(0.0, 0.0), pos2(0.5, 1.0))),
                    ("Right Half", SnapLayout::RightHalf, Rect::from_min_max(pos2(0.5, 0.0), pos2(1.0, 1.0))),
                    ("Top Half", SnapLayout::TopHalf, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 0.5))),
                    ("Bottom Half", SnapLayout::BottomHalf, Rect::from_min_max(pos2(0.0, 0.5), pos2(1.0, 1.0))),
                    ("Maximize", SnapLayout::Maximize, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
                    ("Almost Max", SnapLayout::AlmostMaximize, Rect::from_min_max(pos2(0.06, 0.06), pos2(0.94, 0.94))),
                    ("Center", SnapLayout::Center, Rect::from_min_max(pos2(0.16, 0.12), pos2(0.84, 0.88))),
                    ("Top Left", SnapLayout::TopLeft, Rect::from_min_max(pos2(0.0, 0.0), pos2(0.5, 0.5))),
                    ("Top Right", SnapLayout::TopRight, Rect::from_min_max(pos2(0.5, 0.0), pos2(1.0, 0.5))),
                    ("Bottom Left", SnapLayout::BottomLeft, Rect::from_min_max(pos2(0.0, 0.5), pos2(0.5, 1.0))),
                    ("Bottom Right", SnapLayout::BottomRight, Rect::from_min_max(pos2(0.5, 0.5), pos2(1.0, 1.0))),
                    ("Left 1/3", SnapLayout::LeftThird, Rect::from_min_max(pos2(0.0, 0.0), pos2(0.33, 1.0))),
                    ("Center 1/3", SnapLayout::CenterThird, Rect::from_min_max(pos2(0.33, 0.0), pos2(0.67, 1.0))),
                    ("Right 1/3", SnapLayout::RightThird, Rect::from_min_max(pos2(0.67, 0.0), pos2(1.0, 1.0))),
                    ("First 2/3", SnapLayout::FirstTwoThirds, Rect::from_min_max(pos2(0.0, 0.0), pos2(0.67, 1.0))),
                    ("Last 2/3", SnapLayout::LastTwoThirds, Rect::from_min_max(pos2(0.33, 0.0), pos2(1.0, 1.0))),
                ];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    for &(lbl, lay, frac) in presets {
                        if snap_mini_button(ui, lbl, frac).clicked() {
                            match windows_mgr::apply_snap(&mut self.win_mgr, lay, None) {
                                Ok(m) => self.toast(m),
                                Err(e) => self.win_mgr.status_msg = e,
                            }
                        }
                    }
                });
                if self.win_mgr.show_ninths {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for idx in 0..6u8 {
                            if ui.button(format!("Sixth {}", idx + 1)).clicked() {
                                match windows_mgr::apply_snap(&mut self.win_mgr, SnapLayout::Sixth(idx), None) {
                                    Ok(m) => self.toast(m),
                                    Err(e) => self.win_mgr.status_msg = e,
                                }
                            }
                        }
                        ui.separator();
                        for idx in 0..9u8 {
                            if ui.button(format!("Ninth {}", idx + 1)).clicked() {
                                match windows_mgr::apply_snap(&mut self.win_mgr, SnapLayout::Ninth(idx), None) {
                                    Ok(m) => self.toast(m),
                                    Err(e) => self.win_mgr.status_msg = e,
                                }
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Nudge & Display:").size(12.0).color(text_dim()));
                    for (lbl, dx, dy, dw, dh) in [
                        ("← Nudge", -40, 0, 0, 0),
                        ("→ Nudge", 40, 0, 0, 0),
                        ("↑ Nudge", 0, -40, 0, 0),
                        ("↓ Nudge", 0, 40, 0, 0),
                        ("+ Larger", -20, -15, 40, 30),
                        ("− Smaller", 20, 15, -40, -30),
                    ] {
                        if ui.button(lbl).clicked() {
                            match windows_mgr::nudge_window(&mut self.win_mgr, dx, dy, dw, dh) {
                                Ok(m) => self.toast(m),
                                Err(e) => self.win_mgr.status_msg = e,
                            }
                        }
                    }
                    ui.separator();
                    if ui.button("◀ Prev Display").clicked() {
                        match windows_mgr::move_to_display(&mut self.win_mgr, -1) {
                            Ok(m) => self.toast(m),
                            Err(e) => self.win_mgr.status_msg = e,
                        }
                    }
                    if ui.button("Next Display ▶").clicked() {
                        match windows_mgr::move_to_display(&mut self.win_mgr, 1) {
                            Ok(m) => self.toast(m),
                            Err(e) => self.win_mgr.status_msg = e,
                        }
                    }
                });
            });

            ui.add_space(10.0);
            // Live searchable Window Switcher + App Exceptions
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width((w * 0.68 - 28.0).max(360.0));
                    ui.horizontal(|ui| {
                        section_title(ui, "Open Window Switcher");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(field(&mut self.win_mgr.search, "Filter by app or window title…").desired_width(210.0));
                        });
                    });
                    let q = self.win_mgr.search.to_lowercase();
                    let wins = self.win_mgr.windows.clone();
                    if wins.is_empty() {
                        ui.label(RichText::new(crate::platform::os().window_list_hint()).size(12.0).color(text_faint()));
                    }
                    for win in wins.iter().filter(|w| q.is_empty() || w.app.to_lowercase().contains(&q) || w.title.to_lowercase().contains(&q)) {
                        let key = (win.app.clone(), win.win_index);
                        let is_sel = self.win_mgr.selected.as_ref() == Some(&key);
                        ui.horizontal(|ui| {
                            if ui.selectable_label(is_sel, RichText::new(format!("{} — {}", trim(&win.app, 20), trim(&win.title, 34))).size(12.5)).clicked() {
                                self.win_mgr.selected = Some(key.clone());
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, "✕", &format!("Close window {}", win.title)).clicked() {
                                    let _ = windows_mgr::close_window(&win.app, win.win_index);
                                }
                                if icon_button(ui, "⤢", "Toggle full screen").clicked() {
                                    let _ = windows_mgr::toggle_fullscreen(&win.app, win.win_index);
                                }
                                if ui.button("−").on_hover_text("Minimize").clicked() {
                                    let _ = windows_mgr::minimize_window(&win.app, win.win_index);
                                }
                                if ui.button("Focus").clicked() {
                                    self.win_mgr.selected = Some(key);
                                    let _ = windows_mgr::focus_window(&win.app, win.win_index);
                                }
                                ui.label(RichText::new(format!("{}×{}", win.w, win.h)).size(11.0).color(text_faint()));
                            });
                        });
                    }
                });
                ui.add_space(10.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "App Exceptions");
                    ui.label(RichText::new("Ignored by Window Manager & Switcher.").size(11.5).color(text_dim()));
                    ui.horizontal(|ui| {
                        ui.add(field(&mut self.win_mgr.new_exception, "App name…").desired_width(130.0));
                        if ui.button("Add").clicked() {
                            let n = self.win_mgr.new_exception.trim().to_string();
                            if !n.is_empty() && !self.p.settings.app_exceptions.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                                self.p.settings.app_exceptions.push(n);
                                self.win_mgr.new_exception.clear();
                                self.dirty = true;
                            }
                        }
                    });
                    let mut remove_idx: Option<usize> = None;
                    for (i, ex) in self.p.settings.app_exceptions.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(ex);
                            if icon_button(ui, "✕", &format!("Remove {ex}")).clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove_idx {
                        self.p.settings.app_exceptions.remove(i);
                        self.dirty = true;
                    }
                    ui.add_space(8.0);
                    section_title(ui, "Connected Displays");
                    for d in &self.win_mgr.displays {
                        ui.label(RichText::new(format!("Display {}{}: {}×{} @ ({},{})", d.index + 1, if d.is_primary { " (Primary)" } else { "" }, d.w, d.h, d.x, d.y)).size(11.5).color(text_dim()));
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ 2. Capture Studio & Pinned Shots

    fn poll_capture_jobs(&mut self, ctx: &egui::Context) {
        if let Some(job) = self.capture.pending.clone() {
            let done_val = job.lock().ok().and_then(|mut g| {
                if g.done {
                    Some((g.image.take(), g.path.take(), g.error.take()))
                } else {
                    None
                }
            });
            if let Some((img, path, err)) = done_val {
                self.capture.pending = None;
                if let Some(im) = img {
                    if let Some(p) = &path {
                        if self.p.settings.capture_auto_copy {
                            let _ = capture_studio::copy_png_to_clipboard(p);
                        }
                        self.capture.source_path = Some(p.clone());
                        self.capture.status = format!("Captured {} ({}×{})", fsutil::display_path(p), im.width(), im.height());
                    }
                    self.capture.img = Some(im);
                    self.capture.annotations.clear();
                    self.capture.ruler_pts = None;
                    self.capture.tex_dirty = true;
                    self.capture.shot_counter += 1;
                } else if let Some(e) = err {
                    self.capture.status = e;
                }
            }
        }
        if let Some(job) = self.capture.pending_ocr.clone() {
            let done_val = job.lock().ok().and_then(|mut g| {
                if g.done {
                    Some((g.ocr_text.take(), g.error.take()))
                } else {
                    None
                }
            });
            if let Some((txt, err)) = done_val {
                self.capture.pending_ocr = None;
                if let Some(t) = txt {
                    self.capture.ocr_output = t;
                    self.capture.status = "OCR & QR scan finished.".into();
                } else if let Some(e) = err {
                    self.capture.status = e;
                }
            }
        }
        if self.capture.tex_dirty {
            if let Some(im) = &self.capture.img {
                let ci = egui::ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw());
                self.capture.tex = Some(ctx.load_texture("neatcraft_capture_canvas", ci, egui::TextureOptions::LINEAR));
            }
            self.capture.tex_dirty = false;
        }
    }

    pub fn page_capture_studio(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.poll_capture_jobs(ctx);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Capture Studio").size(26.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Capture Area", true).clicked() {
                    let p = capture_studio::default_capture_path(&self.p.settings.capture_dir, &self.p.settings.capture_template, self.capture.shot_counter);
                    self.capture.status = "Select an area on screen…".into();
                    self.capture.pending = Some(capture_studio::spawn_capture(CaptureMode::Area, self.capture.delay_secs, p));
                }
                if action_button(ui, "Window", false).clicked() {
                    let p = capture_studio::default_capture_path(&self.p.settings.capture_dir, &self.p.settings.capture_template, self.capture.shot_counter);
                    self.capture.status = "Click a window to capture…".into();
                    self.capture.pending = Some(capture_studio::spawn_capture(CaptureMode::Window, self.capture.delay_secs, p));
                }
                if action_button(ui, "Full Screen", false).clicked() {
                    let p = capture_studio::default_capture_path(&self.p.settings.capture_dir, &self.p.settings.capture_template, self.capture.shot_counter);
                    self.capture.status = "Capturing full screen…".into();
                    self.capture.pending = Some(capture_studio::spawn_capture(CaptureMode::FullScreen, self.capture.delay_secs, p));
                }
                egui::ComboBox::from_id_salt("cap_delay")
                    .width(78.0)
                    .selected_text(if self.capture.delay_secs == 0 { "No delay".into() } else { format!("{}s delay", self.capture.delay_secs) })
                    .show_ui(ui, |ui| {
                        for d in [0u32, 3, 5, 10] {
                            ui.selectable_value(&mut self.capture.delay_secs, d, if d == 0 { "No delay".into() } else { format!("{d}s delay") });
                        }
                    }).response.called("Delay before the picture");
            });
        });
        ui.label(RichText::new("Capture, annotate, redact, add studio backdrops, OCR text/QR, measure pixels, check WCAG/APCA contrast, or pin floating shots.").size(12.5).color(text_dim()));

        if self.capture.pending.is_some() || self.capture.pending_ocr.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(&self.capture.status).size(12.0).color(accent()));
            });
        } else if !self.capture.status.is_empty() {
            ui.label(RichText::new(&self.capture.status).size(12.0).color(text_dim()));
        }
        ui.add_space(6.0);

        // Tool ribbon
        vpanel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for tk in ToolKind::ALL {
                    let sel = self.capture.tool == tk;
                    if ui.selectable_label(sel, tk.label()).clicked() {
                        self.capture.tool = tk;
                    }
                }
                ui.separator();
                ui.color_edit_button_srgb(&mut self.capture.color).called("Drawing color");
                if self.capture.tool == ToolKind::Text {
                    ui.add(field(&mut self.capture.text_input, "Label text").desired_width(110.0));
                }
                ui.separator();
                if ui.button("Undo").clicked() {
                    self.capture.annotations.pop();
                }
                if ui.button("Rotate 90°").clicked() {
                    if let Some(im) = self.capture.img.take() {
                        self.capture.img = Some(capture_studio::rotate_90_cw(&im));
                        self.capture.annotations.clear();
                        self.capture.tex_dirty = true;
                    }
                }
                if ui.button("OCR / QR").clicked() {
                    if let Some(im) = &self.capture.img {
                        self.capture.status = format!("Reading text with {}…", crate::platform::os().ocr_engine());
                        self.capture.pending_ocr = Some(capture_studio::spawn_vision_ocr(im.clone()));
                    } else {
                        self.toast("Capture or open an image first.");
                    }
                }
                if ui.button("Pin to Screen").clicked() {
                    if let Some(im) = &self.capture.img {
                        let flat = capture_studio::render_flattened(im, &self.capture.annotations, self.capture.backdrop, self.capture.backdrop_pad, self.capture.corner_radius);
                        let (w, h) = (flat.width() as f32, flat.height() as f32);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([flat.width() as usize, flat.height() as usize], flat.as_raw());
                        let id = self.p.new_id();
                        let tex = ctx.load_texture(format!("pinned_shot_{id}"), ci, egui::TextureOptions::LINEAR);
                        let scale = (460.0 / w.max(1.0)).min(360.0 / h.max(1.0)).min(1.0);
                        self.capture.pinned.push(PinnedShot { id, tex, size: [(w * scale).max(180.0), (h * scale).max(120.0)], opacity: 1.0 });
                        self.toast("Pinned screenshot as an always-on-top floating window.");
                    }
                }
                if ui.button("Copy & Save PNG").clicked() {
                    if let Some(im) = &self.capture.img {
                        let flat = capture_studio::render_flattened(im, &self.capture.annotations, self.capture.backdrop, self.capture.backdrop_pad, self.capture.corner_radius);
                        let out_p = capture_studio::default_capture_path(&self.p.settings.capture_dir, &self.p.settings.capture_template, self.capture.shot_counter);
                        if let Ok(()) = flat.save(&out_p) {
                            let _ = capture_studio::copy_png_to_clipboard(&out_p);
                            self.capture.shot_counter += 1;
                            self.toast(format!("Saved & copied: {}", fsutil::display_path(&out_p)));
                        }
                    }
                }
            });
        });
        ui.add_space(6.0);

        let avail = ui.available_size();
        let side_w = 275.0_f32;
        let canvas_w = (avail.x - side_w - 20.0).max(320.0);
        let canvas_h = (avail.y - 8.0).max(320.0);

        ui.horizontal_top(|ui| {
            // Left: Studio Canvas
            vpanel(ui, |ui| {
                ui.set_width(canvas_w - 24.0);
                ui.set_height(canvas_h - 24.0);
                if let (Some(tex), Some(im)) = (self.capture.tex.clone(), self.capture.img.clone()) {
                    let (iw, ih) = (im.width() as f32, im.height() as f32);
                    let box_sz = vec2(canvas_w - 32.0, canvas_h - 32.0);
                    let (canvas_r, resp) = ui.allocate_exact_size(box_sz, Sense::click_and_drag());
                    name_field(&resp, "Picture to edit");
                    // Backdrop preview
                    if self.capture.backdrop != BackdropPreset::None {
                        let (c1, c2) = self.capture.backdrop.colors();
                        quad_gradient(
                            ui.painter(),
                            canvas_r,
                            Color32::from_rgb(c1[0], c1[1], c1[2]),
                            Color32::from_rgb(c2[0], c2[1], c2[2]),
                            Color32::from_rgb(c1[0], c1[1], c1[2]),
                            Color32::from_rgb(c2[0], c2[1], c2[2]),
                        );
                    } else {
                        ui.painter().rect_filled(canvas_r, CornerRadius::same(4), well_bg());
                    }
                    let pad = if self.capture.backdrop == BackdropPreset::None { 6.0 } else { 24.0 };
                    let inner = canvas_r.shrink(pad);
                    let scale = (inner.width() / iw.max(1.0)).min(inner.height() / ih.max(1.0));
                    let disp_sz = vec2(iw * scale, ih * scale);
                    let img_r = Rect::from_center_size(inner.center(), disp_sz);
                    ui.painter().image(tex.id(), img_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    capture_studio::draw_annotations_preview(ui.painter(), img_r, iw, ih, &self.capture.annotations);

                    let to_img = |pt: egui::Pos2| -> [f32; 2] {
                        [
                            ((pt.x - img_r.left()) / img_r.width().max(1.0) * iw).clamp(0.0, iw),
                            ((pt.y - img_r.top()) / img_r.height().max(1.0) * ih).clamp(0.0, ih),
                        ]
                    };

                    if resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            if img_r.contains(pos) {
                                let p = to_img(pos);
                                match self.capture.tool {
                                    ToolKind::Step => {
                                        let num = self.capture.annotations.iter().filter(|a| matches!(a, Annotation::Step { .. })).count() as u32 + 1;
                                        self.capture.annotations.push(Annotation::Step { p, num, color: self.capture.color });
                                    }
                                    ToolKind::Text => {
                                        self.capture.annotations.push(Annotation::Text { p, text: self.capture.text_input.clone(), color: self.capture.color });
                                    }
                                    ToolKind::Eyedropper => {
                                        let px = (p[0] as u32).min(im.width().saturating_sub(1));
                                        let py = (p[1] as u32).min(im.height().saturating_sub(1));
                                        let rgba = im.get_pixel(px, py).0;
                                        if self.capture.pick_target_bg {
                                            self.capture.picked_bg = [rgba[0], rgba[1], rgba[2]];
                                        } else {
                                            self.capture.picked_fg = [rgba[0], rgba[1], rgba[2]];
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    if resp.drag_started() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            if img_r.contains(pos) {
                                self.capture.drag_start = Some(to_img(pos));
                                self.capture.drag_now = self.capture.drag_start;
                            }
                        }
                    }
                    if resp.dragged() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            self.capture.drag_now = Some(to_img(pos));
                        }
                    }
                    if let (Some(a), Some(b)) = (self.capture.drag_start, self.capture.drag_now) {
                        let pa = pos2(img_r.left() + a[0] * scale, img_r.top() + a[1] * scale);
                        let pb = pos2(img_r.left() + b[0] * scale, img_r.top() + b[1] * scale);
                        if self.capture.tool == ToolKind::Ruler {
                            ui.painter().line_segment([pa, pb], Stroke::new(1.8_f32, accent()));
                            let dw = (b[0] - a[0]).abs();
                            let dh = (b[1] - a[1]).abs();
                            let diag = dw.hypot(dh);
                            ui.painter().text((pa + pb.to_vec2()) * 0.5, Align2::CENTER_BOTTOM, format!("{dw:.0} × {dh:.0} px ({diag:.0} px)"), FontId::proportional(11.5), accent());
                        } else {
                            ui.painter().rect_stroke(Rect::from_two_pos(pa, pb), CornerRadius::same(2), Stroke::new(1.5_f32, accent()), StrokeKind::Middle);
                        }
                    }
                    if resp.drag_stopped() {
                        if let (Some(a), Some(b)) = (self.capture.drag_start.take(), self.capture.drag_now.take()) {
                            match self.capture.tool {
                                ToolKind::Arrow => self.capture.annotations.push(Annotation::Arrow { a, b, color: self.capture.color }),
                                ToolKind::Rect => self.capture.annotations.push(Annotation::Rect { a, b, color: self.capture.color }),
                                ToolKind::Highlight => self.capture.annotations.push(Annotation::Highlight { a, b, color: self.capture.color }),
                                ToolKind::Spotlight => self.capture.annotations.push(Annotation::Spotlight { a, b }),
                                ToolKind::Pixelate => self.capture.annotations.push(Annotation::Pixelate { a, b, block: 14 }),
                                ToolKind::Ruler => self.capture.ruler_pts = Some((a, b)),
                                ToolKind::Crop => {
                                    if let Some(cropped) = capture_studio::crop_image(&im, a, b) {
                                        self.capture.img = Some(cropped);
                                        self.capture.annotations.clear();
                                        self.capture.tex_dirty = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    if let Some((a, b)) = self.capture.ruler_pts {
                        let pa = pos2(img_r.left() + a[0] * scale, img_r.top() + a[1] * scale);
                        let pb = pos2(img_r.left() + b[0] * scale, img_r.top() + b[1] * scale);
                        ui.painter().line_segment([pa, pb], Stroke::new(1.8_f32, accent()));
                        let dw = (b[0] - a[0]).abs();
                        let dh = (b[1] - a[1]).abs();
                        ui.painter().text((pa + pb.to_vec2()) * 0.5, Align2::CENTER_BOTTOM, format!("{dw:.0} × {dh:.0} px"), FontId::proportional(11.5), accent());
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(canvas_h * 0.28);
                        ui.label(RichText::new("No screenshot loaded yet").size(16.0).strong());
                        ui.label(RichText::new("Click Capture Area, Window, or Full Screen above — or drop any PNG/JPEG file onto this window.").size(12.5).color(text_dim()));
                        ui.add_space(10.0);
                        if ui.button("Load Sample Studio Canvas").clicked() {
                            let mut sample = image::RgbaImage::new(640, 380);
                            for y in 0..380u32 {
                                for x in 0..640u32 {
                                    let bg = if y < 44 { [238, 240, 244, 255] } else { [252, 253, 255, 255] };
                                    sample.put_pixel(x, y, image::Rgba(bg));
                                }
                            }
                            self.capture.img = Some(sample);
                            self.capture.tex_dirty = true;
                        }
                    });
                }
            });

            ui.add_space(8.0);
            // Right Inspector: Backdrops, Color Contrast (WCAG & APCA), OCR Output, Auto-Save Template
            ui.vertical(|ui| {
                ui.set_width(side_w);
                egui::ScrollArea::vertical().id_salt("cap_inspector").max_height(canvas_h).show_following(ui, |ui| {
                    ui.vertical(|ui| {
                        vpanel(ui, |ui| {
                            ui.set_width(side_w - 28.0);
                            section_title(ui, "Studio Backdrop");
                            ui.horizontal_wrapped(|ui| {
                                for bp in BackdropPreset::ALL {
                                    if ui.selectable_label(self.capture.backdrop == bp, bp.label()).clicked() {
                                        self.capture.backdrop = bp;
                                    }
                                }
                            });
                            if self.capture.backdrop != BackdropPreset::None {
                                ui.add(egui::Slider::new(&mut self.capture.backdrop_pad, 12..=96).text("Padding"));
                                ui.add(egui::Slider::new(&mut self.capture.corner_radius, 0..=32).text("Radius"));
                            }
                        });
                        ui.add_space(8.0);
                        vpanel(ui, |ui| {
                            ui.set_width(side_w - 28.0);
                            section_title(ui, "Color Picker & Contrast");
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut self.capture.pick_target_bg, false, "Text");
                                ui.radio_value(&mut self.capture.pick_target_bg, true, "Background");
                            });
                            ui.horizontal(|ui| {
                                ui.color_edit_button_srgb(&mut self.capture.picked_fg).called("Text color");
                                ui.label(capture_studio::rgb_hex(self.capture.picked_fg));
                                ui.label("on");
                                ui.color_edit_button_srgb(&mut self.capture.picked_bg).called("Background color");
                                ui.label(capture_studio::rgb_hex(self.capture.picked_bg));
                            });
                            let ratio = capture_studio::wcag_contrast(self.capture.picked_fg, self.capture.picked_bg);
                            let lc = capture_studio::apca_contrast(self.capture.picked_fg, self.capture.picked_bg);
                            let grade = if ratio >= 7.0 { "AAA" } else if ratio >= 4.5 { "AA" } else if ratio >= 3.0 { "AA Large" } else { "Fail" };
                            ui.label(RichText::new(format!("WCAG 2.1: {:.2}:1 ({grade})", ratio)).size(12.5).strong().color(if ratio >= 4.5 { good() } else { warn() }));
                            ui.label(RichText::new(format!("APCA Perceptual: Lc {:.1}", lc.abs())).size(12.0).color(text_dim()));
                        });
                        ui.add_space(8.0);
                        vpanel(ui, |ui| {
                            ui.set_width(side_w - 28.0);
                            section_title(ui, "OCR & QR Output");
                            if self.capture.ocr_output.is_empty() {
                                ui.label(RichText::new(if crate::platform::os() == crate::platform::Os::Mac { "Click OCR / QR above to extract text or decode QR codes using Apple Vision." } else { "Click OCR above to extract text using Tesseract." }).size(11.5).color(text_faint()));
                            } else {
                                ui.add(egui::TextEdit::multiline(&mut self.capture.ocr_output).desired_rows(4).desired_width(side_w - 38.0)).called("Text found in the picture");
                                if ui.button("Copy Extracted Text").clicked() {
                                    ui.ctx().copy_text(self.capture.ocr_output.clone());
                                    self.toast("Copied extracted text.");
                                }
                            }
                        });
                        ui.add_space(8.0);
                        vpanel(ui, |ui| {
                            ui.set_width(side_w - 28.0);
                            section_title(ui, "Save & Clipboard");
                            let mut ch = false;
                            ch |= ui.checkbox(&mut self.p.settings.capture_auto_copy, "Auto-copy to clipboard").changed();
                            ch |= ui.checkbox(&mut self.p.settings.capture_auto_save, "Auto-save PNG").changed();
                            ui.label(RichText::new("Filename template:").size(11.5).color(text_dim()));
                            ch |= ui.add(field(&mut self.p.settings.capture_template, "").named("File name template").desired_width(side_w - 38.0)).changed();
                            if ch {
                                self.dirty = true;
                            }
                        });
                    });
                });
            });
        });
    }

    /// Renders any pinned always-on-top floating screenshot windows.
    pub fn pinned_shot_viewports(&mut self, ctx: &egui::Context) {
        let mut close_ids = Vec::new();
        for pin in &mut self.capture.pinned {
            let vid = egui::ViewportId::from_hash_of(("neatcraft_pinned_shot", pin.id));
            let builder = egui::ViewportBuilder::default()
                .with_title("Pinned Screenshot")
                .with_always_on_top()
                .with_inner_size(pin.size)
                .with_resizable(true);
            let mut should_close = false;
            ctx.show_viewport_immediate(vid, builder, |vctx, _| {
                if vctx.input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested()) {
                    should_close = true;
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(card_bg()).inner_margin(egui::Margin::same(4)))
                    .show(vctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Pinned Shot").size(11.0).color(text_dim()));
                            ui.add(egui::Slider::new(&mut pin.opacity, 0.25..=1.0).show_value(false)).called("Opacity");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, "✕", "Close").clicked() {
                                    should_close = true;
                                }
                            });
                        });
                        let avail = ui.available_size();
                        let (r, _) = ui.allocate_exact_size(avail, Sense::hover());
                        let tint_col = Color32::from_rgba_unmultiplied(255, 255, 255, (pin.opacity * 255.0) as u8);
                        ui.painter().image(pin.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint_col);
                    });
            });
            if should_close {
                close_ids.push(pin.id);
            }
        }
        if !close_ids.is_empty() {
            self.capture.pinned.retain(|p| !close_ids.contains(&p.id));
        }
    }

    // ------------------------------------------------------------ 3. Network Guard (Outgoing Connections & Rules)

    pub fn page_net_guard(&mut self, ui: &mut egui::Ui) {
        if self.net_guard.last_refresh.elapsed().as_secs() >= 8 && self.shot.is_none() {
            self.net_guard.last_refresh = std::time::Instant::now();
            net_audit::spawn_refresh(self.net_guard.data.clone());
        }
        if back_link(ui, Module::Protection.name()).clicked() {
            self.page = Page::Module(Module::Protection);
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Network Guard").size(26.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Refresh Connections", true).clicked() {
                    self.net_guard.last_refresh = std::time::Instant::now();
                    net_audit::spawn_refresh(self.net_guard.data.clone());
                }
                if ui.checkbox(&mut self.p.settings.net_silent_mode, "Silent Mode").changed() {
                    self.dirty = true;
                }
            });
        });
        ui.label(RichText::new("Audit live outgoing connections, inspect code signatures & parent processes, look up binaries on VirusTotal, and manage allow/block watchlists.").size(12.5).color(text_dim()));
        ui.add_space(6.0);

        let snap = self.net_guard.data.lock().map(|g| g.clone()).unwrap_or_default();
        let now = now_secs();
        let talkers = net_audit::top_talkers(&snap.connections);
        ui.horizontal(|ui| {
            ui.add(field(&mut self.net_guard.filter, "Filter by process, host, port…").desired_width(240.0));
            ui.checkbox(&mut self.net_guard.only_established, "Established only");
            ui.label(RichText::new(&snap.status).size(12.0).color(text_dim()));
            if !talkers.is_empty() {
                ui.separator();
                let top_s: String = talkers.iter().take(3).map(|(p, c)| format!("{p} ({c})")).collect::<Vec<_>>().join(" · ");
                ui.label(RichText::new(format!("Top active: {top_s}")).size(11.5).color(text_faint()));
            }
        });
        ui.add_space(6.0);

        let w = ui.available_width();
        let h = (ui.available_height() - 10.0).max(320.0);
        ui.horizontal_top(|ui| {
            vpanel(ui, |ui| {
                ui.set_width((w * 0.62 - 24.0).max(360.0));
                ui.set_height(h - 20.0);
                section_title(ui, "Live Network Sockets");
                let q = self.net_guard.filter.to_lowercase();
                if snap.connections.is_empty() {
                    ui.label(RichText::new("No open connections to show yet. Choose Refresh Connections to look again.").color(text_dim()));
                }
                egui::ScrollArea::vertical().id_salt("net_guard_rows").auto_shrink([false, false]).show_following(ui, |ui| {
                    for row in snap.connections.iter().filter(|r| {
                        (!self.net_guard.only_established || r.state == "ESTABLISHED")
                            && (q.is_empty() || r.process.to_lowercase().contains(&q) || r.remote.to_lowercase().contains(&q) || r.local.to_lowercase().contains(&q))
                    }).take(180) {
                        let matched = net_audit::match_rule(row, &self.p.net_rules, now);
                        let is_sel = self.net_guard.selected_pid == Some(row.pid);
                        ui.horizontal(|ui| {
                            if let Some(rule) = matched {
                                badge(ui, if rule.allow { "ALLOW" } else { "WATCH" }, if rule.allow { good() } else { bad() });
                            }
                            if ui.selectable_label(is_sel, RichText::new(format!("{} ({})", trim(&row.process, 20), row.pid)).size(12.0).strong()).clicked() {
                                self.net_guard.selected_pid = Some(row.pid);
                                net_audit::spawn_inspect_pid(self.net_guard.data.clone(), row.pid, row.process.clone());
                            }
                            ui.label(RichText::new(&row.proto).size(11.0).color(text_faint()));
                            ui.label(RichText::new(trim(&row.remote, 30)).size(11.5).color(text_dim()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(&row.state).size(11.0).color(if row.state == "ESTABLISHED" { good() } else { text_faint() }));
                            });
                        });
                    }
                });
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "Process Inspector");
                    if let Some(det) = &snap.selected_details {
                        ui.label(RichText::new(format!("{} (PID {})", det.name, det.pid)).size(13.5).strong());
                        ui.label(RichText::new(format!("Parent: {}", det.parent_info)).size(11.5).color(text_dim()));
                        ui.label(RichText::new(format!("Binary: {}", trim(&det.exe_path, 42))).size(11.5).color(text_dim()));
                        ui.label(RichText::new(format!("Signature: {}", det.code_signature)).size(11.5).color(if det.code_signature.starts_with("Signed") { good() } else { warn() }));
                        if !det.sha256.is_empty() {
                            ui.label(RichText::new(format!("SHA-256: {}…", &det.sha256[..20.min(det.sha256.len())])).size(11.0).color(text_faint()));
                            if ui.button("Check on VirusTotal ↗").clicked() {
                                fsutil::open_url(&format!("https://www.virustotal.com/gui/file/{}", det.sha256));
                            }
                        }
                    } else {
                        ui.label(RichText::new("Select any process on the left to inspect its code signature, parent process, and VirusTotal hash.").size(12.0).color(text_faint()));
                    }
                });
                ui.add_space(8.0);
                vpanel(ui, |ui| {
                    fill_width(ui);
                    section_title(ui, "Allow / Watchlist Rules");
                    ui.horizontal_wrapped(|ui| {
                        ui.add(field(&mut self.net_guard.new_rule_pattern, "Process or IP/host…").desired_width(135.0));
                        ui.radio_value(&mut self.net_guard.new_rule_allow, true, "Allow");
                        ui.radio_value(&mut self.net_guard.new_rule_allow, false, "Flag");
                    });
                    if ui.button("+ Add Rule").clicked() {
                        let pat = self.net_guard.new_rule_pattern.trim().to_string();
                        if !pat.is_empty() {
                            let id = self.p.new_id();
                            self.p.net_rules.push(NetRule {
                                id,
                                pattern: pat,
                                allow: self.net_guard.new_rule_allow,
                                note: self.net_guard.new_rule_note.clone(),
                                expires_ts: None,
                            });
                            self.net_guard.new_rule_pattern.clear();
                            self.dirty = true;
                        }
                    }
                    ui.add_space(4.0);
                    let mut del: Option<usize> = None;
                    for (i, r) in self.p.net_rules.iter().enumerate() {
                        ui.horizontal(|ui| {
                            badge(ui, if r.allow { "ALLOW" } else { "FLAG" }, if r.allow { good() } else { bad() });
                            ui.label(RichText::new(&r.pattern).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if named(ui.button("✕").on_hover_text("Delete"), egui::WidgetType::Button, format!("Delete the rule for {}", r.pattern)).clicked() {
                                    del = Some(i);
                                }
                            });
                        });
                    }
                    if let Some(i) = del {
                        self.p.net_rules.remove(i);
                        self.dirty = true;
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ 4. Dev & Packages Manager

    pub fn page_dev_packages(&mut self, ui: &mut egui::Ui) {
        if back_link(ui, Module::Applications.name()).clicked() {
            self.page = Page::Module(Module::Applications);
        }
        let snap = self.dev_pkg.data.lock().map(|g| g.clone()).unwrap_or_default();
        if !snap.scanning && snap.dev_caches.is_empty() && snap.brew_pkgs.is_empty() && snap.status.is_empty() && self.shot.is_none() {
            dev_pkg::spawn_scan(self.dev_pkg.data.clone());
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new("Dev & Packages").size(26.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, if snap.scanning { "Scanning…" } else { "Rescan" }, true).clicked() && !snap.scanning {
                    dev_pkg::spawn_scan(self.dev_pkg.data.clone());
                }
                if snap.brew_available && action_button(ui, "Brew Cleanup", false).clicked() {
                    dev_pkg::run_brew_cleanup(self.dev_pkg.data.clone(), snap.brew_path.clone());
                }
            });
        });
        ui.label(RichText::new(crate::platform::os().dev_blurb()).size(12.5).color(text_dim()));
        if snap.scanning {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(&snap.status).size(12.0).color(accent()));
            });
        } else if !snap.status.is_empty() {
            ui.label(RichText::new(&snap.status).size(12.0).color(text_dim()));
        }
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let tabs = [
                format!("Dev Caches ({})", snap.dev_caches.len()),
                format!("{} ({})", dev_pkg::BREW, snap.brew_pkgs.len()),
                format!("App Slimming ({})", snap.slim_apps.len()),
                format!("{} ({})", crate::platform::os().packages_tab(), snap.pkg_receipts.len()),
            ];
            let mac = crate::platform::os() == crate::platform::Os::Mac;
            for (i, t) in tabs.iter().enumerate() {
                // Homebrew also runs on Linux, so show it wherever it's installed
                if (i == 1 && !mac && !snap.brew_available) || (i == 2 && !mac) {
                    continue;
                }
                if ui.selectable_label(self.dev_pkg.tab == i, t).clicked() {
                    self.dev_pkg.tab = i;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(field(&mut self.dev_pkg.filter, "Filter…").desired_width(180.0));
            });
        });
        ui.add_space(6.0);

        let q = self.dev_pkg.filter.to_lowercase();
        egui::ScrollArea::vertical().id_salt("dev_pkg_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            vpanel(ui, |ui| {
                fill_width(ui);
                match self.dev_pkg.tab {
                    0 => {
                        let tot: u64 = snap.dev_caches.iter().map(|c| c.size).sum();
                        section_title(ui, &format!("Developer Environment Caches · {} total", human_bytes(tot)));
                        if snap.dev_caches.is_empty() {
                            ui.label(RichText::new("No large developer caches detected.").color(text_faint()));
                        }
                        for c in snap.dev_caches.iter().filter(|c| q.is_empty() || c.label.to_lowercase().contains(&q) || c.ecosystem.to_lowercase().contains(&q)) {
                            ui.horizontal(|ui| {
                                badge(ui, &c.ecosystem, accent());
                                ui.label(RichText::new(&c.label).strong());
                                ui.label(RichText::new(fsutil::display_path(&c.path)).size(11.5).color(text_faint()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button(format!("Move to {}", crate::platform::os().trash())).clicked() {
                                        match dev_pkg::trash_dev_cache(&c.path) {
                                            Ok(()) => {
                                                self.toast(format!("Moved {} to the {}.", c.label, crate::platform::os().trash()));
                                                dev_pkg::spawn_scan(self.dev_pkg.data.clone());
                                            }
                                            Err(e) => self.toast(e),
                                        }
                                    }
                                    if ui.button("Reveal").clicked() {
                                        fsutil::reveal(&c.path);
                                    }
                                    ui.label(RichText::new(human_bytes(c.size)).strong());
                                });
                            });
                        }
                    }
                    1 => {
                        section_title(ui, &format!("{} Formulae & Casks", dev_pkg::BREW));
                        if !snap.brew_available {
                            ui.label(RichText::new(format!("{} was not detected on this {}.", dev_pkg::BREW, crate::platform::os().computer())).color(text_dim()));
                        }
                        for p in snap.brew_pkgs.iter().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q)) {
                            ui.horizontal(|ui| {
                                badge(ui, if p.is_cask { "CASK" } else { "FORMULA" }, if p.is_cask { warn() } else { accent() });
                                ui.label(RichText::new(&p.name).strong());
                                ui.label(RichText::new(&p.version).size(12.0).color(text_dim()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if let Some(nv) = &p.outdated_to {
                                        if ui.button(format!("Update → {nv}")).clicked() {
                                            dev_pkg::run_brew_upgrade_pkg(self.dev_pkg.data.clone(), snap.brew_path.clone(), p.name.clone(), p.is_cask);
                                        }
                                    }
                                });
                            });
                        }
                    }
                    2 => {
                        section_title(ui, "App Slimming (Languages & Universal Binaries)");
                        ui.label(RichText::new("Shows unused language packs (.lproj) and Universal (arm64 + x86_64) apps installed in /Applications.").size(11.5).color(text_dim()));
                        for a in snap.slim_apps.iter().filter(|a| q.is_empty() || a.app_name.to_lowercase().contains(&q)) {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&a.app_name).strong());
                                badge(ui, &a.arches, if a.arches.starts_with("Universal") { warn() } else { good() });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Reveal").clicked() {
                                        fsutil::reveal(&a.app_path);
                                    }
                                    ui.label(RichText::new(format!("{} extra langs · {}", a.unused_langs, human_bytes(a.lang_bytes))).size(11.5).color(text_dim()));
                                });
                            });
                        }
                    }
                    _ => {
                        section_title(ui, crate::platform::os().packages_title());
                        for rec in snap.pkg_receipts.iter().filter(|r| q.is_empty() || r.to_lowercase().contains(&q)) {
                            ui.label(RichText::new(rec).size(12.0).color(text_dim()));
                        }
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------ 5. Quick Tasks & Checklists

    pub fn page_tasks(&mut self, ui: &mut egui::Ui) {
        let today = chrono::Local::now().date_naive();
        let today_s = today.format("%Y-%m-%d").to_string();

        ui.horizontal(|ui| {
            ui.label(RichText::new("Tasks").size(26.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut self.tasks_ui.view, TaskViewMode::Board, "Board");
                ui.selectable_value(&mut self.tasks_ui.view, TaskViewMode::List, "List");
            });
        });
        ui.label(RichText::new("Natural-language quick add with priorities (p1–p4), #projects, @labels, due dates, recurring schedules, and List / Board views.").size(12.5).color(text_dim()));
        ui.add_space(6.0);

        // Quick Add bar
        vpanel(ui, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(
                    field(&mut self.tasks_ui.quick_input, "Clean Downloads every friday p1 #Home @maintenance")
                        .named("New task")
                        .desired_width((ui.available_width() - 105.0).max(240.0)),
                );
                let submit = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || action_button(ui, "Add Task", true).clicked();
                if submit && !self.tasks_ui.quick_input.trim().is_empty() {
                    let id = self.p.new_id();
                    let item = tasks::parse_natural_task(&self.tasks_ui.quick_input, id, today);
                    self.p.tasks.insert(0, item);
                    self.tasks_ui.quick_input.clear();
                    self.dirty = true;
                }
            });
        });
        ui.add_space(6.0);

        // Filter & Search bar
        ui.horizontal(|ui| {
            for f in TaskFilter::ALL {
                if ui.selectable_label(self.tasks_ui.filter == f, f.label()).clicked() {
                    self.tasks_ui.filter = f;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(field(&mut self.tasks_ui.search_query, "Filter: p1 #Home @label…").desired_width(210.0));
            });
        });
        ui.add_space(6.0);

        let mut complete_id: Option<u64> = None;
        let mut delete_id: Option<u64> = None;
        let mut set_status: Option<(u64, u8)> = None;
        let mut add_sub: Option<(u64, String)> = None;
        let mut toggle_sub: Option<(u64, usize)> = None;

        let visible_ids: Vec<u64> = self
            .p
            .tasks
            .iter()
            .filter(|t| {
                if !tasks::matches_query(t, &self.tasks_ui.search_query) {
                    return false;
                }
                match self.tasks_ui.filter {
                    TaskFilter::All => t.status != 2,
                    TaskFilter::Today => t.status != 2 && t.due.as_deref() == Some(today_s.as_str()),
                    TaskFilter::Upcoming => t.status != 2 && t.due.is_some(),
                    TaskFilter::HighPriority => t.status != 2 && t.priority <= 2,
                    TaskFilter::Completed => t.status == 2,
                }
            })
            .map(|t| t.id)
            .collect();

        let prio_col = |p: u8| match p {
            1 => bad(),
            2 => warn(),
            3 => accent(),
            _ => text_faint(),
        };

        egui::ScrollArea::vertical().id_salt("tasks_scroll").auto_shrink([false, false]).show_following(ui, |ui| {
            let w = ui.available_width();
            match self.tasks_ui.view {
                TaskViewMode::List => {
                    vpanel(ui, |ui| {
                        fill_width(ui);
                        if visible_ids.is_empty() {
                            ui.label(RichText::new("No tasks match this view. Type above to add one in natural language!").color(text_faint()));
                        }
                        for id in &visible_ids {
                            let Some(t) = self.p.tasks.iter().find(|x| x.id == *id) else { continue };
                            ui.horizontal(|ui| {
                                let mut done = t.status == 2;
                                let tick = ui.checkbox(&mut done, "");
                                name_field(&tick, &format!("Done: {}", t.title));
                                if tick.changed() {
                                    if done {
                                        complete_id = Some(t.id);
                                    } else {
                                        set_status = Some((t.id, 0));
                                    }
                                }
                                badge(ui, &format!("P{}", t.priority), prio_col(t.priority));
                                let title_rt = if t.status == 2 {
                                    RichText::new(&t.title).strikethrough().color(text_faint())
                                } else {
                                    RichText::new(&t.title).strong()
                                };
                                if ui.add(egui::Button::new(title_rt).frame(false).min_size(vec2(24.0, 24.0))).on_hover_text("Show steps").clicked() {
                                    self.tasks_ui.expanded_id = if self.tasks_ui.expanded_id == Some(t.id) { None } else { Some(t.id) };
                                }
                                ui.label(RichText::new(format!("#{}", t.project)).size(11.5).color(accent()));
                                for l in &t.labels {
                                    ui.label(RichText::new(format!("@{l}")).size(11.0).color(text_dim()));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icon_button(ui, "✕", &format!("Delete {}", t.title)).clicked() {
                                        delete_id = Some(t.id);
                                    }
                                    if let Some(rec) = &t.recur {
                                        ui.label(RichText::new(format!("↻ {rec}")).size(11.0).color(good()));
                                    }
                                    if let Some(due) = &t.due {
                                        ui.label(RichText::new(due).size(11.5).color(if due.as_str() < today_s.as_str() && t.status != 2 { bad() } else { text_dim() }));
                                    }
                                });
                            });
                            if self.tasks_ui.expanded_id == Some(t.id) {
                                ui.indent(("subtasks", t.id), |ui| {
                                    for (si, st) in t.subtasks.iter().enumerate() {
                                        let mut sd = st.done;
                                        if ui.checkbox(&mut sd, &st.title).changed() {
                                            toggle_sub = Some((t.id, si));
                                        }
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add(field(&mut self.tasks_ui.new_subtask, "Add subtask…").desired_width(220.0));
                                        if ui.button("+ Subtask").clicked() && !self.tasks_ui.new_subtask.trim().is_empty() {
                                            add_sub = Some((t.id, self.tasks_ui.new_subtask.trim().to_string()));
                                            self.tasks_ui.new_subtask.clear();
                                        }
                                    });
                                });
                            }
                        }
                    });
                }
                TaskViewMode::Board => {
                    let col_w = (w - 16.0 - 5.0 * ui.spacing().item_spacing.x) / 3.0 - 30.0;
                    ui.horizontal_top(|ui| {
                        for (status_idx, col_title) in [(0u8, "To Do"), (1u8, "In Progress"), (2u8, "Done")] {
                            vpanel(ui, |ui| {
                                ui.set_width(col_w);
                                section_title(ui, col_title);
                                for t in self.p.tasks.iter().filter(|t| t.status == status_idx && tasks::matches_query(t, &self.tasks_ui.search_query)) {
                                    egui::Frame::new()
                                        .fill(well_bg())
                                        .corner_radius(CornerRadius::same(5))
                                        .stroke(Stroke::new(1.0_f32, card_border()))
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.set_width(col_w - 18.0);
                                            ui.horizontal(|ui| {
                                                badge(ui, &format!("P{}", t.priority), prio_col(t.priority));
                                                ui.label(RichText::new(format!("#{}", t.project)).size(11.0).color(accent()));
                                            });
                                            ui.label(RichText::new(&t.title).size(12.5).strong());
                                            if let Some(due) = &t.due {
                                                ui.label(RichText::new(format!("Due {due}")).size(11.0).color(text_faint()));
                                            }
                                            ui.horizontal(|ui| {
                                                if status_idx > 0 && icon_button(ui, "◀", "Move back a column").clicked() {
                                                    set_status = Some((t.id, status_idx - 1));
                                                }
                                                if status_idx < 2 && icon_button(ui, "▶", "Move on a column").clicked() {
                                                    if status_idx == 1 {
                                                        complete_id = Some(t.id);
                                                    } else {
                                                        set_status = Some((t.id, status_idx + 1));
                                                    }
                                                }
                                                if icon_button(ui, "✕", &format!("Delete {}", t.title)).clicked() {
                                                    delete_id = Some(t.id);
                                                }
                                            });
                                        });
                                    ui.add_space(6.0);
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });
                }
            }
        });

        if let Some(id) = complete_id {
            if let Some(t) = self.p.tasks.iter_mut().find(|x| x.id == id) {
                if let Some(rec) = t.recur.clone() {
                    let next_due = tasks::next_recurrence(t.due.as_deref(), &rec);
                    t.due = Some(next_due.clone());
                    t.status = 0;
                    for s in &mut t.subtasks {
                        s.done = false;
                    }
                    self.toast(format!("Completed recurring task — next due {next_due}."));
                } else {
                    t.status = 2;
                }
                self.dirty = true;
            }
        }
        if let Some((id, st)) = set_status {
            if let Some(t) = self.p.tasks.iter_mut().find(|x| x.id == id) {
                t.status = st;
                self.dirty = true;
            }
        }
        if let Some((id, title)) = add_sub {
            if let Some(t) = self.p.tasks.iter_mut().find(|x| x.id == id) {
                t.subtasks.push(SubTask { title, done: false });
                self.dirty = true;
            }
        }
        if let Some((id, si)) = toggle_sub {
            if let Some(t) = self.p.tasks.iter_mut().find(|x| x.id == id) {
                if let Some(sub) = t.subtasks.get_mut(si) {
                    sub.done = !sub.done;
                    self.dirty = true;
                }
            }
        }
        if let Some(id) = delete_id {
            self.p.tasks.retain(|x| x.id != id);
            self.dirty = true;
        }
    }

    /// Handles drag-and-drop onto the NeatCraft window:
    /// - Dropping a `.app` bundle launches Uninstaller focused on that app!
    /// - Dropping a `.png` / `.jpg` image loads it straight into Capture Studio!
    /// - Dropping a `.json` NeatCraft profile imports settings cleanly!
    pub fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect()
        });
        for p in dropped {
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
            if ext == "app" && crate::platform::os() == crate::platform::Os::Mac {
                self.page = Page::Tool(crate::tools::ToolId::Uninstaller);
                self.start_scan(crate::tools::ToolId::Uninstaller, false);
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.view(crate::tools::ToolId::Uninstaller).filter = name.clone();
                self.toast(format!("Scanning {name} and its support files for clean uninstall…"));
                break;
            } else if matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                if let Ok(im) = image::open(&p) {
                    self.capture.img = Some(im.to_rgba8());
                    self.capture.source_path = Some(p.clone());
                    self.capture.annotations.clear();
                    self.capture.tex_dirty = true;
                    self.page = Page::Tool(crate::tools::ToolId::CaptureStudio);
                    self.toast(format!("Opened {} in Capture Studio.", fsutil::display_path(&p)));
                    break;
                }
            } else if ext == "json" {
                if let Ok(raw) = std::fs::read_to_string(&p) {
                    if self.p.import_profile_json(&raw).is_ok() {
                        crate::theme::set_accent(self.p.settings.theme_accent);
                        self.dirty = true;
                        self.toast("Imported NeatCraft profile settings.");
                        break;
                    }
                }
            }
        }
    }
}
