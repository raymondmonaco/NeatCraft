//! Cross-Device Sync Engine (macOS ↔ Windows ↔ Linux):
//! Syncs Settings, Profiles, Saved Weather Locations (up to 2,000), Tasks, Network Rules,
//! Battery History, and the AES-256-GCM Encrypted Password Vault across Mac, Windows, and Linux
//! via any shared folder (iCloud Drive, OneDrive, Dropbox, Google Drive, Nextcloud, Syncthing, or NAS).

use crate::state::{BatterySample, NetRule, Persisted, SavedLocation, Settings, TaskItem};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const STATE_SYNC_FILE: &str = "neatcraft-state-sync.json";
pub const VAULT_SYNC_FILE: &str = "NeatCraft-Vault.ncvault";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncBundle {
    pub version: u32,
    pub updated_ts: i64,
    pub source_os: String,
    pub settings: Settings,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub tasks: Vec<TaskItem>,
    #[serde(default)]
    pub net_rules: Vec<NetRule>,
    #[serde(default)]
    pub battery_history: Vec<BatterySample>,
}

#[derive(Clone, Debug)]
pub struct DetectedSyncFolder {
    pub provider: String,
    pub path: PathBuf,
}

pub fn current_os_label() -> &'static str {
    #[cfg(target_os = "macos")]
    { "macOS" }
    #[cfg(target_os = "windows")]
    { "Windows" }
    #[cfg(target_os = "linux")]
    { "Linux" }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    { "Desktop" }
}

/// Auto-detects standard cross-platform cloud/LAN sync folders on macOS, Windows, and Linux.
pub fn detect_sync_folders() -> Vec<DetectedSyncFolder> {
    let mut out = Vec::new();
    let home = crate::fsutil::home();
    let mut candidates: Vec<(&str, PathBuf)> = Vec::new();

    #[cfg(target_os = "macos")]
    {
        candidates.push(("iCloud Drive", home.join("Library/Mobile Documents/com~apple~CloudDocs")));
        candidates.push(("OneDrive", home.join("Library/CloudStorage/OneDrive-Personal")));
        candidates.push(("OneDrive", home.join("OneDrive")));
        candidates.push(("Dropbox", home.join("Dropbox")));
        candidates.push(("Google Drive", home.join("Google Drive")));
        candidates.push(("Syncthing / Sync", home.join("Sync")));
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(od) = std::env::var("OneDrive") {
            candidates.push(("OneDrive", PathBuf::from(od)));
        }
        candidates.push(("iCloud Drive", home.join("iCloudDrive")));
        candidates.push(("Dropbox", home.join("Dropbox")));
        candidates.push(("Google Drive", home.join("Google Drive")));
        candidates.push(("Syncthing / Sync", home.join("Sync")));
    }
    #[cfg(target_os = "linux")]
    {
        candidates.push(("OneDrive", home.join("OneDrive")));
        candidates.push(("Dropbox", home.join("Dropbox")));
        candidates.push(("Nextcloud", home.join("Nextcloud")));
        candidates.push(("Syncthing / Sync", home.join("Sync")));
    }

    for (prov, base) in candidates {
        if base.exists() && base.is_dir() {
            let folder = base.join("NeatCraftSync");
            if !out.iter().any(|x: &DetectedSyncFolder| x.path == folder) {
                out.push(DetectedSyncFolder { provider: prov.into(), path: folder });
            }
        }
    }
    out
}

/// Merges a remote `SyncBundle` into local `Persisted` state cleanly (union for collections, latest timestamp for prefs).
pub fn merge_bundle(local: &mut Persisted, remote: &SyncBundle) -> (usize, usize) {
    let mut added_locs = 0usize;
    let mut added_tasks = 0usize;

    // 1. Merge Saved Weather Locations (up to 2,000, deduplicated by name/coords)
    for rloc in &remote.settings.saved_locations {
        if local.settings.saved_locations.len() >= 2000 {
            break;
        }
        let exists = local.settings.saved_locations.iter().any(|l| {
            l.name.eq_ignore_ascii_case(&rloc.name)
                || ((l.lat - rloc.lat).abs() < 0.02 && (l.lon - rloc.lon).abs() < 0.02)
        });
        if !exists {
            local.settings.saved_locations.push(SavedLocation {
                name: rloc.name.clone(),
                lat: rloc.lat,
                lon: rloc.lon,
                pinned: rloc.pinned,
            });
            added_locs += 1;
        }
    }

    // 2. Merge Tasks (union by ID; newer status/subtasks kept if remote is newer)
    for rt in &remote.tasks {
        if let Some(lt) = local.tasks.iter_mut().find(|t| t.id == rt.id) {
            if remote.updated_ts > local.last_sync_ts.unwrap_or(0) {
                *lt = rt.clone();
            }
        } else {
            local.tasks.push(rt.clone());
            added_tasks += 1;
        }
    }

    // 3. Merge Network Guard rules (union by pattern)
    for rr in &remote.net_rules {
        if !local.net_rules.iter().any(|r| r.pattern.eq_ignore_ascii_case(&rr.pattern)) {
            local.net_rules.push(rr.clone());
        }
    }

    // 4. Merge Battery History samples (union by timestamp, sorted, capped at 365)
    for rb in &remote.battery_history {
        if !local.battery_history.iter().any(|b| (b.ts - rb.ts).abs() < 300) {
            local.battery_history.push(rb.clone());
        }
    }
    local.battery_history.sort_by_key(|b| b.ts);
    if local.battery_history.len() > 365 {
        let drop_n = local.battery_history.len() - 365;
        local.battery_history.drain(0..drop_n);
    }

    // 5. Merge App Exceptions & Favorites
    for ex in &remote.settings.app_exceptions {
        if !local.settings.app_exceptions.iter().any(|e| e.eq_ignore_ascii_case(ex)) {
            local.settings.app_exceptions.push(ex.clone());
        }
    }
    for fav in &remote.favorites {
        if !local.favorites.contains(fav) {
            local.favorites.push(fav.clone());
        }
    }

    // 6. If remote bundle is strictly newer than our last sync, adopt portable visual/weather preferences
    if remote.updated_ts > local.last_sync_ts.unwrap_or(0) {
        local.settings.theme_mode = remote.settings.theme_mode;
        local.settings.theme_accent = remote.settings.theme_accent;
        local.settings.weather_use_f = remote.settings.weather_use_f;
        local.settings.weather_storm_mode = remote.settings.weather_storm_mode;
        local.settings.active_profile = remote.settings.active_profile.clone();
        local.settings.battery_charge_limit_alert = remote.settings.battery_charge_limit_alert;
        local.settings.battery_charge_limit_pct = remote.settings.battery_charge_limit_pct;
        local.settings.battery_low_alert = remote.settings.battery_low_alert;
        local.settings.battery_low_pct = remote.settings.battery_low_pct;
        if !remote.settings.weather_place.is_empty() && local.settings.weather_place.is_empty() {
            local.settings.weather_place = remote.settings.weather_place.clone();
            local.settings.weather_lat = remote.settings.weather_lat;
            local.settings.weather_lon = remote.settings.weather_lon;
        }
    }

    (added_locs, added_tasks)
}

#[derive(Clone, Debug)]
pub struct SyncReport {
    pub merged_locations: usize,
    pub merged_tasks: usize,
    pub vault_synced: bool,
    /// What kept the password vault from syncing, for the person to sort out.
    pub vault_problem: Option<String>,
    pub peer_os: Option<String>,
}

/// Performs a full two-way sync of both NeatCraft state and the encrypted Password Vault (`vault.ncvault`)
/// against `sync_dir`.
pub fn sync_now(local: &mut Persisted, sync_dir: &Path) -> Result<SyncReport, String> {
    std::fs::create_dir_all(sync_dir).map_err(|e| format!("Could not access sync folder: {e}"))?;
    let state_file = sync_dir.join(STATE_SYNC_FILE);
    let mut merged_locations = 0usize;
    let mut merged_tasks = 0usize;
    let mut peer_os = None;

    if state_file.exists() {
        if let Ok(raw) = std::fs::read_to_string(&state_file) {
            if let Ok(remote) = serde_json::from_str::<SyncBundle>(&raw) {
                // Our own last copy has nothing new, and merging it would bring back whatever was
                // deleted here since
                if Some(remote.updated_ts) != local.last_sync_ts || remote.source_os != current_os_label() {
                    peer_os = Some(remote.source_os.clone());
                    let (l, t) = merge_bundle(local, &remote);
                    merged_locations = l;
                    merged_tasks = t;
                }
            }
        }
    }

    let now = crate::fsutil::now_secs();
    local.last_sync_ts = Some(now);
    let out_bundle = SyncBundle {
        version: 1,
        updated_ts: now,
        source_os: current_os_label().into(),
        settings: local.settings.clone(),
        favorites: local.favorites.clone(),
        tasks: local.tasks.clone(),
        net_rules: local.net_rules.clone(),
        battery_history: local.battery_history.clone(),
    };
    let json = serde_json::to_string_pretty(&out_bundle).map_err(|e| e.to_string())?;
    crate::fsutil::write_atomic(&state_file, json.as_bytes()).map_err(|e| e.to_string())?;

    let (vault_synced, vault_problem) = match sync_vault(&crate::vault::vault_path(), &sync_dir.join(VAULT_SYNC_FILE)) {
        Ok(done) => (done, None),
        Err(e) => (false, Some(e)),
    };

    Ok(SyncReport {
        merged_locations,
        merged_tasks,
        vault_synced,
        vault_problem,
        peer_os,
    })
}

type VaultCopy = (Vec<u8>, crate::vault::VaultEnvelope);

/// `None` when there is no file, an error when there is one that isn't a whole vault.
fn read_copy(p: &Path) -> Result<Option<VaultCopy>, String> {
    use base64::Engine;
    let raw = match std::fs::read(p) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let env: crate::vault::VaultEnvelope = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let len = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).map(|b| b.len()).unwrap_or(0);
    if len(&env.nonce_b64) != 12 || len(&env.ciphertext_b64) < 16 || len(&env.salt_b64) == 0 {
        return Err("incomplete".into());
    }
    Ok(Some((raw, env)))
}

/// Overwrites one copy of the vault with the other, keeping the one it replaces next to it.
fn replace_copy(to: &Path, old: Option<&VaultCopy>, new: &VaultCopy) -> Result<(), String> {
    if let Some((raw, _)) = old {
        crate::fsutil::write_atomic(&to.with_extension("previous.ncvault"), raw).map_err(|e| e.to_string())?;
    }
    crate::fsutil::write_atomic(to, &new.0).map_err(|e| e.to_string())
}

const OTHER_VAULT: &str = "The sync folder holds a different password vault, so NeatCraft left both alone. Choose another folder, or move one of them away.";

/// Brings the newer copy of the encrypted vault to the other side. A copy that is damaged or
/// belongs to another vault never replaces a good one.
fn sync_vault(local: &Path, shared: &Path) -> Result<bool, String> {
    let l = read_copy(local).map_err(|e| format!("This device's vault file can't be read ({e}), so it was not synced."))?;
    let s = match read_copy(shared) {
        Ok(s) => s,
        // Still arriving, or damaged. The next sync looks again.
        Err(e) => return Err(format!("The vault in the sync folder is damaged or still downloading ({e}). Yours was not changed.")),
    };
    match (l, s) {
        (None, None) => Ok(false),
        (Some(l), None) => replace_copy(shared, None, &l).map(|_| true),
        (None, Some(s)) => replace_copy(local, None, &s).map(|_| true),
        (Some(l), Some(s)) => {
            if l.0 == s.0 {
                return Ok(true);
            }
            if l.1.salt_b64 != s.1.salt_b64 {
                return Err(OTHER_VAULT.into());
            }
            // Vaults from 0.1.0 don't say when they were saved
            let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            let shared_newer = if l.1.saved_ms > 0 && s.1.saved_ms > 0 { s.1.saved_ms > l.1.saved_ms } else { when(shared) > when(local) };
            if shared_newer {
                replace_copy(local, Some(&l), &s).map(|_| true)
            } else {
                replace_copy(shared, Some(&s), &l).map(|_| true)
            }
        }
    }
}

/// Puts the vault that was just saved into the sync folder, unless another vault is there.
pub fn publish_vault(local: &Path, shared: &Path) -> Result<(), String> {
    let l = read_copy(local)?.ok_or("The vault file is missing.")?;
    let s = read_copy(shared).ok().flatten();
    if s.as_ref().is_some_and(|s| s.1.salt_b64 != l.1.salt_b64) {
        return Err(OTHER_VAULT.into());
    }
    replace_copy(shared, s.as_ref(), &l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_os_merge_unions_tasks_locations_and_rules() {
        let mut local = Persisted::default();
        local.settings.saved_locations.push(SavedLocation { name: "Austin, US".into(), lat: 30.26, lon: -97.74, pinned: true });
        let mut remote_set = Settings::default();
        remote_set.saved_locations.push(SavedLocation { name: "London, GB".into(), lat: 51.50, lon: -0.12, pinned: false });
        remote_set.weather_storm_mode = true;
        let remote = SyncBundle {
            version: 1,
            updated_ts: 999999,
            source_os: "Windows".into(),
            settings: remote_set,
            favorites: vec!["vault".into()],
            tasks: vec![TaskItem {
                id: 42,
                title: "Sync Windows workstation".into(),
                project: "CrossOS".into(),
                priority: 1,
                due: None,
                recur: None,
                labels: vec![],
                status: 0,
                subtasks: vec![],
                notes: String::new(),
                created_ts: 100,
            }],
            net_rules: vec![NetRule { id: 1, pattern: "github.com".into(), allow: true, note: String::new(), expires_ts: None }],
            battery_history: vec![],
        };
        let (locs, tasks) = merge_bundle(&mut local, &remote);
        assert_eq!(locs, 1);
        assert_eq!(tasks, 1);
        assert_eq!(local.settings.saved_locations.len(), 2);
        assert!(local.settings.weather_storm_mode);
        assert_eq!(local.net_rules.len(), 1);
    }

    #[test]
    fn storm_mode_reads_settings_saved_under_the_old_name() {
        let s: Settings = serde_json::from_str(r#"{"weather_yall_mode":true}"#).unwrap();
        assert!(s.weather_storm_mode);
    }

    #[test]
    fn vault_sync_never_swaps_in_a_damaged_or_foreign_vault() {
        use crate::vault::{encrypt_vault, read_envelope, save_envelope, VaultData, VaultEnvelope};
        let dir = std::env::temp_dir().join(format!("neatcraft-sync-{}", std::process::id()));
        let (local, shared) = (dir.join("vault.ncvault"), dir.join("s").join(VAULT_SYNC_FILE));
        let make = |salt: u8, ms: i64| VaultEnvelope { saved_ms: ms, ..encrypt_vault(&VaultData::default(), &[7; 32], &[salt; 32], false, false).unwrap() };
        let saved = |p: &Path| read_envelope(p).unwrap().saved_ms;

        assert_eq!(sync_vault(&local, &shared), Ok(false));
        save_envelope(&local, &make(1, 100)).unwrap();
        assert_eq!(sync_vault(&local, &shared), Ok(true));
        assert_eq!(saved(&shared), 100);

        // The date inside decides, although this older copy reached the folder last
        save_envelope(&local, &make(1, 300)).unwrap();
        save_envelope(&shared, &make(1, 200)).unwrap();
        sync_vault(&local, &shared).unwrap();
        assert_eq!((saved(&local), saved(&shared)), (300, 300));
        assert_eq!(saved(&shared.with_extension("previous.ncvault")), 200);
        save_envelope(&shared, &make(1, 400)).unwrap();
        sync_vault(&local, &shared).unwrap();
        assert_eq!(saved(&local), 400);
        assert_eq!(saved(&local.with_extension("previous.ncvault")), 300);

        for bad in ["", "{\"version\":1", "{\"version\":1,\"salt_b64\":\"AA==\",\"nonce_b64\":\"\",\"ciphertext_b64\":\"\",\"secret_key_hint\":\"\"}"] {
            std::fs::write(&shared, bad).unwrap();
            assert!(sync_vault(&local, &shared).is_err());
            assert_eq!(saved(&local), 400);
        }
        save_envelope(&shared, &make(2, 900)).unwrap();
        assert!(sync_vault(&local, &shared).is_err() && publish_vault(&local, &shared).is_err());
        assert_eq!((saved(&local), saved(&shared)), (400, 900));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
