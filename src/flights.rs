//! Live aircraft positions from adsb.lol, a volunteer ADS-B receiver network.
//!
//! adsb.lol publishes its API and data under the Open Database License (ODbL) with no key, which
//! is what lets a freely distributed app use it. Credit is shown on the map. It has no published
//! request limit, so this stays gentle: one request at a time, spaced out, only while the Live
//! Flights page is open, and backing off when the service says no.

use crate::weather_pro::haversine_km;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const CREDIT: &str = "Flights: adsb.lol contributors (ODbL)";
pub const CREDIT_URL: &str = "https://adsb.lol";
/// Usual routes by callsign, public domain (CC0), from the Virtual Radar Server project.
const ROUTES: &str = "https://raw.githubusercontent.com/vradarserver/standing-data/main/routes/schema-01";
const BASE: &str = "https://api.adsb.lol";
/// The API answers for a circle of at most this many nautical miles.
const MAX_NM: f64 = 250.0;
const KM_PER_NM: f64 = 1.852;
const MAX_CELLS: usize = 12;
/// Pause between any two requests, and the least time before the same area is asked for again.
const SPACING: Duration = Duration::from_millis(1500);
const CELL_REFRESH: Duration = Duration::from_secs(8);
/// An aircraft leaves the map when its last position is older than this.
const STALE_SECS: f64 = 90.0;
const TRAIL_MAX: usize = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Jet,
    Heavy,
    Light,
    Helicopter,
    Glider,
    Vehicle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aircraft {
    pub hex: String,
    pub callsign: String,
    pub reg: String,
    pub type_code: String,
    pub type_name: String,
    pub owner: String,
    pub year: String,
    pub kind: Kind,
    pub military: bool,
    pub lat: f64,
    pub lon: f64,
    /// Unix seconds when the aircraft was at `lat`, `lon`.
    pub pos_at: f64,
    pub on_ground: bool,
    pub alt_ft: Option<f64>,
    pub gs_kt: Option<f64>,
    pub track: Option<f64>,
    pub vs_fpm: Option<f64>,
    pub squawk: String,
    pub mach: Option<f64>,
    pub selected_alt_ft: Option<f64>,
    pub oat_c: Option<f64>,
    pub wind: Option<(f64, f64)>,
    /// How the position was received: "adsb_icao", "mlat", "tisb_icao" and so on.
    pub source: String,
}

impl Aircraft {
    /// Best name to show: callsign, else tail number, else transponder code.
    pub fn title(&self) -> &str {
        [&self.callsign, &self.reg, &self.hex].into_iter().find(|s| !s.is_empty()).map_or("", |s| s)
    }

    pub fn emergency(&self) -> Option<&'static str> {
        match self.squawk.as_str() {
            "7700" => Some("General emergency"),
            "7600" => Some("Radio failure"),
            "7500" => Some("Unlawful interference"),
            _ => None,
        }
    }

    /// Where the aircraft should be now, carried forward along its track from the last report.
    pub fn position_at(&self, now: f64) -> (f64, f64) {
        let (Some(gs), Some(track)) = (self.gs_kt, self.track) else { return (self.lat, self.lon) };
        if self.on_ground || gs < 30.0 {
            return (self.lat, self.lon);
        }
        // Past half a minute a guess is worse than the last known place.
        let km = gs * KM_PER_NM / 3600.0 * (now - self.pos_at).clamp(0.0, 30.0);
        let r = track.to_radians();
        let lat = self.lat + km * r.cos() / 111.2;
        (lat, self.lon + km * r.sin() / (111.2 * self.lat.to_radians().cos().max(0.01)))
    }
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn kind_of(category: &str, type_code: &str) -> Kind {
    match category {
        "A1" => Kind::Light,
        "A5" => Kind::Heavy,
        "A7" => Kind::Helicopter,
        "B1" | "B2" | "B3" | "B4" => Kind::Glider,
        c if c.starts_with('C') => Kind::Vehicle,
        // Not reported, so go by the type: species, then wake class.
        "" | "A0" => match type_info(type_code).map(|t| t.1) {
            Some(c) if c.starts_with('H') || c.starts_with('G') => Kind::Helicopter,
            Some(c) if c.ends_with('L') => Kind::Light,
            Some(c) if c.ends_with('H') || c.ends_with('J') => Kind::Heavy,
            _ => Kind::Jet,
        },
        _ => Kind::Jet,
    }
}

/// Name and class ("LM" is a landplane with medium wake) of an ICAO aircraft type code.
fn type_info(code: &str) -> Option<(&'static str, &'static str)> {
    static T: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    T.get_or_init(|| {
        include_str!("../assets/flights/types.tsv")
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                Some((f.next()?, (f.next()?, f.next()?)))
            })
            .collect()
    })
    .get(code)
    .copied()
}

pub fn parse_aircraft(v: &Value, now: f64) -> Option<Aircraft> {
    let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let n = |k: &str| v[k].as_f64();
    let (lat, lon) = (n("lat")?, n("lon")?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let on_ground = v["alt_baro"].as_str() == Some("ground");
    let type_code = s("t");
    Some(Aircraft {
        hex: s("hex"),
        callsign: s("flight"),
        reg: s("r"),
        kind: kind_of(v["category"].as_str().unwrap_or(""), &type_code),
        type_name: type_info(&type_code).map(|t| t.0.to_string()).unwrap_or_else(|| s("desc")),
        type_code,
        owner: s("ownOp"),
        year: s("year"),
        military: v["dbFlags"].as_i64().unwrap_or(0) & 1 == 1,
        lat,
        lon,
        pos_at: now - n("seen_pos").unwrap_or(0.0),
        on_ground,
        alt_ft: if on_ground { None } else { n("alt_baro").or(n("alt_geom")) },
        gs_kt: n("gs"),
        track: n("track").or(n("true_heading")),
        vs_fpm: n("baro_rate").or(n("geom_rate")),
        squawk: s("squawk"),
        mach: n("mach"),
        selected_alt_ft: n("nav_altitude_mcp").or(n("nav_altitude_fms")),
        oat_c: n("oat"),
        wind: n("wd").zip(n("ws")),
        source: s("type"),
    })
}

/// A circle to ask the API for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub lat: f64,
    pub lon: f64,
    pub nm: u32,
}

impl Cell {
    fn key(&self) -> (i32, i32, u32) {
        ((self.lat * 100.0).round() as i32, (self.lon * 100.0).round() as i32, self.nm)
    }
}

/// Circles that cover a view, nearest its centre first, and whether they cover all of it.
/// Wide views use a fixed world grid, so panning reuses the areas already loaded.
pub fn cells_for_view(center: (f64, f64), south: f64, north: f64, lon_span: f64) -> (Vec<Cell>, bool) {
    let corner = haversine_km(center.0, center.1, if center.0 >= 0.0 { south } else { north }, center.1 + lon_span / 2.0) / KM_PER_NM;
    if corner <= MAX_NM && lon_span < 60.0 {
        // Round so that small pans keep the same circle.
        let q = |v: f64| (v * 4.0).round() / 4.0;
        let nm = ((corner + 20.0) / 25.0).ceil() * 25.0;
        return (vec![Cell { lat: q(center.0), lon: q(center.1), nm: nm.min(MAX_NM) as u32 }], true);
    }
    // A square inscribed in the circle has sides of 353 NM, or 5.9 degrees of latitude.
    let side = 5.8;
    let mut out = Vec::new();
    let mut row = (south / side).floor() as i32;
    while row as f64 * side < north {
        let lat = (row as f64 + 0.5) * side;
        // The widest edge of the row is the one nearest the equator.
        let widest = (lat.abs() - side / 2.0).max(0.0).to_radians().cos().max(0.05);
        let cols = (360.0 * widest / side).ceil();
        let step = 360.0 / cols;
        let first = ((center.1 - lon_span / 2.0) / step).floor() as i32;
        let last = ((center.1 + lon_span / 2.0) / step).ceil() as i32;
        for c in first..last {
            let lon = ((c as f64 + 0.5) * step + 180.0).rem_euclid(360.0) - 180.0;
            if lat.abs() < 89.0 {
                out.push(Cell { lat, lon, nm: MAX_NM as u32 });
            }
        }
        row += 1;
    }
    out.sort_by(|a, b| haversine_km(center.0, center.1, a.lat, a.lon).total_cmp(&haversine_km(center.0, center.1, b.lat, b.lon)));
    out.dedup_by_key(|c| c.key());
    let all = out.len() <= MAX_CELLS;
    out.truncate(MAX_CELLS);
    (out, all)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub code: String,
    pub city: String,
    pub lat: f64,
    pub lon: f64,
}

/// The usual airports for a callsign. This comes from a list of known routes, not a live schedule.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub stops: Vec<Stop>,
}

impl Route {
    /// Extra distance, in km, of flying between two stops by way of `at`.
    fn detour(w: &[Stop], at: (f64, f64)) -> f64 {
        haversine_km(w[0].lat, w[0].lon, at.0, at.1) + haversine_km(at.0, at.1, w[1].lat, w[1].lon) - haversine_km(w[0].lat, w[0].lon, w[1].lat, w[1].lon)
    }

    /// The leg being flown: the pair of stops with the smallest detour through `at`. None when the
    /// aircraft is nowhere near any leg, which means that the list is wrong for this flight.
    pub fn leg(&self, at: (f64, f64)) -> Option<(&Stop, &Stop)> {
        let w = self.stops.windows(2).min_by(|a, b| Self::detour(a, at).total_cmp(&Self::detour(b, at)))?;
        let direct = haversine_km(w[0].lat, w[0].lon, w[1].lat, w[1].lon);
        (Self::detour(w, at) <= 100.0 + direct * 0.25).then_some((&w[0], &w[1]))
    }
}

/// Splits an airline callsign into its code and its number without leading zeros, the way the
/// route list spells them.
fn split_callsign(cs: &str) -> Option<(&str, &str)> {
    if cs.len() < 4 || !cs.is_ascii() {
        return None;
    }
    let (code, num) = cs.split_at(3);
    if !code.bytes().all(|b| b.is_ascii_uppercase()) || !num.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let short = num.trim_start_matches('0');
    let num = if short.starts_with(|c: char| c.is_ascii_digit()) { short } else { &num[num.len() - short.len() - 1..] };
    Some((code, num))
}

/// Finds a callsign in one of the route list's CSV files: Callsign,Code,Number,AirlineCode,AirportCodes.
fn find_route(csv: &str, code: &str, num: &str) -> Option<Route> {
    let want = format!("{code}{num},");
    let line = csv.lines().find(|l| l.starts_with(&want))?;
    let stops: Vec<Stop> = line
        .trim()
        .rsplit(',')
        .next()?
        .split('-')
        .filter_map(|icao| {
            let a = crate::map_view::airports().iter().find(|a| a.icao == icao)?;
            Some(Stop { code: a.iata.into(), city: a.city.into(), lat: a.lat, lon: a.lon })
        })
        .collect();
    (stops.len() > 1).then_some(Route { stops })
}

#[derive(Clone, Debug)]
pub enum RouteState {
    Loading,
    Known(Route),
    Unknown,
    /// Couldn't load the list. Tried again after a minute.
    Failed(Instant),
}

#[derive(Clone, Copy, Debug)]
pub struct TrailPoint {
    pub at: f64,
    pub lat: f64,
    pub lon: f64,
    pub alt_ft: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lookup {
    Idle,
    Searching,
    /// Transponder code of the aircraft found.
    Found(String),
    NotFound(String),
    Failed,
}

#[derive(Default)]
struct Shared {
    aircraft: HashMap<String, Aircraft>,
    /// Rebuilt after each response, so that drawing doesn't copy every aircraft on every frame.
    list: Arc<Vec<Aircraft>>,
    trails: HashMap<String, Vec<TrailPoint>>,
    cells: Vec<Cell>,
    fetched: HashMap<(i32, i32, u32), Instant>,
    keep_hex: Option<String>,
    touched: Option<Instant>,
    running: bool,
    last_ok: Option<Instant>,
    error: Option<String>,
    routes: HashMap<String, RouteState>,
    route_files: HashMap<String, Arc<str>>,
    lookup: Option<Lookup>,
}

impl Shared {
    fn merge(&mut self, v: &Value) -> usize {
        let t = now();
        let mut n = 0;
        for a in v["ac"].as_array().into_iter().flatten().filter_map(|a| parse_aircraft(a, t)) {
            if a.hex.is_empty() || t - a.pos_at > STALE_SECS {
                continue;
            }
            n += 1;
            let trail = self.trails.entry(a.hex.clone()).or_default();
            if trail.last().is_none_or(|p| a.pos_at - p.at > 4.0) {
                trail.push(TrailPoint { at: a.pos_at, lat: a.lat, lon: a.lon, alt_ft: a.alt_ft.unwrap_or(0.0) });
                if trail.len() > TRAIL_MAX {
                    trail.remove(0);
                }
            }
            self.aircraft.insert(a.hex.clone(), a);
        }
        self.aircraft.retain(|_, a| t - a.pos_at <= STALE_SECS);
        let live = &self.aircraft;
        self.trails.retain(|k, _| live.contains_key(k));
        let mut list: Vec<Aircraft> = self.aircraft.values().cloned().collect();
        // Highest last, so that cruising traffic is drawn over aircraft on the ground.
        list.sort_by(|a, b| a.alt_ft.unwrap_or(-1.0).total_cmp(&b.alt_ft.unwrap_or(-1.0)).then_with(|| a.hex.cmp(&b.hex)));
        self.list = Arc::new(list);
        self.last_ok = Some(Instant::now());
        self.error = None;
        n
    }
}

/// What the page needs to draw one frame.
pub struct Snapshot {
    pub list: Arc<Vec<Aircraft>>,
    pub last_ok: Option<Instant>,
    pub error: Option<String>,
}

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<Shared>>);

enum FetchError {
    /// The service asked us to slow down, with the seconds it named.
    Busy(Option<u64>),
    Other(String),
}

fn base() -> String {
    // Lets the page be tested against a recorded response.
    std::env::var("NEATCRAFT_FLIGHTS_URL").unwrap_or_else(|_| BASE.into())
}

fn get(agent: &ureq::Agent, path: &str) -> Result<Value, FetchError> {
    match agent.get(&format!("{}{path}", base())).call() {
        Ok(r) => r.into_json().map_err(|e| FetchError::Other(e.to_string())),
        Err(ureq::Error::Status(429 | 503, r)) => Err(FetchError::Busy(r.header("retry-after").and_then(|s| s.parse().ok()))),
        Err(ureq::Error::Status(code, _)) => Err(FetchError::Other(format!("adsb.lol answered with error {code}"))),
        Err(_) => Err(FetchError::Other("Couldn't reach adsb.lol".into())),
    }
}

/// Keeps only characters that callsigns, tail numbers and hex codes use, so that they are safe in a URL.
fn clean(q: &str) -> String {
    q.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(12).collect::<String>().to_uppercase()
}

impl Feed {
    /// Tells the feed what is on screen. Loading runs while this keeps being called.
    pub fn watch(&self, cells: Vec<Cell>, keep_hex: Option<String>) {
        let Ok(mut s) = self.0.lock() else { return };
        s.cells = cells;
        s.keep_hex = keep_hex;
        s.touched = Some(Instant::now());
        if !s.running {
            s.running = true;
            let me = self.clone();
            std::thread::spawn(move || me.run());
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        match self.0.lock() {
            Ok(s) => Snapshot { list: s.list.clone(), last_ok: s.last_ok, error: s.error.clone() },
            Err(_) => Snapshot { list: Arc::default(), last_ok: None, error: None },
        }
    }

    pub fn trail(&self, hex: &str) -> Vec<TrailPoint> {
        self.0.lock().ok().and_then(|s| s.trails.get(hex).cloned()).unwrap_or_default()
    }

    /// The next request to make: the selected aircraft if the view no longer covers it, else the
    /// area that has waited longest.
    fn next_path(&self) -> Option<(String, Option<Cell>)> {
        let mut s = self.0.lock().ok()?;
        if let Some(a) = s.keep_hex.as_ref().and_then(|h| s.aircraft.get(h)) {
            let covered = s.cells.iter().any(|c| haversine_km(c.lat, c.lon, a.lat, a.lon) < c.nm as f64 * KM_PER_NM);
            if !covered && now() - a.pos_at > 10.0 {
                return Some((format!("/v2/hex/{}", clean(&a.hex).to_lowercase()), None));
            }
        }
        s.fetched.retain(|_, t| t.elapsed() < Duration::from_secs(300));
        // Areas not loaded yet come first, in order from the centre.
        let c = match s.cells.iter().find(|c| !s.fetched.contains_key(&c.key())) {
            Some(c) => *c,
            None => *s.cells.iter().max_by_key(|c| s.fetched[&c.key()].elapsed()).filter(|c| s.fetched[&c.key()].elapsed() > CELL_REFRESH)?,
        };
        Some((format!("/v2/lat/{:.2}/lon/{:.2}/dist/{}", c.lat, c.lon, c.nm), Some(c)))
    }

    fn run(&self) {
        let agent = crate::weather_pro::agent();
        let mut fails = 0u32;
        loop {
            {
                let Ok(mut s) = self.0.lock() else { return };
                if s.touched.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                    s.running = false;
                    return;
                }
            }
            let Some((path, cell)) = self.next_path() else {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            };
            let result = get(&agent, &path);
            let mut pause = SPACING;
            if let Ok(mut s) = self.0.lock() {
                match result {
                    Ok(v) => {
                        fails = 0;
                        s.merge(&v);
                        if let Some(c) = cell {
                            s.fetched.insert(c.key(), Instant::now());
                        }
                    }
                    Err(e) => {
                        fails += 1;
                        let mut secs = (4u64 << fails.min(5)).min(120);
                        s.error = Some(match e {
                            FetchError::Busy(wait) => {
                                secs = secs.max(wait.unwrap_or(0)).min(600);
                                "adsb.lol is busy. Trying again shortly".into()
                            }
                            FetchError::Other(m) => m,
                        });
                        pause = Duration::from_secs(secs);
                    }
                }
            }
            // Wait in short steps so that closing the page ends the thread promptly.
            let until = Instant::now() + pause;
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(200).min(pause));
                let idle = self.0.lock().map(|s| s.touched.is_none_or(|t| t.elapsed() > Duration::from_secs(5))).unwrap_or(true);
                if idle {
                    break;
                }
            }
        }
    }

    /// The usual route of a callsign. The first call starts loading it. The list comes in one file
    /// per airline, so looking up a route reveals the airline but not the flight.
    pub fn route(&self, a: &Aircraft) -> RouteState {
        let cs = a.callsign.to_uppercase();
        let Some((code, num)) = split_callsign(&cs) else { return RouteState::Unknown };
        let Ok(mut s) = self.0.lock() else { return RouteState::Unknown };
        match s.routes.get(&cs) {
            Some(RouteState::Failed(at)) if at.elapsed() > Duration::from_secs(60) => {}
            Some(r) => return r.clone(),
            None => {}
        }
        // Airlines with many flights have one file per first digit instead.
        let files = [format!("{code}-all"), format!("{code}-{}", &num[..1])];
        if let Some(csv) = files.iter().find_map(|f| s.route_files.get(f)) {
            let r = find_route(csv, code, num).map_or(RouteState::Unknown, RouteState::Known);
            s.routes.insert(cs, r.clone());
            return r;
        }
        s.routes.insert(cs.clone(), RouteState::Loading);
        drop(s);
        let (me, code, num) = (self.0.clone(), code.to_string(), num.to_string());
        std::thread::spawn(move || {
            let agent = crate::weather_pro::agent();
            let mut out = RouteState::Unknown;
            for f in files {
                match agent.get(&format!("{ROUTES}/{}/{f}.csv", &code[..1])).call() {
                    Ok(r) => {
                        out = match r.into_string() {
                            Ok(csv) => {
                                let st = find_route(&csv, &code, &num).map_or(RouteState::Unknown, RouteState::Known);
                                if let Ok(mut s) = me.lock() {
                                    s.route_files.insert(f, csv.into());
                                }
                                st
                            }
                            Err(_) => RouteState::Failed(Instant::now()),
                        };
                        break;
                    }
                    Err(ureq::Error::Status(404, _)) => {}
                    Err(_) => {
                        out = RouteState::Failed(Instant::now());
                        break;
                    }
                }
            }
            if let Ok(mut s) = me.lock() {
                s.routes.insert(cs, out);
            }
        });
        RouteState::Loading
    }

    /// Looks for an aircraft anywhere in the world by callsign, then by tail number.
    pub fn lookup(&self, q: &str) {
        let q = clean(q);
        if q.len() < 2 {
            return;
        }
        if let Ok(mut s) = self.0.lock() {
            s.lookup = Some(Lookup::Searching);
        }
        let me = self.0.clone();
        std::thread::spawn(move || {
            let agent = crate::weather_pro::agent();
            let mut out = Lookup::NotFound(q.clone());
            for kind in ["callsign", "registration"] {
                match get(&agent, &format!("/v2/{kind}/{q}")) {
                    Ok(v) => {
                        let hit = v["ac"].as_array().into_iter().flatten().find_map(|a| parse_aircraft(a, now()));
                        if let Some(a) = hit {
                            if let Ok(mut s) = me.lock() {
                                s.merge(&v);
                            }
                            out = Lookup::Found(a.hex);
                            break;
                        }
                    }
                    Err(_) => {
                        out = Lookup::Failed;
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            if let Ok(mut s) = me.lock() {
                s.lookup = Some(out);
            }
        });
    }

    pub fn lookup_state(&self) -> Lookup {
        self.0.lock().ok().and_then(|s| s.lookup.clone()).unwrap_or(Lookup::Idle)
    }

    pub fn clear_lookup(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.lookup = None;
        }
    }
}

/// Airline name for a callsign that starts with an ICAO airline code.
pub fn airline(callsign: &str) -> Option<&'static str> {
    static A: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let (code, _) = split_callsign(callsign)?;
    A.get_or_init(|| include_str!("../assets/flights/airlines.tsv").lines().filter_map(|l| l.split_once('\t')).collect()).get(code).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plane() -> Value {
        json!({"hex":"a1b2c3","flight":"SWA123  ","r":"N8541W","t":"B738","alt_baro":34000,"gs":450.0,
               "track":90.0,"baro_rate":-64,"squawk":"7700","category":"A3","lat":31.0,"lon":-97.0,"seen_pos":2.0,"dbFlags":1,"type":"adsb_icao"})
    }

    #[test]
    fn reads_an_aircraft() {
        let a = parse_aircraft(&plane(), 1000.0).unwrap();
        assert_eq!((a.title(), a.kind, a.military), ("SWA123", Kind::Jet, true));
        assert_eq!((a.alt_ft, a.pos_at, a.emergency()), (Some(34000.0), 998.0, Some("General emergency")));
        assert_eq!(airline(&a.callsign), Some("Southwest Airlines"));
        let mut v = plane();
        v["alt_baro"] = json!("ground");
        let g = parse_aircraft(&v, 1000.0).unwrap();
        assert!(g.on_ground && g.alt_ft.is_none());
        v["lat"] = Value::Null;
        assert!(parse_aircraft(&v, 1000.0).is_none(), "no position, no marker");
    }

    #[test]
    fn carries_position_forward() {
        let a = parse_aircraft(&plane(), 1000.0).unwrap();
        let (lat, lon) = a.position_at(998.0 + 20.0);
        // 450 knots for 20 seconds is 2.5 NM.
        assert!((haversine_km(31.0, -97.0, lat, lon) - 4.63).abs() < 0.05);
        assert!(lon > -97.0);
        assert_eq!(a.position_at(1028.0), a.position_at(9000.0), "stops guessing after 30 seconds");
    }

    #[test]
    fn cells_cover_the_view() {
        let (one, all) = cells_for_view((31.0, -97.7), 29.5, 32.5, 4.0);
        assert!(all && one.len() == 1 && one[0].nm <= 250);
        let (c, all) = cells_for_view((31.0, -97.7), 25.0, 37.0, 16.0);
        assert!(all, "{} cells", c.len());
        for i in 0..=24 {
            for j in 0..=32 {
                let (la, lo) = (25.0 + i as f64 * 0.5, -105.7 + j as f64 * 0.5);
                assert!(c.iter().any(|c| haversine_km(c.lat, c.lon, la, lo) <= 250.0 * KM_PER_NM), "gap at {la},{lo}");
            }
        }
        let (world, all) = cells_for_view((0.0, 0.0), -80.0, 80.0, 360.0);
        assert!(!all && world.len() == MAX_CELLS);
    }

    #[test]
    fn reads_a_route_and_picks_the_leg() {
        let csv = "Callsign,Code,Number,AirlineCode,AirportCodes\r\nSWA27,SWA,27,SWA,KDAL-KHOU\r\nSWA2756,SWA,2756,SWA,KDCA-KAUS-KSAN\r\n";
        let r = find_route(csv, "SWA", "2756").unwrap();
        let (a, b) = r.leg((31.1, -101.7)).unwrap();
        assert_eq!((a.code.as_str(), b.code.as_str()), ("AUS", "SAN"));
        assert!(r.leg((51.0, 0.0)).is_none(), "London isn't on the way");
        assert!(find_route(csv, "SWA", "275").is_none());
    }

    #[test]
    fn splits_callsigns_like_the_route_list() {
        assert_eq!(split_callsign("SWA0123"), Some(("SWA", "123")));
        assert_eq!(split_callsign("BAW00A"), Some(("BAW", "0A")));
        assert_eq!(split_callsign("AAL0"), Some(("AAL", "0")));
        assert_eq!(split_callsign("N8541W"), None);
        assert_eq!(split_callsign("RCH"), None);
    }

    #[test]
    fn names_common_types() {
        assert_eq!(type_info("B738").unwrap().0, "Boeing 737-800");
        assert!(type_info("C172").unwrap().0.starts_with("Cessna"));
        assert_eq!((kind_of("", "R44"), kind_of("", "C172"), kind_of("", "B77W")), (Kind::Helicopter, Kind::Light, Kind::Heavy));
    }

    #[test]
    fn search_text_is_safe_in_a_url() {
        assert_eq!(clean(" n123/../x?y=1 "), "N123XY1");
    }
}
