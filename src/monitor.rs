//! Live system monitor: CPU, GPU, memory, disks, network, sensors, battery and Bluetooth
//! batteries, sampled in the background; plus the rules engine and Free Up RAM.

use crate::fsutil::{self, now_secs};
use crate::scan::{set, Shared};
use crate::sensors::{self, Readings, Smc};
use crate::state::{Cmp, Metric, Rule};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_void, CString};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const HISTORY: usize = 120;
pub const SAMPLE_MS: u64 = 1000;

#[derive(Clone, Debug, Default)]
pub struct ProcRow {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
    pub disk_read: u64,
    pub disk_write: u64,
}

#[derive(Clone, Debug, Default)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
    pub fs: String,
}

#[derive(Clone, Debug, Default)]
pub struct PhysDisk {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub ssd: bool,
    pub smart: String,
    pub size: String,
    pub internal: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Battery {
    pub present: bool,
    pub percent: f64,
    pub charging: bool,
    pub external: bool,
    pub full: bool,
    pub cycles: u64,
    pub design_mah: f64,
    pub max_mah: f64,
    pub current_mah: f64,
    pub health_pct: f64,
    pub temp_c: f64,
    pub voltage: f64,
    pub amps: f64,
    pub watts: f64,
    pub minutes_left: Option<u64>,
    pub adapter_watts: Option<f64>,
}

impl Battery {
    pub fn status(&self) -> &'static str {
        if !self.present {
            "No battery"
        } else if self.full || (self.external && !self.charging && self.percent >= 99.0) {
            "Fully charged"
        } else if self.charging {
            "Charging"
        } else if self.external {
            "Plugged in, not charging"
        } else {
            "On battery"
        }
    }
    /// Person's rule: Service Recommended below 80 % of design capacity.
    pub fn condition(&self) -> &'static str {
        if !self.present || self.design_mah <= 0.0 {
            "Unknown"
        } else if self.health_pct < SERVICE_BELOW_PCT {
            "Service Recommended"
        } else {
            "Normal"
        }
    }
}

pub const SERVICE_BELOW_PCT: f64 = 80.0;

#[derive(Clone, Debug, Default)]
pub struct BtDevice {
    pub name: String,
    pub levels: Vec<(String, u8)>,
}

#[derive(Clone, Debug, Default)]
pub struct NetInfo {
    pub iface: String,
    pub private_ip: String,
    pub router: String,
    pub wifi_name: Option<String>,
    pub public_ip: Option<String>,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub isp: Option<String>,
    pub vpn: bool,
    pub online: bool,
    pub latency_ms: Option<f64>,
    pub checked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub ready: bool,
    pub cpu: f32,
    pub cpu_user: f32,
    pub cpu_system: f32,
    pub cores: Vec<f32>,
    pub core_hist: Vec<VecDeque<f32>>,
    pub e_cores: usize,
    pub p_cores: usize,
    pub cpu_hist: VecDeque<f32>,
    pub cpu_user_hist: VecDeque<f32>,
    pub cpu_sys_hist: VecDeque<f32>,
    pub load: [f64; 3],
    pub load1_hist: VecDeque<f32>,
    pub load5_hist: VecDeque<f32>,
    pub load15_hist: VecDeque<f32>,
    pub uptime: u64,
    pub freq_mhz: u64,
    pub cpu_name: String,
    pub top_cpu: Vec<ProcRow>,
    pub gpu: Option<f32>,
    pub gpu_hist: VecDeque<f32>,
    pub gpu_mem_used: u64,
    pub gpu_mem_alloc: u64,
    pub gpu_name: String,
    pub gpu_cores: String,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_app: u64,
    pub mem_wired: u64,
    pub mem_compressed: u64,
    pub mem_cached: u64,
    pub mem_free: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub pressure_level: u32,
    pub mem_hist: VecDeque<f32>,
    pub top_mem: Vec<ProcRow>,
    pub disks: Vec<DiskInfo>,
    pub phys: Vec<PhysDisk>,
    pub disk_read: f64,
    pub disk_write: f64,
    pub session_disk_read: u64,
    pub session_disk_write: u64,
    pub ssd_lifetime_read: Option<u64>,
    pub ssd_lifetime_write: Option<u64>,
    pub disk_read_hist: VecDeque<f32>,
    pub disk_write_hist: VecDeque<f32>,
    pub top_disk: Vec<ProcRow>,
    pub net_down: f64,
    pub net_up: f64,
    pub net_peak_down: f64,
    pub net_peak_up: f64,
    pub down_hist: VecDeque<f32>,
    pub up_hist: VecDeque<f32>,
    pub session_down: u64,
    pub session_up: u64,
    pub net: NetInfo,
    pub top_net: Vec<(String, f64, f64)>,
    pub sensors: Readings,
    pub temp_hist: VecDeque<f32>,
    pub battery: Battery,
    pub bt: Vec<BtDevice>,
}

impl Snapshot {
    pub fn mem_pct(&self) -> f32 {
        if self.mem_total == 0 {
            0.0
        } else {
            self.mem_used as f32 / self.mem_total as f32 * 100.0
        }
    }
    pub fn startup_disk(&self) -> Option<&DiskInfo> {
        self.disks.iter().find(|d| d.mount == "/System/Volumes/Data").or_else(|| self.disks.iter().find(|d| d.mount == "/")).or_else(|| {
            let drive = std::env::var("SystemDrive").ok()?;
            self.disks.iter().find(|d| d.mount.starts_with(&drive))
        })
    }
    pub fn pressure_name(&self) -> &'static str {
        match self.pressure_level {
            4 => "Critical",
            2 => "Warning",
            _ => "Normal",
        }
    }
    pub fn hottest(&self) -> Option<(String, f64)> {
        self.sensors.temps.iter().cloned().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    }
}

fn push(h: &mut VecDeque<f32>, v: f32) {
    h.push_back(v);
    while h.len() > HISTORY {
        h.pop_front();
    }
}

// ---------------------------------------------------------------- low-level helpers

#[cfg(target_os = "macos")]
extern "C" {
    fn sysctlbyname(name: *const i8, oldp: *mut c_void, oldlenp: *mut usize, newp: *mut c_void, newlen: usize) -> i32;
    fn mach_host_self() -> u32;
    fn host_statistics(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
}

pub fn sysctl_u64(name: &str) -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let c = CString::new(name).ok()?;
        let mut v: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        let r = unsafe { sysctlbyname(c.as_ptr(), &mut v as *mut u64 as *mut c_void, &mut len, std::ptr::null_mut(), 0) };
        if r != 0 {
            return None;
        }
        Some(if len == 4 { v & 0xffff_ffff } else { v })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        None
    }
}

#[repr(C)]
#[derive(Default)]
struct XswUsage {
    total: u64,
    avail: u64,
    used: u64,
    pagesize: u32,
    encrypted: u32,
}

fn swap_usage() -> (u64, u64) {
    #[cfg(target_os = "macos")]
    {
        let c = CString::new("vm.swapusage").unwrap_or_default();
        let mut v = XswUsage::default();
        let mut len = std::mem::size_of::<XswUsage>();
        let r = unsafe { sysctlbyname(c.as_ptr(), &mut v as *mut XswUsage as *mut c_void, &mut len, std::ptr::null_mut(), 0) };
        if r == 0 { (v.total, v.used) } else { (0, 0) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        (0, 0)
    }
}

pub fn pressure_level() -> u32 {
    sysctl_u64("kern.memorystatus_vm_pressure_level").unwrap_or(1) as u32
}

fn cpu_ticks() -> Option<[u64; 4]> {
    #[cfg(target_os = "macos")]
    {
        let mut info = [0i32; 4];
        let mut count = 4u32;
        let r = unsafe { host_statistics(mach_host_self(), 3, info.as_mut_ptr(), &mut count) };
        (r == 0).then(|| [info[0] as u32 as u64, info[1] as u32 as u64, info[2] as u32 as u64, info[3] as u32 as u64])
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct VmStat {
    pub page: u64,
    pub free: u64,
    pub active: u64,
    pub inactive: u64,
    pub speculative: u64,
    pub wired: u64,
    pub compressor: u64,
    pub anonymous: u64,
    pub file_backed: u64,
    pub purgeable: u64,
}

pub fn vm_stat() -> VmStat {
    let mut v = VmStat { page: 16384, ..Default::default() };
    let Some(out) = fsutil::run("vm_stat", &[]) else { return v };
    for line in out.lines() {
        if let Some(i) = line.find("page size of ") {
            v.page = line[i + 13..].split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(16384);
            continue;
        }
        let Some((k, val)) = line.split_once(':') else { continue };
        let n: u64 = val.trim().trim_end_matches('.').parse().unwrap_or(0);
        match k.trim() {
            "Pages free" => v.free = n,
            "Pages active" => v.active = n,
            "Pages inactive" => v.inactive = n,
            "Pages speculative" => v.speculative = n,
            "Pages wired down" => v.wired = n,
            "Pages occupied by compressor" => v.compressor = n,
            "Anonymous pages" => v.anonymous = n,
            "File-backed pages" => v.file_backed = n,
            "Pages purgeable" => v.purgeable = n,
            _ => {}
        }
    }
    v
}

fn kv_lines(text: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('"') {
            if let Some((k, v)) = rest.split_once("\" = ") {
                m.insert(k.to_string(), v.trim().to_string());
            }
        }
    }
    m
}

fn signed(v: &str) -> f64 {
    let n: i128 = v.trim().parse().unwrap_or(0);
    (if n > i64::MAX as i128 { n - (1i128 << 64) } else { n }) as f64
}

/// Reads the first battery under /sys/class/power_supply.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn read_power_supply(root: &std::path::Path) -> Battery {
    let mut b = Battery::default();
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        let text = |k: &str| std::fs::read_to_string(p.join(k)).map(|s| s.trim().to_string()).unwrap_or_default();
        let num = |k: &str| text(k).parse::<f64>().unwrap_or(0.0);
        match text("type").as_str() {
            "Mains" | "USB" => b.external |= num("online") > 0.0,
            // mice and headsets report scope "Device"
            "Battery" if !b.present && text("scope") != "Device" => {
                let status = text("status");
                b.present = true;
                b.percent = num("capacity").clamp(0.0, 100.0);
                b.charging = status == "Charging";
                b.full = status == "Full";
                b.cycles = num("cycle_count") as u64;
                b.voltage = num("voltage_now") / 1e6;
                // some batteries count charge (µAh), others energy (µWh)
                let volts = if num("voltage_min_design") > 0.0 { num("voltage_min_design") / 1e6 } else { b.voltage.max(1.0) };
                let mah = |charge: &str, energy: &str| if num(charge) > 0.0 { num(charge) / 1e3 } else { num(energy) / 1e3 / volts };
                b.design_mah = mah("charge_full_design", "energy_full_design");
                b.max_mah = mah("charge_full", "energy_full");
                b.current_mah = mah("charge_now", "energy_now");
                b.health_pct = if b.design_mah > 0.0 { (b.max_mah / b.design_mah * 100.0).min(100.0) } else { 0.0 };
                b.temp_c = num("temp") / 10.0;
                b.watts = if num("power_now") > 0.0 { num("power_now") / 1e6 } else { num("current_now").abs() / 1e6 * b.voltage };
                b.amps = if b.voltage > 0.0 { b.watts / b.voltage } else { 0.0 };
                if b.amps > 0.0 {
                    let left = if b.charging { b.max_mah - b.current_mah } else { b.current_mah };
                    b.minutes_left = (status == "Charging" || status == "Discharging").then_some((left / (b.amps * 1000.0) * 60.0).max(0.0) as u64);
                }
            }
            _ => {}
        }
    }
    b
}

/// Charge and time left from Windows. Capacity and cycles need the manufacturer's driver, so
/// they stay empty.
#[cfg(target_os = "windows")]
fn read_power_status() -> Battery {
    #[repr(C)]
    #[derive(Default)]
    struct SystemPowerStatus {
        ac_line: u8,
        flag: u8,
        percent: u8,
        system_flag: u8,
        life_secs: u32,
        full_life_secs: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(s: *mut SystemPowerStatus) -> i32;
    }
    let mut s = SystemPowerStatus::default();
    let mut b = Battery::default();
    // flag 128 means no battery, 255 unknown
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.flag & 128 != 0 || s.percent > 100 {
        return b;
    }
    b.present = true;
    b.percent = s.percent as f64;
    b.external = s.ac_line == 1;
    b.charging = s.flag & 8 != 0;
    b.minutes_left = (!b.external && s.life_secs != u32::MAX).then_some(s.life_secs as u64 / 60);
    b
}

#[cfg(target_os = "windows")]
fn read_battery() -> Battery {
    read_power_status()
}

#[cfg(target_os = "linux")]
fn read_battery() -> Battery {
    read_power_supply(std::path::Path::new("/sys/class/power_supply"))
}

#[cfg(target_os = "macos")]
fn read_battery() -> Battery {
    let mut b = Battery::default();
    let Some(text) = fsutil::run("ioreg", &["-rn", "AppleSmartBattery"]) else { return b };
    let m = kv_lines(&text);
    if m.get("BatteryInstalled").map(|v| v == "No").unwrap_or(true) {
        return b;
    }
    let num = |k: &str| m.get(k).map(|v| signed(v)).unwrap_or(0.0);
    let yes = |k: &str| m.get(k).map(|v| v == "Yes").unwrap_or(false);
    b.present = true;
    b.charging = yes("IsCharging");
    b.external = yes("ExternalConnected");
    b.full = yes("FullyCharged");
    b.cycles = num("CycleCount") as u64;
    b.design_mah = num("DesignCapacity");
    b.max_mah = if num("AppleRawMaxCapacity") > 0.0 { num("AppleRawMaxCapacity") } else { num("NominalChargeCapacity") };
    b.current_mah = num("AppleRawCurrentCapacity");
    let (cur, max) = (num("CurrentCapacity"), num("MaxCapacity"));
    b.percent = if max > 0.0 { (cur / max * 100.0).clamp(0.0, 100.0) } else { 0.0 };
    b.health_pct = if b.design_mah > 0.0 { (b.max_mah / b.design_mah * 100.0).min(100.0) } else { 0.0 };
    b.temp_c = num("Temperature") / 100.0;
    b.voltage = num("Voltage") / 1000.0;
    b.amps = if m.contains_key("InstantAmperage") { num("InstantAmperage") } else { num("Amperage") } / 1000.0;
    b.watts = b.voltage * b.amps;
    let t = num("TimeRemaining");
    b.minutes_left = (t > 0.0 && t < 65535.0).then_some(t as u64);
    if let Some(line) = text.lines().find(|l| l.contains("\"AdapterDetails\"")) {
        if let Some(i) = line.find("\"Watts\"=") {
            b.adapter_watts = line[i + 8..].split(|c: char| !c.is_ascii_digit()).next().and_then(|s| s.parse().ok());
        }
    }
    b
}

fn read_gpu(s: &mut Snapshot) {
    let Some(text) = fsutil::run("ioreg", &["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"]) else { return };
    for line in text.lines() {
        if line.contains("\"PerformanceStatistics\"") {
            let grab = |k: &str| -> Option<f64> {
                let pat = format!("\"{k}\"=");
                let i = line.find(&pat)?;
                line[i + pat.len()..].split(|c: char| c == ',' || c == '}').next()?.trim().parse().ok()
            };
            s.gpu = grab("Device Utilization %").map(|v| v as f32);
            s.gpu_mem_used = grab("In use system memory").unwrap_or(0.0) as u64;
            s.gpu_mem_alloc = grab("Alloc system memory").unwrap_or(0.0) as u64;
        }
        if s.gpu_name.is_empty() && line.contains("\"model\" = ") {
            s.gpu_name = line.split("= ").nth(1).unwrap_or("").trim_matches('"').to_string();
        }
    }
}

fn read_phys_disks() -> Vec<PhysDisk> {
    let mut v = vec![];
    let Some(list) = fsutil::run("diskutil", &["list", "physical"]) else { return v };
    for line in list.lines().filter(|l| l.starts_with("/dev/disk")) {
        let id = line.split_whitespace().next().unwrap_or("").trim_start_matches("/dev/").to_string();
        let internal = line.contains("internal");
        let Some(info) = fsutil::run("diskutil", &["info", &id]) else { continue };
        let get = |k: &str| {
            info.lines()
                .find(|l| l.trim_start().starts_with(k))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default()
        };
        v.push(PhysDisk {
            id,
            name: get("Device / Media Name"),
            protocol: get("Protocol"),
            ssd: get("Solid State") == "Yes",
            smart: {
                let s = get("SMART Status");
                if s.is_empty() {
                    "Not supported".into()
                } else {
                    s
                }
            },
            size: get("Disk Size").split('(').next().unwrap_or("").trim().to_string(),
            internal,
        });
    }
    v
}

fn read_net_info(prev: &NetInfo) -> NetInfo {
    let mut n = NetInfo { public_ip: prev.public_ip.clone(), country: prev.country.clone(), country_code: prev.country_code.clone(), city: prev.city.clone(), isp: prev.isp.clone(), ..Default::default() };
    if let Some(r) = fsutil::run("route", &["-n", "get", "default"]) {
        for l in r.lines() {
            let t = l.trim();
            if let Some(v) = t.strip_prefix("interface:") {
                n.iface = v.trim().to_string();
            }
            if let Some(v) = t.strip_prefix("gateway:") {
                n.router = v.trim().to_string();
            }
        }
    }
    if !n.iface.is_empty() {
        n.private_ip = fsutil::run("ipconfig", &["getifaddr", &n.iface]).unwrap_or_default().trim().to_string();
        let ssid = fsutil::run("ipconfig", &["getsummary", &n.iface]).and_then(|s| {
            s.lines().find(|l| l.trim_start().starts_with("SSID :")).map(|l| l.split_once(':').map(|x| x.1).unwrap_or("").trim().to_string())
        });
        let ssid = ssid.filter(|s| !s.is_empty() && !s.contains("redacted")).or_else(|| {
            fsutil::run("networksetup", &["-getairportnetwork", &n.iface])
                .and_then(|s| s.split_once(": ").map(|x| x.1.trim().to_string()))
                .filter(|s| !s.is_empty() && !s.contains("not associated"))
        });
        n.wifi_name = ssid;
    }
    // VPN: a tunnel interface with an IPv4 address, or a connected VPN service
    if let Some(ifc) = fsutil::run("ifconfig", &[]) {
        let mut cur = String::new();
        for l in ifc.lines() {
            if !l.starts_with('\t') && !l.starts_with(' ') {
                cur = l.split(':').next().unwrap_or("").to_string();
            } else if (cur.starts_with("utun") || cur.starts_with("ipsec") || cur.starts_with("ppp")) && l.trim_start().starts_with("inet ") {
                n.vpn = true;
            }
        }
    }
    if !n.vpn {
        n.vpn = fsutil::run("scutil", &["--nc", "list"]).map(|s| s.contains("(Connected)")).unwrap_or(false);
    }
    n
}

fn check_online() -> (bool, Option<f64>) {
    for addr in ["1.1.1.1:443", "8.8.8.8:53"] {
        let a: SocketAddr = addr.parse().expect("valid address");
        let t = Instant::now();
        if TcpStream::connect_timeout(&a, Duration::from_secs(2)).is_ok() {
            return (true, Some(t.elapsed().as_secs_f64() * 1000.0));
        }
    }
    (false, None)
}

fn public_ip_info(n: &mut NetInfo) {
    let ag = ureq::AgentBuilder::new().timeout(Duration::from_secs(6)).user_agent("NeatCraft/1.0").build();
    if let Ok(r) = ag.get("https://ipwho.is/").call() {
        if let Ok(v) = r.into_json::<serde_json::Value>() {
            if v["success"].as_bool().unwrap_or(false) {
                n.public_ip = v["ip"].as_str().map(|s| s.to_string());
                n.country = v["country"].as_str().map(|s| s.to_string());
                n.country_code = v["country_code"].as_str().map(|s| s.to_string());
                n.city = v["city"].as_str().map(|s| s.to_string());
                n.isp = v["connection"]["isp"].as_str().map(|s| s.to_string());
                return;
            }
        }
    }
    if let Ok(r) = ag.get("https://api.ipify.org").call() {
        if let Ok(s) = r.into_string() {
            n.public_ip = Some(s.trim().to_string());
        }
    }
}

fn top_net() -> Vec<(String, f64, f64)> {
    let mut child = match crate::fsutil::command("nettop")
        .args(["-P", "-L", "2", "-s", "1", "-d", "-x", "-J", "bytes_in,bytes_out"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            _ if start.elapsed() > Duration::from_secs(5) => {
                let _ = child.kill();
                break;
            }
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let mut out = String::new();
    if let Some(mut so) = child.stdout.take() {
        use std::io::Read;
        let _ = so.read_to_string(&mut out);
    }
    let blocks: Vec<&str> = out.split(",bytes_in,bytes_out,").collect();
    let Some(last) = blocks.get(2).or(blocks.last()) else { return vec![] };
    let mut v: Vec<(String, f64, f64)> = last
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            if f.len() < 3 {
                return None;
            }
            let name = f[0].rsplit_once('.').map(|x| x.0).unwrap_or(f[0]).to_string();
            let i: f64 = f[1].parse().ok()?;
            let o: f64 = f[2].parse().ok()?;
            (i + o > 0.0).then_some((name, i, o))
        })
        .collect();
    v.sort_by(|a, b| (b.1 + b.2).partial_cmp(&(a.1 + a.2)).unwrap_or(std::cmp::Ordering::Equal));
    v.truncate(8);
    v
}

fn read_bt() -> Vec<BtDevice> {
    let mut v: Vec<BtDevice> = vec![];
    if let Some(text) = fsutil::run("ioreg", &["-r", "-l", "-k", "BatteryPercent"]) {
        let mut name = String::new();
        for l in text.lines() {
            let t = l.trim();
            if let Some(rest) = t.strip_prefix("\"Product\" = ") {
                name = rest.trim_matches('"').to_string();
            }
            if let Some(rest) = t.strip_prefix("\"BatteryPercent\" = ") {
                if let Ok(p) = rest.trim().parse::<u8>() {
                    if !name.is_empty() && !v.iter().any(|d| d.name == name) {
                        v.push(BtDevice { name: name.clone(), levels: vec![("Battery".into(), p)] });
                    }
                }
            }
        }
    }
    if let Some(js) = fsutil::run("system_profiler", &["SPBluetoothDataType", "-json"]) {
        let root: serde_json::Value = serde_json::from_str(&js).unwrap_or_default();
        for section in root["SPBluetoothDataType"].as_array().cloned().unwrap_or_default() {
            for dev in section["device_connected"].as_array().cloned().unwrap_or_default() {
                if let Some(obj) = dev.as_object() {
                    for (name, props) in obj {
                        let mut levels = vec![];
                        if let Some(p) = props.as_object() {
                            for (k, val) in p {
                                if let Some(part) = k.strip_prefix("device_batteryLevel") {
                                    let pct: u8 = val.as_str().unwrap_or("").trim_end_matches('%').parse().unwrap_or(0);
                                    let label = match part {
                                        "Left" => "Left",
                                        "Right" => "Right",
                                        "Case" => "Case",
                                        _ => "Battery",
                                    };
                                    levels.push((label.to_string(), pct));
                                }
                            }
                        }
                        if !levels.is_empty() && !v.iter().any(|d| &d.name == name) {
                            v.push(BtDevice { name: name.clone(), levels });
                        }
                    }
                }
            }
        }
    }
    v
}

fn read_gpu_name() -> (String, String) {
    let Some(t) = fsutil::run("system_profiler", &["SPDisplaysDataType"]) else { return (String::new(), String::new()) };
    let get = |k: &str| t.lines().find(|l| l.trim_start().starts_with(k)).and_then(|l| l.split_once(':')).map(|x| x.1.trim().to_string()).unwrap_or_default();
    (get("Chipset Model"), get("Total Number of Cores"))
}

// ---------------------------------------------------------------- rules

#[derive(Clone, Debug, Default)]
pub struct RuleInput {
    pub rules: Vec<Rule>,
    pub weather_temp: Option<f64>,
    pub rain_chance: Option<f64>,
    pub weather_text: String,
    pub last_daily_report: i64,
    pub use_f: bool,
}

#[derive(Clone, Debug)]
pub struct Fired {
    pub rule_id: u64,
    pub title: String,
    pub body: String,
    pub daily_report: bool,
}

#[derive(Default)]
struct RuleState {
    since: HashMap<u64, i64>,
    last_fired: HashMap<u64, i64>,
    last_ip: Option<String>,
    dst_fired_for: Option<i64>,
}

pub fn metric_value(m: Metric, s: &Snapshot, w: &RuleInput) -> Option<f64> {
    Some(match m {
        Metric::CpuPercent => s.cpu as f64,
        Metric::GpuPercent => s.gpu? as f64,
        Metric::MemoryPercent => s.mem_pct() as f64,
        Metric::MemoryPressure => s.pressure_level as f64,
        Metric::SwapGb => s.swap_used as f64 / 1e9,
        Metric::DiskFreePercent => {
            let d = s.startup_disk()?;
            d.free as f64 / d.total.max(1) as f64 * 100.0
        }
        Metric::DiskFreeGb => s.startup_disk()?.free as f64 / 1e9,
        Metric::NetDownMbps => s.net_down * 8.0 / 1e6,
        Metric::NetUpMbps => s.net_up * 8.0 / 1e6,
        Metric::CpuTempC => s.sensors.cpu_temp?,
        Metric::AnySensorC => s.hottest()?.1,
        Metric::BatteryPercent => {
            if !s.battery.present {
                return None;
            }
            s.battery.percent
        }
        Metric::BatteryHealthPercent => {
            if !s.battery.present {
                return None;
            }
            s.battery.health_pct
        }
        Metric::PowerWatts => s.sensors.system_watts.or(if s.battery.present { Some(s.battery.watts.abs()) } else { None })?,
        Metric::WeatherTempC => w.weather_temp?,
        Metric::RainChance => w.rain_chance?,
        _ => return None,
    })
}

pub fn fmt_value(m: Metric, v: f64, use_f: bool) -> String {
    match m {
        Metric::CpuPercent | Metric::GpuPercent | Metric::MemoryPercent | Metric::DiskFreePercent | Metric::BatteryPercent | Metric::BatteryHealthPercent | Metric::RainChance => format!("{v:.0}%"),
        Metric::MemoryPressure => match v as u32 {
            4 => "red".into(),
            2 => "yellow".into(),
            _ => "green".into(),
        },
        Metric::SwapGb | Metric::DiskFreeGb => format!("{v:.1} GB"),
        Metric::NetDownMbps | Metric::NetUpMbps => format!("{v:.1} Mbit/s"),
        Metric::CpuTempC | Metric::AnySensorC | Metric::WeatherTempC => {
            if use_f {
                format!("{:.0}°F", v * 9.0 / 5.0 + 32.0)
            } else {
                format!("{v:.0}°C")
            }
        }
        Metric::PowerWatts => format!("{v:.1} W"),
        Metric::DailyWeatherReport => format!("{:02}:00", v as u32),
        _ => format!("{v:.1}"),
    }
}

/// The next daylight-saving change within 7 days: (when, hours shifted).
pub fn upcoming_dst_change(now: i64) -> Option<(i64, f64)> {
    use chrono::{Local, Offset, TimeZone};
    let off = |t: i64| Local.timestamp_opt(t, 0).single().map(|d| d.offset().fix().local_minus_utc());
    let o0 = off(now)?;
    let end = now + 7 * 86400;
    let o1 = off(end)?;
    if o0 == o1 {
        return None;
    }
    let (mut lo, mut hi) = (now, end);
    while hi - lo > 60 {
        let mid = (lo + hi) / 2;
        if off(mid)? == o0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((hi, (o1 - o0) as f64 / 3600.0))
}

fn evaluate(st: &mut RuleState, s: &Snapshot, inp: &RuleInput) -> Vec<Fired> {
    let now = now_secs();
    let mut fired = vec![];
    // public IP changes are detected once, whichever rule listens
    let ip_changed = match (&st.last_ip, &s.net.public_ip) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    let old_ip = st.last_ip.clone();
    if s.net.public_ip.is_some() {
        st.last_ip = s.net.public_ip.clone();
    }
    for r in inp.rules.iter().filter(|r| r.enabled) {
        if now < r.snooze_until {
            continue;
        }
        let (cond, title, body): (bool, String, String) = match r.metric {
            Metric::InternetDown => (s.net.checked && !s.net.online, "Internet connection dropped".into(), "NeatCraft can't reach the internet right now.".into()),
            Metric::PublicIpChanged => (
                ip_changed,
                "Public IP address changed".into(),
                format!("{} → {}", old_ip.clone().unwrap_or_default(), s.net.public_ip.clone().unwrap_or_default()),
            ),
            Metric::DaylightSavingChange => match upcoming_dst_change(now) {
                Some((when, shift)) if st.dst_fired_for != Some(when / 86400) => {
                    let d = chrono::DateTime::from_timestamp(when, 0).map(|d| d.with_timezone(&chrono::Local).format("%A, %B %-d at %H:%M").to_string()).unwrap_or_default();
                    (true, "Clocks change this week".into(), format!("Daylight saving time moves clocks {} {} hour on {d}.", if shift > 0.0 { "forward" } else { "back" }, shift.abs()))
                }
                _ => (false, String::new(), String::new()),
            },
            Metric::DailyWeatherReport => {
                use chrono::Timelike;
                let local = chrono::Local::now();
                let today = local.date_naive().and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp()).unwrap_or(0);
                let due = local.hour() as f64 >= r.value && inp.last_daily_report < today && !inp.weather_text.is_empty();
                (due, "Today's weather".into(), inp.weather_text.clone())
            }
            m => match metric_value(m, s, inp) {
                Some(v) => {
                    let c = match r.cmp {
                        Cmp::Above => v > r.value,
                        Cmp::Below => v < r.value,
                    };
                    let word = if r.cmp == Cmp::Above { "above" } else { "below" };
                    let label = m.label().split(" (").next().unwrap_or(m.label()).to_string();
                    let sustain = if r.sustain_secs > 0 { format!(" for {}", fsutil::human_duration(r.sustain_secs.max(60))) } else { String::new() };
                    (c, format!("{label} {word} {}", fmt_value(m, r.value, inp.use_f)), format!("Now {}{sustain}.", fmt_value(m, v, inp.use_f)))
                }
                None => (false, String::new(), String::new()),
            },
        };
        if !cond {
            st.since.remove(&r.id);
            continue;
        }
        let since = *st.since.entry(r.id).or_insert(now);
        if now - since < r.sustain_secs as i64 {
            continue;
        }
        let last = st.last_fired.get(&r.id).copied().unwrap_or(r.last_fired);
        if now - last < r.cooldown_secs as i64 && r.metric != Metric::DailyWeatherReport {
            continue;
        }
        st.last_fired.insert(r.id, now);
        if r.metric == Metric::DaylightSavingChange {
            if let Some((when, _)) = upcoming_dst_change(now) {
                st.dst_fired_for = Some(when / 86400);
            }
        }
        fired.push(Fired { rule_id: r.id, title, body, daily_report: r.metric == Metric::DailyWeatherReport });
    }
    fired
}

pub fn notify(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display notification \"{}\" with title \"NeatCraft\" subtitle \"{}\"", esc(body), esc(title));
        let _ = crate::fsutil::command("osascript").arg("-e").arg(script).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = crate::fsutil::command("notify-send").args(["NeatCraft", &format!("{title}: {body}")]).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        // shows as a normal Windows notification; the script stays alive until it's been read
        let esc = |s: &str| s.replace(['\'', '\u{2018}', '\u{2019}'], "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $n=New-Object System.Windows.Forms.NotifyIcon; \
             $n.Icon=[System.Drawing.SystemIcons]::Information; $n.Text='NeatCraft'; $n.Visible=$true; \
             $n.ShowBalloonTip(8000,'{}','{}','None'); Start-Sleep -Seconds 9; $n.Dispose()",
            esc(title),
            esc(if body.is_empty() { " " } else { body })
        );
        std::thread::spawn(move || {
            let _ = fsutil::powershell(&script);
        });
    }
}

// ---------------------------------------------------------------- monitor

#[derive(Clone)]
pub struct Monitor {
    pub snap: Arc<Mutex<Snapshot>>,
    pub rules_in: Arc<Mutex<RuleInput>>,
    pub fired: Arc<Mutex<Vec<Fired>>>,
}

impl Monitor {
    pub fn start(notify_system: bool) -> Monitor {
        let m = Monitor { snap: Arc::new(Mutex::new(Snapshot::default())), rules_in: Arc::new(Mutex::new(RuleInput::default())), fired: Arc::new(Mutex::new(vec![])) };
        let snap = m.snap.clone();
        let rules_in = m.rules_in.clone();
        let fired = m.fired.clone();
        std::thread::spawn(move || fast_loop(snap, rules_in, fired, notify_system));
        let snap = m.snap.clone();
        std::thread::spawn(move || slow_loop(snap));
        m
    }
    pub fn get(&self) -> Snapshot {
        self.snap.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

fn fast_loop(snap: Arc<Mutex<Snapshot>>, rules_in: Arc<Mutex<RuleInput>>, fired: Arc<Mutex<Vec<Fired>>>, notify_system: bool) {
    use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};
    let mut sys = System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()).with_memory(MemoryRefreshKind::everything()));
    let mut nets = Networks::new_with_refreshed_list();
    let mut disks = Disks::new_with_refreshed_list();
    let smc = Smc::open();
    let mut prev_ticks = cpu_ticks();
    let mut tick: u64 = 0;
    let mut rule_state = RuleState::default();
    let e_cores = sysctl_u64("hw.perflevel1.logicalcpu").unwrap_or(0) as usize;
    let p_cores = sysctl_u64("hw.perflevel0.logicalcpu").unwrap_or(0) as usize;
    let mut last = Instant::now();
    loop {
        let dt = last.elapsed().as_secs_f64().max(0.2);
        last = Instant::now();
        sys.refresh_cpu_all();
        let mut s = snap.lock().map(|s| s.clone()).unwrap_or_default();
        s.e_cores = e_cores;
        s.p_cores = p_cores;
        // CPU
        let ticks = cpu_ticks();
        if let (Some(a), Some(b)) = (prev_ticks, ticks) {
            let d: Vec<f64> = (0..4).map(|i| b[i].saturating_sub(a[i]) as f64).collect();
            let total = d.iter().sum::<f64>().max(1.0);
            s.cpu_user = ((d[0] + d[3]) / total * 100.0) as f32;
            s.cpu_system = (d[1] / total * 100.0) as f32;
            s.cpu = s.cpu_user + s.cpu_system;
        } else {
            s.cpu = sys.global_cpu_usage();
        }
        prev_ticks = ticks;
        s.cores = sys.cpus().iter().map(|c| c.cpu_usage()).collect();
        if s.core_hist.len() != s.cores.len() {
            s.core_hist = vec![VecDeque::new(); s.cores.len()];
        }
        for (i, c) in s.cores.clone().iter().enumerate() {
            push(&mut s.core_hist[i], *c);
        }
        let (cpu_now, cpu_u, cpu_s) = (s.cpu, s.cpu_user, s.cpu_system);
        push(&mut s.cpu_hist, cpu_now);
        push(&mut s.cpu_user_hist, cpu_u);
        push(&mut s.cpu_sys_hist, cpu_s);
        let la = System::load_average();
        s.load = [la.one, la.five, la.fifteen];
        push(&mut s.load1_hist, la.one as f32);
        push(&mut s.load5_hist, la.five as f32);
        push(&mut s.load15_hist, la.fifteen as f32);
        s.uptime = System::uptime();
        if let Some(c) = sys.cpus().first() {
            s.cpu_name = c.brand().to_string();
            s.freq_mhz = c.frequency();
        }
        // Memory
        if tick % 2 == 0 {
            sys.refresh_memory();
            s.mem_total = sys.total_memory();
            #[cfg(target_os = "macos")]
            {
                let vm = vm_stat();
                let pg = vm.page;
                s.mem_app = vm.anonymous.saturating_sub(vm.purgeable) * pg;
                s.mem_wired = vm.wired * pg;
                s.mem_compressed = vm.compressor * pg;
                s.mem_cached = (vm.file_backed + vm.purgeable) * pg;
                s.mem_free = (vm.free + vm.speculative) * pg;
                s.mem_used = (s.mem_app + s.mem_wired + s.mem_compressed).min(s.mem_total);
                let (st, su) = swap_usage();
                s.swap_total = st;
                s.swap_used = su;
                s.pressure_level = pressure_level();
            }
            #[cfg(not(target_os = "macos"))]
            {
                s.mem_used = sys.used_memory();
                s.mem_free = sys.available_memory();
                s.mem_app = s.mem_used;
                s.mem_wired = 0;
                s.mem_compressed = 0;
                s.mem_cached = s.mem_total.saturating_sub(s.mem_used + s.mem_free);
                s.swap_total = sys.total_swap();
                s.swap_used = sys.used_swap();
                let pct = s.mem_pct();
                s.pressure_level = if pct >= 88.0 { 4 } else if pct >= 72.0 { 2 } else { 1 };
            }
        }
        let mp = s.mem_pct();
        push(&mut s.mem_hist, mp);
        // Processes (every 2 s)
        if tick % 2 == 0 {
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory().with_disk_usage());
            let rows: Vec<ProcRow> = sys
                .processes()
                .iter()
                .filter(|(_, p)| p.thread_kind().is_none())
                .map(|(pid, p)| {
                    let du = p.disk_usage();
                    ProcRow { pid: pid.as_u32(), name: p.name().to_string_lossy().to_string(), cpu: p.cpu_usage(), mem: p.memory(), disk_read: du.read_bytes, disk_write: du.written_bytes }
                })
                .collect();
            let mut by_cpu = rows.clone();
            by_cpu.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
            s.top_cpu = by_cpu.into_iter().take(8).collect();
            let mut by_mem = rows.clone();
            by_mem.sort_by(|a, b| b.mem.cmp(&a.mem));
            s.top_mem = by_mem.into_iter().take(8).collect();
            let r: u64 = rows.iter().map(|x| x.disk_read).sum();
            let w: u64 = rows.iter().map(|x| x.disk_write).sum();
            s.session_disk_read = s.session_disk_read.saturating_add(r);
            s.session_disk_write = s.session_disk_write.saturating_add(w);
            s.disk_read = r as f64 / (dt * 2.0).max(1.0);
            s.disk_write = w as f64 / (dt * 2.0).max(1.0);
            let mut by_disk = rows;
            by_disk.sort_by(|a, b| (b.disk_read + b.disk_write).cmp(&(a.disk_read + a.disk_write)));
            s.top_disk = by_disk.into_iter().filter(|x| x.disk_read + x.disk_write > 0).take(8).collect();
        }
        let (dr, dw) = (s.disk_read as f32, s.disk_write as f32);
        push(&mut s.disk_read_hist, dr);
        push(&mut s.disk_write_hist, dw);
        // Network
        nets.refresh(true);
        let (mut rx, mut tx) = (0u64, 0u64);
        for (name, d) in nets.iter() {
            if name.starts_with("lo") || name.starts_with("utun") || name.starts_with("awdl") || name.starts_with("llw") || name.starts_with("bridge") || name.starts_with("anpi") {
                continue;
            }
            rx += d.received();
            tx += d.transmitted();
        }
        s.net_down = rx as f64 / dt;
        s.net_up = tx as f64 / dt;
        if s.net_down > s.net_peak_down {
            s.net_peak_down = s.net_down;
        }
        if s.net_up > s.net_peak_up {
            s.net_peak_up = s.net_up;
        }
        s.session_down += rx;
        s.session_up += tx;
        let (nd, nu) = (s.net_down as f32, s.net_up as f32);
        push(&mut s.down_hist, nd);
        push(&mut s.up_hist, nu);
        // Disks (every 10 s)
        if tick % 10 == 0 {
            disks.refresh(true);
            s.disks = disks
                .iter()
                .filter(|d| {
                    let m = d.mount_point().to_string_lossy();
                    #[cfg(target_os = "macos")]
                    { m == "/" || m == "/System/Volumes/Data" || m.starts_with("/Volumes/") }
                    #[cfg(target_os = "windows")]
                    { !m.is_empty() }
                    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                    { m == "/" || m == "/home" || m.starts_with("/mnt/") || m.starts_with("/media/") || m.starts_with("/run/media/") }
                })
                .map(|d| DiskInfo {
                    name: d.name().to_string_lossy().to_string(),
                    mount: d.mount_point().to_string_lossy().to_string(),
                    total: d.total_space(),
                    free: d.available_space(),
                    removable: d.is_removable(),
                    fs: d.file_system().to_string_lossy().to_string(),
                })
                .collect();
            if s.disks.iter().any(|d| d.mount == "/System/Volumes/Data") {
                s.disks.retain(|d| d.mount != "/");
            }
            for d in &mut s.disks {
                if d.mount == "/System/Volumes/Data" {
                    d.name = "Macintosh HD".into();
                }
            }
        }
        // Sensors, GPU, battery (every 3 s)
        if tick % 3 == 0 {
            s.sensors = sensors::read_all(smc.as_ref());
            read_gpu(&mut s);
            s.battery = read_battery();
        }
        let t = s.sensors.cpu_temp.unwrap_or(0.0) as f32;
        push(&mut s.temp_hist, t);
        let g = s.gpu.unwrap_or(0.0);
        push(&mut s.gpu_hist, g);
        s.ready = tick >= 1;
        // Rules (every 2 s, once data is warm)
        if tick >= 3 && tick % 2 == 0 {
            let inp = rules_in.lock().map(|r| r.clone()).unwrap_or_default();
            let f = evaluate(&mut rule_state, &s, &inp);
            if !f.is_empty() {
                if notify_system {
                    for x in &f {
                        notify(&x.title, &x.body);
                    }
                }
                if let Ok(mut q) = fired.lock() {
                    q.extend(f);
                }
            }
        }
        if let Ok(mut g) = snap.lock() {
            // keep fields owned by the slow loop
            let keep_net = g.net.clone();
            let keep_top_net = g.top_net.clone();
            let keep_phys = g.phys.clone();
            let keep_bt = g.bt.clone();
            let keep_gpu_name = if s.gpu_name.is_empty() { g.gpu_name.clone() } else { s.gpu_name.clone() };
            let keep_gpu_cores = g.gpu_cores.clone();
            let keep_ssd_r = g.ssd_lifetime_read;
            let keep_ssd_w = g.ssd_lifetime_write;
            *g = s;
            g.net = keep_net;
            g.top_net = keep_top_net;
            g.phys = keep_phys;
            g.bt = keep_bt;
            g.gpu_name = keep_gpu_name;
            g.gpu_cores = keep_gpu_cores;
            g.ssd_lifetime_read = keep_ssd_r;
            g.ssd_lifetime_write = keep_ssd_w;
        }
        tick += 1;
        std::thread::sleep(Duration::from_millis(SAMPLE_MS.saturating_sub(last.elapsed().as_millis() as u64)));
    }
}

fn slow_loop(snap: Arc<Mutex<Snapshot>>) {
    let mut tick: u64 = 0;
    let mut last_iface = String::new();
    let (gname, gcores) = read_gpu_name();
    if let Ok(mut g) = snap.lock() {
        if !gname.is_empty() {
            g.gpu_name = gname;
        }
        g.gpu_cores = gcores;
    }
    loop {
        let prev = snap.lock().map(|s| s.net.clone()).unwrap_or_default();
        let mut n = read_net_info(&prev);
        let (online, lat) = check_online();
        n.online = online;
        n.latency_ms = lat;
        n.checked = true;
        let changed = n.iface != last_iface || n.private_ip != prev.private_ip;
        if online && (tick % 30 == 0 || changed || n.public_ip.is_none()) {
            public_ip_info(&mut n);
        }
        last_iface = n.iface.clone();
        if let Ok(mut g) = snap.lock() {
            g.net = n;
        }
        if tick % 2 == 0 {
            let t = top_net();
            if let Ok(mut g) = snap.lock() {
                g.top_net = t;
            }
        }
        if tick % 12 == 0 {
            let p = read_phys_disks();
            let (sr, sw) = crate::reports::query_ssd_smart_totals();
            if let Ok(mut g) = snap.lock() {
                g.phys = p;
                if sr.is_some() {
                    g.ssd_lifetime_read = sr;
                }
                if sw.is_some() {
                    g.ssd_lifetime_write = sw;
                }
            }
        }
        if tick % 30 == 0 {
            let b = read_bt();
            if let Ok(mut g) = snap.lock() {
                g.bt = b;
            }
        }
        tick += 1;
        std::thread::sleep(Duration::from_secs(10));
    }
}

// ---------------------------------------------------------------- Free Up RAM

/// Block size and limit decoded from the original (valloc 0x10000000, at most 80 blocks).
pub const RAM_BLOCK: usize = 256 * 1024 * 1024;
pub const RAM_MAX_BLOCKS: usize = 80;
/// Share of reclaimable memory used, leaving a margin (estimated).
pub const RAM_SAFETY: f64 = 0.85;

/// Fills memory with random data in 256 MiB blocks so macOS drops inactive and cached pages,
/// then releases it. Stops early when memory pressure rises. Returns bytes of free memory gained.
pub fn free_ram(job: Option<&Shared>) -> u64 {
    let before = vm_stat();
    let free_before = (before.free + before.speculative) * before.page;
    let reclaimable = (before.free + before.speculative + before.inactive + before.purgeable) * before.page;
    let n = ((reclaimable as f64 * RAM_SAFETY) as usize / RAM_BLOCK).min(RAM_MAX_BLOCKS);
    let mut blocks: Vec<Vec<u64>> = Vec::with_capacity(n);
    let mut seed: u64 = now_secs() as u64 ^ 0x9E37_79B9_7F4A_7C15;
    for i in 0..n {
        if let Some(j) = job {
            set(j, i as f32 / n.max(1) as f32 * 0.9, "Making room in memory…");
            if crate::scan::cancelled(j) {
                break;
            }
        }
        if pressure_level() >= 2 {
            break;
        }
        let mut v = vec![0u64; RAM_BLOCK / 8];
        for x in v.iter_mut() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *x = seed;
        }
        blocks.push(v);
    }
    drop(blocks);
    std::thread::sleep(Duration::from_millis(800));
    let after = vm_stat();
    let free_after = (after.free + after.speculative) * after.page;
    free_after.saturating_sub(free_before)
}

pub fn spawn_free_ram() -> Shared {
    let job: Shared = Arc::new(Mutex::new(crate::scan::Job { status: "Starting…".into(), ..Default::default() }));
    let j = job.clone();
    std::thread::spawn(move || {
        let freed = free_ram(Some(&j));
        if let Ok(mut g) = j.lock() {
            g.frac = 1.0;
            g.done = true;
            g.clean = Some(crate::scan::CleanOutput { bytes: freed, items: 1, errors: vec![], tasks_run: vec!["freeram".into()] });
        }
    });
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_linux_batteries() {
        let dir = std::env::temp_dir().join(format!("neatcraft-power-{}", std::process::id()));
        let put = |dev: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(dir.join(dev)).unwrap();
            for (k, v) in files {
                std::fs::write(dir.join(dev).join(k), format!("{v}\n")).unwrap();
            }
        };
        put("AC", &[("type", "Mains"), ("online", "0")]);
        put("hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("capacity", "7")]);
        put("BAT0", &[
            ("type", "Battery"), ("status", "Discharging"), ("capacity", "50"), ("cycle_count", "120"), ("voltage_now", "12000000"),
            ("voltage_min_design", "12000000"), ("energy_full_design", "60000000"), ("energy_full", "48000000"), ("energy_now", "24000000"), ("power_now", "12000000"),
        ]);
        let b = read_power_supply(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(b.present && !b.external && !b.charging);
        assert_eq!((b.percent, b.cycles, b.minutes_left), (50.0, 120, Some(120)));
        assert_eq!((b.design_mah, b.max_mah, b.health_pct), (5000.0, 4000.0, 80.0));
    }
}
