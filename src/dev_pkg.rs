//! Dev & Packages Manager:
//! - Homebrew formulae & casks inventory, outdated check, one-click upgrade & `brew cleanup`
//! - macOS `.pkg` installer receipts browser
//! - Developer environment caches (Cargo/Rust, npm/pnpm/yarn, Xcode DerivedData, pip/uv, CocoaPods, Gradle, Docker/OrbStack)
//! - App Slimming scanner (unused `.lproj` localization bundles & Universal arm64/x86_64 architecture audit)

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct BrewPkg {
    pub name: String,
    pub version: String,
    pub is_cask: bool,
    pub outdated_to: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DevCacheItem {
    pub label: String,
    pub ecosystem: String,
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct SlimAppItem {
    pub app_name: String,
    pub app_path: PathBuf,
    pub arches: String,
    pub unused_langs: usize,
    pub lang_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct DevScanSnapshot {
    pub scanning: bool,
    pub brew_available: bool,
    pub brew_path: String,
    pub brew_pkgs: Vec<BrewPkg>,
    pub pkg_receipts: Vec<String>,
    pub dev_caches: Vec<DevCacheItem>,
    pub slim_apps: Vec<SlimAppItem>,
    pub status: String,
}

pub type SharedDev = Arc<Mutex<DevScanSnapshot>>;

pub struct DevPkgState {
    pub data: SharedDev,
    pub tab: usize, // 0 = Dev Environments, 1 = Homebrew, 2 = App Slimming, 3 = PKG Receipts
    pub filter: String,
    pub busy_action: Option<String>,
}

impl Default for DevPkgState {
    fn default() -> Self {
        Self {
            data: Arc::new(Mutex::new(DevScanSnapshot::default())),
            tab: 0,
            filter: String::new(),
            busy_action: None,
        }
    }
}

fn find_brew() -> Option<String> {
    for p in ["/opt/homebrew/bin/brew", "/usr/local/bin/brew", "brew"] {
        if p == "brew" || Path::new(p).exists() {
            if crate::fsutil::run(p, &["--version"]).is_some() {
                return Some(p.to_string());
            }
        }
    }
    None
}

fn dir_size_limited(path: &Path, depth: usize) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return path.metadata().map(|m| m.len()).unwrap_or(0);
    }
    if depth == 0 {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(path) else { return 0 };
    let mut tot = 0u64;
    for entry in rd.flatten().take(2500) {
        let p = entry.path();
        if let Ok(md) = entry.metadata() {
            if md.is_symlink() {
                continue;
            }
            if md.is_dir() {
                tot = tot.saturating_add(dir_size_limited(&p, depth - 1));
            } else {
                tot = tot.saturating_add(md.len());
            }
        }
    }
    tot
}

fn scan_dev_caches() -> Vec<DevCacheItem> {
    let candidates: [(&str, &str, &str); 13] = [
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
    ];
    let mut out = Vec::new();
    for (label, eco, rel) in candidates {
        let p = crate::fsutil::hp(rel);
        if p.exists() {
            let sz = dir_size_limited(&p, 4);
            if sz > 1024 * 1024 {
                out.push(DevCacheItem {
                    label: label.into(),
                    ecosystem: eco.into(),
                    path: p,
                    size: sz,
                });
            }
        }
    }
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

fn scan_slim_apps() -> Vec<SlimAppItem> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/Applications") else { return out };
    let keep = ["en.lproj", "en_US.lproj", "en_GB.lproj", "English.lproj", "Base.lproj"];
    for entry in rd.flatten().take(120) {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("app") {
            continue;
        }
        let app_name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let res = p.join("Contents/Resources");
        let mut unused_langs = 0usize;
        let mut lang_bytes = 0u64;
        if let Ok(rrd) = std::fs::read_dir(&res) {
            for re in rrd.flatten() {
                let n = re.file_name().to_string_lossy().to_string();
                if n.ends_with(".lproj") && !keep.iter().any(|k| k.eq_ignore_ascii_case(&n)) {
                    unused_langs += 1;
                    lang_bytes = lang_bytes.saturating_add(dir_size_limited(&re.path(), 3));
                }
            }
        }
        // Inspect executable architecture via `file` (fast, read-only)
        let macos_dir = p.join("Contents/MacOS");
        let mut arches = "Native".to_string();
        if let Ok(mrd) = std::fs::read_dir(&macos_dir) {
            if let Some(first_bin) = mrd.flatten().find(|e| e.path().is_file()) {
                if let Some(ft) = crate::fsutil::run("file", &[&first_bin.path().to_string_lossy()]) {
                    let has_arm = ft.contains("arm64");
                    let has_x86 = ft.contains("x86_64");
                    arches = match (has_arm, has_x86) {
                        (true, true) => "Universal (arm64 + x86_64)".into(),
                        (true, false) => "Apple Silicon (arm64)".into(),
                        (false, true) => "Intel (x86_64)".into(),
                        _ => "Other".into(),
                    };
                }
            }
        }
        if unused_langs > 0 || arches.starts_with("Universal") {
            out.push(SlimAppItem {
                app_name,
                app_path: p,
                arches,
                unused_langs,
                lang_bytes,
            });
        }
    }
    out.sort_by(|a, b| b.lang_bytes.cmp(&a.lang_bytes));
    out
}

pub fn spawn_scan(shared: SharedDev) {
    if let Ok(mut g) = shared.lock() {
        if g.scanning {
            return;
        }
        g.scanning = true;
        g.status = "Scanning dev environments, Homebrew, PKG receipts and app bundles…".into();
    }
    std::thread::spawn(move || {
        let dev_caches = scan_dev_caches();
        let slim_apps = scan_slim_apps();

        let brew = find_brew();
        let mut brew_pkgs = Vec::new();
        if let Some(bp) = &brew {
            if let Some(out) = crate::fsutil::run(bp, &["list", "--versions", "--formula"]) {
                for line in out.lines() {
                    let mut parts = line.split_whitespace();
                    if let (Some(name), Some(ver)) = (parts.next(), parts.next()) {
                        brew_pkgs.push(BrewPkg { name: name.into(), version: ver.into(), is_cask: false, outdated_to: None });
                    }
                }
            }
            if let Some(out) = crate::fsutil::run(bp, &["list", "--versions", "--cask"]) {
                for line in out.lines() {
                    let mut parts = line.split_whitespace();
                    if let (Some(name), Some(ver)) = (parts.next(), parts.next()) {
                        brew_pkgs.push(BrewPkg { name: name.into(), version: ver.into(), is_cask: true, outdated_to: None });
                    }
                }
            }
            if let Some(out) = crate::fsutil::run(bp, &["outdated", "--verbose"]) {
                for line in out.lines() {
                    // format: `name (1.0) < 1.1`
                    if let Some((left, right)) = line.split_once('<') {
                        let name = left.split_whitespace().next().unwrap_or("");
                        let new_v = right.trim().to_string();
                        if let Some(pkg) = brew_pkgs.iter_mut().find(|p| p.name == name) {
                            pkg.outdated_to = Some(new_v);
                        }
                    }
                }
            }
        }

        let pkg_receipts: Vec<String> = {
            #[cfg(target_os = "macos")]
            {
                crate::fsutil::run("pkgutil", &["--pkgs"])
                    .map(|o| o.lines().filter(|l| !l.starts_with("com.apple.pkg.")).map(|l| l.to_string()).take(250).collect())
                    .unwrap_or_default()
            }
            #[cfg(target_os = "windows")]
            {
                crate::fsutil::run("winget", &["list", "--accept-source-agreements"])
                    .map(|o| o.lines().skip(2).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(250).collect())
                    .unwrap_or_default()
            }
            #[cfg(target_os = "linux")]
            {
                crate::fsutil::run("dpkg-query", &["-W", "-f=${Package} ${Version}\n"])
                    .or_else(|| crate::fsutil::run("rpm", &["-qa"]))
                    .or_else(|| crate::fsutil::run("pacman", &["-Q"]))
                    .map(|o| o.lines().map(|l| l.to_string()).take(250).collect())
                    .unwrap_or_default()
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
            { vec![] }
        };

        if let Ok(mut g) = shared.lock() {
            g.brew_available = brew.is_some();
            g.brew_path = brew.unwrap_or_default();
            g.brew_pkgs = brew_pkgs;
            g.pkg_receipts = pkg_receipts;
            g.dev_caches = dev_caches;
            g.slim_apps = slim_apps;
            g.scanning = false;
            g.status = "Scan complete.".into();
        }
    });
}

pub fn run_brew_cleanup(shared: SharedDev, brew_path: String) {
    if brew_path.is_empty() {
        return;
    }
    if let Ok(mut g) = shared.lock() {
        g.status = "Running brew cleanup…".into();
    }
    std::thread::spawn(move || {
        let out = crate::fsutil::run(&brew_path, &["cleanup", "-s"]).unwrap_or_default();
        if let Ok(mut g) = shared.lock() {
            g.status = if out.trim().is_empty() {
                "Homebrew cleanup finished.".into()
            } else {
                format!("Homebrew cleanup: {}", out.lines().last().unwrap_or("done"))
            };
        }
    });
}

pub fn run_brew_upgrade_pkg(shared: SharedDev, brew_path: String, pkg: String, is_cask: bool) {
    if brew_path.is_empty() {
        return;
    }
    if let Ok(mut g) = shared.lock() {
        g.status = format!("Upgrading {pkg}…");
    }
    std::thread::spawn(move || {
        let args: Vec<&str> = if is_cask {
            vec!["upgrade", "--cask", &pkg]
        } else {
            vec!["upgrade", &pkg]
        };
        let ok = std::process::Command::new(&brew_path).args(&args).status().map(|s| s.success()).unwrap_or(false);
        if let Ok(mut g) = shared.lock() {
            if ok {
                if let Some(p) = g.brew_pkgs.iter_mut().find(|x| x.name == pkg) {
                    if let Some(nv) = p.outdated_to.take() {
                        p.version = nv;
                    }
                }
                g.status = format!("Upgraded {pkg}.");
            } else {
                g.status = format!("Could not upgrade {pkg} automatically.");
            }
        }
    });
}

/// Safely moves a developer cache folder to Trash (never deletes outside user home).
pub fn trash_dev_cache(path: &Path) -> Result<(), String> {
    let home = crate::fsutil::home();
    if !path.starts_with(&home) {
        return Err("Refused to remove path outside user home folder.".into());
    }
    crate::fsutil::move_to_trash(path).map(|_| ())
}
