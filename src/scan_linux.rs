//! Scanners for Linux: XDG folders, autostart entries, systemd, and the package managers.

use crate::fsutil::{self, hp};
use crate::scan::*;
use crate::tools::ToolId;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Handles a tool the Linux way. `None` means the shared scanner already fits.
pub fn scan(job: &Shared, tool: ToolId, _params: &ScanParams) -> Option<ScanOutput> {
    Some(match tool {
        ToolId::Junk => scan_junk(job),
        ToolId::Trash => scan_trash(job),
        ToolId::LoginItems => scan_autostart(job),
        ToolId::BackgroundItems => scan_services(job),
        ToolId::Uninstaller => scan_apps(job),
        ToolId::Updater => scan_updates(job),
        _ => return None,
    })
}

/// Quotes a value for sh.
fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| hp(fallback))
}

fn finish(groups: Vec<Group>, message: Option<String>) -> ScanOutput {
    let mut out = ScanOutput { groups, examined: 0, message };
    out.groups.retain(|g| !g.items.is_empty());
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- junk

/// Folders in ~/.cache that aren't throwaway: search and settings indexes in use, and downloaded
/// AI models, which AI Clutter lists separately.
const KEEP_CACHES: &[&str] = &["neatcraft", "dconf", "ibus", "tracker3", "huggingface", "torch", "whisper", "diffusers", "lm-studio"];

fn scan_junk(job: &Shared) -> ScanOutput {
    let cache = xdg("XDG_CACHE_HOME", ".cache");
    set(job, 0.05, "Looking at app caches…");
    let mut caches = Group::new("App Caches", "Temporary data apps rebuild when needed (~/.cache).");
    caches.items = child_dirs_sized(job, &cache, &|n| n.starts_with('.') || KEEP_CACHES.contains(&n), Action::Delete, true);
    for it in &mut caches.items {
        if it.label == "thumbnails" {
            it.label = "Thumbnails".into();
        }
    }

    set(job, 0.3, "Looking at Flatpak app caches…");
    let mut flatpak = Group::new("Flatpak App Caches", "Temporary data kept by Flatpak apps (~/.var/app).");
    for e in fs::read_dir(hp(".var/app")).into_iter().flatten().flatten() {
        if let Some(mut it) = sized_item(e.path().join("cache"), Action::EmptyContents, true, "") {
            it.label = e.file_name().to_string_lossy().to_string();
            flatpak.items.push(it);
        }
    }

    set(job, 0.4, "Looking at log files…");
    let mut logs = Group::new("Log Files", "Session and display logs in your home folder.");
    for rel in [".xsession-errors.old", ".local/share/xorg/Xorg.0.log.old", ".local/share/xorg/Xorg.1.log.old", ".local/state/wireplumber/log"] {
        logs.items.extend(sized_item(hp(rel), Action::Delete, true, ""));
    }
    let mut system_logs = Group::new("Old System Logs", "Rotated logs in /var/log (asks for your password).");
    for e in fs::read_dir("/var/log").into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.ends_with(".gz") || n.ends_with(".old") || n.ends_with(".1") {
            let p = e.path();
            let action = Action::Admin(format!("rm -f -- {}", q(&p.display().to_string())));
            system_logs.items.extend(sized_item(p, action, false, ""));
        }
    }

    set(job, 0.6, "Looking for temporary files…");
    let temp = temporary_files();
    let broken = broken_downloads();

    set(job, 0.8, "Looking at downloaded packages…");
    let mut packages = Group::new("Package Downloads", "Package files kept after installing (asks for your password).");
    for (dir, program, clean) in [
        ("/var/cache/apt/archives", "apt-get", "apt-get clean"),
        ("/var/cache/dnf", "dnf", "dnf clean packages"),
        ("/var/cache/libdnf5", "dnf", "dnf clean packages"),
        ("/var/cache/pacman/pkg", "paccache", "paccache -r"),
        ("/var/cache/zypp/packages", "zypper", "zypper clean"),
    ] {
        if fsutil::has_program(program) {
            packages.items.extend(sized_item(PathBuf::from(dir), Action::Admin(clean.into()), false, clean));
        }
    }
    finish(vec![caches, flatpak, logs, system_logs, temp, broken, packages], None)
}

// ---------------------------------------------------------------- Trash

fn scan_trash(job: &Shared) -> ScanOutput {
    set(job, 0.2, "Measuring your Trash…");
    let mut g = Group::new("Trash", "Everything in the Trash, in your home folder and on connected drives.");
    let mut places = vec![("Trash in your home folder".to_string(), fsutil::trash_home())];
    let uid = fsutil::run("id", &["-u"]).unwrap_or_default().trim().to_string();
    let user = std::env::var("USER").unwrap_or_default();
    for root in [format!("/media/{user}"), format!("/run/media/{user}"), "/mnt".into()] {
        for e in fs::read_dir(root).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            for trash in [e.path().join(format!(".Trash-{uid}")), e.path().join(".Trash").join(&uid)] {
                places.push((format!("Trash on {name}"), trash));
            }
        }
    }
    for (label, dir) in places {
        let (size, n) = fsutil::dir_size(&dir.join("files"), 1_000_000);
        if n > 0 {
            // empties both `files` and the restore records in `info`
            let mut it = Item::file(dir, size, Action::EmptyContents, true);
            it.label = label;
            it.detail = format!("{n} file{}", if n == 1 { "" } else { "s" });
            g.items.push(it);
        }
    }
    let message = g.items.is_empty().then(|| "Your Trash is already empty.".to_string());
    finish(vec![g], message)
}

// ---------------------------------------------------------------- startup

/// The keys of a desktop file's main section.
fn desktop_entry(text: &str) -> HashMap<&str, &str> {
    text.lines()
        .map(str::trim)
        .skip_while(|l| *l != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect()
}

/// The program a desktop file starts, past `env` and its variables.
fn exec_program(exec: &str) -> Option<String> {
    let exec = exec.trim();
    if let Some(rest) = exec.strip_prefix('"') {
        return rest.split('"').next().map(|s| s.to_string());
    }
    exec.split_whitespace().find(|w| !matches!(*w, "env" | "/usr/bin/env") && !w.contains('=')).map(|s| s.to_string())
}

/// Files in ~/.config/autostart that are switched on, with their name and command.
fn autostart_entries() -> Vec<(PathBuf, String, String)> {
    let mut v = vec![];
    for e in fs::read_dir(xdg("XDG_CONFIG_HOME", ".config").join("autostart")).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().map(|x| x != "desktop").unwrap_or(true) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&p) else { continue };
        let d = desktop_entry(&text);
        let off = d.get("Hidden").map(|v| *v == "true").unwrap_or(false) || d.get("X-GNOME-Autostart-enabled").map(|v| *v == "false").unwrap_or(false);
        if !off {
            let name = d.get("Name").map(|s| s.to_string()).unwrap_or_else(|| e.file_name().to_string_lossy().to_string());
            v.push((p, name, d.get("Exec").unwrap_or(&"").to_string()));
        }
    }
    v.sort_by_key(|x| x.1.to_lowercase());
    v
}

/// Programs that start by themselves, for the malware scan.
pub fn startup_programs() -> Vec<PathBuf> {
    autostart_entries().iter().filter_map(|(_, _, exec)| exec_program(exec)).map(PathBuf::from).filter(|p| p.is_absolute()).collect()
}

fn scan_autostart(job: &Shared) -> ScanOutput {
    set(job, 0.3, "Looking at startup applications…");
    let mut g = Group::new("Startup Applications", "Apps that open when you log in (~/.config/autostart). Removing one moves its entry to the Trash.");
    for (path, name, exec) in autostart_entries() {
        let program = exec_program(&exec).unwrap_or_default();
        let mut it = Item::file(path, 0, Action::Trash, false);
        it.label = name;
        it.detail = exec;
        if program.starts_with('/') && !Path::new(&program).exists() {
            it.warn = Some("App is missing".into());
            it.selected = true;
        }
        g.items.push(it);
    }
    let message = g.items.is_empty().then(|| "You haven't added any startup applications. The ones your desktop needs aren't listed.".to_string());
    finish(vec![g], message)
}

fn enabled_units(user: bool) -> Vec<String> {
    let mut args = vec!["list-unit-files", "--type=service", "--state=enabled", "--no-legend", "--no-pager"];
    if user {
        args.insert(0, "--user");
    }
    fsutil::run("systemctl", &args).unwrap_or_default().lines().filter_map(|l| l.split_whitespace().next()).map(|s| s.to_string()).collect()
}

fn scan_services(job: &Shared) -> ScanOutput {
    set(job, 0.2, "Looking at your services…");
    let mut user = Group::new("Your Services", "systemd services that run while you're logged in. Turning one off stops it now and at login.");
    for u in enabled_units(true) {
        user.items.push(Item::task(&u, "systemctl --user disable --now", Action::Shell(format!("systemctl --user disable --now {}", q(&u))), false, ""));
    }
    set(job, 0.5, "Looking at system services…");
    // Only units added by hand: the distribution's own live in /usr/lib/systemd.
    let mut system = Group::new("Services Added to This System", "systemd services in /etc/systemd/system, not part of your distribution (asks for your password).");
    for u in enabled_units(false) {
        let p = Path::new("/etc/systemd/system").join(&u);
        if fs::symlink_metadata(&p).map(|m| m.is_file()).unwrap_or(false) {
            let mut it = Item::task(&u, "systemctl disable --now", Action::Admin(format!("systemctl disable --now {}", q(&u))), false, "");
            it.path = Some(p);
            system.items.push(it);
        }
    }
    set(job, 0.8, "Looking for busy background apps…");
    let busy = busy_processes();
    let empty = user.items.is_empty() && system.items.is_empty() && busy.items.is_empty();
    finish(vec![user, system, busy], empty.then(|| "Nothing unusual is running in the background.".to_string()))
}

// ---------------------------------------------------------------- maintenance

pub const TASKS: &[TaskDef] = &[
    TaskDef { key: "dns", label: "Flush DNS Cache", detail: "Fixes websites that won't load after a network change.", admin: true },
    TaskDef { key: "trim", label: "Trim Drives", detail: "Tells SSDs which blocks are free, which keeps them fast.", admin: true },
    TaskDef { key: "journal", label: "Shrink System Journal", detail: "Removes systemd journal entries older than two weeks.", admin: true },
    TaskDef { key: "fonts", label: "Rebuild Font Cache", detail: "Fixes missing or garbled fonts after installing new ones.", admin: false },
    TaskDef { key: "unused", label: "Remove Unused Flatpak Runtimes", detail: "Runtimes no installed Flatpak app needs anymore.", admin: false },
];

/// What a task runs, or `Nothing` when its program isn't installed.
pub fn task_action(key: &str) -> Action {
    let (program, action) = match key {
        "dns" => ("resolvectl", Action::Admin("resolvectl flush-caches".into())),
        "trim" => ("fstrim", Action::Admin("fstrim --fstab --quiet-unsupported".into())),
        "journal" => ("journalctl", Action::Admin("journalctl --vacuum-time=14d".into())),
        "fonts" => ("fc-cache", Action::Shell("fc-cache -r".into())),
        "unused" => ("flatpak", Action::Shell("flatpak uninstall --unused -y --noninteractive".into())),
        _ => return Action::Nothing,
    };
    if program_installed(program) { action } else { Action::Nothing }
}

/// Administrator programs sit outside a normal user's PATH on some distributions.
fn program_installed(name: &str) -> bool {
    fsutil::has_program(name) || ["/usr/sbin", "/sbin"].iter().any(|d| Path::new(d).join(name).exists())
}

// ---------------------------------------------------------------- privacy

pub fn privacy_groups() -> Vec<Group> {
    let mut recent = Group::new("Recent Files & Histories", "Lists of recently opened files, shell command history and preview thumbnails.");
    for (rel, label, sel) in [
        (".local/share/recently-used.xbel", "Recently used files", true),
        (".cache/thumbnails", "Preview thumbnails", true),
        (".bash_history", "Terminal command history (bash)", false),
        (".zsh_history", "Terminal command history (zsh)", false),
        (".local/share/fish/fish_history", "Terminal command history (fish)", false),
        (".python_history", "Python history", false),
        (".lesshst", "Pager history", false),
    ] {
        recent.items.extend(sized_item(hp(rel), Action::Delete, sel, label));
    }
    let mut chats = Group::new("Chat Histories", "Message archives. Not selected: deleting removes your conversations.");
    for (rel, label) in [(".local/share/TelegramDesktop", "Telegram data"), (".purple/logs", "Pidgin logs")] {
        if let Some(mut it) = sized_item(hp(rel), Action::Trash, false, label) {
            it.warn = Some("Removes conversations".into());
            chats.items.push(it);
        }
    }
    vec![recent, chats]
}

// ---------------------------------------------------------------- apps

/// The package manager that installed the system's own packages.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Manager {
    Apt,
    Dnf,
    Pacman,
    Zypper,
}

fn manager() -> Option<Manager> {
    [("apt-get", Manager::Apt), ("pacman", Manager::Pacman), ("dnf", Manager::Dnf), ("zypper", Manager::Zypper)].into_iter().find(|(p, _)| fsutil::has_program(p)).map(|x| x.1)
}

/// `dpkg -S` lines look like `firefox, firefox-esr: /usr/share/applications/firefox.desktop`.
fn parse_dpkg_owners(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter(|l| !l.starts_with("diversion "))
        .filter_map(|l| l.split_once(": "))
        .filter_map(|(pkgs, file)| Some((pkgs.split(", ").next()?.to_string(), file.trim().to_string())))
        .collect()
}

/// (package, desktop file) for apps in the menu.
fn owners(m: Manager, files: &[String]) -> Vec<(String, String)> {
    let args: Vec<&str> = files.iter().map(|s| s.as_str()).collect();
    match m {
        Manager::Apt => {
            // exits with an error when any one file has no owner, so read the output regardless
            let out = fsutil::command("dpkg").arg("-S").args(&args).output();
            out.map(|o| parse_dpkg_owners(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
        }
        Manager::Pacman => files.iter().filter_map(|f| Some((fsutil::run("pacman", &["-Qoq", f])?.trim().to_string(), f.clone()))).collect(),
        Manager::Dnf | Manager::Zypper => files.iter().filter_map(|f| Some((fsutil::run("rpm", &["-qf", "--qf", "%{NAME}", f])?.trim().to_string(), f.clone()))).collect(),
    }
}

/// Bytes a package takes up on disk.
fn package_size(m: Manager, pkg: &str) -> u64 {
    match m {
        Manager::Apt => fsutil::run("dpkg-query", &["-W", "-f=${Installed-Size}", pkg]).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0) * 1024,
        Manager::Dnf | Manager::Zypper => fsutil::run("rpm", &["-q", "--qf", "%{SIZE}", pkg]).and_then(|s| s.trim().parse().ok()).unwrap_or(0),
        Manager::Pacman => 0,
    }
}

/// `snap list` rows as (name, version), without the base system snaps.
fn parse_snaps(out: &str) -> Vec<(String, String)> {
    out.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let notes = f.last().copied().unwrap_or("");
            let system = ["base", "core", "snapd", "kernel", "gadget"].iter().any(|n| notes.split(',').any(|x| x == *n));
            (f.len() >= 5 && !system).then(|| (f[0].to_string(), f[1].to_string()))
        })
        .collect()
}

fn scan_apps(job: &Shared) -> ScanOutput {
    let mut flat = Group::new("Flatpak Apps", "Settings stay in ~/.var/app after removal.");
    set(job, 0.05, "Listing Flatpak apps…");
    for l in fsutil::run("flatpak", &["list", "--app", "--columns=application,name,version"]).unwrap_or_default().lines() {
        let f: Vec<&str> = l.split('\t').map(str::trim).collect();
        if f.first().map(|id| id.contains('.')).unwrap_or(false) {
            let name = f.get(1).filter(|s| !s.is_empty()).unwrap_or(&f[0]);
            let detail = format!("{} · version {}", f[0], f.get(2).filter(|s| !s.is_empty()).unwrap_or(&"?"));
            flat.items.push(Item::task(name, &detail, Action::Shell(format!("flatpak uninstall -y --noninteractive {}", q(f[0]))), false, ""));
        }
    }
    set(job, 0.2, "Listing Snap apps…");
    let mut snaps = Group::new("Snap Apps", "snapd keeps a snapshot of each app's data for a while (asks for your password).");
    for (name, version) in parse_snaps(&fsutil::run("snap", &["list"]).unwrap_or_default()) {
        snaps.items.push(Item::task(&name, &format!("version {version}"), Action::Admin(format!("snap remove {}", q(&name))), false, ""));
    }
    set(job, 0.3, "Listing system packages…");
    let mut system = Group::new("System Packages", "Apps from your distribution. A package that others depend on is left alone (asks for your password).");
    if let Some(m) = manager() {
        let mut names: HashMap<String, String> = HashMap::new();
        for e in fs::read_dir("/usr/share/applications").into_iter().flatten().flatten() {
            let p = e.path();
            let Ok(text) = fs::read_to_string(&p) else { continue };
            let d = desktop_entry(&text);
            if d.get("NoDisplay") != Some(&"true") && d.get("Type") == Some(&"Application") {
                names.insert(p.display().to_string(), d.get("Name").unwrap_or(&"").to_string());
            }
        }
        let files: Vec<String> = names.keys().cloned().collect();
        let owned = if files.is_empty() { vec![] } else { owners(m, &files) };
        let mut seen: Vec<String> = vec![];
        for (i, (pkg, file)) in owned.iter().enumerate() {
            if cancelled(job) {
                break;
            }
            if pkg.is_empty() || pkg == "neatcraft" || seen.contains(pkg) {
                continue;
            }
            seen.push(pkg.clone());
            let name = names.get(file).filter(|n| !n.is_empty()).unwrap_or(pkg);
            set(job, 0.3 + 0.65 * i as f32 / owned.len() as f32, &format!("Looking at {name}"));
            // these refuse to remove a package that something else needs
            let remove = match m {
                Manager::Apt => format!("dpkg -r {}", q(pkg)),
                Manager::Pacman => format!("pacman -R --noconfirm {}", q(pkg)),
                Manager::Dnf | Manager::Zypper => format!("rpm -e {}", q(pkg)),
            };
            let mut it = Item::task(name, &format!("package {pkg}"), Action::Admin(remove), false, "");
            it.size = package_size(m, pkg);
            it.kind = "Applications".into();
            system.items.push(it);
        }
        system.items.sort_by(|a, b| b.size.cmp(&a.size));
    }
    finish(vec![flat, snaps, system], Some("Settings an app saved in your home folder stay after it's removed.".into()))
}

// ---------------------------------------------------------------- updates

fn parse_apt_upgradable(out: &str) -> Vec<String> {
    out.lines().filter(|l| l.contains("[upgradable")).filter_map(|l| l.split('/').next()).map(|s| s.to_string()).collect()
}

/// `dnf check-update` prints `name.arch  version  repo`, then a section on obsoleted packages.
fn parse_dnf_updates(out: &str) -> Vec<String> {
    out.lines()
        .take_while(|l| !l.starts_with("Obsoleting"))
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.len() == 3 && f[0].contains('.'))
        .filter_map(|f| f[0].rsplit_once('.').map(|x| x.0.to_string()))
        .collect()
}

fn scan_updates(job: &Shared) -> ScanOutput {
    let mut apps = Group::new("App Updates", "Updates come from the store each app was installed from.");
    set(job, 0.1, "Checking Flatpak apps…");
    for l in fsutil::run("flatpak", &["remote-ls", "--updates", "--app", "--columns=application,name,version"]).unwrap_or_default().lines() {
        let f: Vec<&str> = l.split('\t').map(str::trim).collect();
        if f.first().map(|id| id.contains('.')).unwrap_or(false) {
            let name = f.get(1).filter(|s| !s.is_empty()).unwrap_or(&f[0]);
            let detail = format!("→ {} · Flatpak", f.get(2).filter(|s| !s.is_empty()).unwrap_or(&"new version"));
            apps.items.push(Item::task(name, &detail, Action::Shell(format!("flatpak update -y --noninteractive {}", q(f[0]))), true, ""));
        }
    }
    set(job, 0.4, "Checking Snap apps…");
    for l in fsutil::run("snap", &["refresh", "--list"]).unwrap_or_default().lines().skip(1) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() >= 4 {
            apps.items.push(Item::task(f[0], &format!("→ {} · Snap", f[1]), Action::Admin(format!("snap refresh {}", q(f[0]))), true, ""));
        }
    }
    set(job, 0.7, "Checking system packages…");
    let m = manager();
    let (names, upgrade) = match m {
        Some(Manager::Apt) => (parse_apt_upgradable(&fsutil::run("apt", &["list", "--upgradable"]).unwrap_or_default()), "DEBIAN_FRONTEND=noninteractive apt-get upgrade -y"),
        Some(Manager::Dnf) => {
            // exit code 100 means "there are updates"
            let out = fsutil::command("dnf").args(["-q", "check-update"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
            (parse_dnf_updates(&out), "dnf upgrade -y")
        }
        Some(Manager::Pacman) => (
            fsutil::run("pacman", &["-Qu"]).unwrap_or_default().lines().filter_map(|l| l.split_whitespace().next()).map(|s| s.to_string()).collect(),
            "pacman -Syu --noconfirm",
        ),
        Some(Manager::Zypper) => (
            fsutil::run("zypper", &["--quiet", "list-updates"])
                .unwrap_or_default()
                .lines()
                .filter(|l| l.starts_with("v "))
                .filter_map(|l| l.split('|').nth(2))
                .map(|s| s.trim().to_string())
                .collect(),
            "zypper --non-interactive update",
        ),
        None => (vec![], ""),
    };
    // One entry: distributions expect packages to be updated together. Never pre-selected.
    let mut system = Group::new("System Packages", "Updates everything from your distribution together (asks for your password).");
    if !names.is_empty() {
        let first = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        let more = if names.len() > 4 { format!(" and {} more", names.len() - 4) } else { String::new() };
        system.items.push(Item::task(&format!("{} package updates", names.len()), &format!("{first}{more}"), Action::Admin(upgrade.into()), false, ""));
    }
    let message = (apps.items.is_empty() && system.items.is_empty()).then(|| {
        if m == Some(Manager::Apt) || m == Some(Manager::Pacman) {
            "No updates found in the package lists your system last downloaded.".to_string()
        } else {
            "No updates found.".to_string()
        }
    });
    apps.open = true;
    finish(vec![apps, system], message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_desktop_files() {
        let d = desktop_entry("# x\n[Desktop Entry]\nName=Notes\nExec=env A=1 /opt/notes/run --hidden %U\nHidden=false\n[Desktop Action New]\nExec=other\n");
        assert_eq!(d["Name"], "Notes");
        assert_eq!(exec_program(d["Exec"]).as_deref(), Some("/opt/notes/run"));
        assert_eq!(exec_program("\"/opt/My App/run\" -x").as_deref(), Some("/opt/My App/run"));
    }

    #[test]
    fn reads_package_managers() {
        let own = parse_dpkg_owners("diversion by dash from: /bin/sh\nvim-gtk3, vim-common: /usr/share/applications/vim.desktop\n");
        assert_eq!(own, vec![("vim-gtk3".to_string(), "/usr/share/applications/vim.desktop".to_string())]);
        let snaps = parse_snaps("Name  Version  Rev  Tracking  Publisher  Notes\ncore22  2024  1  latest/stable  canonical  base\nfirefox  130.0  9  latest/stable  mozilla  -\nsnapd  2.6  3  latest/stable  canonical  snapd\n");
        assert_eq!(snaps, vec![("firefox".to_string(), "130.0".to_string())]);
        assert_eq!(parse_apt_upgradable("Listing...\ncurl/noble-updates 8.5 amd64 [upgradable from: 8.4]\n"), vec!["curl"]);
        assert_eq!(parse_dnf_updates("\nkernel.x86_64   6.9   updates\npython3.12.x86_64  3.12.4  updates\nObsoleting Packages\nold.noarch 1 updates\n"), vec!["kernel", "python3.12"]);
    }

    #[test]
    fn quoting_holds() {
        assert_eq!(q("a'b; rm"), "'a'\\''b; rm'");
    }
}
