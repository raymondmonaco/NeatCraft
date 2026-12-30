//! File-system helpers: sizes, walking, safe removal.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

/// Prepares a helper program. On Windows this also stops a console window from flashing up.
pub fn command(bin: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub fn home() -> PathBuf {
    // Unix-style shells on Windows set HOME to a path other programs can't use.
    let (first, second) = if cfg!(target_os = "windows") { ("USERPROFILE", "HOME") } else { ("HOME", "USERPROFILE") };
    std::env::var_os(first)
        .or_else(|| std::env::var_os(second))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn hp(rel: &str) -> PathBuf {
    // joined piece by piece so Windows paths don't mix separators
    rel.split('/').fold(home(), |p, part| p.join(part))
}

/// Whether the current user owns a file. Shared temporary folders hold other people's files too.
pub fn is_mine(md: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(home()).map(|h| h.uid() == md.uid()).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = md;
        true
    }
}

/// True when a program can be found on the PATH.
pub fn has_program(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&paths).any(|d| d.join(name).is_file() || (cfg!(target_os = "windows") && d.join(format!("{name}.exe")).is_file()))
}

/// Sizes as the system's own file manager shows them: File Explorer counts in 1024s, Finder and
/// the Linux file managers in 1000s.
pub fn human_bytes(b: u64) -> String {
    bytes_text(b, if crate::platform::os() == crate::platform::Os::Windows { 1024.0 } else { 1000.0 })
}

#[allow(non_snake_case)]
fn bytes_text(b: u64, K: f64) -> String {
    let b = b as f64;
    if b < K {
        format!("{} bytes", b as u64)
    } else if b < K * K {
        format!("{:.0} KB", b / K)
    } else if b < K * K * K {
        format!("{:.1} MB", b / K / K)
    } else if b < K * K * K * K {
        format!("{:.2} GB", b / K / K / K)
    } else {
        format!("{:.2} TB", b / K / K / K / K)
    }
}

pub fn human_rate(bps: f64) -> String {
    if bps < 1000.0 {
        format!("{:.0} B/s", bps)
    } else if bps < 1_000_000.0 {
        format!("{:.1} KB/s", bps / 1000.0)
    } else if bps < 1_000_000_000.0 {
        format!("{:.1} MB/s", bps / 1_000_000.0)
    } else {
        format!("{:.2} GB/s", bps / 1_000_000_000.0)
    }
}

pub fn human_duration(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

pub fn age_days(t: SystemTime) -> f64 {
    SystemTime::now().duration_since(t).unwrap_or(Duration::ZERO).as_secs_f64() / 86400.0
}

/// Last time the file was opened (access time), falling back to modification time.
pub fn last_used(md: &fs::Metadata) -> Option<SystemTime> {
    let a = md.accessed().ok();
    let m = md.modified().ok();
    match (a, m) {
        (Some(a), Some(m)) => Some(a.max(m)),
        (a, m) => a.or(m),
    }
}

/// Recursive size of a path (does not follow symlinks). Bounded by `max_entries`.
pub fn dir_size(path: &Path, max_entries: usize) -> (u64, usize) {
    let mut total = 0u64;
    let mut count = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        let md = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            if let Ok(rd) = fs::read_dir(&p) {
                for e in rd.flatten() {
                    stack.push(e.path());
                }
            }
        } else {
            total += md.len();
            count += 1;
            if count >= max_entries {
                break;
            }
        }
    }
    (total, count)
}

/// Walk files under `root` calling `f(path, metadata)`. Skips symlinks and hidden folders
/// when `skip_hidden`. Stops after `max_files`. `cancel` is polled between entries.
pub fn walk_files(
    root: &Path,
    skip_hidden: bool,
    max_files: usize,
    cancel: &dyn Fn() -> bool,
    f: &mut dyn FnMut(&Path, &fs::Metadata),
) {
    let mut stack = vec![root.to_path_buf()];
    let mut n = 0usize;
    while let Some(dir) = stack.pop() {
        if cancel() {
            return;
        }
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name();
            let name = name.to_string_lossy();
            if skip_hidden && name.starts_with('.') {
                continue;
            }
            let md = match fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if md.file_type().is_symlink() {
                continue;
            }
            if md.is_dir() {
                // packages (.app, .photoslibrary...) are treated as single items by callers
                if name.ends_with(".app") || name.ends_with(".photoslibrary") || name.ends_with(".musiclibrary") {
                    f(&p, &md);
                    continue;
                }
                // Apps keep their own files here. Removing a "duplicate" from it breaks the app.
                if (name == "Library" || name == "AppData") && dir == home() {
                    continue;
                }
                stack.push(p);
            } else {
                f(&p, &md);
                n += 1;
                if n >= max_files {
                    return;
                }
            }
        }
    }
}

/// Move a file or folder to the user's Trash / Recycle Bin (recoverable). Returns bytes moved.
pub fn move_to_trash(path: &Path) -> Result<u64, String> {
    let size = if path.is_dir() { dir_size(path, 2_000_000).0 } else { fs::symlink_metadata(path).map(|m| m.len()).unwrap_or(0) };
    #[cfg(target_os = "windows")]
    {
        let what = if path.is_dir() { "DeleteDirectory" } else { "DeleteFile" };
        powershell(&format!(
            "$ErrorActionPreference='Stop'; Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::{what}({}, 'OnlyErrorDialogs', 'SendToRecycleBin')",
            ps_quote(&path.display().to_string())
        ))
        .map(|_| size)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        match trash_with_record(path, &trash_home()) {
            Some(r) => r.map(|_| size),
            // on another drive: let the desktop use that drive's own Trash
            None => run_any("gio", &["trash", &path.display().to_string()]).map(|_| size),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let trash = hp(".Trash");
        let _ = fs::create_dir_all(&trash);
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "item".into());
        let mut dest = trash.join(&name);
        let mut i = 1;
        while dest.exists() {
            dest = trash.join(format!("{name} {i}"));
            i += 1;
        }
        match fs::rename(path, &dest) {
            Ok(_) => Ok(size),
            Err(_) => {
                let script = format!(
                    "tell application \"Finder\" to delete POSIX file \"{}\"",
                    applescript_escape(&path.display().to_string())
                );
                run_any("osascript", &["-e", &script]).map(|_| size)
            }
        }
    }
}

/// Permanently delete (used for regenerable junk such as caches and logs).
pub fn delete_path(path: &Path) -> Result<u64, String> {
    let md = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if md.is_dir() {
        let size = dir_size(path, 2_000_000).0;
        if cfg!(target_os = "windows") {
            // Windows locks files that are open, so remove what it lets go of
            return match remove_unlocked(path) {
                (0, Some(e)) => Err(e),
                (n, _) => Ok(n),
            };
        }
        fs::remove_dir_all(path).map_err(|e| e.to_string())?;
        Ok(size)
    } else {
        let size = md.len();
        fs::remove_file(path).map_err(|e| e.to_string())?;
        Ok(size)
    }
}

/// Deletes a folder's files one by one, skipping any that are in use. Returns the bytes removed
/// and the first error.
fn remove_unlocked(dir: &Path) -> (u64, Option<String>) {
    let (mut bytes, mut err) = (0, None);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(md) = fs::symlink_metadata(&p) else { continue };
        if md.is_dir() {
            let (b, x) = remove_unlocked(&p);
            bytes += b;
            err = err.or(x);
        } else {
            match fs::remove_file(&p) {
                Ok(_) => bytes += md.len(),
                Err(x) => err = err.or(Some(x.to_string())),
            }
        }
    }
    let _ = fs::remove_dir(dir);
    (bytes, err)
}

/// The Linux Trash folder, which holds `files` and `info`.
pub fn trash_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| hp(".local/share")).join("Trash")
}

/// Moves a file into a freedesktop.org Trash folder with the record file managers need to offer
/// "Restore". `None` when the file is on another drive.
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn trash_with_record(path: &Path, trash: &Path) -> Option<Result<(), String>> {
    use std::io::Write;
    let (files, info) = (trash.join("files"), trash.join("info"));
    if let Err(e) = fs::create_dir_all(&files).and_then(|_| fs::create_dir_all(&info)) {
        return Some(Err(e.to_string()));
    }
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "item".into());
    let mut escaped = String::new();
    for b in full.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) {
            escaped.push(*b as char);
        } else {
            escaped.push_str(&format!("%{b:02X}"));
        }
    }
    for i in 1..10_000 {
        let n = if i == 1 { name.clone() } else { format!("{name} {i}") };
        let (dest, record) = (files.join(&n), info.join(format!("{n}.trashinfo")));
        if fs::symlink_metadata(&dest).is_ok() {
            continue;
        }
        // creating the record first reserves the name
        let Ok(mut f) = fs::OpenOptions::new().write(true).create_new(true).open(&record) else { continue };
        let when = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
        if let Err(e) = write!(f, "[Trash Info]\nPath={escaped}\nDeletionDate={when}\n") {
            let _ = fs::remove_file(&record);
            return Some(Err(e.to_string()));
        }
        return match fs::rename(path, &dest) {
            Ok(_) => Some(Ok(())),
            Err(e) => {
                let _ = fs::remove_file(&record);
                if e.kind() == std::io::ErrorKind::CrossesDevices { None } else { Some(Err(e.to_string())) }
            }
        };
    }
    Some(Err("The Trash has too many files with this name.".into()))
}

pub fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = command(cmd).args(args).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

pub fn run_any(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = command(cmd).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if e.is_empty() { format!("{cmd} exited with {}", out.status) } else { e })
    }
}

/// Text as a quoted PowerShell string. PowerShell also ends a string at a curly quote, so those
/// need doubling too: a file named `a’; command; ’` would otherwise run the command.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn ps_quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// Text as a quoted `sh` word.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Text for the inside of an AppleScript string.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn applescript_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Runs a helper program and hands it `input` privately. Anyone on the computer can read a
/// program's arguments, so passwords and keys go this way instead.
pub fn run_with_input(cmd: &str, args: &[&str], input: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut ch = command(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{cmd}: {e}"))?;
    if let Some(mut stdin) = ch.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = ch.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if e.is_empty() { format!("{cmd} exited with {}", out.status) } else { e })
    }
}

/// Writes a file only this user can open, for exports that hold passwords or keys.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
    }
    f.write_all(data)?;
    f.sync_all()
}

/// Replaces a file in one step, so a crash or full disk can't leave half of it behind.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    write_private(&tmp, data)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// A path in `dir` that nothing uses yet: "name.txt", then "name 2.txt" and so on. Only the last
/// part of `name` counts, so a stored name can't point outside `dir`.
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let name = if name.is_empty() || name == "." || name == ".." { "file" } else { name };
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..).map(|i| dir.join(if i == 1 { name.to_string() } else { format!("{stem} {i}{ext}") })).find(|p| fs::symlink_metadata(p).is_err()).unwrap_or_else(|| dir.join(name))
}

/// PowerShell takes scripts as base64 of UTF-16, which avoids every quoting problem.
fn encode_powershell(script: &str) -> String {
    use base64::Engine;
    let full = format!("$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; {script}");
    let bytes: Vec<u8> = full.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn powershell(script: &str) -> Result<String, String> {
    run_any("powershell", &["-NoProfile", "-NonInteractive", "-EncodedCommand", &encode_powershell(script)])
}

/// Like `powershell`, with `input` waiting for the script to read from the console.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn powershell_with_input(script: &str, input: &str) -> Result<String, String> {
    run_with_input("powershell", &["-NoProfile", "-NonInteractive", "-EncodedCommand", &encode_powershell(script)], input)
}

/// Runs one of NeatCraft's own scripts: PowerShell on Windows, sh elsewhere.
pub fn run_shell(script: &str) -> Result<String, String> {
    if cfg!(target_os = "windows") {
        powershell(script)
    } else {
        run_any("/bin/sh", &["-c", script])
    }
}

/// Joins scripts so they run one after another under a single administrator prompt.
pub fn join_scripts(scripts: &[&str]) -> String {
    let (open, close) = if cfg!(target_os = "windows") { ("& { ", " }") } else { ("(", ")") };
    scripts.iter().map(|s| format!("{open}{s}{close}")).collect::<Vec<_>>().join("; ")
}

/// Run a shell command with an administrator password prompt.
pub fn run_admin(shell: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            shell.replace('\\', "\\\\").replace('"', "\\\"")
        );
        run_any("osascript", &["-e", &script])
    }
    #[cfg(target_os = "windows")]
    {
        powershell(&format!(
            "$p = Start-Process powershell -ArgumentList '-NoProfile -NonInteractive -EncodedCommand {}' -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode",
            encode_powershell(shell)
        ))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        run_any("pkexec", &["sh", "-c", shell])
    }
}

pub fn osascript(script: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        run_any("osascript", &["-e", script])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = script;
        Err("Not available on this system.".into())
    }
}

pub fn open_path(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = command("open").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let _ = command("explorer").arg(p).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = command("xdg-open").arg(p).spawn();
}

pub fn reveal(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = command("open").arg("-R").arg(p).spawn();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants only the path in quotes, not the whole argument
        let _ = command("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = command("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
}

/// The web address to open, or nothing. Addresses come from saved logins and outside feeds, and
/// other schemes can start programs or open files.
fn web_address(u: &str) -> Option<String> {
    let u = u.trim();
    if u.is_empty() || u.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let low = u.to_ascii_lowercase();
    if low.starts_with("https://") || low.starts_with("http://") {
        return Some(u.to_string());
    }
    // "example.com/login" and "localhost:8080" are fine; "file:…", "ms-settings:…" are not
    let host = u.split(['/', '?', '#']).next().unwrap_or("");
    let (name, port) = host.split_once(':').unwrap_or((host, "0"));
    let ok = !name.is_empty() && !name.starts_with('-') && name.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-') && port.parse::<u16>().is_ok();
    ok.then(|| format!("https://{u}"))
}

pub fn open_url(u: &str) {
    let Some(u) = web_address(u) else { return };
    #[cfg(target_os = "macos")]
    let _ = command("open").arg(&u).spawn();
    #[cfg(target_os = "windows")]
    // Not through cmd: it would run whatever follows an "&" in the address.
    let _ = command("rundll32").args(["url.dll,FileProtocolHandler", &u]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = command("xdg-open").arg(&u).spawn();
}

pub fn file_kind(p: &Path) -> &'static str {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "tiff" | "tif" | "bmp" | "webp" | "raw" | "cr2" | "nef" | "arw" | "dng" | "svg" => "Pictures",
        "mov" | "mp4" | "m4v" | "avi" | "mkv" | "wmv" | "webm" => "Videos",
        "mp3" | "m4a" | "wav" | "aiff" | "flac" | "aac" | "ogg" => "Audio",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "dmg" | "iso" | "pkg" | "deb" | "rpm" | "msi" | "cab" => "Archives",
        "pdf" | "doc" | "docx" | "pages" | "txt" | "rtf" | "md" | "xls" | "xlsx" | "numbers" | "ppt" | "pptx" | "key" | "csv" | "epub" => "Documents",
        "app" | "exe" | "appimage" => "Applications",
        _ => {
            if p.extension().is_none() && p.to_string_lossy().ends_with(".app") {
                "Applications"
            } else {
                "Other"
            }
        }
    }
}

pub fn display_path(p: &Path) -> String {
    if cfg!(target_os = "windows") {
        return p.display().to_string();
    }
    let h = home();
    if let Ok(rest) = p.strip_prefix(&h) {
        format!("~/{}", rest.display())
    } else {
        p.display().to_string()
    }
}

/// Reads CFBundleIdentifier / CFBundleShortVersionString from an app bundle.
pub fn bundle_info(app: &Path) -> (Option<String>, Option<String>, Option<String>) {
    let plist = app.join("Contents/Info.plist");
    let get = |key: &str| -> Option<String> {
        run("/usr/libexec/PlistBuddy", &["-c", &format!("Print :{key}"), plist.to_str()?])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    // An app writes this file itself, and the id ends up in paths and scripts
    let id = get("CFBundleIdentifier").filter(|s| valid_bundle_id(s));
    (id, get("CFBundleShortVersionString"), get("CFBundleName"))
}

pub fn valid_bundle_id(s: &str) -> bool {
    !s.starts_with(['.', '-']) && !s.contains("..") && s.contains('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// A shell line that moves a file into this person's Trash, also when an administrator runs it.
/// It stops with an error rather than deleting the file some other way.
pub fn sh_to_trash(p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let to = hp(".Trash").join(format!("{name} {}", now_secs()));
    format!("mv {} {}", sh_quote(&p.display().to_string()), sh_quote(&to.display().to_string()))
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_each_file_manager() {
        assert_eq!(bytes_text(1_500_000, 1000.0), "1.5 MB");
        assert_eq!(bytes_text(1_572_864, 1024.0), "1.5 MB");
        assert_eq!(bytes_text(1000, 1024.0), "1000 bytes");
    }

    #[test]
    fn trashed_files_can_be_restored() {
        let dir = std::env::temp_dir().join(format!("neatcraft-trash-{}", std::process::id()));
        let trash = dir.join("Trash");
        for _ in 0..2 {
            fs::create_dir_all(&dir).unwrap();
            let f = dir.join("my notes é.txt");
            fs::write(&f, "hi").unwrap();
            trash_with_record(&f, &trash).unwrap().unwrap();
            assert!(!f.exists());
        }
        assert!(trash.join("files/my notes é.txt").exists() && trash.join("files/my notes é.txt 2").exists());
        let record = fs::read_to_string(trash.join("info/my notes é.txt.trashinfo")).unwrap();
        // Only Linux writes these, so the path is only a real one where paths start with a slash
        let (root, sep) = if cfg!(unix) { ("/", "/") } else { ("", "%5C") };
        assert!(record.starts_with(&format!("[Trash Info]\nPath={root}")) && record.contains(&format!("{sep}my%20notes%20%C3%A9.txt\nDeletionDate=")), "{record}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn powershell_text_cannot_end_its_own_quotes() {
        for quote in ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
            let q = ps_quote(&format!("a{quote}; calc; {quote}"));
            assert_eq!(q.matches(quote).count(), if quote == '\'' { 6 } else { 4 }, "{q}");
        }
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(applescript_escape("a\\\" b"), "a\\\\\\\" b");
    }

    #[test]
    fn bundle_ids_cannot_point_elsewhere() {
        assert!(valid_bundle_id("com.apple.Safari") && valid_bundle_id("org.x-y.app_2"));
        for bad in ["", "..", "../../Documents", "com.x/..", "a\" & quit & \"", "com.x'", "com..x", ".com"] {
            assert!(!valid_bundle_id(bad), "{bad}");
        }
    }

    #[test]
    fn only_web_addresses_open() {
        assert_eq!(web_address("github.com/login").as_deref(), Some("https://github.com/login"));
        assert_eq!(web_address("localhost:8080").as_deref(), Some("https://localhost:8080"));
        assert_eq!(web_address(" HTTPS://a.com/?x=1&y=2").as_deref(), Some("HTTPS://a.com/?x=1&y=2"));
        for bad in ["", "file:///etc/passwd", "javascript:alert(1)", "ms-settings:", "--help", "C:\\Windows\\calc.exe", "smb://host/x", "https://a.com\nx"] {
            assert_eq!(web_address(bad), None, "{bad}");
        }
    }

    #[test]
    fn exports_stay_in_their_folder_and_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("neatcraft-free-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_path(&dir, "../../a.txt"), dir.join("a.txt"));
        assert_eq!(free_path(&dir, "..\\b.txt"), dir.join("b.txt"));
        write_atomic(&dir.join("a.txt"), b"1").unwrap();
        assert_eq!(free_path(&dir, "a.txt"), dir.join("a 2.txt"));
        assert_eq!(free_path(&dir, ".."), dir.join("file"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(dir.join("a.txt")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn locked_file_removal_counts_bytes() {
        let dir = std::env::temp_dir().join(format!("neatcraft-rm-{}", std::process::id()));
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/x"), [0u8; 10]).unwrap();
        fs::write(dir.join("y"), [0u8; 5]).unwrap();
        assert_eq!(remove_unlocked(&dir), (15, None));
        assert!(!dir.exists());
    }
}
