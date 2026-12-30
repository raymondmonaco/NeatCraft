//! Background jobs: scanning for items and cleaning the selected ones.

use crate::fsutil::{self, display_path, home, hp};
use crate::platform::{os, Os};
use crate::tools::ToolId;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub use crate::scan2::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Remove permanently (regenerable junk).
    Delete,
    /// Move to the user's Trash.
    Trash,
    /// Delete everything inside a folder (Trash bins).
    EmptyContents,
    /// Run a shell command.
    Shell(String),
    /// Run a shell command as administrator (batched into one password prompt).
    Admin(String),
    AppleScript(String),
    /// Stop a running process.
    Kill(u32),
    /// Free the local copy of a cloud file, keep it in the cloud.
    Evict,
    /// Move several paths to the Trash (an app and its support files). Quits the app first.
    TrashMany(Vec<PathBuf>),
    /// Thin a universal binary to this Mac's architecture.
    ThinBinary(String),
    /// Free up RAM (blocks of 256 MiB).
    FreeRam,
    /// Remember a task as run (bookkeeping only).
    Nothing,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub detail: String,
    pub path: Option<PathBuf>,
    pub size: u64,
    pub selected: bool,
    pub action: Action,
    pub warn: Option<String>,
    pub age_days: f64,
    pub kind: String,
    pub task_key: Option<String>,
}

impl Item {
    pub fn file(path: PathBuf, size: u64, action: Action, selected: bool) -> Self {
        let label = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string());
        let detail = display_path(path.parent().unwrap_or(&path));
        Item {
            label,
            detail,
            kind: fsutil::file_kind(&path).to_string(),
            path: Some(path),
            size,
            selected,
            action,
            warn: None,
            age_days: 0.0,
            task_key: None,
        }
    }
    pub fn task(label: &str, detail: &str, action: Action, selected: bool, key: &str) -> Self {
        Item {
            label: label.into(),
            detail: detail.into(),
            path: None,
            size: 0,
            selected,
            action,
            warn: None,
            age_days: 0.0,
            kind: String::new(),
            task_key: if key.is_empty() { None } else { Some(key.into()) },
        }
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub note: String,
    pub items: Vec<Item>,
    pub open: bool,
}

impl Group {
    pub fn new(name: &str, note: &str) -> Self {
        Group { name: name.into(), note: note.into(), items: vec![], open: false }
    }
    pub fn size(&self) -> u64 {
        self.items.iter().map(|i| i.size).sum()
    }
    pub fn selected_size(&self) -> u64 {
        self.items.iter().filter(|i| i.selected).map(|i| i.size).sum()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScanOutput {
    pub groups: Vec<Group>,
    pub examined: u64,
    pub message: Option<String>,
}

impl ScanOutput {
    pub fn total(&self) -> u64 {
        self.groups.iter().map(|g| g.size()).sum()
    }
    pub fn selected_size(&self) -> u64 {
        self.groups.iter().map(|g| g.selected_size()).sum()
    }
    pub fn count(&self) -> usize {
        self.groups.iter().map(|g| g.items.len()).sum()
    }
    pub fn selected_count(&self) -> usize {
        self.groups.iter().map(|g| g.items.iter().filter(|i| i.selected).count()).sum()
    }
    pub fn selected_items(&self) -> Vec<Item> {
        self.groups.iter().flat_map(|g| g.items.iter().filter(|i| i.selected).cloned()).collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct CleanOutput {
    pub bytes: u64,
    pub items: u64,
    pub errors: Vec<String>,
    pub tasks_run: Vec<String>,
}

#[derive(Default)]
pub struct Job {
    pub frac: f32,
    pub status: String,
    pub cancel: bool,
    pub done: bool,
    pub scan: Option<ScanOutput>,
    pub clean: Option<CleanOutput>,
}

pub type Shared = Arc<Mutex<Job>>;

pub fn set(job: &Shared, frac: f32, status: &str) {
    if let Ok(mut j) = job.lock() {
        j.frac = frac;
        j.status = status.to_string();
    }
}

pub fn cancelled(job: &Shared) -> bool {
    job.lock().map(|j| j.cancel).unwrap_or(true)
}

#[derive(Clone, Debug, Default)]
pub struct ScanParams {
    pub root: Option<PathBuf>,
    pub malware_mode: u8,
    pub quick: bool,
}

pub fn spawn_scan(tool: ToolId, params: ScanParams) -> Shared {
    let job: Shared = Arc::new(Mutex::new(Job { status: "Starting…".into(), ..Default::default() }));
    let j = job.clone();
    std::thread::spawn(move || {
        let own = match os() {
            Os::Mac => None,
            Os::Windows => crate::scan_windows::scan(&j, tool, &params),
            Os::Linux => crate::scan_linux::scan(&j, tool, &params),
        };
        let out = if let Some(o) = own { o } else { match tool {
            ToolId::Junk => scan_junk(&j, params.quick),
            ToolId::MailAttachments => scan_mail(&j),
            ToolId::Trash => scan_trash(&j),
            ToolId::Duplicates => scan_duplicates(&j, params.root.clone().unwrap_or_else(home), false),
            ToolId::DuplicateDownloads => scan_duplicates(&j, hp("Downloads"), true),
            ToolId::Similar => scan_similar(&j),
            ToolId::LargeOld => scan_large(&j, params.root.clone().unwrap_or_else(home)),
            ToolId::Downloads => scan_downloads(&j),
            ToolId::AiClutter => scan_ai(&j),
            ToolId::LoginItems => scan_login_items(&j),
            ToolId::BackgroundItems => scan_background(&j),
            ToolId::Maintenance => scan_maintenance(&j),
            ToolId::Snapshots => scan_snapshots(&j),
            ToolId::Malware => crate::malware::scan(&j, params.malware_mode),
            ToolId::Privacy => scan_privacy(&j),
            ToolId::Permissions => scan_permissions(&j),
            ToolId::Uninstaller => crate::apps::scan_uninstaller(&j, false),
            ToolId::AppReset => crate::apps::scan_uninstaller(&j, true),
            ToolId::Leftovers => crate::apps::scan_leftovers(&j),
            ToolId::Updater => crate::apps::scan_updates(&j),
            ToolId::Installers => scan_installers(&j),
            ToolId::Browser => crate::browser::scan(&j),
            _ => ScanOutput { message: Some("This tool has its own screen.".into()), ..Default::default() },
        } };
        if let Ok(mut g) = j.lock() {
            g.frac = 1.0;
            g.done = true;
            g.status = "Done".into();
            g.scan = Some(out);
        }
    });
    job
}

pub fn spawn_clean(items: Vec<Item>) -> Shared {
    let job: Shared = Arc::new(Mutex::new(Job { status: "Starting…".into(), ..Default::default() }));
    let j = job.clone();
    std::thread::spawn(move || {
        let out = clean(&j, items);
        if let Ok(mut g) = j.lock() {
            g.frac = 1.0;
            g.done = true;
            g.status = "Done".into();
            g.clean = Some(out);
        }
    });
    job
}

fn clean(job: &Shared, items: Vec<Item>) -> CleanOutput {
    let mut out = CleanOutput::default();
    // Batch admin commands into one password prompt.
    let admin: Vec<&Item> = items.iter().filter(|i| matches!(i.action, Action::Admin(_))).collect();
    if !admin.is_empty() {
        set(job, 0.05, "Waiting for administrator approval…");
        let script = admin
            .iter()
            .filter_map(|i| if let Action::Admin(s) = &i.action { Some(s.as_str()) } else { None })
            .collect::<Vec<_>>();
        match fsutil::run_admin(&fsutil::join_scripts(&script)) {
            Ok(_) => {
                for i in &admin {
                    out.items += 1;
                    out.bytes += i.size;
                    if let Some(k) = &i.task_key {
                        out.tasks_run.push(k.clone());
                    }
                }
            }
            Err(e) => out.errors.push(format!("Administrator tasks: {e}")),
        }
    }
    let rest: Vec<&Item> = items.iter().filter(|i| !matches!(i.action, Action::Admin(_))).collect();
    let n = rest.len().max(1);
    for (idx, it) in rest.iter().enumerate() {
        if cancelled(job) {
            out.errors.push("Stopped before finishing.".into());
            break;
        }
        set(job, 0.1 + 0.9 * idx as f32 / n as f32, &format!("Working on {}", it.label));
        let r: Result<u64, String> = match &it.action {
            Action::Delete => it.path.as_deref().map(fsutil::delete_path).unwrap_or(Ok(0)),
            Action::Trash => it.path.as_deref().map(fsutil::move_to_trash).unwrap_or(Ok(0)),
            Action::EmptyContents => it.path.as_deref().map(empty_contents).unwrap_or(Ok(0)),
            Action::Shell(s) => fsutil::run_shell(s).map(|_| it.size),
            Action::AppleScript(s) => fsutil::osascript(s).map(|_| it.size),
            Action::Kill(pid) if cfg!(target_os = "windows") => fsutil::run_any("taskkill", &["/F", "/PID", &pid.to_string()]).map(|_| 0),
            Action::Kill(pid) => fsutil::run_any("/bin/kill", &[&pid.to_string()]).map(|_| 0),
            Action::Evict => Ok(0),
            Action::TrashMany(paths) => trash_many(paths),
            Action::ThinBinary(arch) => it.path.as_deref().map(|p| thin_binary(p, arch)).unwrap_or(Ok(0)),
            Action::FreeRam => {
                crate::monitor::free_ram(None);
                Ok(0)
            }
            Action::Nothing => Ok(0),
            Action::Admin(_) => Ok(0),
        };
        match r {
            Ok(b) => {
                out.items += 1;
                out.bytes += if b > 0 { b } else { it.size };
                if let Some(k) = &it.task_key {
                    out.tasks_run.push(k.clone());
                }
            }
            Err(e) => out.errors.push(format!("{}: {}", it.label, e)),
        }
    }
    out
}

fn trash_many(paths: &[PathBuf]) -> Result<u64, String> {
    if let Some(app) = paths.iter().find(|p| p.extension().map(|e| e == "app").unwrap_or(false)) {
        if let (Some(id), _, _) = fsutil::bundle_info(app) {
            let _ = fsutil::osascript(&format!("if application id \"{id}\" is running then tell application id \"{id}\" to quit"));
            std::thread::sleep(std::time::Duration::from_millis(600));
        }
    }
    let mut total = 0;
    let mut errors = vec![];
    for p in paths {
        if !p.exists() {
            continue;
        }
        match fsutil::move_to_trash(p) {
            Ok(b) => total += b,
            Err(e) => errors.push(format!("{}: {e}", display_path(p))),
        }
    }
    if errors.is_empty() {
        Ok(total)
    } else {
        Err(errors.join("; "))
    }
}

fn empty_contents(dir: &Path) -> Result<u64, String> {
    let mut total = 0;
    let rd = fs::read_dir(dir).map_err(|e| if cfg!(target_os = "macos") { format!("{e} (Full Disk Access may be needed)") } else { e.to_string() })?;
    for e in rd.flatten() {
        total += fsutil::delete_path(&e.path()).unwrap_or(0);
    }
    Ok(total)
}

fn thin_binary(exe: &Path, keep_arch: &str) -> Result<u64, String> {
    let before = fs::metadata(exe).map(|m| m.len()).unwrap_or(0);
    let tmp = exe.with_extension("neatcraft-thin");
    fsutil::run_any("lipo", &[exe.to_str().unwrap_or(""), "-thin", keep_arch, "-output", tmp.to_str().unwrap_or("")])?;
    fs::rename(&tmp, exe).map_err(|e| e.to_string())?;
    // keep the app launchable: ad-hoc re-sign the bundle
    if let Some(app) = exe.ancestors().find(|p| p.extension().map(|e| e == "app").unwrap_or(false)) {
        let _ = fsutil::run_any("codesign", &["--force", "--deep", "--sign", "-", app.to_str().unwrap_or("")]);
    }
    let after = fs::metadata(exe).map(|m| m.len()).unwrap_or(before);
    Ok(before.saturating_sub(after))
}

// ---------------------------------------------------------------- System Junk

pub fn child_dirs_sized(job: &Shared, root: &Path, skip: &dyn Fn(&str) -> bool, action: Action, selected: bool) -> Vec<Item> {
    let mut v = vec![];
    if let Ok(rd) = fs::read_dir(root) {
        for e in rd.flatten() {
            if cancelled(job) {
                break;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if skip(&name) {
                continue;
            }
            let p = e.path();
            let (size, _) = fsutil::dir_size(&p, 200_000);
            if size < 4096 {
                continue;
            }
            let age = fs::metadata(&p).ok().and_then(|m| m.modified().ok()).map(fsutil::age_days).unwrap_or(0.0);
            let mut it = Item::file(p, size, action.clone(), selected);
            it.age_days = age;
            v.push(it);
        }
    }
    v.sort_by(|a, b| b.size.cmp(&a.size));
    v
}

fn preferred_languages() -> HashSet<String> {
    let mut set: HashSet<String> = ["en", "base", "english"].iter().map(|s| s.to_string()).collect();
    if let Some(out) = fsutil::run("defaults", &["read", "-g", "AppleLanguages"]) {
        for tok in out.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')) {
            if tok.len() >= 2 {
                let base = tok.split(['-', '_']).next().unwrap_or(tok).to_lowercase();
                set.insert(base);
                set.insert(tok.to_lowercase().replace('-', "_"));
            }
        }
    }
    set
}

pub fn this_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    }
}

fn shq(p: &Path) -> String {
    p.display().to_string().replace('\'', "'\\''")
}

/// Leftovers in the system's temporary folder that belong to this person.
pub fn temporary_files() -> Group {
    let mut g = Group::new("Temporary Files", "Leftover temporary files older than 3 days.");
    let tmp = std::env::temp_dir();
    if let Ok(rd) = fs::read_dir(&tmp) {
        for e in rd.flatten() {
            let p = e.path();
            if let Ok(md) = fs::symlink_metadata(&p) {
                let age = md.modified().ok().map(fsutil::age_days).unwrap_or(0.0);
                if age < 3.0 || md.file_type().is_symlink() || !fsutil::is_mine(&md) {
                    continue;
                }
                let size = if md.is_dir() { fsutil::dir_size(&p, 50_000).0 } else { md.len() };
                if size > 0 {
                    let mut it = Item::file(p, size, Action::Delete, true);
                    it.age_days = age;
                    g.items.push(it);
                }
            }
        }
    }
    g
}

/// Partial downloads left by browsers.
/// Whether a partial download changed in the last day. It may still be running or resumable.
fn still_downloading(p: &Path) -> bool {
    let fresh = |p: &Path| fs::symlink_metadata(p).and_then(|m| m.modified()).map(|t| fsutil::age_days(t) < 1.0).unwrap_or(true);
    // Safari's are folders whose own date doesn't change as the file inside grows
    fresh(p) || p.is_dir() && fs::read_dir(p).is_ok_and(|rd| rd.flatten().any(|e| fresh(&e.path())))
}

pub fn broken_downloads() -> Group {
    let mut g = Group::new("Broken Downloads", "Partial downloads that stalled or failed.");
    for dir in [hp("Downloads"), crate::platform::desktop_dir()] {
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n.ends_with(".crdownload") || n.ends_with(".download") || n.ends_with(".part") || n.ends_with(".partial") {
                    let p = e.path();
                    if still_downloading(&p) {
                        continue;
                    }
                    let size = if p.is_dir() { fsutil::dir_size(&p, 10_000).0 } else { e.metadata().map(|m| m.len()).unwrap_or(0) };
                    g.items.push(Item::file(p, size, Action::Trash, true));
                }
            }
        }
    }
    g
}

pub fn scan_junk(job: &Shared, quick: bool) -> ScanOutput {
    let mut out = ScanOutput::default();
    let apple_safe = |n: &str| n.starts_with("com.apple.") || n == "CloudKit" || n == "FamilyCircle" || n.starts_with('.');

    set(job, 0.05, "Looking at user cache files…");
    let mut g = Group::new("User Cache Files", "Temporary data apps rebuild when needed (~/Library/Caches).");
    g.items = child_dirs_sized(job, &hp("Library/Caches"), &|n| apple_safe(n) || n == "NeatCraft" || n == "neatcraft", Action::Delete, true);
    out.groups.push(g);

    set(job, 0.2, "Looking at system cache files…");
    let mut g = Group::new("System Cache Files", "Shared caches in /Library/Caches (asks for your password).");
    g.items = child_dirs_sized(job, Path::new("/Library/Caches"), &|n| apple_safe(n), Action::Delete, false);
    for it in &mut g.items {
        if let Some(p) = &it.path {
            it.action = Action::Admin(format!("rm -rf '{}'", shq(p)));
        }
    }
    out.groups.push(g);

    set(job, 0.3, "Looking at log files…");
    let mut g = Group::new("User Log Files", "Crash reports and diagnostic logs (~/Library/Logs).");
    g.items = child_dirs_sized(job, &hp("Library/Logs"), &|n| n.starts_with('.'), Action::Delete, true);
    out.groups.push(g);
    let mut g = Group::new("System Log Files", "System-wide logs in /Library/Logs (asks for your password).");
    g.items = child_dirs_sized(job, Path::new("/Library/Logs"), &|n| n.starts_with('.'), Action::Delete, false);
    for it in &mut g.items {
        if let Some(p) = &it.path {
            it.action = Action::Admin(format!("rm -rf '{}'", shq(p)));
        }
    }
    out.groups.push(g);

    set(job, 0.38, "Looking for temporary files…");
    out.groups.push(temporary_files());
    set(job, 0.45, "Looking for broken downloads…");
    out.groups.push(broken_downloads());

    set(job, 0.5, "Looking for developer junk…");
    let mut g = Group::new("Xcode & Developer Junk", "Derived data, old device support files and simulator caches.");
    for (rel, sel) in [
        ("Library/Developer/Xcode/DerivedData", true),
        ("Library/Developer/Xcode/iOS DeviceSupport", false),
        ("Library/Developer/Xcode/watchOS DeviceSupport", false),
        ("Library/Developer/CoreSimulator/Caches", true),
        ("Library/Developer/Xcode/Products", true),
    ] {
        let p = hp(rel);
        if p.exists() {
            let (size, _) = fsutil::dir_size(&p, 500_000);
            if size > 0 {
                let mut it = Item::file(p, size, Action::EmptyContents, sel);
                it.label = rel.rsplit('/').next().unwrap_or(rel).to_string();
                g.items.push(it);
            }
        }
    }
    out.groups.push(g);

    set(job, 0.56, "Checking login items and preferences…");
    let mut g = Group::new("Broken Login Items & Preferences", "Helpers pointing to deleted apps and damaged settings files.");
    for p in plist_files(&hp("Library/LaunchAgents")) {
        if let Some(prog) = launch_program(&p) {
            if prog.starts_with('/') && !Path::new(&prog).exists() {
                let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let mut it = Item::file(p, size, Action::Trash, true);
                it.detail = format!("Points to missing {}", prog);
                g.items.push(it);
            }
        }
    }
    let prefs = plist_files(&hp("Library/Preferences"));
    for chunk in prefs.chunks(200) {
        let strs: Vec<String> = chunk.iter().map(|p| p.display().to_string()).collect();
        let mut args: Vec<&str> = vec!["-lint"];
        args.extend(strs.iter().map(|s| s.as_str()));
        if let Ok(o) = crate::fsutil::command("plutil").args(&args).output() {
            let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
            for line in text.lines() {
                if line.trim_end().ends_with(": OK") {
                    continue;
                }
                if let Some(idx) = line.find(".plist:") {
                    let p = PathBuf::from(&line[..idx + 6]);
                    if p.exists() {
                        let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                        let mut it = Item::file(p, size, Action::Trash, true);
                        it.detail = "Damaged settings file".into();
                        g.items.push(it);
                    }
                }
            }
        }
    }
    out.groups.push(g);

    if !quick {
        set(job, 0.62, "Looking for unused language files…");
        let langs = preferred_languages();
        let mut g = Group::new(
            "Unused Language Files",
            "Translations for languages you don't use. Changing an app re-signs it, so these aren't selected.",
        );
        let mut binaries = Group::new(
            "Universal Binaries",
            "Code for the other kind of Mac processor. Thinning re-signs the app; not selected by default.",
        );
        let apps = list_apps();
        let napps = apps.len().max(1);
        for (i, app) in apps.iter().enumerate() {
            if cancelled(job) {
                break;
            }
            set(
                job,
                0.62 + 0.3 * i as f32 / napps as f32,
                &format!("Checking {}", app.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
            );
            let writable = fs::metadata(app).map(|m| !m.permissions().readonly()).unwrap_or(false)
                && !app.join("Contents/_MASReceipt").exists();
            if !writable {
                continue;
            }
            let res = app.join("Contents/Resources");
            let mut size = 0u64;
            let mut count = 0;
            if let Ok(rd) = fs::read_dir(&res) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    if let Some(lang) = n.strip_suffix(".lproj") {
                        let l = lang.to_lowercase().replace('-', "_");
                        let base = l.split('_').next().unwrap_or(&l).to_string();
                        if !langs.contains(&l) && !langs.contains(&base) {
                            size += fsutil::dir_size(&e.path(), 20_000).0;
                            count += 1;
                        }
                    }
                }
            }
            if size > 100_000 {
                let name = app.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let keep = langs.iter().map(|l| format!("! -iname '{l}*.lproj'")).collect::<Vec<_>>().join(" ");
                let cmd = format!(
                    "find '{}' -maxdepth 1 -name '*.lproj' ! -iname 'base.lproj' {} -exec rm -rf {{}} +; codesign --force --deep --sign - '{}'",
                    shq(&res),
                    keep,
                    shq(app)
                );
                let mut it = Item::file(app.clone(), size, Action::Shell(cmd), false);
                it.label = name;
                it.detail = format!("{count} languages");
                it.warn = Some("Modifies the app".into());
                g.items.push(it);
            }
            if let Some(exe) = main_executable(app) {
                if let Some(info) = fsutil::run("lipo", &["-detailed_info", exe.to_str().unwrap_or("")]) {
                    let other = if this_arch() == "arm64" { "x86_64" } else { "arm64" };
                    if info.contains(&format!("architecture {other}")) && info.contains(&format!("architecture {}", this_arch())) {
                        let slice = slice_size(&info, other);
                        if slice > 1_000_000 {
                            let mut it = Item::file(exe.clone(), slice, Action::ThinBinary(this_arch().into()), false);
                            it.label = app.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                            it.detail = format!("{other} code");
                            it.warn = Some("Modifies the app".into());
                            binaries.items.push(it);
                        }
                    }
                }
            }
        }
        g.items.sort_by(|a, b| b.size.cmp(&a.size));
        binaries.items.sort_by(|a, b| b.size.cmp(&a.size));
        out.groups.push(g);
        out.groups.push(binaries);

        let mut g = Group::new("Document Versions", "Old autosaved revisions kept by macOS.");
        let p = Path::new("/System/Volumes/Data/.DocumentRevisions-V100");
        if fs::read_dir(p).is_ok() {
            let (size, _) = fsutil::dir_size(p, 200_000);
            if size > 0 {
                let mut it = Item::file(p.to_path_buf(), size, Action::Admin(format!("rm -rf '{}'/PerUID/*", p.display())), false);
                it.label = "Document revisions".into();
                g.items.push(it);
            }
        }
        out.groups.push(g);
    }

    out.groups.retain(|g| !g.items.is_empty());
    out.examined = out.count() as u64;
    out
}

fn slice_size(info: &str, arch: &str) -> u64 {
    let mut in_arch = false;
    for line in info.lines() {
        let t = line.trim();
        if t.starts_with("architecture") {
            in_arch = t.ends_with(arch);
        } else if in_arch && t.starts_with("size") {
            return t.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        }
    }
    0
}

pub fn main_executable(app: &Path) -> Option<PathBuf> {
    let plist = app.join("Contents/Info.plist");
    let name = fsutil::run("/usr/libexec/PlistBuddy", &["-c", "Print :CFBundleExecutable", plist.to_str()?])?;
    let p = app.join("Contents/MacOS").join(name.trim());
    p.exists().then_some(p)
}

pub fn list_apps() -> Vec<PathBuf> {
    let mut v = vec![];
    for dir in [PathBuf::from("/Applications"), hp("Applications"), PathBuf::from("/Applications/Utilities")] {
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "app").unwrap_or(false) {
                    v.push(p);
                }
            }
        }
    }
    v.sort();
    v
}

pub fn plist_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "plist").unwrap_or(false)).collect())
        .unwrap_or_default()
}

/// First program argument of a launchd plist.
pub fn launch_program(plist: &Path) -> Option<String> {
    let s = plist.to_str()?;
    fsutil::run("/usr/libexec/PlistBuddy", &["-c", "Print :Program", s])
        .or_else(|| fsutil::run("/usr/libexec/PlistBuddy", &["-c", "Print :ProgramArguments:0", s]))
        .map(|x| x.trim().to_string())
}

pub fn launch_label(plist: &Path) -> Option<String> {
    fsutil::run("/usr/libexec/PlistBuddy", &["-c", "Print :Label", plist.to_str()?]).map(|x| x.trim().to_string())
}

// ---------------------------------------------------------------- Mail attachments

fn scan_mail(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut all: Vec<Item> = vec![];
    let mut roots = vec![hp("Library/Containers/com.apple.mail/Data/Library/Mail Downloads")];
    let mail = hp("Library/Mail");
    let mut denied = false;
    match fs::read_dir(&mail) {
        Ok(rd) => {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with('V') {
                    roots.push(e.path());
                }
            }
        }
        Err(_) => denied = true,
    }
    for root in roots {
        set(job, 0.3, &format!("Searching {}", display_path(&root)));
        fsutil::walk_files(&root, false, 400_000, &|| cancelled(job), &mut |p, md| {
            let s = p.to_string_lossy();
            if (s.contains("/Attachments/") || s.contains("Mail Downloads")) && md.is_file() {
                // Mail may hold the only copy, so these can be restored, and only the ones that
                // were opened from a message (which are copies) start out selected
                let mut it = Item::file(p.to_path_buf(), md.len(), Action::Trash, s.contains("Mail Downloads"));
                it.age_days = md.modified().ok().map(fsutil::age_days).unwrap_or(0.0);
                all.push(it);
            }
        });
    }
    all.sort_by(|a, b| b.size.cmp(&a.size));
    let mut by_kind: HashMap<String, Group> = HashMap::new();
    for it in all {
        let k = match it.kind.as_str() {
            "Pictures" => "Images",
            "Archives" => "Archives",
            "Documents" => "Documents & PDFs",
            _ => "Other Attachments",
        };
        by_kind.entry(k.into()).or_insert_with(|| Group::new(k, "")).items.push(it);
    }
    out.groups = by_kind.into_values().collect();
    out.groups.sort_by(|a, b| b.size().cmp(&a.size()));
    if denied {
        out.message = Some("Mail's folder is private. Give NeatCraft (or Terminal) Full Disk Access in System Settings › Privacy & Security to include it.".into());
    }
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- Trash bins

fn scan_trash(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    set(job, 0.2, "Measuring your Trash…");
    let mut g = Group::new("Trash Bins", "Everything in every Trash, on this Mac and connected drives.");
    let main = hp(".Trash");
    match fs::read_dir(&main) {
        Ok(_) => {
            let (size, n) = fsutil::dir_size(&main, 1_000_000);
            if n > 0 {
                let mut it = Item::file(main.clone(), size, Action::EmptyContents, true);
                it.label = "Trash on this Mac".into();
                it.detail = format!("{n} files");
                g.items.push(it);
            }
        }
        Err(_) => {
            g.items.push(Item::task(
                "Trash on this Mac",
                "Emptied through Finder (NeatCraft can't look inside without Full Disk Access)",
                Action::AppleScript("tell application \"Finder\" to empty trash".into()),
                true,
                "trash",
            ));
        }
    }
    let uid = fsutil::run("id", &["-u"]).unwrap_or_default().trim().to_string();
    if let Ok(rd) = fs::read_dir("/Volumes") {
        for e in rd.flatten() {
            let t = e.path().join(".Trashes").join(&uid);
            if t.exists() {
                let (size, n) = fsutil::dir_size(&t, 500_000);
                if n > 0 {
                    let mut it = Item::file(t, size, Action::EmptyContents, true);
                    it.label = format!("Trash on {}", e.file_name().to_string_lossy());
                    it.detail = format!("{n} files");
                    g.items.push(it);
                }
            }
        }
    }
    out.groups.push(g);
    set(job, 0.7, "Checking app trash folders…");
    let mut g = Group::new("App Trash", "Deleted items kept by Mail and Photos.");
    if hp("Library/Mail").exists() {
        g.items.push(Item::task(
            "Mail Trash",
            "Permanently erases messages in Mail's Trash",
            Action::AppleScript("tell application \"Mail\" to delete (every message of trash mailbox)".into()),
            false,
            "mailtrash",
        ));
    }
    if hp("Pictures/Photos Library.photoslibrary").exists() {
        g.items.push(Item::task(
            "Photos – Recently Deleted",
            "Opens Photos so you can confirm emptying Recently Deleted",
            Action::Shell("open -a Photos".into()),
            false,
            "photostrash",
        ));
    }
    if !g.items.is_empty() {
        out.groups.push(g);
    }
    out.groups.retain(|g| !g.items.is_empty());
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- Duplicates

fn hash_file(p: &Path, limit: Option<usize>) -> Option<[u8; 32]> {
    let mut f = fs::File::open(p).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0usize;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n;
        if let Some(l) = limit {
            if total >= l {
                break;
            }
        }
    }
    Some(h.finalize().into())
}

type Dated = (PathBuf, std::time::SystemTime);

/// Whether a folder between `root` and the file is a code project or a program's own folder.
fn in_project(p: &Path, root: &Path, known: &mut HashMap<PathBuf, bool>) -> bool {
    const MARKS: [&str; 14] = [
        ".git", ".hg", ".svn", "package.json", "Cargo.toml", "go.mod", "pyproject.toml", "setup.py", "requirements.txt", "pyvenv.cfg", "pom.xml",
        "build.gradle", "CMakeLists.txt", "Makefile",
    ];
    let Some(dir) = p.parent().filter(|d| d.starts_with(root)) else { return false };
    if let Some(k) = known.get(dir) {
        return *k;
    }
    const NAMES: [&str; 8] = ["node_modules", "site-packages", "vendor", "third_party", "toolchains", "hostedtoolcache", "sdk", "cellar"];
    let has = |m: &str| dir.join(m).exists();
    let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    // Installed tools keep programs in "bin" next to "lib" or "include". The home folder itself may too.
    let tool = dir != root && (NAMES.contains(&&*name) || has("bin") && (has("lib") || has("include")));
    let yes = tool || MARKS.iter().any(|m| has(m)) || dir != root && in_project(dir, root, known);
    known.insert(dir.to_path_buf(), yes);
    yes
}

pub fn scan_duplicates(job: &Shared, root: PathBuf, downloads_only: bool) -> ScanOutput {
    let mut out = ScanOutput::default();
    set(job, 0.02, &format!("Listing files in {}…", display_path(&root)));
    let mut by_size: HashMap<u64, Vec<Dated>> = HashMap::new();
    let mut examined = 0u64;
    let min = if downloads_only { 1 } else { 4096 };
    fsutil::walk_files(&root, true, 500_000, &|| cancelled(job), &mut |p, md| {
        if md.is_file() && md.len() >= min {
            examined += 1;
            by_size
                .entry(md.len())
                .or_default()
                .push((p.to_path_buf(), md.created().or_else(|_| md.modified()).unwrap_or(std::time::UNIX_EPOCH)));
        }
    });
    let candidates: Vec<_> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    let total = candidates.len().max(1);
    let mut groups_by_kind: HashMap<String, Group> = HashMap::new();
    let mut projects: HashMap<PathBuf, bool> = HashMap::new();
    for (i, (size, files)) in candidates.into_iter().enumerate() {
        if cancelled(job) {
            break;
        }
        if i % 20 == 0 {
            set(job, 0.1 + 0.85 * i as f32 / total as f32, &format!("Comparing files… {} of {}", i, total));
        }
        let mut quick: HashMap<[u8; 32], Vec<Dated>> = HashMap::new();
        for (p, t) in files {
            if let Some(h) = hash_file(&p, Some(64 * 1024)) {
                quick.entry(h).or_default().push((p, t));
            }
        }
        for (_, same) in quick.into_iter().filter(|(_, v)| v.len() > 1) {
            let mut full: HashMap<[u8; 32], Vec<Dated>> = HashMap::new();
            for (p, t) in same {
                let h = if size <= 64 * 1024 { hash_file(&p, Some(64 * 1024)) } else { hash_file(&p, None) };
                if let Some(h) = h {
                    full.entry(h).or_default().push((p, t));
                }
            }
            for (_, mut same) in full.into_iter().filter(|(_, v)| v.len() > 1) {
                same.sort_by_key(|(_, t)| *t);
                let kind = fsutil::file_kind(&same[0].0).to_string();
                let original = same[0].0.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let g = groups_by_kind.entry(kind.clone()).or_insert_with(|| Group::new(&kind, ""));
                for (idx, (p, t)) in same.iter().enumerate() {
                    let mut it = Item::file(p.clone(), size, Action::Trash, idx > 0);
                    it.age_days = fsutil::age_days(*t);
                    if in_project(p, &root, &mut projects) {
                        // Code needs each of its files where it is, copies included
                        it.selected = false;
                        it.warn = Some("Part of a project".into());
                    }
                    it.detail = if idx == 0 {
                        format!("Original (kept) · {}", display_path(p.parent().unwrap_or(p)))
                    } else {
                        format!("Copy of {} · {}", original, display_path(p.parent().unwrap_or(p)))
                    };
                    g.items.push(it);
                }
            }
        }
    }
    out.groups = groups_by_kind.into_values().collect();
    out.groups.sort_by(|a, b| b.selected_size().cmp(&a.selected_size()));
    if downloads_only {
        let mut merged = Group::new("Duplicate Downloads", "Repeated copies of the same downloaded file; the first copy is kept.");
        for g in out.groups.drain(..) {
            merged.items.extend(g.items);
        }
        if !merged.items.is_empty() {
            out.groups.push(merged);
        }
    }
    out.examined = examined;
    out
}

// ---------------------------------------------------------------- Similar images

fn image_hash(p: &Path) -> Option<u64> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    let img = if ext == "heic" {
        let tmp = std::env::temp_dir().join(format!("neatcraft-thumb-{}.jpg", std::process::id()));
        fsutil::run("sips", &["-s", "format", "jpeg", "-Z", "64", p.to_str()?, "--out", tmp.to_str()?])?;
        let i = image::open(&tmp).ok();
        let _ = fs::remove_file(&tmp);
        i?
    } else {
        image::open(p).ok()?
    };
    // difference hash on a 9x8 grayscale copy
    let small = img.resize_exact(9, 8, image::imageops::FilterType::Triangle).to_luma8();
    // Plain pictures, such as blank scans and dark photos, all hash alike
    let (low, high) = small.pixels().fold((255, 0), |(l, h), p| (p[0].min(l), p[0].max(h)));
    if high - low < 24 {
        return None;
    }
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            let a = small.get_pixel(x, y)[0];
            let b = small.get_pixel(x + 1, y)[0];
            h = (h << 1) | (a > b) as u64;
        }
    }
    Some(h)
}

pub const SIMILAR_DISTANCE: u32 = 6;

/// Groups (size, hash) pairs, largest first. Every photo in a group resembles the one that's kept.
/// Linking photos to each other instead would chain unlike ones together, and select them.
fn group_similar(photos: &[(u64, u64)]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..photos.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(photos[i].0));
    let mut sets: Vec<Vec<usize>> = vec![];
    for i in order {
        match sets.iter_mut().find(|s| (photos[s[0]].1 ^ photos[i].1).count_ones() <= SIMILAR_DISTANCE) {
            Some(s) => s.push(i),
            None => sets.push(vec![i]),
        }
    }
    sets.retain(|s| s.len() > 1);
    sets
}

fn scan_similar(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut files = vec![];
    for root in [hp("Pictures"), hp("Desktop"), hp("Downloads"), hp("Documents")] {
        set(job, 0.02, &format!("Looking for photos in {}…", display_path(&root)));
        fsutil::walk_files(&root, true, 200_000, &|| cancelled(job), &mut |p, md| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if md.is_file() && md.len() > 20_000 && matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "heic") {
                files.push((p.to_path_buf(), md.len()));
            }
        });
    }
    files.truncate(4000);
    let n = files.len().max(1);
    let mut hashes = vec![];
    for (i, (p, size)) in files.into_iter().enumerate() {
        if cancelled(job) {
            break;
        }
        if i % 5 == 0 {
            set(job, 0.05 + 0.85 * i as f32 / n as f32, &format!("Comparing photos… {} of {}", i, n));
        }
        if let Some(h) = image_hash(&p) {
            hashes.push((p, size, h));
        }
    }
    out.examined = hashes.len() as u64;
    for (idx, members) in group_similar(&hashes.iter().map(|(_, size, h)| (*size, *h)).collect::<Vec<_>>()).into_iter().enumerate() {
        let mut g = Group::new(&format!("Similar set {}", idx + 1), "The largest (most detailed) photo is kept as the best shot.");
        for (k, mi) in members.iter().enumerate() {
            let (p, size, _) = &hashes[*mi];
            let mut it = Item::file(p.clone(), *size, Action::Trash, k > 0);
            if k == 0 {
                it.detail = format!("Best shot · {}", it.detail);
            }
            g.items.push(it);
        }
        out.groups.push(g);
    }
    out.groups.sort_by(|a, b| b.selected_size().cmp(&a.selected_size()));
    out
}

// ---------------------------------------------------------------- Large & old files

pub const LARGE_MIN: u64 = 50 * 1_000_000;

pub fn age_bucket(days: f64) -> &'static str {
    if days >= 365.0 {
        "At least a year ago"
    } else if days >= 182.0 {
        "Over 6 months ago"
    } else if days >= 30.0 {
        "Over a month ago"
    } else if days >= 7.0 {
        "Over a week ago"
    } else {
        "Last week"
    }
}

fn scan_large(job: &Shared, root: PathBuf) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut huge = Group::new("Huge", "Over 1 GB");
    let mut avg = Group::new("Average", "500 MB to 1 GB");
    let mut small = Group::new("Small", "50 MB to 500 MB");
    let mut examined = 0u64;
    let mut last = std::time::Instant::now();
    fsutil::walk_files(&root, true, 2_000_000, &|| cancelled(job), &mut |p, md| {
        examined += 1;
        if last.elapsed().as_millis() > 150 {
            last = std::time::Instant::now();
            set(job, (examined as f32 / 300_000.0).min(0.95), &format!("Looking through {}", display_path(p.parent().unwrap_or(p))));
        }
        let size = if md.is_dir() { 0 } else { md.len() };
        if size >= LARGE_MIN {
            let days = fsutil::last_used(md).map(fsutil::age_days).unwrap_or(0.0);
            // never pre-selected: the person decides
            let mut it = Item::file(p.to_path_buf(), size, Action::Trash, false);
            it.age_days = days;
            it.detail = format!("{} · last opened {}", it.detail, age_bucket(days).to_lowercase());
            if size >= 1_000_000_000 {
                huge.items.push(it);
            } else if size >= 500_000_000 {
                avg.items.push(it);
            } else {
                small.items.push(it);
            }
        }
    });
    for mut g in [huge, avg, small] {
        g.items.sort_by(|a, b| b.size.cmp(&a.size));
        if !g.items.is_empty() {
            out.groups.push(g);
        }
    }
    out.examined = examined;
    out
}

// ---------------------------------------------------------------- Downloads

/// Windows setup programs share `.exe` with ordinary apps, so go by the name.
pub fn is_setup_program(name: &str) -> bool {
    let n = name.to_lowercase();
    os() == Os::Windows && n.ends_with(".exe") && (n.contains("setup") || n.contains("install"))
}

fn scan_downloads(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let dl = hp("Downloads");
    set(job, 0.1, "Reviewing your Downloads folder…");
    let mut installers = Group::new(if os() == Os::Mac { "Disk Images & Installers" } else { "Installers" }, "Installers left behind after setting up apps.");
    let mut archives = Group::new("Compressed Archives", "Selected when their extracted folder is already next to them.");
    let mut broken = Group::new("Broken & Incomplete Downloads", "Partial downloads that stalled or failed.");
    let mut other = Group::new("Other Old Downloads", "Everything else not opened for over a month.");
    let entries: Vec<_> = fs::read_dir(&dl).map(|rd| rd.flatten().collect()).unwrap_or_default();
    let names: HashSet<String> = entries.iter().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    for e in &entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let md = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = if md.is_dir() { fsutil::dir_size(&p, 100_000).0 } else { md.len() };
        let days = fsutil::last_used(&md).map(fsutil::age_days).unwrap_or(0.0);
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut it = Item::file(p.clone(), size, Action::Trash, false);
        it.age_days = days;
        it.detail = format!("Last opened {}", age_bucket(days).to_lowercase());
        match ext.as_str() {
            x if os().is_installer(x) || is_setup_program(&name) => {
                it.selected = true;
                installers.items.push(it);
            }
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" => {
                let stem = name.split('.').next().unwrap_or(&name).to_string();
                if names.contains(&stem) && dl.join(&stem).is_dir() {
                    it.selected = true;
                    it.detail = format!("Already extracted to “{stem}” · {}", it.detail);
                }
                archives.items.push(it);
            }
            "crdownload" | "download" | "part" | "partial" if still_downloading(&p) => {}
            "crdownload" | "download" | "part" | "partial" => {
                it.selected = true;
                broken.items.push(it);
            }
            _ => {
                if days >= 30.0 {
                    other.items.push(it);
                }
            }
        }
    }
    set(job, 0.5, "Looking for repeated downloads…");
    let dups = scan_duplicates(job, dl.clone(), true);
    for mut g in [installers, archives, broken] {
        g.items.sort_by(|a, b| b.size.cmp(&a.size));
        if !g.items.is_empty() {
            out.groups.push(g);
        }
    }
    out.groups.extend(dups.groups);
    other.items.sort_by(|a, b| b.size.cmp(&a.size));
    if !other.items.is_empty() {
        out.groups.push(other);
    }
    out.examined = entries.len() as u64;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similar_photos_all_resemble_the_one_kept() {
        // 0 to 1 and 1 to 2 are close, 0 to 2 is not
        let v = group_similar(&[(300, 0b0), (200, 0b11_1111), (100, 0b1111_1111_1111)]);
        assert_eq!(v, vec![vec![0, 1]]);
    }

    #[test]
    fn duplicates_inside_a_project_are_left_unselected() {
        let dir = std::env::temp_dir().join(format!("neatcraft-proj-{}", std::process::id()));
        fs::create_dir_all(dir.join("app/src/deep")).unwrap();
        fs::create_dir_all(dir.join("photos")).unwrap();
        fs::write(dir.join("app/package.json"), "{}").unwrap();
        let mut known = HashMap::new();
        assert!(in_project(&dir.join("app/src/deep/logo.png"), &dir, &mut known));
        assert!(!in_project(&dir.join("photos/logo.png"), &dir, &mut known));
        for d in ["go1.22/bin", "go1.22/lib", "go1.22/src", "x/vendor/y", "bin", "lib"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        assert!(in_project(&dir.join("go1.22/src/a.go"), &dir, &mut known), "an installed toolchain");
        assert!(in_project(&dir.join("x/vendor/y/a.c"), &dir, &mut known), "vendored code");
        assert!(!in_project(&dir.join("a.txt"), &dir, &mut HashMap::new()), "bin and lib in the home folder mean nothing");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_download_in_progress_is_not_broken() {
        let dir = std::env::temp_dir().join(format!("neatcraft-part-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("big.iso.crdownload");
        let f = fs::File::create(&p).unwrap();
        assert!(still_downloading(&p));
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86400)).unwrap();
        assert!(!still_downloading(&p));
        fs::remove_dir_all(&dir).unwrap();
    }
}
