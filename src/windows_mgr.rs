//! Window Manager & Switcher: snap windows to halves/quarters/thirds/sixths/ninths,
//! center/maximize/restore, nudge/resize, send to another display, auto-tile rows/columns,
//! and search/focus/minimize/close open windows (uses public macOS System Events / NSScreen APIs).

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapLayout {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    CenterThird,
    RightThird,
    FirstTwoThirds,
    LastTwoThirds,
    Center,
    AlmostMaximize,
    Maximize,
    Sixth(u8), // 0..6 (3x2 grid)
    Ninth(u8), // 0..9 (3x3 grid)
}

impl SnapLayout {
    pub fn label(self) -> &'static str {
        match self {
            SnapLayout::LeftHalf => "Left Half",
            SnapLayout::RightHalf => "Right Half",
            SnapLayout::TopHalf => "Top Half",
            SnapLayout::BottomHalf => "Bottom Half",
            SnapLayout::TopLeft => "Top Left",
            SnapLayout::TopRight => "Top Right",
            SnapLayout::BottomLeft => "Bottom Left",
            SnapLayout::BottomRight => "Bottom Right",
            SnapLayout::LeftThird => "Left Third",
            SnapLayout::CenterThird => "Center Third",
            SnapLayout::RightThird => "Right Third",
            SnapLayout::FirstTwoThirds => "First Two Thirds",
            SnapLayout::LastTwoThirds => "Last Two Thirds",
            SnapLayout::Center => "Center",
            SnapLayout::AlmostMaximize => "Almost Max (90%)",
            SnapLayout::Maximize => "Maximize",
            SnapLayout::Sixth(_) => "Sixth",
            SnapLayout::Ninth(_) => "Ninth",
        }
    }

    pub fn from_cmd(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "left" | "left_half" => Some(SnapLayout::LeftHalf),
            "right" | "right_half" => Some(SnapLayout::RightHalf),
            "top" | "top_half" => Some(SnapLayout::TopHalf),
            "bottom" | "bottom_half" => Some(SnapLayout::BottomHalf),
            "tl" | "top_left" => Some(SnapLayout::TopLeft),
            "tr" | "top_right" => Some(SnapLayout::TopRight),
            "bl" | "bottom_left" => Some(SnapLayout::BottomLeft),
            "br" | "bottom_right" => Some(SnapLayout::BottomRight),
            "left_third" | "third1" => Some(SnapLayout::LeftThird),
            "center_third" | "third2" => Some(SnapLayout::CenterThird),
            "right_third" | "third3" => Some(SnapLayout::RightThird),
            "two_thirds_left" => Some(SnapLayout::FirstTwoThirds),
            "two_thirds_right" => Some(SnapLayout::LastTwoThirds),
            "center" => Some(SnapLayout::Center),
            "almost" | "almost_max" => Some(SnapLayout::AlmostMaximize),
            "max" | "maximize" => Some(SnapLayout::Maximize),
            _ => None,
        }
    }

    /// Computes target (x, y, w, h) within a display's visible rect `(sx, sy, sw, sh)`.
    pub fn compute_rect(self, sx: i32, sy: i32, sw: i32, sh: i32, gap: i32) -> (i32, i32, i32, i32) {
        let g = gap.max(0);
        let x0 = sx + g;
        let y0 = sy + g;
        let aw = (sw - g * 2).max(120);
        let ah = (sh - g * 2).max(120);
        match self {
            SnapLayout::LeftHalf => (x0, y0, (aw - g) / 2, ah),
            SnapLayout::RightHalf => {
                let hw = (aw - g) / 2;
                (x0 + hw + g, y0, aw - hw - g, ah)
            }
            SnapLayout::TopHalf => (x0, y0, aw, (ah - g) / 2),
            SnapLayout::BottomHalf => {
                let hh = (ah - g) / 2;
                (x0, y0 + hh + g, aw, ah - hh - g)
            }
            SnapLayout::TopLeft => (x0, y0, (aw - g) / 2, (ah - g) / 2),
            SnapLayout::TopRight => {
                let hw = (aw - g) / 2;
                (x0 + hw + g, y0, aw - hw - g, (ah - g) / 2)
            }
            SnapLayout::BottomLeft => {
                let hh = (ah - g) / 2;
                (x0, y0 + hh + g, (aw - g) / 2, ah - hh - g)
            }
            SnapLayout::BottomRight => {
                let hw = (aw - g) / 2;
                let hh = (ah - g) / 2;
                (x0 + hw + g, y0 + hh + g, aw - hw - g, ah - hh - g)
            }
            SnapLayout::LeftThird => (x0, y0, (aw - g * 2) / 3, ah),
            SnapLayout::CenterThird => {
                let tw = (aw - g * 2) / 3;
                (x0 + tw + g, y0, tw, ah)
            }
            SnapLayout::RightThird => {
                let tw = (aw - g * 2) / 3;
                (x0 + (tw + g) * 2, y0, aw - (tw + g) * 2, ah)
            }
            SnapLayout::FirstTwoThirds => {
                let tw = (aw - g * 2) / 3;
                (x0, y0, tw * 2 + g, ah)
            }
            SnapLayout::LastTwoThirds => {
                let tw = (aw - g * 2) / 3;
                (x0 + tw + g, y0, aw - tw - g, ah)
            }
            SnapLayout::Center => {
                let cw = (aw as f32 * 0.68) as i32;
                let ch = (ah as f32 * 0.76) as i32;
                (x0 + (aw - cw) / 2, y0 + (ah - ch) / 2, cw, ch)
            }
            SnapLayout::AlmostMaximize => {
                let cw = (aw as f32 * 0.90) as i32;
                let ch = (ah as f32 * 0.90) as i32;
                (x0 + (aw - cw) / 2, y0 + (ah - ch) / 2, cw, ch)
            }
            SnapLayout::Maximize => (x0, y0, aw, ah),
            SnapLayout::Sixth(idx) => {
                let col = (idx % 3) as i32;
                let row = ((idx / 3) % 2) as i32;
                let cw = (aw - g * 2) / 3;
                let ch = (ah - g) / 2;
                (x0 + col * (cw + g), y0 + row * (ch + g), cw, ch)
            }
            SnapLayout::Ninth(idx) => {
                let col = (idx % 3) as i32;
                let row = ((idx / 3) % 3) as i32;
                let cw = (aw - g * 2) / 3;
                let ch = (ah - g * 2) / 3;
                (x0 + col * (cw + g), y0 + row * (ch + g), cw, ch)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct DisplayRect {
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub is_primary: bool,
}

#[derive(Clone, Debug)]
pub struct OpenWindow {
    pub app: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub minimized: bool,
    pub win_index: usize,
}

pub struct WindowManagerState {
    pub windows: Vec<OpenWindow>,
    pub displays: Vec<DisplayRect>,
    pub search: String,
    pub app_filter: String,
    pub gap_px: i32,
    pub selected: Option<(String, usize)>,
    pub restore_frames: HashMap<(String, usize), (i32, i32, i32, i32)>,
    pub status_msg: String,
    pub new_exception: String,
    pub show_ninths: bool,
    pub last_refresh: std::time::Instant,
}

impl Default for WindowManagerState {
    fn default() -> Self {
        Self {
            windows: vec![],
            displays: vec![],
            search: String::new(),
            app_filter: String::new(),
            gap_px: 8,
            selected: None,
            restore_frames: HashMap::new(),
            status_msg: String::new(),
            new_exception: String::new(),
            show_ninths: false,
            last_refresh: std::time::Instant::now() - std::time::Duration::from_secs(60),
        }
    }
}

#[cfg(target_os = "macos")]
pub fn list_displays() -> Vec<DisplayRect> {
    use objc2_app_kit::NSScreen;
    use objc2_foundation::MainThreadMarker;
    let Some(mtm) = MainThreadMarker::new() else {
        return vec![DisplayRect { index: 0, x: 0, y: 25, w: 1440, h: 875, is_primary: true }];
    };
    let screens = NSScreen::screens(mtm);
    if screens.count() == 0 {
        return vec![DisplayRect { index: 0, x: 0, y: 25, w: 1440, h: 875, is_primary: true }];
    }
    let primary_h = screens.objectAtIndex(0).frame().size.height;
    let mut out = Vec::new();
    for i in 0..screens.count() {
        let sc = screens.objectAtIndex(i);
        let vf = sc.visibleFrame();
        let top = (primary_h - (vf.origin.y + vf.size.height)).round() as i32;
        out.push(DisplayRect {
            index: i,
            x: vf.origin.x.round() as i32,
            y: top,
            w: vf.size.width.round() as i32,
            h: vf.size.height.round() as i32,
            is_primary: i == 0,
        });
    }
    out
}

#[cfg(target_os = "windows")]
pub fn list_displays() -> Vec<DisplayRect> {
    let ps = r#"Add-Type -AssemblyName System.Windows.Forms; $i=0; [System.Windows.Forms.Screen]::AllScreens | ForEach-Object { $w=$_.WorkingArea; Write-Output "$i|$($w.X)|$($w.Y)|$($w.Width)|$($w.Height)|$($_.Primary)"; $i++ }"#;
    if let Some(out) = crate::fsutil::run("powershell", &["-NoProfile", "-Command", ps]) {
        let mut v = Vec::new();
        for line in out.lines() {
            let p: Vec<&str> = line.split('|').collect();
            if p.len() >= 6 {
                v.push(DisplayRect {
                    index: p[0].trim().parse().unwrap_or(0),
                    x: p[1].trim().parse().unwrap_or(0),
                    y: p[2].trim().parse().unwrap_or(0),
                    w: p[3].trim().parse().unwrap_or(1920),
                    h: p[4].trim().parse().unwrap_or(1040),
                    is_primary: p[5].trim().eq_ignore_ascii_case("true"),
                });
            }
        }
        if !v.is_empty() {
            return v;
        }
    }
    vec![DisplayRect { index: 0, x: 0, y: 0, w: 1920, h: 1040, is_primary: true }]
}

#[cfg(target_os = "linux")]
pub fn list_displays() -> Vec<DisplayRect> {
    if let Some(out) = crate::fsutil::run("xrandr", &["--query"]) {
        let mut v = Vec::new();
        for line in out.lines() {
            if line.contains(" connected") {
                let primary = line.contains("primary");
                for tok in line.split_whitespace() {
                    if let Some((wh, xy)) = tok.split_once('+') {
                        if let (Some((ws, hs)), Some((xs, ys))) = (wh.split_once('x'), xy.split_once('+')) {
                            if let (Ok(w), Ok(h), Ok(x), Ok(y)) = (ws.parse::<i32>(), hs.parse::<i32>(), xs.parse::<i32>(), ys.parse::<i32>()) {
                                v.push(DisplayRect { index: v.len(), x, y, w, h, is_primary: primary });
                                break;
                            }
                        }
                    }
                }
            }
        }
        if !v.is_empty() {
            return v;
        }
    }
    vec![DisplayRect { index: 0, x: 0, y: 0, w: 1920, h: 1040, is_primary: true }]
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn list_displays() -> Vec<DisplayRect> {
    vec![DisplayRect { index: 0, x: 0, y: 0, w: 1920, h: 1040, is_primary: true }]
}

fn find_display_for(displays: &[DisplayRect], x: i32, y: i32) -> usize {
    for (i, d) in displays.iter().enumerate() {
        if x >= d.x && x <= d.x + d.w && y >= d.y && y <= d.y + d.h {
            return i;
        }
    }
    0
}

#[cfg(target_os = "macos")]
fn run_osascript(script: &str) -> Result<String, String> {
    let out = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| format!("Failed to run osascript: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.contains("1002") || err.to_lowercase().contains("assistive") || err.to_lowercase().contains("accessibility") {
            Err("Accessibility permission required — open System Settings › Privacy & Security › Accessibility and enable NeatCraft.".into())
        } else {
            Err(if err.is_empty() { "Window action failed".into() } else { err })
        }
    }
}

#[cfg(target_os = "macos")]
pub fn list_open_windows(exceptions: &[String]) -> Result<Vec<OpenWindow>, String> {
    let script = r#"
tell application "System Events"
    set outLines to ""
    repeat with p in (application processes whose visible is true)
        set pName to name of p
        set wIdx to 0
        try
            repeat with w in windows of p
                set wIdx to wIdx + 1
                try
                    set wTitle to name of w
                    set wPos to position of w
                    set wSz to size of w
                    set wMin to false
                    try
                        set wMin to value of attribute "AXMinimized" of w
                    end try
                    set outLines to outLines & pName & "||" & wIdx & "||" & (item 1 of wPos) & "||" & (item 2 of wPos) & "||" & (item 1 of wSz) & "||" & (item 2 of wSz) & "||" & wMin & "||" & wTitle & linefeed
                end try
            end repeat
        end try
    end repeat
    return outLines
end tell
"#;
    let raw = run_osascript(script)?;
    let mut out = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split("||").collect();
        if parts.len() >= 8 {
            let app = parts[0].trim().to_string();
            if exceptions.iter().any(|ex| ex.eq_ignore_ascii_case(&app)) {
                continue;
            }
            let win_index = parts[1].trim().parse().unwrap_or(1);
            let x = parts[2].trim().parse().unwrap_or(0);
            let y = parts[3].trim().parse().unwrap_or(25);
            let w = parts[4].trim().parse().unwrap_or(800);
            let h = parts[5].trim().parse().unwrap_or(600);
            let minimized = parts[6].trim().eq_ignore_ascii_case("true");
            let title = parts[7..].join("||");
            if w > 40 && h > 40 {
                out.push(OpenWindow { app, title, x, y, w, h, minimized, win_index });
            }
        }
    }
    Ok(out)
}

#[cfg(target_os = "windows")]
pub fn list_open_windows(exceptions: &[String]) -> Result<Vec<OpenWindow>, String> {
    let ps = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public struct RECT { public int Left, Top, Right, Bottom; }
public class Win32 {
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
}
"@
Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -ne "" } | ForEach-Object {
    $r = New-Object RECT
    [void][Win32]::GetWindowRect($_.MainWindowHandle, [ref]$r)
    $min = [Win32]::IsIconic($_.MainWindowHandle)
    Write-Output "$($_.ProcessName)||$($_.MainWindowHandle)||$($r.Left)||$($r.Top)||$($r.Right - $r.Left)||$($r.Bottom - $r.Top)||$min||$($_.MainWindowTitle)"
}
"#;
    let out = crate::fsutil::run("powershell", &["-NoProfile", "-Command", ps]).unwrap_or_default();
    let mut res = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.split("||").collect();
        if parts.len() >= 8 {
            let app = parts[0].trim().to_string();
            if exceptions.iter().any(|e| e.eq_ignore_ascii_case(&app)) {
                continue;
            }
            let hwnd: usize = parts[1].trim().parse().unwrap_or(0);
            let x: i32 = parts[2].trim().parse().unwrap_or(0);
            let y: i32 = parts[3].trim().parse().unwrap_or(0);
            let w: i32 = parts[4].trim().parse().unwrap_or(800);
            let h: i32 = parts[5].trim().parse().unwrap_or(600);
            let minimized = parts[6].trim().eq_ignore_ascii_case("true");
            let title = parts[7..].join("||");
            if hwnd != 0 && w > 40 && h > 40 {
                res.push(OpenWindow { app, title, x, y, w, h, minimized, win_index: hwnd });
            }
        }
    }
    Ok(res)
}

#[cfg(target_os = "linux")]
pub fn list_open_windows(exceptions: &[String]) -> Result<Vec<OpenWindow>, String> {
    let out = crate::fsutil::run("wmctrl", &["-lGp"])
        .ok_or_else(|| "Install wmctrl (sudo apt install wmctrl) for Linux window management.".to_string())?;
    let mut res = Vec::new();
    for line in out.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() >= 8 {
            let wid = usize::from_str_radix(p[0].trim_start_matches("0x"), 16).unwrap_or(0);
            let pid = p[2];
            let x: i32 = p[3].parse().unwrap_or(0);
            let y: i32 = p[4].parse().unwrap_or(0);
            let w: i32 = p[5].parse().unwrap_or(800);
            let h: i32 = p[6].parse().unwrap_or(600);
            let title = p[8..].join(" ");
            let app = std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|s| s.trim().to_string()).unwrap_or_else(|_| p[7].to_string());
            if exceptions.iter().any(|e| e.eq_ignore_ascii_case(&app)) {
                continue;
            }
            if wid != 0 && w > 40 && h > 40 {
                res.push(OpenWindow { app, title, x, y, w, h, minimized: false, win_index: wid });
            }
        }
    }
    Ok(res)
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn list_open_windows(_exceptions: &[String]) -> Result<Vec<OpenWindow>, String> {
    Ok(vec![])
}

#[cfg(target_os = "macos")]
fn esc_applescript(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(target_os = "macos")]
pub fn set_window_bounds(app: &str, win_index: usize, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let a = esc_applescript(app);
    let script = format!(
        r#"tell application "System Events"
    tell process "{a}"
        if (count of windows) >= {win_index} then
            set position of window {win_index} to {{{x}, {y}}}
            set size of window {win_index} to {{{w}, {h}}}
        end if
    end tell
end tell"#
    );
    run_osascript(&script).map(|_| ())
}

#[cfg(target_os = "windows")]
pub fn set_window_bounds(_app: &str, hwnd: usize, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let ps = format!(
        r#"Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class W32 {{ [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n); [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int X, int Y, int W, int H, bool R); }}'; [void][W32]::ShowWindow([IntPtr]{hwnd}, 9); [void][W32]::MoveWindow([IntPtr]{hwnd}, {x}, {y}, {w}, {h}, $true)"#
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn set_window_bounds(_app: &str, wid: usize, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let id_hex = format!("0x{wid:x}");
    let _ = crate::fsutil::run("wmctrl", &["-i", "-r", &id_hex, "-b", "remove,maximized_vert,maximized_horz"]);
    let geom = format!("0,{x},{y},{w},{h}");
    crate::fsutil::run_any("wmctrl", &["-i", "-r", &id_hex, "-e", &geom]).map(|_| ())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn set_window_bounds(_app: &str, _win_index: usize, _x: i32, _y: i32, _w: i32, _h: i32) -> Result<(), String> {
    Err("Window snapping is unsupported on this OS.".into())
}

#[cfg(target_os = "macos")]
pub fn focus_window(app: &str, win_index: usize) -> Result<(), String> {
    let a = esc_applescript(app);
    let script = format!(
        r#"tell application "System Events"
    tell process "{a}"
        set frontmost to true
        if (count of windows) >= {win_index} then
            try
                set value of attribute "AXMinimized" of window {win_index} to false
            end try
            perform action "AXRaise" of window {win_index}
        end if
    end tell
end tell"#
    );
    run_osascript(&script).map(|_| ())
}

#[cfg(target_os = "windows")]
pub fn focus_window(_app: &str, hwnd: usize) -> Result<(), String> {
    let ps = format!(
        r#"Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class W32F {{ [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); }}'; [void][W32F]::ShowWindow([IntPtr]{hwnd}, 9); [void][W32F]::SetForegroundWindow([IntPtr]{hwnd})"#
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn focus_window(_app: &str, wid: usize) -> Result<(), String> {
    crate::fsutil::run_any("wmctrl", &["-i", "-a", &format!("0x{wid:x}")]).map(|_| ())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn focus_window(_app: &str, _win_index: usize) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn minimize_window(app: &str, win_index: usize) -> Result<(), String> {
    let a = esc_applescript(app);
    let script = format!(
        r#"tell application "System Events"
    tell process "{a}"
        if (count of windows) >= {win_index} then
            set value of attribute "AXMinimized" of window {win_index} to true
        end if
    end tell
end tell"#
    );
    run_osascript(&script).map(|_| ())
}

#[cfg(target_os = "windows")]
pub fn minimize_window(_app: &str, hwnd: usize) -> Result<(), String> {
    let ps = format!(
        r#"Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class W32M {{ [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n); }}'; [void][W32M]::ShowWindow([IntPtr]{hwnd}, 6)"#
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn minimize_window(_app: &str, wid: usize) -> Result<(), String> {
    crate::fsutil::run_any("xdotool", &["windowminimize", &wid.to_string()]).map(|_| ())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn minimize_window(_app: &str, _win_index: usize) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn toggle_fullscreen(app: &str, win_index: usize) -> Result<(), String> {
    let a = esc_applescript(app);
    let script = format!(
        r#"tell application "System Events"
    tell process "{a}"
        if (count of windows) >= {win_index} then
            set cur to value of attribute "AXFullScreen" of window {win_index}
            set value of attribute "AXFullScreen" of window {win_index} to (not cur)
        end if
    end tell
end tell"#
    );
    run_osascript(&script).map(|_| ())
}

#[cfg(target_os = "windows")]
pub fn toggle_fullscreen(_app: &str, hwnd: usize) -> Result<(), String> {
    let ps = format!(
        r#"Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class W32X {{ [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n); }}'; [void][W32X]::ShowWindow([IntPtr]{hwnd}, 3)"#
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn toggle_fullscreen(_app: &str, wid: usize) -> Result<(), String> {
    crate::fsutil::run_any("wmctrl", &["-i", "-r", &format!("0x{wid:x}"), "-b", "toggle,fullscreen"]).map(|_| ())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn toggle_fullscreen(_app: &str, _win_index: usize) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn close_window(app: &str, win_index: usize) -> Result<(), String> {
    let a = esc_applescript(app);
    let script = format!(
        r#"tell application "System Events"
    tell process "{a}"
        if (count of windows) >= {win_index} then
            click (first button of window {win_index} whose subrole is "AXCloseButton")
        end if
    end tell
end tell"#
    );
    run_osascript(&script).map(|_| ())
}

#[cfg(target_os = "windows")]
pub fn close_window(_app: &str, hwnd: usize) -> Result<(), String> {
    let ps = format!(
        r#"Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class W32C {{ [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }}'; [void][W32C]::PostMessage([IntPtr]{hwnd}, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)"#
    );
    crate::fsutil::run_any("powershell", &["-NoProfile", "-Command", &ps]).map(|_| ())
}

#[cfg(target_os = "linux")]
pub fn close_window(_app: &str, wid: usize) -> Result<(), String> {
    crate::fsutil::run_any("wmctrl", &["-i", "-c", &format!("0x{wid:x}")]).map(|_| ())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn close_window(_app: &str, _win_index: usize) -> Result<(), String> {
    Ok(())
}

/// Snaps a specific window (or the first non-NeatCraft window) to a layout.
pub fn apply_snap(
    st: &mut WindowManagerState,
    layout: SnapLayout,
    target: Option<(String, usize)>,
) -> Result<String, String> {
    if st.displays.is_empty() {
        st.displays = list_displays();
    }
    let chosen = target
        .or_else(|| st.selected.clone())
        .or_else(|| {
            st.windows
                .iter()
                .find(|w| !w.app.eq_ignore_ascii_case("neatcraft") && !w.minimized)
                .map(|w| (w.app.clone(), w.win_index))
        })
        .ok_or_else(|| "Select a window from the list (or click Refresh Windows) first.".to_string())?;

    let cur = st.windows.iter().find(|w| w.app == chosen.0 && w.win_index == chosen.1).cloned();
    let disp_idx = cur
        .as_ref()
        .map(|w| find_display_for(&st.displays, w.x + w.w / 2, w.y + w.h / 2))
        .unwrap_or(0);
    let disp = st.displays.get(disp_idx).cloned().unwrap_or(DisplayRect {
        index: 0,
        x: 0,
        y: 25,
        w: 1440,
        h: 875,
        is_primary: true,
    });
    if let Some(c) = &cur {
        st.restore_frames.entry(chosen.clone()).or_insert((c.x, c.y, c.w, c.h));
    }
    let (nx, ny, nw, nh) = layout.compute_rect(disp.x, disp.y, disp.w, disp.h, st.gap_px);
    set_window_bounds(&chosen.0, chosen.1, nx, ny, nw, nh)?;
    let _ = focus_window(&chosen.0, chosen.1);
    if let Some(w) = st.windows.iter_mut().find(|w| w.app == chosen.0 && w.win_index == chosen.1) {
        w.x = nx;
        w.y = ny;
        w.w = nw;
        w.h = nh;
    }
    Ok(format!("Snapped {} to {}", chosen.0, layout.label()))
}

pub fn restore_window(st: &mut WindowManagerState) -> Result<String, String> {
    let chosen = st
        .selected
        .clone()
        .or_else(|| st.restore_frames.keys().next().cloned())
        .ok_or_else(|| "No saved frame to restore.".to_string())?;
    let (x, y, w, h) = st
        .restore_frames
        .remove(&chosen)
        .ok_or_else(|| "No previous frame saved for this window.".to_string())?;
    set_window_bounds(&chosen.0, chosen.1, x, y, w, h)?;
    Ok(format!("Restored {} to {}×{}", chosen.0, w, h))
}

pub fn move_to_display(st: &mut WindowManagerState, delta: isize) -> Result<String, String> {
    st.displays = list_displays();
    if st.displays.len() < 2 {
        return Err("Only one display detected.".into());
    }
    let chosen = st
        .selected
        .clone()
        .or_else(|| st.windows.iter().find(|w| !w.app.eq_ignore_ascii_case("neatcraft")).map(|w| (w.app.clone(), w.win_index)))
        .ok_or_else(|| "Select a window first.".to_string())?;
    let cur = st
        .windows
        .iter()
        .find(|w| w.app == chosen.0 && w.win_index == chosen.1)
        .cloned()
        .ok_or_else(|| "Window not found.".to_string())?;
    let cur_d = find_display_for(&st.displays, cur.x + cur.w / 2, cur.y + cur.h / 2) as isize;
    let next_d = (cur_d + delta).rem_euclid(st.displays.len() as isize) as usize;
    let dst = &st.displays[next_d];
    let nw = cur.w.min(dst.w - st.gap_px * 2).max(300);
    let nh = cur.h.min(dst.h - st.gap_px * 2).max(240);
    let nx = dst.x + (dst.w - nw) / 2;
    let ny = dst.y + (dst.h - nh) / 2;
    set_window_bounds(&chosen.0, chosen.1, nx, ny, nw, nh)?;
    let _ = focus_window(&chosen.0, chosen.1);
    Ok(format!("Moved {} to Display {}", chosen.0, next_d + 1))
}

pub fn nudge_window(st: &mut WindowManagerState, dx: i32, dy: i32, dw: i32, dh: i32) -> Result<String, String> {
    let chosen = st
        .selected
        .clone()
        .or_else(|| st.windows.iter().find(|w| !w.app.eq_ignore_ascii_case("neatcraft")).map(|w| (w.app.clone(), w.win_index)))
        .ok_or_else(|| "Select a window first.".to_string())?;
    let cur = st
        .windows
        .iter()
        .find(|w| w.app == chosen.0 && w.win_index == chosen.1)
        .cloned()
        .ok_or_else(|| "Window not found.".to_string())?;
    let nx = cur.x + dx;
    let ny = (cur.y + dy).max(25);
    let nw = (cur.w + dw).max(240);
    let nh = (cur.h + dh).max(180);
    set_window_bounds(&chosen.0, chosen.1, nx, ny, nw, nh)?;
    if let Some(w) = st.windows.iter_mut().find(|w| w.app == chosen.0 && w.win_index == chosen.1) {
        w.x = nx;
        w.y = ny;
        w.w = nw;
        w.h = nh;
    }
    Ok(format!("Adjusted {} ({}×{} at {}, {})", chosen.0, nw, nh, nx, ny))
}

/// Auto-tiles visible non-NeatCraft windows in either columns or rows on the primary display.
pub fn auto_tile(st: &mut WindowManagerState, by_rows: bool) -> Result<String, String> {
    if st.displays.is_empty() {
        st.displays = list_displays();
    }
    let disp = st.displays.first().cloned().unwrap_or(DisplayRect {
        index: 0,
        x: 0,
        y: 25,
        w: 1440,
        h: 875,
        is_primary: true,
    });
    let targets: Vec<OpenWindow> = st
        .windows
        .iter()
        .filter(|w| !w.app.eq_ignore_ascii_case("neatcraft") && !w.minimized)
        .take(6)
        .cloned()
        .collect();
    let n = targets.len() as i32;
    if n == 0 {
        return Err("No open windows found to tile. Click Refresh Windows first.".into());
    }
    let g = st.gap_px.max(0);
    let aw = disp.w - g * (n + 1);
    let ah = disp.h - g * (n + 1);
    for (i, win) in targets.iter().enumerate() {
        let i = i as i32;
        let (nx, ny, nw, nh) = if by_rows {
            let rh = (ah / n).max(120);
            (disp.x + g, disp.y + g + i * (rh + g), disp.w - g * 2, rh)
        } else {
            let cw = (aw / n).max(160);
            (disp.x + g + i * (cw + g), disp.y + g, cw, disp.h - g * 2)
        };
        let _ = set_window_bounds(&win.app, win.win_index, nx, ny, nw, nh);
    }
    Ok(format!("Auto-tiled {} windows in {}", n, if by_rows { "rows" } else { "columns" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_layout_math_respects_gaps_and_bounds() {
        let (x, y, w, h) = SnapLayout::LeftHalf.compute_rect(0, 25, 1440, 875, 8);
        assert_eq!((x, y), (8, 33));
        assert_eq!(w, (1424 - 8) / 2);
        assert_eq!(h, 859);

        let (rx, _, rw, _) = SnapLayout::RightHalf.compute_rect(0, 25, 1440, 875, 8);
        assert_eq!(rx, x + w + 8);
        assert_eq!(rx + rw, 1432);

        let (nx, ny, nw, nh) = SnapLayout::Ninth(8).compute_rect(0, 0, 900, 900, 0);
        assert_eq!((nx, ny, nw, nh), (600, 600, 300, 300));
    }
}
