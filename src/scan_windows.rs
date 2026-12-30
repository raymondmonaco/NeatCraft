//! Scanners for Windows: AppData, the Recycle Bin, startup apps, services, and winget.
//!
//! Lists come from PowerShell as JSON. The readers are plain functions so they can be tested
//! on any system.

use crate::fsutil::{self, hp};
use crate::scan::*;
use crate::tools::ToolId;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Handles a tool the Windows way. `None` means the shared scanner already fits.
pub fn scan(job: &Shared, tool: ToolId, _params: &ScanParams) -> Option<ScanOutput> {
    Some(match tool {
        ToolId::Junk => scan_junk(job),
        ToolId::Trash => scan_recycle_bin(job),
        ToolId::LoginItems => scan_startup(job),
        ToolId::BackgroundItems => scan_services(job),
        ToolId::Uninstaller => scan_apps(job),
        ToolId::Updater => scan_updates(job),
        _ => return None,
    })
}

/// Quotes a value for PowerShell. Curly quotes end a string there too.
fn q(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Runs a script that fills `$o` with objects and returns them.
fn list(script: &str) -> Vec<Value> {
    let out = fsutil::powershell(&format!("$ErrorActionPreference='SilentlyContinue'; $o=@(); {script}; ConvertTo-Json -InputObject @($o) -Compress; exit 0"));
    parse_list(&out.unwrap_or_default())
}

fn parse_list(json: &str) -> Vec<Value> {
    match serde_json::from_str(json.trim().trim_start_matches('\u{feff}')) {
        Ok(Value::Array(v)) => v,
        Ok(v @ Value::Object(_)) => vec![v],
        _ => vec![],
    }
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn finish(groups: Vec<Group>, message: Option<String>) -> ScanOutput {
    let mut out = ScanOutput { groups, examined: 0, message };
    out.groups.retain(|g| !g.items.is_empty());
    out.examined = out.count() as u64;
    out
}

// ---------------------------------------------------------------- junk

fn scan_junk(job: &Shared) -> ScanOutput {
    set(job, 0.05, "Looking at app caches…");
    let mut caches = Group::new("App Caches", "Temporary data apps rebuild when needed. Files an open app is using are skipped.");
    for (name, rel) in crate::platform::Os::Windows.chromium_browsers() {
        for e in fs::read_dir(hp(rel)).into_iter().flatten().flatten() {
            for sub in ["Cache", "Code Cache", "GPUCache"] {
                if let Some(mut it) = sized_item(e.path().join(sub), Action::Delete, true, "") {
                    it.label = format!("{name} {} · {}", sub.to_lowercase(), e.file_name().to_string_lossy());
                    caches.items.push(it);
                }
            }
        }
    }
    for e in fs::read_dir(hp("AppData/Local/Mozilla/Firefox/Profiles")).into_iter().flatten().flatten() {
        caches.items.extend(sized_item(e.path().join("cache2"), Action::Delete, true, "Firefox cache"));
    }
    for (label, rel) in [
        ("Discord cache", "AppData/Roaming/discord/Cache"),
        ("Slack cache", "AppData/Roaming/Slack/Cache"),
        ("Visual Studio Code cache", "AppData/Roaming/Code/Cache"),
        ("Visual Studio Code old builds", "AppData/Roaming/Code/CachedData"),
        ("Spotify cache", "AppData/Local/Spotify/Data"),
        ("Web cache used by apps", "AppData/Local/Microsoft/Windows/INetCache/IE"),
        ("DirectX shader cache", "AppData/Local/D3DSCache"),
        ("NVIDIA shader cache", "AppData/Local/NVIDIA/DXCache"),
        ("AMD shader cache", "AppData/Local/AMD/DxCache"),
    ] {
        caches.items.extend(sized_item(hp(rel), Action::Delete, true, label));
    }
    caches.items.sort_by(|a, b| b.size.cmp(&a.size));

    set(job, 0.4, "Looking for error reports…");
    let mut reports = Group::new("Error Reports", "Crash dumps and Windows Error Reporting files.");
    for (label, rel) in [
        ("App crash dumps", "AppData/Local/CrashDumps"),
        ("Archived error reports", "AppData/Local/Microsoft/Windows/WER/ReportArchive"),
        ("Queued error reports", "AppData/Local/Microsoft/Windows/WER/ReportQueue"),
    ] {
        reports.items.extend(sized_item(hp(rel), Action::EmptyContents, true, label));
    }

    set(job, 0.55, "Looking for temporary files…");
    let temp = temporary_files();
    let broken = broken_downloads();

    set(job, 0.8, "Looking at Windows files…");
    let mut system = Group::new("Windows Files", "Shared temporary files and update downloads (needs administrator).");
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let update = Path::new(&windir).join("SoftwareDistribution").join("Download");
    let clear = |p: &Path| format!("Get-ChildItem -LiteralPath {} -Force | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue", q(&p.display().to_string()));
    let stop_clear_start = format!("Stop-Service wuauserv -Force; {}; Start-Service wuauserv", clear(&update));
    system.items.extend(sized_item(update, Action::Admin(stop_clear_start), false, "Windows Update downloads"));
    let shared_temp = Path::new(&windir).join("Temp");
    let action = Action::Admin(clear(&shared_temp));
    system.items.extend(sized_item(shared_temp, action, false, "Windows temporary files"));
    finish(vec![caches, reports, temp, broken, system], None)
}

// ---------------------------------------------------------------- Recycle Bin

fn parse_bin(out: &str) -> Option<(u64, u64)> {
    let (n, b) = out.trim().split_once('|')?;
    Some((n.trim().parse().ok()?, b.trim().parse::<f64>().ok()? as u64))
}

fn scan_recycle_bin(job: &Shared) -> ScanOutput {
    set(job, 0.3, "Measuring your Recycle Bin…");
    let out = fsutil::powershell("$n=0; [double]$b=0; foreach($i in (New-Object -ComObject Shell.Application).NameSpace(10).Items()){ $n++; $b+=[double]$i.ExtendedProperty('Size') }; Write-Output ('{0}|{1:0}' -f $n,$b)");
    let mut g = Group::new("Recycle Bin", "Everything you deleted, on every drive.");
    let message = match out.ok().and_then(|s| parse_bin(&s)) {
        Some((0, _)) => Some("Your Recycle Bin is already empty.".to_string()),
        Some((n, bytes)) => {
            let mut it = Item::task("Recycle Bin", &format!("{n} items"), Action::Shell("Clear-RecycleBin -Force -ErrorAction Stop".into()), true, "");
            it.size = bytes;
            g.items.push(it);
            None
        }
        None => Some("Windows didn't answer. Try again in a moment.".to_string()),
    };
    finish(vec![g], message)
}

// ---------------------------------------------------------------- startup

const APPROVED: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

/// Startup apps that are switched on. `hive` and `list` name the place where Task Manager
/// records that one is off: a value whose first byte is odd.
fn startup_entries() -> Vec<Value> {
    list(&format!(
        r"function On($h,$l,$n) {{ $k=Get-Item -LiteralPath ($h+':\{APPROVED}\'+$l); if($k){{ $v=$k.GetValue($n); if($v -and ($v[0] -band 1)){{ return $false }} }}; return $true }}
foreach($r in @(@('HKCU','SOFTWARE\Microsoft\Windows\CurrentVersion\Run','Run'),@('HKLM','SOFTWARE\Microsoft\Windows\CurrentVersion\Run','Run'),@('HKLM','SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run','Run32'))) {{
  $k=Get-Item -LiteralPath ($r[0]+':\'+$r[1])
  if($k){{ foreach($n in $k.GetValueNames()){{ if($n -and (On $r[0] $r[2] $n)){{ $o+=[pscustomobject]@{{name=$n;label=$n;cmd=[string]$k.GetValue($n);hive=$r[0];list=$r[2]}} }} }} }}
}}
$sh=New-Object -ComObject WScript.Shell
foreach($d in @(@('HKCU','Startup'),@('HKLM','CommonStartup'))) {{
  foreach($f in Get-ChildItem -LiteralPath ([Environment]::GetFolderPath($d[1])) -File){{ if($f.Name -ne 'desktop.ini' -and (On $d[0] 'StartupFolder' $f.Name)){{
    $c=$f.FullName; if($f.Extension -eq '.lnk'){{ $c=[char]34+$sh.CreateShortcut($f.FullName).TargetPath+[char]34 }}
    $o+=[pscustomobject]@{{name=$f.Name;label=$f.BaseName;cmd=$c;hive=$d[0];list='StartupFolder'}} }} }}
}}"
    ))
}

/// The program at the start of a Windows command line.
fn command_program(cmd: &str) -> String {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_string();
    }
    match cmd.to_lowercase().find(".exe") {
        Some(i) => cmd[..i + 4].to_string(),
        None => cmd.split_whitespace().next().unwrap_or("").to_string(),
    }
}

/// Fills in `%NAME%` variables.
fn expand(s: &str) -> String {
    let parts: Vec<&str> = s.split('%').collect();
    let mut out = parts[0].to_string();
    let mut i = 1;
    while i < parts.len() {
        match (i + 1 < parts.len()).then(|| std::env::var(parts[i]).ok()).flatten() {
            Some(v) => {
                out.push_str(&v);
                out.push_str(parts[i + 1]);
                i += 2;
            }
            None => {
                out.push('%');
                out.push_str(parts[i]);
                i += 1;
            }
        }
    }
    out
}

/// Programs that start by themselves, for the malware scan.
pub fn startup_programs() -> Vec<PathBuf> {
    startup_entries().iter().map(|e| PathBuf::from(expand(&command_program(text(e, "cmd"))))).filter(|p| p.is_absolute()).collect()
}

/// Switches a startup app off the way Task Manager does, so it can be switched back on there.
fn turn_off_startup(e: &Value) -> Action {
    let key = q(&format!("{}:\\{APPROVED}\\{}", text(e, "hive"), text(e, "list")));
    let script = format!(
        "if(!(Test-Path -LiteralPath {key})){{ New-Item -Path {key} -Force | Out-Null }}; New-ItemProperty -LiteralPath {key} -Name {} -PropertyType Binary -Value ([byte[]](3,0,0,0,0,0,0,0,0,0,0,0)) -Force -ErrorAction Stop | Out-Null",
        q(text(e, "name"))
    );
    if text(e, "hive") == "HKLM" { Action::Admin(script) } else { Action::Shell(script) }
}

fn scan_startup(job: &Shared) -> ScanOutput {
    set(job, 0.3, "Asking Windows for your startup apps…");
    let mut mine = Group::new("Startup Apps", "Apps that open when you sign in. Turn one back on any time in Task Manager › Startup apps.");
    let mut all = Group::new("Startup Apps for Everyone", "Set up for every account on this PC (needs administrator). Turn one back on in Task Manager › Startup apps.");
    for e in startup_entries() {
        let cmd = text(&e, "cmd");
        let program = expand(&command_program(cmd));
        let mut it = Item::task(text(&e, "label"), cmd, turn_off_startup(&e), false, "");
        let p = PathBuf::from(&program);
        if p.is_absolute() {
            if !p.exists() {
                it.warn = Some("App is missing".into());
                it.selected = true;
            }
            it.path = Some(p);
        }
        if text(&e, "hive") == "HKLM" { all.items.push(it) } else { mine.items.push(it) }
    }
    let message = (mine.items.is_empty() && all.items.is_empty()).then(|| "No startup apps are switched on.".to_string());
    finish(vec![mine, all], message)
}

fn scan_services(job: &Shared) -> ScanOutput {
    set(job, 0.15, "Looking at services apps added…");
    let mut services = Group::new("Services Apps Added", "Start with Windows. Turning one off stops it and sets it to start only when needed (needs administrator).");
    for s in list("$w=$env:SystemRoot; foreach($s in Get-CimInstance Win32_Service -Filter \"StartMode='Auto'\"){ if($s.PathName -and $s.PathName.Trim('\"') -notlike ($w+'\\*') -and $s.PathName -notlike '*\\Microsoft\\Windows Defender\\*'){ $o+=[pscustomobject]@{name=$s.Name;label=$s.DisplayName;cmd=$s.PathName;state=$s.State} } }") {
        let name = q(text(&s, "name"));
        let action = Action::Admin(format!("Stop-Service -Name {name} -Force -ErrorAction SilentlyContinue; Set-Service -Name {name} -StartupType Manual -ErrorAction Stop"));
        let mut it = Item::task(text(&s, "label"), &format!("{} · {}", text(&s, "state"), text(&s, "cmd")), action, false, "");
        it.path = Some(PathBuf::from(command_program(text(&s, "cmd")))).filter(|p| p.is_absolute());
        services.items.push(it);
    }
    set(job, 0.5, "Looking at scheduled tasks…");
    let mut tasks = Group::new("Scheduled Tasks Apps Added", "Run on a schedule. Turn one back on in Task Scheduler (needs administrator).");
    for t in list("foreach($t in Get-ScheduledTask){ if($t.TaskPath -notlike '\\Microsoft\\*' -and $t.State -ne 'Disabled'){ $o+=[pscustomobject]@{name=$t.TaskName;path=$t.TaskPath;cmd=[string]($t.Actions | Select-Object -First 1).Execute} } }") {
        let action = Action::Admin(format!("Disable-ScheduledTask -TaskName {} -TaskPath {} -ErrorAction Stop | Out-Null", q(text(&t, "name")), q(text(&t, "path"))));
        tasks.items.push(Item::task(text(&t, "name"), text(&t, "cmd"), action, false, ""));
    }
    set(job, 0.85, "Looking for busy background apps…");
    finish(vec![services, tasks, busy_processes()], None)
}

// ---------------------------------------------------------------- maintenance

/// Keys starting with `slow-` are never pre-selected.
pub const TASKS: &[TaskDef] = &[
    TaskDef { key: "dns", label: "Flush DNS Cache", detail: "Fixes websites that won't load after a network change.", admin: false },
    TaskDef { key: "optimize", label: "Optimize Drives", detail: "Trims SSDs and defragments hard disks, as Windows does on its own schedule.", admin: true },
    TaskDef { key: "search", label: "Restart Windows Search", detail: "Helps when Start or File Explorer can't find files.", admin: true },
    TaskDef { key: "slow-components", label: "Clean Up Old Windows Components", detail: "Removes replaced update files. Can take 10 minutes or more.", admin: true },
    TaskDef { key: "slow-repair", label: "Repair System Files", detail: "Checks and repairs Windows files with sfc. Can take 15 minutes or more.", admin: true },
];

pub fn task_action(key: &str) -> Action {
    match key {
        "dns" => Action::Shell("ipconfig /flushdns | Out-Null; exit $LASTEXITCODE".into()),
        "optimize" => Action::Admin("Get-Volume | Where-Object { $_.DriveLetter -and $_.DriveType -eq 'Fixed' } | Optimize-Volume".into()),
        "search" => Action::Admin("Restart-Service WSearch -Force".into()),
        "slow-components" => Action::Admin("Dism.exe /Online /Cleanup-Image /StartComponentCleanup /Quiet".into()),
        "slow-repair" => Action::Admin("sfc.exe /scannow".into()),
        _ => Action::Nothing,
    }
}

// ---------------------------------------------------------------- privacy

pub fn privacy_groups() -> Vec<Group> {
    let mut recent = Group::new("Recent Files & Histories", "File Explorer's recent files and jump lists, and command history.");
    for (rel, label, sel, action) in [
        ("AppData/Roaming/Microsoft/Windows/Recent", "Recent files and jump lists", true, Action::EmptyContents),
        ("AppData/Roaming/Microsoft/Windows/PowerShell/PSReadLine/ConsoleHost_history.txt", "PowerShell command history", false, Action::Delete),
        (".bash_history", "Git Bash command history", false, Action::Delete),
        (".python_history", "Python history", false, Action::Delete),
    ] {
        recent.items.extend(sized_item(hp(rel), action, sel, label));
    }
    let mut chats = Group::new("Chat Histories", "Message archives. Not selected: deleting removes your conversations.");
    if let Some(mut it) = sized_item(hp("AppData/Roaming/Telegram Desktop/tdata"), Action::Trash, false, "Telegram data") {
        it.warn = Some("Removes conversations".into());
        chats.items.push(it);
    }
    vec![recent, chats]
}

// ---------------------------------------------------------------- apps

/// Turns an app's registered uninstall command into a script that waits for it.
fn uninstall_script(command: &str) -> String {
    // MSI entries often register the "change" command; /X is the one that removes
    let lower = command.to_lowercase();
    let command = match lower.find("/i{") {
        Some(i) if lower.contains("msiexec") => format!("{}/X{}", &command[..i], &command[i + 2..]),
        _ => command.to_string(),
    };
    format!("$p = Start-Process cmd.exe -ArgumentList {} -NoNewWindow -Wait -PassThru; exit $p.ExitCode", q(&format!("/S /C \"{command}\"")))
}

fn scan_apps(job: &Shared) -> ScanOutput {
    set(job, 0.3, "Listing installed apps…");
    let rows = list(
        r"foreach($r in 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'){
  foreach($a in Get-ItemProperty $r){ if($a.DisplayName -and $a.UninstallString -and $a.SystemComponent -ne 1 -and !$a.ParentKeyName){
    $o+=[pscustomobject]@{name=[string]$a.DisplayName;version=[string]$a.DisplayVersion;maker=[string]$a.Publisher;kb=[double]$a.EstimatedSize;cmd=[string]$a.UninstallString} } } }",
    );
    finish(vec![app_group(&rows)], Some("Each app's own uninstaller opens and may ask you to confirm. Apps from the Microsoft Store are in Settings › Apps.".into()))
}

fn app_group(rows: &[Value]) -> Group {
    let mut g = Group::new("Installed Apps", "Biggest first, by the size each app reports.");
    for a in rows {
        let name = text(a, "name");
        if name == "NeatCraft" || g.items.iter().any(|i| i.label == name) {
            continue;
        }
        let detail = [("version ", "version"), ("", "maker")].iter().filter(|(_, k)| !text(a, k).is_empty()).map(|(p, k)| format!("{p}{}", text(a, k))).collect::<Vec<_>>().join(" · ");
        let mut it = Item::task(name, &detail, Action::Shell(uninstall_script(text(a, "cmd"))), false, "");
        it.size = (a["kb"].as_f64().unwrap_or(0.0) * 1024.0) as u64;
        it.kind = "Applications".into();
        g.items.push(it);
    }
    g.items.sort_by(|a, b| b.size.cmp(&a.size));
    g
}

// ---------------------------------------------------------------- updates

/// Reads winget's table by where its columns start, since names contain spaces.
/// Returns (name, id, current version, new version).
fn parse_winget(out: &str) -> Vec<(String, String, String, String)> {
    // the progress spinner redraws its line with carriage returns
    let lines: Vec<Vec<char>> = out.lines().map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("").chars().collect()).collect();
    let mut v = vec![];
    let Some(rule) = lines.iter().position(|l| l.len() > 10 && l.iter().all(|c| *c == '-')) else { return v };
    if rule == 0 {
        return v;
    }
    let head = &lines[rule - 1];
    let starts: Vec<usize> = (0..head.len()).filter(|&i| !head[i].is_whitespace() && (i == 0 || head[i - 1].is_whitespace())).collect();
    if starts.len() < 4 {
        return v;
    }
    for l in &lines[rule + 1..] {
        // rows end at the "N upgrades available" line
        if l.len() <= starts[3] || !l[starts[1] - 1].is_whitespace() {
            break;
        }
        let cell = |i: usize| l[starts[i]..starts.get(i + 1).copied().unwrap_or(l.len()).min(l.len())].iter().collect::<String>().trim().to_string();
        let row = (cell(0), cell(1), cell(2), cell(3));
        if row.1.is_empty() || row.1.contains(' ') || row.3.is_empty() {
            break;
        }
        v.push(row);
    }
    v
}

fn scan_updates(job: &Shared) -> ScanOutput {
    set(job, 0.3, "Asking winget for updates…");
    let out = fsutil::powershell("winget upgrade --accept-source-agreements --disable-interactivity; exit 0").unwrap_or_default();
    let mut g = Group::new("Updates Available", "Installed by winget, Windows' own package manager. Some apps ask for administrator approval.");
    for (name, id, cur, new) in parse_winget(&out) {
        // winget shortens long ids with an ellipsis, which it can't look up again
        let by = if id.ends_with('…') { format!("--name {}", q(name.trim_end_matches('…'))) } else { format!("--id {} -e", q(&id)) };
        let action = Action::Shell(format!("winget upgrade {by} --silent --accept-package-agreements --accept-source-agreements --disable-interactivity | Out-Null; exit $LASTEXITCODE"));
        let mut it = Item::task(&name, &format!("{cur} → {new} · {id}"), action, true, "");
        it.kind = "Applications".into();
        g.items.push(it);
    }
    g.open = true;
    let message = match (out.trim().is_empty(), g.items.is_empty()) {
        (true, _) => Some("winget isn't answering. Install App Installer from the Microsoft Store, then scan again.".to_string()),
        (false, true) => Some("Every app winget knows about is up to date.".to_string()),
        _ => None,
    };
    finish(vec![g], message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_winget_table() {
        let t = "\r   - \r   \\ \rName               Id                 Version  Available Source\r\n---------------------------------------------------------------\r\nMozilla Firefox    Mozilla.Firefox    130.0    131.0     winget\r\n7-Zip 24.08 (x64)  7zip.7zip          24.08    24.09     winget\r\n2 upgrades available.\r\n";
        let v = parse_winget(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], ("Mozilla Firefox".into(), "Mozilla.Firefox".into(), "130.0".into(), "131.0".into()));
        assert_eq!(v[1].1, "7zip.7zip");
        assert!(parse_winget("No installed package found matching input criteria.").is_empty());
    }

    #[test]
    fn reads_startup_commands() {
        assert_eq!(command_program("\"C:\\Program Files\\A B\\a.exe\" --min"), "C:\\Program Files\\A B\\a.exe");
        assert_eq!(command_program("C:\\Program Files\\A B\\a.EXE /x"), "C:\\Program Files\\A B\\a.EXE");
        assert_eq!(expand("100% of %NOPE_X%"), "100% of %NOPE_X%");
        let e = parse_list(r#"[{"name":"Bob's app","label":"x","cmd":"a","hive":"HKCU","list":"Run"}]"#);
        match turn_off_startup(&e[0]) {
            Action::Shell(s) => assert!(s.contains("StartupApproved\\Run'") && s.contains("'Bob''s app'")),
            a => panic!("{a:?}"),
        }
    }

    #[test]
    fn uninstalls_instead_of_changing() {
        assert!(uninstall_script("MsiExec.exe /I{12-34}").contains("MsiExec.exe /X{12-34}"));
        assert!(uninstall_script("\"C:\\A B\\unins.exe\" /x").contains("'/S /C \"\"C:\\A B\\unins.exe\" /x\"'"));
        let rows = parse_list(r#"[{"name":"A","version":"1","maker":"","kb":10,"cmd":"x"},{"name":"B","version":"","maker":"M","kb":20,"cmd":"y"},{"name":"A","kb":1,"cmd":"z"}]"#);
        let g = app_group(&rows);
        assert_eq!(g.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["B", "A"]);
        assert_eq!(g.items[0].size, 20 * 1024);
    }

    #[test]
    fn reads_the_bin() {
        assert_eq!(parse_bin("3|1048576\r\n"), Some((3, 1048576)));
        assert_eq!(parse_bin(""), None);
    }
}
