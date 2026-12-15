//! Printable Hardware, Battery & Storage Reports generated from clean studio templates
//! (exports a print-ready HTML report or Markdown summary to Desktop and opens it).

use crate::fsutil::{human_bytes, human_duration};
use crate::monitor::Snapshot;
use crate::state::BatterySample;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    FullHealth,
    BatteryLifetime,
    StorageSsd,
}

impl ReportKind {
    pub fn label(self) -> &'static str {
        match self {
            ReportKind::FullHealth => "Full System & Health Report",
            ReportKind::BatteryLifetime => "Battery Lifetime & Health Report",
            ReportKind::StorageSsd => "Storage & SSD Wear Report",
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            ReportKind::FullHealth => "System-Health",
            ReportKind::BatteryLifetime => "Battery-Health",
            ReportKind::StorageSsd => "Storage-SSD",
        }
    }
}

/// Queries NVMe lifetime read/write totals (bytes) via `smartctl` if available on macOS/Linux.
pub fn query_ssd_smart_totals() -> (Option<u64>, Option<u64>) {
    for bin in ["/opt/homebrew/bin/smartctl", "/usr/local/bin/smartctl", "smartctl"] {
        if let Some(out) = crate::fsutil::run(bin, &["-a", "-j", "/dev/disk0"]) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) {
                let nvme = &v["nvme_smart_health_information_log"];
                let du_r = nvme["data_units_read"].as_u64();
                let du_w = nvme["data_units_written"].as_u64();
                // NVMe data unit = 1000 * 512 bytes = 512,000 bytes
                if du_r.is_some() || du_w.is_some() {
                    return (du_r.map(|u| u.saturating_mul(512_000)), du_w.map(|u| u.saturating_mul(512_000)));
                }
            }
        }
    }
    (None, None)
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn render_html_report(kind: ReportKind, s: &Snapshot, bat_hist: &[BatterySample]) -> String {
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let mut sections = String::new();

    if matches!(kind, ReportKind::FullHealth) {
        sections.push_str(&format!(
            r#"<section><h2>System Overview</h2><table>
            <tr><th>Processor</th><td>{} ({} P-cores · {} E-cores)</td></tr>
            <tr><th>Graphics</th><td>{} {}</td></tr>
            <tr><th>Memory</th><td>{} used of {} ({:.0}% · Pressure: {})</td></tr>
            <tr><th>CPU / Load / Uptime</th><td>{:.0}% · Load {:.2} / {:.2} / {:.2} · Up {}</td></tr>
            </table></section>"#,
            esc_html(&s.cpu_name),
            s.p_cores,
            s.e_cores,
            esc_html(&s.gpu_name),
            esc_html(&s.gpu_cores),
            human_bytes(s.mem_used),
            human_bytes(s.mem_total),
            s.mem_pct(),
            s.pressure_name(),
            s.cpu,
            s.load[0],
            s.load[1],
            s.load[2],
            human_duration(s.uptime),
        ));
    }

    if matches!(kind, ReportKind::FullHealth | ReportKind::BatteryLifetime) {
        let b = &s.battery;
        if b.present {
            let mut rows = String::new();
            for sm in bat_hist.iter().rev().take(15) {
                let dt = chrono::DateTime::from_timestamp(sm.ts, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default();
                rows.push_str(&format!(
                    "<tr><td>{dt}</td><td>{:.1}%</td><td>{}</td><td>{} / {} mAh</td></tr>",
                    sm.health_pct, sm.cycles, sm.max_mah, sm.design_mah
                ));
            }
            sections.push_str(&format!(
                r#"<section><h2>Battery Health &amp; Lifetime</h2><table>
                <tr><th>Status</th><td>{} ({:.0}%)</td></tr>
                <tr><th>Condition &amp; Health</th><td>{} · {:.1}% of design capacity</td></tr>
                <tr><th>Capacity</th><td>{:.0} mAh current · {:.0} mAh full · {:.0} mAh design</td></tr>
                <tr><th>Charge Cycles</th><td>{}</td></tr>
                <tr><th>Power &amp; Temp</th><td>{:.2} V · {:.2} A · {:.1} W · {:.1} °C</td></tr>
                </table>{}
                </section>"#,
                b.status(),
                b.percent,
                b.condition(),
                b.health_pct,
                b.current_mah,
                b.max_mah,
                b.design_mah,
                b.cycles,
                b.voltage,
                b.amps,
                b.watts,
                b.temp_c,
                if rows.is_empty() {
                    String::new()
                } else {
                    format!("<h3>Recorded Capacity History</h3><table><tr><th>Date</th><th>Health</th><th>Cycles</th><th>Full / Design</th></tr>{rows}</table>")
                }
            ));
        } else {
            sections.push_str("<section><h2>Battery</h2><p>Desktop Mac (AC Power — no internal battery installed).</p></section>");
        }
    }

    if matches!(kind, ReportKind::FullHealth | ReportKind::StorageSsd) {
        let mut vols = String::new();
        for d in &s.disks {
            let used = d.total.saturating_sub(d.free);
            vols.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc_html(&d.name),
                esc_html(&d.mount),
                human_bytes(used),
                human_bytes(d.free),
                human_bytes(d.total)
            ));
        }
        let mut phys = String::new();
        for p in &s.phys {
            phys.push_str(&format!(
                "<tr><td>{} ({})</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc_html(&p.name),
                esc_html(&p.id),
                esc_html(&p.size),
                esc_html(&p.protocol),
                esc_html(&p.smart)
            ));
        }
        let life_r = s.ssd_lifetime_read.map(human_bytes).unwrap_or_else(|| "Install smartmontools (brew install smartmontools) for NVMe lifetime SMART totals".into());
        let life_w = s.ssd_lifetime_write.map(human_bytes).unwrap_or_else(|| "—".into());
        sections.push_str(&format!(
            r#"<section><h2>Storage &amp; SSD Read/Write Totals</h2>
            <table>
            <tr><th>Session Total Read / Written</th><td>{} read · {} written</td></tr>
            <tr><th>SSD Lifetime Read / Written (SMART)</th><td>{} / {}</td></tr>
            </table>
            <h3>Mounted Volumes</h3>
            <table><tr><th>Volume</th><th>Mount</th><th>Used</th><th>Free</th><th>Total</th></tr>{vols}</table>
            <h3>Physical Drives (S.M.A.R.T.)</h3>
            <table><tr><th>Drive</th><th>Size</th><th>Bus</th><th>S.M.A.R.T.</th></tr>{phys}</table>
            </section>"#,
            human_bytes(s.session_disk_read),
            human_bytes(s.session_disk_write),
            esc_html(&life_r),
            esc_html(&life_w),
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<title>NeatCraft — {}</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif; color: #181818; background: #f4f5f7; margin: 0; padding: 32px; }}
  .sheet {{ max-width: 820px; margin: 0 auto; background: #fff; border: 1px solid #d8dce2; border-radius: 8px; padding: 32px 36px; }}
  header {{ display: flex; justify-content: space-between; align-items: baseline; border-bottom: 2px solid #378ef0; padding-bottom: 12px; margin-bottom: 22px; }}
  h1 {{ font-size: 22px; margin: 0; }}
  .meta {{ color: #666; font-size: 13px; }}
  h2 {{ font-size: 15px; text-transform: uppercase; letter-spacing: 0.05em; color: #378ef0; margin: 22px 0 8px; }}
  h3 {{ font-size: 13px; color: #444; margin: 14px 0 6px; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; margin-bottom: 10px; }}
  th, td {{ text-align: left; padding: 7px 10px; border-bottom: 1px solid #e6e8ec; }}
  th {{ color: #555; font-weight: 600; background: #f8f9fb; }}
  .actions {{ margin-top: 20px; text-align: right; }}
  button {{ background: #378ef0; color: #fff; border: none; border-radius: 5px; padding: 8px 16px; font-size: 13px; cursor: pointer; }}
  @media print {{ body {{ background: #fff; padding: 0; }} .sheet {{ border: none; padding: 0; }} .actions {{ display: none; }} }}
</style>
</head>
<body>
<div class="sheet">
  <header>
    <h1>NeatCraft · {}</h1>
    <div class="meta">Generated {}</div>
  </header>
  {}
  <div class="actions"><button onclick="window.print()">Print / Save as PDF</button></div>
</div>
</body>
</html>"#,
        kind.label(),
        kind.label(),
        now,
        sections
    )
}

pub fn save_and_open_report(kind: ReportKind, s: &Snapshot, bat_hist: &[BatterySample]) -> Result<PathBuf, String> {
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    let dir = crate::fsutil::hp("Desktop");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("NeatCraft-{}-{stamp}.html", kind.slug()));
    let html = render_html_report(kind, s, bat_hist);
    std::fs::write(&path, html).map_err(|e| format!("Could not write report: {e}"))?;
    crate::fsutil::open_path(&path);
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_report_contains_expected_sections() {
        let mut s = Snapshot::default();
        s.cpu_name = "Apple M2 Ultra".into();
        s.session_disk_read = 1_500_000_000;
        let html = render_html_report(ReportKind::FullHealth, &s, &[]);
        assert!(html.contains("Apple M2 Ultra"));
        assert!(html.contains("Storage &amp; SSD Read/Write Totals"));
        assert!(html.contains("window.print()"));
    }
}
