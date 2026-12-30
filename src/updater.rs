//! NeatCraft's own updates: finds the newest GitHub release, downloads the right installer for this
//! computer, checks its SHA-256 and swaps it in. Nothing is downloaded until the user agrees.
//! (The tool that updates *other* apps is in `apps.rs`.)

use crate::apps::version_newer;
use crate::fsutil::{run, run_any};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often a running copy looks again, and how soon it retries when a check fails.
pub const CHECK_SECS: i64 = 24 * 3600;
pub const RETRY_SECS: i64 = 3600;

const FEED: &str = "https://api.github.com/repos/raymondmonaco/neatcraft/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/raymondmonaco/neatcraft/releases/latest";
const MAX_DOWNLOAD: u64 = 500 * 1024 * 1024;

/// How this copy was installed, which decides the download and how it is put in place.
#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    MacApp(PathBuf),
    WindowsSetup(PathBuf),
    WindowsPortable(PathBuf),
    LinuxDeb(PathBuf),
    LinuxAppImage(PathBuf),
    LinuxBinary(PathBuf),
    /// A copy we can't replace, such as one started with `cargo run`.
    Manual,
}

impl Install {
    pub fn detect() -> Install {
        let Ok(exe) = std::env::current_exe() else { return Install::Manual };
        if exe.components().any(|c| c.as_os_str() == "target") {
            return Install::Manual;
        }
        match std::env::consts::OS {
            "macos" => mac_bundle(&exe).map(Install::MacApp).unwrap_or(Install::Manual),
            "windows" => {
                if exe.with_file_name("Uninstall.exe").exists() {
                    Install::WindowsSetup(exe)
                } else {
                    Install::WindowsPortable(exe)
                }
            }
            "linux" => {
                if let Some(p) = std::env::var_os("APPIMAGE") {
                    Install::LinuxAppImage(p.into())
                } else if exe.starts_with("/usr") && run("dpkg", &["-S", &exe.to_string_lossy()]).is_some() {
                    Install::LinuxDeb(exe)
                } else {
                    Install::LinuxBinary(exe)
                }
            }
            _ => Install::Manual,
        }
    }

    /// The exact name of the release file for this copy, as the scripts in `packaging/` write it.
    pub fn asset_name(&self, version: &str, arch: &str) -> Option<String> {
        let arm = arch == "aarch64";
        Some(match self {
            Install::MacApp(_) => format!("NeatCraft-{version}-macOS-{}.dmg", if arm { "arm64" } else { "x86_64" }),
            Install::WindowsSetup(_) if !arm => format!("NeatCraft-{version}-Windows-x64-Setup.exe"),
            Install::WindowsPortable(_) if !arm => format!("NeatCraft-{version}-Windows-x64-Portable.zip"),
            Install::LinuxDeb(_) => format!("neatcraft_{version}_{}.deb", if arm { "arm64" } else { "amd64" }),
            Install::LinuxAppImage(_) => format!("NeatCraft-{version}-Linux-{arch}.AppImage"),
            Install::LinuxBinary(_) => format!("NeatCraft-{version}-Linux-{arch}.tar.gz"),
            _ => return None,
        })
    }

    /// What will happen when the user agrees to install, in this system's own terms.
    pub fn install_note(&self) -> &'static str {
        match self {
            Install::MacApp(_) => "NeatCraft will close, replace the copy in its current folder, and open again.",
            Install::WindowsSetup(_) => "NeatCraft will close. Windows will ask for permission to install the update, then NeatCraft opens again.",
            Install::LinuxDeb(_) => "Your system will ask for your password to install the package, then NeatCraft restarts.",
            _ => "NeatCraft will close, replace this copy with the new one, and open again.",
        }
    }
}

/// `/Applications/NeatCraft.app/Contents/MacOS/neatcraft` -> `/Applications/NeatCraft.app`
fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    let app = exe.parent()?.parent()?.parent()?;
    // macOS runs quarantined apps from a read-only copy; that one can't be replaced
    let ok = app.extension().is_some_and(|e| e == "app") && !app.components().any(|c| c.as_os_str() == "AppTranslocation");
    ok.then(|| app.to_path_buf())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// None when the release has no file for this computer; the user is sent to the page instead.
    pub asset: Option<Asset>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    CheckFailed(String),
    Available,
    Downloading { done: u64, total: u64 },
    /// Downloaded and verified, waiting for the user to agree to the restart
    Ready(PathBuf),
    Installing(PathBuf),
    Installed(Relaunch),
    /// The file is kept when the download worked but installing didn't, so it can be opened by hand
    Failed { msg: String, file: Option<PathBuf> },
}

/// What to start once NeatCraft has saved its data and is closing.
#[derive(Clone, Debug, PartialEq)]
pub enum Relaunch {
    Exe(PathBuf),
    MacApp(PathBuf),
    WindowsSetup { setup: PathBuf, sha256: String, exe: PathBuf },
}

pub struct Shared {
    pub phase: Phase,
    pub release: Option<Release>,
    cancel: bool,
}

pub struct Updater {
    pub install: Install,
    pub shared: Arc<Mutex<Shared>>,
    pub prompt_open: bool,
    /// The running check was asked for by the user, so its result is always shown
    pub manual_check: bool,
    /// A check was started and its result hasn't been shown yet
    pub check_pending: bool,
    pub next_check: i64,
    pub relaunch: Option<Relaunch>,
}

impl Updater {
    pub fn new() -> Self {
        Updater {
            install: Install::detect(),
            shared: Arc::new(Mutex::new(Shared { phase: Phase::Idle, release: None, cancel: false })),
            prompt_open: false,
            manual_check: false,
            check_pending: false,
            next_check: 0,
            relaunch: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.shared.lock().map(|s| s.phase.clone()).unwrap_or(Phase::Idle)
    }

    pub fn release(&self) -> Option<Release> {
        self.shared.lock().ok().and_then(|s| s.release.clone())
    }

    fn set(&self, phase: Phase) {
        if let Ok(mut s) = self.shared.lock() {
            s.phase = phase;
            s.cancel = false;
        }
    }

    /// True while a check, download or install is under way, or a download is waiting to be installed.
    pub fn busy(&self) -> bool {
        matches!(self.phase(), Phase::Checking | Phase::Downloading { .. } | Phase::Ready(_) | Phase::Installing(_) | Phase::Installed(_))
    }

    pub fn check(&mut self, manual: bool) {
        if self.busy() {
            return;
        }
        self.manual_check = manual;
        self.check_pending = true;
        self.set(Phase::Checking);
        let (shared, install) = (self.shared.clone(), self.install.clone());
        std::thread::spawn(move || {
            let r = fetch_latest(&feed_url(), &install, std::env::consts::ARCH);
            if let Ok(mut s) = shared.lock() {
                match r {
                    Ok(rel) if version_newer(&rel.version, VERSION) => {
                        s.release = Some(rel);
                        s.phase = Phase::Available;
                    }
                    Ok(_) => {
                        s.release = None;
                        s.phase = Phase::UpToDate;
                    }
                    Err(e) => s.phase = Phase::CheckFailed(e),
                }
            }
        });
    }

    pub fn download(&self) {
        let Some(asset) = self.release().and_then(|r| r.asset) else { return };
        if self.busy() {
            return;
        }
        self.set(Phase::Downloading { done: 0, total: asset.size });
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let r = download_to(&asset, &work_dir(), &mut |done| match shared.lock() {
                Ok(mut s) => {
                    s.phase = Phase::Downloading { done, total: asset.size };
                    !s.cancel
                }
                Err(_) => false,
            });
            if let Ok(mut s) = shared.lock() {
                s.phase = match r {
                    Ok(Some(p)) => Phase::Ready(p),
                    Ok(None) => Phase::Available,
                    Err(msg) => Phase::Failed { msg, file: None },
                };
            }
        });
    }

    pub fn cancel_download(&self) {
        if let Ok(mut s) = self.shared.lock() {
            s.cancel = true;
        }
    }

    pub fn install(&self) {
        let Phase::Ready(file) = self.phase() else { return };
        let Some(rel) = self.release() else { return };
        self.set(Phase::Installing(file.clone()));
        let (shared, install) = (self.shared.clone(), self.install.clone());
        std::thread::spawn(move || {
            let r = apply(&install, &file, &rel.version, &work_dir());
            if let Ok(mut s) = shared.lock() {
                s.phase = match r {
                    Ok(next) => Phase::Installed(next),
                    Err(msg) => Phase::Failed { msg, file: Some(file) },
                };
            }
        });
    }
}

// ---------------------------------------------------------------- finding the release

/// Debug builds can point at a test feed; released builds only ever ask GitHub.
fn feed_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("NEATCRAFT_UPDATE_FEED") {
        return u;
    }
    FEED.to_string()
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(!cfg!(debug_assertions))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent(&format!("NeatCraft/{VERSION}"))
        .build()
}

fn net_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(403 | 429, _) => "GitHub is limiting requests from this network. Try again later.".into(),
        ureq::Error::Status(code, _) => format!("The update server answered with an error ({code})."),
        ureq::Error::Transport(_) => "Couldn't reach the update server. Check your internet connection.".into(),
    }
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

fn fetch_latest(feed: &str, install: &Install, arch: &str) -> Result<Release, String> {
    let api: ApiRelease = agent()
        .get(feed)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(net_error)?
        .into_json()
        .map_err(|_| "The update server sent an answer NeatCraft couldn't read.".to_string())?;
    let version = clean_version(&api.tag_name).ok_or("The newest release has a version NeatCraft couldn't read.")?;
    let asset = match install.asset_name(&version, arch).and_then(|n| api.assets.iter().find(|a| a.name == n)) {
        Some(a) if version_newer(&version, VERSION) => {
            let sha256 = match a.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
                Some(d) => Some(d.to_lowercase()),
                None => sums_digest(&api.assets, &a.name),
            };
            // without a checksum the file can't be verified, so it isn't offered
            sha256.filter(|_| trusted_url(&a.browser_download_url)).map(|sha256| Asset { name: a.name.clone(), url: a.browser_download_url.clone(), size: a.size, sha256 })
        }
        _ => None,
    };
    Ok(Release { version, page: RELEASES_PAGE.into(), asset })
}

/// "v0.2.0" -> "0.2.0". Digits and dots only, because the version becomes part of file names.
fn clean_version(tag: &str) -> Option<String> {
    let v = tag.trim().trim_start_matches(['v', 'V']);
    let ok = v.split('.').all(|p| !p.is_empty() && p.len() <= 6 && p.chars().all(|c| c.is_ascii_digit()));
    ok.then(|| v.to_string())
}

fn trusted_url(u: &str) -> bool {
    cfg!(debug_assertions) || u.to_lowercase().starts_with("https://github.com/raymondmonaco/neatcraft/releases/download/")
}

fn sums_digest(assets: &[ApiAsset], name: &str) -> Option<String> {
    let sums = assets.iter().find(|a| a.name == "SHA256SUMS.txt" && trusted_url(&a.browser_download_url))?;
    let text = agent().get(&sums.browser_download_url).call().ok()?.into_string().ok()?;
    find_sum(&text, name)
}

fn find_sum(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_lowercase())
    })
}

// ---------------------------------------------------------------- downloading

pub fn work_dir() -> PathBuf {
    crate::state::Persisted::path().with_file_name("updates")
}

/// Clears finished downloads and the previous version left by an earlier update.
pub fn clean_up(install: &Install) {
    let _ = fs::remove_dir_all(work_dir());
    if let Install::WindowsPortable(exe) = install {
        let _ = fs::remove_file(sibling(exe, "old"));
    }
}

/// Downloads and verifies the file. `progress` returns false to stop, which gives `Ok(None)`.
fn download_to(asset: &Asset, dir: &Path, progress: &mut dyn FnMut(u64) -> bool) -> Result<Option<PathBuf>, String> {
    if asset.size > MAX_DOWNLOAD {
        return Err("The update is larger than expected, so it wasn't downloaded.".into());
    }
    let disk = |e: std::io::Error| format!("Couldn't save the update: {e}");
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).map_err(disk)?;
    let part = dir.join("download.part");
    let mut body = agent().get(&asset.url).call().map_err(net_error)?.into_reader().take(asset.size + 1);
    let mut out = fs::File::create(&part).map_err(disk)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = body.read(&mut buf).map_err(|_| "The download was interrupted. Check your internet connection and try again.")?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(disk)?;
        done += n as u64;
        if !progress(done) {
            drop(out);
            let _ = fs::remove_file(&part);
            return Ok(None);
        }
    }
    out.sync_all().map_err(disk)?;
    drop(out);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != asset.size || got != asset.sha256 {
        let _ = fs::remove_file(&part);
        return Err("The download didn't match its published checksum, so it was deleted. Nothing was installed.".into());
    }
    let file = dir.join(&asset.name);
    fs::rename(&part, &file).map_err(disk)?;
    Ok(Some(file))
}

// ---------------------------------------------------------------- installing

/// Installs a .deb as an administrator. The download sits where any program this person runs could
/// swap it while the password prompt is open, so it's copied out of reach and checked again.
const INSTALL_DEB: &str = r#"set -e
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cp -- "$1" "$d/neatcraft.deb"
echo "$2  $d/neatcraft.deb" | sha256sum -c --quiet -
dpkg -i "$d/neatcraft.deb""#;

fn file_sha(p: &Path) -> Result<String, String> {
    let mut f = fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn apply(install: &Install, file: &Path, version: &str, work: &Path) -> Result<Relaunch, String> {
    let s = |p: &Path| p.to_string_lossy().to_string();
    match install {
        Install::MacApp(app) => {
            let mount = work.join("mount");
            fs::create_dir_all(&mount).map_err(|e| e.to_string())?;
            run_any("hdiutil", &["attach", "-nobrowse", "-readonly", "-mountpoint", &s(&mount), &s(file)])?;
            let staged = sibling(app, "new");
            let _ = fs::remove_dir_all(&staged);
            let copied = run_any("ditto", &[&s(&mount.join("NeatCraft.app")), &s(&staged)])
                .and_then(|_| run_any("codesign", &["--verify", "--deep", "--strict", &s(&staged)]))
                .and_then(|_| match crate::fsutil::bundle_info(&staged).1 {
                    Some(v) if v == version => Ok(()),
                    v => Err(format!("The download holds version {}, not {version}.", v.unwrap_or_else(|| "unknown".into()))),
                });
            let _ = run_any("hdiutil", &["detach", "-force", &s(&mount)]);
            let swapped = copied.and_then(|_| swap(&staged, app));
            let _ = fs::remove_dir_all(&staged);
            swapped?;
            let _ = fs::remove_dir_all(sibling(app, "old"));
            Ok(Relaunch::MacApp(app.clone()))
        }
        // Setup can't replace a running .exe, so it starts after NeatCraft closes
        Install::WindowsSetup(exe) => Ok(Relaunch::WindowsSetup { setup: file.to_path_buf(), sha256: file_sha(file)?, exe: exe.clone() }),
        Install::WindowsPortable(exe) => {
            let out = work.join("unpacked");
            let _ = fs::remove_dir_all(&out);
            let mut c = powershell("$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::ExtractToDirectory($env:NC_ZIP, $env:NC_OUT)");
            let r = c.env("NC_ZIP", file).env("NC_OUT", &out).output().map_err(|e| e.to_string())?;
            if !r.status.success() {
                return Err(format!("Couldn't unpack the update: {}", String::from_utf8_lossy(&r.stderr).trim()));
            }
            // Windows lets a running .exe be renamed; the old one is removed at the next start
            replace_file(&out.join("neatcraft.exe"), exe)?;
            Ok(Relaunch::Exe(exe.clone()))
        }
        Install::LinuxDeb(exe) => {
            run_any("pkexec", &["sh", "-c", INSTALL_DEB, "sh", &s(file), &file_sha(file)?])?;
            Ok(Relaunch::Exe(exe.clone()))
        }
        Install::LinuxAppImage(path) => {
            replace_file(file, path)?;
            let _ = fs::remove_file(sibling(path, "old"));
            Ok(Relaunch::Exe(path.clone()))
        }
        Install::LinuxBinary(exe) => {
            let out = work.join("unpacked");
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            run_any("tar", &["-xzf", &s(file), "-C", &s(&out), "--strip-components=1"])?;
            replace_file(&out.join("neatcraft"), exe)?;
            let _ = fs::remove_file(sibling(exe, "old"));
            Ok(Relaunch::Exe(exe.clone()))
        }
        Install::Manual => Err("This copy can't update itself.".into()),
    }
}

/// `/x/NeatCraft.app` -> `/x/.NeatCraft.app.new`, on the same disk so the swap is a plain rename.
fn sibling(p: &Path, tag: &str) -> PathBuf {
    p.with_file_name(format!(".{}.{tag}", p.file_name().unwrap_or_default().to_string_lossy()))
}

fn replace_file(new: &Path, target: &Path) -> Result<(), String> {
    let staged = sibling(target, "new");
    let r = fs::copy(new, &staged).map_err(|e| format!("Couldn't write to {}: {e}", target.parent().unwrap_or(target).display())).and_then(|_| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        swap(&staged, target)
    });
    let _ = fs::remove_file(&staged);
    r
}

/// Puts `staged` at `target`, and puts the old version back if that fails.
fn swap(staged: &Path, target: &Path) -> Result<(), String> {
    let old = sibling(target, "old");
    let _ = if old.is_dir() { fs::remove_dir_all(&old) } else { fs::remove_file(&old) };
    let fail = |e: std::io::Error| format!("Couldn't replace {}: {e}", target.display());
    fs::rename(target, &old).map_err(fail)?;
    fs::rename(staged, target).map_err(|e| {
        let _ = fs::rename(&old, target);
        fail(e)
    })
}

fn powershell(script: &str) -> Command {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    // Started from PowerShell 7, NeatCraft inherits module paths that break Windows PowerShell's own commands
    c.env_remove("PSModulePath");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

impl Relaunch {
    /// Called as NeatCraft closes, after its data is saved.
    pub fn start(&self) -> std::io::Result<()> {
        let pid = std::process::id().to_string();
        match self {
            Relaunch::Exe(exe) => Command::new(exe).spawn(),
            Relaunch::MacApp(app) => Command::new("sh")
                .args(["-c", "while kill -0 \"$0\" 2>/dev/null; do sleep 0.2; done; open \"$1\"", &pid])
                .arg(app)
                .spawn(),
            // If the user says no to the Windows prompt, the current version simply opens again
            Relaunch::WindowsSetup { setup, sha256, exe } => powershell(
                "Wait-Process -Id $env:NC_PID -Timeout 60 -ErrorAction SilentlyContinue; \
                 try { if ((Get-FileHash -LiteralPath $env:NC_SETUP -Algorithm SHA256).Hash -ne $env:NC_SHA) { throw 'changed' }; Start-Process -FilePath $env:NC_SETUP -ArgumentList '/S' -Verb RunAs -Wait } catch {}; \
                 Start-Process -FilePath $env:NC_EXE",
            )
            .env("NC_PID", pid)
            .env("NC_SETUP", setup)
            .env("NC_SHA", sha256)
            .env("NC_EXE", exe)
            .spawn(),
        }
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neatcraft-updater-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Serves each (path, body) until the test ends, and returns the base URL.
    fn serve(routes: impl Fn(&str) -> Vec<(String, Vec<u8>)>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let routes = routes(&base);
        std::thread::spawn(move || {
            for c in l.incoming() {
                let mut c = c.unwrap();
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split(' ').nth(1).unwrap_or("");
                match routes.iter().find(|(p, _)| p == path) {
                    Some((_, b)) => {
                        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                        let _ = c.write_all(b);
                    }
                    None => {
                        let _ = write!(c, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        });
        base
    }

    #[test]
    fn asset_names_match_the_packaging_scripts() {
        let p = PathBuf::from("x");
        let n = |i: Install, arch| i.asset_name("0.1.0", arch);
        assert_eq!(n(Install::MacApp(p.clone()), "aarch64").unwrap(), "NeatCraft-0.1.0-macOS-arm64.dmg");
        assert_eq!(n(Install::WindowsSetup(p.clone()), "x86_64").unwrap(), "NeatCraft-0.1.0-Windows-x64-Setup.exe");
        assert_eq!(n(Install::WindowsPortable(p.clone()), "x86_64").unwrap(), "NeatCraft-0.1.0-Windows-x64-Portable.zip");
        assert_eq!(n(Install::LinuxDeb(p.clone()), "x86_64").unwrap(), "neatcraft_0.1.0_amd64.deb");
        assert_eq!(n(Install::LinuxBinary(p), "x86_64").unwrap(), "NeatCraft-0.1.0-Linux-x86_64.tar.gz");
        assert_eq!(n(Install::Manual, "x86_64"), None);
    }

    #[test]
    fn reads_versions_sums_and_bundles() {
        assert_eq!(clean_version("v0.2.0").as_deref(), Some("0.2.0"));
        assert_eq!(clean_version("v0.2.0-beta"), None);
        assert_eq!(clean_version("../../x"), None);
        assert_eq!(clean_version(""), None);
        let h = "a".repeat(64);
        assert_eq!(find_sum(&format!("{h}  a.deb\n{h} *b.zip\n"), "b.zip"), Some(h));
        assert_eq!(find_sum("nope  a.deb", "a.deb"), None);
        assert_eq!(mac_bundle(Path::new("/Applications/NeatCraft.app/Contents/MacOS/neatcraft")), Some("/Applications/NeatCraft.app".into()));
        assert_eq!(mac_bundle(Path::new("/private/var/AppTranslocation/X/d/NeatCraft.app/Contents/MacOS/neatcraft")), None);
        assert_eq!(mac_bundle(Path::new("/usr/local/bin/neatcraft")), None);
    }

    #[test]
    fn finds_downloads_and_verifies_a_release() {
        let name = "NeatCraft-99.0.0-Linux-x86_64.tar.gz";
        let data = vec![7u8; 200_000];
        let base = serve(|b| {
            let feed = |digest: &str| format!(r#"{{"tag_name":"v99.0.0","assets":[{{"name":"{name}","browser_download_url":"{b}/file","size":200000{digest}}},{{"name":"SHA256SUMS.txt","browser_download_url":"{b}/sums","size":1}}]}}"#).into_bytes();
            vec![
                ("/digest".into(), feed(&format!(r#","digest":"sha256:{}""#, sha(&vec![7u8; 200_000])))),
                ("/nodigest".into(), feed("")),
                ("/old".into(), br#"{"tag_name":"v0.0.1","assets":[]}"#.to_vec()),
                ("/sums".into(), format!("{}  {name}\n", sha(&vec![7u8; 200_000])).into_bytes()),
                ("/file".into(), vec![7u8; 200_000]),
            ]
        });
        let inst = Install::LinuxBinary("/x/neatcraft".into());
        let rel = fetch_latest(&format!("{base}/digest"), &inst, "x86_64").unwrap();
        assert_eq!(rel.version, "99.0.0");
        let asset = rel.asset.clone().unwrap();
        // falls back to SHA256SUMS.txt when the feed has no digest
        assert_eq!(fetch_latest(&format!("{base}/nodigest"), &inst, "x86_64").unwrap(), rel);
        // no file for this kind of computer
        assert_eq!(fetch_latest(&format!("{base}/digest"), &inst, "riscv64").unwrap().asset, None);
        assert!(!version_newer(&fetch_latest(&format!("{base}/old"), &inst, "x86_64").unwrap().version, VERSION));
        assert!(fetch_latest(&format!("{base}/missing"), &inst, "x86_64").is_err());

        let dir = temp("download");
        let mut last = 0;
        let file = download_to(&asset, &dir, &mut |d| {
            last = d;
            true
        })
        .unwrap()
        .unwrap();
        assert_eq!((last, fs::read(&file).unwrap()), (200_000, data));
        // stopped by the user
        assert_eq!(download_to(&asset, &dir, &mut |_| false).unwrap(), None);
        // tampered or cut short: nothing is left behind
        let bad = Asset { sha256: "0".repeat(64), ..asset.clone() };
        assert!(download_to(&bad, &dir, &mut |_| true).unwrap_err().contains("checksum"));
        let short = Asset { size: 100, ..asset };
        assert!(download_to(&short, &dir, &mut |_| true).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_swap_keeps_the_old_version() {
        let d = temp("swap");
        let app = d.join("app");
        fs::write(&app, "old").unwrap();
        assert!(swap(&d.join("missing"), &app).is_err());
        assert_eq!(fs::read_to_string(&app).unwrap(), "old");
        fs::write(d.join("new"), "new").unwrap();
        replace_file(&d.join("new"), &app).unwrap();
        assert_eq!(fs::read_to_string(&app).unwrap(), "new");
        let _ = fs::remove_dir_all(d);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn installs_the_linux_archive() {
        let d = temp("tar");
        let src = d.join("neatcraft-99.0.0-linux-x86_64");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("neatcraft"), "new").unwrap();
        run_any("tar", &["-czf", &d.join("u.tar.gz").to_string_lossy(), "-C", &d.to_string_lossy(), "neatcraft-99.0.0-linux-x86_64"]).unwrap();
        let exe = d.join("neatcraft");
        fs::write(&exe, "old").unwrap();
        let r = apply(&Install::LinuxBinary(exe.clone()), &d.join("u.tar.gz"), "99.0.0", &d.join("work")).unwrap();
        assert_eq!(r, Relaunch::Exe(exe.clone()));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        assert!(!sibling(&exe, "old").exists() && !sibling(&exe, "new").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn installs_the_mac_disk_image() {
        let d = temp("dmg");
        let s = |p: &Path| p.to_string_lossy().to_string();
        let bundle = |dir: PathBuf, v: &str| {
            let app = dir.join("NeatCraft.app");
            fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            fs::copy("/usr/bin/true", app.join("Contents/MacOS/neatcraft")).unwrap();
            fs::write(app.join("Contents/Info.plist"), format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.neatcraft.test</string><key>CFBundleExecutable</key><string>neatcraft</string><key>CFBundleShortVersionString</key><string>{v}</string></dict></plist>")).unwrap();
            run_any("codesign", &["--force", "--deep", "--sign", "-", &s(&app)]).unwrap();
            app
        };
        let app = bundle(d.join("Applications"), "0.1.0");
        bundle(d.join("stage"), "99.0.0");
        let dmg = d.join("u.dmg");
        run_any("hdiutil", &["create", "-volname", "NeatCraftTest", "-srcfolder", &s(&d.join("stage")), "-format", "UDZO", &s(&dmg)]).unwrap();
        let inst = Install::MacApp(app.clone());
        let version = |a: &Path| crate::fsutil::bundle_info(a).1.unwrap();
        // a disk image holding some other version is refused and the current app stays
        assert!(apply(&inst, &dmg, "98.0.0", &d.join("work")).is_err());
        assert_eq!(version(&app), "0.1.0");
        assert_eq!(apply(&inst, &dmg, "99.0.0", &d.join("work")).unwrap(), Relaunch::MacApp(app.clone()));
        assert_eq!(version(&app), "99.0.0");
        assert_eq!(fs::read_dir(d.join("Applications")).unwrap().count(), 1);
        let _ = fs::remove_dir_all(d);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn installs_the_windows_portable_zip_over_a_running_exe() {
        let d = temp("zip");
        fs::create_dir_all(d.join("stage")).unwrap();
        fs::write(d.join("stage/neatcraft.exe"), "new").unwrap();
        let zip = d.join("u.zip");
        let st = powershell("Compress-Archive -Path $env:A -DestinationPath $env:B").env("A", d.join("stage/neatcraft.exe")).env("B", &zip).status().unwrap();
        assert!(st.success());
        let exe = d.join("neatcraft.exe");
        fs::copy(r"C:\Windows\System32\ping.exe", &exe).unwrap();
        let mut running = Command::new(&exe).args(["-n", "30", "127.0.0.1"]).spawn().unwrap();
        let r = apply(&Install::WindowsPortable(exe.clone()), &zip, "99.0.0", &d.join("work"));
        let _ = running.kill();
        let _ = running.wait();
        assert_eq!(r.unwrap(), Relaunch::Exe(exe.clone()));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        let _ = fs::remove_dir_all(d);
    }
}
