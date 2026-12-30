//! NeatCraft: a care, cleanup and system-monitoring app for macOS, Windows and Linux.

// Without this, Windows opens a console window next to the app.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod apps;
mod browser;
mod capture_studio;
mod dev_pkg;
mod flights;
mod fsutil;
#[cfg(test)]
mod fuzz;
mod intel;
mod intel_feeds;
mod intel_wind;
mod malware;
mod map_view;
mod monitor;
mod net_audit;
mod platform;
mod reports;
mod scan;
mod scan2;
mod scan_linux;
mod scan_windows;
mod sensors;
mod spacelens;
mod state;
mod stats;
mod sync;
mod tasks;
mod theme;
#[cfg(test)]
mod temp_smoke;
mod tools;
mod tray;
mod ui_flights;
mod ui_home;
mod ui_intel;
mod ui_intel_panels;
mod ui_menu;
mod ui_monitor;
mod ui_more;
mod ui_power;
mod ui_tool;
mod ui_update;
mod ui_vault;
mod ui_weather;
mod updater;
mod vault;
mod weather;
mod weather_pro;
mod windows_mgr;

use std::path::PathBuf;

/// Lets `--help`, `--cmd` and `--secret` print to the terminal they were started from. A
/// redirected output is already connected and is left alone.
#[cfg(target_os = "windows")]
fn use_callers_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> isize;
        fn AttachConsole(pid: u32) -> i32;
    }
    const STD_OUTPUT: u32 = -11i32 as u32;
    const PARENT: u32 = u32::MAX;
    unsafe {
        if matches!(GetStdHandle(STD_OUTPUT), 0 | -1) {
            AttachConsole(PARENT);
        }
    }
}

#[cfg(target_os = "windows")]
fn say_it_cannot_open(e: &eframe::Error) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(owner: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let text = wide(&format!(
        "NeatCraft couldn't open its window. It needs a graphics driver with OpenGL 2.0 or newer.\n\n\
         Installing the newest driver for your graphics card usually fixes this. Virtual machines and some remote desktops don't have one.\n\nDetails: {e}"
    ));
    let title = wide("NeatCraft");
    const ERROR_ICON: u32 = 0x10;
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), ERROR_ICON);
    }
}

#[allow(deprecated)]
fn main() -> eframe::Result<()> {
    #[cfg(target_os = "windows")]
    use_callers_console();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut shot: Option<PathBuf> = None;
    let mut preview_os: Option<String> = None;
    let mut page: Option<String> = None;
    let mut theme_override: Option<String> = None;
    let mut menu_override: Option<String> = None;
    let mut cmd_arg: Option<String> = None;
    let mut secret_ref: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => shot = args.next().map(PathBuf::from),
            "--page" => page = args.next(),
            "--theme" => theme_override = args.next(),
            "--menu" => menu_override = args.next(),
            "--preview-os" => preview_os = args.next(),
            "--cmd" => cmd_arg = args.next(),
            "--secret" => secret_ref = args.next(),
            "--help" | "-h" => {
                println!("neatcraft [--screenshot <file.png>] [--page <name>] [--theme light|dark] [--menu overview|cpu|memory|disks|network|sensors] [--cmd snap:left|snap:right|snap:max|snap:center|capture:area|report] [--secret nc://Vault/Item/field]");
                return Ok(());
            }
            other => {
                if let Some(rest) = other.strip_prefix("neatcraft://") {
                    cmd_arg = Some(rest.trim_matches('/').replace('/', ":"));
                }
            }
        }
    }
    // Developer CLI secret injection: resolves nc://Vault/Item/field using the device key.
    if let Some(sref) = secret_ref {
        match vault::read_envelope(&vault::vault_path())
            .and_then(|env| vault::unlock_with_touch_id().and_then(|k| vault::decrypt_vault(&env, &k)))
        {
            Ok(data) => match vault::resolve_secret_ref(&data.visible(data.policy.enforce_device_trust && data.device_blocked(&vault::run_device_health_checks(&data.policy))), &sref) {
                Some(val) => {
                    println!("{val}");
                    return Ok(());
                }
                None => {
                    eprintln!("neatcraft: secret not found for {sref}");
                    std::process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("neatcraft: could not unlock vault: {e}");
                std::process::exit(1);
            }
        }
    }
    // Headless CLI / URL-scheme automation commands
    if let Some(cmd) = cmd_arg {
        let lower = cmd.to_lowercase();
        if let Some(lay) = lower.strip_prefix("snap:") {
            let p = state::Persisted::load();
            let mut wm = windows_mgr::WindowManagerState::default();
            wm.displays = windows_mgr::list_displays();
            if let Ok(wins) = windows_mgr::list_open_windows(&p.settings.app_exceptions) {
                wm.windows = wins;
            }
            if lay == "next_display" {
                if let Err(e) = windows_mgr::move_to_display(&mut wm, 1) {
                    eprintln!("neatcraft: {e}");
                }
                return Ok(());
            } else if let Some(sl) = windows_mgr::SnapLayout::from_cmd(lay) {
                match windows_mgr::apply_snap(&mut wm, sl, None) {
                    Ok(m) => println!("{m}"),
                    Err(e) => eprintln!("neatcraft: {e}"),
                }
                return Ok(());
            }
        } else if lower == "report" {
            let p = state::Persisted::load();
            let s = monitor::Snapshot::default();
            match reports::save_and_open_report(reports::ReportKind::FullHealth, &s, &p.battery_history) {
                Ok(path) => println!("Saved report to {}", path.display()),
                Err(e) => eprintln!("neatcraft: {e}"),
            }
            return Ok(());
        } else if lower.starts_with("capture") {
            page = Some("capture".into());
        } else {
            page = Some(lower);
        }
    }
    let screenshot = shot.is_some();
    // only for pictures, so the app never runs another system's scans
    if let (true, Some(name)) = (screenshot, &preview_os) {
        platform::preview_as(name);
    }
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("NeatCraft")
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([980.0, 640.0]);
    if let Some(icon) = app::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    if screenshot {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    {
        options.event_loop_builder = Some(Box::new(move |b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(!screenshot);
        }));
    }
    // On Windows a missing graphics driver ends the app before its window shows. Returning is what
    // lets us hear about it; otherwise eframe quits without a word.
    options.run_and_return = cfg!(target_os = "windows");
    let result = eframe::run_native("NeatCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, shot, page, theme_override, menu_override)))));
    #[cfg(target_os = "windows")]
    if let (Err(e), false) = (&result, screenshot) {
        say_it_cannot_open(e);
    }
    result
}
