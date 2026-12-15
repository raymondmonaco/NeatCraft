//! Cross-Device Sync Engine (macOS ↔ Windows ↔ Linux):
//! Syncs Settings, Profiles, Saved Weather Locations (up to 2,000), Tasks, Network Rules,
//! Battery History, and the AES-256-GCM Encrypted Password Vault across Mac, Windows, and Linux
//! via any shared folder (iCloud Drive, OneDrive, Dropbox, Google Drive, Nextcloud, Syncthing, or NAS).

use crate::state::{BatterySample, NetRule, Persisted, SavedLocation, Settings, TaskItem};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const STATE_SYNC_FILE: &str = "neatcraft-state-sync.json";
const VAULT_SYNC_FILE: &str = "NeatCraft-Vault.ncvault";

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
                peer_os = Some(remote.source_os.clone());
                let (l, t) = merge_bundle(local, &remote);
                merged_locations = l;
                merged_tasks = t;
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
    let tmp = state_file.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &state_file).map_err(|e| e.to_string())?;

    // Sync zero-knowledge encrypted Password Vault (newest mtime wins; ciphertext-only on disk!)
    let local_vault = crate::vault::vault_path();
    let remote_vault = sync_dir.join(VAULT_SYNC_FILE);
    let mut vault_synced = false;
    let mtime = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
    };
    match (mtime(&local_vault), mtime(&remote_vault)) {
        (Some(lm), Some(rm)) => {
            if rm > lm {
                if let Some(dir) = local_vault.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if std::fs::copy(&remote_vault, &local_vault).is_ok() {
                    vault_synced = true;
                }
            } else if std::fs::copy(&local_vault, &remote_vault).is_ok() {
                vault_synced = true;
            }
        }
        (Some(_), None) => {
            if std::fs::copy(&local_vault, &remote_vault).is_ok() {
                vault_synced = true;
            }
        }
        (None, Some(_)) => {
            if let Some(dir) = local_vault.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::copy(&remote_vault, &local_vault).is_ok() {
                vault_synced = true;
            }
        }
        (None, None) => {}
    }

    Ok(SyncReport {
        merged_locations,
        merged_tasks,
        vault_synced,
        peer_os,
    })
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
}
