//! Browser Care: list open tabs in Chrome-family browsers and Safari, find duplicates and
//! piles of tabs from the same site, and close the ones you pick (through AppleScript).

use crate::fsutil;
use crate::scan::*;
use std::collections::HashMap;

const CHROMIUM: &[&str] = &["Google Chrome", "Brave Browser", "Microsoft Edge", "Vivaldi", "Chromium"];
pub const PILE_MIN: usize = 5;

#[derive(Clone, Debug)]
struct Tab {
    browser: String,
    window: String,
    id: String,
    index: usize,
    title: String,
    url: String,
}

fn running(app: &str) -> bool {
    fsutil::osascript(&format!("application \"{app}\" is running")).map(|s| s.trim() == "true").unwrap_or(false)
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

const SEP: &str = "\u{1f}";

fn chromium_tabs(app: &str) -> Vec<Tab> {
    let script = format!(
        r#"set out to ""
tell application "{app}"
  repeat with w in windows
    set wid to id of w
    set i to 0
    repeat with t in tabs of w
      set i to i + 1
      set out to out & wid & "{SEP}" & (id of t) & "{SEP}" & i & "{SEP}" & (title of t) & "{SEP}" & (URL of t) & linefeed
    end repeat
  end repeat
end tell
return out"#
    );
    parse(app, &fsutil::osascript(&script).unwrap_or_default())
}

fn safari_tabs() -> Vec<Tab> {
    let script = format!(
        r#"set out to ""
tell application "Safari"
  repeat with w in windows
    set wid to id of w
    set i to 0
    repeat with t in tabs of w
      set i to i + 1
      set out to out & wid & "{SEP}" & i & "{SEP}" & i & "{SEP}" & (name of t) & "{SEP}" & (URL of t) & linefeed
    end repeat
  end repeat
end tell
return out"#
    );
    parse("Safari", &fsutil::osascript(&script).unwrap_or_default())
}

fn parse(app: &str, out: &str) -> Vec<Tab> {
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(SEP).collect();
            (f.len() >= 5).then(|| Tab {
                browser: app.to_string(),
                window: f[0].to_string(),
                id: f[1].to_string(),
                index: f[2].parse().unwrap_or(0),
                title: f[3].to_string(),
                url: f[4..].join(SEP),
            })
        })
        .collect()
}

fn domain(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("").trim_start_matches("www.").to_string()
}

fn close_action(t: &Tab) -> Action {
    if t.browser == "Safari" {
        Action::AppleScript(format!("tell application \"Safari\" to close tab {} of (first window whose id is {})", t.index, t.window))
    } else {
        Action::AppleScript(format!(
            "tell application \"{}\" to close (first tab of (first window whose id is {}) whose id is {})",
            esc(&t.browser),
            t.window,
            t.id
        ))
    }
}

fn item(t: &Tab, selected: bool, note: Option<&str>) -> Item {
    let mut it = Item::task(if t.title.is_empty() { &t.url } else { &t.title }, &format!("{} · {}", t.browser, t.url), close_action(t), selected, "");
    it.warn = note.map(|s| s.to_string());
    it
}

pub fn scan(job: &Shared) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut tabs: Vec<Tab> = vec![];
    let mut seen_browsers = vec![];
    for (i, app) in CHROMIUM.iter().enumerate() {
        set(job, 0.1 + 0.15 * i as f32, &format!("Asking {app} for its tabs…"));
        if running(app) {
            seen_browsers.push(app.to_string());
            tabs.extend(chromium_tabs(app));
        }
    }
    set(job, 0.85, "Asking Safari for its tabs…");
    if running("Safari") {
        seen_browsers.push("Safari".into());
        tabs.extend(safari_tabs());
    }
    out.examined = tabs.len() as u64;
    if seen_browsers.is_empty() {
        out.message = Some("Open Chrome, Brave, Edge, Vivaldi or Safari, then scan again. NeatCraft asks once for permission to read their tabs.".into());
        return out;
    }
    if tabs.is_empty() {
        out.message = Some("No tabs found. If a browser is open, allow NeatCraft to control it in System Settings › Privacy & Security › Automation.".into());
        return out;
    }
    // Duplicates: same address open more than once (the first stays open). Safari tabs are
    // closed by position, so they're listed last-first within a window.
    let mut by_url: HashMap<String, Vec<&Tab>> = HashMap::new();
    for t in &tabs {
        by_url.entry(t.url.clone()).or_default().push(t);
    }
    let mut dup = Group::new("Duplicate Tabs", "The same page open more than once. The first copy stays open.");
    let mut dup_keys: Vec<(String, String)> = vec![];
    for (_, list) in by_url.iter().filter(|(_, v)| v.len() > 1) {
        for t in list.iter().skip(1) {
            dup_keys.push((t.window.clone(), t.id.clone()));
        }
    }
    let mut dup_tabs: Vec<&Tab> = tabs.iter().filter(|t| dup_keys.contains(&(t.window.clone(), t.id.clone()))).collect();
    dup_tabs.sort_by(|a, b| a.window.cmp(&b.window).then(b.index.cmp(&a.index)));
    for t in dup_tabs {
        dup.items.push(item(t, true, Some("Duplicate")));
    }
    if !dup.items.is_empty() {
        dup.open = true;
        out.groups.push(dup);
    }
    // Piles: many tabs from one site
    let mut by_site: HashMap<String, Vec<&Tab>> = HashMap::new();
    for t in tabs.iter().filter(|t| !dup_keys.contains(&(t.window.clone(), t.id.clone()))) {
        by_site.entry(domain(&t.url)).or_default().push(t);
    }
    let mut sites: Vec<_> = by_site.into_iter().collect();
    sites.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    let mut others = Group::new("Other Open Tabs", "Everything else that's open.");
    for (site, mut list) in sites {
        list.sort_by(|a, b| a.window.cmp(&b.window).then(b.index.cmp(&a.index)));
        if list.len() >= PILE_MIN && !site.is_empty() {
            let mut g = Group::new(&format!("{} tabs from {}", list.len(), site), "Lots of tabs from one site. Select the ones you're done with.");
            for t in list {
                g.items.push(item(t, false, None));
            }
            out.groups.push(g);
        } else {
            for t in list {
                others.items.push(item(t, false, None));
            }
        }
    }
    if !others.items.is_empty() {
        out.groups.push(others);
    }
    out.message = Some(format!("{} tabs open in {}.", tabs.len(), seen_browsers.join(", ")));
    out
}
