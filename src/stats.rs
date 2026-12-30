//! My Activity statistics: cleanup events and the time-saved estimate.
//!
//! Time saved per event follows the original's rule (StatisticsDashboard 0x128c4/0x12cf4):
//! seconds = ceil(base + per_item * items) * 60, or ceil(base + per_item) * 60 for fixed tasks.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cat {
    SystemJunk,
    LanguageFiles,
    XcodeJunk,
    MailAttachments,
    TrashBins,
    AiJunk,
    AiModels,
    Malware,
    Privacy,
    Browsers,
    AppPermissions,
    LoginItems,
    BackgroundItems,
    MaintenanceTask,
    FreeUpRam,
    Uninstall,
    UpdateApps,
    Leftovers,
    Installers,
    Downloads,
    LargeFiles,
    Duplicates,
    SimilarImages,
    SpaceLens,
    Cloud,
    Email,
    AppReset,
    Snapshots,
}

/// Which bucket of "Local Storage Cleaned" a category counts toward.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StorageBucket {
    SystemJunk,
    Applications,
    PersonalFiles,
    None,
}

impl Cat {
    /// (base minutes, per item minutes, counts items?)
    pub fn time_rule(self) -> (f64, f64, bool) {
        use Cat::*;
        match self {
            SystemJunk => (9.0, 1.0, true),
            LanguageFiles | XcodeJunk => (4.0, 1.0, true),
            MailAttachments => (1.0, 3.0, true),
            TrashBins => (0.0, 0.5, false),
            AiJunk | AiModels => (9.0, 1.0, true),
            Malware => (29.0, 1.0, true),
            Privacy => (29.0, 1.0, false),
            Browsers => (1.0, 2.0, true),
            AppPermissions => (1.0, 1.0, true),
            LoginItems | BackgroundItems => (1.0, 1.0, true),
            MaintenanceTask | Snapshots => (9.0, 1.0, false),
            FreeUpRam => (1.0, 1.0, false),
            Uninstall => (8.0, 2.0, true),
            UpdateApps => (0.0, 2.0, true),
            Leftovers => (5.0, 5.0, true),
            Installers | Downloads => (0.0, 0.5, true),
            LargeFiles => (0.0, 3.0, true),
            Duplicates => (0.0, 2.0, true),
            SimilarImages => (0.0, 3.0, true),
            SpaceLens => (0.0, 5.0, true),
            Cloud => (0.0, 3.0, true),
            // not in the original table: treated like leftovers / browsers (estimated)
            AppReset => (5.0, 5.0, true),
            Email => (1.0, 2.0, true),
        }
    }

    pub fn time_saved_secs(self, items: u64) -> f64 {
        let (base, per, counts) = self.time_rule();
        let minutes = if counts { base + per * items as f64 } else { base + per };
        minutes.ceil() * 60.0
    }

    pub fn label(self) -> &'static str {
        use crate::platform::{os, Os};
        use Cat::*;
        match self {
            SystemJunk => "System Junk Cleaned",
            LanguageFiles => "Language Files Removed",
            XcodeJunk => "Developer Junk Removed",
            MailAttachments => "Mail Attachments Cleaned",
            TrashBins if os() == Os::Windows => "Recycle Bin Emptied",
            TrashBins => "Trash Bin Cleaned",
            AiJunk => "AI Clutter Removed",
            AiModels => "AI Models Removed",
            Malware => "Malware Scan Run",
            Privacy => "Privacy Items Removed",
            Browsers => "Browser Tabs Tidied",
            AppPermissions => "App Permissions Revoked",
            LoginItems if os() == Os::Windows => "Startup Apps Turned Off",
            LoginItems if os() == Os::Linux => "Startup Apps Removed",
            LoginItems => "Login Items Removed",
            BackgroundItems => "Background Items Removed",
            MaintenanceTask => "Maintenance Tasks Run",
            FreeUpRam => "RAM Freed",
            Uninstall => "Applications Uninstalled",
            UpdateApps => "Applications Updated",
            Leftovers => "Leftovers Removed",
            Installers => "Installers Removed",
            Downloads => "Downloads Removed",
            LargeFiles => "Large Files Removed",
            Duplicates => "Duplicates Removed",
            SimilarImages => "Similar Images Removed",
            SpaceLens => "Space Lens Used",
            Cloud => "Cloud Files Cleaned",
            Email => "Emails Tidied",
            AppReset => "Apps Reset",
            Snapshots => "Snapshots Thinned",
        }
    }

    pub fn bucket(self) -> StorageBucket {
        use Cat::*;
        match self {
            SystemJunk | LanguageFiles | XcodeJunk | MailAttachments | TrashBins | AiJunk | AiModels | Snapshots => {
                StorageBucket::SystemJunk
            }
            Uninstall | Leftovers | Installers | AppReset => StorageBucket::Applications,
            Downloads | LargeFiles | Duplicates | SimilarImages | SpaceLens => StorageBucket::PersonalFiles,
            _ => StorageBucket::None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub ts: i64,
    pub cat: Cat,
    pub items: u64,
    pub bytes: u64,
    #[serde(default)]
    pub cloud_service: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MalwareStats {
    pub scanned_items: u64,
    pub threats_found: u64,
    pub scans: u64,
    pub last_scan: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stats {
    pub first_use: Option<i64>,
    pub events: Vec<Event>,
    pub malware: MalwareStats,
}

pub fn month_start(now: i64) -> i64 {
    use chrono::{Datelike, Local, TimeZone};
    let dt = Local.timestamp_opt(now, 0).single().unwrap_or_else(Local::now);
    Local
        .with_ymd_and_hms(dt.year(), dt.month(), 1, 0, 0, 0)
        .single()
        .map(|d| d.timestamp())
        .unwrap_or(now - 30 * 86400)
}

impl Stats {
    pub fn record(&mut self, cat: Cat, items: u64, bytes: u64) {
        let now = crate::fsutil::now_secs();
        if self.first_use.is_none() {
            self.first_use = Some(now);
        }
        if items == 0 && bytes == 0 && cat != Cat::Malware && cat.time_rule().2 {
            return;
        }
        self.events.push(Event { ts: now, cat, items, bytes, cloud_service: None });
    }

    pub fn record_cloud(&mut self, service: &str, items: u64, bytes: u64) {
        let now = crate::fsutil::now_secs();
        if self.first_use.is_none() {
            self.first_use = Some(now);
        }
        self.events.push(Event { ts: now, cat: Cat::Cloud, items, bytes, cloud_service: Some(service.to_string()) });
    }

    pub fn total_time_secs(&self, since: i64) -> f64 {
        self.events.iter().filter(|e| e.ts >= since).map(|e| e.cat.time_saved_secs(e.items)).sum()
    }

    pub fn storage(&self, since: i64, bucket: StorageBucket) -> u64 {
        self.events
            .iter()
            .filter(|e| e.ts >= since && e.cat.bucket() == bucket)
            .map(|e| e.bytes)
            .sum()
    }

    pub fn local_total(&self, since: i64) -> u64 {
        self.storage(since, StorageBucket::SystemJunk)
            + self.storage(since, StorageBucket::Applications)
            + self.storage(since, StorageBucket::PersonalFiles)
    }

    pub fn cloud_by_service(&self, since: i64) -> Vec<(String, u64)> {
        let mut m: std::collections::BTreeMap<String, u64> = Default::default();
        for e in self.events.iter().filter(|e| e.ts >= since && e.cat == Cat::Cloud) {
            *m.entry(e.cloud_service.clone().unwrap_or_else(|| "Cloud".into())).or_default() += e.bytes;
        }
        m.into_iter().collect()
    }

    /// Time saved grouped by category, largest first.
    pub fn time_by_category(&self) -> Vec<(Cat, f64)> {
        let mut m: std::collections::HashMap<Cat, f64> = Default::default();
        for e in &self.events {
            *m.entry(e.cat).or_default() += e.cat.time_saved_secs(e.items);
        }
        let mut v: Vec<_> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    pub fn recent(&self, n: usize) -> Vec<&Event> {
        self.events.iter().rev().take(n).collect()
    }

    /// The hint under the time card (thresholds from 0x7b0c: 1 h and 7 h).
    pub fn time_hint(&self, now: i64) -> &'static str {
        let month = self.total_time_secs(month_start(now)) / 3600.0;
        if self.events.is_empty() {
            "Start a cleanup to see your recent time saved."
        } else if month <= 0.0 {
            "Time savings dipped this month. Easy to improve!"
        } else if month < 1.0 {
            "Going steady. Let's save more time!"
        } else if month < 7.0 {
            "Good progress on time saved!"
        } else {
            "That's a solid time-saving win!"
        }
    }
}

pub fn fmt_hours(secs: f64) -> String {
    let h = secs / 3600.0;
    if secs < 60.0 {
        "0 min".into()
    } else if h < 1.0 {
        format!("{:.0} min", secs / 60.0)
    } else {
        let hh = h.floor();
        let mm = ((h - hh) * 60.0).round();
        if mm >= 1.0 {
            format!("{hh:.0} h {mm:.0} min")
        } else {
            format!("{hh:.0} h")
        }
    }
}
