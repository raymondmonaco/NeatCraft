//! File-system helpers: sizes, walking, safe removal.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn hp(rel: &str) -> PathBuf {
    home().join(rel)
}

pub fn human_bytes(b: u64) -> String {
    let b = b as f64;
    const K: f64 = 1000.0; // macOS Finder uses decimal units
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
                if name == "Library" && dir == home() {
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
        let escaped = path.display().to_string().replace('\'', "''");
        let ps = if path.is_dir() {
            format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory('{escaped}', 'OnlyErrorDialogs', 'SendToRecycleBin')")
        } else {
            format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{escaped}', 'OnlyErrorDialogs', 'SendToRecycleBin')")
        };
        run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| size)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let trash = if cfg!(target_os = "macos") { hp(".Trash") } else { hp(".local/share/Trash/files") };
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
                #[cfg(target_os = "macos")]
                {
                    let script = format!(
                        "tell application \"Finder\" to delete POSIX file \"{}\"",
                        path.display().to_string().replace('"', "\\\"")
                    );
                    let out = Command::new("osascript").arg("-e").arg(script).output().map_err(|e| e.to_string())?;
                    if out.status.success() {
                        Ok(size)
                    } else {
                        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    run_any("gio", &["trash", &path.display().to_string()]).map(|_| size)
                }
            }
        }
    }
}

/// Permanently delete (used for regenerable junk such as caches and logs).
pub fn delete_path(path: &Path) -> Result<u64, String> {
    let md = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if md.is_dir() {
        let size = dir_size(path, 2_000_000).0;
        fs::remove_dir_all(path).map_err(|e| e.to_string())?;
        Ok(size)
    } else {
        let size = md.len();
        fs::remove_file(path).map_err(|e| e.to_string())?;
        Ok(size)
    }
}

pub fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

pub fn run_any(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if e.is_empty() { format!("{cmd} exited with {}", out.status) } else { e })
    }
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
        let escaped = shell.replace('\'', "''");
        run_any("powershell", &["-NoProfile", "-Command", &format!("Start-Process cmd -ArgumentList '/C {escaped}' -Verb RunAs -Wait")])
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
        Err("AppleScript is only available on macOS".into())
    }
}

pub fn open_path(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(p).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = Command::new("xdg-open").arg(p).spawn();
}

pub fn reveal(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("-R").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
}

pub fn open_url(u: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(u).spawn();
    #[cfg(target_os = "windows")]
    // Not through cmd: it would run whatever follows an "&" in the address.
    let _ = Command::new("rundll32").args(["url.dll,FileProtocolHandler", u]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = Command::new("xdg-open").arg(u).spawn();
}

pub fn file_kind(p: &Path) -> &'static str {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "tiff" | "tif" | "bmp" | "webp" | "raw" | "cr2" | "nef" | "arw" | "dng" | "svg" => "Pictures",
        "mov" | "mp4" | "m4v" | "avi" | "mkv" | "wmv" | "webm" => "Videos",
        "mp3" | "m4a" | "wav" | "aiff" | "flac" | "aac" | "ogg" => "Audio",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "dmg" | "iso" | "pkg" => "Archives",
        "pdf" | "doc" | "docx" | "pages" | "txt" | "rtf" | "md" | "xls" | "xlsx" | "numbers" | "ppt" | "pptx" | "key" | "csv" | "epub" => "Documents",
        "app" => "Applications",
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
    (get("CFBundleIdentifier"), get("CFBundleShortVersionString"), get("CFBundleName"))
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
