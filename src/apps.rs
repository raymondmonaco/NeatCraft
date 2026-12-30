//! Applications: Uninstaller, App Reset, Leftovers and Updater.

use crate::fsutil::{self, display_path, hp};
use crate::scan::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const UNUSED_DAYS: f64 = 180.0;
pub const LEFTOVER_MIN_AGE_DAYS: f64 = 30.0;

pub struct AppInfo {
    pub path: PathBuf,
    pub name: String,
    pub id: Option<String>,
    pub version: Option<String>,
    pub from_store: bool,
}

pub fn app_info(path: &Path) -> AppInfo {
    let (id, version, name) = fsutil::bundle_info(path);
    AppInfo {
        name: name.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
        id,
        version,
        from_store: path.join("Contents/_MASReceipt").exists(),
        path: path.to_path_buf(),
    }
}

/// Days since the app was last opened (Spotlight's record), if known.
pub fn last_opened_days(app: &Path) -> Option<f64> {
    let s = fsutil::run("mdls", &["-raw", "-name", "kMDItemLastUsedDate", app.to_str()?])?;
    let s = s.trim();
    if s.is_empty() || s == "(null)" {
        return None;
    }
    let dt = chrono::DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S %z").ok()?;
    Some((fsutil::now_secs() - dt.timestamp()) as f64 / 86400.0)
}

fn push_if(v: &mut Vec<PathBuf>, p: PathBuf) {
    if p.exists() && !v.contains(&p) {
        v.push(p);
    }
}

/// Support files that belong to an app (by bundle id and, for a few folders, by exact name).
pub fn related_files(name: &str, id: Option<&str>) -> Vec<PathBuf> {
    let mut v = vec![];
    let lib = hp("Library");
    if let Some(id) = id {
        for sub in ["Application Support", "Caches", "Containers", "HTTPStorages", "WebKit", "Logs", "Application Scripts"] {
            push_if(&mut v, lib.join(sub).join(id));
        }
        push_if(&mut v, lib.join("Preferences").join(format!("{id}.plist")));
        push_if(&mut v, lib.join("Saved Application State").join(format!("{id}.savedState")));
        push_if(&mut v, lib.join("Cookies").join(format!("{id}.binarycookies")));
        push_if(&mut v, lib.join("HTTPStorages").join(format!("{id}.binarycookies")));
        for (dir, prefix_match) in [("Preferences/ByHost", true), ("LaunchAgents", true), ("Containers", true), ("Group Containers", false)] {
            if let Ok(rd) = fs::read_dir(lib.join(dir)) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    let hit = if prefix_match { n.starts_with(&format!("{id}.")) } else { n.ends_with(&format!(".{id}")) || n == id };
                    if hit {
                        push_if(&mut v, e.path());
                    }
                }
            }
        }
    }
    // The app picks its own name, so it mustn't be able to point outside these folders
    if name.len() >= 4 && !name.contains(['/', '\\']) && !name.starts_with('.') {
        for sub in ["Application Support", "Caches", "Logs"] {
            push_if(&mut v, lib.join(sub).join(name));
        }
    }
    v
}

fn total_size(paths: &[PathBuf]) -> u64 {
    paths.iter().map(|p| if p.is_dir() { fsutil::dir_size(p, 300_000).0 } else { fs::metadata(p).map(|m| m.len()).unwrap_or(0) }).sum()
}

fn protected(info: &AppInfo) -> bool {
    let id = info.id.as_deref().unwrap_or("");
    id == "com.apple.Safari" || id.starts_with("com.apple.dt.Xcode") && false || info.name == "NeatCraft" || info.path.starts_with("/System")
}

pub fn scan_uninstaller(job: &Shared, reset: bool) -> ScanOutput {
    let mut out = ScanOutput::default();
    let apps = list_apps();
    let n = apps.len().max(1);
    let mut unused = Group::new("Not Opened in 6 Months", "Apps you haven't used for a long time.");
    let mut store = Group::new("From the App Store", "");
    let mut other = Group::new("Other Applications", "");
    for (i, path) in apps.iter().enumerate() {
        if cancelled(job) {
            break;
        }
        let info = app_info(path);
        set(job, i as f32 / n as f32, &format!("Looking at {}", info.name));
        if protected(&info) {
            continue;
        }
        let related = related_files(&info.name, info.id.as_deref());
        let app_size = fsutil::dir_size(path, 300_000).0;
        let data_size = total_size(&related);
        let days = last_opened_days(path);
        let opened = match days {
            None => "never opened".to_string(),
            Some(d) if d < 1.0 => "opened today".to_string(),
            Some(d) => format!("opened {} ago", if d < 60.0 { format!("{:.0} days", d) } else { format!("{:.0} months", d / 30.4) }),
        };
        let it = if reset {
            if related.is_empty() {
                continue;
            }
            let mut it = Item::file(path.clone(), data_size, Action::TrashMany(related.clone()), false);
            it.label = info.name.clone();
            it.detail = format!("{} of settings and data in {} places · {}", fsutil::human_bytes(data_size), related.len(), opened);
            it.warn = Some("Signs you out and clears its settings".into());
            it
        } else {
            let mut all = vec![path.clone()];
            all.extend(related.iter().cloned());
            let mut it = Item::file(path.clone(), app_size + data_size, Action::TrashMany(all), false);
            it.label = info.name.clone();
            it.detail = format!(
                "{} app + {} support files · version {} · {}",
                fsutil::human_bytes(app_size),
                fsutil::human_bytes(data_size),
                info.version.clone().unwrap_or_else(|| "?".into()),
                opened
            );
            it
        };
        let mut it = it;
        it.age_days = days.unwrap_or(9999.0);
        if !reset && days.map(|d| d >= UNUSED_DAYS).unwrap_or(false) {
            unused.items.push(it);
        } else if info.from_store {
            store.items.push(it);
        } else {
            other.items.push(it);
        }
    }
    for mut g in [unused, store, other] {
        g.items.sort_by(|a, b| b.size.cmp(&a.size));
        if !g.items.is_empty() {
            out.groups.push(g);
        }
    }
    out.examined = apps.len() as u64;
    out.message = Some(if reset {
        "Resetting removes an app's settings and data so it starts fresh. The app itself stays.".into()
    } else {
        "Removing an app moves it and all its support files to the Trash.".into()
    });
    out
}

/// Bundle identifiers of everything installed, including helpers inside app bundles.
fn installed_ids() -> HashSet<String> {
    let mut ids = HashSet::new();
    let mut roots = list_apps();
    if let Ok(rd) = fs::read_dir("/System/Applications") {
        roots.extend(rd.flatten().map(|e| e.path()));
    }
    if let Ok(rd) = fs::read_dir("/System/Applications/Utilities") {
        roots.extend(rd.flatten().map(|e| e.path()));
    }
    for app in roots {
        if let (Some(id), _, _) = fsutil::bundle_info(&app) {
            ids.insert(id.to_lowercase());
        }
        for sub in ["Contents/Library/LoginItems", "Contents/Helpers", "Contents/Frameworks"] {
            if let Ok(rd) = fs::read_dir(app.join(sub)) {
                for e in rd.flatten().take(20) {
                    if e.path().extension().map(|x| x == "app").unwrap_or(false) {
                        if let (Some(id), _, _) = fsutil::bundle_info(&e.path()) {
                            ids.insert(id.to_lowercase());
                        }
                    }
                }
            }
        }
    }
    ids
}

fn vendor(id: &str) -> String {
    id.split('.').take(2).collect::<Vec<_>>().join(".").to_lowercase()
}

fn bundle_id_like(name: &str) -> Option<String> {
    let base = name.trim_end_matches(".plist").trim_end_matches(".savedState").trim_end_matches(".binarycookies");
    let parts: Vec<&str> = base.split('.').collect();
    if parts.len() >= 3 && ["com", "org", "net", "io", "app", "de", "co", "ru", "us", "dev", "me"].contains(&parts[0]) && parts.iter().all(|p| !p.is_empty()) {
        Some(base.to_string())
    } else {
        None
    }
}

pub fn scan_leftovers(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    set(job, 0.05, "Listing installed apps…");
    let ids = installed_ids();
    let vendors: HashSet<String> = ids.iter().map(|i| vendor(i)).collect();
    let lib = hp("Library");
    let mut groups: Vec<(String, Group)> = vec![];
    let dirs = ["Application Support", "Caches", "Preferences", "Containers", "Saved Application State", "HTTPStorages", "WebKit", "Logs", "Application Scripts", "Cookies"];
    for (i, d) in dirs.iter().enumerate() {
        if cancelled(job) {
            break;
        }
        set(job, 0.1 + 0.85 * i as f32 / dirs.len() as f32, &format!("Looking in ~/Library/{d}…"));
        let Ok(rd) = fs::read_dir(lib.join(d)) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(id) = bundle_id_like(&name) else { continue };
            let lower = id.to_lowercase();
            if lower.starts_with("com.apple.") || lower.contains("neatcraft") {
                continue;
            }
            // belongs to something installed (same id, a sub-id, or the same vendor)
            if ids.contains(&lower) || ids.iter().any(|x| lower.starts_with(&format!("{x}."))) || vendors.contains(&vendor(&lower)) {
                continue;
            }
            let p = e.path();
            let md = match fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let age = md.modified().ok().map(fsutil::age_days).unwrap_or(0.0);
            let size = if md.is_dir() { fsutil::dir_size(&p, 100_000).0 } else { md.len() };
            let mut it = Item::file(p, size, Action::Trash, age >= LEFTOVER_MIN_AGE_DAYS);
            it.age_days = age;
            it.detail = format!("{} · {}", d, display_path(&lib.join(d)));
            let key = vendor(&lower);
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, g)) => g.items.push(it),
                None => {
                    let mut g = Group::new(&id, "No installed app uses these files anymore.");
                    g.items.push(it);
                    groups.push((key, g));
                }
            }
        }
    }
    out.groups = groups.into_iter().map(|(_, g)| g).collect();
    for g in &mut out.groups {
        // name the group after the most specific id found
        if let Some(first) = g.items.first() {
            let n = first.label.trim_end_matches(".plist").trim_end_matches(".savedState").to_string();
            g.name = n;
        }
    }
    out.groups.sort_by(|a, b| b.size().cmp(&a.size()));
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- Updater

pub fn version_newer(new: &str, old: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> { s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect() };
    let (a, b) = (nums(new), nums(old));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).user_agent("NeatCraft/1.0").build()
}

fn attr<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    // attribute form: name="value"
    if let Some(i) = block.find(&format!("{name}=\"")) {
        let rest = &block[i + name.len() + 2..];
        return rest.split('"').next();
    }
    // element form: <name>value</name>
    let open = format!("<{name}>");
    let i = block.find(&open)?;
    let rest = &block[i + open.len()..];
    rest.split('<').next().map(|s| s.trim())
}

/// Latest (version, download URL) in a Sparkle appcast, skipping beta channels.
pub fn appcast_latest(xml: &str) -> Option<(String, String)> {
    let mut best: Option<(String, String)> = None;
    for block in xml.split("<item").skip(1) {
        let block = block.split("</item>").next().unwrap_or(block);
        if block.contains("<sparkle:channel>") {
            continue;
        }
        let ver = attr(block, "sparkle:shortVersionString").or_else(|| attr(block, "sparkle:version"));
        let url = block.find("<enclosure").and_then(|i| attr(&block[i..], "url"));
        if let (Some(v), Some(u)) = (ver, url) {
            if best.as_ref().map(|(bv, _)| version_newer(v, bv)).unwrap_or(true) {
                best = Some((v.to_string(), u.replace("&amp;", "&")));
            }
        }
    }
    best
}

fn sparkle_update_script(app: &Path, id: &str, url: &str) -> String {
    let old = fsutil::sh_quote(&app.display().to_string());
    let name = app.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let trashed = fsutil::sh_quote(&hp(".Trash").join(format!("{name} (old version {}).app", fsutil::now_secs())).display().to_string());
    let url = fsutil::sh_quote(url);
    format!(
        r#"set -e
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
curl -fsSL --proto '=https' --proto-redir '=https' -o "$T/pkg" {url}
case {url} in
  *.dmg*) M="$T/mnt"; mkdir "$M"; hdiutil attach -nobrowse -quiet -mountpoint "$M" "$T/pkg"; SRC=$(find "$M" -maxdepth 1 -name '*.app' | head -1); cp -R "$SRC" "$T/"; hdiutil detach -quiet "$M" ;;
  *) mkdir "$T/x"; ditto -x -k "$T/pkg" "$T/x" || tar -xf "$T/pkg" -C "$T/x"; SRC=$(find "$T/x" -maxdepth 2 -name '*.app' | head -1); mv "$SRC" "$T/" ;;
esac
NEW=$(find "$T" -maxdepth 1 -name '*.app' | head -1)
codesign --verify --deep --strict "$NEW"
team() {{ codesign -dv "$1" 2>&1 | sed -n 's/^TeamIdentifier=\([A-Z0-9]\{{10\}}\)$/\1/p'; }}
A=$(team {old}); B=$(team "$NEW")
if [ -z "$A" ] || [ "$A" != "$B" ]; then echo "The update isn't signed by the same developer, so it was not installed." >&2; exit 1; fi
if [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$NEW/Contents/Info.plist")" != '{id}' ]; then echo "The update is for a different app, so it was not installed." >&2; exit 1; fi
osascript -e 'if application id "{id}" is running then tell application id "{id}" to quit' || true
sleep 1
mv {old} {trashed}
mv "$NEW" {old} || {{ rm -rf {old}; mv {trashed} {old}; exit 1; }}"#
    )
}

pub fn scan_updates(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut g = Group::new("Updates Available", "Updates are downloaded from each app's own source and checked before installing.");
    let apps: Vec<AppInfo> = list_apps().iter().map(|p| app_info(p)).collect();
    let n = apps.len().max(1);
    let ag = agent();

    // Apps with a built-in update feed
    let mut handled: HashSet<PathBuf> = HashSet::new();
    for (i, a) in apps.iter().enumerate() {
        if cancelled(job) {
            break;
        }
        if a.from_store {
            continue;
        }
        let plist = a.path.join("Contents/Info.plist");
        let Some(feed) = fsutil::run("/usr/libexec/PlistBuddy", &["-c", "Print :SUFeedURL", plist.to_str().unwrap_or("")]) else { continue };
        let feed = feed.trim().to_string();
        if !feed.starts_with("https://") {
            continue;
        }
        set(job, 0.05 + 0.5 * i as f32 / n as f32, &format!("Checking {}", a.name));
        let Ok(resp) = ag.get(&feed).call() else { continue };
        let Ok(xml) = resp.into_string() else { continue };
        if let (Some((ver, url)), Some(cur)) = (appcast_latest(&xml), a.version.as_deref()) {
            if version_newer(&ver, cur) && url.starts_with("https://") && !url.contains(char::is_whitespace) {
                let action = if url.to_lowercase().contains(".pkg") {
                    Action::Shell(format!("open {}", fsutil::sh_quote(&url)))
                } else {
                    // without a name of its own there's nothing to compare the download with
                    let Some(id) = a.id.as_deref() else { continue };
                    Action::Shell(sparkle_update_script(&a.path, id, &url))
                };
                let mut it = Item::file(a.path.clone(), 0, action, true);
                it.label = a.name.clone();
                it.detail = format!("{cur} → {ver} · from the developer's update feed");
                g.items.push(it);
                handled.insert(a.path.clone());
            }
        }
    }

    // Homebrew casks
    set(job, 0.6, "Checking Homebrew apps…");
    let brew = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().find(|b| Path::new(b).exists());
    if let Some(brew) = brew {
        if let Some(js) = fsutil::run(brew, &["outdated", "--cask", "--greedy", "--json=v2"]) {
            let v: serde_json::Value = serde_json::from_str(&js).unwrap_or_default();
            if let Some(casks) = v["casks"].as_array() {
                for c in casks {
                    let name = c["name"].as_str().unwrap_or("").to_string();
                    let cur = c["installed_versions"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()).unwrap_or("?").to_string();
                    let new = c["current_version"].as_str().unwrap_or("?").to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let mut it = Item::task(&name, &format!("{cur} → {new} · via Homebrew"), Action::Shell(format!("{brew} upgrade --cask -- {}", fsutil::sh_quote(&name))), true, "");
                    it.kind = "Applications".into();
                    g.items.push(it);
                }
            }
        }
    }

    // App Store apps: public lookup by bundle id
    set(job, 0.75, "Checking App Store apps…");
    let store: Vec<&AppInfo> = apps.iter().filter(|a| a.from_store && a.id.is_some()).collect();
    for chunk in store.chunks(40) {
        if cancelled(job) {
            break;
        }
        let ids: Vec<&str> = chunk.iter().filter_map(|a| a.id.as_deref()).collect();
        let url = format!("https://itunes.apple.com/lookup?bundleId={}&entity=macSoftware", ids.join(","));
        let Ok(resp) = ag.get(&url).call() else { continue };
        let Ok(text) = resp.into_string() else { continue };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        for r in v["results"].as_array().cloned().unwrap_or_default() {
            let bid = r["bundleId"].as_str().unwrap_or("");
            let ver = r["version"].as_str().unwrap_or("");
            let track = r["trackId"].as_u64().unwrap_or(0);
            if let Some(a) = chunk.iter().find(|a| a.id.as_deref() == Some(bid)) {
                if let Some(cur) = a.version.as_deref() {
                    if version_newer(ver, cur) && !handled.contains(&a.path) {
                        let mut it = Item::file(a.path.clone(), 0, Action::Shell(format!("open 'macappstore://apps.apple.com/app/id{track}'")), true);
                        it.label = a.name.clone();
                        it.detail = format!("{cur} → {ver} · opens the App Store to update");
                        g.items.push(it);
                    }
                }
            }
        }
    }
    set(job, 0.95, "Finishing…");
    if g.items.is_empty() {
        out.message = Some(format!("All {} apps checked are up to date.", apps.len()));
    } else {
        g.open = true;
        out.groups.push(g);
    }
    out.examined = apps.len() as u64;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(version_newer("1.10", "1.9"));
        assert!(!version_newer("2.0", "2.0.0"));
        assert!(version_newer("2.0.1", "2.0"));
    }
    #[test]
    fn appcast() {
        let x = r#"<rss><channel><item><enclosure url="https://e.x/a-1.2.zip" sparkle:shortVersionString="1.2"/></item>
        <item><enclosure url="https://e.x/a-1.3.zip" sparkle:shortVersionString="1.3"/></item>
        <item><sparkle:channel>beta</sparkle:channel><enclosure url="https://e.x/b.zip" sparkle:shortVersionString="2.0"/></item></channel></rss>"#;
        assert_eq!(appcast_latest(x).unwrap().0, "1.3");
    }
}
