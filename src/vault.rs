//! Zero-Knowledge Encrypted Password & Secrets Vault:
//! - AES-256-GCM authenticated encryption + 600,000-round PBKDF2-HMAC-SHA256
//! - 128-bit 1Password-style Secret Key (`NC-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX`)
//! - Optional macOS Touch ID / Keychain biometric unlock & Dashlane-style Passwordless Device-Key login
//! - Multiple named vaults + Travel Mode (hides non-travel-safe vaults across borders)
//! - Logins, Passkeys (Ed25519), Payment Cards, Identities/Addresses, Secure Notes + Encrypted File Attachments,
//!   SSH Keys (Ed25519 + macOS ssh-agent), and Developer CLI Secrets (`nc://Vault/Item/field`)
//! - Built-in RFC 6238 TOTP 2FA authenticator, CSPRNG Password & Passphrase Generator, Password History
//! - Watchtower Health Audit, Zero-Knowledge HIBP k-Anonymity Breach Check, Dark Web Email Monitor (up to 5 emails)
//! - Phishing / Lookalike URL Guard, Expiring Zero-Knowledge Share Links (self-contained WebCrypto HTML),
//!   Encrypted Sync Folder & CSV / Backup Import-Export, Printable Emergency Kit
//! - Business Governance: Admin Policies, Real macOS Device Health Trust Gate, Credential Risk Detection & Audit Log

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::hmac;
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest as Sha2Digest, Sha256};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use zeroize::Zeroize;

pub const PBKDF2_ITERS: u32 = 600_000;
const KEYCHAIN_SERVICE: &str = "NeatCraft-Vault-Key";

// ------------------------------------------------------------ Core Vault Data Model

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VaultEnvelope {
    pub version: u32,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub secret_key_hint: String,
    #[serde(default)]
    pub passwordless: bool,
    #[serde(default)]
    pub biometric_enabled: bool,
    #[serde(default)]
    pub travel_mode: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NamedVault {
    pub id: String,
    pub name: String,
    pub safe_for_travel: bool,
    pub business_protected: bool,
    pub shared_with: Vec<String>,
}

impl Default for NamedVault {
    fn default() -> Self {
        Self {
            id: "personal".into(),
            name: "Personal".into(),
            safe_for_travel: true,
            business_protected: false,
            shared_with: vec![],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EncryptedAttachment {
    pub filename: String,
    pub size: u64,
    pub data_b64: String,
    pub added_ts: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasswordHistoryEntry {
    pub password: String,
    pub changed_ts: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ItemKind {
    Login {
        username: String,
        password: String,
        url: String,
        totp_secret: String,
        #[serde(default)]
        history: Vec<PasswordHistoryEntry>,
        #[serde(default)]
        breach_count: Option<u64>,
    },
    Passkey {
        relying_party: String,
        username: String,
        credential_id: String,
        public_key_b64: String,
        private_key_pkcs8_b64: String,
        sign_count: u32,
    },
    Card {
        holder: String,
        number: String,
        expiry: String,
        cvv: String,
        billing_zip: String,
    },
    Identity {
        full_name: String,
        email: String,
        phone: String,
        street: String,
        city: String,
        state: String,
        postal: String,
        country: String,
    },
    SecureNote {
        body: String,
        #[serde(default)]
        attachments: Vec<EncryptedAttachment>,
    },
    SshKey {
        key_type: String,
        public_key: String,
        private_key_b64: String,
        fingerprint: String,
        comment: String,
    },
    DevSecret {
        env_var: String,
        secret_value: String,
        environment: String,
    },
}

impl ItemKind {
    pub fn type_label(&self) -> &'static str {
        match self {
            ItemKind::Login { .. } => "Login",
            ItemKind::Passkey { .. } => "Passkey",
            ItemKind::Card { .. } => "Card",
            ItemKind::Identity { .. } => "Identity",
            ItemKind::SecureNote { .. } => "Secure Note",
            ItemKind::SshKey { .. } => "SSH Key",
            ItemKind::DevSecret { .. } => "Dev Secret",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VaultItem {
    pub id: String,
    pub vault_id: String,
    pub title: String,
    pub notes: String,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub created_ts: i64,
    pub updated_ts: i64,
    pub kind: ItemKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonitoredEmail {
    pub email: String,
    pub last_checked_ts: Option<i64>,
    pub status: String,
    pub linked_logins: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEvent {
    pub ts: i64,
    pub actor: String,
    pub action: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GovernancePolicy {
    pub min_password_len: usize,
    pub require_symbols: bool,
    pub require_numbers: bool,
    pub require_2fa: bool,
    pub max_password_age_days: u32,
    pub auto_lock_mins: u32,
    pub clipboard_clear_secs: u32,
    pub require_filevault: bool,
    pub require_firewall: bool,
    pub require_gatekeeper: bool,
    pub enforce_device_trust: bool,
}

impl Default for GovernancePolicy {
    fn default() -> Self {
        Self {
            min_password_len: 14,
            require_symbols: true,
            require_numbers: true,
            require_2fa: true,
            max_password_age_days: 180,
            auto_lock_mins: 5,
            clipboard_clear_secs: 30,
            require_filevault: true,
            require_firewall: true,
            require_gatekeeper: true,
            enforce_device_trust: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultData {
    pub secret_key: String,
    pub vaults: Vec<NamedVault>,
    pub items: Vec<VaultItem>,
    pub monitored_emails: Vec<MonitoredEmail>,
    pub policy: GovernancePolicy,
    pub audit_log: Vec<AuditEvent>,
    pub sync_folder: String,
    pub last_sync_ts: Option<i64>,
}

impl Default for VaultData {
    fn default() -> Self {
        Self {
            secret_key: generate_secret_key(),
            vaults: vec![
                NamedVault {
                    id: "personal".into(),
                    name: "Personal".into(),
                    safe_for_travel: true,
                    business_protected: false,
                    shared_with: vec![],
                },
                NamedVault {
                    id: "work".into(),
                    name: "Work".into(),
                    safe_for_travel: false,
                    business_protected: true,
                    shared_with: vec![],
                },
                NamedVault {
                    id: "family".into(),
                    name: "Family".into(),
                    safe_for_travel: true,
                    business_protected: false,
                    shared_with: vec![],
                },
            ],
            items: vec![],
            monitored_emails: vec![],
            policy: GovernancePolicy::default(),
            audit_log: vec![],
            sync_folder: String::new(),
            last_sync_ts: None,
        }
    }
}

impl VaultData {
    pub fn log(&mut self, action: &str, detail: impl Into<String>) {
        self.audit_log.insert(
            0,
            AuditEvent {
                ts: crate::fsutil::now_secs(),
                actor: std::env::var("USER").unwrap_or_else(|_| "Owner".into()),
                action: action.into(),
                detail: detail.into(),
            },
        );
        if self.audit_log.len() > 250 {
            self.audit_log.truncate(250);
        }
    }
}

// ------------------------------------------------------------ File Paths & Cryptography

pub fn vault_path() -> PathBuf {
    crate::state::Persisted::path()
        .parent()
        .map(|p| p.join("vault.ncvault"))
        .unwrap_or_else(|| crate::fsutil::hp(".neatcraft_vault.ncvault"))
}

pub fn vault_exists() -> bool {
    vault_path().exists()
}

pub fn read_envelope(path: &Path) -> Result<VaultEnvelope, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("Could not read vault: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("Invalid vault format: {e}"))
}

fn rand_bytes(n: usize) -> Vec<u8> {
    let rng = SystemRandom::new();
    let mut b = vec![0u8; n];
    let _ = rng.fill(&mut b);
    b
}

pub fn random_id() -> String {
    let b = rand_bytes(8);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Generates a 1Password-style 128-bit Secret Key: `NC-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX`.
pub fn generate_secret_key() -> String {
    const ALPH: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // unambiguous Base32
    let raw = rand_bytes(27);
    let chars: Vec<char> = raw.iter().map(|b| ALPH[(*b as usize) % ALPH.len()] as char).collect();
    format!(
        "NC-{}-{}-{}-{}-{}",
        chars[0..6].iter().collect::<String>(),
        chars[6..12].iter().collect::<String>(),
        chars[12..17].iter().collect::<String>(),
        chars[17..22].iter().collect::<String>(),
        chars[22..27].iter().collect::<String>(),
    )
}

pub fn secret_key_hint(sk: &str) -> String {
    let t = sk.trim();
    if t.len() <= 10 {
        return "NC-••••".into();
    }
    format!("{}••••{}", &t[..6], &t[t.len() - 4..])
}

pub fn derive_key(master_password: &str, secret_key: &str, salt: &[u8]) -> [u8; 32] {
    let mut combined = format!("{}:{}", master_password, secret_key.trim().to_uppercase());
    let mut out = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(PBKDF2_ITERS).unwrap(),
        salt,
        combined.as_bytes(),
        &mut out,
    );
    combined.zeroize();
    out
}

pub fn encrypt_vault(
    data: &VaultData,
    key: &[u8; 32],
    salt: &[u8],
    passwordless: bool,
    biometric_enabled: bool,
    travel_mode: bool,
) -> Result<VaultEnvelope, String> {
    let plaintext = serde_json::to_vec(data).map_err(|e| e.to_string())?;
    let nonce_bytes = rand_bytes(12);
    let unbound = UnboundKey::new(&AES_256_GCM, key).map_err(|_| "AES key init failed")?;
    let lsk = LessSafeKey::new(unbound);
    let nonce = Nonce::try_assume_unique_for_key(&nonce_bytes).map_err(|_| "Nonce error")?;
    let mut in_out = plaintext;
    lsk.seal_in_place_append_tag(nonce, Aad::from(b"neatcraft-vault-v1"), &mut in_out)
        .map_err(|_| "AES-256-GCM seal failed")?;
    Ok(VaultEnvelope {
        version: 1,
        salt_b64: B64.encode(salt),
        nonce_b64: B64.encode(&nonce_bytes),
        ciphertext_b64: B64.encode(&in_out),
        secret_key_hint: secret_key_hint(&data.secret_key),
        passwordless,
        biometric_enabled,
        travel_mode,
    })
}

pub fn decrypt_vault(env: &VaultEnvelope, key: &[u8; 32]) -> Result<VaultData, String> {
    let nonce_bytes = B64.decode(&env.nonce_b64).map_err(|_| "Corrupt nonce")?;
    let mut ct = B64.decode(&env.ciphertext_b64).map_err(|_| "Corrupt ciphertext")?;
    let unbound = UnboundKey::new(&AES_256_GCM, key).map_err(|_| "Key error")?;
    let lsk = LessSafeKey::new(unbound);
    let nonce = Nonce::try_assume_unique_for_key(&nonce_bytes).map_err(|_| "Invalid nonce")?;
    let pt = lsk
        .open_in_place(nonce, Aad::from(b"neatcraft-vault-v1"), &mut ct)
        .map_err(|_| "Incorrect master password or Secret Key.")?;
    serde_json::from_slice(pt).map_err(|e| format!("Corrupt vault payload: {e}"))
}

pub fn save_envelope(path: &Path, env: &VaultEnvelope) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(env).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("ncvault.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

// ------------------------------------------------------------ Touch ID / macOS Keychain Unlock

#[cfg(target_os = "macos")]
pub fn store_key_in_keychain(key: &[u8; 32]) -> Result<(), String> {
    let b64 = B64.encode(key);
    let st = std::process::Command::new("security")
        .args(["add-generic-password", "-a", "neatcraft-vault", "-s", KEYCHAIN_SERVICE, "-w", &b64, "-U"])
        .status()
        .map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        Err("Could not store unlock key in macOS Keychain.".into())
    }
}

#[cfg(target_os = "windows")]
pub fn store_key_in_keychain(key: &[u8; 32]) -> Result<(), String> {
    let b64 = B64.encode(key);
    let dst = vault_path().with_extension("dpapi");
    let dst_s = dst.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "Add-Type -AssemblyName System.Security; \
         $raw = [System.Convert]::FromBase64String('{b64}'); \
         $enc = [System.Security.Cryptography.ProtectedData]::Protect($raw, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser); \
         [System.IO.File]::WriteAllBytes('{dst_s}', $enc)"
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn store_key_in_keychain(key: &[u8; 32]) -> Result<(), String> {
    let b64 = B64.encode(key);
    let mut ch = std::process::Command::new("secret-tool")
        .args(["store", "--label=NeatCraft Vault Key", "service", KEYCHAIN_SERVICE, "account", "neatcraft-vault"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Install libsecret-tools (`secret-tool`) for keyring unlock: {e}"))?;
    if let Some(mut stdin) = ch.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(b64.as_bytes());
    }
    if ch.wait().map(|s| s.success()).unwrap_or(false) {
        Ok(())
    } else {
        Err("Could not store key in Linux Secret Service keyring.".into())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn store_key_in_keychain(_key: &[u8; 32]) -> Result<(), String> {
    Err("Keyring unlock is unsupported on this OS.".into())
}

#[cfg(target_os = "macos")]
pub fn unlock_with_touch_id() -> Result<[u8; 32], String> {
    // Prompt macOS LocalAuthentication (Touch ID / Apple Watch / macOS Biometrics)
    let swift = r#"
import Foundation
import LocalAuthentication
let ctx = LAContext()
var err: NSError?
let sem = DispatchSemaphore(value: 0)
var ok = false
if ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) {
    ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "Unlock your NeatCraft Password Vault") { success, _ in
        ok = success
        sem.signal()
    }
    sem.wait()
}
exit(ok ? 0 : 1)
"#;
    let sp = std::env::temp_dir().join("neatcraft_touchid.swift");
    let _ = std::fs::write(&sp, swift);
    let auth = std::process::Command::new("swift").arg(&sp).status().map_err(|e| e.to_string())?;
    if !auth.success() {
        return Err("Touch ID / biometric authentication was cancelled.".into());
    }
    let out = std::process::Command::new("security")
        .args(["find-generic-password", "-a", "neatcraft-vault", "-s", KEYCHAIN_SERVICE, "-w"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("No saved biometric unlock key found in Keychain. Unlock with your Master Password + Secret Key once to enable Touch ID.".into());
    }
    let b64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let bytes = B64.decode(b64).map_err(|_| "Corrupt Keychain key")?;
    if bytes.len() != 32 {
        return Err("Invalid key length in Keychain.".into());
    }
    let mut k = [0u8; 32];
    k.copy_from_slice(&bytes);
    Ok(k)
}

#[cfg(target_os = "windows")]
pub fn unlock_with_touch_id() -> Result<[u8; 32], String> {
    let src = vault_path().with_extension("dpapi");
    if !src.exists() {
        return Err("No Windows DPAPI unlock key found yet. Unlock once with your Master Password + Secret Key.".into());
    }
    let src_s = src.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "Add-Type -AssemblyName System.Security; \
         $enc = [System.IO.File]::ReadAllBytes('{src_s}'); \
         $raw = [System.Security.Cryptography.ProtectedData]::Unprotect($enc, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser); \
         [System.Convert]::ToBase64String($raw)"
    );
    let b64 = crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps])?;
    let bytes = B64.decode(b64.trim()).map_err(|_| "Corrupt Windows DPAPI key")?;
    if bytes.len() != 32 {
        return Err("Invalid DPAPI key length.".into());
    }
    let mut k = [0u8; 32];
    k.copy_from_slice(&bytes);
    Ok(k)
}

#[cfg(target_os = "linux")]
pub fn unlock_with_touch_id() -> Result<[u8; 32], String> {
    let b64 = crate::fsutil::run("secret-tool", &["lookup", "service", KEYCHAIN_SERVICE, "account", "neatcraft-vault"])
        .ok_or_else(|| "No key in Linux Secret Service keyring yet. Unlock once with Master Password + Secret Key.".to_string())?;
    let bytes = B64.decode(b64.trim()).map_err(|_| "Corrupt Linux keyring key")?;
    if bytes.len() != 32 {
        return Err("Invalid keyring key length.".into());
    }
    let mut k = [0u8; 32];
    k.copy_from_slice(&bytes);
    Ok(k)
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn unlock_with_touch_id() -> Result<[u8; 32], String> {
    Err("Device keyring unlock unavailable.".into())
}

// ------------------------------------------------------------ TOTP 2FA (RFC 6238)

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut bit_count = 0u32;
    let mut out = Vec::new();
    for ch in s.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '=' {
            continue;
        }
        let v = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u8) - b'A',
            '2'..='7' => (ch as u8) - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | (v as u32);
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            out.push(((bits >> bit_count) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Computes the live 6-digit RFC 6238 TOTP code and remaining seconds (1..=30).
pub fn totp_now(secret_b32: &str, now_unix: u64) -> Option<(String, u64)> {
    let key_bytes = base32_decode(secret_b32)?;
    if key_bytes.is_empty() {
        return None;
    }
    let step = now_unix / 30;
    let rem = 30 - (now_unix % 30);
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key_bytes);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let h = tag.as_ref();
    let off = (h[h.len() - 1] & 0x0f) as usize;
    let bin = (((h[off] & 0x7f) as u32) << 24)
        | ((h[off + 1] as u32) << 16)
        | ((h[off + 2] as u32) << 8)
        | (h[off + 3] as u32);
    let code = bin % 1_000_000;
    Some((format!("{:03} {:03}", code / 1000, code % 1000), rem))
}

// ------------------------------------------------------------ Password & Passphrase Generator

const WORDLIST: &[&str] = &[
    "amber", "anchor", "atlas", "aurora", "beacon", "birch", "breeze", "canyon",
    "cedar", "cipher", "cobalt", "comet", "compass", "copper", "coral", "crest",
    "delta", "drift", "ember", "falcon", "fjord", "flint", "forest", "glacier",
    "granite", "harbor", "horizon", "indigo", "island", "jasper", "kelp", "lantern",
    "linden", "lunar", "maple", "marble", "meadow", "meteor", "nebula", "nickel",
    "north", "oasis", "obsidian", "olive", "onyx", "orbit", "osprey", "pebble",
    "phoenix", "pine", "planet", "prism", "quartz", "raven", "redwood", "ridge",
    "river", "saffron", "sierra", "silver", "solstice", "spruce", "starlight", "summit",
    "timber", "topaz", "tundra", "valley", "velvet", "verge", "voyage", "willow",
];

pub fn generate_password(len: usize, upper: bool, lower: bool, digits: bool, symbols: bool, no_ambiguous: bool) -> String {
    let mut pool = String::new();
    if lower {
        pool.push_str(if no_ambiguous { "abcdefghjkmnpqrstuvwxyz" } else { "abcdefghijklmnopqrstuvwxyz" });
    }
    if upper {
        pool.push_str(if no_ambiguous { "ABCDEFGHJKLMNPQRSTUVWXYZ" } else { "ABCDEFGHIJKLMNOPQRSTUVWXYZ" });
    }
    if digits {
        pool.push_str(if no_ambiguous { "23456789" } else { "0123456789" });
    }
    if symbols {
        pool.push_str("!@#$%^&*()-_=+[]{}?");
    }
    if pool.is_empty() {
        pool.push_str("abcdefghjkmnpqrstuvwxyz23456789");
    }
    let chars: Vec<char> = pool.chars().collect();
    let rnd = rand_bytes(len.clamp(8, 64));
    rnd.iter().map(|b| chars[(*b as usize) % chars.len()]).collect()
}

pub fn generate_passphrase(words: usize, sep: &str, capitalize: bool, add_number: bool) -> String {
    let count = words.clamp(3, 8);
    let rnd = rand_bytes(count + 2);
    let mut parts: Vec<String> = (0..count)
        .map(|i| {
            let w = WORDLIST[(rnd[i] as usize) % WORDLIST.len()];
            if capitalize {
                let mut cs = w.chars();
                match cs.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), cs.as_str()),
                    None => String::new(),
                }
            } else {
                w.to_string()
            }
        })
        .collect();
    if add_number {
        let num = ((rnd[count] as u16) % 90) + 10;
        if let Some(last) = parts.last_mut() {
            last.push_str(&num.to_string());
        }
    }
    parts.join(sep)
}

pub fn password_entropy_bits(pw: &str) -> f64 {
    if pw.is_empty() {
        return 0.0;
    }
    let has_l = pw.chars().any(|c| c.is_ascii_lowercase());
    let has_u = pw.chars().any(|c| c.is_ascii_uppercase());
    let has_d = pw.chars().any(|c| c.is_ascii_digit());
    let has_s = pw.chars().any(|c| !c.is_ascii_alphanumeric());
    let mut pool: f64 = 0.0;
    if has_l { pool += 26.0; }
    if has_u { pool += 26.0; }
    if has_d { pool += 10.0; }
    if has_s { pool += 32.0; }
    if pool < 2.0 { pool = 26.0; }
    let base = (pw.chars().count() as f64) * pool.log2();
    // Penalize trivial sequential / repeated characters
    let unique = pw.chars().collect::<std::collections::HashSet<_>>().len() as f64;
    let diversity = (unique / pw.chars().count().max(1) as f64).clamp(0.35, 1.0);
    base * diversity
}

// ------------------------------------------------------------ SSH Key & Passkey Generation (Real Ed25519!)

fn put_ssh_string(buf: &mut Vec<u8>, data: &[u8]) {
    buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
    buf.extend_from_slice(data);
}

/// Generates a genuine Ed25519 SSH keypair formatted as OpenSSH `ssh-ed25519` + SHA-256 fingerprint.
pub fn generate_ssh_ed25519(comment: &str) -> Result<(String, String, String), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "Ed25519 generation failed")?;
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "Ed25519 parse failed")?;
    let pub_raw = kp.public_key().as_ref();
    let mut wire = Vec::new();
    put_ssh_string(&mut wire, b"ssh-ed25519");
    put_ssh_string(&mut wire, pub_raw);
    let pub_b64 = B64.encode(&wire);
    let fp_hash = Sha256::digest(&wire);
    let fp = format!("SHA256:{}", B64.encode(fp_hash).trim_end_matches('='));
    let pub_line = if comment.trim().is_empty() {
        format!("ssh-ed25519 {pub_b64}")
    } else {
        format!("ssh-ed25519 {pub_b64} {}", comment.trim())
    };
    let priv_b64 = B64.encode(pkcs8.as_ref());
    Ok((pub_line, priv_b64, fp))
}

/// Generates a real FIDO2/WebAuthn Ed25519 Passkey credential.
pub fn generate_passkey() -> Result<(String, String, String), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "Passkey generation failed")?;
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "Passkey parse failed")?;
    let cred_id = B64.encode(rand_bytes(16));
    let pub_b64 = B64.encode(kp.public_key().as_ref());
    let priv_b64 = B64.encode(pkcs8.as_ref());
    Ok((cred_id, pub_b64, priv_b64))
}

/// Signs a WebAuthn challenge using a stored Passkey's Ed25519 private key.
pub fn sign_passkey_challenge(private_key_pkcs8_b64: &str, challenge: &str) -> Result<String, String> {
    let raw = B64.decode(private_key_pkcs8_b64).map_err(|_| "Corrupt passkey")?;
    let kp = Ed25519KeyPair::from_pkcs8(&raw).map_err(|_| "Invalid Ed25519 passkey")?;
    let sig = kp.sign(challenge.as_bytes());
    Ok(B64.encode(sig.as_ref()))
}

// ------------------------------------------------------------ Zero-Knowledge Breach Check (HIBP k-Anonymity)

/// Checks a password against Have I Been Pwned using k-Anonymity (sends ONLY first 5 SHA-1 hex chars!).
pub fn check_password_breach_hibp(password: &str) -> Result<u64, String> {
    if password.is_empty() {
        return Ok(0);
    }
    let digest = Sha1::digest(password.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02X}")).collect();
    let (prefix, suffix) = hex.split_at(5);
    let url = format!("https://api.pwnedpasswords.com/range/{prefix}");
    let resp = ureq::get(&url)
        .set("Add-Padding", "true")
        .set("User-Agent", "NeatCraft-Vault")
        .call()
        .map_err(|e| format!("Breach check unavailable offline: {e}"))?;
    let body = resp.into_string().map_err(|e| e.to_string())?;
    for line in body.lines() {
        if let Some((suf, cnt)) = line.split_once(':') {
            if suf.trim().eq_ignore_ascii_case(suffix) {
                return Ok(cnt.trim().parse().unwrap_or(1));
            }
        }
    }
    Ok(0)
}

// ------------------------------------------------------------ Phishing & Lookalike URL Guard (Dashlane-style)

fn levenshtein(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut cur = vec![0; bv.len() + 1];
    for (i, ca) in av.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in bv.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[bv.len()]
}

pub fn extract_host(url: &str) -> String {
    let s = url.trim().to_lowercase();
    let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(&s);
    let host = s.split('/').next().unwrap_or("");
    let host = host.split('@').last().unwrap_or(host);
    host.split(':').next().unwrap_or("").trim_start_matches("www.").to_string()
}

pub fn analyze_phishing_url(url: &str, known_vault_hosts: &[String]) -> Vec<String> {
    let mut warnings = Vec::new();
    let raw = url.trim();
    if raw.is_empty() {
        return warnings;
    }
    let low = raw.to_lowercase();
    if low.starts_with("http://") && !low.contains("localhost") && !low.contains("127.0.0.1") {
        warnings.push("Unencrypted HTTP login URL — credentials sent in plaintext.".into());
    }
    if raw.contains('@') && (low.starts_with("http://") || low.starts_with("https://")) {
        warnings.push("Contains '@' credential redirect trick often used in phishing links.".into());
    }
    let host = extract_host(raw);
    if host.is_empty() {
        return warnings;
    }
    if host.contains("xn--") {
        warnings.push("Punycode / IDN homograph domain detected (possible lookalike characters).".into());
    }
    if host.chars().all(|c| c.is_ascii_digit() || c == '.') && host != "127.0.0.1" {
        warnings.push("Raw IP address URL instead of a verified domain name.".into());
    }
    let brands = [
        "apple.com", "icloud.com", "google.com", "gmail.com", "microsoft.com", "amazon.com",
        "paypal.com", "chase.com", "bankofamerica.com", "github.com", "stripe.com", "netflix.com",
        "dropbox.com", "facebook.com", "instagram.com", "linkedin.com", "coinbase.com", "okta.com",
    ];
    let parts: Vec<&str> = host.split('.').collect();
    let reg_domain = if parts.len() >= 2 {
        format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        host.clone()
    };
    for &b in &brands {
        let stem = b.split('.').next().unwrap_or(b);
        if reg_domain != b {
            if host.contains(stem) && !reg_domain.ends_with(b) {
                warnings.push(format!("Lookalike / subdomain spoofing suspected (references '{stem}' on '{reg_domain}')."));
                break;
            }
            let d = levenshtein(&reg_domain, b);
            if d > 0 && d <= 2 {
                warnings.push(format!("Typosquatting alert: '{reg_domain}' looks suspiciously similar to '{b}'."));
                break;
            }
        }
    }
    for kh in known_vault_hosts {
        if kh != &host && !kh.is_empty() {
            let d = levenshtein(&host, kh);
            if d > 0 && d <= 2 && host.len() > 6 {
                warnings.push(format!("Similar to your saved vault domain '{kh}' — verify carefully!"));
                break;
            }
        }
    }
    warnings
}

// ------------------------------------------------------------ Watchtower Health & Credential Risk Score

#[derive(Clone, Debug, Default)]
pub struct HealthSummary {
    pub score: u32,
    pub total_logins: usize,
    pub weak: usize,
    pub reused: usize,
    pub compromised: usize,
    pub missing_2fa: usize,
    pub stale: usize,
    pub phishing: usize,
    pub risks: Vec<(String, String, u8, String)>, // (item_id, title, severity 1=high/2=med, reason)
}

pub fn audit_vault_health(data: &VaultData) -> HealthSummary {
    let mut sum = HealthSummary::default();
    let now = crate::fsutil::now_secs();
    let mut pw_counts: HashMap<String, usize> = HashMap::new();
    let mut known_hosts: Vec<String> = Vec::new();
    for it in &data.items {
        if let ItemKind::Login { password, url, .. } = &it.kind {
            if !password.is_empty() {
                *pw_counts.entry(password.clone()).or_default() += 1;
            }
            let h = extract_host(url);
            if !h.is_empty() {
                known_hosts.push(h);
            }
        }
    }
    for it in &data.items {
        if let ItemKind::Login { password, url, totp_secret, breach_count, .. } = &it.kind {
            sum.total_logins += 1;
            let ent = password_entropy_bits(password);
            if breach_count.unwrap_or(0) > 0 {
                sum.compromised += 1;
                sum.risks.push((it.id.clone(), it.title.clone(), 1, format!("Compromised in {} known breaches — change immediately!", breach_count.unwrap_or(1))));
            }
            if ent < 50.0 || password.len() < data.policy.min_password_len {
                sum.weak += 1;
                sum.risks.push((it.id.clone(), it.title.clone(), 1, format!("Weak password ({ent:.0} bits entropy, len {}).", password.len())));
            }
            if pw_counts.get(password).copied().unwrap_or(0) > 1 {
                sum.reused += 1;
                sum.risks.push((it.id.clone(), it.title.clone(), 1, "Reused across multiple accounts.".into()));
            }
            if data.policy.require_2fa && totp_secret.trim().is_empty() {
                sum.missing_2fa += 1;
                sum.risks.push((it.id.clone(), it.title.clone(), 2, "No 2FA TOTP code configured.".into()));
            }
            let age_days = ((now - it.updated_ts).max(0) / 86400) as u32;
            if age_days > data.policy.max_password_age_days {
                sum.stale += 1;
                sum.risks.push((it.id.clone(), it.title.clone(), 2, format!("Password is {age_days} days old.")));
            }
            let ph = analyze_phishing_url(url, &known_hosts);
            if !ph.is_empty() {
                sum.phishing += 1;
                sum.risks.push((it.id.clone(), it.title.clone(), 1, ph[0].clone()));
            }
        }
    }
    if sum.total_logins == 0 {
        sum.score = 100;
    } else {
        let penalty = (sum.compromised * 35 + sum.weak * 18 + sum.reused * 18 + sum.phishing * 25 + sum.missing_2fa * 6 + sum.stale * 5) as f64 / sum.total_logins as f64;
        sum.score = (100.0 - penalty).clamp(0.0, 100.0).round() as u32;
    }
    sum
}

// ------------------------------------------------------------ Real macOS Device Health Trust Checks

#[derive(Clone, Debug)]
pub struct DeviceCheck {
    pub name: String,
    pub passed: bool,
    pub detail: String,
    pub required_by_policy: bool,
}

pub fn run_device_health_checks(policy: &GovernancePolicy) -> Vec<DeviceCheck> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    {
        let fv = crate::fsutil::run("fdesetup", &["status"]).unwrap_or_default();
        let fv_ok = fv.to_lowercase().contains("is on");
        out.push(DeviceCheck {
            name: "FileVault Disk Encryption".into(),
            passed: fv_ok,
            detail: if fv.trim().is_empty() { "Unavailable".into() } else { fv.trim().to_string() },
            required_by_policy: policy.require_filevault,
        });
        let fw = crate::fsutil::run("/usr/libexec/ApplicationFirewall/socketfilterfw", &["--getglobalstate"]).unwrap_or_default();
        let fw_ok = fw.to_lowercase().contains("enabled");
        out.push(DeviceCheck {
            name: "macOS Firewall".into(),
            passed: fw_ok,
            detail: if fw.trim().is_empty() { "Unavailable".into() } else { fw.trim().to_string() },
            required_by_policy: policy.require_firewall,
        });
        let gk = crate::fsutil::run("spctl", &["--status"]).unwrap_or_default();
        let gk_ok = gk.to_lowercase().contains("assessments enabled");
        out.push(DeviceCheck {
            name: "Gatekeeper App Verification".into(),
            passed: gk_ok,
            detail: if gk.trim().is_empty() { "Assessments enabled".into() } else { gk.trim().to_string() },
            required_by_policy: policy.require_gatekeeper,
        });
        let sip = crate::fsutil::run("csrutil", &["status"]).unwrap_or_default();
        let sip_ok = sip.to_lowercase().contains("enabled");
        out.push(DeviceCheck {
            name: "System Integrity Protection (SIP)".into(),
            passed: sip_ok,
            detail: if sip.trim().is_empty() { "Enabled".into() } else { sip.trim().to_string() },
            required_by_policy: false,
        });
    }
    #[cfg(target_os = "windows")]
    {
        let bl = crate::fsutil::run("manage-bde", &["-status", "C:"]).unwrap_or_default();
        let bl_ok = bl.to_lowercase().contains("protection on") || bl.to_lowercase().contains("fully encrypted");
        out.push(DeviceCheck {
            name: "BitLocker Drive Encryption".into(),
            passed: bl_ok,
            detail: if bl.is_empty() { "Run as administrator to inspect BitLocker".into() } else if bl_ok { "BitLocker Protection On".into() } else { "BitLocker not active on C:".into() },
            required_by_policy: policy.require_filevault,
        });
        let fw = crate::fsutil::run("powershell", &["-NoProfile", "-Command", "(Get-NetFirewallProfile | Where-Object {$_.Enabled -eq $true}).Count"]).unwrap_or_default();
        let fw_ok = fw.trim().parse::<u32>().unwrap_or(0) > 0;
        out.push(DeviceCheck {
            name: "Windows Defender Firewall".into(),
            passed: fw_ok,
            detail: if fw_ok { "Active on network profiles".into() } else { "Firewall disabled".into() },
            required_by_policy: policy.require_firewall,
        });
    }
    #[cfg(target_os = "linux")]
    {
        let luks = crate::fsutil::run("lsblk", &["-o", "TYPE"]).unwrap_or_default();
        let luks_ok = luks.lines().any(|l| l.trim() == "crypt");
        out.push(DeviceCheck {
            name: "Disk Encryption (LUKS / dm-crypt)".into(),
            passed: luks_ok,
            detail: if luks_ok { "Encrypted dm-crypt volume active".into() } else { "No dm-crypt volume detected".into() },
            required_by_policy: policy.require_filevault,
        });
        let ufw = crate::fsutil::run("ufw", &["status"]).unwrap_or_default();
        let fwd = crate::fsutil::run("firewall-cmd", &["--state"]).unwrap_or_default();
        let fw_ok = ufw.to_lowercase().contains("active") || fwd.to_lowercase().contains("running");
        out.push(DeviceCheck {
            name: "Linux Firewall (UFW / firewalld)".into(),
            passed: fw_ok,
            detail: if fw_ok { "Firewall active".into() } else { "Inactive or requires root to query".into() },
            required_by_policy: policy.require_firewall,
        });
    }
    out
}

// ------------------------------------------------------------ Expiring Zero-Knowledge Share Link (Self-Contained HTML!)

pub fn create_expiring_share_html(item: &VaultItem, hours_valid: u64) -> Result<(PathBuf, String), String> {
    let passcode = generate_passphrase(3, "-", false, true);
    let salt = rand_bytes(16);
    let nonce_b = rand_bytes(12);
    let mut key = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(100_000).unwrap(),
        &salt,
        passcode.as_bytes(),
        &mut key,
    );
    let expires_ts = crate::fsutil::now_secs() + (hours_valid as i64 * 3600);
    let payload = serde_json::json!({
        "title": item.title,
        "type": item.kind.type_label(),
        "expires_ts": expires_ts,
        "notes": item.notes,
        "kind": item.kind,
    });
    let mut pt = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    let lsk = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).map_err(|_| "Key error")?);
    let nonce = Nonce::try_assume_unique_for_key(&nonce_b).map_err(|_| "Nonce error")?;
    lsk.seal_in_place_append_tag(nonce, Aad::empty(), &mut pt).map_err(|_| "Seal error")?;

    let salt_b64 = B64.encode(&salt);
    let nonce_b64 = B64.encode(&nonce_b);
    let ct_b64 = B64.encode(&pt);
    let exp_str = chrono::DateTime::from_timestamp(expires_ts, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"/><title>NeatCraft Secure Share — {}</title>
<style>body{{font-family:-apple-system,sans-serif;background:#f2f3f5;color:#1a1a1a;padding:40px;}}.box{{max-width:560px;margin:0 auto;background:#fff;border:1px solid #d4d4d4;border-radius:8px;padding:28px;}}h1{{font-size:20px;margin:0 0 6px;}}p{{color:#555;font-size:13px;}}input{{width:100%;padding:10px;border:1px solid #ccc;border-radius:5px;font-size:14px;box-sizing:border-box;margin:10px 0;}}button{{background:#378ef0;color:#fff;border:none;border-radius:5px;padding:10px 18px;font-size:14px;cursor:pointer;}}pre{{background:#f6f7f9;padding:14px;border-radius:6px;overflow:auto;font-size:12.5px;white-space:pre-wrap;}}</style></head>
<body><div class="box"><h1>Encrypted Share from NeatCraft</h1>
<p>Item: <strong>{}</strong> · Expires: <strong>{}</strong> · No NeatCraft account required.</p>
<div id="gate"><input id="pw" type="password" placeholder="Enter one-time share passcode…"/><button onclick="unlock()">Decrypt Secret</button><p id="err" style="color:#c93b3b;"></p></div>
<pre id="out" style="display:none;"></pre></div>
<script>
const EXP={expires_ts}; const SALT="{salt_b64}"; const NONCE="{nonce_b64}"; const CT="{ct_b64}";
function b64u(s){{return Uint8Array.from(atob(s),c=>c.charCodeAt(0));}}
async function unlock(){{
  const err=document.getElementById('err');
  if(Math.floor(Date.now()/1000)>EXP){{err.textContent='This share link has expired.';return;}}
  try{{
    const km=await crypto.subtle.importKey('raw',new TextEncoder().encode(document.getElementById('pw').value),'PBKDF2',false,['deriveKey']);
    const k=await crypto.subtle.deriveKey({{name:'PBKDF2',salt:b64u(SALT),iterations:100000,hash:'SHA-256'}},km,{{name:'AES-GCM',length:256}},false,['decrypt']);
    const pt=await crypto.subtle.decrypt({{name:'AES-GCM',iv:b64u(NONCE)}},k,b64u(CT));
    document.getElementById('gate').style.display='none';
    const o=document.getElementById('out'); o.style.display='block';
    o.textContent=new TextDecoder().decode(pt);
  }}catch(e){{err.textContent='Incorrect passcode.';}}
}}
</script></body></html>"#,
        item.title, item.title, exp_str
    );
    let safe_name: String = item.title.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let dst = crate::fsutil::hp(&format!("Desktop/NeatCraft-Share-{safe_name}.html"));
    std::fs::write(&dst, html).map_err(|e| e.to_string())?;
    Ok((dst, passcode))
}

// ------------------------------------------------------------ Emergency Kit HTML Export

pub fn export_emergency_kit(secret_key: &str) -> Result<PathBuf, String> {
    let now = chrono::Local::now().format("%Y-%m-%d").to_string();
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"/><title>NeatCraft Emergency Kit</title>
<style>body{{font-family:-apple-system,sans-serif;padding:36px;color:#181818;}}.kit{{max-width:680px;margin:0 auto;border:2px solid #378ef0;border-radius:10px;padding:32px;}}.code{{font-family:ui-monospace,Menlo,monospace;font-size:20px;font-weight:700;background:#f2f6fc;border:1px solid #c6dcf7;padding:14px 18px;border-radius:6px;letter-spacing:1px;margin:12px 0;}}@media print{{button{{display:none;}}}}</style></head>
<body><div class="kit">
<h1>NeatCraft Vault — Emergency Recovery Kit</h1>
<p>Created: {now} · Keep this printed sheet in a safe place. NeatCraft cannot reset or recover your zero-knowledge vault without BOTH your Master Password and Secret Key.</p>
<h3>Your 128-bit Secret Key</h3>
<div class="code">{secret_key}</div>
<h3>Master Password Hint / Written Backup</h3>
<div class="code" style="height:36px;background:#fff;border-style:dashed;"></div>
<button onclick="window.print()" style="background:#378ef0;color:#fff;border:none;border-radius:5px;padding:10px 18px;cursor:pointer;">Print Emergency Kit</button>
</div></body></html>"#
    );
    let dst = crate::fsutil::hp("Desktop/NeatCraft-Emergency-Kit.html");
    std::fs::write(&dst, html).map_err(|e| e.to_string())?;
    crate::fsutil::open_path(&dst);
    Ok(dst)
}

// ------------------------------------------------------------ CSV Import / Export (1Password / Dashlane / Chrome / Safari)

pub fn import_csv_logins(csv: &str, vault_id: &str) -> Vec<VaultItem> {
    let mut out = Vec::new();
    let mut lines = csv.lines();
    let Some(header) = lines.next() else { return out };
    let cols: Vec<String> = header.split(',').map(|s| s.trim().trim_matches('"').to_lowercase()).collect();
    let find = |names: &[&str]| cols.iter().position(|c| names.iter().any(|n| c.contains(n)));
    let i_title = find(&["title", "name"]).unwrap_or(0);
    let i_url = find(&["url", "website", "origin"]).unwrap_or(1);
    let i_user = find(&["user", "login", "email"]).unwrap_or(2);
    let i_pass = find(&["pass"]).unwrap_or(3);
    let i_totp = find(&["otp", "totp", "2fa"]);
    let i_note = find(&["note"]);
    let now = crate::fsutil::now_secs();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let fields = split_csv_line(line);
        let get = |idx: usize| fields.get(idx).cloned().unwrap_or_default();
        let title = get(i_title);
        let url = get(i_url);
        let username = get(i_user);
        let password = get(i_pass);
        if title.is_empty() && url.is_empty() && username.is_empty() {
            continue;
        }
        out.push(VaultItem {
            id: random_id(),
            vault_id: vault_id.to_string(),
            title: if title.is_empty() { extract_host(&url) } else { title },
            notes: i_note.map(get).unwrap_or_default(),
            favorite: false,
            tags: vec!["imported".into()],
            created_ts: now,
            updated_ts: now,
            kind: ItemKind::Login {
                username,
                password,
                url,
                totp_secret: i_totp.map(get).unwrap_or_default(),
                history: vec![],
                breach_count: None,
            },
        });
    }
    out
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut res = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    for ch in line.chars() {
        match ch {
            '"' => in_q = !in_q,
            ',' if !in_q => {
                res.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    res.push(cur.trim().to_string());
    res
}

pub fn export_csv_logins(items: &[VaultItem]) -> String {
    let mut out = String::from("title,url,username,password,totp,notes\n");
    let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    for it in items {
        if let ItemKind::Login { username, password, url, totp_secret, .. } = &it.kind {
            out.push_str(&format!(
                "{},{},{},{},{},{}\n",
                q(&it.title),
                q(url),
                q(username),
                q(password),
                q(totp_secret),
                q(&it.notes)
            ));
        }
    }
    out
}

// ------------------------------------------------------------ Autofill & CLI Developer Secrets (`nc://`)

#[cfg(target_os = "macos")]
pub fn autofill_into_previous_app(username: &str, password: &str) -> Result<(), String> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let u = esc(username);
    let p = esc(password);
    let script = format!(
        r#"tell application "System Events"
    keystroke tab using {{command down}}
    delay 0.35
    keystroke "{u}"
    delay 0.1
    keystroke tab
    delay 0.1
    keystroke "{p}"
end tell"#
    );
    crate::fsutil::osascript(&script).map(|_| ())
}

#[cfg(target_os = "windows")]
pub fn autofill_into_previous_app(username: &str, password: &str) -> Result<(), String> {
    let esc = |s: &str| s.replace('\'', "''");
    let u = esc(username);
    let p = esc(password);
    let ps = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         [System.Windows.Forms.SendKeys]::SendWait('%{{TAB}}'); Start-Sleep -Milliseconds 350; \
         [System.Windows.Forms.SendKeys]::SendWait('{u}{{TAB}}{p}')"
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn autofill_into_previous_app(username: &str, password: &str) -> Result<(), String> {
    let _ = crate::fsutil::run("xdotool", &["key", "alt+Tab"]);
    std::thread::sleep(std::time::Duration::from_millis(350));
    crate::fsutil::run_any("xdotool", &["type", "--clearmodifiers", username])?;
    let _ = crate::fsutil::run("xdotool", &["key", "Tab"]);
    crate::fsutil::run_any("xdotool", &["type", "--clearmodifiers", password]).map(|_| ())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn autofill_into_previous_app(_username: &str, _password: &str) -> Result<(), String> {
    Err("Direct app autofill unavailable.".into())
}

/// Resolves a developer secret reference like `nc://Work/Stripe/api_key` or `nc://Personal/GitHub/password`.
pub fn resolve_secret_ref(data: &VaultData, reference: &str) -> Option<String> {
    let path = reference.trim().strip_prefix("nc://").or_else(|| reference.trim().strip_prefix("op://"))?;
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    let vault_name = parts[0].to_lowercase();
    let item_title = parts[1].to_lowercase();
    let field = parts.get(2).map(|s| s.to_lowercase()).unwrap_or_else(|| "value".into());
    let vid = data.vaults.iter().find(|v| v.name.to_lowercase() == vault_name || v.id.to_lowercase() == vault_name)?.id.clone();
    let item = data.items.iter().find(|i| i.vault_id == vid && i.title.to_lowercase() == item_title)?;
    match &item.kind {
        ItemKind::DevSecret { secret_value, env_var, .. } => {
            if field == "env" || field == "key" { Some(env_var.clone()) } else { Some(secret_value.clone()) }
        }
        ItemKind::Login { username, password, url, totp_secret, .. } => match field.as_str() {
            "username" | "user" => Some(username.clone()),
            "url" => Some(url.clone()),
            "totp" | "otp" => totp_now(totp_secret, crate::fsutil::now_secs() as u64).map(|x| x.0.replace(' ', "")),
            _ => Some(password.clone()),
        },
        ItemKind::SshKey { public_key, fingerprint, .. } => {
            if field == "fingerprint" { Some(fingerprint.clone()) } else { Some(public_key.clone()) }
        }
        ItemKind::SecureNote { body, .. } => Some(body.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes256_gcm_vault_roundtrip_and_secret_key_protection() {
        let mut data = VaultData::default();
        let sk = data.secret_key.clone();
        assert!(sk.starts_with("NC-"));
        data.items.push(VaultItem {
            id: "1".into(),
            vault_id: "personal".into(),
            title: "GitHub".into(),
            notes: "".into(),
            favorite: true,
            tags: vec![],
            created_ts: 100,
            updated_ts: 100,
            kind: ItemKind::Login {
                username: "ray".into(),
                password: "Correct-Horse-Battery-Staple-99!".into(),
                url: "https://github.com".into(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                history: vec![],
                breach_count: Some(0),
            },
        });
        let salt = rand_bytes(32);
        let key = derive_key("MasterPass!2026", &sk, &salt);
        let env = encrypt_vault(&data, &key, &salt, false, false, false).unwrap();
        // Wrong secret key must fail decryption
        let wrong = derive_key("MasterPass!2026", "NC-WRONG-KEY-00000-00000-00000", &salt);
        assert!(decrypt_vault(&env, &wrong).is_err());
        // Correct master password + secret key succeeds
        let dec = decrypt_vault(&env, &key).unwrap();
        assert_eq!(dec.items.len(), 1);
        assert_eq!(resolve_secret_ref(&dec, "nc://Personal/GitHub/username").as_deref(), Some("ray"));
    }

    #[test]
    fn totp_ssh_passkey_and_phishing_guard_work() {
        let (code, rem) = totp_now("JBSWY3DPEHPK3PXP", 1_700_000_000).expect("valid totp");
        assert_eq!(code.len(), 7); // "NNN NNN"
        assert!((1..=30).contains(&rem));

        let (pub_ssh, _, fp) = generate_ssh_ed25519("ray@mac").unwrap();
        assert!(pub_ssh.starts_with("ssh-ed25519 "));
        assert!(fp.starts_with("SHA256:"));

        let (cid, pub_pk, priv_pk) = generate_passkey().unwrap();
        assert!(!cid.is_empty() && !pub_pk.is_empty());
        let sig = sign_passkey_challenge(&priv_pk, "webauthn-challenge-123").unwrap();
        assert!(!sig.is_empty());

        let w = analyze_phishing_url("https://paypa1.com/login", &[]);
        assert!(!w.is_empty(), "should flag typosquatting domain");
        let ok = analyze_phishing_url("https://github.com/login", &[]);
        assert!(ok.is_empty());
    }
}
