//! The live layers of the Intel section beyond earthquakes and satellites: aircraft, ships, cameras,
//! disasters, fires, weather alerts, news, infrastructure and space weather. No drawing happens here.
//!
//! Every source is free, needs no key, and is shown with its name and age:
//! - Military aircraft: adsb.lol (ODbL).
//! - Ships: Fintraffic Digitraffic AIS (CC BY 4.0), which covers the waters around Finland.
//! - Cameras: Transport for London, Fintraffic and Caltrans.
//! - Disasters: GDACS and NASA EONET. Fires: NASA FIRMS. US alerts: National Weather Service.
//! - News events: the GDELT Project, sorted by software from published articles.
//! - Space weather: NOAA SWPC. Infrastructure: a bundled Wikidata extract (CC0).
//!
//! Feeds carry text and links written by other people. Text is only ever drawn, and links go
//! through [`web_link`] before they can be opened.

use crate::flights::{self, Aircraft};
use crate::fsutil::now_secs;
use crate::intel::{agent, cache_dir, claim, get_text, get_text_as, wrap_lon, write_atomic, FetchError, SharedFeed};
use crate::weather_pro::haversine_km;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

// ------------------------------------------------------------ layers

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntelLayer {
    DayNight,
    Sats,
    Aurora,
    Wind,
    Rain,
    Aircraft,
    Military,
    Ships,
    Cables,
    Sites,
    Cameras,
    Channels,
    Quakes,
    Disasters,
    Fires,
    Alerts,
    News,
    Custom,
}

impl IntelLayer {
    pub const GROUPS: [(&'static str, &'static [IntelLayer]); 4] = [
        ("Happening now", &[IntelLayer::Quakes, IntelLayer::Disasters, IntelLayer::Fires, IntelLayer::Alerts, IntelLayer::News]),
        ("Moving", &[IntelLayer::Aircraft, IntelLayer::Military, IntelLayer::Ships, IntelLayer::Sats]),
        ("Sky", &[IntelLayer::DayNight, IntelLayer::Wind, IntelLayer::Rain, IntelLayer::Aurora]),
        ("On the ground", &[IntelLayer::Cameras, IntelLayer::Channels, IntelLayer::Sites, IntelLayer::Cables, IntelLayer::Custom]),
    ];

    pub fn all() -> impl Iterator<Item = IntelLayer> {
        Self::GROUPS.iter().flat_map(|g| g.1.iter().copied())
    }

    /// Used in saved settings and in `--page intel:quakes,satellites`.
    pub fn key(self) -> &'static str {
        match self {
            IntelLayer::DayNight => "daynight",
            IntelLayer::Sats => "satellites",
            IntelLayer::Aurora => "aurora",
            IntelLayer::Wind => "wind",
            IntelLayer::Rain => "rain",
            IntelLayer::Aircraft => "aircraft",
            IntelLayer::Military => "military",
            IntelLayer::Ships => "ships",
            IntelLayer::Cables => "cables",
            IntelLayer::Sites => "sites",
            IntelLayer::Cameras => "cameras",
            IntelLayer::Channels => "livenews",
            IntelLayer::Quakes => "quakes",
            IntelLayer::Disasters => "disasters",
            IntelLayer::Fires => "fires",
            IntelLayer::Alerts => "alerts",
            IntelLayer::News => "news",
            IntelLayer::Custom => "custom",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            IntelLayer::DayNight => "Day and night",
            IntelLayer::Sats => "Satellites",
            IntelLayer::Aurora => "Aurora",
            IntelLayer::Wind => "Wind",
            IntelLayer::Rain => "Rain",
            IntelLayer::Aircraft => "All aircraft",
            IntelLayer::Military => "Military aircraft",
            IntelLayer::Ships => "Ships",
            IntelLayer::Cables => "Undersea cables",
            IntelLayer::Sites => "Infrastructure",
            IntelLayer::Cameras => "Live cameras",
            IntelLayer::Channels => "Live news channels",
            IntelLayer::Quakes => "Earthquakes",
            IntelLayer::Disasters => "Disasters",
            IntelLayer::Fires => "Fires",
            IntelLayer::Alerts => "US weather alerts",
            IntelLayer::News => "News events",
            IntelLayer::Custom => "Your own data",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            IntelLayer::DayNight => [244, 190, 84],
            IntelLayer::Sats => [150, 160, 246],
            IntelLayer::Aurora => [96, 220, 140],
            IntelLayer::Wind => [120, 196, 232],
            IntelLayer::Rain => [72, 132, 240],
            IntelLayer::Aircraft => [246, 200, 70],
            IntelLayer::Military => [238, 92, 130],
            IntelLayer::Ships => [70, 190, 226],
            IntelLayer::Cables => [46, 176, 172],
            IntelLayer::Sites => [176, 140, 236],
            IntelLayer::Cameras => [74, 200, 132],
            IntelLayer::Channels => [226, 110, 226],
            IntelLayer::Quakes => [240, 98, 72],
            IntelLayer::Disasters => [250, 140, 50],
            IntelLayer::Fires => [255, 112, 32],
            IntelLayer::Alerts => [226, 172, 30],
            IntelLayer::News => [236, 88, 88],
            IntelLayer::Custom => [160, 168, 184],
        }
    }

    /// Who the data comes from, for the credit line and the details panel.
    pub fn source(self) -> &'static str {
        match self {
            IntelLayer::DayNight => "Calculated on your computer",
            IntelLayer::Sats => "CelesTrak",
            IntelLayer::Aurora => "NOAA SWPC",
            IntelLayer::Wind => "NOAA GFS",
            IntelLayer::Rain => "NASA GIBS (IMERG)",
            IntelLayer::Aircraft | IntelLayer::Military => "adsb.lol contributors (ODbL)",
            IntelLayer::Ships => "Fintraffic / digitraffic.fi, CC BY 4.0",
            IntelLayer::Cables => "© OpenStreetMap contributors",
            IntelLayer::Sites => "Wikidata. Ports and straits: NeatCraft's own list",
            IntelLayer::Cameras => "Powered by TfL Open Data, Fintraffic / digitraffic.fi (CC BY 4.0), Caltrans",
            IntelLayer::Channels => "The broadcasters",
            IntelLayer::Quakes => "USGS",
            IntelLayer::Disasters => "GDACS, NASA EONET",
            IntelLayer::Fires => "NASA FIRMS",
            IntelLayer::Alerts => "US National Weather Service",
            IntelLayer::News => "The GDELT Project",
            IntelLayer::Custom => "Added by you",
        }
    }
}

/// Layers picked by name. Also knows the names that osirisai.live uses in its links.
pub fn layers_from_names(names: &str) -> Vec<IntelLayer> {
    let mut out = vec![];
    for n in names.split(',').map(|n| n.trim().to_lowercase()) {
        let l = match n.as_str() {
            "maritime" | "sdk_sea" | "sdk_naval" => Some(IntelLayer::Ships),
            "sdk_air" | "flights" => Some(IntelLayer::Aircraft),
            "cctv" | "cctv_previews" => Some(IntelLayer::Cameras),
            "live_news" => Some(IntelLayer::Channels),
            "earthquakes" => Some(IntelLayer::Quakes),
            "infrastructure" => Some(IntelLayer::Sites),
            "global_incidents" => Some(IntelLayer::Disasters),
            "alert_pins" | "weather" => Some(IntelLayer::Alerts),
            "day_night" => Some(IntelLayer::DayNight),
            "wind_controls" => Some(IntelLayer::Wind),
            "rain_controls" => Some(IntelLayer::Rain),
            "gdelt_events" => Some(IntelLayer::News),
            other => IntelLayer::all().find(|l| l.key() == other),
        };
        if let Some(l) = l.filter(|l| !out.contains(l)) {
            out.push(l);
        }
    }
    out
}

// ------------------------------------------------------------ one thing on the map

/// Anything with a place: an aircraft, a ship, a camera, a storm, a power plant.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub id: String,
    pub layer: IntelLayer,
    /// What it is in a word or two, such as "Tanker" or "Flood".
    pub kind: String,
    pub title: String,
    pub lat: f64,
    pub lon: f64,
    /// When it happened or began, in unix seconds. 0 means that it is always there.
    pub from: i64,
    /// When it ended or stops being current. 0 means that it is still going on.
    pub until: i64,
    /// 0 for information, up to 3 for the most serious.
    pub level: u8,
    /// How much was reported about it, for news.
    pub weight: u32,
    pub facts: Vec<(&'static str, String)>,
    pub note: String,
    pub url: String,
    /// Still pictures, for cameras.
    pub images: Vec<String>,
    /// Outlines or a track, as `(lat, lon)`.
    pub shape: Vec<Vec<(f64, f64)>>,
    pub filled: bool,
    /// Speed in knots, direction in degrees, and when the position was reported.
    pub motion: Option<(f64, f64, f64)>,
}

impl Spot {
    pub fn new(layer: IntelLayer, id: impl Into<String>, kind: impl Into<String>, title: impl Into<String>, lat: f64, lon: f64) -> Spot {
        Spot {
            id: id.into(),
            layer,
            kind: kind.into(),
            title: title.into(),
            lat,
            lon,
            from: 0,
            until: 0,
            level: 0,
            weight: 0,
            facts: vec![],
            note: String::new(),
            url: String::new(),
            images: vec![],
            shape: vec![],
            filled: false,
            motion: None,
        }
    }

    /// Position now, carried forward from the last report for up to a minute.
    pub fn at(&self, unix: f64) -> (f64, f64) {
        let Some((kt, dir, when)) = self.motion else { return (self.lat, self.lon) };
        let km = kt * 1.852 / 3600.0 * (unix - when).clamp(0.0, 60.0);
        let r = dir.to_radians();
        (self.lat + km * r.cos() / 111.2, wrap_lon(self.lon + km * r.sin() / (111.2 * self.lat.to_radians().cos().max(0.01))))
    }

    /// Whether it was current at a moment. Moving things are only known for the present.
    pub fn current(&self, t: f64, live: bool) -> bool {
        if self.motion.is_some() {
            return live;
        }
        (self.from == 0 || self.from as f64 <= t) && (self.until == 0 || t <= self.until as f64)
    }

    fn fact(&mut self, k: &'static str, v: impl Into<String>) {
        let v = v.into();
        if !v.trim().is_empty() {
            self.facts.push((k, v));
        }
    }
}

/// A link from a feed, if it is safe to hand to the browser: a plain web address, nothing else.
pub fn web_link(u: &str) -> String {
    let ok = (u.starts_with("https://") || u.starts_with("http://")) && u.len() < 2000 && u.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'`' | b'^' | b'|' | b'\\'));
    if ok { u.to_string() } else { String::new() }
}

/// Text from a feed for a desktop notification. Those pass through a system command, so only
/// letters, digits, spaces and plain punctuation are kept.
pub fn plain_text(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_alphanumeric() || " .,:()/%°+-".contains(c) { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect()
}

fn good(lat: f64, lon: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) && (lat, lon) != (0.0, 0.0)
}

/// Unix seconds from "2026-12-30T02:14:09", with or without a zone. No zone means UTC.
fn iso(s: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(s).map(|t| t.timestamp()).or_else(|_| chrono::NaiveDateTime::parse_from_str(s.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").map(|t| t.and_utc().timestamp())).unwrap_or(0)
}

fn json(t: String) -> Result<Value, FetchError> {
    serde_json::from_str(&t).map_err(|_| FetchError::BadData)
}

/// Loads a feed off the UI thread if it is due. `load` can publish part of its list early.
fn refresh<T: Send + Sync + 'static>(feed: &SharedFeed<T>, source: &'static str, every: i64, load: impl FnOnce(&dyn Fn(Vec<T>)) -> Result<Vec<T>, FetchError> + Send + 'static) {
    if !claim(feed, now_secs()) {
        return;
    }
    let feed = feed.clone();
    std::thread::spawn(move || {
        let put = |v: Vec<T>| {
            if let Ok(mut f) = feed.lock() {
                f.data = Arc::new(v);
                f.at = now_secs();
                f.error = None;
            }
        };
        // A panic on odd data must not leave the feed loading for ever.
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| load(&put))).unwrap_or(Err(FetchError::BadData));
        let err = match got {
            Ok(v) => {
                put(v);
                None
            }
            Err(e) => Some(e.text(source)),
        };
        if let Ok(mut f) = feed.lock() {
            f.loading = false;
            f.next_try = now_secs() + if err.is_some() { every.max(120) } else { every };
            f.error = err;
        }
    });
}

// ------------------------------------------------------------ aircraft

pub fn aircraft_spot(a: &Aircraft, layer: IntelLayer) -> Spot {
    let mut s = Spot::new(layer, a.hex.clone(), if a.military { "Military aircraft" } else { "Aircraft" }, a.title(), a.lat, a.lon);
    let speed = if a.on_ground { 0.0 } else { a.gs_kt.unwrap_or(0.0) };
    s.motion = Some((speed, a.track.unwrap_or(0.0), a.pos_at));
    s.fact("Type", if a.type_name.is_empty() { a.type_code.clone() } else { a.type_name.clone() });
    s.fact("Operator", a.owner.clone());
    s.fact("Tail number", a.reg.clone());
    s.fact("Altitude", if a.on_ground { "On the ground".into() } else { a.alt_ft.map(|f| format!("{f:.0} ft")).unwrap_or_default() });
    s.fact("Speed", a.gs_kt.map(|k| format!("{k:.0} kt ({:.0} mph)", k * 1.15078)).unwrap_or_default());
    s.fact("Transponder", format!("{} · squawk {}", a.hex, if a.squawk.is_empty() { "none" } else { &a.squawk }));
    if let Some(e) = a.emergency() {
        s.level = 3;
        s.fact("Emergency", e);
    }
    s.note = "Volunteer receivers heard this aircraft's own signal. Aircraft can switch it off, so many military flights never appear.".into();
    s
}

pub fn refresh_military(feed: &SharedFeed<Spot>) {
    refresh(feed, "adsb.lol", 20, |_| {
        let v = json(get_text("https://api.adsb.lol/v2/mil")?)?;
        Ok(parse_military(&v, flights::now()))
    });
}

pub fn parse_military(v: &Value, now: f64) -> Vec<Spot> {
    let all = v["ac"].as_array().into_iter().flatten().filter_map(|a| flights::parse_aircraft(a, now));
    all.filter(|a| now - a.pos_at < 120.0 && !a.hex.is_empty()).map(|a| aircraft_spot(&Aircraft { military: true, ..a }, IntelLayer::Military)).collect()
}

// ------------------------------------------------------------ ships

fn ship_kind(code: i64) -> &'static str {
    match code {
        30 => "Fishing vessel",
        31 | 32 | 52 => "Tug",
        33 | 34 => "Work vessel",
        35 => "Navy",
        36 | 37 => "Sailing or pleasure craft",
        40..=49 => "High-speed craft",
        50 => "Pilot boat",
        51 => "Search and rescue",
        55 => "Law enforcement",
        60..=69 => "Passenger ship",
        70..=79 => "Cargo ship",
        80..=89 => "Tanker",
        _ => "Vessel",
    }
}

/// AIS packs an arrival time into bits: month, day, hour and minute.
fn ais_eta(v: i64) -> String {
    let (mo, d, h, mi) = (v >> 16 & 15, v >> 11 & 31, v >> 6 & 31, v & 63);
    let name = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if !(1..=12).contains(&mo) || d == 0 || h > 23 || mi > 59 {
        return String::new();
    }
    format!("{} {d}, {h:02}:{mi:02} UTC", name[mo as usize - 1])
}

pub fn parse_ships(loc: &Value, meta: &Value, now: f64) -> Vec<Spot> {
    let by_id: HashMap<i64, &Value> = meta.as_array().into_iter().flatten().filter_map(|m| Some((m["mmsi"].as_i64()?, m))).collect();
    loc["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let id = f["mmsi"].as_i64()?;
            let (lon, lat) = (f["geometry"]["coordinates"][0].as_f64()?, f["geometry"]["coordinates"][1].as_f64()?);
            let p = &f["properties"];
            let when = p["timestampExternal"].as_f64()? / 1000.0;
            if !good(lat, lon) || now - when > 3600.0 {
                return None;
            }
            let m = by_id.get(&id).copied().unwrap_or(&Value::Null);
            let kind = ship_kind(m["shipType"].as_i64().unwrap_or(0));
            let name = m["name"].as_str().unwrap_or("").trim();
            let mut s = Spot::new(IntelLayer::Ships, id.to_string(), kind, if name.is_empty() { format!("Vessel {id}") } else { name.into() }, lat, lon);
            // 102.3 knots and 360 degrees are how AIS says "not known".
            let kt = p["sog"].as_f64().filter(|k| *k < 100.0);
            let dir = p["heading"].as_f64().filter(|h| *h < 360.0).or(p["cog"].as_f64().filter(|c| *c < 360.0));
            s.motion = Some((kt.unwrap_or(0.0), dir.unwrap_or(0.0), when));
            s.fact("Speed", kt.map(|k| format!("{k:.1} kt")).unwrap_or_default());
            s.fact("Destination", m["destination"].as_str().unwrap_or(""));
            s.fact("Arrival", m["eta"].as_i64().map(ais_eta).unwrap_or_default());
            let size = |a: &str, b: &str| m[a].as_i64().unwrap_or(0) + m[b].as_i64().unwrap_or(0);
            let (l, w) = (size("referencePointA", "referencePointB"), size("referencePointC", "referencePointD"));
            s.fact("Size", if l > 0 { format!("{l} × {w} m") } else { String::new() });
            s.fact("Draught", m["draught"].as_f64().filter(|d| *d > 0.0).map(|d| format!("{:.1} m", d / 10.0)).unwrap_or_default());
            s.fact("Call sign", m["callSign"].as_str().unwrap_or(""));
            s.fact("MMSI", id.to_string());
            s.note = "The crew types in the destination and arrival time, so they can be out of date.".into();
            Some(s)
        })
        .collect()
}

pub fn refresh_ships(feed: &SharedFeed<Spot>) {
    refresh(feed, "Digitraffic", 60, |_| {
        static META: Mutex<Option<(i64, Arc<Value>)>> = Mutex::new(None);
        let ask = |path: &str| get_text_as(&format!("https://meri.digitraffic.fi/api/ais/v1/{path}"), &[("Digitraffic-User", "NeatCraft")]).and_then(json);
        // Names and destinations change slowly.
        let old = META.lock().ok().and_then(|m| m.clone()).filter(|m| now_secs() - m.0 < 1800);
        let meta = match old {
            Some(m) => m.1,
            None => {
                let v = Arc::new(ask("vessels")?);
                if let Ok(mut m) = META.lock() {
                    *m = Some((now_secs(), v.clone()));
                }
                v
            }
        };
        Ok(parse_ships(&ask("locations")?, &meta, flights::now()))
    });
}

// ------------------------------------------------------------ cameras

/// Where each set of cameras is, as `(south, north, west, east)`. California is one file per district.
pub const CAMERA_AREAS: [(&str, u8, [f64; 4]); 14] = [
    ("London", 0, [51.2, 51.8, -0.6, 0.4]),
    ("Finland", 0, [59.5, 70.2, 19.0, 31.8]),
    ("California", 1, [38.7, 42.1, -124.4, -122.5]),
    ("California", 2, [39.7, 42.1, -123.1, -119.9]),
    ("California", 3, [38.0, 39.9, -122.3, -119.8]),
    ("California", 4, [36.8, 38.7, -122.9, -121.4]),
    ("California", 5, [34.3, 37.2, -122.1, -119.4]),
    ("California", 6, [34.7, 37.4, -120.8, -118.7]),
    ("California", 7, [33.6, 34.9, -119.4, -117.6]),
    ("California", 8, [33.3, 35.7, -117.9, -114.4]),
    ("California", 9, [34.9, 38.5, -119.6, -117.7]),
    ("California", 10, [36.8, 38.6, -121.8, -119.8]),
    ("California", 11, [32.4, 33.6, -117.5, -115.3]),
    ("California", 12, [33.3, 34.0, -118.2, -117.5]),
];

pub fn parse_tfl(v: &Value) -> Vec<Spot> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let prop = |k: &str| c["additionalProperties"].as_array()?.iter().find(|p| p["key"] == k)?["value"].as_str();
            if prop("available") != Some("true") {
                return None;
            }
            let img = prop("imageUrl").filter(|u| u.starts_with("https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/"))?;
            let mut s = Spot::new(IntelLayer::Cameras, c["id"].as_str()?, "Traffic camera", c["commonName"].as_str()?, c["lat"].as_f64()?, c["lon"].as_f64()?);
            s.images = vec![img.to_string()];
            s.fact("Operator", "Transport for London");
            s.fact("View", prop("view").unwrap_or(""));
            s.url = prop("videoUrl").filter(|u| u.starts_with("https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/")).map(web_link).unwrap_or_default();
            Some(s)
        })
        .collect()
}

/// Station names look like "kt51_Inkoo": the road's class and number, then the place.
fn finnish_name(n: &str) -> String {
    let Some((road, place)) = n.split_once('_') else { return n.into() };
    let num: String = road.chars().skip_while(|c| c.is_alphabetic()).collect();
    let place = place.replace('_', " ");
    if num.is_empty() { place } else { format!("Road {num}, {place}") }
}

pub fn parse_finland(v: &Value) -> Vec<Spot> {
    v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            if p["collectionStatus"] != "GATHERING" {
                return None;
            }
            let c = &f["geometry"]["coordinates"];
            let mut s = Spot::new(IntelLayer::Cameras, p["id"].as_str()?, "Road weather camera", finnish_name(p["name"].as_str()?), c[1].as_f64()?, c[0].as_f64()?);
            let safe = |id: &&str| id.bytes().all(|b| b.is_ascii_alphanumeric());
            s.images = p["presets"].as_array()?.iter().filter(|x| x["inCollection"] == true).filter_map(|x| x["id"].as_str()).filter(safe).map(|id| format!("https://weathercam.digitraffic.fi/{id}.jpg")).collect();
            s.fact("Operator", "Fintraffic");
            (!s.images.is_empty()).then_some(s)
        })
        .collect()
}

pub fn parse_caltrans(v: &Value) -> Vec<Spot> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let c = &c["cctv"];
            let l = &c["location"];
            let num = |k: &str| l[k].as_str()?.trim().parse::<f64>().ok();
            let (lat, lon) = (num("latitude")?, num("longitude")?);
            let img = c["imageData"]["static"]["currentImageURL"].as_str().filter(|u| u.starts_with("https://cwwp2.dot.ca.gov/"))?;
            if c["inService"] != "true" || !good(lat, lon) {
                return None;
            }
            let mut s = Spot::new(IntelLayer::Cameras, img, "Highway camera", l["locationName"].as_str()?, lat, lon);
            s.images = vec![web_link(img)];
            s.fact("Operator", "Caltrans");
            s.fact("Near", l["nearbyPlace"].as_str().unwrap_or(""));
            s.fact("Road", format!("{} {}", l["route"].as_str().unwrap_or(""), l["direction"].as_str().unwrap_or("")));
            (!s.images[0].is_empty()).then_some(s)
        })
        .collect()
}

pub fn refresh_cameras(feed: &SharedFeed<Spot>, area: usize) {
    let (name, d, _) = CAMERA_AREAS[area];
    let source = match name {
        "London" => "Transport for London",
        "Finland" => "Digitraffic",
        _ => "Caltrans",
    };
    refresh(feed, source, 6 * 3600, move |_| match name {
        "London" => Ok(parse_tfl(&json(get_text("https://api.tfl.gov.uk/Place/Type/JamCam")?)?)),
        "Finland" => Ok(parse_finland(&json(get_text_as("https://tie.digitraffic.fi/api/weathercam/v1/stations", &[("Digitraffic-User", "NeatCraft")])?)?)),
        _ => Ok(parse_caltrans(&json(get_text(&format!("https://cwwp2.dot.ca.gov/data/d{d}/cctv/cctvStatusD{d:02}.json"))?)?)),
    });
}

// ------------------------------------------------------------ disasters

pub fn parse_gdacs(v: &Value) -> Vec<Spot> {
    let mut seen = HashSet::new();
    v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            let code = p["eventtype"].as_str()?;
            let level = match p["alertlevel"].as_str() {
                Some("Red") => 3,
                Some("Orange") => 2,
                _ => 1,
            };
            let kind = match code {
                // USGS already lists every earthquake, so only those with a likely impact are added.
                "EQ" if level < 2 => return None,
                "EQ" => "Earthquake",
                "TC" => "Tropical cyclone",
                "FL" => "Flood",
                "VO" => "Volcano",
                "DR" => "Drought",
                "WF" => "Wildfire",
                "TS" => "Tsunami",
                _ => "Disaster",
            };
            let id = format!("gdacs-{code}-{}", p["eventid"].as_i64()?);
            let c = &f["geometry"]["coordinates"];
            let (lon, lat) = (c[0].as_f64()?, c[1].as_f64()?);
            if !good(lat, lon) || !seen.insert(id.clone()) {
                return None;
            }
            let name = p["name"].as_str().or(p["description"].as_str()).unwrap_or(kind);
            let mut s = Spot::new(IntelLayer::Disasters, id, kind, name, lat, lon);
            s.level = level;
            s.from = iso(p["fromdate"].as_str().unwrap_or(""));
            if p["iscurrent"].as_str() != Some("true") {
                s.until = iso(p["todate"].as_str().unwrap_or(""));
            }
            s.fact("Alert", format!("{} (GDACS impact estimate)", p["alertlevel"].as_str().unwrap_or("Green")));
            s.fact("Severity", p["severitydata"]["severitytext"].as_str().unwrap_or(""));
            s.fact("Country", p["country"].as_str().unwrap_or(""));
            s.url = web_link(p["url"]["report"].as_str().filter(|u| u.starts_with("https://www.gdacs.org/")).unwrap_or(""));
            Some(s)
        })
        .collect()
}

/// EONET lists one feature per position of an event. Joins them into one spot with a track.
pub fn parse_eonet(v: &Value) -> Vec<Spot> {
    let mut by_id: HashMap<&str, Vec<(i64, f64, f64, &Value)>> = HashMap::new();
    for f in v["features"].as_array().into_iter().flatten() {
        let (p, c) = (&f["properties"], &f["geometry"]["coordinates"]);
        if let (Some(id), Some(lon), Some(lat)) = (p["id"].as_str(), c[0].as_f64(), c[1].as_f64()) {
            by_id.entry(id).or_default().push((iso(p["date"].as_str().unwrap_or("")), lat, lon, p));
        }
    }
    let mut out: Vec<Spot> = by_id
        .into_iter()
        .filter_map(|(id, mut pts)| {
            pts.sort_by_key(|p| p.0);
            let (last, lat, lon, p) = *pts.last()?;
            let (kind, level) = match p["categories"][0]["id"].as_str()? {
                "volcanoes" => ("Volcano", 1),
                "severeStorms" => ("Storm", 2),
                "seaLakeIce" => ("Iceberg", 0),
                "wildfires" => ("Wildfire", 1),
                _ => return None,
            };
            let mut s = Spot::new(IntelLayer::Disasters, id, kind, p["title"].as_str().unwrap_or(kind), lat, lon);
            s.level = level;
            s.from = pts[0].0;
            if pts.len() > 1 {
                s.shape = vec![pts.iter().map(|p| (p.1, p.2)).collect()];
            }
            if let Some(m) = p["magnitudeValue"].as_f64() {
                let unit = match p["magnitudeUnit"].as_str().unwrap_or("") {
                    "kts" => "kt winds",
                    "NM^2" => "square nautical miles",
                    u => u,
                };
                s.fact(if kind == "Iceberg" { "Size" } else { "Strength" }, format!("{m:.0} {unit}"));
            }
            s.fact("Last position", chrono::DateTime::from_timestamp(last, 0).map(|t| t.format("%b %-d, %H:%M UTC").to_string()).unwrap_or_default());
            s.url = web_link(p["sources"][0]["url"].as_str().unwrap_or(""));
            Some(s)
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn refresh_disasters(feed: &SharedFeed<Spot>) {
    refresh(feed, "GDACS and NASA EONET", 15 * 60, |put| {
        let gdacs = get_text("https://www.gdacs.org/gdacsapi/api/events/geteventlist/EVENTS4APP").and_then(json).map(|v| parse_gdacs(&v));
        if let Ok(g) = &gdacs {
            put(g.clone());
        }
        let eonet = get_text("https://eonet.gsfc.nasa.gov/api/v3/events/geojson?status=open&category=volcanoes,severeStorms,seaLakeIce").and_then(json).map(|v| parse_eonet(&v));
        // Either source on its own is still worth showing.
        match (gdacs, eonet) {
            (Err(e), Err(_)) => Err(e),
            (g, e) => {
                let mut all = g.unwrap_or_default();
                for s in e.unwrap_or_default() {
                    let same = all.iter().any(|a| (a.kind == s.kind || (a.kind == "Tropical cyclone" && s.kind == "Storm")) && haversine_km(a.lat, a.lon, s.lat, s.lon) < 300.0);
                    if !same {
                        all.push(s);
                    }
                }
                Ok(all)
            }
        }
    });
}

// ------------------------------------------------------------ fires

/// Satellite heat detections in one 0.1 degree square.
#[derive(Clone, Debug, PartialEq)]
pub struct Fire {
    pub lat: f64,
    pub lon: f64,
    /// Fire radiative power, in megawatts, added up over the square.
    pub mw: f64,
    pub count: u32,
    pub first: i64,
    pub last: i64,
}

impl Fire {
    pub fn spot(&self) -> Spot {
        let mut s = Spot::new(IntelLayer::Fires, format!("fire-{:.3}-{:.3}", self.lat, self.lon), "Heat detected from space", format!("{:.0} MW of heat", self.mw), self.lat, self.lon);
        (s.from, s.until) = (self.first, 0);
        s.level = if self.mw > 500.0 { 2 } else { 1 };
        s.fact("Detections", format!("{} in about 11 km", self.count));
        s.fact("Last seen", crate::ui_home::ago(self.last));
        s.note = "Usually a fire, but gas flares, volcanoes and hot industry look the same from space. Clouds hide fires.".into();
        s
    }
}

pub fn parse_fires(csv: &str) -> Option<Vec<Fire>> {
    let mut lines = csv.lines();
    let head: Vec<&str> = lines.next()?.split(',').collect();
    let col = |n: &str| head.iter().position(|h| *h == n);
    let (la, lo, day, time, conf, frp) = (col("latitude")?, col("longitude")?, col("acq_date")?, col("acq_time")?, col("confidence")?, col("frp")?);
    let mut cells: HashMap<(i32, i32), Fire> = HashMap::new();
    for l in lines {
        let f: Vec<&str> = l.split(',').collect();
        let get = |i: usize| f.get(i).copied().unwrap_or("");
        let (Ok(lat), Ok(lon), Ok(mw)) = (get(la).parse::<f64>(), get(lo).parse::<f64>(), get(frp).parse::<f64>()) else { continue };
        if get(conf) == "low" || !good(lat, lon) {
            continue;
        }
        let at = chrono::NaiveDateTime::parse_from_str(&format!("{} {:0>4}", get(day), get(time)), "%Y-%m-%d %H%M").map(|t| t.and_utc().timestamp()).unwrap_or(0);
        let c = cells.entry(((lat * 10.0).floor() as i32, (lon * 10.0).floor() as i32)).or_insert(Fire { lat: 0.0, lon: 0.0, mw: 0.0, count: 0, first: at, last: at });
        let n = c.count as f64;
        c.lat = (c.lat * n + lat) / (n + 1.0);
        c.lon = (c.lon * n + lon) / (n + 1.0);
        c.mw += mw;
        c.count += 1;
        c.first = c.first.min(at);
        c.last = c.last.max(at);
    }
    let mut out: Vec<Fire> = cells.into_values().collect();
    out.sort_by(|a, b| b.mw.total_cmp(&a.mw));
    Some(out)
}

pub fn refresh_fires(feed: &SharedFeed<Fire>) {
    refresh(feed, "NASA FIRMS", 3 * 3600, |_| {
        let mut last = FetchError::BadData;
        // The two satellites carry the same sensor. The second stands in when the first has no rows.
        for f in ["noaa-20-viirs-c2/csv/J1_VIIRS_C2_Global_24h.csv", "noaa-21-viirs-c2/csv/J2_VIIRS_C2_Global_24h.csv"] {
            match get_text(&format!("https://firms.modaps.eosdis.nasa.gov/data/active_fire/{f}")) {
                Ok(t) => {
                    if let Some(v) = parse_fires(&t).filter(|v| !v.is_empty()) {
                        return Ok(v);
                    }
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    });
}

// ------------------------------------------------------------ US weather alerts

type Rings = Vec<Vec<(f64, f64)>>;

/// Outer rings of a GeoJSON polygon, thinned so that they are quick to draw.
fn rings(g: &Value) -> Rings {
    let ring = |r: &Value| -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = vec![];
        for p in r.as_array().into_iter().flatten() {
            if let (Some(lo), Some(la)) = (p[0].as_f64(), p[1].as_f64()) {
                if out.last().is_none_or(|l| (l.0 - la).abs() + (l.1 - lo).abs() > 0.015) {
                    out.push((la, lo));
                }
            }
        }
        out
    };
    let mut out = match g["type"].as_str() {
        Some("Polygon") => vec![ring(&g["coordinates"][0])],
        Some("MultiPolygon") => g["coordinates"].as_array().into_iter().flatten().map(|p| ring(&p[0])).collect(),
        Some("GeometryCollection") => g["geometries"].as_array().into_iter().flatten().flat_map(rings).collect(),
        _ => vec![],
    };
    out.retain(|r| r.len() > 2);
    out
}

fn middle(shape: &[Vec<(f64, f64)>]) -> Option<(f64, f64)> {
    let big = shape.iter().max_by_key(|r| r.len())?;
    let n = big.len() as f64;
    Some((big.iter().map(|p| p.0).sum::<f64>() / n, big.iter().map(|p| p.1).sum::<f64>() / n))
}

/// Turns alerts into spots. `zone` gives the outline of a forecast zone, for alerts without their own.
pub fn parse_alerts(v: &Value, zone: &dyn Fn(&str) -> Option<Rings>) -> Vec<Spot> {
    v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            let level = match p["severity"].as_str() {
                Some("Extreme") => 3,
                Some("Severe") => 2,
                Some("Moderate") => 1,
                _ => 0,
            };
            let mut shape = rings(&f["geometry"]);
            if shape.is_empty() {
                shape = p["affectedZones"].as_array().into_iter().flatten().filter_map(|z| zone(z.as_str()?)).flatten().collect();
            }
            let (lat, lon) = middle(&shape)?;
            let mut s = Spot::new(IntelLayer::Alerts, p["id"].as_str()?, p["event"].as_str()?, format!("{}: {}", p["event"].as_str()?, crate::ui_home::trim(p["areaDesc"].as_str().unwrap_or("United States").split(';').next().unwrap_or(""), 40)), lat, lon);
            (s.shape, s.filled, s.level) = (shape, true, level);
            s.from = iso(p["onset"].as_str().or(p["effective"].as_str()).unwrap_or(""));
            s.until = iso(p["ends"].as_str().or(p["expires"].as_str()).unwrap_or(""));
            s.fact("Area", crate::ui_home::trim(p["areaDesc"].as_str().unwrap_or(""), 140));
            s.fact("Severity", format!("{}, {}", p["severity"].as_str().unwrap_or("Unknown"), p["certainty"].as_str().unwrap_or("").to_lowercase()));
            s.fact("Issued by", p["senderName"].as_str().unwrap_or(""));
            s.note = crate::ui_home::trim(&p["description"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" "), 420);
            Some(s)
        })
        .collect()
}

/// Zones to fetch per update. Outlines stay on disk, so later updates need only new ones.
const ZONES_PER_UPDATE: usize = 80;

fn zone_file(url: &str) -> Option<std::path::PathBuf> {
    let id = url.strip_prefix("https://api.weather.gov/zones/")?;
    let ok = id.len() < 40 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/');
    ok.then(|| cache_dir().join("zones").join(format!("{}.json", id.replace('/', "-"))))
}

pub fn refresh_alerts(feed: &SharedFeed<Spot>) {
    refresh(feed, "The National Weather Service", 5 * 60, |put| {
        static ZONES: Mutex<Option<HashMap<String, Rings>>> = Mutex::new(None);
        let known = |u: &str| -> Option<Rings> {
            let mut g = ZONES.lock().ok()?;
            let m = g.get_or_insert_with(HashMap::new);
            if let Some(r) = m.get(u) {
                return Some(r.clone());
            }
            let r: Rings = serde_json::from_str(&std::fs::read_to_string(zone_file(u)?).ok()?).ok()?;
            m.insert(u.to_string(), r.clone());
            Some(r)
        };
        let v = json(get_text("https://api.weather.gov/alerts/active?status=actual")?)?;
        put(parse_alerts(&v, &known));
        // Most winter and wind warnings name zones and have no outline, so look those up.
        let serious = |f: &&Value| f["geometry"].is_null() && matches!(f["properties"]["severity"].as_str(), Some("Extreme" | "Severe"));
        let mut want: Vec<&str> = v["features"].as_array().into_iter().flatten().filter(serious).flat_map(|f| f["properties"]["affectedZones"].as_array().into_iter().flatten()).filter_map(|z| z.as_str()).collect();
        want.sort_unstable();
        want.dedup();
        let _ = std::fs::create_dir_all(cache_dir().join("zones"));
        let mut fails = 0;
        for u in want.into_iter().filter(|u| zone_file(u).is_some_and(|f| !f.exists())).take(ZONES_PER_UPDATE).collect::<Vec<_>>() {
            match get_text(u).and_then(json) {
                Ok(z) => {
                    if let (Some(f), Ok(t)) = (zone_file(u), serde_json::to_string(&rings(&z["geometry"]))) {
                        write_atomic(&f, &t);
                    }
                }
                Err(_) => fails += 1,
            }
            if fails > 3 {
                break;
            }
        }
        Ok(parse_alerts(&v, &known))
    });
}

// ------------------------------------------------------------ news events

/// One place and kind of event, joined from the articles that report it.
fn news_kind(root: &str) -> Option<(&'static str, u8)> {
    Some(match root {
        "14" => ("Protest", 1),
        "13" => ("Threat", 1),
        "15" => ("Show of force", 2),
        "17" => ("Arrests or coercion", 1),
        "18" => ("Assault", 2),
        "19" => ("Reports of armed violence", 3),
        "20" => ("Reports of mass violence", 3),
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct NewsRow {
    root: String,
    place: String,
    lat: f64,
    lon: f64,
    articles: u32,
    sources: u32,
    at: i64,
    url: String,
}

/// Reads a GDELT 2.0 event file: 61 tab-separated columns, no header.
pub fn parse_gdelt(tsv: &str) -> Vec<NewsRow> {
    tsv.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 61 {
                return None;
            }
            news_kind(f[28])?;
            // Only what the article is mainly about, not what it mentions in passing.
            if f[25] != "1" {
                return None;
            }
            // 3 is a US city and 4 a city elsewhere. The rest sit in the middle of a state or country,
            // where a pin would suggest a place that nobody reported.
            if !matches!(f[51], "3" | "4") {
                return None;
            }
            let (lat, lon) = (f[56].parse().ok()?, f[57].parse().ok()?);
            let at = chrono::NaiveDateTime::parse_from_str(f[59], "%Y%m%d%H%M%S").ok()?.and_utc().timestamp();
            // Articles also mention old events. Keep what is dated within three days of publication.
            let day = chrono::NaiveDate::parse_from_str(f[1], "%Y%m%d").ok()?.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
            let url = web_link(f[60]);
            (at - day < 4 * 86_400 && good(lat, lon) && !url.is_empty()).then(|| NewsRow { root: f[28].into(), place: f[52].into(), lat, lon, articles: f[33].parse().unwrap_or(1), sources: f[32].parse().unwrap_or(1), at, url })
        })
        .collect()
}

pub fn group_news(rows: &[NewsRow]) -> Vec<Spot> {
    let mut by: HashMap<(String, &'static str), Vec<&NewsRow>> = HashMap::new();
    for r in rows {
        if let Some((k, _)) = news_kind(&r.root) {
            by.entry((r.place.clone(), k)).or_default().push(r);
        }
    }
    let mut out: Vec<Spot> = by
        .into_iter()
        .filter_map(|((place, kind), rows)| {
            let top = rows.iter().max_by_key(|r| (r.sources, r.articles, r.at))?;
            let mut links = HashSet::new();
            // One article often gives several rows, each with its own count.
            let articles: u32 = rows.iter().filter(|r| links.insert(&r.url)).map(|r| r.articles.max(1)).sum();
            let mut s = Spot::new(IntelLayer::News, format!("{kind}@{place}"), kind, format!("{kind}: {place}"), top.lat, top.lon);
            s.from = rows.iter().map(|r| r.at).min()?;
            s.until = rows.iter().map(|r| r.at).max()? + 24 * 3600;
            let host = |u: &str| u.split('/').nth(2).unwrap_or("").trim_start_matches("www.").to_string();
            let outlets = links.iter().map(|u| host(u)).collect::<HashSet<_>>().len();
            // One outlet can be wrong, or the software can misread it. Several agreeing says more.
            s.level = news_kind(&top.root)?.1.min(match outlets {
                0..=1 => 0,
                2..=3 => 1,
                // Never the highest level: that is for official alerts.
                _ => 2,
            });
            s.weight = outlets as u32;
            s.fact("Coverage", format!("{outlets} outlet{}, about {articles} article{}", if outlets == 1 { "" } else { "s" }, if articles == 1 { "" } else { "s" }));
            s.fact("Top outlet", host(&top.url));
            s.url = top.url.clone();
            s.note = "Software read news articles and guessed the kind of event and the place. It can be wrong, so open the article before you rely on it.".into();
            Some(s)
        })
        .collect();
    // Most widely reported first, which is also what the map keeps when it runs out of room.
    out.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.id.cmp(&b.id)));
    out
}

fn unzip_first(b: &[u8]) -> Option<String> {
    use std::io::Read;
    // One deflated file per archive, so the first local header is all that is needed.
    if b.get(..4)? != b"PK\x03\x04" || b.get(8..10)? != [8, 0] {
        return None;
    }
    let n = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize);
    let mut out = vec![];
    flate2::read::DeflateDecoder::new(b.get(30 + n(26)? + n(28)?..)?).take(32 << 20).read_to_end(&mut out).ok()?;
    Some(String::from_utf8_lossy(&out).into_owned())
}

pub fn get_bytes(url: &str, range: Option<(u64, u64)>, cap: u64) -> Result<(Vec<u8>, Option<i64>), FetchError> {
    use std::io::Read;
    let mut q = agent().get(url);
    if let Some((a, b)) = range {
        q = q.set("Range", &format!("bytes={a}-{b}"));
    }
    match q.call() {
        Ok(r) if r.status() == 200 || r.status() == 206 => {
            let made = r.header("last-modified").and_then(|h| chrono::DateTime::parse_from_rfc2822(h).ok()).map(|t| t.timestamp());
            let mut b = vec![];
            r.into_reader().take(cap).read_to_end(&mut b).map_err(|_| FetchError::Offline)?;
            Ok((b, made))
        }
        Ok(r) => Err(FetchError::Status(r.status())),
        Err(ureq::Error::Status(c, _)) => Err(FetchError::Status(c)),
        Err(_) => Err(FetchError::Offline),
    }
}

pub fn refresh_news(feed: &SharedFeed<Spot>) {
    refresh(feed, "The GDELT Project", 15 * 60, |put| {
        // Files already read, by the quarter hour that they cover.
        static SEEN: Mutex<Option<HashMap<i64, Vec<NewsRow>>>> = Mutex::new(None);
        let last = get_text("https://data.gdeltproject.org/gdeltv2/lastupdate.txt")?;
        let stamp = last.split('/').find_map(|p| p.strip_suffix(".export.CSV.zip").or(p.split(".export").next().filter(|s| s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit())))).ok_or(FetchError::BadData)?;
        let newest = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d%H%M%S").map_err(|_| FetchError::BadData)?.and_utc().timestamp();
        let mut seen = SEEN.lock().ok().and_then(|mut s| s.take()).unwrap_or_default();
        seen.retain(|t, _| newest - t < 24 * 3600);
        let mut fails = 0;
        for i in 0..96 {
            let t = newest - i * 900;
            if seen.contains_key(&t) {
                continue;
            }
            let name = chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y%m%d%H%M%S").to_string()).unwrap_or_default();
            match get_bytes(&format!("https://data.gdeltproject.org/gdeltv2/{name}.export.CSV.zip"), None, 8 << 20) {
                Ok((b, _)) => {
                    seen.insert(t, unzip_first(&b).map(|s| parse_gdelt(&s)).unwrap_or_default());
                }
                // Now and then a quarter hour is missing.
                Err(FetchError::Status(404)) => {
                    seen.insert(t, vec![]);
                }
                Err(_) => fails += 1,
            }
            if fails > 4 {
                break;
            }
            if i % 12 == 3 {
                put(group_news(&seen.values().flatten().cloned().collect::<Vec<_>>()));
            }
        }
        let out = group_news(&seen.values().flatten().cloned().collect::<Vec<_>>());
        let empty = seen.is_empty();
        if let Ok(mut s) = SEEN.lock() {
            *s = Some(seen);
        }
        if empty { Err(FetchError::Offline) } else { Ok(out) }
    });
}

// ------------------------------------------------------------ space weather

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpaceWeather {
    /// Planetary K index, 0 to 9.
    pub kp: f64,
    pub at: i64,
    /// NOAA scales, 0 to 5: geomagnetic storm, radiation storm, radio blackout.
    pub g: u8,
    pub s: u8,
    pub r: u8,
}

pub fn parse_space(kp: &Value, scales: &Value) -> Option<SpaceWeather> {
    let last = kp.as_array()?.last()?;
    let n = |k: &str| scales["0"][k]["Scale"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    Some(SpaceWeather { kp: last["estimated_kp"].as_f64()?, at: iso(last["time_tag"].as_str()?), g: n("G"), s: n("S"), r: n("R") })
}

pub fn refresh_space(feed: &SharedFeed<SpaceWeather>) {
    refresh(feed, "NOAA SWPC", 10 * 60, |_| {
        let kp = json(get_text("https://services.swpc.noaa.gov/json/planetary_k_index_1m.json")?)?;
        let sc = get_text("https://services.swpc.noaa.gov/products/noaa-scales.json").and_then(json).unwrap_or(Value::Null);
        Ok(vec![parse_space(&kp, &sc).ok_or(FetchError::BadData)?])
    });
}

/// Chance of seeing the aurora, in percent, on a one degree grid.
pub struct Aurora {
    pub grid: Vec<u8>,
    pub at: i64,
}

impl Aurora {
    pub fn chance(&self, lat: f64, lon: f64) -> f32 {
        let (x, y) = (lon.rem_euclid(360.0), (lat + 90.0).clamp(0.0, 180.0));
        let (x0, y0) = (x.floor() as usize % 360, y.floor() as usize);
        let g = |x: usize, y: usize| self.grid[y.min(180) * 360 + x % 360] as f64;
        let (fx, fy) = (x.fract(), y.fract());
        ((g(x0, y0) * (1.0 - fx) + g(x0 + 1, y0) * fx) * (1.0 - fy) + (g(x0, y0 + 1) * (1.0 - fx) + g(x0 + 1, y0 + 1) * fx) * fy) as f32
    }
}

pub fn parse_aurora(v: &Value) -> Option<Aurora> {
    let mut grid = vec![0u8; 360 * 181];
    for c in v["coordinates"].as_array()? {
        let (lon, lat, a) = (c[0].as_i64()?, c[1].as_i64()?, c[2].as_f64()?);
        if (0..360).contains(&lon) && (-90..=90).contains(&lat) {
            grid[(lat + 90) as usize * 360 + lon as usize] = a.clamp(0.0, 100.0) as u8;
        }
    }
    Some(Aurora { grid, at: iso(v["Forecast Time"].as_str().unwrap_or("")) })
}

pub fn refresh_aurora(feed: &SharedFeed<Aurora>) {
    refresh(feed, "NOAA SWPC", 10 * 60, |_| Ok(vec![parse_aurora(&json(get_text("https://services.swpc.noaa.gov/json/ovation_aurora_latest.json")?)?).ok_or(FetchError::BadData)?]));
}

// ------------------------------------------------------------ rain

/// When the newest satellite rain picture was taken. One entry, unix seconds.
pub fn refresh_rain_time(feed: &SharedFeed<i64>) {
    refresh(feed, "NASA GIBS", 15 * 60, |_| {
        let day = chrono::DateTime::from_timestamp(now_secs() - 2 * 86_400, 0).map(|d| d.format("%Y-%m-%dT00:00:00Z").to_string()).unwrap_or_default();
        let t = get_text(&format!("https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/1.0.0/IMERG_Precipitation_Rate_30min/default/GoogleMapsCompatible_Level6/all/{day}--.xml"))?;
        Ok(vec![parse_rain_time(&t).ok_or(FetchError::BadData)?])
    });
}

/// The end of the last period in a GIBS time list: `<Domain>a/b/PT30M,c/d/PT30M</Domain>`.
pub fn parse_rain_time(xml: &str) -> Option<i64> {
    let list = xml.split("<Domain>").nth(1)?.split("</Domain>").next()?;
    let end = list.rsplit(',').next()?.split('/').nth(1)?;
    Some(iso(end)).filter(|t| *t > 0)
}

pub fn rain_tile(unix: i64, z: u8, x: i64, y: i64) -> Option<String> {
    let t = chrono::DateTime::from_timestamp(unix - unix.rem_euclid(1800), 0)?.format("%Y-%m-%dT%H:%M:%SZ");
    Some(format!("https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/IMERG_Precipitation_Rate_30min/default/{t}/GoogleMapsCompatible_Level6/{z}/{y}/{x}.png"))
}

// ------------------------------------------------------------ bundled places

pub fn sites() -> &'static [Spot] {
    static S: OnceLock<Vec<Spot>> = OnceLock::new();
    S.get_or_init(|| {
        include_str!("../assets/intel/sites.tsv")
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let [kind, name, country, lat, lon, mw, state, wd] = f[..] else { return None };
                let label = match kind {
                    "nuclear" => "Nuclear plant",
                    "hydro" => "Hydro plant",
                    "space" => "Spaceport",
                    "naval" => "Naval base",
                    "port" => "Port",
                    _ => "Strait or canal",
                };
                let mut s = Spot::new(IntelLayer::Sites, format!("{kind}-{name}"), label, name, lat.parse().ok()?, lon.parse().ok()?);
                s.fact("Country", country);
                s.fact("Capacity", mw.parse::<f64>().map(|m| format!("{m:.0} MW")).unwrap_or_default());
                s.fact("Status", state);
                if !wd.is_empty() {
                    s.url = format!("https://www.wikidata.org/wiki/{wd}");
                    s.note = "From Wikidata, which volunteers keep. The status can be out of date.".into();
                }
                Some(s)
            })
            .collect()
    })
}

/// Broadcasters with a live stream, at the city where they are based. Each opens its own live page.
pub fn channels() -> &'static [Spot] {
    static S: OnceLock<Vec<Spot>> = OnceLock::new();
    S.get_or_init(|| {
        let yt = |id: &str| format!("https://www.youtube.com/channel/{id}/live");
        [
            ("NBC News NOW", "New York", 40.759, -73.980, "Private, United States", yt("UCeY0bbntWzzVIaj2z3QigXg")),
            ("CBS News 24/7", "New York", 40.768, -73.990, "Private, United States", yt("UC8p1vwvWtl6T73JiExfWs1g")),
            ("ABC News Live", "New York", 40.773, -73.980, "Private, United States", yt("UCBi2mrWuNuyYy4gbM6fU18Q")),
            ("Bloomberg TV", "New York", 40.762, -73.968, "Private, United States", yt("UCIALMKvObZNtJ6AmdCLP7Lg")),
            ("C-SPAN", "Washington, DC", 38.895, -77.010, "Non-profit, United States", "https://www.c-span.org/networks/?channel=c-span".into()),
            ("CBC News", "Toronto", 43.644, -79.387, "Public, Canada", yt("UCuFFtHWoLl5fauMMD5Ww2jA")),
            ("Sky News", "London", 51.487, -0.330, "Private, United Kingdom", yt("UCoMdktPbSTixAyNGwb-UYkQ")),
            ("France 24 English", "Paris", 48.831, 2.263, "Public, France", yt("UCQfwfsi5VrQ8yKZ-UWmAEFg")),
            ("DW News", "Berlin", 52.542, 13.387, "Public, Germany", yt("UCknLrEdhRCp1aegoMqRaCZg")),
            ("Al Jazeera English", "Doha", 25.315, 51.497, "State-funded, Qatar", yt("UCNye-wNBqNL5ZzHSJj3l8Bg")),
            ("NHK World-Japan", "Tokyo", 35.665, 139.696, "Public, Japan", yt("UCSPEjw8F2nQDtmUKPFNF7_A")),
            ("CNA", "Singapore", 1.297, 103.789, "State-owned, Singapore", yt("UC83jt4dlz1Gjl58fzQrrKZg")),
            ("WION", "Noida", 28.570, 77.325, "Private, India", yt("UC_gUM8rL-Lrg6O3adPW9K1g")),
            ("CGTN", "Beijing", 39.915, 116.464, "State-controlled, China", yt("UCgrNz-aDmcr2uuto8_DL2jg")),
            ("RT", "Moscow", 55.761, 37.643, "State-controlled, Russia", "https://www.rt.com/on-air/".into()),
        ]
        .into_iter()
        .map(|(name, city, lat, lon, who, url)| {
            let mut s = Spot::new(IntelLayer::Channels, name, "Live news channel", name, lat, lon);
            s.fact("Based in", city);
            s.fact("Ownership", who);
            s.url = url;
            s
        })
        .collect()
    })
}

// ------------------------------------------------------------ the person's own data

/// Reads GeoJSON points, lines and areas. ArcGIS, QGIS and most city data sites can export it.
pub fn parse_geojson(v: &Value, name: &str) -> Vec<Spot> {
    let one = [v.clone()];
    let list = v["features"].as_array().map(|a| a.as_slice()).unwrap_or(if v["type"] == "Feature" { &one } else { &[] });
    let line = |a: &Value| -> Vec<(f64, f64)> { a.as_array().into_iter().flatten().filter_map(|p| Some((p[1].as_f64()?, p[0].as_f64()?))).filter(|p| p.0.abs() <= 90.0 && p.1.abs() <= 180.0).collect() };
    list.iter()
        .take(5000)
        .enumerate()
        .filter_map(|(i, f)| {
            let (g, p) = (&f["geometry"], &f["properties"]);
            let text = |v: &Value| match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => String::new(),
            };
            let c = &g["coordinates"];
            let kind = g["type"].as_str()?;
            let shape: Rings = match kind {
                "LineString" => vec![line(c)],
                "MultiLineString" => c.as_array()?.iter().map(line).collect(),
                "Polygon" | "MultiPolygon" => rings(g),
                _ => vec![],
            };
            let (lat, lon) = match kind {
                "Point" => (c[1].as_f64()?, c[0].as_f64()?),
                "MultiPoint" => (c[0][1].as_f64()?, c[0][0].as_f64()?),
                _ => middle(&shape)?,
            };
            if lat.abs() > 90.0 || lon.abs() > 180.0 {
                return None;
            }
            let title = p.as_object().and_then(|o| ["name", "title", "label"].iter().find_map(|k| o.iter().find(|(x, _)| x.to_lowercase() == *k))).map(|(_, v)| text(v)).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Item {}", i + 1));
            let mut s = Spot::new(IntelLayer::Custom, format!("{name}#{i}"), name, title, lat, lon);
            (s.shape, s.filled) = (shape, kind.contains("Polygon"));
            let extra: Vec<String> = p.as_object().into_iter().flatten().filter(|(_, v)| !text(v).is_empty()).take(8).map(|(k, v)| format!("{k}: {}", crate::ui_home::trim(&text(v), 80))).collect();
            s.note = extra.join("\n");
            Some(s)
        })
        .collect()
}

pub fn refresh_custom(feed: &SharedFeed<Spot>, from: String) {
    refresh(feed, "That address", 15 * 60, move |_| {
        let t = if from.starts_with("https://") || from.starts_with("http://") {
            get_text(&from)?
        } else {
            let p = std::path::Path::new(&from);
            // A huge file would freeze the map.
            if std::fs::metadata(p).map(|m| m.len() > 40 << 20).unwrap_or(true) {
                return Err(FetchError::BadData);
            }
            std::fs::read_to_string(p).map_err(|_| FetchError::BadData)?
        };
        let name = from.split('?').next().unwrap_or("").rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("Your data").to_string();
        let v = parse_geojson(&json(t)?, &crate::ui_home::trim(&name, 40));
        if v.is_empty() { Err(FetchError::BadData) } else { Ok(v) }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn links_and_notices_are_safe() {
        assert_eq!(web_link("https://a.example/x?b=1&c=2"), "https://a.example/x?b=1&c=2");
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "https://a/\" & calc", "https://a b", "https://a/|x", ""] {
            assert_eq!(web_link(bad), "", "{bad}");
        }
        assert_eq!(plain_text("M5 ’; calc; $(rm) \"x\"\nnear Lima"), "M5 calc (rm) x near Lima");
    }

    #[test]
    fn layer_names_round_trip_and_know_osiris() {
        assert_eq!(IntelLayer::all().count(), 18);
        for l in IntelLayer::all() {
            assert_eq!(layers_from_names(l.key()), vec![l]);
        }
        let asked = "military,maritime,satellites,cctv,cctv_previews,live_news,earthquakes,infrastructure,global_incidents,alert_pins,day_night,cables,sdk_sea,sdk_air,sdk_naval,wind_controls,rain_controls,gdelt_events";
        for n in asked.split(',') {
            assert_eq!(layers_from_names(n).len(), 1, "{n} has no layer");
        }
        assert_eq!(layers_from_names(asked).len(), 15);
    }

    #[test]
    fn ships_join_names_and_skip_old_positions() {
        let loc = json!({"features": [
            {"mmsi": 1, "geometry": {"coordinates": [22.2, 60.4]}, "properties": {"sog": 11.5, "cog": 90.0, "heading": 511, "timestampExternal": 1_000_000_000_000i64}},
            {"mmsi": 2, "geometry": {"coordinates": [22.2, 60.4]}, "properties": {"sog": 102.3, "cog": 360.0, "timestampExternal": 1_000_000_000_000i64}},
            {"mmsi": 3, "geometry": {"coordinates": [22.2, 60.4]}, "properties": {"timestampExternal": 0}}]});
        let meta = json!([{"mmsi": 1, "name": "KEY SOUTH ", "shipType": 80, "eta": 846976, "destination": "LVLPX"}, {"mmsi": 2, "shipType": 35}]);
        let s = parse_ships(&loc, &meta, 1_000_000_010.0);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].title.as_str(), s[0].kind.as_str()), ("KEY SOUTH", "Tanker"));
        assert!(s[0].facts.contains(&("Arrival", "Dec 29, 18:00 UTC".into())));
        assert_eq!(s[0].motion.unwrap().1, 90.0);
        assert_eq!((s[1].kind.as_str(), s[1].motion.unwrap().0), ("Navy", 0.0));
        let (la, lo) = s[0].at(1_000_000_060.0);
        assert!((la - 60.4).abs() < 1e-6 && lo > 22.2);
    }

    #[test]
    fn gdacs_keeps_only_strong_earthquakes() {
        let f = |t: &str, l: &str, id: i64| json!({"geometry": {"coordinates": [10.0, 20.0]}, "properties": {"eventtype": t, "eventid": id, "alertlevel": l, "name": "x", "iscurrent": "true", "fromdate": "2026-12-30T02:14:09", "url": {"report": "https://evil.example/"}}});
        let s = parse_gdacs(&json!({"features": [f("EQ", "Green", 1), f("EQ", "Red", 2), f("FL", "Orange", 3), f("FL", "Orange", 3)]}));
        assert_eq!(s.iter().map(|s| (s.kind.as_str(), s.level)).collect::<Vec<_>>(), [("Earthquake", 3), ("Flood", 2)]);
        assert_eq!((s[0].url.as_str(), s[0].from), ("", 1_798_596_849));
    }

    #[test]
    fn storm_positions_become_a_track() {
        let f = |d: &str, lon: f64| json!({"geometry": {"coordinates": [lon, -10.0]}, "properties": {"id": "E1", "title": "Cyclone", "date": d, "magnitudeValue": 35.0, "magnitudeUnit": "kts", "categories": [{"id": "severeStorms"}], "sources": []}});
        let s = parse_eonet(&json!({"features": [f("2026-12-23T00:00:00Z", 12.0), f("2026-12-22T00:00:00Z", 10.0)]}));
        assert_eq!((s.len(), s[0].lon, s[0].shape[0].len()), (1, 12.0, 2));
        assert_eq!(s[0].shape[0][0].1, 10.0);
    }

    #[test]
    fn fires_are_grouped_and_faint_ones_dropped() {
        let csv = "latitude,longitude,bright_ti4,scan,track,acq_date,acq_time,satellite,confidence,version,bright_ti5,frp,daynight\n10.01,20.01,1,1,1,2026-12-29,0030,N20,nominal,2,1,5.0,N\n10.02,20.03,1,1,1,2026-12-29,1230,N20,high,2,1,7.0,D\n10.02,20.03,1,1,1,2026-12-29,1230,N20,low,2,1,99,D\n-5.0,20.0,1,1,1,2026-12-29,1,N20,nominal,2,1,1,D\n";
        let f = parse_fires(csv).unwrap();
        assert_eq!((f.len(), f[0].count, f[0].mw), (2, 2, 12.0));
        assert_eq!(f[0].last - f[0].first, 12 * 3600);
        assert_eq!(f[1].first.rem_euclid(86_400), 60);
        assert!(parse_fires("<html>").is_none());
    }

    #[test]
    fn alerts_without_an_outline_use_their_zones() {
        let v = json!({"features": [
            {"geometry": {"type": "Polygon", "coordinates": [[[-97.0, 31.0], [-96.0, 31.0], [-96.0, 32.0], [-97.0, 31.0]]]}, "properties": {"id": "a", "event": "Flood Warning", "severity": "Severe", "ends": "2026-12-30T04:00:00-08:00"}},
            {"geometry": null, "properties": {"id": "b", "event": "Blizzard Warning", "severity": "Extreme", "affectedZones": ["z1"]}},
            {"geometry": null, "properties": {"id": "c", "event": "Frost", "severity": "Minor", "affectedZones": ["z2"]}}]});
        let zone = |z: &str| (z == "z1").then(|| vec![vec![(40.0, -90.0), (41.0, -90.0), (41.0, -91.0)]]);
        let s = parse_alerts(&v, &zone);
        assert_eq!(s.iter().map(|s| (s.id.as_str(), s.level)).collect::<Vec<_>>(), [("a", 2), ("b", 3)]);
        assert!(s[0].until > 0 && s[0].filled);
        assert!(zone_file("https://api.weather.gov/zones/forecast/ORZ049").is_some());
        assert!(zone_file("https://api.weather.gov/zones/../../x").is_none() && zone_file("https://evil.example/zones/a").is_none());
    }

    fn gdelt_row(root: &str, geo: &str, day: &str, url: &str) -> String {
        let mut f = vec![""; 61];
        (f[25], f[1], f[28], f[32], f[33], f[51], f[52], f[56], f[57], f[59], f[60]) = ("1", day, root, "2", "5", geo, "Lyon, France", "45.7", "4.8", "20261230040000", url);
        f.join("\t")
    }

    #[test]
    fn news_rows_are_filtered_and_joined() {
        let t = [
            gdelt_row("14", "4", "20261229", "https://a.example/1"),
            gdelt_row("14", "4", "20261229", "https://b.example/2"),
            gdelt_row("14", "4", "20261229", "https://b.example/2"),
            gdelt_row("14", "1", "20261229", "https://a.example/3"),
            gdelt_row("03", "4", "20261229", "https://a.example/4"),
            gdelt_row("19", "4", "20251230", "https://a.example/5"),
            gdelt_row("19", "4", "20261229", "file:///x"),
        ]
        .join("\n");
        let rows = parse_gdelt(&t);
        assert_eq!(rows.len(), 3);
        let s = group_news(&rows);
        assert_eq!((s.len(), s[0].title.as_str()), (1, "Protest: Lyon, France"));
        assert!(s[0].facts.contains(&("Coverage", "2 outlets, about 10 articles".into())));
    }

    #[test]
    fn unzips_a_single_file() {
        use std::io::Write;
        let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        e.write_all(b"hello\tworld").unwrap();
        let body = e.finish().unwrap();
        let mut z = b"PK\x03\x04\x14\0\0\0\x08\0".to_vec();
        z.extend([0; 16]);
        z.extend([1, 0, 0, 0, b'a']);
        z.extend(body);
        assert_eq!(unzip_first(&z).unwrap(), "hello\tworld");
        assert!(unzip_first(b"PK").is_none() && unzip_first(b"<html></html>").is_none());
    }

    #[test]
    fn rain_time_is_the_end_of_the_last_period() {
        let x = "<Domain>2026-12-28T00:00:00Z/2026-12-28T10:00:00Z/PT30M,2026-12-29/2026-12-29T22:30:00Z/PT30M</Domain>";
        assert_eq!(parse_rain_time(x), Some(iso("2026-12-29T22:30:00Z")));
        assert!(parse_rain_time("<html>").is_none());
        assert!(rain_tile(iso("2026-12-29T22:44:00Z"), 2, 1, 3).unwrap().ends_with("2026-12-29T22:30:00Z/GoogleMapsCompatible_Level6/2/3/1.png"));
    }

    #[test]
    fn bundled_places_load() {
        assert!(sites().len() > 450);
        assert!(sites().iter().any(|s| s.title == "Strait of Hormuz"));
        assert!(channels().iter().all(|c| !web_link(&c.url).is_empty()));
    }

    #[test]
    fn camera_names_and_filters() {
        assert_eq!(finnish_name("kt51_Inkoo"), "Road 51, Inkoo");
        let v = json!({"data": [{"cctv": {"inService": "false", "location": {"latitude": "34", "longitude": "-118", "locationName": "x"}, "imageData": {"static": {"currentImageURL": "https://cwwp2.dot.ca.gov/a.jpg"}}}},
            {"cctv": {"inService": "true", "location": {"latitude": "34", "longitude": "-118", "locationName": "y"}, "imageData": {"static": {"currentImageURL": "https://cwwp2.dot.ca.gov/a.jpg"}}}}]});
        assert_eq!(parse_caltrans(&v).len(), 1);
    }

    #[test]
    fn own_geojson_points_lines_and_areas() {
        let v = json!({"type": "FeatureCollection", "features": [
            {"geometry": {"type": "Point", "coordinates": [1.0, 2.0]}, "properties": {"Name": "Well", "depth": 30}},
            {"geometry": {"type": "LineString", "coordinates": [[1.0, 2.0], [3.0, 4.0]]}, "properties": null},
            {"geometry": {"type": "Point", "coordinates": [500000.0, 4000000.0]}, "properties": {}}]});
        let s = parse_geojson(&v, "mine");
        assert_eq!(s.len(), 2, "coordinates that aren't degrees are left out");
        assert_eq!((s[0].title.as_str(), s[0].lat, s[1].shape.len()), ("Well", 2.0, 1));
        assert!(s[0].note.contains("depth: 30"));
    }

    #[test]
    fn time_bar_rules() {
        let mut s = Spot::new(IntelLayer::News, "a", "", "", 1.0, 1.0);
        (s.from, s.until) = (100, 200);
        assert!(!s.current(50.0, false) && s.current(150.0, false) && !s.current(250.0, true));
        s.motion = Some((1.0, 1.0, 1.0));
        assert!(s.current(0.0, true) && !s.current(150.0, false));
    }
}
