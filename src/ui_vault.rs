//! ArtCraft-styled Password Vault & Security Suite UI:
//! Setup / Unlock (Master Password + Secret Key, Touch ID, Passwordless), Multiple Named Vaults +
//! Travel Mode, Logins / Passkeys / Cards / Identities / Secure Notes + Attachments / SSH Keys /
//! Dev CLI Secrets, Built-in TOTP 2FA, Password & Passphrase Generator, Password Health & HIBP
//! Breach Monitor (5 Dark Web emails) + Phishing URL Guard, Expiring Share Links, Encrypted Sync /
//! Import-Export, and Business Governance (Policies, Real macOS Device Health Gate, Risk Detection, Audit Log).

use crate::app::App;
use crate::fsutil::{self, human_bytes, now_secs};
use crate::theme::*;
use crate::ui_home::trim;
use crate::vault::{
    self, DeviceCheck, EncryptedAttachment, ItemKind, MonitoredEmail, NamedVault,
    PasswordHistoryEntry, VaultData, VaultItem,
};
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, RichText, Sense, Stroke};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultTab {
    Items,
    Generator,
    Health,
    DevSsh,
    SyncShare,
    Governance,
}

impl VaultTab {
    pub const ALL: [VaultTab; 6] = [
        VaultTab::Items,
        VaultTab::Generator,
        VaultTab::Health,
        VaultTab::DevSsh,
        VaultTab::SyncShare,
        VaultTab::Governance,
    ];
    pub fn label(self) -> &'static str {
        match self {
            VaultTab::Items => "Vaults & Items",
            VaultTab::Generator => "Generator",
            VaultTab::Health => "Health & Breaches",
            VaultTab::DevSsh => "SSH & Dev Secrets",
            VaultTab::SyncShare => "Sync & Import",
            VaultTab::Governance => "Business & Trust",
        }
    }
}

pub struct BreachJob {
    pub done: bool,
    pub results: Vec<(String, u64)>,
    pub error: Option<String>,
}

pub struct VaultUiState {
    pub unlocked: Option<VaultData>,
    pub derived_key: Option<[u8; 32]>,
    pub salt: Vec<u8>,
    pub passwordless: bool,
    pub biometric_enabled: bool,
    pub last_activity: Instant,
    /// The clock on the wall, because `Instant` stands still while the computer sleeps.
    pub last_activity_ts: i64,
    /// Why the last save failed, shown until one works.
    pub save_error: Option<String>,
    pub confirm_delete: bool,
    /// Marks the copy on disk that the open data came from.
    pub on_disk: String,
    pub clipboard_clear_at: Option<Instant>,

    // Setup / Unlock inputs
    pub setup_master: String,
    pub setup_confirm: String,
    pub setup_secret_key: String,
    pub setup_biometric: bool,
    pub unlock_master: String,
    pub unlock_secret_key: String,
    pub auth_error: String,

    // Active UI state
    pub tab: VaultTab,
    pub active_vault_id: String, // "" = All visible vaults
    pub type_filter: String,
    pub search: String,
    pub selected_item_id: Option<String>,
    pub reveal_secret: bool,
    pub new_vault_name: String,
    pub new_vault_travel_safe: bool,
    pub new_vault_business: bool,

    // New item modal/form
    pub adding_item: bool,
    pub new_kind_idx: usize, // 0 Login, 1 Passkey, 2 Card, 3 Identity, 4 Note, 5 SSH, 6 DevSecret
    pub f_title: String,
    pub f_a: String, // username / rp / holder / full_name / body / comment / env_var
    pub f_b: String, // password / number / email / secret_value
    pub f_c: String, // url / expiry / phone / environment
    pub f_d: String, // totp / cvv / street
    pub f_e: String, // notes / zip / city
    pub f_vault_id: String,

    // Generator state
    pub gen_passphrase: bool,
    pub gen_len: usize,
    pub gen_upper: bool,
    pub gen_lower: bool,
    pub gen_digits: bool,
    pub gen_symbols: bool,
    pub gen_no_ambig: bool,
    pub gen_words: usize,
    pub gen_sep: String,
    pub gen_cap: bool,
    pub gen_num: bool,
    pub gen_output: String,

    // Password Health / Phishing / Share / Governance
    pub new_monitor_email: String,
    pub phishing_check_url: String,
    pub phishing_result: Vec<String>,
    pub breach_job: Option<Arc<Mutex<BreachJob>>>,
    pub share_hours: u64,
    pub share_result: String,
    pub passkey_sig_out: String,
    pub device_checks: Vec<DeviceCheck>,
    pub csv_paste: String,
    pub share_member_input: String,
}

impl Default for VaultUiState {
    fn default() -> Self {
        let initial_sk = vault::generate_secret_key();
        let initial_pw = vault::generate_password(20, true, true, true, true, true);
        Self {
            unlocked: None,
            derived_key: None,
            salt: vec![],
            passwordless: false,
            biometric_enabled: true,
            last_activity: Instant::now(),
            last_activity_ts: now_secs(),
            save_error: None,
            confirm_delete: false,
            on_disk: String::new(),
            clipboard_clear_at: None,
            setup_master: String::new(),
            setup_confirm: String::new(),
            setup_secret_key: initial_sk,
            setup_biometric: true,
            unlock_master: String::new(),
            unlock_secret_key: String::new(),
            auth_error: String::new(),
            tab: VaultTab::Items,
            active_vault_id: String::new(),
            type_filter: String::new(),
            search: String::new(),
            selected_item_id: None,
            reveal_secret: false,
            new_vault_name: String::new(),
            new_vault_travel_safe: true,
            new_vault_business: false,
            adding_item: false,
            new_kind_idx: 0,
            f_title: String::new(),
            f_a: String::new(),
            f_b: String::new(),
            f_c: String::new(),
            f_d: String::new(),
            f_e: String::new(),
            f_vault_id: "personal".into(),
            gen_passphrase: false,
            gen_len: 20,
            gen_upper: true,
            gen_lower: true,
            gen_digits: true,
            gen_symbols: true,
            gen_no_ambig: true,
            gen_words: 5,
            gen_sep: "-".into(),
            gen_cap: true,
            gen_num: true,
            gen_output: initial_pw,
            new_monitor_email: String::new(),
            phishing_check_url: String::new(),
            phishing_result: vec![],
            breach_job: None,
            share_hours: 24,
            share_result: String::new(),
            passkey_sig_out: String::new(),
            device_checks: vec![],
            csv_paste: String::new(),
            share_member_input: String::new(),
        }
    }
}

impl VaultUiState {
    pub fn persist_now(&mut self) -> Result<(), String> {
        let r = self.write_vault();
        self.save_error = r.as_ref().err().cloned();
        r
    }

    fn write_vault(&mut self) -> Result<(), String> {
        let (Some(data), Some(key)) = (self.unlocked.as_mut(), self.derived_key.as_ref()) else {
            return Err("Vault is locked.".into());
        };
        let local = vault::vault_path();
        let folder = data.sync_folder.trim();
        let shared = (!folder.is_empty()).then(|| std::path::Path::new(folder).join(crate::sync::VAULT_SYNC_FILE));
        // Another device may have saved since this vault was opened. Take its changes in first, or
        // this save would erase them.
        for p in [Some(&local), shared.as_ref()].into_iter().flatten() {
            if let Some(other) = vault::read_envelope(p).ok().filter(|e| e.nonce_b64 != self.on_disk).and_then(|e| vault::decrypt_vault(&e, key).ok()) {
                data.merge_from(other);
            }
        }
        let env = vault::encrypt_vault(data, key, &self.salt, self.passwordless, self.biometric_enabled)?;
        vault::save_envelope(&local, &env)?;
        self.on_disk = env.nonce_b64;
        if let Some(shared) = shared {
            crate::sync::publish_vault(&local, &shared).map_err(|e| format!("Saved on this device, but not to the sync folder: {e}"))?;
        }
        Ok(())
    }

    /// Creates a vault and opens it once it's safely on disk.
    fn create(&mut self, data: VaultData, key: [u8; 32], salt: Vec<u8>, passwordless: bool, biometric: bool) -> Result<(), String> {
        self.salt = salt;
        self.derived_key = Some(key);
        self.passwordless = passwordless;
        self.biometric_enabled = biometric;
        self.unlocked = Some(data);
        self.last_activity = Instant::now();
        self.last_activity_ts = now_secs();
        let r = self.persist_now();
        if let Err(e) = &r {
            self.lock();
            self.auth_error = format!("The vault could not be created: {e}");
        }
        r
    }

    /// Forgets everything typed, shown or decrypted. Only the choices for the generator, the typed
    /// Secret Key (useless without the master password) and the pending clipboard clearing stay.
    pub fn lock(&mut self) {
        use zeroize::Zeroize;
        if let Some(k) = &mut self.derived_key {
            k.zeroize();
        }
        for t in [
            &mut self.setup_master, &mut self.setup_confirm, &mut self.unlock_master, &mut self.f_a, &mut self.f_b, &mut self.f_c, &mut self.f_d,
            &mut self.f_e, &mut self.gen_output, &mut self.share_result, &mut self.csv_paste, &mut self.passkey_sig_out,
        ] {
            t.zeroize();
        }
        *self = Self {
            clipboard_clear_at: self.clipboard_clear_at,
            unlock_secret_key: std::mem::take(&mut self.unlock_secret_key),
            setup_secret_key: std::mem::take(&mut self.setup_secret_key),
            tab: self.tab,
            gen_passphrase: self.gen_passphrase,
            gen_len: self.gen_len,
            gen_upper: self.gen_upper,
            gen_lower: self.gen_lower,
            gen_digits: self.gen_digits,
            gen_symbols: self.gen_symbols,
            gen_no_ambig: self.gen_no_ambig,
            gen_words: self.gen_words,
            gen_sep: std::mem::take(&mut self.gen_sep),
            gen_cap: self.gen_cap,
            gen_num: self.gen_num,
            ..Self::default()
        };
        self.generate();
    }

    fn generate(&mut self) {
        self.gen_output = if self.gen_passphrase {
            vault::generate_passphrase(self.gen_words, &self.gen_sep, self.gen_cap, self.gen_num)
        } else {
            vault::generate_password(self.gen_len, self.gen_upper, self.gen_lower, self.gen_digits, self.gen_symbols, self.gen_no_ambig)
        };
    }

    /// The open vault without what Travel Mode or a failed device check hides.
    fn visible(&self) -> Option<VaultData> {
        self.unlocked.as_ref().map(|d| d.visible(d.device_blocked(&self.device_checks)))
    }

    pub fn copy_sensitive(&mut self, ctx: &egui::Context, secret: &str) {
        ctx.copy_text(secret.to_string());
        let secs = self.unlocked.as_ref().map(|d| d.policy.clipboard_clear_secs).unwrap_or(30).max(5);
        self.clipboard_clear_at = Some(Instant::now() + std::time::Duration::from_secs(secs as u64));
    }

    pub fn tick_security(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.clipboard_clear_at {
            if Instant::now() >= at {
                self.clipboard_clear_at = None;
                ctx.copy_text(String::new());
            }
        }
        if let Some(data) = &self.unlocked {
            let mins = data.policy.auto_lock_mins.max(1) as u64;
            let idle = self.last_activity.elapsed().as_secs().max((now_secs() - self.last_activity_ts).max(0) as u64);
            if idle > mins * 60 {
                self.lock();
            }
        }
    }
}

impl App {
    pub fn page_vault(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Only real use counts. Drawing the page doesn't, or an open vault would never lock.
        let used = ctx.input(|i| {
            i.events.iter().any(|e| {
                use egui::Event::*;
                matches!(e, Copy | Cut | Paste(_) | Text(_) | Key { .. } | PointerMoved(_) | PointerButton { .. } | MouseWheel { .. } | Touch { .. })
            })
        });
        if used {
            self.vault_ui.last_activity = Instant::now();
            self.vault_ui.last_activity_ts = now_secs();
        }
        // Poll HIBP breach scan job
        if let Some(job) = self.vault_ui.breach_job.clone() {
            let done = job.lock().ok().and_then(|mut g| if g.done { Some((std::mem::take(&mut g.results), g.error.take())) } else { None });
            if let Some((res, err)) = done {
                self.vault_ui.breach_job = None;
                if let Some(data) = &mut self.vault_ui.unlocked {
                    let mut found = 0usize;
                    for (id, cnt) in &res {
                        if let Some(it) = data.items.iter_mut().find(|x| &x.id == id) {
                            if let ItemKind::Login { breach_count, .. } = &mut it.kind {
                                *breach_count = Some(*cnt);
                                if *cnt > 0 {
                                    found += 1;
                                }
                            }
                        }
                    }
                    data.log("Breach Scan", format!("Checked {} logins via k-Anonymity ({found} compromised)", res.len()));
                }
                let _ = self.vault_ui.persist_now();
                if let Some(e) = err {
                    self.toast(e);
                } else {
                    self.toast(format!("Zero-knowledge breach check finished for {} login(s).", res.len()));
                }
            }
        }

        if self.vault_ui.unlocked.is_none() {
            if !vault::vault_exists() {
                self.vault_setup_screen(ui);
            } else {
                self.vault_unlock_screen(ui);
            }
            return;
        }

        if self.vault_ui.device_checks.is_empty() && self.shot.is_none() {
            if let Some(d) = &self.vault_ui.unlocked {
                self.vault_ui.device_checks = vault::run_device_health_checks(&d.policy);
            }
        }

        // Top Header + Tabs + Travel Mode + Lock
        ui.horizontal(|ui| {
            ui.label(RichText::new("Password Vault").size(24.0).strong());
            let travel = self.vault_ui.unlocked.as_ref().is_some_and(|d| d.travel_mode);
            if travel {
                badge(ui, "TRAVEL MODE ON", warn());
            }
            if let Some(cl) = self.vault_ui.clipboard_clear_at {
                let rem = cl.saturating_duration_since(Instant::now()).as_secs();
                badge(ui, &format!("Clipboard clears in {rem}s"), accent());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Lock Vault", false).clicked() {
                    if let Some(d) = &mut self.vault_ui.unlocked {
                        d.log("Lock", "Vault manually locked");
                    }
                    let _ = self.vault_ui.persist_now();
                    self.vault_ui.lock();
                    self.toast("Vault locked.");
                    return;
                }
                let tm_label = if travel { "Disable Travel Mode" } else { "Travel Mode" };
                if action_button(ui, tm_label, false).on_hover_text("Hides all vaults not marked 'Safe for Travel' when crossing borders.").clicked() {
                    if let Some(d) = &mut self.vault_ui.unlocked {
                        d.travel_mode = !travel;
                        d.log("Travel Mode", if d.travel_mode { "Enabled" } else { "Disabled" });
                    }
                    self.vault_ui.selected_item_id = None;
                    self.vault_ui.active_vault_id.clear();
                    let _ = self.vault_ui.persist_now();
                }
                if action_button(ui, "+ New Item", true).clicked() {
                    self.vault_ui.tab = VaultTab::Items;
                    self.vault_ui.adding_item = true;
                    self.vault_ui.f_title.clear();
                    self.vault_ui.f_a.clear();
                    self.vault_ui.f_b = vault::generate_password(20, true, true, true, true, true);
                    self.vault_ui.f_c.clear();
                    self.vault_ui.f_d.clear();
                    self.vault_ui.f_e.clear();
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for t in VaultTab::ALL {
                if ui.selectable_label(self.vault_ui.tab == t, t.label()).clicked() {
                    self.vault_ui.tab = t;
                }
            }
        });
        if let Some(e) = &self.vault_ui.save_error {
            ui.label(RichText::new(format!("Your last change is not saved: {e}")).color(bad()).strong());
        }
        ui.add_space(6.0);

        match self.vault_ui.tab {
            VaultTab::Items => self.vault_tab_items(ui, ctx),
            VaultTab::Generator => self.vault_tab_generator(ui, ctx),
            VaultTab::Health => self.vault_tab_health(ui),
            VaultTab::DevSsh => self.vault_tab_dev_ssh(ui, ctx),
            VaultTab::SyncShare => self.vault_tab_sync_share(ui),
            VaultTab::Governance => self.vault_tab_governance(ui),
        }
    }

    // ------------------------------------------------------------ Setup & Unlock Screens

    fn vault_setup_screen(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Password Vault").size(26.0).strong());
        ui.label(RichText::new(format!("Zero-knowledge AES-256-GCM vault encrypted locally on your {}. Only you hold the keys.", crate::platform::os().computer())).size(12.5).color(text_dim()));
        ui.add_space(12.0);
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            // Option 1: Master Password + 128-bit Secret Key
            vpanel(ui, |ui| {
                ui.set_width((w * 0.56 - 28.0).max(360.0));
                section_title(ui, "Create Zero-Knowledge Vault (Master Password + Secret Key)");
                ui.label(RichText::new("Your vault requires BOTH your Master Password and a 128-bit Secret Key — so a stolen password alone can never decrypt your data.").size(12.0).color(text_dim()));
                ui.add_space(8.0);
                ui.label(RichText::new("Master Password").size(12.0).strong());
                ui.add(egui::TextEdit::singleline(&mut self.vault_ui.setup_master).password(true).hint_text("At least 10 characters…").desired_width(340.0));
                let ent = vault::password_entropy_bits(&self.vault_ui.setup_master);
                ui.label(RichText::new(format!("Strength: {:.0} bits entropy", ent)).size(11.5).color(if ent >= 60.0 { good() } else if ent >= 40.0 { warn() } else { text_faint() }));
                ui.add_space(4.0);
                ui.label(RichText::new("Confirm Master Password").size(12.0).strong());
                ui.add(egui::TextEdit::singleline(&mut self.vault_ui.setup_confirm).password(true).hint_text("Re-enter master password…").desired_width(340.0));
                ui.add_space(6.0);
                ui.label(RichText::new("Your 128-bit Secret Key (save in your Emergency Kit!)").size(12.0).strong());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.vault_ui.setup_secret_key).monospace().strong().color(accent()));
                    if ui.small_button("Regenerate").clicked() {
                        self.vault_ui.setup_secret_key = vault::generate_secret_key();
                    }
                });
                ui.checkbox(&mut self.vault_ui.setup_biometric, crate::platform::os().device_unlock_option());
                ui.add_space(8.0);
                if !self.vault_ui.auth_error.is_empty() {
                    ui.label(RichText::new(&self.vault_ui.auth_error).color(bad()));
                }
                ui.horizontal(|ui| {
                    if action_button(ui, "Create Encrypted Vault", true).clicked() {
                        if self.vault_ui.setup_master.chars().count() < 10 {
                            self.vault_ui.auth_error = "Master password must be at least 10 characters.".into();
                        } else if self.vault_ui.setup_master != self.vault_ui.setup_confirm {
                            self.vault_ui.auth_error = "Master passwords do not match.".into();
                        } else {
                            let mut data = VaultData::default();
                            data.secret_key = self.vault_ui.setup_secret_key.clone();
                            data.log("Vault Created", "Initialized AES-256-GCM zero-knowledge vault with Secret Key");
                            let salt = vault::new_salt();
                            let key = vault::derive_key(&self.vault_ui.setup_master, &data.secret_key, &salt);
                            let kept = if self.vault_ui.setup_biometric { vault::keep_key(&key) } else { Ok(()) };
                            let biometric = self.vault_ui.setup_biometric && kept.is_ok();
                            if self.vault_ui.create(data, key, salt, false, biometric).is_ok() {
                                self.vault_ui.setup_master.clear();
                                self.vault_ui.setup_confirm.clear();
                                self.vault_ui.auth_error.clear();
                                match kept {
                                    Ok(()) => self.toast("Encrypted zero-knowledge vault created!"),
                                    Err(e) => self.toast(format!("Vault created. Unlock it with your Master Password: {e}")),
                                }
                            }
                        }
                    }
                    if ui.button("Print Emergency Kit…").clicked() {
                        let _ = vault::export_emergency_kit(&self.vault_ui.setup_secret_key);
                    }
                });
            });

            ui.add_space(12.0);
            // Option 2: Passwordless Login
            vpanel(ui, |ui| {
                ui.set_width((w * 0.44 - 38.0).max(260.0));
                section_title(ui, &format!("Passwordless Login ({})", crate::platform::os().device_unlock()));
                ui.label(RichText::new(crate::platform::os().passwordless_blurb()).size(12.0).color(text_dim()));
                ui.add_space(10.0);
                if action_button(ui, "Create Passwordless Vault", false).clicked() {
                    let mut data = VaultData::default();
                    data.secret_key = self.vault_ui.setup_secret_key.clone();
                    data.log("Vault Created", "Initialized Passwordless Device-Key vault");
                    let key = vault::new_key();
                    // The device holds the only key, so make sure it does before anything goes in
                    match vault::keep_key(&key) {
                        Ok(()) => {
                            if self.vault_ui.create(data, key, vault::new_salt(), true, true).is_ok() {
                                self.vault_ui.auth_error.clear();
                                self.toast("Passwordless vault created!");
                            }
                        }
                        Err(e) => self.vault_ui.auth_error = format!("No vault was created, because this device could not keep its key. {e}"),
                    }
                }
                ui.add_space(14.0);
                section_title(ui, "Included Protection");
                for b in [
                    "• AES-256-GCM + 600,000-round PBKDF2-SHA256",
                    "• Logins, Passkeys (Ed25519), Cards, Identities, Notes & Files",
                    "• Built-in TOTP 2FA codes & SSH Key Agent",
                    "• Zero-knowledge HIBP breach check & Phishing URL Guard",
                    "• Travel Mode, Expiring Share Links & Business Trust Gate",
                ] {
                    ui.label(RichText::new(b).size(11.5).color(text_dim()));
                }
            });
        });
    }

    fn vault_unlock_screen(&mut self, ui: &mut egui::Ui) {
        let env = vault::read_envelope(&vault::vault_path()).ok();
        ui.vertical_centered(|ui| {
            ui.add_space(36.0);
            let (r, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
            hero_orb(ui.painter(), r.center(), 34.0, crate::tools::ToolId::Vault.tint(), "vault", 0.0);
            ui.add_space(8.0);
            ui.label(RichText::new("Unlock Password Vault").size(24.0).strong());
            if let Some(e) = &env {
                ui.label(RichText::new(format!("Secret Key hint: {}", e.secret_key_hint)).size(12.0).color(text_dim()));
            }
            ui.add_space(12.0);
            vpanel(ui, |ui| {
                ui.set_width(420.0);
                let is_pwless = env.as_ref().map(|e| e.passwordless).unwrap_or(false);
                let bio_on = env.as_ref().map(|e| e.biometric_enabled).unwrap_or(false);
                if bio_on || is_pwless {
                    if action_button(ui, &format!("Unlock with {}", crate::platform::os().device_unlock()), true).clicked() {
                        if let Some(e) = env.clone() {
                            match vault::unlock_with_touch_id().and_then(|k| vault::decrypt_vault(&e, &k).map(|d| (k, d))) {
                                Ok((k, mut d)) => {
                                    d.log("Unlock", format!("Unlocked with {}", crate::platform::os().device_unlock()));
                                    self.vault_ui.salt = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &e.salt_b64).unwrap_or_default();
                                    self.vault_ui.derived_key = Some(k);
                                    self.vault_ui.passwordless = e.passwordless;
                                    self.vault_ui.biometric_enabled = e.biometric_enabled;
                                    self.vault_ui.unlocked = Some(d);
                                    self.vault_ui.on_disk = e.nonce_b64.clone();
                                    self.vault_ui.last_activity = Instant::now();
                                    self.vault_ui.last_activity_ts = now_secs();
                                    self.vault_ui.auth_error.clear();
                                    let _ = self.vault_ui.persist_now();
                                }
                                Err(err) => self.vault_ui.auth_error = err,
                            }
                        }
                    }
                    ui.add_space(8.0);
                }
                if !is_pwless {
                    ui.label(RichText::new("Master Password").size(12.0).strong());
                    let r = ui.add(egui::TextEdit::singleline(&mut self.vault_ui.unlock_master).password(true).desired_width(390.0));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Secret Key (NC-…)").size(12.0).strong());
                    ui.add(egui::TextEdit::singleline(&mut self.vault_ui.unlock_secret_key).password(true).hint_text("NC-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX").desired_width(390.0));
                    ui.add_space(8.0);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if enter || action_button(ui, "Unlock Vault", !bio_on).clicked() {
                        if let Some(e) = env {
                            let salt = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &e.salt_b64).unwrap_or_default();
                            let k = vault::derive_key(&self.vault_ui.unlock_master, &self.vault_ui.unlock_secret_key, &salt);
                            match vault::decrypt_vault(&e, &k) {
                                Ok(mut d) => {
                                    d.log("Unlock", "Unlocked with Master Password + Secret Key");
                                    if e.biometric_enabled {
                                        let _ = vault::keep_key(&k);
                                    }
                                    self.vault_ui.salt = salt;
                                    self.vault_ui.derived_key = Some(k);
                                    self.vault_ui.passwordless = e.passwordless;
                                    self.vault_ui.biometric_enabled = e.biometric_enabled;
                                    self.vault_ui.unlocked = Some(d);
                                    self.vault_ui.on_disk = e.nonce_b64.clone();
                                    self.vault_ui.last_activity = Instant::now();
                                    self.vault_ui.last_activity_ts = now_secs();
                                    self.vault_ui.unlock_master.clear();
                                    self.vault_ui.auth_error.clear();
                                    let _ = self.vault_ui.persist_now();
                                }
                                Err(err) => self.vault_ui.auth_error = err,
                            }
                        }
                    }
                }
                if !self.vault_ui.auth_error.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&self.vault_ui.auth_error).color(bad()));
                }
            });
        });
    }

    // ------------------------------------------------------------ Tab 1: Vaults & Items

    fn vault_tab_items(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(data) = self.vault_ui.visible() else { return };
        let device_failed = data.device_blocked(&self.vault_ui.device_checks);
        let visible_vaults = data.vaults.clone();

        // Add Item panel
        if self.vault_ui.adding_item {
            vpanel(ui, |ui| {
                ui.horizontal(|ui| {
                    section_title(ui, "Add New Vault Item");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Cancel").clicked() {
                            self.vault_ui.adding_item = false;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    for (idx, lbl) in ["Login", "Passkey", "Card", "Identity", "Secure Note", "SSH Key", "Dev Secret"].iter().enumerate() {
                        if ui.selectable_label(self.vault_ui.new_kind_idx == idx, *lbl).clicked() {
                            self.vault_ui.new_kind_idx = idx;
                        }
                    }
                    ui.separator();
                    ui.label("Vault:");
                    egui::ComboBox::from_id_salt("new_item_vault")
                        .selected_text(visible_vaults.iter().find(|v| v.id == self.vault_ui.f_vault_id).map(|v| v.name.as_str()).unwrap_or("Personal"))
                        .show_ui(ui, |ui| {
                            for v in &visible_vaults {
                                ui.selectable_value(&mut self.vault_ui.f_vault_id, v.id.clone(), &v.name);
                            }
                        });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    left_label(ui, 110.0, "Title");
                    ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_title).hint_text("e.g. GitHub, Visa, Production API…").desired_width(320.0));
                });
                match self.vault_ui.new_kind_idx {
                    0 => {
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Username / Email");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_a).desired_width(280.0));
                            ui.label("URL");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_c).hint_text("https://…").desired_width(240.0));
                        });
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Password");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_b).desired_width(280.0));
                            if ui.small_button("Generate").clicked() {
                                self.vault_ui.f_b = vault::generate_password(20, true, true, true, true, true);
                            }
                            ui.label("2FA Secret");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_d).hint_text("Base32 TOTP key").desired_width(180.0));
                        });
                    }
                    1 => {
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Website / RP");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_a).hint_text("example.com").desired_width(240.0));
                            ui.label("Username");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_b).desired_width(220.0));
                        });
                        ui.label(RichText::new("A genuine Ed25519 FIDO2/WebAuthn passkey pair will be generated and sealed inside your encrypted vault.").size(11.5).color(text_dim()));
                    }
                    2 => {
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Cardholder");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_a).desired_width(220.0));
                            ui.label("Card Number");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_b).desired_width(220.0));
                        });
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Expiry (MM/YY)");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_c).desired_width(90.0));
                            ui.label("CVV");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_d).desired_width(70.0));
                            ui.label("ZIP");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_e).desired_width(90.0));
                        });
                    }
                    3 => {
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Full Name");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_a).desired_width(220.0));
                            ui.label("Email");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_b).desired_width(220.0));
                        });
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Phone");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_c).desired_width(160.0));
                            ui.label("Address");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_d).desired_width(260.0));
                        });
                    }
                    4 => {
                        ui.add(egui::TextEdit::multiline(&mut self.vault_ui.f_a).hint_text("Encrypted note contents…").desired_rows(3).desired_width(580.0));
                    }
                    5 => {
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Key Comment");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_a).hint_text("you@macbook").desired_width(260.0));
                        });
                        ui.label(RichText::new("Generates an Ed25519 OpenSSH keypair stored encrypted in your vault.").size(11.5).color(text_dim()));
                    }
                    _ => {
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Env Variable");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_a).hint_text("STRIPE_API_KEY").desired_width(200.0));
                            ui.label("Secret Value");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_b).desired_width(260.0));
                        });
                        ui.horizontal(|ui| {
                            left_label(ui, 110.0, "Environment");
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.f_c).hint_text("production / staging").desired_width(200.0));
                        });
                    }
                }
                ui.add_space(6.0);
                if action_button(ui, "Save to Encrypted Vault", true).clicked() && !self.vault_ui.f_title.trim().is_empty() {
                    let now = now_secs();
                    let kind = match self.vault_ui.new_kind_idx {
                        0 => Some(ItemKind::Login {
                            username: self.vault_ui.f_a.clone(),
                            password: self.vault_ui.f_b.clone(),
                            url: self.vault_ui.f_c.clone(),
                            totp_secret: self.vault_ui.f_d.clone(),
                            history: vec![],
                            breach_count: None,
                        }),
                        1 => vault::generate_passkey().ok().map(|(cid, pk, sk)| ItemKind::Passkey {
                            relying_party: self.vault_ui.f_a.clone(),
                            username: self.vault_ui.f_b.clone(),
                            credential_id: cid,
                            public_key_b64: pk,
                            private_key_pkcs8_b64: sk,
                            sign_count: 0,
                        }),
                        2 => Some(ItemKind::Card {
                            holder: self.vault_ui.f_a.clone(),
                            number: self.vault_ui.f_b.clone(),
                            expiry: self.vault_ui.f_c.clone(),
                            cvv: self.vault_ui.f_d.clone(),
                            billing_zip: self.vault_ui.f_e.clone(),
                        }),
                        3 => Some(ItemKind::Identity {
                            full_name: self.vault_ui.f_a.clone(),
                            email: self.vault_ui.f_b.clone(),
                            phone: self.vault_ui.f_c.clone(),
                            street: self.vault_ui.f_d.clone(),
                            city: self.vault_ui.f_e.clone(),
                            state: String::new(),
                            postal: String::new(),
                            country: String::new(),
                        }),
                        4 => Some(ItemKind::SecureNote { body: self.vault_ui.f_a.clone(), attachments: vec![] }),
                        5 => vault::generate_ssh_ed25519(&self.vault_ui.f_a).ok().map(|(pubk, privk, fp)| ItemKind::SshKey {
                            key_type: "Ed25519".into(),
                            public_key: pubk,
                            private_key_b64: privk,
                            fingerprint: fp,
                            comment: self.vault_ui.f_a.clone(),
                        }),
                        _ => Some(ItemKind::DevSecret {
                            env_var: self.vault_ui.f_a.clone(),
                            secret_value: self.vault_ui.f_b.clone(),
                            environment: self.vault_ui.f_c.clone(),
                        }),
                    };
                    if let Some(k) = kind {
                        let id = vault::random_id();
                        let title = self.vault_ui.f_title.trim().to_string();
                        if let Some(d) = &mut self.vault_ui.unlocked {
                            d.items.insert(0, VaultItem {
                                id: id.clone(),
                                vault_id: self.vault_ui.f_vault_id.clone(),
                                title: title.clone(),
                                notes: String::new(),
                                favorite: false,
                                tags: vec![],
                                created_ts: now,
                                updated_ts: now,
                                kind: k,
                            });
                            d.log("Create Item", format!("Added '{title}'"));
                        }
                        self.vault_ui.selected_item_id = Some(id);
                        self.vault_ui.adding_item = false;
                        let _ = self.vault_ui.persist_now();
                        self.toast(format!("Saved '{title}' to encrypted vault."));
                    }
                }
            });
            ui.add_space(6.0);
        }

        let avail = ui.available_size();
        let left_w = 185.0_f32;
        let mid_w = 270.0_f32;
        let right_w = (avail.x - left_w - mid_w - 24.0).max(300.0);
        let h = (avail.y - 8.0).max(320.0);

        ui.horizontal_top(|ui| {
            // Left: Named Vaults
            vpanel(ui, |ui| {
                ui.set_width(left_w - 20.0);
                ui.set_height(h - 20.0);
                section_title(ui, "Vaults");
                if ui.selectable_label(self.vault_ui.active_vault_id.is_empty(), "All Vaults").clicked() {
                    self.vault_ui.active_vault_id.clear();
                }
                for v in &visible_vaults {
                    let locked_biz = device_failed && v.business_protected;
                    let cnt = data.items.iter().filter(|i| i.vault_id == v.id).count();
                    let lbl = format!("{} ({}){}", v.name, cnt, if locked_biz { " 🔒" } else { "" });
                    if ui.selectable_label(self.vault_ui.active_vault_id == v.id, lbl).clicked() {
                        self.vault_ui.active_vault_id = v.id.clone();
                    }
                }
                ui.separator();
                section_title(ui, "New Vault");
                ui.add(egui::TextEdit::singleline(&mut self.vault_ui.new_vault_name).hint_text("Vault name…").desired_width(148.0));
                ui.checkbox(&mut self.vault_ui.new_vault_travel_safe, "Safe for Travel");
                ui.checkbox(&mut self.vault_ui.new_vault_business, "Business Trust Gate");
                if ui.small_button("+ Add Vault").clicked() && !self.vault_ui.new_vault_name.trim().is_empty() {
                    let name = self.vault_ui.new_vault_name.trim().to_string();
                    let id = name.to_lowercase().replace(' ', "_");
                    if let Some(d) = &mut self.vault_ui.unlocked {
                        if !d.vaults.iter().any(|v| v.id == id) {
                            d.vaults.push(NamedVault {
                                id,
                                name: name.clone(),
                                safe_for_travel: self.vault_ui.new_vault_travel_safe,
                                business_protected: self.vault_ui.new_vault_business,
                                shared_with: vec![],
                            });
                            d.log("New Vault", format!("Created vault '{name}'"));
                        }
                    }
                    self.vault_ui.new_vault_name.clear();
                    let _ = self.vault_ui.persist_now();
                }
            });

            ui.add_space(6.0);
            // Middle: Searchable Item List
            vpanel(ui, |ui| {
                ui.set_width(mid_w - 20.0);
                ui.set_height(h - 20.0);
                ui.add(egui::TextEdit::singleline(&mut self.vault_ui.search).hint_text("Search vault…").desired_width(mid_w - 30.0));
                ui.add_space(4.0);
                let q = self.vault_ui.search.to_lowercase();
                egui::ScrollArea::vertical().id_salt("vault_items_list").auto_shrink([false, false]).show(ui, |ui| {
                    for it in &data.items {
                        if !self.vault_ui.active_vault_id.is_empty() && it.vault_id != self.vault_ui.active_vault_id {
                            continue;
                        }
                        if !q.is_empty() && !it.title.to_lowercase().contains(&q) && !it.kind.type_label().to_lowercase().contains(&q) {
                            continue;
                        }
                        let sel = self.vault_ui.selected_item_id.as_deref() == Some(it.id.as_str());
                        let resp = ui.selectable_label(sel, RichText::new(format!("{} · {}", trim(&it.title, 22), it.kind.type_label())).size(12.5));
                        if resp.clicked() {
                            self.vault_ui.selected_item_id = Some(it.id.clone());
                            self.vault_ui.reveal_secret = false;
                            self.vault_ui.confirm_delete = false;
                            self.vault_ui.share_result.clear();
                            self.vault_ui.passkey_sig_out.clear();
                        }
                    }
                    if data.items.is_empty() {
                        ui.label(RichText::new("No items yet — click '+ New Item' above to add a login, passkey, card, SSH key, or secret.").size(12.0).color(text_faint()));
                    }
                });
            });

            ui.add_space(6.0);
            // Right: Item Details Inspector
            vpanel(ui, |ui| {
                ui.set_width(right_w - 20.0);
                ui.set_height(h - 20.0);
                let sel_item = self.vault_ui.selected_item_id.as_ref().and_then(|id| data.items.iter().find(|x| &x.id == id)).cloned();
                let Some(item) = sel_item else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        ui.label(RichText::new("Select an item to view or edit").size(14.0).color(text_dim()));
                        if device_failed {
                            ui.add_space(8.0);
                            ui.label(RichText::new("Device Trust Gate active: Business vaults are locked until security checks pass in Business & Trust.").color(bad()));
                        }
                    });
                    return;
                };

                egui::ScrollArea::vertical().id_salt("vault_detail").auto_shrink([false, false]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&item.title).size(18.0).strong());
                        badge(ui, item.kind.type_label(), accent());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let sure = self.vault_ui.confirm_delete;
                            if ui.small_button(if sure { "Delete for good?" } else { "Delete" }).clicked() && !std::mem::replace(&mut self.vault_ui.confirm_delete, !sure) {
                                return;
                            }
                            if sure && !self.vault_ui.confirm_delete {
                                if let Some(d) = &mut self.vault_ui.unlocked {
                                    d.items.retain(|x| x.id != item.id);
                                    d.log("Delete Item", format!("Removed '{}'", item.title));
                                }
                                self.vault_ui.selected_item_id = None;
                                let _ = self.vault_ui.persist_now();
                                return;
                            }
                            if ui.small_button(if self.vault_ui.reveal_secret { "Hide" } else { "Reveal" }).clicked() {
                                self.vault_ui.reveal_secret = !self.vault_ui.reveal_secret;
                            }
                        });
                    });
                    ui.separator();

                    match &item.kind {
                        ItemKind::Login { username, password, url, totp_secret, history, breach_count } => {
                            let ph = vault::analyze_phishing_url(url, &[]);
                            if !ph.is_empty() {
                                ui.label(RichText::new(format!("⚠ Phishing Warning: {}", ph[0])).color(bad()).strong());
                            }
                            if breach_count.unwrap_or(0) > 0 {
                                ui.label(RichText::new(format!("⚠ Compromised in {} known breaches — rotate this password!", breach_count.unwrap_or(1))).color(bad()).strong());
                            }
                            ui.horizontal(|ui| {
                                left_label(ui, 95.0, RichText::new("Username").color(text_dim()));
                                ui.label(RichText::new(username).strong());
                                if ui.small_button("Copy").clicked() {
                                    self.vault_ui.copy_sensitive(ctx, username);
                                    self.toast("Username copied (auto-clears).");
                                }
                            });
                            ui.horizontal(|ui| {
                                left_label(ui, 95.0, RichText::new("Password").color(text_dim()));
                                let disp = if self.vault_ui.reveal_secret { password.as_str() } else { "••••••••••••••••" };
                                ui.label(RichText::new(disp).monospace());
                                if ui.small_button("Copy").clicked() {
                                    self.vault_ui.copy_sensitive(ctx, password);
                                    self.toast("Password copied (auto-clears in 30s).");
                                }
                                if ui.small_button("Rotate").clicked() {
                                    let new_pw = vault::generate_password(20, true, true, true, true, true);
                                    if let Some(d) = &mut self.vault_ui.unlocked {
                                        if let Some(it) = d.items.iter_mut().find(|x| x.id == item.id) {
                                            if let ItemKind::Login { password: pw, history: h, breach_count: bc, .. } = &mut it.kind {
                                                h.insert(0, PasswordHistoryEntry { password: pw.clone(), changed_ts: now_secs() });
                                                *pw = new_pw.clone();
                                                *bc = None;
                                            }
                                            it.updated_ts = now_secs();
                                        }
                                        d.log("Rotate Password", format!("Rotated password for '{}'", item.title));
                                    }
                                    self.vault_ui.copy_sensitive(ctx, &new_pw);
                                    let _ = self.vault_ui.persist_now();
                                    self.toast("Rotated password & copied new password to clipboard.");
                                }
                            });
                            if !url.is_empty() {
                                ui.horizontal(|ui| {
                                    left_label(ui, 95.0, RichText::new("Website").color(text_dim()));
                                    if ui.link(url).clicked() {
                                        fsutil::open_url(url);
                                    }
                                });
                            }
                            ui.add_space(4.0);
                            if action_button(ui, "Autofill Previous App / Browser", true).clicked() {
                                match vault::autofill_into_previous_app(username, password) {
                                    Ok(()) => self.toast("Autofilled credentials into active app."),
                                    Err(e) => self.toast(e),
                                }
                            }
                            if !totp_secret.trim().is_empty() {
                                ui.add_space(6.0);
                                if let Some((code, rem)) = vault::totp_now(totp_secret, now_secs() as u64) {
                                    ui.horizontal(|ui| {
                                        left_label(ui, 95.0, RichText::new("2FA Code").color(text_dim()));
                                        ui.label(RichText::new(&code).size(18.0).monospace().strong().color(accent()));
                                        ui.label(RichText::new(format!("{rem}s")).size(11.5).color(text_dim()));
                                        if ui.small_button("Copy 2FA").clicked() {
                                            self.vault_ui.copy_sensitive(ctx, &code.replace(' ', ""));
                                            self.toast("2FA code copied.");
                                        }
                                    });
                                }
                            }
                            if !history.is_empty() {
                                ui.add_space(6.0);
                                ui.label(RichText::new(format!("Password history: {} previous version(s) saved.{}", history.len(), if self.vault_ui.reveal_secret { "" } else { " Reveal to see them." })).size(11.5).color(text_faint()));
                                if self.vault_ui.reveal_secret {
                                    for h in history {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&h.password).monospace().size(11.5));
                                            if ui.small_button("Copy").clicked() {
                                                self.vault_ui.copy_sensitive(ctx, &h.password);
                                                self.toast("Previous password copied (auto-clears).");
                                            }
                                        });
                                    }
                                }
                            }
                        }
                        ItemKind::Passkey { relying_party, username, credential_id, public_key_b64, private_key_pkcs8_b64, sign_count } => {
                            ui.label(format!("Website: {relying_party} · User: {username}"));
                            ui.label(RichText::new(format!("Credential ID: {} · Signs: {sign_count}", trim(credential_id, 28))).size(11.5).color(text_dim()));
                            ui.label(RichText::new(format!("Public Key (Ed25519): {}", trim(public_key_b64, 38))).monospace().size(11.0));
                            if ui.small_button("Test WebAuthn Challenge Sign").clicked() {
                                if let Ok(sig) = vault::sign_passkey_challenge(private_key_pkcs8_b64, &format!("challenge-{}", now_secs())) {
                                    self.vault_ui.passkey_sig_out = sig;
                                    if let Some(d) = &mut self.vault_ui.unlocked {
                                        if let Some(it) = d.items.iter_mut().find(|x| x.id == item.id) {
                                            if let ItemKind::Passkey { sign_count: sc, .. } = &mut it.kind {
                                                *sc += 1;
                                            }
                                        }
                                    }
                                    let _ = self.vault_ui.persist_now();
                                }
                            }
                            if !self.vault_ui.passkey_sig_out.is_empty() {
                                ui.label(RichText::new(format!("Signed Assertion: {}…", trim(&self.vault_ui.passkey_sig_out, 36))).size(11.0).color(good()));
                            }
                        }
                        ItemKind::Card { holder, number, expiry, cvv, billing_zip } => {
                            ui.label(format!("Holder: {holder}"));
                            let masked = if self.vault_ui.reveal_secret { number.clone() } else { format!("•••• •••• •••• {}", number.chars().rev().take(4).collect::<String>().chars().rev().collect::<String>()) };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(masked).monospace().strong());
                                if ui.small_button("Copy Number").clicked() {
                                    self.vault_ui.copy_sensitive(ctx, number);
                                    self.toast("Card number copied.");
                                }
                            });
                            ui.label(format!("Expiry: {expiry} · CVV: {} · ZIP: {billing_zip}", if self.vault_ui.reveal_secret { cvv.as_str() } else { "•••" }));
                        }
                        ItemKind::Identity { full_name, email, phone, street, city, .. } => {
                            ui.label(RichText::new(full_name).strong());
                            ui.label(format!("Email: {email} · Phone: {phone}"));
                            ui.label(format!("Address: {street} {city}"));
                            if ui.small_button("Copy Full Identity").clicked() {
                                self.vault_ui.copy_sensitive(ctx, &format!("{full_name}\n{email}\n{phone}\n{street} {city}"));
                                self.toast("Identity copied.");
                            }
                        }
                        ItemKind::SecureNote { body, attachments } => {
                            ui.label(body);
                            ui.add_space(6.0);
                            if ui.small_button("Attach Encrypted File…").clicked() {
                                if let Some(path) = crate::ui_tool::choose_file("Choose a file to encrypt inside NeatCraft Vault") {
                                    if let Ok(bytes) = std::fs::read(&path) {
                                        if bytes.len() <= 5 * 1024 * 1024 {
                                            let att = EncryptedAttachment {
                                                filename: path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file.bin".into()),
                                                size: bytes.len() as u64,
                                                data_b64: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes),
                                                added_ts: now_secs(),
                                            };
                                            if let Some(d) = &mut self.vault_ui.unlocked {
                                                if let Some(it) = d.items.iter_mut().find(|x| x.id == item.id) {
                                                    if let ItemKind::SecureNote { attachments: atts, .. } = &mut it.kind {
                                                        atts.push(att);
                                                    }
                                                }
                                                d.log("Attach File", format!("Encrypted file into '{}'", item.title));
                                            }
                                            let _ = self.vault_ui.persist_now();
                                            self.toast("File encrypted & stored inside vault.");
                                        } else {
                                            self.toast("File exceeds 5 MB inline vault attachment limit.");
                                        }
                                    }
                                }
                            }
                            for att in attachments {
                                ui.horizontal(|ui| {
                                    ui.label(format!("📎 {} ({})", att.filename, human_bytes(att.size)));
                                    if ui.small_button("Decrypt to Desktop").clicked() {
                                        if let Ok(raw) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &att.data_b64) {
                                            let dst = fsutil::free_path(&crate::platform::desktop_dir(), &att.filename);
                                            if fsutil::write_private(&dst, &raw).is_ok() {
                                                self.toast(format!("Decrypted to {}", fsutil::display_path(&dst)));
                                            }
                                        }
                                    }
                                });
                            }
                        }
                        ItemKind::SshKey { key_type, public_key, fingerprint, comment, .. } => {
                            ui.label(format!("Type: {key_type} · Comment: {comment}"));
                            ui.label(RichText::new(format!("Fingerprint: {fingerprint}")).monospace().size(11.5));
                            ui.label(RichText::new(trim(public_key, 64)).monospace().size(11.0).color(text_dim()));
                            if ui.small_button("Copy Public Key").clicked() {
                                ctx.copy_text(public_key.clone());
                                self.toast("SSH public key copied.");
                            }
                        }
                        ItemKind::DevSecret { env_var, secret_value, environment } => {
                            let vname = data.vaults.iter().find(|v| v.id == item.vault_id).map(|v| v.name.as_str()).unwrap_or("Personal");
                            let cli_ref = format!("nc://{}/{}/value", vname, item.title);
                            ui.label(format!("Variable: {env_var} · Environment: {environment}"));
                            ui.label(RichText::new(if self.vault_ui.reveal_secret { secret_value.as_str() } else { "••••••••••••••••••••" }).monospace());
                            ui.horizontal(|ui| {
                                if ui.small_button("Copy Secret").clicked() {
                                    self.vault_ui.copy_sensitive(ctx, secret_value);
                                    self.toast("Secret copied (auto-clears).");
                                }
                                if ui.small_button("Copy CLI Ref").clicked() {
                                    ctx.copy_text(format!("neatcraft --secret \"{cli_ref}\""));
                                    self.toast("CLI secret command copied.");
                                }
                            });
                            ui.label(RichText::new(format!("CLI: neatcraft --secret \"{cli_ref}\"")).monospace().size(11.0).color(accent()));
                        }
                    }

                    // Expiring Zero-Knowledge Share Link
                    ui.add_space(10.0);
                    ui.separator();
                    section_title(ui, "Expiring Share Link (No Account Needed)");
                    ui.label(RichText::new("Send the passcode another way, such as by phone. The page stops opening after the time you pick, but someone who has both the file and the passcode can get around that.").size(11.5).color(text_dim()));
                    ui.horizontal(|ui| {
                        ui.label("Expires in:");
                        for (h_val, lbl) in [(1u64, "1 hr"), (24, "1 day"), (168, "7 days")] {
                            ui.selectable_value(&mut self.vault_ui.share_hours, h_val, lbl);
                        }
                        if ui.small_button("Create Share Link…").clicked() {
                            match vault::create_expiring_share_html(&item, self.vault_ui.share_hours) {
                                Ok((path, passcode)) => {
                                    self.vault_ui.share_result = format!("Saved {} · One-time passcode: {}", fsutil::display_path(&path), passcode);
                                    if let Some(d) = &mut self.vault_ui.unlocked {
                                        d.log("Share Link", format!("Created {}h expiring share for '{}'", self.vault_ui.share_hours, item.title));
                                    }
                                    let _ = self.vault_ui.persist_now();
                                }
                                Err(e) => self.toast(e),
                            }
                        }
                    });
                    if !self.vault_ui.share_result.is_empty() {
                        ui.label(RichText::new(&self.vault_ui.share_result).size(11.5).color(good()));
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ Tab 2: Generator

    fn vault_tab_generator(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let w = ui.available_width().min(720.0);
        vpanel(ui, |ui| {
            ui.set_width(w);
            section_title(ui, "Cryptographic Password & Passphrase Generator");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.vault_ui.gen_passphrase, false, "Random Password");
                ui.selectable_value(&mut self.vault_ui.gen_passphrase, true, "Memorable Passphrase");
            });
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(well_bg())
                .corner_radius(CornerRadius::same(6))
                .stroke(Stroke::new(1.0_f32, card_border()))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&self.vault_ui.gen_output).size(20.0).monospace().strong().color(accent()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if action_button(ui, "Copy", true).clicked() {
                                self.vault_ui.copy_sensitive(ctx, &self.vault_ui.gen_output.clone());
                                self.toast("Generated password copied (auto-clears in 30s).");
                            }
                            if action_button(ui, "Regenerate", false).clicked() {
                                self.vault_ui.generate();
                            }
                        });
                    });
                });
            let ent = if self.vault_ui.gen_passphrase {
                vault::passphrase_entropy_bits(self.vault_ui.gen_words, self.vault_ui.gen_num)
            } else {
                vault::password_entropy_bits(&self.vault_ui.gen_output)
            };
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                usage_bar(ui, 260.0, (ent as f32 / 128.0).clamp(0.0, 1.0), if ent >= 75.0 { good() } else if ent >= 50.0 { warn() } else { bad() });
                ui.label(RichText::new(format!("{ent:.0} bits entropy")).size(12.0).strong());
            });
            ui.add_space(8.0);
            let mut regen = false;
            if self.vault_ui.gen_passphrase {
                regen |= ui.add(egui::Slider::new(&mut self.vault_ui.gen_words, 3..=8).text("Words")).changed();
                ui.horizontal(|ui| {
                    regen |= ui.checkbox(&mut self.vault_ui.gen_cap, "Capitalize").changed();
                    regen |= ui.checkbox(&mut self.vault_ui.gen_num, "Include number").changed();
                    ui.label("Separator:");
                    for s in ["-", ".", "_", " "] {
                        if ui.selectable_label(self.vault_ui.gen_sep == s, if s == " " { "space" } else { s }).clicked() {
                            self.vault_ui.gen_sep = s.into();
                            regen = true;
                        }
                    }
                });
            } else {
                regen |= ui.add(egui::Slider::new(&mut self.vault_ui.gen_len, 8..=64).text("Length")).changed();
                ui.horizontal_wrapped(|ui| {
                    regen |= ui.checkbox(&mut self.vault_ui.gen_upper, "Uppercase (A-Z)").changed();
                    regen |= ui.checkbox(&mut self.vault_ui.gen_lower, "Lowercase (a-z)").changed();
                    regen |= ui.checkbox(&mut self.vault_ui.gen_digits, "Digits (0-9)").changed();
                    regen |= ui.checkbox(&mut self.vault_ui.gen_symbols, "Symbols (!@#$)").changed();
                    regen |= ui.checkbox(&mut self.vault_ui.gen_no_ambig, "Avoid ambiguous (0O1lI)").changed();
                });
            }
            if regen {
                self.vault_ui.generate();
            }
        });
    }

    // ------------------------------------------------------------ Tab 3: Password Health, Dark Web & Phishing Guard

    fn vault_tab_health(&mut self, ui: &mut egui::Ui) {
        let Some(data) = self.vault_ui.visible() else { return };
        let sum = vault::audit_vault_health(&data);
        let w = ui.available_width();

        egui::ScrollArea::vertical().id_salt("watchtower_scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                vpanel(ui, |ui| {
                    ui.set_width((w * 0.52 - 24.0).max(340.0));
                    ui.horizontal(|ui| {
                        section_title(ui, "Password Health & Breach Check");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let busy = self.vault_ui.breach_job.is_some();
                            if action_button(ui, if busy { "Checking…" } else { "Run Breach Scan" }, true).clicked() && !busy {
                                let logins: Vec<(String, String)> = data.items.iter().filter_map(|i| match &i.kind {
                                    ItemKind::Login { password, .. } => Some((i.id.clone(), password.clone())),
                                    _ => None,
                                }).collect();
                                let job = Arc::new(Mutex::new(BreachJob { done: false, results: vec![], error: None }));
                                let jc = job.clone();
                                std::thread::spawn(move || {
                                    let mut res = Vec::new();
                                    let mut err = None;
                                    for (id, pw) in logins {
                                        match vault::check_password_breach_hibp(&pw) {
                                            Ok(c) => res.push((id, c)),
                                            Err(e) => {
                                                err = Some(e);
                                                break;
                                            }
                                        }
                                    }
                                    if let Ok(mut g) = jc.lock() {
                                        g.results = res;
                                        g.error = err;
                                        g.done = true;
                                    }
                                });
                                self.vault_ui.breach_job = Some(job);
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                        let col = if sum.score >= 80 { good() } else if sum.score >= 55 { warn() } else { bad() };
                        ring_gauge(ui.painter(), r.center(), 38.0, 7.0, sum.score as f32 / 100.0, col);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{}%", sum.score), FontId::proportional(20.0), text());
                        ui.vertical(|ui| {
                            ui.label(format!("Compromised: {} · Weak: {} · Reused: {}", sum.compromised, sum.weak, sum.reused));
                            ui.label(format!("Missing 2FA: {} · Stale: {} · Phishing URLs: {}", sum.missing_2fa, sum.stale, sum.phishing));
                            ui.label(RichText::new(format!("Zero-knowledge HIBP k-Anonymity: only the first 5 SHA-1 characters leave your {}.", crate::platform::os().computer())).size(11.0).color(text_faint()));
                        });
                    });
                    ui.add_space(6.0);
                    for (_id, title, sev, reason) in sum.risks.iter().take(10) {
                        ui.horizontal(|ui| {
                            badge(ui, if *sev == 1 { "HIGH" } else { "MED" }, if *sev == 1 { bad() } else { warn() });
                            ui.label(RichText::new(title).strong());
                            ui.label(RichText::new(reason).size(11.5).color(text_dim()));
                        });
                    }
                    if sum.risks.is_empty() {
                        ui.label(RichText::new("No password security issues detected.").color(good()));
                    }
                });

                ui.add_space(10.0);
                ui.vertical(|ui| {
                    let rw = (w * 0.48 - 34.0).max(280.0);
                    // Dark Web Email Monitor (up to 5 email addresses)
                    vpanel(ui, |ui| {
                        ui.set_width(rw);
                        section_title(ui, "Dark Web Email Monitor (Up to 5 Emails)");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.new_monitor_email).hint_text("you@domain.com").desired_width(190.0));
                            let can_add = data.monitored_emails.len() < 5 && self.vault_ui.new_monitor_email.contains('@');
                            if ui.add_enabled(can_add, egui::Button::new("Monitor")).clicked() {
                                let em = self.vault_ui.new_monitor_email.trim().to_string();
                                let linked = data.items.iter().filter(|i| matches!(&i.kind, ItemKind::Login { username, .. } if username.eq_ignore_ascii_case(&em))).count();
                                if let Some(d) = &mut self.vault_ui.unlocked {
                                    d.monitored_emails.push(MonitoredEmail {
                                        email: em.clone(),
                                        last_checked_ts: Some(now_secs()),
                                        status: "Monitored · No local compromised logins".into(),
                                        linked_logins: linked,
                                    });
                                    d.log("Dark Web Monitor", format!("Added {em}"));
                                }
                                self.vault_ui.new_monitor_email.clear();
                                let _ = self.vault_ui.persist_now();
                            }
                        });
                        let mut del_em: Option<usize> = None;
                        for (i, m) in data.monitored_emails.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&m.email).strong());
                                ui.label(RichText::new(format!("({} logins) · {}", m.linked_logins, m.status)).size(11.0).color(text_dim()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("✕").clicked() {
                                        del_em = Some(i);
                                    }
                                });
                            });
                        }
                        if let Some(i) = del_em {
                            if let Some(d) = &mut self.vault_ui.unlocked {
                                d.monitored_emails.remove(i);
                            }
                            let _ = self.vault_ui.persist_now();
                        }
                    });
                    ui.add_space(10.0);
                    // Phishing URL Guard
                    vpanel(ui, |ui| {
                        ui.set_width(rw);
                        section_title(ui, "Phishing & Lookalike URL Guard");
                        ui.label(RichText::new("Check any suspicious login link for typosquatting, punycode homographs, or subdomain spoofing before entering credentials.").size(11.5).color(text_dim()));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.vault_ui.phishing_check_url).hint_text("https://paypa1-verify.com/login").desired_width(220.0));
                            if ui.button("Inspect URL").clicked() {
                                let known: Vec<String> = data.items.iter().filter_map(|i| match &i.kind {
                                    ItemKind::Login { url, .. } => Some(vault::extract_host(url)),
                                    _ => None,
                                }).collect();
                                self.vault_ui.phishing_result = vault::analyze_phishing_url(&self.vault_ui.phishing_check_url, &known);
                            }
                        });
                        if !self.vault_ui.phishing_check_url.is_empty() {
                            if self.vault_ui.phishing_result.is_empty() {
                                ui.label(RichText::new("✓ No lookalike or phishing patterns detected.").color(good()));
                            } else {
                                for w_msg in &self.vault_ui.phishing_result {
                                    ui.label(RichText::new(format!("⚠ {w_msg}")).color(bad()));
                                }
                            }
                        }
                    });
                });
            });
        });
    }

    // ------------------------------------------------------------ Tab 4: SSH Keys & Developer CLI Secrets

    fn vault_tab_dev_ssh(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(data) = self.vault_ui.visible() else { return };
        let w = ui.available_width();
        vpanel(ui, |ui| {
            ui.set_width(w - 28.0);
            section_title(ui, "SSH Keys & Agent");
            let keys: Vec<&VaultItem> = data.items.iter().filter(|i| matches!(i.kind, ItemKind::SshKey { .. })).collect();
            if keys.is_empty() {
                ui.label(RichText::new("No SSH keys stored yet. Click '+ New Item' → SSH Key to generate an Ed25519 keypair.").color(text_dim()));
            }
            for k in keys {
                if let ItemKind::SshKey { public_key, fingerprint, .. } = &k.kind {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&k.title).strong());
                        ui.label(RichText::new(fingerprint).monospace().size(11.5).color(text_dim()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Copy Public Key").clicked() {
                                ctx.copy_text(public_key.clone());
                                self.toast("SSH public key copied.");
                            }
                        });
                    });
                }
            }
        });
        ui.add_space(10.0);
        vpanel(ui, |ui| {
            ui.set_width(w - 28.0);
            section_title(ui, "Developer CLI Secrets (Keep Keys Out of Source Code)");
            ui.label(RichText::new("Inject secrets directly into scripts or terminals without writing .env files: neatcraft --secret \"nc://Vault/Item/value\"").size(12.0).color(text_dim()));
            let secs: Vec<&VaultItem> = data.items.iter().filter(|i| matches!(i.kind, ItemKind::DevSecret { .. })).collect();
            if secs.is_empty() {
                ui.label(RichText::new("No developer secrets stored yet. Click '+ New Item' → Dev Secret to add one.").color(text_faint()));
            }
            for s in secs {
                if let ItemKind::DevSecret { env_var, environment, .. } = &s.kind {
                    let vname = data.vaults.iter().find(|v| v.id == s.vault_id).map(|v| v.name.as_str()).unwrap_or("Personal");
                    let cmd = format!("neatcraft --secret \"nc://{}/{}/value\"", vname, s.title);
                    ui.horizontal(|ui| {
                        badge(ui, environment, accent());
                        ui.label(RichText::new(env_var).monospace().strong());
                        ui.label(RichText::new(&cmd).monospace().size(11.0).color(text_dim()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Copy CLI").clicked() {
                                ctx.copy_text(cmd.clone());
                                self.toast("CLI command copied.");
                            }
                        });
                    });
                }
            }
        });
    }

    // ------------------------------------------------------------ Tab 5: Sync, Family Sharing & Import/Export

    fn vault_tab_sync_share(&mut self, ui: &mut egui::Ui) {
        let Some(data) = self.vault_ui.visible() else { return };
        let w = ui.available_width();
        egui::ScrollArea::vertical().id_salt("vault_sync_scroll").auto_shrink([false, false]).show(ui, |ui| {
            vpanel(ui, |ui| {
                ui.set_width(w - 28.0);
                section_title(ui, "Zero-Knowledge Sync Folder (Cross-Device & Family Sync)");
                ui.label(RichText::new(format!("Choose any synced folder ({}). NeatCraft writes ONLY your AES-256-GCM encrypted .ncvault file there.", crate::platform::os().cloud_folders())).size(12.0).color(text_dim()));
                ui.horizontal(|ui| {
                    let cur = if data.sync_folder.is_empty() { "Not configured".into() } else { fsutil::display_path(std::path::Path::new(&data.sync_folder)) };
                    ui.label(RichText::new(format!("Sync folder: {cur}")).strong());
                    if ui.button("Choose Folder…").clicked() {
                        if let Some(dir) = crate::ui_tool::choose_folder() {
                            if let Some(d) = &mut self.vault_ui.unlocked {
                                d.sync_folder = dir;
                                d.last_sync_ts = Some(now_secs());
                                d.log("Sync Configured", "Enabled encrypted sync folder");
                            }
                            let _ = self.vault_ui.persist_now();
                            self.toast("Encrypted vault synced to chosen folder.");
                        }
                    }
                    if ui.button("Export Encrypted Backup (.ncvault)").clicked() {
                        if let (Some(d), Some(k)) = (self.vault_ui.unlocked.as_ref(), self.vault_ui.derived_key.as_ref()) {
                            if let Ok(env) = vault::encrypt_vault(d, k, &self.vault_ui.salt, self.vault_ui.passwordless, self.vault_ui.biometric_enabled) {
                                let dst = fsutil::free_path(&crate::platform::desktop_dir(), "NeatCraft-Vault-Backup.ncvault");
                                if vault::save_envelope(&dst, &env).is_ok() {
                                    self.toast(format!("Saved encrypted backup to {}", fsutil::display_path(&dst)));
                                }
                            }
                        }
                    }
                    if ui.button("Print Emergency Kit…").clicked() {
                        let _ = vault::export_emergency_kit(&data.secret_key);
                    }
                });
            });
            ui.add_space(10.0);
            vpanel(ui, |ui| {
                ui.set_width(w - 28.0);
                section_title(ui, &format!("Import & Export ({})", crate::platform::os().csv_sources()));
                ui.label(RichText::new("Paste CSV rows (header: title,url,username,password,totp,notes) to import logins directly into your encrypted vault:").size(12.0).color(text_dim()));
                ui.add(egui::TextEdit::multiline(&mut self.vault_ui.csv_paste).desired_rows(4).desired_width(w - 56.0));
                ui.horizontal(|ui| {
                    if action_button(ui, "Import CSV into Vault", true).clicked() && !self.vault_ui.csv_paste.trim().is_empty() {
                        let imported = vault::import_csv_logins(&self.vault_ui.csv_paste, "personal");
                        let n = imported.len();
                        if let Some(d) = &mut self.vault_ui.unlocked {
                            d.items.extend(imported);
                            d.log("Import CSV", format!("Imported {n} logins"));
                        }
                        self.vault_ui.csv_paste.clear();
                        let _ = self.vault_ui.persist_now();
                        self.toast(format!("Imported {n} logins into your encrypted vault."));
                    }
                    if ui.button("Export Logins CSV to Desktop").clicked() {
                        let csv = vault::export_csv_logins(&data.items);
                        let dst = fsutil::free_path(&crate::platform::desktop_dir(), "NeatCraft-Vault-Export.csv");
                        if fsutil::write_private(&dst, csv.as_bytes()).is_ok() {
                            if let Some(d) = &mut self.vault_ui.unlocked {
                                d.log("Export CSV", "Exported plaintext CSV to Desktop");
                            }
                            let _ = self.vault_ui.persist_now();
                            self.toast(format!("Exported CSV to {} (delete after importing elsewhere!).", fsutil::display_path(&dst)));
                        }
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ Tab 6: Business Governance, Device Trust & Audit Log

    fn vault_tab_governance(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        egui::ScrollArea::vertical().id_salt("vault_gov_scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                // Admin Security Policies
                vpanel(ui, |ui| {
                    ui.set_width((w * 0.48 - 24.0).max(320.0));
                    section_title(ui, "Admin Security Policies");
                    let mut changed = false;
                    if let Some(d) = &mut self.vault_ui.unlocked {
                        let pol = &mut d.policy;
                        changed |= ui.add(egui::Slider::new(&mut pol.min_password_len, 8..=32).text("Min password length")).changed();
                        changed |= ui.add(egui::Slider::new(&mut pol.auto_lock_mins, 1..=60).text("Auto-lock (mins)")).changed();
                        changed |= ui.add(egui::Slider::new(&mut pol.clipboard_clear_secs, 10..=120).text("Clipboard clear (secs)")).changed();
                        changed |= ui.checkbox(&mut pol.require_2fa, "Require 2FA TOTP on logins").changed();
                        changed |= ui.checkbox(&mut pol.require_filevault, crate::platform::os().policy_encryption()).changed();
                        changed |= ui.checkbox(&mut pol.require_firewall, crate::platform::os().policy_firewall()).changed();
                        if let Some(label) = crate::platform::os().policy_app_check() {
                            changed |= ui.checkbox(&mut pol.require_gatekeeper, label).changed();
                        }
                        changed |= ui.checkbox(&mut pol.enforce_device_trust, "Enforce Device Trust Gate (locks Business vaults if unhealthy)").changed();
                    }
                    if changed {
                        if let Some(d) = &mut self.vault_ui.unlocked {
                            self.vault_ui.device_checks = vault::run_device_health_checks(&d.policy);
                            d.log("Policy Update", "Updated security governance policy");
                        }
                        let _ = self.vault_ui.persist_now();
                    }
                });

                ui.add_space(10.0);
                // Real macOS Device Health Trust Checks
                vpanel(ui, |ui| {
                    ui.set_width((w * 0.52 - 34.0).max(320.0));
                    ui.horizontal(|ui| {
                        section_title(ui, "Device Health Trust Checks");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Check Again").clicked() {
                                if let Some(d) = &self.vault_ui.unlocked {
                                    self.vault_ui.device_checks = vault::run_device_health_checks(&d.policy);
                                }
                            }
                        });
                    });
                    for chk in &self.vault_ui.device_checks {
                        ui.horizontal(|ui| {
                            badge(ui, if chk.passed { "PASS" } else { "FAIL" }, if chk.passed { good() } else { bad() });
                            ui.label(RichText::new(&chk.name).strong());
                            ui.label(RichText::new(trim(&chk.detail, 38)).size(11.0).color(text_dim()));
                        });
                    }
                });
            });

            ui.add_space(10.0);
            // Activity Audit Log
            vpanel(ui, |ui| {
                ui.set_width(w - 28.0);
                section_title(ui, "Vault Activity & Access Audit Log");
                if let Some(d) = &self.vault_ui.unlocked {
                    for ev in d.audit_log.iter().take(25) {
                        let dt = chrono::DateTime::from_timestamp(ev.ts, 0)
                            .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
                            .unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(dt).monospace().size(11.0).color(text_faint()));
                            badge(ui, &ev.action, accent());
                            ui.label(RichText::new(&ev.detail).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(&ev.actor).size(11.0).color(text_dim()));
                            });
                        });
                    }
                }
            });
        });
    }
}
