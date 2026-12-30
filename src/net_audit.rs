//! Network Guard (Live Outgoing Connection Auditor & Watchlist):
//! Inspects live TCP/UDP connections via `lsof -i -n -P`, enriches processes with
//! executable path, parent PID, macOS code-signature authority (`codesign -dv`),
//! SHA-256 hash for one-click VirusTotal lookup, and local allow/block watchlist alerts.

use crate::state::NetRule;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct ConnRow {
    pub pid: u32,
    pub process: String,
    pub proto: String,
    pub local: String,
    pub remote: String,
    pub state: String,
}

#[derive(Clone, Debug, Default)]
pub struct ProcDetails {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub parent_info: String,
    pub code_signature: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Default)]
pub struct NetAuditSnapshot {
    pub loading: bool,
    pub connections: Vec<ConnRow>,
    pub selected_details: Option<ProcDetails>,
    pub status: String,
}

pub type SharedNetAudit = Arc<Mutex<NetAuditSnapshot>>;

pub struct NetGuardState {
    pub data: SharedNetAudit,
    pub filter: String,
    pub only_established: bool,
    pub new_rule_pattern: String,
    pub new_rule_allow: bool,
    pub new_rule_note: String,
    pub selected_pid: Option<u32>,
    pub last_refresh: std::time::Instant,
}

impl Default for NetGuardState {
    fn default() -> Self {
        Self {
            data: Arc::new(Mutex::new(NetAuditSnapshot::default())),
            filter: String::new(),
            only_established: false,
            new_rule_pattern: String::new(),
            new_rule_allow: true,
            new_rule_note: String::new(),
            selected_pid: None,
            last_refresh: std::time::Instant::now() - std::time::Duration::from_secs(60),
        }
    }
}

pub fn parse_lsof_line(line: &str) -> Option<ConnRow> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 9 || parts[0] == "COMMAND" {
        return None;
    }
    let process = parts[0].replace("\\x20", " ");
    let pid: u32 = parts[1].parse().ok()?;
    let proto = parts[7].to_string();
    let rest = parts[8..].join(" ");
    let (addr_part, state) = if let Some((a, s)) = rest.rsplit_once('(') {
        (a.trim(), s.trim_end_matches(')').to_string())
    } else {
        (rest.as_str(), String::new())
    };
    let (local, remote) = if let Some((l, r)) = addr_part.split_once("->") {
        (l.trim().to_string(), r.trim().to_string())
    } else {
        (addr_part.to_string(), "*".to_string())
    };
    Some(ConnRow { pid, process, proto, local, remote, state })
}

pub fn spawn_refresh(shared: SharedNetAudit) {
    if let Ok(mut g) = shared.lock() {
        if g.loading {
            return;
        }
        g.loading = true;
    }
    std::thread::spawn(move || {
        let mut rows = Vec::new();
        #[cfg(target_os = "macos")]
        if let Some(out) = crate::fsutil::run("lsof", &["-i", "-n", "-P"]) {
            for line in out.lines().skip(1) {
                if let Some(r) = parse_lsof_line(line) {
                    rows.push(r);
                }
            }
        }
        #[cfg(target_os = "windows")]
        if let Some(out) = crate::fsutil::run("netstat", &["-ano"]) {
            for line in out.lines() {
                let p: Vec<&str> = line.split_whitespace().collect();
                if p.len() >= 5 && (p[0] == "TCP" || p[0] == "UDP") {
                    let pid: u32 = p.last().and_then(|x| x.parse().ok()).unwrap_or(0);
                    let state = if p[0] == "TCP" { p[3].to_string() } else { "UDP".into() };
                    rows.push(ConnRow {
                        pid,
                        process: format!("PID {pid}"),
                        proto: p[0].to_string(),
                        local: p[1].to_string(),
                        remote: p[2].to_string(),
                        state,
                    });
                }
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(out) = crate::fsutil::run("ss", &["-tunap"]) {
            for line in out.lines().skip(1) {
                let p: Vec<&str> = line.split_whitespace().collect();
                if p.len() >= 6 {
                    let proc_field = p.get(6).copied().unwrap_or("");
                    let proc_name = proc_field.split('"').nth(1).unwrap_or("socket").to_string();
                    let pid: u32 = proc_field
                        .split("pid=")
                        .nth(1)
                        .and_then(|s| s.split([',', ')']).next())
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    rows.push(ConnRow {
                        pid,
                        process: proc_name,
                        proto: p[0].to_uppercase(),
                        local: p[4].to_string(),
                        remote: p[5].to_string(),
                        state: if p[1] == "ESTAB" { "ESTABLISHED".into() } else { p[1].to_string() },
                    });
                }
            }
        }
        // Sort established external connections first
        rows.sort_by(|a, b| {
            let ea = a.state == "ESTABLISHED";
            let eb = b.state == "ESTABLISHED";
            eb.cmp(&ea).then_with(|| a.process.to_lowercase().cmp(&b.process.to_lowercase()))
        });
        if let Ok(mut g) = shared.lock() {
            g.connections = rows;
            g.loading = false;
            g.status = format!("{} active sockets", g.connections.len());
        }
    });
}

pub fn spawn_inspect_pid(shared: SharedNetAudit, pid: u32, name: String) {
    std::thread::spawn(move || {
        let mut det = ProcDetails {
            pid,
            name: name.clone(),
            ..Default::default()
        };
        if let Some(ps) = crate::fsutil::run("ps", &["-o", "ppid=,comm=", "-p", &pid.to_string()]) {
            let line = ps.trim();
            if let Some((ppid, comm)) = line.split_once(' ') {
                let ppid = ppid.trim();
                let parent_name = crate::fsutil::run("ps", &["-o", "comm=", "-p", ppid])
                    .map(|s| PathBuf::from(s.trim()).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())
                    .unwrap_or_default();
                det.parent_info = format!("PID {ppid} ({parent_name})");
                det.exe_path = comm.trim().to_string();
            }
        }
        #[cfg(target_os = "windows")]
        if let Some(out) = crate::fsutil::run(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                &format!("$p=Get-Process -Id {pid} -ErrorAction SilentlyContinue; if($p){{ $s=Get-AuthenticodeSignature $p.Path -ErrorAction SilentlyContinue; Write-Output \"$($p.Name)||$($p.Path)||$($s.Status)\" }}"),
            ],
        ) {
            let p: Vec<&str> = out.trim().split("||").collect();
            if p.len() >= 3 {
                det.name = p[0].to_string();
                det.exe_path = p[1].to_string();
                det.code_signature = format!("Authenticode: {}", p[2]);
            }
            if !det.exe_path.is_empty() {
                if let Ok(bytes) = std::fs::read(&det.exe_path) {
                    let mut h = Sha256::new();
                    h.update(&bytes);
                    det.sha256 = format!("{:x}", h.finalize());
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) {
                det.exe_path = exe.to_string_lossy().to_string();
                if let Ok(bytes) = std::fs::read(&exe) {
                    let mut h = Sha256::new();
                    h.update(&bytes);
                    det.sha256 = format!("{:x}", h.finalize());
                }
            }
            if let Ok(st) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
                if let Some(pp) = st.lines().find(|l| l.starts_with("PPid:")).and_then(|l| l.split_whitespace().nth(1)) {
                    det.parent_info = format!("PPID {pp}");
                }
            }
            det.code_signature = "Programs here aren't signed. Compare the SHA-256 below instead.".into();
        }
        #[cfg(target_os = "macos")]
        if !det.exe_path.is_empty() && PathBuf::from(&det.exe_path).exists() {
            if let Ok(out) = crate::fsutil::command("codesign").args(["-dv", "--verbose=2", &det.exe_path]).output() {
                let txt = String::from_utf8_lossy(&out.stderr);
                let mut auths = Vec::new();
                let mut ident = String::new();
                for l in txt.lines() {
                    if let Some(r) = l.strip_prefix("Identifier=") {
                        ident = r.trim().to_string();
                    }
                    if let Some(r) = l.strip_prefix("Authority=") {
                        auths.push(r.trim().to_string());
                    }
                }
                det.code_signature = if !auths.is_empty() {
                    format!("Signed ({}) · {}", auths[0], ident)
                } else if txt.contains("not signed") {
                    "Unsigned binary".into()
                } else {
                    "Ad-hoc / Apple system binary".into()
                };
            }
            if let Ok(bytes) = std::fs::read(&det.exe_path) {
                let mut h = Sha256::new();
                h.update(&bytes);
                det.sha256 = format!("{:x}", h.finalize());
            }
        }
        if let Ok(mut g) = shared.lock() {
            g.selected_details = Some(det);
        }
    });
}

/// Evaluates whether a connection matches a user allow/block watchlist rule.
pub fn match_rule<'a>(row: &ConnRow, rules: &'a [NetRule], now: i64) -> Option<&'a NetRule> {
    let proc_l = row.process.to_lowercase();
    let rem_l = row.remote.to_lowercase();
    for r in rules {
        if let Some(exp) = r.expires_ts {
            if now > exp {
                continue;
            }
        }
        let pat = r.pattern.trim().to_lowercase();
        if pat.is_empty() {
            continue;
        }
        if proc_l.contains(&pat) || rem_l.contains(&pat) {
            return Some(r);
        }
    }
    None
}

/// Counts connections per process for summary cards.
pub fn top_talkers(rows: &[ConnRow]) -> Vec<(String, usize)> {
    let mut map: HashMap<String, usize> = HashMap::new();
    for r in rows {
        if r.state == "ESTABLISHED" {
            *map.entry(r.process.clone()).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(5);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lsof_tcp_line_and_matches_rules() {
        let line = "Google\\x20Chrome 1234 ray 42u IPv4 0x1234 0t0 TCP 192.168.1.10:51234->142.250.72.14:443 (ESTABLISHED)";
        let row = parse_lsof_line(line).expect("should parse");
        assert_eq!(row.process, "Google Chrome");
        assert_eq!(row.pid, 1234);
        assert_eq!(row.remote, "142.250.72.14:443");
        assert_eq!(row.state, "ESTABLISHED");
        let rules = vec![NetRule { id: 1, pattern: "142.250".into(), allow: true, note: "Google".into(), expires_ts: None }];
        assert!(match_rule(&row, &rules, 1000).is_some());
    }
}
