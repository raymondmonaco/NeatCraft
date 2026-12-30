//! Temporary: runs the real scans on a build machine and prints what they find.
use crate::scan::*;
use crate::tools::ToolId;
use std::time::{Duration, Instant};

fn wait(job: &Shared, secs: u64) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        if job.lock().unwrap().done {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn scan_now(t: ToolId) -> Option<ScanOutput> {
    let job = spawn_scan(t, ScanParams { root: None, malware_mode: 0, quick: false });
    if !wait(&job, 240) {
        println!("!! {} did not finish in 240 s, status: {}", t.key(), job.lock().unwrap().status);
        return None;
    }
    let out = job.lock().unwrap().scan.take();
    out
}

#[test]
#[ignore]
fn temp_scans() {
    for t in ToolId::available().filter(|t| !t.has_own_screen()) {
        let at = Instant::now();
        let Some(out) = scan_now(t) else { continue };
        println!("\n== {} ({}) {} items, {} selected, {} bytes, {:.1}s, message: {:?}", t.name(), t.key(), out.count(), out.selected_count(), out.total(), at.elapsed().as_secs_f32(), out.message);
        for g in &out.groups {
            println!("  [{}] {} items, {} bytes", g.name, g.items.len(), g.size());
            for i in g.items.iter().take(6) {
                println!("     {} {} | {} | {} | warn {:?}", if i.selected { "x" } else { "-" }, i.label, i.detail, i.size, i.warn);
            }
        }
    }
}

/// Cleans only things the workflow planted, plus the bin, on a throwaway machine.
#[test]
#[ignore]
fn temp_cleans() {
    let mut bad = vec![];
    for (t, want) in [(ToolId::Trash, if cfg!(target_os = "macos") { "trash on this mac" } else { "" }), (ToolId::LoginItems, "nctest"), (ToolId::Junk, "nctest"), (ToolId::Maintenance, "dns")] {
        let Some(out) = scan_now(t) else { bad.push(t.key()); continue };
        if cfg!(target_os = "macos") && t == ToolId::Maintenance {
            continue; // asks for a password, which nobody can type here
        }
        let picks: Vec<Item> = out.groups.into_iter().flat_map(|g| g.items).filter(|i| i.label.to_lowercase().contains(want)).collect();
        println!("== {}: cleaning {:?}", t.key(), picks.iter().map(|i| (&i.label, &i.action)).collect::<Vec<_>>());
        if picks.is_empty() {
            println!("!! {}: planted item not found", t.key());
            bad.push(t.key());
            continue;
        }
        let job = spawn_clean(picks);
        if !wait(&job, 120) {
            println!("!! {}: cleaning did not finish", t.key());
            bad.push(t.key());
            continue;
        }
        let c = job.lock().unwrap().clean.take().unwrap();
        println!("   items {} bytes {} errors {:?}", c.items, c.bytes, c.errors);
        if !c.errors.is_empty() {
            bad.push(t.key());
        }
        let left = scan_now(t).map(|o| o.groups.into_iter().flat_map(|g| g.items).filter(|i| i.label.to_lowercase().contains(want)).count());
        println!("   still listed afterwards: {left:?}");
    }
    assert!(bad.is_empty(), "failed: {bad:?}");
}
