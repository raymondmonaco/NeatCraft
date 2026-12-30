//! The "Update available" window and the status bar link that brings it back.

use crate::app::App;
use crate::fsutil::{self, now_secs};
use crate::state::NoticeKind;
use crate::theme::*;
use crate::updater::{self, Phase, VERSION};
use eframe::egui::{self, vec2, CornerRadius, RichText, Stroke};

/// "Not Now" hides the window for this long; the status bar link stays.
const REMIND_SECS: i64 = 24 * 3600;

impl App {
    /// Reports how the last update went and clears its files. Called once at launch.
    pub fn finish_last_update(&mut self) {
        if let Some(v) = self.p.update_installing.take() {
            if v == VERSION {
                self.p.push(NoticeKind::Update, &format!("NeatCraft was updated to {v}"), "You're on the newest version.", None);
                self.toast(format!("NeatCraft was updated to {v}."));
            } else {
                self.p.push(NoticeKind::Update, &format!("The update to {v} wasn't installed"), &format!("You're still using {VERSION}. Click to try again."), Some("update"));
                self.toast(format!("The update to {v} wasn't installed."));
            }
            self.dirty = true;
        }
        updater::clean_up(&self.updater.install);
    }

    /// Opens the update window, checking first when no update is known yet.
    pub fn show_update(&mut self) {
        if self.updater.release().is_some() {
            self.updater.prompt_open = true;
        } else {
            self.updater.check(true);
        }
    }

    /// Runs scheduled checks and reacts to finished background work. Called every frame.
    pub fn update_tick(&mut self, ctx: &egui::Context) {
        let now = now_secs();
        if self.shot.is_none() && self.p.settings.auto_update_check && now >= self.updater.next_check && !self.updater.busy() && !self.updater.prompt_open {
            self.updater.next_check = now + updater::CHECK_SECS;
            self.updater.check(false);
        }
        let phase = self.updater.phase();
        // A quick check can start and finish between two frames, so its result is tracked separately
        let checked = phase != Phase::Checking && std::mem::take(&mut self.updater.check_pending);
        if phase == self.update_seen && !checked {
            return;
        }
        self.update_seen = phase.clone();
        match phase {
            Phase::UpToDate | Phase::Available if checked => {
                self.p.last_update_check = Some(now);
                self.dirty = true;
                let Some(rel) = self.updater.release() else {
                    if self.updater.manual_check {
                        self.toast(format!("NeatCraft {VERSION} is up to date."));
                    }
                    return;
                };
                if self.p.update_notified.as_deref() != Some(&rel.version) {
                    self.p.update_notified = Some(rel.version.clone());
                    self.p.push(NoticeKind::Update, &format!("NeatCraft {} is available", rel.version), &format!("You have {VERSION}. Click to download and update."), Some("update"));
                    if self.shot.is_none() {
                        crate::monitor::notify("Update available", &format!("NeatCraft {} is ready to download.", rel.version));
                    }
                }
                let skipped = self.p.update_skipped.as_deref() == Some(&rel.version);
                if self.updater.manual_check || (!skipped && now >= self.p.update_remind_at) {
                    self.updater.prompt_open = true;
                }
            }
            Phase::CheckFailed(e) => {
                self.updater.next_check = now + updater::RETRY_SECS;
                if self.updater.manual_check {
                    self.toast(e);
                }
            }
            Phase::Installed(next) => {
                self.p.update_installing = self.updater.release().map(|r| r.version);
                self.updater.relaunch = Some(next);
                self.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // The download may finish, or fail, after the window was hidden
            Phase::Ready(_) | Phase::Failed { .. } => self.updater.prompt_open = true,
            _ => {}
        }
    }

    /// One line on the last check, for Settings.
    pub fn update_summary(&self) -> Option<(String, egui::Color32)> {
        let checked = self.p.last_update_check.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|t| t.with_timezone(&chrono::Local).format("%b %-d, %H:%M").to_string());
        if let Some(r) = self.updater.release() {
            return Some((format!("NeatCraft {} is available. You have {VERSION}.", r.version), accent()));
        }
        match self.updater.phase() {
            Phase::Checking => Some(("Checking for updates…".into(), text_dim())),
            Phase::CheckFailed(e) => Some((format!("Couldn't check for updates. {e}"), bad())),
            Phase::UpToDate => Some((format!("NeatCraft {VERSION} is up to date (checked {}).", checked.unwrap_or_default()), good())),
            _ => checked.map(|c| (format!("Last checked {c}."), text_dim())),
        }
    }

    pub fn update_statusbar(&mut self, ui: &mut egui::Ui) {
        let Some(rel) = self.updater.release() else { return };
        let label = match self.updater.phase() {
            Phase::Downloading { done, total } => format!("Downloading update {:.0}%", done as f32 / total.max(1) as f32 * 100.0),
            Phase::Ready(_) => "Restart to update".into(),
            Phase::Installing(_) | Phase::Installed(_) => "Installing update…".into(),
            _ => format!("Update available: {}", rel.version),
        };
        ui.label(RichText::new("·").size(11.0).color(text_faint()));
        if ui.add(egui::Label::new(RichText::new(label).size(11.0).strong().color(accent())).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.updater.prompt_open = true;
        }
    }

    pub fn update_window(&mut self, ctx: &egui::Context) {
        if !self.updater.prompt_open {
            return;
        }
        let Some(rel) = self.updater.release() else {
            self.updater.prompt_open = false;
            return;
        };
        let phase = self.updater.phase();
        let frame = egui::Frame::new().fill(card_bg()).stroke(Stroke::new(1.0_f32, card_border())).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(22));
        let modal = egui::Modal::new(egui::Id::new("neatcraft_update")).frame(frame).show(ctx, |ui| {
            ui.set_width(430.0);
            let title = match &phase {
                Phase::Downloading { .. } => format!("Downloading NeatCraft {}", rel.version),
                Phase::Ready(_) => format!("NeatCraft {} is ready to install", rel.version),
                Phase::Installing(_) | Phase::Installed(_) => format!("Installing NeatCraft {}", rel.version),
                Phase::Failed { .. } => "The update didn't finish".into(),
                _ => format!("NeatCraft {} is available", rel.version),
            };
            ui.horizontal(|ui| {
                if let Some(tex) = &self.app_icon {
                    ui.image((tex.id(), vec2(44.0, 44.0)));
                    ui.add_space(6.0);
                }
                ui.vertical(|ui| {
                    ui.add_space(3.0);
                    ui.label(RichText::new(title).size(17.0).strong().color(text()));
                    ui.label(RichText::new(format!("You have version {VERSION}.")).size(12.5).color(text_dim()));
                });
            });
            ui.add_space(12.0);
            let say = |ui: &mut egui::Ui, s: &str| ui.add(egui::Label::new(RichText::new(s).size(13.0).color(text())).wrap());
            let right = egui::Layout::right_to_left(egui::Align::Center);
            match &phase {
                Phase::Downloading { done, total } => {
                    usage_bar(ui, 430.0, *done as f32 / (*total).max(1) as f32, accent());
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("{} of {}", fsutil::human_bytes(*done), fsutil::human_bytes(*total))).size(12.0).color(text_dim()));
                    ui.add_space(12.0);
                    ui.with_layout(right, |ui| {
                        if action_button(ui, "Hide", false).clicked() {
                            self.updater.prompt_open = false;
                        }
                        if action_button(ui, "Cancel", false).clicked() {
                            self.updater.cancel_download();
                        }
                    });
                }
                Phase::Ready(_) => {
                    say(ui, &format!("The download was checked against its published checksum. {}", self.updater.install.install_note()));
                    ui.add_space(14.0);
                    ui.with_layout(right, |ui| {
                        if action_button(ui, "Install and Restart", true).clicked() {
                            self.updater.install();
                        }
                        if action_button(ui, "Later", false).clicked() {
                            self.updater.prompt_open = false;
                        }
                    });
                }
                Phase::Installing(_) | Phase::Installed(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        say(ui, "This takes a few seconds. NeatCraft will open again by itself.");
                    });
                }
                Phase::Failed { msg, file } => {
                    say(ui, msg);
                    ui.add_space(4.0);
                    say(ui, &format!("You're still using NeatCraft {VERSION}, and it keeps working."));
                    ui.add_space(14.0);
                    ui.with_layout(right, |ui| {
                        match file {
                            Some(f) => {
                                if action_button(ui, "Show Downloaded File", true).clicked() {
                                    fsutil::reveal(f);
                                }
                            }
                            None => {
                                if action_button(ui, "Try Again", true).clicked() {
                                    self.updater.download();
                                }
                            }
                        }
                        if action_button(ui, "Download Page", false).clicked() {
                            fsutil::open_url(&rel.page);
                        }
                        if action_button(ui, "Close", false).clicked() {
                            self.updater.prompt_open = false;
                        }
                    });
                }
                _ => {
                    match &rel.asset {
                        Some(a) => say(ui, &format!("Would you like to download and update now? The download is {}.", fsutil::human_bytes(a.size))),
                        None => say(ui, "Would you like to get it? This copy of NeatCraft can't update itself, so the download page will open in your browser."),
                    };
                    ui.add_space(6.0);
                    ui.hyperlink_to(RichText::new("See what's new").size(12.5).color(accent()), &rel.page);
                    ui.add_space(14.0);
                    ui.with_layout(right, |ui| {
                        if rel.asset.is_some() {
                            if action_button(ui, "Download and Update", true).clicked() {
                                self.updater.download();
                            }
                        } else if action_button(ui, "Open Download Page", true).clicked() {
                            fsutil::open_url(&rel.page);
                            self.updater.prompt_open = false;
                        }
                        if action_button(ui, "Not Now", false).clicked() {
                            self.p.update_remind_at = now_secs() + REMIND_SECS;
                            self.updater.prompt_open = false;
                            self.dirty = true;
                        }
                        if action_button(ui, "Skip This Version", false).clicked() {
                            self.p.update_skipped = Some(rel.version.clone());
                            self.updater.prompt_open = false;
                            self.dirty = true;
                        }
                    });
                }
            }
        });
        // Escape hides the window; a click outside doesn't, so a stray click can't dismiss the question
        if modal.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.updater.prompt_open = false;
        }
    }
}
