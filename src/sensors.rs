//! Hardware sensors read straight from macOS: temperatures, voltages and currents through the
//! HID sensor hub (Apple silicon), and fans/power/temperatures through the SMC.
//! Readings only: nothing is ever written to the hardware.

#![allow(non_upper_case_globals, non_snake_case, clippy::missing_safety_doc)]

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::{c_void, CStr, CString};
    use std::os::raw::c_char;

    type CFTypeRef = *const c_void;
    type CFAllocatorRef = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFStringCreateWithCString(alloc: CFAllocatorRef, s: *const c_char, enc: u32) -> CFTypeRef;
        fn CFNumberCreate(alloc: CFAllocatorRef, kind: isize, value: *const c_void) -> CFTypeRef;
        fn CFDictionaryCreate(
            alloc: CFAllocatorRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            n: isize,
            kcb: *const c_void,
            vcb: *const c_void,
        ) -> CFTypeRef;
        fn CFArrayGetCount(a: CFTypeRef) -> isize;
        fn CFArrayGetValueAtIndex(a: CFTypeRef, i: isize) -> CFTypeRef;
        fn CFStringGetCString(s: CFTypeRef, buf: *mut c_char, size: isize, enc: u32) -> bool;
        fn CFGetTypeID(t: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFRelease(t: CFTypeRef);
    }

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOHIDEventSystemClientCreate(alloc: CFAllocatorRef) -> CFTypeRef;
        fn IOHIDEventSystemClientSetMatching(client: CFTypeRef, matching: CFTypeRef) -> i32;
        fn IOHIDEventSystemClientCopyServices(client: CFTypeRef) -> CFTypeRef;
        fn IOHIDServiceClientCopyProperty(service: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn IOHIDServiceClientCopyEvent(service: CFTypeRef, kind: i64, options: i32, ts: i64) -> CFTypeRef;
        fn IOHIDEventGetFloatValue(event: CFTypeRef, field: i32) -> f64;

        fn IOServiceMatching(name: *const c_char) -> CFTypeRef;
        fn IOServiceGetMatchingService(main_port: u32, matching: CFTypeRef) -> u32;
        fn IOServiceOpen(service: u32, task: u32, kind: u32, conn: *mut u32) -> i32;
        fn IOServiceClose(conn: u32) -> i32;
        fn IOObjectRelease(obj: u32) -> i32;
        fn IOConnectCallStructMethod(conn: u32, selector: u32, input: *const c_void, in_size: usize, output: *mut c_void, out_size: *mut usize) -> i32;
    }

    extern "C" {
        static mach_task_self_: u32;
    }

    const UTF8: u32 = 0x0800_0100;
    const EV_TEMPERATURE: i64 = 15;
    const EV_POWER: i64 = 25;

    unsafe fn cfstr(s: &str) -> CFTypeRef {
        let c = CString::new(s).unwrap_or_default();
        CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8)
    }

    unsafe fn cfnum(v: i32) -> CFTypeRef {
        CFNumberCreate(std::ptr::null(), 3, &v as *const i32 as *const c_void)
    }

    unsafe fn to_string(s: CFTypeRef) -> Option<String> {
        if s.is_null() || CFGetTypeID(s) != CFStringGetTypeID() {
            return None;
        }
        let mut buf = [0 as c_char; 256];
        if CFStringGetCString(s, buf.as_mut_ptr(), 256, UTF8) {
            Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().to_string())
        } else {
            None
        }
    }

    pub fn hid_read(page: i32, usage: i32, kind: i64) -> Vec<(String, f64)> {
        let mut out = vec![];
        unsafe {
            let client = IOHIDEventSystemClientCreate(std::ptr::null());
            if client.is_null() {
                return out;
            }
            let keys = [cfstr("PrimaryUsagePage"), cfstr("PrimaryUsage")];
            let vals = [cfnum(page), cfnum(usage)];
            let dict = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                vals.as_ptr(),
                2,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            );
            IOHIDEventSystemClientSetMatching(client, dict);
            let services = IOHIDEventSystemClientCopyServices(client);
            if !services.is_null() {
                let product = cfstr("Product");
                let n = CFArrayGetCount(services);
                for i in 0..n {
                    let svc = CFArrayGetValueAtIndex(services, i);
                    if svc.is_null() {
                        continue;
                    }
                    let name_ref = IOHIDServiceClientCopyProperty(svc, product);
                    let name = to_string(name_ref).unwrap_or_else(|| format!("Sensor {i}"));
                    if !name_ref.is_null() {
                        CFRelease(name_ref);
                    }
                    let ev = IOHIDServiceClientCopyEvent(svc, kind, 0, 0);
                    if !ev.is_null() {
                        let v = IOHIDEventGetFloatValue(ev, (kind << 16) as i32);
                        CFRelease(ev);
                        if v.is_finite() && v != 0.0 {
                            out.push((name, v));
                        }
                    }
                }
                CFRelease(product);
                CFRelease(services);
            }
            for k in keys {
                CFRelease(k);
            }
            for v in vals {
                CFRelease(v);
            }
            if !dict.is_null() {
                CFRelease(dict);
            }
            CFRelease(client);
        }
        out
    }

    pub fn read_all(smc: Option<&Smc>) -> Readings {
        let mut r = Readings::default();
        for (name, v) in hid_read(0xff00, 5, EV_TEMPERATURE) {
            if (-20.0..150.0).contains(&v) {
                r.temps.push((friendly(&name), v));
            }
        }
        for (name, v) in hid_read(0xff08, 3, EV_POWER) {
            r.voltages.push((name, if v.abs() > 100.0 { v / 1000.0 } else { v }));
        }
        for (name, v) in hid_read(0xff08, 2, EV_POWER) {
            r.currents.push((name, if v.abs() > 100.0 { v / 1000.0 } else { v }));
        }
        let cpu: Vec<f64> = r.temps.iter().filter(|(n, _)| n.starts_with("CPU")).map(|(_, v)| *v).collect();
        r.cpu_temp = avg(&cpu);
        let gpu: Vec<f64> = r.temps.iter().filter(|(n, _)| n.to_lowercase().contains("gpu")).map(|(_, v)| *v).collect();
        r.gpu_temp = avg(&gpu);
        if let Some(smc) = smc {
            let n = smc.read("FNum").unwrap_or(0.0) as usize;
            for i in 0..n.min(4) {
                let rpm = smc.read(&format!("F{i}Ac")).unwrap_or(0.0);
                let fan = Fan {
                    name: if n == 1 { "Fan".into() } else if i == 0 { "Left fan".into() } else { "Right fan".into() },
                    rpm,
                    min: smc.read(&format!("F{i}Mn")).unwrap_or(0.0),
                    max: smc.read(&format!("F{i}Mx")).unwrap_or(0.0),
                };
                r.fans.push(fan);
            }
            r.system_watts = smc.read("PSTR").filter(|w| *w > 0.0 && *w < 500.0);
            if r.temps.is_empty() {
                for (k, name) in [("TC0P", "CPU proximity"), ("TC0D", "CPU die"), ("TC0E", "CPU 1"), ("TG0P", "GPU proximity"), ("TG0D", "GPU die"), ("TB0T", "Battery"), ("TM0P", "Memory"), ("Ts0P", "Palm rest"), ("TH0P", "SSD")] {
                    if let Some(v) = smc.read(k) {
                        if v > 1.0 && v < 150.0 {
                            r.temps.push((name.into(), v));
                        }
                    }
                }
                r.cpu_temp = r.temps.iter().find(|(n, _)| n.starts_with("CPU")).map(|(_, v)| *v);
                r.gpu_temp = r.temps.iter().find(|(n, _)| n.starts_with("GPU")).map(|(_, v)| *v);
            }
        }
        r.temps.sort_by(|a, b| a.0.cmp(&b.0));
        r
    }

    pub fn smc_open() -> Option<u32> {
        unsafe {
            let name = CString::new("AppleSMC").ok()?;
            let svc = IOServiceGetMatchingService(0, IOServiceMatching(name.as_ptr()));
            if svc == 0 {
                return None;
            }
            let mut conn = 0u32;
            let r = IOServiceOpen(svc, mach_task_self_, 0, &mut conn);
            IOObjectRelease(svc);
            if r != 0 { None } else { Some(conn) }
        }
    }

    pub fn smc_call(conn: u32, input: &SmcData) -> Option<SmcData> {
        let mut out = SmcData::default();
        let mut size = std::mem::size_of::<SmcData>();
        let r = unsafe {
            IOConnectCallStructMethod(
                conn,
                2,
                input as *const SmcData as *const c_void,
                std::mem::size_of::<SmcData>(),
                &mut out as *mut SmcData as *mut c_void,
                &mut size,
            )
        };
        if r != 0 || out.result != 0 { None } else { Some(out) }
    }

    pub fn smc_close(conn: u32) {
        unsafe {
            IOServiceClose(conn);
        }
    }
}

// ---------------------------------------------------------------- SMC

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SmcVers {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SmcPLimit {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SmcKeyInfo {
    size: u32,
    kind: u32,
    attributes: u8,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SmcData {
    key: u32,
    vers: SmcVers,
    limit: SmcPLimit,
    info: SmcKeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

pub struct Smc {
    conn: u32,
}

fn fourcc(s: &str) -> u32 {
    let b = s.as_bytes();
    if b.len() != 4 {
        return 0;
    }
    ((b[0] as u32) << 24) | ((b[1] as u32) << 16) | ((b[2] as u32) << 8) | b[3] as u32
}

impl Smc {
    pub fn open() -> Option<Smc> {
        #[cfg(target_os = "macos")]
        {
            mac::smc_open().map(|conn| Smc { conn })
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    fn call(&self, input: &SmcData) -> Option<SmcData> {
        #[cfg(target_os = "macos")]
        {
            mac::smc_call(self.conn, input)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (self.conn, input);
            None
        }
    }

    /// Reads a key and decodes it to a number.
    pub fn read(&self, key: &str) -> Option<f64> {
        let input = SmcData { key: fourcc(key), data8: 9, ..Default::default() };
        let info = self.call(&input)?.info;
        if info.size == 0 || info.size > 32 {
            return None;
        }
        let input = SmcData { key: fourcc(key), data8: 5, info, ..Default::default() };
        let out = self.call(&input)?;
        let b = &out.bytes;
        let kind = info.kind;
        let v = if kind == fourcc("flt ") {
            f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64
        } else if kind == fourcc("fpe2") {
            u16::from_be_bytes([b[0], b[1]]) as f64 / 4.0
        } else if kind == fourcc("sp78") {
            i16::from_be_bytes([b[0], b[1]]) as f64 / 256.0
        } else if kind == fourcc("ui8 ") {
            b[0] as f64
        } else if kind == fourcc("ui16") {
            u16::from_be_bytes([b[0], b[1]]) as f64
        } else if kind == fourcc("ui32") {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64
        } else if kind == fourcc("fp88") {
            u16::from_be_bytes([b[0], b[1]]) as f64 / 256.0
        } else {
            return None;
        };
        v.is_finite().then_some(v)
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        mac::smc_close(self.conn);
    }
}

// ---------------------------------------------------------------- public readings

#[derive(Clone, Debug, Default)]
pub struct Fan {
    pub name: String,
    pub rpm: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Readings {
    /// (sensor name, °C)
    pub temps: Vec<(String, f64)>,
    pub voltages: Vec<(String, f64)>,
    pub currents: Vec<(String, f64)>,
    pub fans: Vec<Fan>,
    pub system_watts: Option<f64>,
    pub cpu_temp: Option<f64>,
    pub gpu_temp: Option<f64>,
}

fn avg(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

fn friendly(name: &str) -> String {
    let l = name.to_lowercase();
    let pretty = if l.contains("tdie") {
        format!("CPU die {}", name.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
    } else if l.contains("tdev") {
        format!("Chip area {}", name.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
    } else if l.contains("gas gauge") || l.contains("battery") {
        "Battery".to_string()
    } else if l.contains("nand") {
        "SSD".to_string()
    } else if l.contains("tcal") {
        "Calibration".to_string()
    } else {
        name.to_string()
    };
    pretty.trim().to_string()
}

pub fn read_all(smc: Option<&Smc>) -> Readings {
    #[cfg(target_os = "macos")]
    {
        mac::read_all(smc)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = smc;
        let mut r = Readings::default();
        if let Ok(rd) = std::fs::read_dir("/sys/class/thermal") {
            for e in rd.flatten() {
                let p = e.path();
                if let (Ok(name), Ok(t)) = (std::fs::read_to_string(p.join("type")), std::fs::read_to_string(p.join("temp"))) {
                    if let Ok(mv) = t.trim().parse::<f64>() {
                        let c = mv / 1000.0;
                        if (-20.0..150.0).contains(&c) {
                            r.temps.push((name.trim().to_string(), c));
                        }
                    }
                }
            }
        }
        r.cpu_temp = r.temps.iter().find(|(n, _)| n.to_lowercase().contains("cpu") || n.to_lowercase().contains("pkg")).or_else(|| r.temps.first()).map(|(_, v)| *v);
        r
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = smc;
        Readings::default()
    }
}

/// Fan speed a saved profile asks for at a temperature (linear between points).
pub fn profile_fan_percent(points: &[(f32, f32)], temp: f32) -> f32 {
    if points.is_empty() {
        return 0.0;
    }
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if temp <= pts[0].0 {
        return pts[0].1;
    }
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if temp <= b.0 {
            let t = (temp - a.0) / (b.0 - a.0).max(0.001);
            return a.1 + (b.1 - a.1) * t;
        }
    }
    pts.last().map(|p| p.1).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout() {
        assert_eq!(std::mem::size_of::<super::SmcData>(), 80);
    }
    #[test]
    fn fan_curve() {
        let p = [(40.0, 0.0), (70.0, 30.0), (90.0, 100.0)];
        assert_eq!(super::profile_fan_percent(&p, 30.0), 0.0);
        assert!((super::profile_fan_percent(&p, 80.0) - 65.0).abs() < 0.01);
    }
}
