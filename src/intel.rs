//! Data layers for the Intel section. No drawing happens here.
//!
//! - Day and night: computed on this computer from the time (low-precision solar position).
//! - Earthquakes: USGS real-time GeoJSON summary feeds.
//! - Satellites: CelesTrak GP element sets (OMM JSON), propagated on this computer with SGP4.
//!   CelesTrak asks clients to download each group at most once per update (every two hours) and
//!   to stop when it answers with an error, so every group is cached on disk and errors back off.
//! - Undersea cables: a bundled extract of OpenStreetMap (ODbL), see `assets/intel/README.md`.

use crate::fsutil::now_secs;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const EARTH_RADIUS_KM: f64 = 6378.137;

pub(crate) fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).user_agent(concat!("NeatCraft/", env!("CARGO_PKG_VERSION"))).build()
}

/// Wraps a longitude into -180..180.
pub fn wrap_lon(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

// ------------------------------------------------------------ Sun

/// Days since the J2000 epoch (2000-01-01 12:00 UTC).
fn j2000_days(unix: f64) -> f64 {
    (unix - 946_728_000.0) / 86_400.0
}

/// Greenwich mean sidereal time in radians.
fn gmst(unix: f64) -> f64 {
    let d = j2000_days(unix);
    let t = d / 36_525.0;
    (280.460_618_37 + 360.985_647_366_29 * d + 0.000_387_933 * t * t).rem_euclid(360.0).to_radians()
}

/// The point on Earth where the sun is directly overhead, as `(lat, lon)` in degrees.
/// Good to about 0.01 degrees, from the low-precision formula in the Astronomical Almanac.
pub fn subsolar_point(unix: f64) -> (f64, f64) {
    let d = j2000_days(unix);
    let g = (357.529 + 0.985_600_28 * d).to_radians();
    let q = 280.459 + 0.985_647_36 * d;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.000_000_36 * d).to_radians();
    let ra = (e.cos() * l.sin()).atan2(l.cos());
    let dec = (e.sin() * l.sin()).asin();
    (dec.to_degrees(), wrap_lon((ra - gmst(unix)).to_degrees()))
}

/// Height of the sun above the horizon at a place, in degrees. Negative at night.
pub fn sun_altitude(lat: f64, lon: f64, sun: (f64, f64)) -> f64 {
    let (la, de, h) = (lat.to_radians(), sun.0.to_radians(), (lon - sun.1).to_radians());
    (la.sin() * de.sin() + la.cos() * de.cos() * h.cos()).clamp(-1.0, 1.0).asin().to_degrees()
}

/// How dark a place is: 0 in daylight, 1 once the sun is 18 degrees down (end of twilight).
pub fn darkness(sun_alt: f64) -> f32 {
    let t = (-sun_alt / 18.0).clamp(0.0, 1.0) as f32;
    t * t * (3.0 - 2.0 * t)
}

/// Latitude of the sunrise/sunset line at a longitude.
pub fn terminator_lat(lon: f64, sun: (f64, f64)) -> f64 {
    // At an equinox the line runs through both poles, so keep the declination off zero.
    let dec = if sun.0.abs() < 0.01 { 0.01_f64.copysign(sun.0) } else { sun.0 };
    (-(lon - sun.1).to_radians().cos() / dec.to_radians().tan()).atan().to_degrees()
}

// ------------------------------------------------------------ Feeds

/// One downloaded data set and how fresh it is.
pub struct Feed<T> {
    pub data: Arc<Vec<T>>,
    /// When the data was downloaded (unix seconds), 0 if never.
    pub at: i64,
    pub loading: bool,
    pub error: Option<String>,
    /// Do not ask the server again before this time.
    pub next_try: i64,
}

// Written out because deriving would ask for `T: Clone`, and the list is shared, not copied.
impl<T> Clone for Feed<T> {
    fn clone(&self) -> Self {
        Feed { data: self.data.clone(), at: self.at, loading: self.loading, error: self.error.clone(), next_try: self.next_try }
    }
}

impl<T> Default for Feed<T> {
    fn default() -> Self {
        Feed { data: Arc::new(vec![]), at: 0, loading: false, error: None, next_try: 0 }
    }
}

pub type SharedFeed<T> = Arc<Mutex<Feed<T>>>;

/// Marks a feed as loading if it is due. Returns false when there is nothing to do.
pub(crate) fn claim<T>(feed: &SharedFeed<T>, now: i64) -> bool {
    match feed.lock() {
        Ok(mut f) if !f.loading && now >= f.next_try => {
            f.loading = true;
            true
        }
        _ => false,
    }
}

pub enum FetchError {
    /// The server answered with this status.
    Status(u16),
    Offline,
    BadData,
}

impl FetchError {
    pub fn text(&self, host: &str) -> String {
        match self {
            FetchError::Status(c) => format!("{host} answered with error {c}"),
            FetchError::Offline => format!("Couldn't reach {host}"),
            FetchError::BadData => format!("{host} sent data that couldn't be read"),
        }
    }
}

pub(crate) fn get_text(url: &str) -> Result<String, FetchError> {
    get_text_as(url, &[])
}

pub(crate) fn get_text_as(url: &str, headers: &[(&str, &str)]) -> Result<String, FetchError> {
    use std::io::Read;
    let q = headers.iter().fold(agent().get(url), |q, (k, v)| q.set(k, v));
    match q.call() {
        // ureq hands back redirects it did not follow and other 2xx codes as Ok.
        Ok(r) if r.status() == 200 => {
            let mut s = String::new();
            r.into_reader().take(64 * 1024 * 1024).read_to_string(&mut s).map_err(|_| FetchError::Offline)?;
            Ok(s)
        }
        Ok(r) => Err(FetchError::Status(r.status())),
        Err(ureq::Error::Status(c, _)) => Err(FetchError::Status(c)),
        Err(_) => Err(FetchError::Offline),
    }
}

// ------------------------------------------------------------ Earthquakes

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeWindow {
    Day,
    Week,
    Month,
}

impl QuakeWindow {
    pub const ALL: [QuakeWindow; 3] = [QuakeWindow::Day, QuakeWindow::Week, QuakeWindow::Month];

    pub fn label(self) -> &'static str {
        match self {
            QuakeWindow::Day => "Past day, M2.5+",
            QuakeWindow::Week => "Past week, M4.5+",
            QuakeWindow::Month => "Past month, significant",
        }
    }

    fn url(self) -> &'static str {
        match self {
            QuakeWindow::Day => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson",
            QuakeWindow::Week => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/4.5_week.geojson",
            QuakeWindow::Month => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/significant_month.geojson",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quake {
    pub id: String,
    pub mag: f64,
    pub mag_type: String,
    pub place: String,
    /// Unix seconds.
    pub time: i64,
    pub lat: f64,
    pub lon: f64,
    pub depth_km: f64,
    pub felt: u64,
    pub tsunami: bool,
    /// PAGER impact level: green, yellow, orange or red.
    pub alert: Option<String>,
    pub reviewed: bool,
    pub url: String,
}

pub fn parse_quakes(v: &Value) -> Vec<Quake> {
    let mut out: Vec<Quake> = v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            let c = &f["geometry"]["coordinates"];
            // The feeds also list quarry blasts and other events. Keep earthquakes only.
            if p["type"].as_str().is_some_and(|t| t != "earthquake") {
                return None;
            }
            Some(Quake {
                id: f["id"].as_str()?.to_string(),
                mag: p["mag"].as_f64()?,
                mag_type: p["magType"].as_str().unwrap_or("").to_string(),
                place: p["place"].as_str().unwrap_or("Unknown place").to_string(),
                time: p["time"].as_i64()? / 1000,
                lon: c[0].as_f64()?,
                lat: c[1].as_f64()?,
                depth_km: c[2].as_f64().unwrap_or(0.0),
                felt: p["felt"].as_u64().unwrap_or(0),
                tsunami: p["tsunami"].as_i64() == Some(1),
                alert: p["alert"].as_str().map(str::to_string),
                reviewed: p["status"].as_str() == Some("reviewed"),
                // Opened in the browser on request, so accept only the agency's own pages.
                url: p["url"].as_str().filter(|u| u.starts_with("https://earthquake.usgs.gov/")).unwrap_or("").to_string(),
            })
        })
        .collect();
    out.sort_by_key(|q| std::cmp::Reverse(q.time));
    out
}

/// USGS rebuilds the feeds every minute. Five minutes is fresh enough here and lighter on them.
const QUAKE_REFRESH: i64 = 5 * 60;

pub fn refresh_quakes(feed: &SharedFeed<Quake>, window: QuakeWindow) {
    if !claim(feed, now_secs()) {
        return;
    }
    let feed = feed.clone();
    std::thread::spawn(move || {
        let got = get_text(window.url())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|_| FetchError::BadData))
            .and_then(|v| if v["features"].is_array() { Ok(parse_quakes(&v)) } else { Err(FetchError::BadData) });
        let now = now_secs();
        if let Ok(mut f) = feed.lock() {
            f.loading = false;
            f.next_try = now + QUAKE_REFRESH;
            match got {
                Ok(q) => {
                    f.data = Arc::new(q);
                    f.at = now;
                    f.error = None;
                }
                Err(e) => f.error = Some(e.text("USGS")),
            }
        }
    });
}

// ------------------------------------------------------------ Satellites

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SatGroup {
    Stations,
    Bright,
    Weather,
    Navigation,
    EarthObs,
    Starlink,
}

impl SatGroup {
    pub const ALL: [SatGroup; 6] = [SatGroup::Stations, SatGroup::Bright, SatGroup::Weather, SatGroup::Navigation, SatGroup::EarthObs, SatGroup::Starlink];

    pub fn label(self) -> &'static str {
        match self {
            SatGroup::Stations => "Space stations",
            SatGroup::Bright => "Brightest objects",
            SatGroup::Weather => "Weather",
            SatGroup::Navigation => "Navigation (GPS and others)",
            SatGroup::EarthObs => "Earth observation",
            SatGroup::Starlink => "Starlink",
        }
    }

    pub fn color(self) -> [u8; 3] {
        match self {
            SatGroup::Stations => [255, 132, 208],
            SatGroup::Bright => [236, 240, 248],
            SatGroup::Weather => [96, 208, 255],
            SatGroup::Navigation => [134, 232, 150],
            SatGroup::EarthObs => [255, 158, 104],
            SatGroup::Starlink => [186, 160, 255],
        }
    }

    /// CelesTrak's name for the group.
    fn key(self) -> &'static str {
        match self {
            SatGroup::Stations => "stations",
            SatGroup::Bright => "visual",
            SatGroup::Weather => "weather",
            SatGroup::Navigation => "gnss",
            SatGroup::EarthObs => "resource",
            SatGroup::Starlink => "starlink",
        }
    }
}

/// A satellite whose orbit is ready to be propagated.
pub struct Sat {
    pub name: String,
    pub norad: u64,
    pub intl: String,
    pub group: SatGroup,
    pub epoch: f64,
    pub inclination: f64,
    pub period_min: f64,
    constants: sgp4::Constants,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SatPos {
    pub lat: f64,
    pub lon: f64,
    pub alt_km: f64,
    pub speed_kms: f64,
}

/// Converts an inertial position (TEME, km) to latitude, longitude and height above the ellipsoid.
fn teme_to_geodetic(p: [f64; 3], unix: f64) -> (f64, f64, f64) {
    const F: f64 = 1.0 / 298.257_223_563;
    let e2 = F * (2.0 - F);
    let lon = wrap_lon((p[1].atan2(p[0]) - gmst(unix)).to_degrees());
    let r = p[0].hypot(p[1]);
    let mut lat = p[2].atan2(r);
    let mut c = 1.0;
    for _ in 0..5 {
        c = 1.0 / (1.0 - e2 * lat.sin().powi(2)).sqrt();
        lat = (p[2] + EARTH_RADIUS_KM * c * e2 * lat.sin()).atan2(r);
    }
    // r / cos(lat) breaks down near the poles, so use whichever axis is better conditioned.
    let alt = if lat.abs() < 1.2 { r / lat.cos() - EARTH_RADIUS_KM * c } else { p[2] / lat.sin() - EARTH_RADIUS_KM * c * (1.0 - e2) };
    (lat.to_degrees(), lon, alt)
}

impl Sat {
    fn new(e: &sgp4::Elements, group: SatGroup) -> Option<Sat> {
        let epoch = e.datetime.and_utc();
        Some(Sat {
            name: e.object_name.clone().unwrap_or_else(|| format!("Object {}", e.norad_id)),
            norad: e.norad_id,
            intl: e.international_designator.clone().unwrap_or_default(),
            group,
            epoch: epoch.timestamp() as f64 + epoch.timestamp_subsec_micros() as f64 / 1e6,
            inclination: e.inclination,
            period_min: if e.mean_motion > 0.0 { 1440.0 / e.mean_motion } else { 0.0 },
            constants: sgp4::Constants::from_elements(e).ok()?,
        })
    }

    /// Position at a unix time. None when the orbit has decayed or the elements no longer fit.
    pub fn at(&self, unix: f64) -> Option<SatPos> {
        let p = self.constants.propagate(sgp4::MinutesSinceEpoch((unix - self.epoch) / 60.0)).ok()?;
        let (lat, lon, alt_km) = teme_to_geodetic(p.position, unix);
        let v = p.velocity;
        let speed_kms = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (lat.is_finite() && lon.is_finite() && alt_km > 80.0).then_some(SatPos { lat, lon, alt_km, speed_kms })
    }

    /// The path over the ground for one orbit, starting a quarter orbit ago.
    pub fn ground_track(&self, unix: f64) -> Vec<(f64, f64)> {
        let period = self.period_min.clamp(80.0, 1440.0) * 60.0;
        (0..=180).filter_map(|i| self.at(unix + period * (i as f64 / 180.0 - 0.25))).map(|p| (p.lat, p.lon)).collect()
    }
}

/// Radius on the ground, in km, of the area that can see a satellite above its horizon.
pub fn footprint_km(alt_km: f64) -> f64 {
    6371.0 * (6371.0 / (6371.0 + alt_km.max(0.0))).acos()
}

/// Points of a circle on the ground around a place, as `(lat, lon)`.
pub fn ground_circle(lat: f64, lon: f64, radius_km: f64) -> Vec<(f64, f64)> {
    let (la, d) = (lat.to_radians(), radius_km / 6371.0);
    (0..=96)
        .map(|i| {
            let b = i as f64 / 96.0 * std::f64::consts::TAU;
            let la2 = (la.sin() * d.cos() + la.cos() * d.sin() * b.cos()).clamp(-1.0, 1.0).asin();
            let lo2 = lon.to_radians() + (b.sin() * d.sin() * la.cos()).atan2(d.cos() - la.sin() * la2.sin());
            (la2.to_degrees(), wrap_lon(lo2.to_degrees()))
        })
        .collect()
}

pub fn parse_sats(json: &str, group: SatGroup) -> Option<Vec<Sat>> {
    let rows: Vec<Value> = serde_json::from_str(json).ok()?;
    // One odd record must not hide the rest of the group.
    Some(rows.into_iter().filter_map(|r| serde_json::from_value::<sgp4::Elements>(r).ok()).filter_map(|e| Sat::new(&e, group)).collect())
}

/// CelesTrak publishes new elements every two hours.
const SAT_REFRESH: i64 = 2 * 3600;
/// Orbits drift away from the elements. Past two weeks the positions are no longer worth showing.
const SAT_MAX_AGE: i64 = 14 * 86_400;

pub(crate) fn cache_dir() -> PathBuf {
    crate::state::Persisted::path().with_file_name("intel-cache")
}

fn file_time(p: &Path) -> Option<i64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}

pub(crate) fn write_atomic(p: &Path, text: &str) {
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

/// How long to leave CelesTrak alone after a failed request, following its usage policy.
fn sat_backoff(e: &FetchError) -> i64 {
    match e {
        FetchError::Status(c) if *c >= 500 => 15 * 60,
        FetchError::Status(_) | FetchError::BadData => SAT_REFRESH,
        FetchError::Offline => 5 * 60,
    }
}

pub fn refresh_sats(feed: &SharedFeed<Sat>, group: SatGroup) {
    if !claim(feed, now_secs()) {
        return;
    }
    let feed = feed.clone();
    std::thread::spawn(move || {
        let dir = cache_dir();
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{}.json", group.key()));
        // Holds the time until which the server must not be asked, so a restart doesn't reset it.
        let hold = dir.join(format!("{}.hold", group.key()));
        let now = now_secs();
        let read_cache = || {
            let at = file_time(&file).filter(|t| now - t < SAT_MAX_AGE)?;
            let sats = parse_sats(&std::fs::read_to_string(&file).ok()?, group)?;
            Some((at, sats))
        };
        let held: i64 = std::fs::read_to_string(&hold).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        // A clock that was set wrong can leave a hold far ahead. Never wait longer than one update.
        let held = if held > now + SAT_REFRESH { 0 } else { held };
        let cached = read_cache();
        let age = cached.as_ref().map(|(at, _)| (now - at).max(0));

        let (result, error, next) = if age.is_some_and(|a| a < SAT_REFRESH) {
            (cached, None, now + SAT_REFRESH - age.unwrap_or(0))
        } else if held > now {
            (cached, Some("Waiting before asking CelesTrak again".to_string()), held)
        } else {
            let url = format!("https://celestrak.org/NORAD/elements/gp.php?GROUP={}&FORMAT=json", group.key());
            let got = get_text(&url).and_then(|t| match parse_sats(&t, group) {
                Some(s) if !s.is_empty() => {
                    write_atomic(&file, &t);
                    let _ = std::fs::remove_file(&hold);
                    Ok(s)
                }
                _ => Err(FetchError::BadData),
            });
            match got {
                Ok(s) => (Some((now, s)), None, now + SAT_REFRESH),
                Err(e) => {
                    let until = now + sat_backoff(&e);
                    write_atomic(&hold, &until.to_string());
                    (cached, Some(e.text("CelesTrak")), until)
                }
            }
        };
        if let Ok(mut f) = feed.lock() {
            f.loading = false;
            f.next_try = next;
            f.error = error;
            if let Some((at, sats)) = result {
                f.data = Arc::new(sats);
                f.at = at;
            }
        }
    });
}

/// A satellite and where it is now.
#[derive(Clone)]
pub struct LiveSat {
    pub sats: Arc<Vec<Sat>>,
    pub idx: usize,
    pub pos: SatPos,
}

impl LiveSat {
    pub fn sat(&self) -> &Sat {
        &self.sats[self.idx]
    }
}

#[derive(Default)]
pub struct Sky {
    pub live: Arc<Vec<LiveSat>>,
    pub at: f64,
    busy: bool,
}

pub type SharedSky = Arc<Mutex<Sky>>;

/// Recomputes every position off the UI thread. A satellite listed in several groups appears once.
pub fn propagate(sky: &SharedSky, groups: Vec<Arc<Vec<Sat>>>, unix: f64) {
    match sky.lock() {
        Ok(mut s) if !s.busy => s.busy = true,
        _ => return,
    }
    let sky = sky.clone();
    std::thread::spawn(move || {
        let mut seen = HashSet::new();
        let mut live = vec![];
        for sats in &groups {
            for (idx, s) in sats.iter().enumerate() {
                if !seen.insert(s.norad) {
                    continue;
                }
                if let Some(pos) = s.at(unix) {
                    live.push(LiveSat { sats: sats.clone(), idx, pos });
                }
            }
        }
        if let Ok(mut g) = sky.lock() {
            g.live = Arc::new(live);
            g.at = unix;
            g.busy = false;
        }
    });
}

// ------------------------------------------------------------ Undersea cables

#[derive(Clone, Debug, Deserialize)]
pub struct Cable {
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "o", default)]
    pub operator: String,
    /// Year the cable entered service, 0 if unknown.
    #[serde(rename = "y", default)]
    pub year: u16,
    /// The mappers marked part of the route as a guess.
    #[serde(rename = "g", default)]
    pub guessed: bool,
    /// Lines as `[lon, lat]` pairs.
    #[serde(rename = "p")]
    pub parts: Vec<Vec<[f64; 2]>>,
    /// `(min_lon, min_lat, max_lon, max_lat)`, filled in after loading.
    #[serde(skip)]
    pub bbox: (f64, f64, f64, f64),
}

impl Cable {
    pub fn length_km(&self) -> f64 {
        self.parts.iter().flat_map(|p| p.windows(2)).map(|w| crate::weather_pro::haversine_km(w[0][1], w[0][0], w[1][1], w[1][0])).sum()
    }
}

/// Every cable in the bundled extract. Empty if the file can't be read.
pub fn cables() -> &'static [Cable] {
    static C: OnceLock<Vec<Cable>> = OnceLock::new();
    C.get_or_init(|| {
        let mut v: Vec<Cable> = serde_json::from_slice(include_bytes!("../assets/intel/cables.json")).unwrap_or_default();
        for c in &mut v {
            c.bbox = c.parts.iter().flatten().fold((180.0, 90.0, -180.0, -90.0), |b, p| (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1])));
        }
        v
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix(s: &str) -> f64 {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp() as f64
    }

    #[test]
    fn sun_is_where_the_almanac_says() {
        // Solstices and equinox of 2024, from the US Naval Observatory.
        assert!((subsolar_point(unix("2024-06-20T20:51:00Z")).0 - 23.44).abs() < 0.02);
        assert!((subsolar_point(unix("2024-12-21T09:20:00Z")).0 + 23.44).abs() < 0.02);
        assert!(subsolar_point(unix("2024-03-20T03:06:00Z")).0.abs() < 0.02);
        // The equation of time is about -14.2 minutes on 11 February, so the sun crosses Greenwich late.
        let (_, lon) = subsolar_point(unix("2024-02-11T12:00:00Z"));
        assert!((lon - 14.2 / 4.0).abs() < 0.1, "{lon}");
    }

    #[test]
    fn terminator_has_the_sun_on_the_horizon() {
        for t in ["2024-06-20T03:00:00Z", "2024-03-20T03:06:00Z", "2024-12-01T18:30:00Z"] {
            let sun = subsolar_point(unix(t));
            for lon in (-180..180).step_by(15) {
                let alt = sun_altitude(terminator_lat(lon as f64, sun), lon as f64, sun);
                assert!(alt.abs() < 0.05, "{t} {lon}: {alt}");
            }
            assert!((sun_altitude(sun.0, sun.1, sun) - 90.0).abs() < 0.01);
        }
        assert_eq!(darkness(5.0), 0.0);
        assert_eq!(darkness(-30.0), 1.0);
    }

    #[test]
    fn quake_feed_parses_and_drops_other_events() {
        let v: Value = serde_json::from_str(
            r#"{"features":[
            {"id":"us1","properties":{"mag":5.4,"place":"10 km S of Somewhere","time":1700000000000,"url":"https://earthquake.usgs.gov/earthquakes/eventpage/us1","felt":12,"alert":"green","status":"reviewed","tsunami":1,"magType":"mww","type":"earthquake"},"geometry":{"coordinates":[142.1,38.2,35.0]}},
            {"id":"us2","properties":{"mag":3.0,"place":null,"time":1700000500000,"url":"https://example.com/x","felt":null,"alert":null,"status":"automatic","tsunami":0,"type":"earthquake"},"geometry":{"coordinates":[-117.5,35.7,null]}},
            {"id":"q3","properties":{"mag":2.6,"time":1700000600000,"type":"quarry blast"},"geometry":{"coordinates":[1,2,0]}},
            {"id":"q4","properties":{"mag":null,"time":1700000600000,"type":"earthquake"},"geometry":{"coordinates":[1,2,0]}}]}"#,
        )
        .unwrap();
        let q = parse_quakes(&v);
        assert_eq!(q.len(), 2);
        assert_eq!((q[0].id.as_str(), q[0].place.as_str(), q[0].url.as_str()), ("us2", "Unknown place", ""));
        assert!(q[1].tsunami && q[1].reviewed && q[1].felt == 12);
        assert_eq!((q[1].lat, q[1].lon, q[1].time), (38.2, 142.1, 1_700_000_000));
    }

    // The ISS record from CelesTrak's own format documentation, once with a six-digit catalog number.
    fn iss(id: &str) -> String {
        format!(
            r#"{{"OBJECT_NAME":"ISS (ZARYA)","OBJECT_ID":"1998-067A","EPOCH":"2020-07-12T21:16:01.000416","MEAN_MOTION":15.49507896,"ECCENTRICITY":0.0001413,"INCLINATION":51.6461,"RA_OF_ASC_NODE":221.2784,"ARG_OF_PERICENTER":89.1723,"MEAN_ANOMALY":280.4612,"EPHEMERIS_TYPE":0,"CLASSIFICATION_TYPE":"U","NORAD_CAT_ID":{id},"ELEMENT_SET_NO":999,"REV_AT_EPOCH":23600,"BSTAR":-3.1515e-5,"MEAN_MOTION_DOT":-2.218e-5,"MEAN_MOTION_DDOT":0}}"#
        )
    }

    #[test]
    fn satellites_parse_and_propagate() {
        let sats = parse_sats(&format!("[{},{{\"OBJECT_NAME\":\"BROKEN\"}},{}]", iss("25544"), iss("270001")), SatGroup::Stations).unwrap();
        assert_eq!(sats.iter().map(|s| s.norad).collect::<Vec<_>>(), [25544, 270001]);
        let s = &sats[0];
        assert!((s.period_min - 92.93).abs() < 0.05);
        let mut top: f64 = 0.0;
        for m in 0..93 {
            let p = s.at(s.epoch + m as f64 * 60.0).unwrap();
            assert!((400.0..450.0).contains(&p.alt_km), "{p:?}");
            assert!((7.5..7.8).contains(&p.speed_kms), "{p:?}");
            top = top.max(p.lat.abs());
        }
        // Geodetic latitude peaks slightly above the inclination.
        assert!((51.3..52.0).contains(&top), "{top}");
        assert!(s.ground_track(s.epoch).len() > 170);
    }

    #[test]
    fn geodetic_conversion_at_known_points() {
        let t = unix("2024-01-01T00:00:00Z");
        let g = gmst(t);
        let (lat, lon, alt) = teme_to_geodetic([(EARTH_RADIUS_KM + 500.0) * g.cos(), (EARTH_RADIUS_KM + 500.0) * g.sin(), 0.0], t);
        assert!(lat.abs() < 1e-9 && lon.abs() < 1e-6 && (alt - 500.0).abs() < 1e-6);
        let (lat, _, alt) = teme_to_geodetic([0.0, 0.0, 6356.752 + 700.0], t);
        assert!((lat - 90.0).abs() < 1e-6 && (alt - 700.0).abs() < 0.01);
        // The orbit library has its own sidereal time, from the older IAU formula.
        let theirs = sgp4::iau_epoch_to_sidereal_time(j2000_days(t) / 365.25);
        assert!((g - theirs).abs() < 1e-5, "{g} {theirs}");
    }

    #[test]
    fn footprints_are_circles_on_the_ground() {
        assert!((footprint_km(420.0) - 2250.0).abs() < 60.0);
        for (la, lo) in ground_circle(70.0, 175.0, 1500.0) {
            assert!((crate::weather_pro::haversine_km(70.0, 175.0, la, lo) - 1500.0).abs() < 2.0);
        }
    }

    #[test]
    fn cable_extract_is_sound() {
        let c = cables();
        assert!(c.len() > 100, "{} cables", c.len());
        for c in c {
            assert!(!c.name.is_empty() && c.parts.iter().all(|p| p.len() > 1), "{}", c.name);
            assert!(c.parts.iter().flatten().all(|p| p[0].abs() <= 180.0 && p[1].abs() <= 90.0), "{}", c.name);
        }
    }

    #[test]
    fn celestrak_errors_back_off() {
        assert_eq!(sat_backoff(&FetchError::Status(403)), SAT_REFRESH);
        assert!(sat_backoff(&FetchError::Status(503)) >= 15 * 60);
        assert!(sat_backoff(&FetchError::Offline) < SAT_REFRESH);
    }
}
