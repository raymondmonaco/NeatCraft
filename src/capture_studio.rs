//! Capture Studio: Area / Window / Full-Screen / Delayed screenshots, interactive annotations
//! (arrows, rectangles, highlights, spotlight, step numbers, text), pixelation redaction,
//! studio gradient backdrops with rounded corners & shadow, OCR / QR reading via Apple Vision,
//! pixel screen ruler, eyedropper color picker with WCAG 2.1 + APCA contrast checker, and Pin-to-Screen.

use eframe::egui::{self, pos2, vec2, Color32};
use image::{Rgba, RgbaImage};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Arrow,
    Rect,
    Highlight,
    Spotlight,
    Step,
    Text,
    Pixelate,
    Crop,
    Ruler,
    Eyedropper,
}

impl ToolKind {
    pub const ALL: [ToolKind; 10] = [
        ToolKind::Arrow,
        ToolKind::Rect,
        ToolKind::Highlight,
        ToolKind::Spotlight,
        ToolKind::Step,
        ToolKind::Text,
        ToolKind::Pixelate,
        ToolKind::Crop,
        ToolKind::Ruler,
        ToolKind::Eyedropper,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ToolKind::Arrow => "Arrow",
            ToolKind::Rect => "Box",
            ToolKind::Highlight => "Highlight",
            ToolKind::Spotlight => "Spotlight",
            ToolKind::Step => "Step #",
            ToolKind::Text => "Text",
            ToolKind::Pixelate => "Redact",
            ToolKind::Crop => "Crop",
            ToolKind::Ruler => "Ruler",
            ToolKind::Eyedropper => "Picker",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Annotation {
    Arrow { a: [f32; 2], b: [f32; 2], color: [u8; 3] },
    Rect { a: [f32; 2], b: [f32; 2], color: [u8; 3] },
    Highlight { a: [f32; 2], b: [f32; 2], color: [u8; 3] },
    Spotlight { a: [f32; 2], b: [f32; 2] },
    Step { p: [f32; 2], num: u32, color: [u8; 3] },
    Text { p: [f32; 2], text: String, color: [u8; 3] },
    Pixelate { a: [f32; 2], b: [f32; 2], block: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdropPreset {
    None,
    ArtCraftBlue,
    SunsetCoral,
    MintStudio,
    SlateGraphite,
    VioletGlow,
}

impl BackdropPreset {
    pub const ALL: [BackdropPreset; 6] = [
        BackdropPreset::None,
        BackdropPreset::ArtCraftBlue,
        BackdropPreset::SunsetCoral,
        BackdropPreset::MintStudio,
        BackdropPreset::SlateGraphite,
        BackdropPreset::VioletGlow,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BackdropPreset::None => "None",
            BackdropPreset::ArtCraftBlue => "ArtCraft Blue",
            BackdropPreset::SunsetCoral => "Sunset",
            BackdropPreset::MintStudio => "Mint",
            BackdropPreset::SlateGraphite => "Graphite",
            BackdropPreset::VioletGlow => "Violet",
        }
    }
    pub fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            BackdropPreset::None => ([255, 255, 255], [255, 255, 255]),
            BackdropPreset::ArtCraftBlue => ([55, 142, 240], [28, 72, 165]),
            BackdropPreset::SunsetCoral => ([250, 142, 82], [218, 68, 128]),
            BackdropPreset::MintStudio => ([48, 206, 178], [32, 128, 174]),
            BackdropPreset::SlateGraphite => ([74, 80, 92], [32, 36, 44]),
            BackdropPreset::VioletGlow => ([132, 102, 246], [68, 52, 168]),
        }
    }
}

pub struct PinnedShot {
    pub id: u64,
    pub tex: egui::TextureHandle,
    pub size: [f32; 2],
    pub opacity: f32,
}

pub struct AsyncCaptureResult {
    pub done: bool,
    pub image: Option<RgbaImage>,
    pub path: Option<PathBuf>,
    pub ocr_text: Option<String>,
    pub error: Option<String>,
}

pub struct CaptureStudioState {
    pub img: Option<RgbaImage>,
    pub tex: Option<egui::TextureHandle>,
    pub tex_dirty: bool,
    pub source_path: Option<PathBuf>,
    pub tool: ToolKind,
    pub color: [u8; 3],
    pub text_input: String,
    pub annotations: Vec<Annotation>,
    pub drag_start: Option<[f32; 2]>,
    pub drag_now: Option<[f32; 2]>,
    pub ruler_pts: Option<([f32; 2], [f32; 2])>,
    pub picked_fg: [u8; 3],
    pub picked_bg: [u8; 3],
    pub pick_target_bg: bool,
    pub backdrop: BackdropPreset,
    pub backdrop_pad: u32,
    pub corner_radius: u32,
    pub delay_secs: u32,
    pub ocr_output: String,
    pub status: String,
    pub pending: Option<Arc<Mutex<AsyncCaptureResult>>>,
    pub pending_ocr: Option<Arc<Mutex<AsyncCaptureResult>>>,
    pub pinned: Vec<PinnedShot>,
    pub shot_counter: u32,
}

impl Default for CaptureStudioState {
    fn default() -> Self {
        Self {
            img: None,
            tex: None,
            tex_dirty: false,
            source_path: None,
            tool: ToolKind::Arrow,
            color: [236, 76, 86],
            text_input: "Note".into(),
            annotations: vec![],
            drag_start: None,
            drag_now: None,
            ruler_pts: None,
            picked_fg: [20, 20, 20],
            picked_bg: [255, 255, 255],
            pick_target_bg: false,
            backdrop: BackdropPreset::None,
            backdrop_pad: 36,
            corner_radius: 14,
            delay_secs: 0,
            ocr_output: String::new(),
            status: String::new(),
            pending: None,
            pending_ocr: None,
            pinned: vec![],
            shot_counter: 1,
        }
    }
}

pub fn render_template(template: &str, counter: u32) -> String {
    let now = chrono::Local::now();
    let base = template
        .replace("{date}", &now.format("%Y-%m-%d").to_string())
        .replace("{time}", &now.format("%H-%M-%S").to_string())
        .replace("{counter}", &format!("{counter:03}"));
    let clean: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "-_ .".contains(c) { c } else { '_' })
        .collect();
    if clean.to_lowercase().ends_with(".png") {
        clean
    } else {
        format!("{clean}.png")
    }
}

pub fn default_capture_path(dir_override: &str, template: &str, counter: u32) -> PathBuf {
    let dir = if dir_override.trim().is_empty() {
        crate::fsutil::hp("Desktop")
    } else {
        PathBuf::from(dir_override)
    };
    let _ = std::fs::create_dir_all(&dir);
    dir.join(render_template(template, counter))
}

#[derive(Clone, Copy, Debug)]
pub enum CaptureMode {
    Area,
    Window,
    FullScreen,
}

pub fn spawn_capture(mode: CaptureMode, delay_secs: u32, save_path: PathBuf) -> Arc<Mutex<AsyncCaptureResult>> {
    let res = Arc::new(Mutex::new(AsyncCaptureResult {
        done: false,
        image: None,
        path: None,
        ocr_text: None,
        error: None,
    }));
    let out = res.clone();
    std::thread::spawn(move || {
        if delay_secs > 0 {
            std::thread::sleep(std::time::Duration::from_secs(delay_secs as u64));
        }
        #[cfg(target_os = "macos")]
        {
            let mut cmd = crate::fsutil::command("screencapture");
            match mode {
                CaptureMode::Area => {
                    cmd.args(["-i", "-x"]);
                }
                CaptureMode::Window => {
                    cmd.args(["-i", "-W", "-x"]);
                }
                CaptureMode::FullScreen => {
                    cmd.arg("-x");
                }
            }
            cmd.arg(&save_path);
            match cmd.status() {
                Ok(st) if st.success() && save_path.exists() => match image::open(&save_path) {
                    Ok(im) => {
                        if let Ok(mut g) = out.lock() {
                            g.image = Some(im.to_rgba8());
                            g.path = Some(save_path);
                            g.done = true;
                        }
                    }
                    Err(e) => {
                        if let Ok(mut g) = out.lock() {
                            g.error = Some(format!("Captured file could not be read: {e}"));
                            g.done = true;
                        }
                    }
                },
                Ok(_) => {
                    if let Ok(mut g) = out.lock() {
                        g.error = Some("Capture cancelled.".into());
                        g.done = true;
                    }
                }
                Err(e) => {
                    if let Ok(mut g) = out.lock() {
                        g.error = Some(format!("screencapture failed: {e}"));
                        g.done = true;
                    }
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            let _ = mode;
            let p_str = save_path.to_string_lossy().replace('\'', "''");
            let ps = format!(
                "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
                 $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \
                 $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height); \
                 $g = [System.Drawing.Graphics]::FromImage($bmp); \
                 $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); \
                 $bmp.Save('{p_str}', [System.Drawing.Imaging.ImageFormat]::Png); \
                 $g.Dispose(); $bmp.Dispose()"
            );
            let ok = crate::fsutil::command("powershell")
                .args(["-NoProfile", "-Command", &ps])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok && save_path.exists() {
                if let Ok(im) = image::open(&save_path) {
                    if let Ok(mut g) = out.lock() {
                        g.image = Some(im.to_rgba8());
                        g.path = Some(save_path);
                        g.done = true;
                    }
                    return;
                }
            }
            if let Ok(mut g) = out.lock() {
                g.error = Some("The screen couldn't be captured.".into());
                g.done = true;
            }
        }
        #[cfg(target_os = "linux")]
        {
            let p_str = save_path.to_string_lossy().to_string();
            let attempts: Vec<(&str, Vec<&str>)> = match mode {
                CaptureMode::Area => vec![
                    ("gnome-screenshot", vec!["-a", "-f", &p_str]),
                    ("scrot", vec!["-s", &p_str]),
                    ("grim", vec![&p_str]),
                ],
                CaptureMode::Window => vec![
                    ("gnome-screenshot", vec!["-w", "-f", &p_str]),
                    ("scrot", vec!["-u", &p_str]),
                    ("grim", vec![&p_str]),
                ],
                CaptureMode::FullScreen => vec![
                    ("grim", vec![&p_str]),
                    ("gnome-screenshot", vec!["-f", &p_str]),
                    ("scrot", vec![&p_str]),
                ],
            };
            let mut captured = false;
            for (bin, args) in attempts {
                if crate::fsutil::command(bin).args(&args).status().map(|s| s.success()).unwrap_or(false) && save_path.exists() {
                    captured = true;
                    break;
                }
            }
            if captured {
                if let Ok(im) = image::open(&save_path) {
                    if let Ok(mut g) = out.lock() {
                        g.image = Some(im.to_rgba8());
                        g.path = Some(save_path);
                        g.done = true;
                    }
                    return;
                }
            }
            if let Ok(mut g) = out.lock() {
                g.error = Some("Install grim (Wayland) or gnome-screenshot / scrot (X11) to capture the screen.".into());
                g.done = true;
            }
        }
    });
    res
}

/// Runs Apple Vision OCR & QR/barcode recognition on an image file (macOS native public Vision framework!).
pub fn spawn_vision_ocr(img: RgbaImage) -> Arc<Mutex<AsyncCaptureResult>> {
    let res = Arc::new(Mutex::new(AsyncCaptureResult {
        done: false,
        image: None,
        path: None,
        ocr_text: None,
        error: None,
    }));
    let out = res.clone();
    std::thread::spawn(move || {
        let tmp = std::env::temp_dir().join(format!("neatcraft_ocr_{}.png", std::process::id()));
        if let Err(e) = img.save(&tmp) {
            if let Ok(mut g) = out.lock() {
                g.error = Some(format!("Could not prepare image for OCR: {e}"));
                g.done = true;
            }
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let swift = r#"
import Foundation
import Vision
import AppKit

let path = CommandLine.arguments[1]
guard let nsImg = NSImage(contentsOfFile: path),
      let cgImg = nsImg.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    fputs("Failed to load image\n", stderr)
    exit(1)
}
var lines: [String] = []
let textReq = VNRecognizeTextRequest { req, _ in
    if let obs = req.results as? [VNRecognizedTextObservation] {
        for o in obs {
            if let top = o.topCandidates(1).first {
                lines.append(top.string)
            }
        }
    }
}
textReq.recognitionLevel = .accurate
let qrReq = VNDetectBarcodesRequest { req, _ in
    if let obs = req.results as? [VNBarcodeObservation] {
        for b in obs {
            if let payload = b.payloadStringValue {
                lines.append("[QR/Barcode] " + payload)
            }
        }
    }
}
let handler = VNImageRequestHandler(cgImage: cgImg, options: [:])
try? handler.perform([textReq, qrReq])
print(lines.joined(separator: "\n"))
"#;
            let script_path = std::env::temp_dir().join("neatcraft_vision_ocr.swift");
            let _ = std::fs::write(&script_path, swift);
            match crate::fsutil::command("swift").arg(&script_path).arg(&tmp).output() {
                Ok(o) if o.status.success() => {
                    let txt = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if let Ok(mut g) = out.lock() {
                        g.ocr_text = Some(if txt.is_empty() { "(No text or QR codes found in image)".into() } else { txt });
                        g.done = true;
                    }
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    if let Ok(mut g) = out.lock() {
                        g.error = Some(if err.is_empty() { "Vision OCR unavailable".into() } else { err });
                        g.done = true;
                    }
                }
                Err(e) => {
                    if let Ok(mut g) = out.lock() {
                        g.error = Some(format!("Apple Vision OCR requires Swift/macOS tools: {e}"));
                        g.done = true;
                    }
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            match crate::fsutil::command("tesseract").arg(&tmp).arg("stdout").output() {
                Ok(o) if o.status.success() => {
                    let txt = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if let Ok(mut g) = out.lock() {
                        g.ocr_text = Some(if txt.is_empty() { "(No text detected)".into() } else { txt });
                        g.done = true;
                    }
                }
                _ => {
                    if let Ok(mut g) = out.lock() {
                        g.error = Some(if cfg!(target_os = "windows") { "Install Tesseract to extract text from screenshots: winget install UB-Mannheim.TesseractOCR" } else { "Install tesseract-ocr from your package manager to extract text from screenshots." }.into());
                        g.done = true;
                    }
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);
    });
    res
}

/// Copies a PNG file to the macOS clipboard cleanly so it pastes directly into Slack/Mail/Notes/Docs.
pub fn copy_png_to_clipboard(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let p = path.to_string_lossy().replace('"', "\\\"");
        let script = format!("set the clipboard to (read (POSIX file \"{p}\") as «class PNGf»)");
        let st = crate::fsutil::command("osascript")
            .args(["-e", &script])
            .status()
            .map_err(|e| e.to_string())?;
        if st.success() {
            Ok(())
        } else {
            Err("Could not copy image to clipboard.".into())
        }
    }
    #[cfg(target_os = "windows")]
    {
        let p = path.to_string_lossy().replace('\'', "''");
        let ps = format!("Add-Type -AssemblyName System.Windows.Forms,System.Drawing; [System.Windows.Forms.Clipboard]::SetImage([System.Drawing.Image]::FromFile('{p}'))");
        let _ = crate::fsutil::command("powershell").args(["-NoProfile", "-Command", &ps]).status();
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(bytes) = std::fs::read(path) {
            for (cmd, args) in [("wl-copy", &["--type", "image/png"][..]), ("xclip", &["-selection", "clipboard", "-t", "image/png"][..])] {
                if let Ok(mut ch) = crate::fsutil::command(cmd).args(args).stdin(std::process::Stdio::piped()).spawn() {
                    if let Some(mut stdin) = ch.stdin.take() {
                        use std::io::Write;
                        let _ = stdin.write_all(&bytes);
                    }
                    if ch.wait().map(|s| s.success()).unwrap_or(false) {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }
}

/// Composites annotations, pixelation redaction, rounded corners, shadow, and studio gradient backdrop into a final PNG!
pub fn render_flattened(
    src: &RgbaImage,
    annotations: &[Annotation],
    backdrop: BackdropPreset,
    pad: u32,
    corner_radius: u32,
) -> RgbaImage {
    let mut img = src.clone();
    let (w, h) = img.dimensions();
    // 1. Pixelation redaction & spotlight
    for ann in annotations {
        match ann {
            Annotation::Pixelate { a, b, block } => {
                let x0 = (a[0].min(b[0]).clamp(0.0, w as f32) as u32).min(w);
                let y0 = (a[1].min(b[1]).clamp(0.0, h as f32) as u32).min(h);
                let x1 = (a[0].max(b[0]).clamp(0.0, w as f32) as u32).min(w);
                let y1 = (a[1].max(b[1]).clamp(0.0, h as f32) as u32).min(h);
                let bs = (*block).max(6);
                let mut by = y0;
                while by < y1 {
                    let mut bx = x0;
                    while bx < x1 {
                        let mut sum = [0u64; 4];
                        let mut cnt = 0u64;
                        for py in by..(by + bs).min(y1) {
                            for px in bx..(bx + bs).min(x1) {
                                let p = img.get_pixel(px, py).0;
                                for c in 0..4 {
                                    sum[c] += p[c] as u64;
                                }
                                cnt += 1;
                            }
                        }
                        if cnt > 0 {
                            let avg = Rgba([
                                (sum[0] / cnt) as u8,
                                (sum[1] / cnt) as u8,
                                (sum[2] / cnt) as u8,
                                (sum[3] / cnt) as u8,
                            ]);
                            for py in by..(by + bs).min(y1) {
                                for px in bx..(bx + bs).min(x1) {
                                    img.put_pixel(px, py, avg);
                                }
                            }
                        }
                        bx += bs;
                    }
                    by += bs;
                }
            }
            Annotation::Spotlight { a, b } => {
                let x0 = a[0].min(b[0]).clamp(0.0, w as f32) as u32;
                let y0 = a[1].min(b[1]).clamp(0.0, h as f32) as u32;
                let x1 = a[0].max(b[0]).clamp(0.0, w as f32) as u32;
                let y1 = a[1].max(b[1]).clamp(0.0, h as f32) as u32;
                for py in 0..h {
                    for px in 0..w {
                        if px < x0 || px > x1 || py < y0 || py > y1 {
                            let p = img.get_pixel(px, py).0;
                            img.put_pixel(px, py, Rgba([p[0] / 3, p[1] / 3, p[2] / 3, p[3]]));
                        }
                    }
                }
            }
            Annotation::Highlight { a, b, color } => {
                let x0 = a[0].min(b[0]).clamp(0.0, w as f32) as u32;
                let y0 = a[1].min(b[1]).clamp(0.0, h as f32) as u32;
                let x1 = a[0].max(b[0]).clamp(0.0, w as f32) as u32;
                let y1 = a[1].max(b[1]).clamp(0.0, h as f32) as u32;
                for py in y0..y1 {
                    for px in x0..x1 {
                        blend_rgba(&mut img, px, py, [color[0], color[1], color[2], 96]);
                    }
                }
            }
            Annotation::Rect { a, b, color } => {
                let x0 = a[0].min(b[0]).clamp(0.0, w as f32) as i32;
                let y0 = a[1].min(b[1]).clamp(0.0, h as f32) as i32;
                let x1 = a[0].max(b[0]).clamp(0.0, w as f32) as i32;
                let y1 = a[1].max(b[1]).clamp(0.0, h as f32) as i32;
                draw_thick_line(&mut img, x0 as f32, y0 as f32, x1 as f32, y0 as f32, 3.5, *color);
                draw_thick_line(&mut img, x1 as f32, y0 as f32, x1 as f32, y1 as f32, 3.5, *color);
                draw_thick_line(&mut img, x1 as f32, y1 as f32, x0 as f32, y1 as f32, 3.5, *color);
                draw_thick_line(&mut img, x0 as f32, y1 as f32, x0 as f32, y0 as f32, 3.5, *color);
            }
            Annotation::Arrow { a, b, color } => {
                draw_thick_line(&mut img, a[0], a[1], b[0], b[1], 4.0, *color);
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let ux = dx / len;
                let uy = dy / len;
                let head = 18.0f32;
                let left = [b[0] - ux * head - uy * head * 0.55, b[1] - uy * head + ux * head * 0.55];
                let right = [b[0] - ux * head + uy * head * 0.55, b[1] - uy * head - ux * head * 0.55];
                draw_thick_line(&mut img, b[0], b[1], left[0], left[1], 4.0, *color);
                draw_thick_line(&mut img, b[0], b[1], right[0], right[1], 4.0, *color);
            }
            Annotation::Step { p, color, .. } => {
                draw_disc(&mut img, p[0], p[1], 16.0, [255, 255, 255, 255]);
                draw_disc(&mut img, p[0], p[1], 13.5, [color[0], color[1], color[2], 255]);
            }
            Annotation::Text { p, color, .. } => {
                draw_disc(&mut img, p[0], p[1], 5.0, [color[0], color[1], color[2], 255]);
            }
        }
    }

    if backdrop == BackdropPreset::None {
        return img;
    }

    // 2. Studio gradient backdrop with rounded corners & soft drop shadow
    let p = pad.clamp(12, 120);
    let ow = w + p * 2;
    let oh = h + p * 2;
    let (c1, c2) = backdrop.colors();
    let mut canvas = RgbaImage::new(ow, oh);
    for y in 0..oh {
        let ty = y as f32 / oh.max(1) as f32;
        for x in 0..ow {
            let tx = x as f32 / ow.max(1) as f32;
            let t = (tx * 0.45 + ty * 0.55).clamp(0.0, 1.0);
            let r = (c1[0] as f32 * (1.0 - t) + c2[0] as f32 * t) as u8;
            let g = (c1[1] as f32 * (1.0 - t) + c2[1] as f32 * t) as u8;
            let b = (c1[2] as f32 * (1.0 - t) + c2[2] as f32 * t) as u8;
            canvas.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    let rad = corner_radius.min(w / 4).min(h / 4) as f32;
    // Soft shadow under rounded screenshot
    let sh_off_y = 8i32;
    for sy in 0..(oh as i32) {
        for sx in 0..(ow as i32) {
            let rx = sx - p as i32;
            let ry = sy - p as i32 - sh_off_y;
            let dist = rounded_rect_sdf(rx as f32, ry as f32, w as f32, h as f32, rad);
            if dist > 0.0 && dist < 24.0 {
                let a = ((1.0 - dist / 24.0).powi(2) * 115.0) as u8;
                blend_rgba(&mut canvas, sx as u32, sy as u32, [0, 0, 0, a]);
            }
        }
    }
    // Blit rounded foreground image
    for y in 0..h {
        for x in 0..w {
            let dist = rounded_rect_sdf(x as f32, y as f32, w as f32, h as f32, rad);
            if dist <= 0.5 {
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                let px = img.get_pixel(x, y).0;
                let a = (px[3] as f32 * cov) as u8;
                blend_rgba(&mut canvas, x + p, y + p, [px[0], px[1], px[2], a]);
            }
        }
    }
    canvas
}

fn rounded_rect_sdf(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = x - w * 0.5;
    let cy = y - h * 0.5;
    let qx = cx.abs() - (w * 0.5 - r);
    let qy = cy.abs() - (h * 0.5 - r);
    (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)) - r
}

fn blend_rgba(img: &mut RgbaImage, x: u32, y: u32, src: [u8; 4]) {
    if x >= img.width() || y >= img.height() || src[3] == 0 {
        return;
    }
    let dst = img.get_pixel(x, y).0;
    let sa = src[3] as u32;
    let inv = 255 - sa;
    let out = [
        ((src[0] as u32 * sa + dst[0] as u32 * inv) / 255) as u8,
        ((src[1] as u32 * sa + dst[1] as u32 * inv) / 255) as u8,
        ((src[2] as u32 * sa + dst[2] as u32 * inv) / 255) as u8,
        255,
    ];
    img.put_pixel(x, y, Rgba(out));
}

fn draw_disc(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, rgba: [u8; 4]) {
    let x0 = (cx - r - 1.0).max(0.0) as u32;
    let y0 = (cy - r - 1.0).max(0.0) as u32;
    let x1 = ((cx + r + 1.0) as u32).min(img.width());
    let y1 = ((cy + r + 1.0) as u32).min(img.height());
    for y in y0..y1 {
        for x in x0..x1 {
            let d = (x as f32 - cx).hypot(y as f32 - cy);
            if d <= r {
                blend_rgba(img, x, y, rgba);
            }
        }
    }
}

fn draw_thick_line(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, rgb: [u8; 3]) {
    let steps = (x1 - x0).hypot(y1 - y0).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        draw_disc(img, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, radius * 0.5, [rgb[0], rgb[1], rgb[2], 255]);
    }
}

pub fn rotate_90_cw(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut dst = RgbaImage::new(h, w);
    for y in 0..h {
        for x in 0..w {
            dst.put_pixel(h - 1 - y, x, *src.get_pixel(x, y));
        }
    }
    dst
}

pub fn crop_image(src: &RgbaImage, a: [f32; 2], b: [f32; 2]) -> Option<RgbaImage> {
    let (w, h) = src.dimensions();
    let x0 = (a[0].min(b[0]).clamp(0.0, w as f32) as u32).min(w);
    let y0 = (a[1].min(b[1]).clamp(0.0, h as f32) as u32).min(h);
    let x1 = (a[0].max(b[0]).clamp(0.0, w as f32) as u32).min(w);
    let y1 = (a[1].max(b[1]).clamp(0.0, h as f32) as u32).min(h);
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return None;
    }
    let mut dst = RgbaImage::new(x1 - x0, y1 - y0);
    for y in y0..y1 {
        for x in x0..x1 {
            dst.put_pixel(x - x0, y - y0, *src.get_pixel(x, y));
        }
    }
    Some(dst)
}

// ------------------------------------------------------------ WCAG 2.1 & APCA Contrast Math

fn srgb_to_lin(c: u8) -> f64 {
    let v = c as f64 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * srgb_to_lin(rgb[0]) + 0.7152 * srgb_to_lin(rgb[1]) + 0.0722 * srgb_to_lin(rgb[2])
}

/// WCAG 2.1 contrast ratio (1.0 to 21.0).
pub fn wcag_contrast(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// APCA (Accessible Perceptual Contrast Algorithm, WCAG 3 draft) Lc score (-108 to +106).
pub fn apca_contrast(text_rgb: [u8; 3], bg_rgb: [u8; 3]) -> f64 {
    let y_fn = |c: [u8; 3]| -> f64 {
        0.2126729 * (c[0] as f64 / 255.0).powf(2.4)
            + 0.7151522 * (c[1] as f64 / 255.0).powf(2.4)
            + 0.0721750 * (c[2] as f64 / 255.0).powf(2.4)
    };
    let mut yt = y_fn(text_rgb);
    let mut yb = y_fn(bg_rgb);
    if yt < 0.022 {
        yt += (0.022 - yt).powf(1.414);
    }
    if yb < 0.022 {
        yb += (0.022 - yb).powf(1.414);
    }
    if (yb - yt).abs() < 0.0005 {
        return 0.0;
    }
    if yb > yt {
        let sapc = (yb.powf(0.56) - yt.powf(0.57)) * 1.14;
        if sapc < 0.1 { 0.0 } else { (sapc - 0.027) * 100.0 }
    } else {
        let sapc = (yb.powf(0.65) - yt.powf(0.62)) * 1.14;
        if sapc > -0.1 { 0.0 } else { (sapc + 0.027) * 100.0 }
    }
}

pub fn rgb_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn draw_annotations_preview(
    painter: &egui::Painter,
    img_rect: egui::Rect,
    img_w: f32,
    img_h: f32,
    annotations: &[Annotation],
) {
    let sx = img_rect.width() / img_w.max(1.0);
    let sy = img_rect.height() / img_h.max(1.0);
    let to_ui = |p: [f32; 2]| pos2(img_rect.left() + p[0] * sx, img_rect.top() + p[1] * sy);
    for ann in annotations {
        match ann {
            Annotation::Arrow { a, b, color } => {
                let pa = to_ui(*a);
                let pb = to_ui(*b);
                let col = Color32::from_rgb(color[0], color[1], color[2]);
                painter.line_segment([pa, pb], egui::Stroke::new(2.6_f32, col));
                let v = pb - pa;
                let len = v.length().max(1.0);
                let u = v / len;
                let head = 12.0;
                let perp = vec2(-u.y, u.x);
                painter.line_segment([pb, pb - u * head + perp * (head * 0.5)], egui::Stroke::new(2.6_f32, col));
                painter.line_segment([pb, pb - u * head - perp * (head * 0.5)], egui::Stroke::new(2.6_f32, col));
            }
            Annotation::Rect { a, b, color } => {
                let r = egui::Rect::from_two_pos(to_ui(*a), to_ui(*b));
                let col = Color32::from_rgb(color[0], color[1], color[2]);
                painter.rect_stroke(r, egui::CornerRadius::same(2), egui::Stroke::new(2.4_f32, col), egui::StrokeKind::Middle);
            }
            Annotation::Highlight { a, b, color } => {
                let r = egui::Rect::from_two_pos(to_ui(*a), to_ui(*b));
                let col = Color32::from_rgba_unmultiplied(color[0], color[1], color[2], 95);
                painter.rect_filled(r, egui::CornerRadius::same(2), col);
            }
            Annotation::Spotlight { a, b } => {
                let r = egui::Rect::from_two_pos(to_ui(*a), to_ui(*b));
                let dim = Color32::from_rgba_unmultiplied(0, 0, 0, 145);
                painter.rect_filled(egui::Rect::from_min_max(img_rect.min, pos2(img_rect.right(), r.top())), egui::CornerRadius::ZERO, dim);
                painter.rect_filled(egui::Rect::from_min_max(pos2(img_rect.left(), r.bottom()), img_rect.max), egui::CornerRadius::ZERO, dim);
                painter.rect_filled(egui::Rect::from_min_max(pos2(img_rect.left(), r.top()), pos2(r.left(), r.bottom())), egui::CornerRadius::ZERO, dim);
                painter.rect_filled(egui::Rect::from_min_max(pos2(r.right(), r.top()), pos2(img_rect.right(), r.bottom())), egui::CornerRadius::ZERO, dim);
                painter.rect_stroke(r, egui::CornerRadius::same(2), egui::Stroke::new(1.5_f32, Color32::WHITE), egui::StrokeKind::Middle);
            }
            Annotation::Step { p, num, color } => {
                let c = to_ui(*p);
                let col = Color32::from_rgb(color[0], color[1], color[2]);
                painter.circle_filled(c, 12.0, Color32::WHITE);
                painter.circle_filled(c, 10.0, col);
                painter.text(c, egui::Align2::CENTER_CENTER, num.to_string(), egui::FontId::proportional(11.5), Color32::WHITE);
            }
            Annotation::Text { p, text, color } => {
                let c = to_ui(*p);
                let col = Color32::from_rgb(color[0], color[1], color[2]);
                let g = painter.layout_no_wrap(text.clone(), egui::FontId::proportional(13.0), Color32::WHITE);
                let bg = egui::Rect::from_min_size(c, g.size() + vec2(10.0, 6.0));
                painter.rect_filled(bg, egui::CornerRadius::same(4), col);
                painter.galley(bg.min + vec2(5.0, 3.0), g, Color32::WHITE);
            }
            Annotation::Pixelate { a, b, .. } => {
                let r = egui::Rect::from_two_pos(to_ui(*a), to_ui(*b));
                painter.rect_filled(r, egui::CornerRadius::ZERO, Color32::from_rgba_unmultiplied(30, 34, 42, 200));
                painter.rect_stroke(r, egui::CornerRadius::ZERO, egui::Stroke::new(1.0_f32, Color32::from_rgb(160, 170, 190)), egui::StrokeKind::Inside);
                painter.text(r.center(), egui::Align2::CENTER_CENTER, "REDACTED", egui::FontId::proportional(10.0), Color32::from_rgb(220, 226, 238));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_and_apca_contrast_black_white() {
        let ratio = wcag_contrast([0, 0, 0], [255, 255, 255]);
        assert!((ratio - 21.0).abs() < 0.05);
        let lc = apca_contrast([0, 0, 0], [255, 255, 255]);
        assert!(lc > 100.0);
        assert_eq!(rgb_hex([55, 142, 240]), "#378EF0");
    }

    #[test]
    fn flatten_and_backdrop_produce_expected_dimensions() {
        let img = RgbaImage::from_pixel(100, 80, Rgba([240, 240, 240, 255]));
        let out = render_flattened(&img, &[Annotation::Pixelate { a: [10.0, 10.0], b: [40.0, 40.0], block: 8 }], BackdropPreset::ArtCraftBlue, 20, 10);
        assert_eq!(out.dimensions(), (140, 120));
    }
}
