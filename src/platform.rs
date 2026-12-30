//! What differs between macOS, Windows and Linux: words, shortcuts, folders and which tools exist.
//!
//! Text shown to people that names a system, or one of its apps or features, belongs here (or in
//! that system's own scanner), so someone on Linux never reads about a Mac and the other way
//! round. The `interface_names_no_system` test keeps the page files to that rule.

use crate::tools::ToolId;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

/// The system this copy was built for.
pub const BUILD: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(target_os = "windows") {
    Os::Windows
} else {
    Os::Linux
};

static PREVIEW: OnceLock<Os> = OnceLock::new();

/// The system whose words and tools are shown. Always `BUILD`, except in preview screenshots.
pub fn os() -> Os {
    PREVIEW.get().copied().unwrap_or(BUILD)
}

/// Draws screenshots as another system would show them. Only debug builds accept this.
pub fn preview_as(name: &str) {
    if !cfg!(debug_assertions) {
        return;
    }
    let os = match name.to_lowercase().as_str() {
        "mac" | "macos" => Os::Mac,
        "windows" | "pc" => Os::Windows,
        "linux" => Os::Linux,
        _ => return,
    };
    let _ = PREVIEW.set(os);
}

impl Os {
    #[cfg(test)]
    pub const ALL: [Os; 3] = [Os::Mac, Os::Windows, Os::Linux];

    fn pick<T>(self, mac: T, windows: T, linux: T) -> T {
        match self {
            Os::Mac => mac,
            Os::Windows => windows,
            Os::Linux => linux,
        }
    }

    // ------------------------------------------------------------ words

    pub fn name(self) -> &'static str {
        self.pick("macOS", "Windows", "Linux")
    }
    /// What people call the machine: "your Mac", "your PC", "your computer".
    pub fn computer(self) -> &'static str {
        self.pick("Mac", "PC", "computer")
    }
    pub fn computer_title(self) -> &'static str {
        self.pick("Mac", "PC", "Computer")
    }
    pub fn trash(self) -> &'static str {
        self.pick("Trash", "Recycle Bin", "Trash")
    }
    pub fn trash_tool(self) -> &'static str {
        self.pick("Trash Bins", "Recycle Bin", "Trash")
    }
    pub fn reveal(self) -> &'static str {
        self.pick("Show in Finder", "Show in File Explorer", "Show in File Manager")
    }
    pub fn home_folder(self) -> &'static str {
        self.pick("your Home folder", "your user folder", "your home folder")
    }
    /// Where live readings sit outside the window.
    pub fn bar(self) -> &'static str {
        self.pick("menu bar", "system tray", "panel")
    }
    pub fn bar_title(self) -> &'static str {
        self.pick("Menu Bar", "System Tray", "Panel")
    }
    /// The Linux build has no tray icon, so its settings are hidden there.
    pub fn has_bar(self) -> bool {
        self != Os::Linux
    }
    pub fn startup_apps(self) -> &'static str {
        self.pick("Login Items", "Startup Apps", "Startup Applications")
    }
    pub fn startup_disk(self) -> &'static str {
        self.pick("Startup disk", "System drive", "Root filesystem")
    }
    pub fn no_battery(self) -> &'static str {
        self.pick("Desktop Mac (AC power)", "Desktop PC (AC power)", "Desktop computer (AC power)")
    }

    // ------------------------------------------------------------ explanations

    pub fn pressure_note(self) -> &'static str {
        self.pick(
            "Pressure is macOS's own measure: green is fine, yellow means it's compressing memory, red means it's short. Add a rule for a % alert (one is set at 80%).",
            "Pressure follows how much memory is in use: green is fine, yellow is above 72%, red is above 88%. Add a rule for a % alert (one is set at 80%).",
            "Pressure follows how much memory is in use, not counting caches: green is fine, yellow is above 72%, red is above 88%. Add a rule for a % alert (one is set at 80%).",
        )
    }
    pub fn smart_totals_note(self) -> &'static str {
        self.pick(
            "NVMe lifetime SMART totals display automatically when smartmontools is installed (brew install smartmontools).",
            "NVMe lifetime SMART totals display automatically when smartmontools is installed (winget install smartmontools.smartmontools).",
            "NVMe lifetime SMART totals display automatically when smartmontools is installed from your package manager.",
        )
    }
    pub fn gpu_note(self) -> Option<&'static str> {
        self.pick(Some("Graphics memory on Apple silicon is shared with the rest of the system."), None, None)
    }
    pub fn window_list_hint(self) -> &'static str {
        self.pick(
            "Click Refresh Windows to list all open windows (requires Accessibility access in System Settings).",
            "Click Refresh Windows to list all open windows.",
            "Click Refresh Windows to list all open windows (uses wmctrl, which works in X11 sessions).",
        )
    }
    pub fn ocr_engine(self) -> &'static str {
        self.pick("Apple Vision", "Tesseract", "Tesseract")
    }
    pub fn dev_blurb(self) -> &'static str {
        self.pick(
            "Manage Homebrew formulae & casks, developer caches (Xcode, Rust, Node, Python), App Slimming, and PKG receipts.",
            "Review developer caches (NuGet, Rust, Node, Python) and everything winget knows is installed.",
            "Review developer caches (Rust, Go, Node, Python) and the packages your distribution installed.",
        )
    }
    pub fn packages_tab(self) -> &'static str {
        self.pick("PKG Receipts", "Installed Apps", "Installed Packages")
    }
    pub fn packages_title(self) -> &'static str {
        self.pick("Installed Third-Party PKG Receipts", "Installed Apps (winget)", "Installed Packages")
    }
    pub fn deep_scan_blurb(self) -> &'static str {
        self.pick(
            "Your whole home folder and /Library with every layer. Can take a while.",
            "Your whole user folder and ProgramData with every layer. Can take a while.",
            "Your whole home folder, /opt and /usr/local with every layer. Can take a while.",
        )
    }
    pub fn drop_hint(self) -> &'static str {
        self.pick(
            "(Or drag & drop any .json profile or .app onto NeatCraft)",
            "(Or drag & drop any .json profile onto NeatCraft)",
            "(Or drag & drop any .json profile onto NeatCraft)",
        )
    }
    pub fn csv_sources(self) -> &'static str {
        self.pick("1Password / Dashlane / Chrome / Safari CSV", "1Password / Dashlane / Chrome / Edge CSV", "1Password / Dashlane / Chrome / Firefox CSV")
    }
    pub fn cloud_folders(self) -> &'static str {
        self.pick("iCloud Drive, Dropbox, OneDrive, or Syncthing", "OneDrive, Dropbox, Google Drive, or Syncthing", "Nextcloud, Dropbox, or Syncthing")
    }

    // ------------------------------------------------------------ vault

    pub fn device_unlock(self) -> &'static str {
        self.pick("Touch ID", "Windows sign-in", "login keyring")
    }
    pub fn device_unlock_option(self) -> &'static str {
        self.pick("Enable Touch ID / Keychain unlock", "Unlock with my Windows account on this PC", "Unlock with my login keyring on this computer")
    }
    pub fn passwordless_blurb(self) -> &'static str {
        self.pick(
            "Create a vault protected by a random 256-bit key stored in your Mac's Keychain and unlocked with Touch ID — no master password to type.",
            "Create a vault protected by a random 256-bit key that only your Windows account on this PC can read — no master password to type.",
            "Create a vault protected by a random 256-bit key stored in your login keyring (GNOME Keyring or KWallet) — no master password to type.",
        )
    }
    pub fn policy_encryption(self) -> &'static str {
        self.pick("Require FileVault disk encryption", "Require BitLocker drive encryption", "Require LUKS disk encryption")
    }
    pub fn policy_firewall(self) -> &'static str {
        self.pick("Require the macOS firewall", "Require Windows Defender Firewall", "Require a firewall (UFW or firewalld)")
    }
    pub fn policy_app_check(self) -> Option<&'static str> {
        self.pick(Some("Require Gatekeeper"), None, None)
    }

    // ------------------------------------------------------------ keys

    /// Keys held to leave Screen Cleaning. Ctrl+Esc opens the Start menu, so only the Mac uses
    /// its Command key here.
    pub fn exit_keys(self) -> &'static str {
        self.pick("⌘ Command + Esc", "Shift + Esc", "Shift + Esc")
    }
    pub fn exit_modifier(self, m: &eframe::egui::Modifiers) -> bool {
        self.pick(m.command, m.shift, m.shift)
    }

    pub fn shortcut(self, action: &str) -> Option<&'static str> {
        let (mac, other) = match action {
            "snap:left" => ("⌃⌥←", "Ctrl+Alt+Left"),
            "snap:right" => ("⌃⌥→", "Ctrl+Alt+Right"),
            "snap:max" => ("⌃⌥⏎", "Ctrl+Alt+Enter"),
            "snap:center" => ("⌃⌥C", "Ctrl+Alt+C"),
            "snap:next_display" => ("⌃⌥⌘→", "Ctrl+Alt+Shift+Right"),
            "capture:area" => ("⇧⌘2", "Ctrl+Shift+2"),
            "capture:full" => ("⇧⌘1", "Ctrl+Shift+1"),
            "capture:ocr" => ("⇧⌘O", "Ctrl+Shift+O"),
            "tasks:quick" => ("⌥Space", "Ctrl+Shift+Space"),
            _ => return None,
        };
        Some(self.pick(mac, other, other))
    }

    /// Rewrites a saved shortcut in this system's style. Settings can arrive from another system
    /// through sync or a profile file, and older versions saved Mac symbols everywhere.
    pub fn localize_keys(self, action: &str, keys: &str) -> String {
        let default_somewhere = [Os::Mac, Os::Windows].iter().any(|o| o.shortcut(action) == Some(keys));
        if default_somewhere {
            return self.shortcut(action).unwrap_or(keys).to_string();
        }
        const NAMES: [(char, &str, &str); 8] = [
            ('⌃', "Ctrl", "Ctrl"),
            ('⌥', "Alt", "Alt"),
            ('⇧', "Shift", "Shift"),
            ('⌘', "Win", "Super"),
            ('←', "Left", "Left"),
            ('→', "Right", "Right"),
            ('↑', "Up", "Up"),
            ('↓', "Down", "Down"),
        ];
        if self == Os::Mac || !keys.contains(['⌃', '⌥', '⇧', '⌘']) {
            return keys.to_string();
        }
        let mut parts: Vec<String> = vec![];
        let mut rest = String::new();
        for c in keys.chars() {
            match NAMES.iter().find(|n| n.0 == c) {
                Some((_, w, l)) => parts.push(self.pick(*w, *w, *l).to_string()),
                None if c == '⏎' => parts.push("Enter".into()),
                None => rest.push(c),
            }
        }
        let rest = rest.trim_matches(['+', ' ']);
        if !rest.is_empty() {
            parts.push(rest.to_string());
        }
        parts.join("+")
    }

    // ------------------------------------------------------------ tools

    /// Whether a tool can do its job on this system.
    pub fn has_tool(self, t: ToolId) -> bool {
        use ToolId::*;
        match t {
            // These read Mac-only stores: Mail's folders, Time Machine, the permission database,
            // bundle ids, AppleScript browser tabs and the Mac memory counters.
            MailAttachments | Snapshots | Permissions | AppReset | Leftovers | Browser | FreeRam => self == Os::Mac,
            _ => true,
        }
    }

    // ------------------------------------------------------------ folders

    /// Browsers built on Chromium: name and folder of profiles, relative to home.
    pub fn chromium_browsers(self) -> &'static [(&'static str, &'static str)] {
        self.pick(
            &[
                ("Google Chrome", "Library/Application Support/Google/Chrome"),
                ("Microsoft Edge", "Library/Application Support/Microsoft Edge"),
                ("Brave", "Library/Application Support/BraveSoftware/Brave-Browser"),
                ("Arc", "Library/Application Support/Arc/User Data"),
                ("Vivaldi", "Library/Application Support/Vivaldi"),
            ],
            &[
                ("Google Chrome", "AppData/Local/Google/Chrome/User Data"),
                ("Microsoft Edge", "AppData/Local/Microsoft/Edge/User Data"),
                ("Brave", "AppData/Local/BraveSoftware/Brave-Browser/User Data"),
                ("Vivaldi", "AppData/Local/Vivaldi/User Data"),
            ],
            &[
                ("Google Chrome", ".config/google-chrome"),
                ("Chromium", ".config/chromium"),
                ("Chromium (Snap)", "snap/chromium/common/chromium"),
                ("Microsoft Edge", ".config/microsoft-edge"),
                ("Brave", ".config/BraveSoftware/Brave-Browser"),
                ("Vivaldi", ".config/vivaldi"),
                ("Google Chrome (Flatpak)", ".var/app/com.google.Chrome/config/google-chrome"),
                ("Chromium (Flatpak)", ".var/app/org.chromium.Chromium/config/chromium"),
            ],
        )
    }

    /// Folders that hold Firefox profiles, relative to home.
    pub fn firefox_roots(self) -> &'static [&'static str] {
        self.pick(
            &["Library/Application Support/Firefox/Profiles"],
            &["AppData/Roaming/Mozilla/Firefox/Profiles"],
            &[".mozilla/firefox", "snap/firefox/common/.mozilla/firefox", ".var/app/org.mozilla.firefox/.mozilla/firefox"],
        )
    }

    /// Finds the same app's data folder on this system from its Mac location. `None` when the
    /// folder only exists on a Mac.
    pub fn app_data_path(self, mac_rel: &str) -> Option<String> {
        if self == Os::Mac || !mac_rel.starts_with("Library/") {
            return Some(mac_rel.to_string());
        }
        if let Some(app) = mac_rel.strip_prefix("Library/Application Support/") {
            return Some(self.pick(String::new(), format!("AppData/Roaming/{app}"), format!(".config/{app}")));
        }
        if let Some(app) = mac_rel.strip_prefix("Library/Logs/") {
            return Some(self.pick(String::new(), format!("AppData/Roaming/{app}/logs"), format!(".config/{app}/logs")));
        }
        None
    }

    /// Developer caches: label, ecosystem, folder relative to home.
    pub fn dev_caches(self) -> &'static [(&'static str, &'static str, &'static str)] {
        self.pick(
            &[
                ("Xcode DerivedData", "Xcode", "Library/Developer/Xcode/DerivedData"),
                ("Xcode iOS DeviceSupport", "Xcode", "Library/Developer/Xcode/iOS DeviceSupport"),
                ("Xcode Archives", "Xcode", "Library/Developer/Xcode/Archives"),
                ("SwiftPM Cache", "Swift", "Library/Caches/org.swift.swiftpm"),
                ("Cargo Registry Cache", "Rust", ".cargo/registry/cache"),
                ("Cargo Git Checkouts", "Rust", ".cargo/git/checkouts"),
                ("npm Cache", "Node.js", ".npm/_cacache"),
                ("pnpm Store", "Node.js", "Library/pnpm/store"),
                ("Yarn Cache", "Node.js", "Library/Caches/Yarn"),
                ("Python pip Cache", "Python", "Library/Caches/pip"),
                ("Python uv Cache", "Python", ".cache/uv"),
                ("CocoaPods Cache", "iOS / CocoaPods", "Library/Caches/CocoaPods"),
                ("Gradle Caches", "Java / Android", ".gradle/caches"),
            ],
            &[
                ("NuGet Packages", ".NET", ".nuget/packages"),
                ("NuGet HTTP Cache", ".NET", "AppData/Local/NuGet/v3-cache"),
                ("Cargo Registry Cache", "Rust", ".cargo/registry/cache"),
                ("Cargo Git Checkouts", "Rust", ".cargo/git/checkouts"),
                ("npm Cache", "Node.js", "AppData/Local/npm-cache/_cacache"),
                ("pnpm Store", "Node.js", "AppData/Local/pnpm/store"),
                ("Yarn Cache", "Node.js", "AppData/Local/Yarn/Cache"),
                ("Python pip Cache", "Python", "AppData/Local/pip/Cache"),
                ("Python uv Cache", "Python", "AppData/Local/uv/cache"),
                ("Go Build Cache", "Go", "AppData/Local/go-build"),
                ("Gradle Caches", "Java / Android", ".gradle/caches"),
            ],
            &[
                ("Cargo Registry Cache", "Rust", ".cargo/registry/cache"),
                ("Cargo Git Checkouts", "Rust", ".cargo/git/checkouts"),
                ("npm Cache", "Node.js", ".npm/_cacache"),
                ("pnpm Store", "Node.js", ".local/share/pnpm/store"),
                ("Yarn Cache", "Node.js", ".cache/yarn"),
                ("Python pip Cache", "Python", ".cache/pip"),
                ("Python uv Cache", "Python", ".cache/uv"),
                ("Go Build Cache", "Go", ".cache/go-build"),
                ("ccache", "C / C++", ".cache/ccache"),
                ("Gradle Caches", "Java / Android", ".gradle/caches"),
            ],
        )
    }

    /// File types that install software. AppImages are left out: the file is the app itself.
    pub fn is_installer(self, ext: &str) -> bool {
        let own: &[&str] = self.pick(&["dmg", "pkg", "mpkg", "iso", "xip"], &["msi", "msix", "msixbundle", "appx", "appxbundle"], &["deb", "rpm", "flatpakref"]);
        own.contains(&ext)
    }
}

/// The user's desktop folder. Windows often moves it into OneDrive, and Linux names it in the
/// person's language.
pub fn desktop_dir() -> PathBuf {
    match BUILD {
        Os::Mac => {}
        Os::Windows => {
            if let Some(d) = std::env::var_os("OneDrive").map(|d| PathBuf::from(d).join("Desktop")).filter(|d| d.is_dir()) {
                return d;
            }
        }
        Os::Linux => {
            if let Some(d) = crate::fsutil::run("xdg-user-dir", &["DESKTOP"]).map(|s| PathBuf::from(s.trim())).filter(|d| d.is_dir() && *d != crate::fsutil::home()) {
                return d;
            }
        }
    }
    crate::fsutil::hp("Desktop")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words that belong to one system.
    const MAC_WORDS: [&str; 16] = [
        "Mac", "macOS", "Finder", "Keychain", "Touch ID", "Time Machine", "Spotlight", "Homebrew", "FileVault", "Gatekeeper", "Xcode", "Apple", "⌘", "⌥", "Safari", "Menu Bar",
    ];
    const WINDOWS_WORDS: [&str; 6] = ["Recycle Bin", "File Explorer", "Windows", "BitLocker", "winget", "PC"];

    fn has_word(text: &str, word: &str) -> bool {
        text.match_indices(word).any(|(i, _)| {
            let edge = |c: Option<char>| !c.map(|c| c.is_alphanumeric()).unwrap_or(false);
            !word.chars().all(|c| c.is_alphanumeric() || c == ' ') || (edge(text[..i].chars().next_back()) && edge(text[i + word.len()..].chars().next()))
        })
    }

    #[test]
    fn tools_only_speak_their_own_system() {
        for os in Os::ALL {
            let foreign: Vec<&str> = match os {
                Os::Mac => WINDOWS_WORDS.to_vec(),
                Os::Windows => MAC_WORDS.to_vec(),
                Os::Linux => MAC_WORDS.iter().chain(&WINDOWS_WORDS).copied().collect(),
            };
            let mut texts: Vec<String> = ToolId::ALL
                .iter()
                .filter(|t| os.has_tool(**t))
                .flat_map(|t| [t.name_on(os).to_string(), t.blurb_on(os).to_string()])
                .collect();
            texts.extend(crate::tools::Module::ALL.iter().map(|m| m.blurb_on(os).to_string()));
            for t in [
                os.trash(), os.trash_tool(), os.reveal(), os.home_folder(), os.bar(), os.startup_apps(), os.startup_disk(), os.no_battery(),
                os.pressure_note(), os.smart_totals_note(), os.window_list_hint(), os.ocr_engine(), os.dev_blurb(), os.packages_tab(),
                os.packages_title(), os.deep_scan_blurb(), os.drop_hint(), os.csv_sources(), os.cloud_folders(), os.device_unlock(),
                os.device_unlock_option(), os.passwordless_blurb(), os.policy_encryption(), os.policy_firewall(), os.exit_keys(),
            ] {
                texts.push(t.to_string());
            }
            texts.extend(crate::scan2::tasks_on(os).iter().flat_map(|t| [t.label.to_string(), t.detail.to_string()]));
            for t in &texts {
                for w in &foreign {
                    // "Refresh Windows" and "open windows" are about windows, not the system
                    let t = t.replace("Refresh Windows", "");
                    assert!(!has_word(&t, w), "{os:?} shows {w:?} in {t:?}");
                }
            }
        }
    }

    /// Page files must take system-specific words from this module.
    #[test]
    fn interface_names_no_system() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut bad = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("ui_") || name == "app.rs") {
                continue;
            }
            let src = std::fs::read_to_string(e.path()).unwrap();
            for (n, line) in src.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                // every second piece between quotes is a string
                for s in line.split('"').skip(1).step_by(2) {
                    let s = s.replace("Refresh Windows", "").replace("System.Windows.Forms", "");
                    if MAC_WORDS.iter().chain(&WINDOWS_WORDS).any(|w| has_word(&s, w)) && !line.contains("Os::") {
                        bad.push(format!("{name}:{}: {}", n + 1, line.trim()));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "move these words to platform.rs:\n{}", bad.join("\n"));
    }

    #[test]
    fn shortcuts_follow_the_system() {
        assert_eq!(Os::Windows.localize_keys("snap:left", "⌃⌥←"), "Ctrl+Alt+Left");
        assert_eq!(Os::Mac.localize_keys("snap:left", "Ctrl+Alt+Left"), "⌃⌥←");
        assert_eq!(Os::Linux.localize_keys("capture:area", "⇧⌘7"), "Shift+Super+7");
        assert_eq!(Os::Windows.localize_keys("capture:area", "⇧⌘7"), "Shift+Win+7");
        assert_eq!(Os::Linux.localize_keys("capture:area", "Ctrl+F9"), "Ctrl+F9");
        for os in Os::ALL {
            for b in crate::state::default_shortcuts() {
                let own = os.shortcut(&b.action).expect("every action has a shortcut");
                assert_eq!(os.localize_keys(&b.action, own), own);
            }
        }
    }

    #[test]
    fn app_data_moves_with_the_system() {
        let p = "Library/Application Support/Cursor/Cache";
        assert_eq!(Os::Mac.app_data_path(p).as_deref(), Some(p));
        assert_eq!(Os::Windows.app_data_path(p).as_deref(), Some("AppData/Roaming/Cursor/Cache"));
        assert_eq!(Os::Linux.app_data_path(p).as_deref(), Some(".config/Cursor/Cache"));
        assert_eq!(Os::Linux.app_data_path("Library/Caches/com.openai.chat"), None);
        assert_eq!(Os::Linux.app_data_path(".ollama/models").as_deref(), Some(".ollama/models"));
    }
}
