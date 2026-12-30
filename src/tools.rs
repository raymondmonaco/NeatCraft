//! Every tool the app offers, which module it lives in, and how it is shown.

use crate::platform::{os, Os};
use crate::stats::Cat;
use crate::theme::{tint, Tint};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Module {
    Cleanup,
    Protection,
    Performance,
    Applications,
    Clutter,
}

impl Module {
    pub const ALL: [Module; 5] = [Module::Cleanup, Module::Protection, Module::Performance, Module::Applications, Module::Clutter];
    pub fn name(self) -> &'static str {
        match self {
            Module::Cleanup => "Cleanup",
            Module::Protection => "Protection",
            Module::Performance => "Performance",
            Module::Applications => "Applications",
            Module::Clutter => "My Clutter",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Module::Cleanup => "cleanup",
            Module::Protection => "protection",
            Module::Performance => "performance",
            Module::Applications => "applications",
            Module::Clutter => "clutter",
        }
    }
    pub fn tint(self) -> Tint {
        match self {
            Module::Cleanup => tint((84, 214, 170), (36, 140, 200)),
            Module::Protection => tint((255, 120, 150), (180, 60, 160)),
            Module::Performance => tint((255, 190, 90), (240, 110, 70)),
            Module::Applications => tint((110, 170, 255), (90, 90, 230)),
            Module::Clutter => tint((80, 220, 230), (40, 120, 200)),
        }
    }
    pub fn blurb(self) -> &'static str {
        self.blurb_on(os())
    }
    pub fn blurb_on(self, os: Os) -> &'static str {
        match self {
            Module::Cleanup => match os {
                Os::Mac => "Clear out caches, logs, mail attachments and full Trash bins.",
                Os::Windows => "Clear out temporary files, app caches, error reports and the Recycle Bin.",
                Os::Linux => "Clear out caches, logs, old packages and the Trash.",
            },
            Module::Protection => "Check for threats and remove traces of your activity.",
            Module::Performance => match os {
                Os::Mac => "Keep startup quick and your Mac running smoothly.",
                Os::Windows => "Keep startup quick and your PC running smoothly.",
                Os::Linux => "Keep startup quick and your computer running smoothly.",
            },
            Module::Applications if os == Os::Mac => "Remove, reset and update apps completely.",
            Module::Applications => "Remove and update apps, and clear out old installers.",
            Module::Clutter => "Find big, old, duplicate and forgotten files.",
        }
    }
    pub fn tools(self) -> Vec<ToolId> {
        ToolId::available().filter(|t| t.module() == Some(self)).collect()
    }
    /// Tools run when the module's big Scan button is pressed.
    pub fn scan_tools(self) -> Vec<ToolId> {
        let mut v = match self {
            Module::Cleanup => vec![ToolId::Junk, ToolId::MailAttachments, ToolId::Trash],
            Module::Protection => vec![ToolId::Malware, ToolId::Privacy],
            Module::Performance => vec![ToolId::Maintenance, ToolId::LoginItems, ToolId::BackgroundItems],
            Module::Applications => vec![ToolId::Updater, ToolId::Leftovers, ToolId::Installers],
            Module::Clutter => vec![ToolId::Downloads, ToolId::Duplicates, ToolId::LargeOld],
        };
        v.retain(|t| os().has_tool(*t));
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolId {
    Junk,
    MailAttachments,
    Trash,
    Malware,
    Privacy,
    Permissions,
    LoginItems,
    BackgroundItems,
    Maintenance,
    Snapshots,
    FreeRam,
    Uninstaller,
    Leftovers,
    Updater,
    AppReset,
    Installers,
    SpaceLens,
    Duplicates,
    DuplicateDownloads,
    Similar,
    LargeOld,
    Downloads,
    AiClutter,
    Vault,
    Weather,
    Intel,
    Browser,
    ScreenClean,
    Monitor,
    WindowManager,
    CaptureStudio,
    NetGuard,
    DevPackages,
    Tasks,
}

impl ToolId {
    pub const ALL: [ToolId; 34] = [
        ToolId::Junk,
        ToolId::MailAttachments,
        ToolId::Trash,
        ToolId::Malware,
        ToolId::Privacy,
        ToolId::Permissions,
        ToolId::NetGuard,
        ToolId::LoginItems,
        ToolId::BackgroundItems,
        ToolId::Maintenance,
        ToolId::Snapshots,
        ToolId::FreeRam,
        ToolId::Uninstaller,
        ToolId::Leftovers,
        ToolId::Updater,
        ToolId::AppReset,
        ToolId::Installers,
        ToolId::DevPackages,
        ToolId::SpaceLens,
        ToolId::Duplicates,
        ToolId::DuplicateDownloads,
        ToolId::Similar,
        ToolId::LargeOld,
        ToolId::Downloads,
        ToolId::AiClutter,
        ToolId::Vault,
        ToolId::Weather,
        ToolId::Intel,
        ToolId::Browser,
        ToolId::ScreenClean,
        ToolId::Monitor,
        ToolId::WindowManager,
        ToolId::CaptureStudio,
        ToolId::Tasks,
    ];

    /// Every tool that works on this system.
    pub fn available() -> impl Iterator<Item = ToolId> {
        ToolId::ALL.iter().copied().filter(|t| os().has_tool(*t))
    }

    pub fn key(self) -> &'static str {
        match self {
            ToolId::Junk => "junk",
            ToolId::MailAttachments => "mail",
            ToolId::Trash => "trash",
            ToolId::Malware => "malware",
            ToolId::Privacy => "privacy",
            ToolId::Permissions => "permissions",
            ToolId::LoginItems => "login",
            ToolId::BackgroundItems => "background",
            ToolId::Maintenance => "maintenance",
            ToolId::Snapshots => "snapshots",
            ToolId::FreeRam => "freeram",
            ToolId::Uninstaller => "uninstaller",
            ToolId::Leftovers => "leftovers",
            ToolId::Updater => "updater",
            ToolId::AppReset => "appreset",
            ToolId::Installers => "installers",
            ToolId::SpaceLens => "spacelens",
            ToolId::Duplicates => "duplicates",
            ToolId::DuplicateDownloads => "dupdownloads",
            ToolId::Similar => "similar",
            ToolId::LargeOld => "large",
            ToolId::Downloads => "downloads",
            ToolId::AiClutter => "ai",
            ToolId::Vault => "vault",
            ToolId::Weather => "weather",
            ToolId::Intel => "intel",
            ToolId::Browser => "browser",
            ToolId::ScreenClean => "screen",
            ToolId::Monitor => "monitor",
            ToolId::WindowManager => "windows",
            ToolId::CaptureStudio => "capture",
            ToolId::NetGuard => "netguard",
            ToolId::DevPackages => "devpkg",
            ToolId::Tasks => "tasks",
        }
    }

    pub fn from_key(k: &str) -> Option<ToolId> {
        ToolId::available().find(|t| t.key() == k)
    }

    pub fn name(self) -> &'static str {
        self.name_on(os())
    }

    pub fn name_on(self, os: Os) -> &'static str {
        match self {
            ToolId::Junk => "System Junk",
            ToolId::MailAttachments => "Mail Attachments",
            ToolId::Trash => os.trash_tool(),
            ToolId::Malware => "Malware Removal",
            ToolId::Privacy => "Privacy",
            ToolId::Permissions => "App Permissions",
            ToolId::LoginItems => os.startup_apps(),
            ToolId::BackgroundItems => "Background Items",
            ToolId::Maintenance => "Maintenance Tasks",
            ToolId::Snapshots => "Time Machine Snapshots",
            ToolId::FreeRam => "Free Up RAM",
            ToolId::Uninstaller => "Uninstaller",
            ToolId::Leftovers => "Leftovers",
            ToolId::Updater => "Updater",
            ToolId::AppReset => "App Reset",
            ToolId::Installers => "Installation Files",
            ToolId::SpaceLens => "Space Lens",
            ToolId::Duplicates => "Duplicates",
            ToolId::DuplicateDownloads => "Duplicate Downloads",
            ToolId::Similar => "Similar Images",
            ToolId::LargeOld => "Large & Old Files",
            ToolId::Downloads => "Downloads",
            ToolId::AiClutter => "AI Clutter",
            ToolId::Vault => "Password Vault",
            ToolId::Weather => "Weather",
            ToolId::Intel => "Intel",
            ToolId::Browser => "Browser Care",
            ToolId::ScreenClean => "Screen Cleaning",
            ToolId::Monitor => "System Monitor",
            ToolId::WindowManager => "Window Manager",
            ToolId::CaptureStudio => "Capture Studio",
            ToolId::NetGuard => "Network Guard",
            ToolId::DevPackages => "Dev & Packages",
            ToolId::Tasks => "Tasks",
        }
    }

    pub fn blurb(self) -> &'static str {
        self.blurb_on(os())
    }

    pub fn blurb_on(self, os: Os) -> &'static str {
        match self {
            ToolId::Junk => match os {
                Os::Mac => "Caches, logs, broken downloads, unused languages and developer junk.",
                Os::Windows => "Temporary files, app caches, error reports, broken downloads and old update files.",
                Os::Linux => "App caches, thumbnails, logs, broken downloads and leftover package files.",
            },
            ToolId::MailAttachments => "Local copies of email attachments you've already seen.",
            ToolId::Trash => match os {
                Os::Mac => "Empty every Trash on your Mac and connected drives.",
                Os::Windows => "Empty the Recycle Bin on every drive.",
                Os::Linux => "Empty the Trash in your home folder and on connected drives.",
            },
            ToolId::Malware => "Layered threat check: signatures, rules, a learned model and behavior.",
            ToolId::Privacy => "Browsing history, recent items and other activity traces.",
            ToolId::Permissions => "See and take back camera, microphone and other access.",
            ToolId::LoginItems => "Apps that open automatically when you log in.",
            ToolId::BackgroundItems => match os {
                Os::Mac => "Helpers and agents that run behind the scenes.",
                Os::Windows => "Services and scheduled tasks that apps added.",
                Os::Linux => "Your systemd services, and ones added by hand.",
            },
            ToolId::Maintenance => match os {
                Os::Mac => "Flush DNS, reindex Spotlight, run housekeeping scripts.",
                Os::Windows => "Flush DNS, optimize drives, repair system files.",
                Os::Linux => "Flush DNS, trim drives, shrink the system journal.",
            },
            ToolId::Snapshots => "Local Time Machine copies that hold on to disk space.",
            ToolId::FreeRam => "Make room in memory for the apps you're using.",
            ToolId::Uninstaller => match os {
                Os::Mac => "Remove apps along with all their support files.",
                Os::Windows => "Remove apps with their own uninstallers, biggest first.",
                Os::Linux => "Remove Flatpak, Snap and system packages.",
            },
            ToolId::Leftovers => "Files left behind by apps you already deleted.",
            ToolId::Updater => match os {
                Os::Mac => "Apps with newer versions available.",
                Os::Windows => "Apps winget can bring up to date.",
                Os::Linux => "Updates from your package manager, Flatpak and Snap.",
            },
            ToolId::AppReset => "Return an app to its first-launch state.",
            ToolId::Installers => match os {
                Os::Mac => "Disk images and packages you've already installed.",
                Os::Windows => "Setup programs and installer packages you've already used.",
                Os::Linux => "Package files you've already installed.",
            },
            ToolId::SpaceLens => "A bubble map of what fills your disk.",
            ToolId::Duplicates => "Identical files stored in more than one place.",
            ToolId::DuplicateDownloads => "The same download saved again and again.",
            ToolId::Similar => "Near-identical photos; keep the best shot.",
            ToolId::LargeOld => "Big files and ones you haven't opened in ages.",
            ToolId::Downloads => "Installers, archives and stale downloads.",
            ToolId::AiClutter => "Caches, logs and models left by AI tools.",
            ToolId::Vault => "Zero-knowledge encrypted vault for logins, passkeys, 2FA, SSH keys, secrets and security audits.",
            ToolId::Weather => "Live NEXRAD & global radar, satellite, severe alerts, soundings, forecast models, hurricanes and air quality.",
            ToolId::Intel => "World map of earthquakes, satellites, undersea cables, and day and night.",
            ToolId::Browser => "Close forgotten tabs and duplicates in your browser.",
            ToolId::ScreenClean => "Lock input for two minutes to wipe your screen.",
            ToolId::Monitor => "CPU, memory, disks, network, sensors, weather and clocks.",
            ToolId::WindowManager => "Snap, tile, nudge, move across displays and switch open windows.",
            ToolId::CaptureStudio => "Capture screenshots, annotate, blur, OCR text, measure and pin.",
            ToolId::NetGuard => "Audit live outgoing connections, code signatures, rules and VirusTotal.",
            ToolId::DevPackages => match os {
                Os::Mac => "Manage Homebrew formulae, PKG receipts, app slimming and dev caches.",
                Os::Windows => "Developer caches and everything winget knows is installed.",
                Os::Linux => "Developer caches and your distribution's packages.",
            },
            ToolId::Tasks => "Quick-add tasks in natural language with projects, recurring dates and boards.",
        }
    }

    pub fn module(self) -> Option<Module> {
        use ToolId::*;
        Some(match self {
            Junk | MailAttachments | Trash => Module::Cleanup,
            Malware | Privacy | Permissions | NetGuard => Module::Protection,
            LoginItems | BackgroundItems | Maintenance | Snapshots | FreeRam => Module::Performance,
            Uninstaller | Leftovers | Updater | AppReset | Installers | DevPackages => Module::Applications,
            SpaceLens | Duplicates | DuplicateDownloads | Similar | LargeOld | Downloads | AiClutter => Module::Clutter,
            Vault | Weather | Intel | Browser | ScreenClean | Monitor | WindowManager | CaptureStudio | Tasks => return None,
        })
    }

    pub fn glyph(self) -> &'static str {
        match self {
            ToolId::SpaceLens => "spacelens",
            ToolId::Vault => "vault",
            ToolId::Weather => "weather",
            ToolId::Intel => "intel",
            ToolId::Browser => "browser",
            ToolId::ScreenClean => "screen",
            ToolId::Monitor => "monitor",
            ToolId::WindowManager => "windows",
            ToolId::CaptureStudio => "capture",
            ToolId::NetGuard => "firewall",
            ToolId::DevPackages => "dev",
            ToolId::Tasks => "tasks",
            ToolId::FreeRam | ToolId::Maintenance => "performance",
            ToolId::AiClutter => "smart",
            t => t.module().map(|m| m.glyph()).unwrap_or("tools"),
        }
    }

    pub fn tint(self) -> Tint {
        match self {
            ToolId::Vault => tint((55, 142, 240), (32, 92, 200)),
            ToolId::Weather => tint((56, 174, 245), (36, 122, 224)),
            ToolId::Intel => tint((46, 176, 172), (52, 84, 190)),
            ToolId::Browser => tint((120, 230, 170), (40, 150, 170)),
            ToolId::ScreenClean => tint((180, 170, 255), (90, 70, 200)),
            ToolId::Monitor => tint((140, 220, 255), (110, 90, 255)),
            ToolId::WindowManager => tint((78, 168, 255), (42, 108, 228)),
            ToolId::CaptureStudio => tint((255, 130, 90), (220, 70, 130)),
            ToolId::NetGuard => tint((245, 96, 118), (168, 52, 152)),
            ToolId::DevPackages => tint((80, 208, 170), (36, 136, 190)),
            ToolId::Tasks => tint((96, 178, 255), (56, 196, 168)),
            t => t.module().map(|m| m.tint()).unwrap_or(tint((132, 104, 255), (80, 60, 200))),
        }
    }

    /// Opens a dedicated screen instead of the shared scan → results list.
    pub fn has_own_screen(self) -> bool {
        matches!(
            self,
            ToolId::SpaceLens
                | ToolId::Vault
                | ToolId::Weather
                | ToolId::Intel
                | ToolId::ScreenClean
                | ToolId::Monitor
                | ToolId::FreeRam
                | ToolId::WindowManager
                | ToolId::CaptureStudio
                | ToolId::NetGuard
                | ToolId::DevPackages
                | ToolId::Tasks
        )
    }

    /// Statistics category for a cleaned item, by tool (and group name when it matters).
    pub fn stat_cat(self, group: &str) -> Cat {
        match self {
            ToolId::Junk => {
                if group.contains("Language") || group.contains("Universal") {
                    Cat::LanguageFiles
                } else if group.contains("Xcode") {
                    Cat::XcodeJunk
                } else {
                    Cat::SystemJunk
                }
            }
            ToolId::MailAttachments => Cat::MailAttachments,
            ToolId::Trash => Cat::TrashBins,
            ToolId::Malware => Cat::Malware,
            ToolId::Privacy => Cat::Privacy,
            ToolId::Permissions => Cat::AppPermissions,
            ToolId::LoginItems => Cat::LoginItems,
            ToolId::BackgroundItems => Cat::BackgroundItems,
            ToolId::Maintenance => Cat::MaintenanceTask,
            ToolId::Snapshots => Cat::Snapshots,
            ToolId::FreeRam => Cat::FreeUpRam,
            ToolId::Uninstaller => Cat::Uninstall,
            ToolId::Leftovers => Cat::Leftovers,
            ToolId::Updater => Cat::UpdateApps,
            ToolId::AppReset => Cat::AppReset,
            ToolId::Installers => Cat::Installers,
            ToolId::SpaceLens => Cat::SpaceLens,
            ToolId::Duplicates | ToolId::DuplicateDownloads => Cat::Duplicates,
            ToolId::Similar => Cat::SimilarImages,
            ToolId::LargeOld => Cat::LargeFiles,
            ToolId::Downloads => {
                if group.contains("Duplicate") {
                    Cat::Duplicates
                } else {
                    Cat::Downloads
                }
            }
            ToolId::AiClutter => {
                if group.contains("model") {
                    Cat::AiModels
                } else {
                    Cat::AiJunk
                }
            }
            ToolId::Browser => Cat::Browsers,
            ToolId::Vault | ToolId::Weather | ToolId::Intel | ToolId::ScreenClean | ToolId::Monitor | ToolId::WindowManager | ToolId::CaptureStudio | ToolId::NetGuard | ToolId::DevPackages | ToolId::Tasks => Cat::MaintenanceTask,
        }
    }

    /// Label of the clean button on the results screen.
    pub fn action_word(self) -> &'static str {
        match self {
            ToolId::Malware => "Remove",
            ToolId::Privacy | ToolId::Junk | ToolId::MailAttachments | ToolId::AiClutter => "Clean",
            ToolId::Trash => "Empty",
            ToolId::Permissions => "Reset",
            ToolId::Maintenance => "Run",
            ToolId::Updater => "Update",
            ToolId::Uninstaller => "Uninstall",
            ToolId::AppReset => "Reset",
            ToolId::Snapshots => "Thin",
            ToolId::Browser => "Close Tabs",
            ToolId::LoginItems | ToolId::BackgroundItems if os() == Os::Windows => "Turn Off",
            _ => "Remove",
        }
    }
}
