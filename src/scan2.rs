//! More scanners: AI clutter, login & background items, maintenance, snapshots,
//! privacy traces, app permissions and installers.

use crate::fsutil::{self, display_path, hp};
use crate::platform::{os, Os};
use crate::scan::*;
use std::fs;
use std::path::{Path, PathBuf};

fn shq(p: &Path) -> String {
    p.display().to_string().replace('\'', "'\\''")
}

pub fn sized_item(p: PathBuf, action: Action, selected: bool, label: &str) -> Option<Item> {
    if !p.exists() {
        return None;
    }
    let size = if p.is_dir() { fsutil::dir_size(&p, 400_000).0 } else { fs::metadata(&p).map(|m| m.len()).unwrap_or(0) };
    if size == 0 {
        return None;
    }
    let mut it = Item::file(p, size, action, selected);
    if !label.is_empty() {
        it.label = label.to_string();
    }
    Some(it)
}

// ---------------------------------------------------------------- AI Clutter

/// (group, label, path relative to home, selected, note)
const AI_CATALOG: &[(&str, &str, &str, bool, &str)] = &[
    ("Coding assistants", "Assistant CLI caches", ".claude/cache", true, "Regenerated automatically"),
    ("Coding assistants", "Assistant CLI debug logs", ".claude/debug", true, "Debug output"),
    ("Coding assistants", "Assistant CLI shell snapshots", ".claude/shell-snapshots", true, "Temporary shell state"),
    ("Coding assistants", "Assistant CLI old session logs", ".claude/projects", false, "Past conversations; kept unless you choose"),
    ("Coding assistants", "Assistant desktop logs", "Library/Logs/Claude", true, "Diagnostic logs"),
    ("Coding assistants", "Assistant desktop cache", "Library/Application Support/Claude/Cache", true, "Web cache"),
    ("Coding assistants", "Assistant desktop code cache", "Library/Application Support/Claude/Code Cache", true, "Compiled script cache"),
    ("Coding assistants", "Codex CLI logs", ".codex/log", true, "Diagnostic logs"),
    ("Coding assistants", "Codex CLI sessions", ".codex/sessions", false, "Past sessions"),
    ("Coding assistants", "Gemini CLI temp files", ".gemini/tmp", true, "Temporary files"),
    ("Coding assistants", "Browser automation profiles", ".cache/chrome-devtools-mcp", true, "Throwaway browser profiles"),
    ("Coding assistants", "Cursor cache", "Library/Application Support/Cursor/Cache", true, "Web cache"),
    ("Coding assistants", "Cursor cached data", "Library/Application Support/Cursor/CachedData", true, "Old editor builds"),
    ("Coding assistants", "Cursor logs", "Library/Application Support/Cursor/logs", true, "Diagnostic logs"),
    ("Coding assistants", "OpenCode cache", ".cache/opencode", true, "Regenerated automatically"),
    ("Coding assistants", "OpenCode logs", ".local/share/opencode/log", true, "Diagnostic logs"),
    ("Coding assistants", "Copilot logs", ".copilot/logs", true, "Diagnostic logs"),
    ("Local AI models", "Ollama models", ".ollama/models", false, "Downloaded models; delete only ones you no longer use"),
    ("Local AI models", "LM Studio models", ".lmstudio/models", false, "Downloaded models"),
    ("Local AI models", "LM Studio models (old location)", ".cache/lm-studio/models", false, "Downloaded models"),
    ("Local AI models", "Hugging Face model cache", ".cache/huggingface", false, "Cached model downloads"),
    ("Local AI models", "PyTorch hub cache", ".cache/torch", false, "Cached model downloads"),
    ("Local AI models", "Whisper speech models", ".cache/whisper", false, "Speech recognition models"),
    ("Local AI models", "Diffusion models cache", ".cache/diffusers", false, "Image model downloads"),
    ("AI app caches", "ChatGPT desktop cache", "Library/Caches/com.openai.chat", true, "Regenerated automatically"),
    ("AI app caches", "Assistant desktop updater cache", "Library/Caches/com.anthropic.claudefordesktop.ShipIt", true, "Old update downloads"),
    ("AI app caches", "Perplexity cache", "Library/Caches/ai.perplexity.mac", true, "Regenerated automatically"),
];

pub fn scan_ai(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let n = AI_CATALOG.len() as f32;
    for (i, (group, label, rel, sel, note)) in AI_CATALOG.iter().enumerate() {
        if cancelled(job) {
            break;
        }
        set(job, i as f32 / n, &format!("Checking {}", label));
        let Some(rel) = os().app_data_path(rel) else { continue };
        let p = hp(&rel);
        let action = if *sel { Action::Delete } else { Action::Trash };
        if let Some(mut it) = sized_item(p, action, *sel, label) {
            it.detail = format!("{} · {}", note, it.detail);
            if !*sel {
                it.warn = Some("Review first".into());
            }
            match out.groups.iter_mut().find(|g| g.name == *group) {
                Some(g) => g.items.push(it),
                None => {
                    let mut g = Group::new(group, "");
                    g.items.push(it);
                    out.groups.push(g);
                }
            }
        }
    }
    // Old versions of the assistant CLI: keep the newest.
    let versions = hp(".local/share/claude/versions");
    if let Ok(rd) = fs::read_dir(&versions) {
        let mut v: Vec<(PathBuf, std::time::SystemTime)> = rd
            .flatten()
            .map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)))
            .collect();
        v.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        let mut g = Group::new("Old app versions", "Older copies kept after updates; the newest is kept.");
        for (p, _) in v.into_iter().skip(1) {
            if let Some(mut it) = sized_item(p, Action::Delete, true, "") {
                it.label = format!("Assistant CLI {}", it.label);
                g.items.push(it);
            }
        }
        if !g.items.is_empty() {
            out.groups.push(g);
        }
    }
    for g in &mut out.groups {
        g.items.sort_by(|a, b| b.size.cmp(&a.size));
    }
    out.examined = AI_CATALOG.len() as u64;
    out
}

// ---------------------------------------------------------------- Login items

/// Reads "name<tab>path" lines. A path that isn't a full one is unknown, not missing.
fn parse_login_items(s: &str) -> Vec<(String, String)> {
    s.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(n, _)| !n.is_empty())
        .map(|(n, p)| (n.to_string(), if p.starts_with('/') { p.to_string() } else { String::new() }))
        .collect()
}

pub fn scan_login_items(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    set(job, 0.2, "Asking macOS for your login items…");
    let mut g = Group::new("Login Items", "Apps that open when you log in. Removing one stops it from opening automatically.");
    // One line each, since names and paths can hold commas
    let script = "set r to \"\"\ntell application \"System Events\"\nrepeat with i in login items\nset p to \"\"\ntry\nset p to path of i as text\nend try\nset r to r & (name of i) & tab & p & linefeed\nend repeat\nend tell\nreturn r";
    if let Ok(s) = fsutil::osascript(script) {
        for (name, path) in parse_login_items(&s) {
            let mut it = Item::task(
                &name,
                &display_path(Path::new(&path)),
                Action::AppleScript(format!(
                    "tell application \"System Events\" to delete login item \"{}\"",
                    fsutil::applescript_escape(&name)
                )),
                false,
                "",
            );
            if !path.is_empty() {
                it.path = Some(PathBuf::from(&path));
                if !Path::new(&path).exists() {
                    it.warn = Some("App is missing".into());
                    it.selected = true;
                }
            }
            g.items.push(it);
        }
    }
    out.groups.push(g);
    set(job, 0.6, "Looking at launch agents…");
    let mut g = Group::new("Launch Agents", "Small helpers that start when you log in (~/Library/LaunchAgents).");
    for p in plist_files(&hp("Library/LaunchAgents")) {
        let label = launch_label(&p).unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        let prog = launch_program(&p).unwrap_or_default();
        let uid = fsutil::run("id", &["-u"]).unwrap_or_default().trim().to_string();
        let cmd = format!("launchctl bootout gui/{uid} '{}' 2>/dev/null; {}", shq(&p), fsutil::sh_to_trash(&p));
        let mut it = Item::task(&label, &display_path(Path::new(&prog)), Action::Shell(cmd), false, "");
        it.path = Some(p.clone());
        if prog.starts_with('/') && !Path::new(&prog).exists() {
            it.warn = Some("Points to a missing program".into());
            it.selected = true;
        }
        g.items.push(it);
    }
    out.groups.push(g);
    out.groups.retain(|g| !g.items.is_empty());
    if out.groups.is_empty() {
        out.message = Some("No login items found. If you expected some, allow NeatCraft to control System Events when asked.".into());
    }
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- Background items

pub fn scan_background(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let uid = fsutil::run("id", &["-u"]).unwrap_or_default().trim().to_string();
    let dirs: [(&str, PathBuf, bool, &str); 3] = [
        ("Your Background Agents", hp("Library/LaunchAgents"), false, "Run while you're logged in."),
        ("Agents for All Users", PathBuf::from("/Library/LaunchAgents"), true, "Installed by apps for everyone on this Mac."),
        ("System Daemons", PathBuf::from("/Library/LaunchDaemons"), true, "Run in the background even when nobody is logged in."),
    ];
    for (i, (name, dir, admin, note)) in dirs.iter().enumerate() {
        set(job, 0.1 + 0.25 * i as f32, &format!("Looking at {}…", name.to_lowercase()));
        let mut g = Group::new(name, note);
        for p in plist_files(dir) {
            let label = launch_label(&p).unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
            if label.starts_with("com.apple.") {
                continue;
            }
            let prog = launch_program(&p).unwrap_or_default();
            let domain = if dir.starts_with("/Library/LaunchDaemons") { "system".to_string() } else { format!("gui/{uid}") };
            let base = format!("launchctl bootout {domain} '{}' 2>/dev/null; {}", shq(&p), fsutil::sh_to_trash(&p));
            let action = if *admin { Action::Admin(base) } else { Action::Shell(base) };
            let mut it = Item::task(&label, &display_path(Path::new(&prog)), action, false, "");
            it.path = Some(p.clone());
            if prog.starts_with('/') && !Path::new(&prog).exists() {
                it.warn = Some("Points to a missing program".into());
                it.selected = true;
            }
            g.items.push(it);
        }
        out.groups.push(g);
    }
    set(job, 0.85, "Looking for busy background apps…");
    let g = busy_processes();
    out.groups.push(g);
    out.groups.retain(|g| !g.items.is_empty());
    out.examined = out.count() as u64;
    out
}

/// Helpers outside the system folders that use a lot of processor time or memory.
pub fn busy_processes() -> Group {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    std::thread::sleep(std::time::Duration::from_millis(400));
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let me = std::process::id();
    let mut busy: Vec<_> = sys
        .processes()
        .iter()
        .filter(|(pid, p)| {
            let exe = p.exe().map(|e| e.display().to_string()).unwrap_or_default();
            pid.as_u32() != me
                && p.thread_kind().is_none()
                && !exe.starts_with("/System")
                && !exe.starts_with("/usr")
                && !exe.is_empty()
                && !exe.to_lowercase().starts_with("c:\\windows")
                && !exe.contains(".app/Contents/MacOS/") // regular apps are handled in Quit apps
                && (p.cpu_usage() > 5.0 || p.memory() > 400_000_000)
        })
        .map(|(pid, p)| (pid.as_u32(), p.name().to_string_lossy().to_string(), p.cpu_usage(), p.memory()))
        .collect();
    busy.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut g = Group::new("Busy Background Processes", "Helpers using a lot of processor time or memory right now. Stopping one only lasts until it restarts.");
    for (pid, name, cpu, mem) in busy.into_iter().take(12) {
        let it = Item::task(&name, &format!("{cpu:.0}% CPU · {} memory", fsutil::human_bytes(mem)), Action::Kill(pid), false, "");
        g.items.push(it);
    }
    g
}

// ---------------------------------------------------------------- Maintenance

pub struct TaskDef {
    pub key: &'static str,
    pub label: &'static str,
    pub detail: &'static str,
    pub admin: bool,
}

/// The tasks a system offers. On Linux only those whose program is installed are shown.
pub fn tasks_on(os: Os) -> &'static [TaskDef] {
    match os {
        Os::Mac => TASKS,
        Os::Windows => crate::scan_windows::TASKS,
        Os::Linux => crate::scan_linux::TASKS,
    }
}

const TASKS: &[TaskDef] = &[
    TaskDef { key: "freeram", label: "Free Up RAM", detail: "Makes room in memory for the apps you're using.", admin: false },
    TaskDef { key: "purgeable", label: "Free Up Purgeable Space", detail: "Thins local Time Machine copies so macOS releases reserved space.", admin: false },
    TaskDef { key: "dns", label: "Flush DNS Cache", detail: "Fixes websites that won't load after a network change.", admin: true },
    TaskDef { key: "mail", label: "Speed Up Mail", detail: "Rebuilds Mail's message index the next time Mail opens.", admin: false },
    TaskDef { key: "spotlight", label: "Reindex Spotlight", detail: "Rebuilds search results when Spotlight misses files.", admin: true },
    TaskDef { key: "permissions", label: "Repair Disk Permissions", detail: "Resets file permissions in your home folder.", admin: false },
    TaskDef { key: "periodic", label: "Run Maintenance Scripts", detail: "Runs macOS's daily, weekly and monthly housekeeping.", admin: true },
];

pub const TASK_DUE_DAYS: f64 = 7.0;

fn task_action(key: &str) -> Action {
    match os() {
        Os::Windows => return crate::scan_windows::task_action(key),
        Os::Linux => return crate::scan_linux::task_action(key),
        Os::Mac => {}
    }
    match key {
        "freeram" => Action::FreeRam,
        "purgeable" => Action::Shell("tmutil thinlocalsnapshots / 999999999999 4".into()),
        "dns" => Action::Admin("dscacheutil -flushcache; killall -HUP mDNSResponder".into()),
        "mail" => Action::Shell(
            "osascript -e 'tell application \"Mail\" to quit' 2>/dev/null; sleep 1; find ~/Library/Mail -maxdepth 3 -name 'Envelope Index*' -exec rm -f {} + 2>/dev/null; true".into(),
        ),
        "spotlight" => Action::Admin("mdutil -E /".into()),
        "permissions" => Action::Shell("diskutil resetUserPermissions / $(id -u)".into()),
        "periodic" => Action::Admin("periodic daily weekly monthly".into()),
        _ => Action::Nothing,
    }
}

pub fn scan_maintenance(job: &Shared) -> ScanOutput {
    set(job, 0.5, "Checking when each task last ran…");
    let last = crate::state::Persisted::load().last_task_run;
    let now = fsutil::now_secs();
    let mut g = Group::new("Maintenance Tasks", "Tasks not run in the last week are selected.");
    let tasks: Vec<&TaskDef> = tasks_on(os()).iter().filter(|t| task_action(t.key) != Action::Nothing).collect();
    for t in &tasks {
        let when = last.get(t.key).copied();
        let days = when.map(|w| (now - w) as f64 / 86400.0);
        // repairs that take many minutes wait until someone asks for them
        let due = !t.key.starts_with("slow-") && days.map(|d| d >= TASK_DUE_DAYS).unwrap_or(true);
        let ran = match days {
            None => "Never run".to_string(),
            Some(d) if d < 1.0 => "Last run today".to_string(),
            Some(d) => format!("Last run {:.0} days ago", d),
        };
        let mut it = Item::task(t.label, &format!("{} {}", t.detail, ran), task_action(t.key), due, t.key);
        if t.admin {
            it.warn = Some(if os() == Os::Windows { "Needs administrator" } else { "Needs your password" }.into());
        }
        it.age_days = days.unwrap_or(9999.0);
        g.items.push(it);
    }
    g.open = true;
    ScanOutput { groups: vec![g], examined: tasks.len() as u64, message: None }
}

// ---------------------------------------------------------------- Time Machine snapshots

pub fn scan_snapshots(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    set(job, 0.4, "Listing local snapshots…");
    let mut g = Group::new("Local Snapshots", "Copies Time Machine keeps on this disk. Your backups on other drives are not affected.");
    if let Some(s) = fsutil::run("tmutil", &["listlocalsnapshots", "/"]) {
        for line in s.lines() {
            let l = line.trim();
            if let Some(date) = l.strip_prefix("com.apple.TimeMachine.") {
                let date = date.trim_end_matches(".local");
                let pretty = date.replacen('-', "/", 2).replacen('-', " ", 1).replacen('-', ":", 2);
                let it = Item::task(
                    &format!("Snapshot {pretty}"),
                    "Local Time Machine snapshot",
                    Action::Shell(format!("tmutil deletelocalsnapshots {date}")),
                    true,
                    "snapshot",
                );
                g.items.push(it);
            }
        }
    }
    if g.items.is_empty() {
        out.message = Some("There are no local Time Machine snapshots on this Mac.".into());
    } else {
        out.groups.push(g);
    }
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- Privacy

fn chromium_profiles(base: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = fs::read_dir(base) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == "Default" || n.starts_with("Profile ") {
                v.push(e.path());
            }
        }
    }
    v
}

pub fn scan_privacy(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let browsers = os().chromium_browsers();
    for (i, (name, rel)) in browsers.iter().enumerate() {
        set(job, 0.05 + 0.1 * i as f32, &format!("Looking at {name}…"));
        let mut g = Group::new(name, "Quit the browser before cleaning. Saved passwords are never touched.");
        for prof in chromium_profiles(&hp(rel)) {
            let pname = prof.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            for (file, label, sel) in [
                ("History", "Browsing history", true),
                ("Cookies", "Cookies (signs you out of websites)", false),
                ("Network/Cookies", "Cookies (signs you out of websites)", false),
                ("Top Sites", "Top sites", true),
                ("Visited Links", "Visited links", true),
                ("Shortcuts", "Address bar shortcuts", true),
                ("Web Data", "Autofill form data", false),
                ("Network Action Predictor", "Typed address predictions", true),
            ] {
                if let Some(mut it) = sized_item(prof.join(file), Action::Delete, sel, "") {
                    it.label = format!("{label} · {pname}");
                    g.items.push(it);
                }
            }
        }
        if !g.items.is_empty() {
            out.groups.push(g);
        }
    }
    set(job, 0.6, if os() == Os::Mac { "Looking at Firefox and Safari…" } else { "Looking at Firefox…" });
    let mut g = Group::new("Firefox", "Quit Firefox before cleaning.");
    for root in os().firefox_roots() {
        if let Ok(rd) = fs::read_dir(hp(root)) {
            for e in rd.flatten() {
                let prof = e.path();
                for (file, label, sel) in [
                    ("places.sqlite", "History & bookmarks database", false),
                    ("cookies.sqlite", "Cookies (signs you out of websites)", false),
                    ("formhistory.sqlite", "Form history", true),
                    ("sessionstore-backups", "Previous sessions", true),
                ] {
                    if let Some(mut it) = sized_item(prof.join(file), Action::Delete, sel, "") {
                        it.label = format!("{label} · {}", e.file_name().to_string_lossy());
                        g.items.push(it);
                    }
                }
            }
        }
    }
    if !g.items.is_empty() {
        out.groups.push(g);
    }
    let own = match os() {
        Os::Mac => vec![],
        Os::Windows => crate::scan_windows::privacy_groups(),
        Os::Linux => crate::scan_linux::privacy_groups(),
    };
    if os() != Os::Mac {
        out.groups.extend(own.into_iter().filter(|g| !g.items.is_empty()));
        out.examined = out.count() as u64;
        return out;
    }
    let mut g = Group::new("Safari", "Needs Full Disk Access. Quit Safari before cleaning.");
    for (rel, label, sel) in [
        ("Library/Safari/History.db", "Browsing history", true),
        ("Library/Safari/RecentlyClosedTabs.plist", "Recently closed tabs", true),
        ("Library/Safari/LastSession.plist", "Last session", true),
        ("Library/Containers/com.apple.Safari/Data/Library/Caches", "Safari cache", true),
    ] {
        if let Some(it) = sized_item(hp(rel), Action::Delete, sel, label) {
            g.items.push(it);
        }
    }
    if !g.items.is_empty() {
        out.groups.push(g);
    }
    set(job, 0.8, "Looking at recent items and histories…");
    let mut g = Group::new("Recent Items & Histories", "Lists of recently opened files, shell command history and preview thumbnails.");
    let shared = hp("Library/Application Support/com.apple.sharedfilelist");
    fsutil::walk_files(&shared, false, 2000, &|| false, &mut |p, md| {
        let n = p.to_string_lossy();
        if (n.ends_with(".sfl2") || n.ends_with(".sfl3")) && n.contains("RecentDocuments") || n.contains("RecentApplications") || n.contains("RecentServers") {
            let mut it = Item::file(p.to_path_buf(), md.len(), Action::Delete, true);
            it.label = format!("Recent list: {}", it.label.trim_end_matches(".sfl3").trim_end_matches(".sfl2").rsplit('.').next().unwrap_or(""));
            g.items.push(it);
        }
    });
    for (rel, label) in [(".zsh_history", "Terminal command history (zsh)"), (".bash_history", "Terminal command history (bash)"), (".python_history", "Python history"), (".lesshst", "Pager history")] {
        if let Some(it) = sized_item(hp(rel), Action::Delete, false, label) {
            g.items.push(it);
        }
    }
    if let Some(it) = sized_item(hp("Library/Caches/com.apple.QuickLook.thumbnailcache"), Action::Delete, true, "Quick Look thumbnails") {
        g.items.push(it);
    }
    if !g.items.is_empty() {
        out.groups.push(g);
    }
    let mut g = Group::new("Chat Histories", "Message archives. Not selected: deleting removes your conversations.");
    for (rel, label) in [
        ("Library/Messages/Archive", "Messages archive"),
        ("Library/Application Support/Skype", "Skype history"),
        ("Library/Application Support/Telegram Desktop", "Telegram data"),
    ] {
        if let Some(mut it) = sized_item(hp(rel), Action::Trash, false, label) {
            it.warn = Some("Removes conversations".into());
            g.items.push(it);
        }
    }
    if !g.items.is_empty() {
        out.groups.push(g);
    }
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- App permissions

pub const TCC_SERVICES: &[(&str, &str)] = &[
    ("kTCCServiceCamera", "Camera"),
    ("kTCCServiceMicrophone", "Microphone"),
    ("kTCCServiceScreenCapture", "Screen Recording"),
    ("kTCCServiceAccessibility", "Accessibility"),
    ("kTCCServiceSystemPolicyAllFiles", "Full Disk Access"),
    ("kTCCServiceAddressBook", "Contacts"),
    ("kTCCServiceCalendar", "Calendars"),
    ("kTCCServiceReminders", "Reminders"),
    ("kTCCServicePhotos", "Photos"),
    ("kTCCServiceAppleEvents", "Automation"),
    ("kTCCServiceListenEvent", "Input Monitoring"),
    ("kTCCServiceSystemPolicyDesktopFolder", "Desktop Folder"),
    ("kTCCServiceSystemPolicyDocumentsFolder", "Documents Folder"),
    ("kTCCServiceSystemPolicyDownloadsFolder", "Downloads Folder"),
    ("kTCCServiceBluetoothAlways", "Bluetooth"),
    ("kTCCServiceLocation", "Location"),
];

pub fn service_label(s: &str) -> &str {
    TCC_SERVICES.iter().find(|(k, _)| *k == s).map(|(_, l)| *l).unwrap_or(s)
}

pub fn scan_permissions(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    set(job, 0.3, "Reading app permissions…");
    let mut rows: Vec<(String, String, bool)> = vec![];
    for db in [hp("Library/Application Support/com.apple.TCC/TCC.db"), PathBuf::from("/Library/Application Support/com.apple.TCC/TCC.db")] {
        if let Some(s) = fsutil::run("sqlite3", &["-readonly", db.to_str().unwrap_or(""), "SELECT service, client, auth_value FROM access;"]) {
            for line in s.lines() {
                let f: Vec<&str> = line.split('|').collect();
                if f.len() >= 3 {
                    rows.push((f[0].to_string(), f[1].to_string(), f[2] == "2"));
                }
            }
        }
    }
    if rows.is_empty() {
        out.message = Some(
            "macOS keeps the list of app permissions private. Give NeatCraft Full Disk Access to see it, or review them in System Settings › Privacy & Security.".into(),
        );
        // Still offer per-service resets.
        let mut g = Group::new("Reset a Permission for All Apps", "Apps will ask again the next time they need it.");
        for (svc, label) in TCC_SERVICES {
            let short = svc.trim_start_matches("kTCCService");
            g.items.push(Item::task(label, "Reset for every app", Action::Shell(format!("tccutil reset {short}")), false, ""));
        }
        out.groups.push(g);
        return out;
    }
    for (svc, label) in TCC_SERVICES {
        let mut g = Group::new(label, "Select an app to take this permission back. It will ask again next time.");
        for (s, client, allowed) in rows.iter().filter(|r| r.0 == *svc) {
            let short = svc.trim_start_matches("kTCCService");
            let name = if client.starts_with('/') {
                Path::new(client).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or(client.clone())
            } else {
                client.rsplit('.').next().unwrap_or(client).to_string()
            };
            let _ = s;
            let it = Item::task(
                &name,
                &format!("{} · {}", if *allowed { "Allowed" } else { "Denied" }, client),
                Action::Shell(format!("tccutil reset {short} {}", fsutil::sh_quote(client))),
                false,
                "",
            );
            g.items.push(it);
        }
        if !g.items.is_empty() {
            out.groups.push(g);
        }
    }
    out.examined = rows.len() as u64;
    out
}

// ---------------------------------------------------------------- Installation files

pub fn scan_installers(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut g = Group::new("Installation Files", match os() {
            Os::Mac => "Disk images and installer packages you no longer need once an app is installed.",
            Os::Windows => "Setup programs and installer packages you no longer need once an app is installed.",
            Os::Linux => "Package files you no longer need once they're installed.",
        });
    for root in [hp("Downloads"), crate::platform::desktop_dir(), hp("Documents")] {
        set(job, 0.3, &format!("Searching {}…", display_path(&root)));
        fsutil::walk_files(&root, true, 300_000, &|| cancelled(job), &mut |p, md| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if os().is_installer(&ext) || is_setup_program(&p.file_name().unwrap_or_default().to_string_lossy()) {
                let size = if md.is_dir() { fsutil::dir_size(p, 20_000).0 } else { md.len() };
                let mut it = Item::file(p.to_path_buf(), size, Action::Trash, true);
                it.age_days = fsutil::last_used(md).map(fsutil::age_days).unwrap_or(0.0);
                g.items.push(it);
            }
        });
    }
    for dir in ["/Applications", "/Applications/Utilities"] {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("Install macOS") && n.ends_with(".app") {
                    if let Some(mut it) = sized_item(e.path(), Action::Trash, true, "") {
                        it.detail = "macOS installer app".into();
                        g.items.push(it);
                    }
                }
            }
        }
    }
    g.items.sort_by(|a, b| b.size.cmp(&a.size));
    if !g.items.is_empty() {
        out.groups.push(g);
    }
    out.examined = out.count() as u64;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_items_with_commas_keep_their_own_path() {
        let v = parse_login_items("Notes, Inc\t/Applications/Notes, Inc.app\nMail\t/Applications/Mail.app\nOld\tmissing value\n\n");
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], ("Notes, Inc".into(), "/Applications/Notes, Inc.app".into()));
        assert_eq!(v[1].1, "/Applications/Mail.app");
        assert_eq!(v[2].1, "");
    }
}
