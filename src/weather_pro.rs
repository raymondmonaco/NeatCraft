//! Official Meteorological Agency Engine for Weather Studio:
//! - NOAA / National Weather Service (`api.weather.gov`): Active Warnings, Nearest ASOS, Official Area Forecast Discussion (AFD)
//! - NOAA NCEP openGeo (`opengeo.ncep.noaa.gov`): Direct Live CONUS Base Reflectivity & Echo Tops WMS tiles
//! - NOAA NEXRAD Level-III 11-Frame Animated Loop + GOES-East/West Satellite + MRMS 24h QPE (IEM NOAA feeds)
//! - Environment and Climate Change Canada (`geo.weather.gc.ca/geomet`): Direct 1km Canadian Weather Radar WMS
//! - NASA Earthdata GIBS (`gibs.earthdata.nasa.gov`): Direct Suomi NPP VIIRS True Color global satellite WMTS
//! - NOAA Storm Prediction Center (`spc.noaa.gov`): Live Day 1 & Day 2 Convective Outlook GeoJSON (parsed & mapped!)
//! - NOAA National Hurricane Center (`nhc.noaa.gov`): Active Tropical Systems (`CurrentStorms.json`)
//! - NOAA Aviation Weather Center (`aviationweather.gov`): Global live METAR & TAF airport reports
//! - NOAA Space Weather Prediction Center (`services.swpc.noaa.gov`): Live R/S/G Scales & Planetary Kp Index
//! - 5-Agency Numerical Models (NOAA GFS, NOAA HRRR, ECMWF IFS, DWD ICON, ECCC GEM), Soundings & CAMS/EPA Air Quality

use image::RgbaImage;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .user_agent("NeatCraft-Weather/1.0 (https://neatcraft.app; contact@neatcraft.app)")
        .build()
}

// ------------------------------------------------------------ Data Models

#[derive(Clone, Debug, Default)]
pub struct SourceStatus {
    pub agency: String,
    pub feed: String,
    pub host: String,
    pub online: bool,
    /// Map layers that load when someone opens them, so nothing has checked them yet.
    pub on_demand: bool,
    pub detail: String,
    pub portal_url: String,
}

#[derive(Clone, Debug, Default)]
pub struct AlertItem {
    pub id: String,
    pub event: String,
    pub severity: String,
    pub urgency: String,
    pub certainty: String,
    pub headline: String,
    pub area: String,
    pub description: String,
    pub instruction: String,
    pub expires: String,
    pub sender: String,
}

#[derive(Clone, Debug, Default)]
pub struct AfdProduct {
    pub office: String,
    pub issued_at: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct SpcOutlookArea {
    pub day: u8,
    pub code: String,
    pub label: String,
    pub color: [u8; 3],
    /// Outer polygon rings as `(lat, lon)` coordinate lists for direct radar map overlay.
    pub polygons: Vec<Vec<(f64, f64)>>,
}

#[derive(Clone, Debug, Default)]
pub struct AwcObservation {
    pub icao: String,
    pub name: String,
    pub raw_metar: String,
    pub raw_taf: String,
    pub temp_c: Option<f64>,
    pub dewp_c: Option<f64>,
    pub wind_dir: Option<f64>,
    pub wind_kt: Option<f64>,
    pub gust_kt: Option<f64>,
    pub altim_hpa: Option<f64>,
    pub visib: String,
    pub flight_cat: String,
    pub report_time: String,
}

#[derive(Clone, Debug, Default)]
pub struct SpaceWeather {
    pub updated: String,
    pub r_scale: String,
    pub r_text: String,
    pub s_scale: String,
    pub s_text: String,
    pub g_scale: String,
    pub g_text: String,
    pub kp_latest: f64,
    pub kp_history: Vec<f32>,
    pub aurora_note: String,
}

#[derive(Clone, Debug, Default)]
pub struct AirQuality {
    pub us_aqi: f64,
    pub eu_aqi: f64,
    pub pm25: f64,
    pub pm10: f64,
    pub ozone: f64,
    pub no2: f64,
    pub so2: f64,
    pub co: f64,
    pub dust: f64,
    pub uv_index: f64,
    pub hourly_aqi: Vec<f32>,
}

impl AirQuality {
    pub fn category(&self) -> (&'static str, [u8; 3]) {
        if self.us_aqi <= 50.0 {
            ("Good", [66, 178, 92])
        } else if self.us_aqi <= 100.0 {
            ("Moderate", [228, 176, 40])
        } else if self.us_aqi <= 150.0 {
            ("Unhealthy (Sensitive)", [240, 128, 48])
        } else if self.us_aqi <= 200.0 {
            ("Unhealthy", [224, 68, 72])
        } else if self.us_aqi <= 300.0 {
            ("Very Unhealthy", [164, 72, 200])
        } else {
            ("Hazardous", [140, 28, 52])
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SoundingLevel {
    pub pressure_hpa: u32,
    pub altitude_m: f64,
    pub temp_c: f64,
    pub dew_c: f64,
    pub rh: f64,
    pub wind_kmh: f64,
    pub wind_dir: f64,
}

#[derive(Clone, Debug, Default)]
pub struct SoundingProfile {
    pub levels: Vec<SoundingLevel>,
    pub cape_jkg: f64,
    pub freezing_level_m: f64,
    pub bulk_shear_0_6km_kt: f64,
    pub lapse_rate_mid: f64,
    pub lcl_m: f64,
    pub storm_mode_hint: String,
}

#[derive(Clone, Debug, Default)]
pub struct ModelSeries {
    pub name: String,
    pub agency: String,
    pub temps: Vec<f32>,
    pub precip: Vec<f32>,
    pub wind: Vec<f32>,
    pub color: [u8; 3],
}

#[derive(Clone, Debug, Default)]
pub struct WinterHour {
    pub time: String,
    pub temp_c: f64,
    pub rain_mm: f64,
    pub snowfall_cm: f64,
    pub snow_depth_m: f64,
    pub freezing_m: f64,
    pub ptype: String,
}

#[derive(Clone, Debug, Default)]
pub struct HurricaneItem {
    pub name: String,
    pub classification: String,
    pub wind_kt: String,
    pub pressure_mb: String,
    pub movement: String,
    pub lat: String,
    pub lon: String,
    pub advisory_url: String,
}

#[derive(Clone, Debug, Default)]
pub struct StationObs {
    pub station_id: String,
    pub station_name: String,
    pub raw_metar: String,
    pub temp_c: Option<f64>,
    pub wind_kmh: Option<f64>,
    pub pressure_hpa: Option<f64>,
    pub text_desc: String,
}

#[derive(Clone, Debug, Default)]
pub struct ArchiveDay {
    pub date: String,
    pub max_c: f64,
    pub min_c: f64,
    pub precip_mm: f64,
    pub snowfall_cm: f64,
    pub max_wind_kmh: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ProWeatherData {
    pub loading: bool,
    pub last_lat: f64,
    pub last_lon: f64,
    pub fetched_at: i64,
    pub local_alerts: Vec<AlertItem>,
    pub national_alerts: Vec<AlertItem>,
    pub afd: Option<AfdProduct>,
    pub spc_day1: Vec<SpcOutlookArea>,
    pub spc_day2: Vec<SpcOutlookArea>,
    pub awc: Option<AwcObservation>,
    pub space: Option<SpaceWeather>,
    pub aqi: Option<AirQuality>,
    pub sounding: Option<SoundingProfile>,
    pub models: Vec<ModelSeries>,
    pub winter: Vec<WinterHour>,
    pub hurricanes: Vec<HurricaneItem>,
    pub station: Option<StationObs>,
    pub sources: Vec<SourceStatus>,
    pub archive_days: Vec<ArchiveDay>,
    pub status: String,
}

pub type SharedProWeather = Arc<Mutex<ProWeatherData>>;

// ------------------------------------------------------------ Official Radar & Satellite Layers

/// 11-frame NOAA NEXRAD Level-III loop offsets (50 min ago -> live).
pub const NEXRAD_LOOP_FRAMES: [(&str, &str); 11] = [
    ("-m50m", "-50 min"),
    ("-m45m", "-45 min"),
    ("-m40m", "-40 min"),
    ("-m35m", "-35 min"),
    ("-m30m", "-30 min"),
    ("-m25m", "-25 min"),
    ("-m20m", "-20 min"),
    ("-m15m", "-15 min"),
    ("-m10m", "-10 min"),
    ("-m05m", "-5 min"),
    ("", "Live NOAA"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RadarLayer {
    NoaaNexradLoop,      // Official NOAA NEXRAD N0Q 11-Frame Animated Loop (IEM NOAA Feed)
    NoaaOpenGeoRefl,     // Direct NOAA NCEP openGeo Live Base Reflectivity WMS
    NoaaOpenGeoEchoTops, // Direct NOAA NCEP openGeo Storm Echo Tops WMS
    NoaaGoesEastIr,      // NOAA NESDIS GOES-East Infrared Satellite
    NoaaGoesEastVis,     // NOAA NESDIS GOES-East 1km Visible Satellite
    NoaaGoesWestIr,      // NOAA NESDIS GOES-West Infrared Satellite
    NoaaMrmsPrecip24h,   // NOAA NCEP MRMS 24h Quantitative Precipitation
    EcccCanadaRadar,     // Direct Environment & Climate Change Canada (MSC GeoMet) 1km Radar WMS
    NasaGibsViirs,       // Direct NASA/NOAA Earthdata GIBS VIIRS True Color Global Satellite
}

impl RadarLayer {
    pub const ALL: [RadarLayer; 9] = [
        RadarLayer::NoaaNexradLoop,
        RadarLayer::NoaaOpenGeoRefl,
        RadarLayer::NoaaOpenGeoEchoTops,
        RadarLayer::NoaaGoesEastIr,
        RadarLayer::NoaaGoesEastVis,
        RadarLayer::NoaaGoesWestIr,
        RadarLayer::NoaaMrmsPrecip24h,
        RadarLayer::EcccCanadaRadar,
        RadarLayer::NasaGibsViirs,
    ];
    pub fn label(self) -> &'static str {
        match self {
            RadarLayer::NoaaNexradLoop => "NOAA NEXRAD Loop (50m)",
            RadarLayer::NoaaOpenGeoRefl => "NOAA NCEP Live Radar (openGeo)",
            RadarLayer::NoaaOpenGeoEchoTops => "NOAA NCEP Echo Tops (openGeo)",
            RadarLayer::NoaaGoesEastIr => "NOAA GOES-East IR Satellite",
            RadarLayer::NoaaGoesEastVis => "NOAA GOES-East Visible",
            RadarLayer::NoaaGoesWestIr => "NOAA GOES-West IR Satellite",
            RadarLayer::NoaaMrmsPrecip24h => "NOAA MRMS 24h Rainfall",
            RadarLayer::EcccCanadaRadar => "ECCC Canada 1km Radar",
            RadarLayer::NasaGibsViirs => "NASA / NOAA VIIRS True Color",
        }
    }
    pub fn agency_badge(self) -> &'static str {
        match self {
            RadarLayer::NoaaNexradLoop => "NOAA NEXRAD · IEM",
            RadarLayer::NoaaOpenGeoRefl | RadarLayer::NoaaOpenGeoEchoTops => "opengeo.ncep.noaa.gov",
            RadarLayer::NoaaGoesEastIr | RadarLayer::NoaaGoesEastVis | RadarLayer::NoaaGoesWestIr => "NOAA NESDIS GOES",
            RadarLayer::NoaaMrmsPrecip24h => "NOAA NCEP MRMS",
            RadarLayer::EcccCanadaRadar => "geo.weather.gc.ca",
            RadarLayer::NasaGibsViirs => "gibs.earthdata.nasa.gov",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BasemapStyle {
    Light,
    Dark,
    Satellite,
    Terrain,
    StormMode,
}

impl BasemapStyle {
    pub const ALL: [BasemapStyle; 5] = [
        BasemapStyle::Dark,
        BasemapStyle::Light,
        BasemapStyle::Satellite,
        BasemapStyle::Terrain,
        BasemapStyle::StormMode,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BasemapStyle::Light => "Default Light",
            BasemapStyle::Dark => "Dark Radar",
            BasemapStyle::Satellite => "Satellite",
            BasemapStyle::Terrain => "Terrain (USGS)",
            BasemapStyle::StormMode => "Storm Mode",
        }
    }
}

/// Ground resolution in meters per screen pixel at `(lat, zoom)` for an accurate Interactive scale bar.
pub fn meters_per_pixel(lat: f64, zoom: u8) -> f64 {
    156_543.03392 * lat.clamp(-85.0, 85.0).to_radians().cos() / ((1u64 << zoom) as f64)
}

/// Computes the new map center `(lat, lon)` when zooming from `old_zoom` to `new_zoom` while keeping
/// the geographic point at pixel offset `(dx_px, dy_px)` from the viewport center pinned under the cursor.
pub fn zoom_toward_cursor(
    center_lat: f64,
    center_lon: f64,
    old_zoom: u8,
    new_zoom: u8,
    dx_px: f64,
    dy_px: f64,
) -> (f64, f64) {
    let (cx_old, cy_old) = lat_lon_to_tile(center_lat, center_lon, old_zoom);
    let (p_lat, p_lon) = tile_to_lat_lon(cx_old + dx_px / 256.0, cy_old + dy_px / 256.0, old_zoom);
    let (px_new, py_new) = lat_lon_to_tile(p_lat, p_lon, new_zoom);
    let (nlat, nlon) = tile_to_lat_lon(px_new - dx_px / 256.0, py_new - dy_px / 256.0, new_zoom);
    (nlat.clamp(-78.0, 78.0), nlon.clamp(-179.5, 179.5))
}

/// Converts WGS84 (lat, lon) to fractional Web Mercator tile coordinates `(tx, ty)` at `zoom`.
pub fn lat_lon_to_tile(lat: f64, lon: f64, zoom: u8) -> (f64, f64) {
    let n = (1u64 << zoom) as f64;
    let x = (lon + 180.0) / 360.0 * n;
    let lat_rad = lat.clamp(-85.0511, 85.0511).to_radians();
    let y = (1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

/// Inverse: fractional Web Mercator tile coordinates `(tx, ty)` back to `(lat, lon)`.
pub fn tile_to_lat_lon(tx: f64, ty: f64, zoom: u8) -> (f64, f64) {
    let n = (1u64 << zoom) as f64;
    let lon = tx / n * 360.0 - 180.0;
    let lat_rad = (std::f64::consts::PI * (1.0 - 2.0 * ty / n)).sinh().atan();
    (lat_rad.to_degrees(), lon)
}

/// Computes the exact EPSG:3857 Web Mercator bounding box `(minx, miny, maxx, maxy)` in meters
/// for a slippy-map tile `(z, x, y)`. Used to query official NOAA openGeo and ECCC GeoMet WMS servers.
pub fn tile_to_epsg3857_bbox(z: u8, x: i64, y: i64) -> (f64, f64, f64, f64) {
    const ORIGIN: f64 = 20_037_508.342789244;
    let n = (1i64 << z) as f64;
    let span = (2.0 * ORIGIN) / n;
    let minx = -ORIGIN + (x as f64) * span;
    let maxx = minx + span;
    let maxy = ORIGIN - (y as f64) * span;
    let miny = maxy - span;
    (minx, miny, maxx, maxy)
}

/// Haversine distance in kilometers between two coordinates (for Draw-Your-Own Storm Track ETAs).
pub fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6371.0_f64;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().atan2((1.0 - a).sqrt())
}

#[derive(Clone)]
pub enum TileEntry {
    Loading,
    Ready(Arc<RgbaImage>),
    Failed,
}

pub type TileCache = Arc<Mutex<HashMap<String, TileEntry>>>;

pub fn request_tile(cache: &TileCache, url: String) -> Option<Arc<RgbaImage>> {
    if let Ok(mut g) = cache.lock() {
        if let Some(entry) = g.get(&url) {
            return match entry {
                TileEntry::Ready(img) => Some(img.clone()),
                _ => None,
            };
        }
        if g.len() > 220 {
            g.clear();
        }
        g.insert(url.clone(), TileEntry::Loading);
    }
    let cache_c = cache.clone();
    std::thread::spawn(move || {
        let img = fetch_png_tile(&url);
        if let Ok(mut g) = cache_c.lock() {
            match img {
                Some(im) => {
                    g.insert(url, TileEntry::Ready(Arc::new(im)));
                }
                None => {
                    g.insert(url, TileEntry::Failed);
                }
            }
        }
    });
    None
}

fn fetch_png_tile(url: &str) -> Option<RgbaImage> {
    let resp = agent().get(url).call().ok()?;
    let mut bytes = Vec::with_capacity(24_000);
    use std::io::Read;
    resp.into_reader().take(2 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    let dyn_img = image::load_from_memory(&bytes).ok()?;
    Some(dyn_img.to_rgba8())
}

pub fn basemap_tile_url(style: BasemapStyle, z: u8, x: i64, y: i64) -> String {
    let n = 1i64 << z;
    let wx = x.rem_euclid(n);
    match style {
        BasemapStyle::Light => format!(
            "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Base/MapServer/tile/{z}/{y}/{wx}"
        ),
        BasemapStyle::Satellite => format!(
            "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{wx}"
        ),
        BasemapStyle::Terrain => format!(
            "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{wx}"
        ),
        BasemapStyle::Dark | BasemapStyle::StormMode => format!(
            "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Base/MapServer/tile/{z}/{y}/{wx}"
        ),
    }
}

/// Crisp state/country borders & city labels layer (same canvas reference stack used by NOAA radar.weather.gov).
pub fn basemap_labels_url(style: BasemapStyle, z: u8, x: i64, y: i64) -> Option<String> {
    let n = 1i64 << z;
    let wx = x.rem_euclid(n);
    match style {
        BasemapStyle::Light => Some(format!(
            "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Reference/MapServer/tile/{z}/{y}/{wx}"
        )),
        BasemapStyle::Satellite => Some(format!(
            "https://server.arcgisonline.com/ArcGIS/rest/services/Reference/World_Boundaries_and_Places/MapServer/tile/{z}/{y}/{wx}"
        )),
        BasemapStyle::Terrain => None, // USGS Topo already includes crisp native labels & contour lines
        BasemapStyle::Dark | BasemapStyle::StormMode => Some(format!(
            "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Reference/MapServer/tile/{z}/{y}/{wx}"
        )),
    }
}

pub fn overlay_tile_url(layer: RadarLayer, z: u8, x: i64, y: i64, frame_idx: usize) -> Option<String> {
    let n = 1i64 << z;
    let wx = x.rem_euclid(n);
    match layer {
        RadarLayer::NoaaNexradLoop => {
            let (suffix, _) = NEXRAD_LOOP_FRAMES[frame_idx % NEXRAD_LOOP_FRAMES.len()];
            Some(format!(
                "https://mesonet.agron.iastate.edu/cache/tile.py/1.0.0/nexrad-n0q-900913{suffix}/{z}/{wx}/{y}.png"
            ))
        }
        RadarLayer::NoaaOpenGeoRefl => {
            let (minx, miny, maxx, maxy) = tile_to_epsg3857_bbox(z, wx, y);
            Some(format!(
                "https://opengeo.ncep.noaa.gov/geoserver/conus/conus_bref_qcd/ows?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=conus_bref_qcd&STYLES=&CRS=EPSG:3857&BBOX={minx:.2},{miny:.2},{maxx:.2},{maxy:.2}&WIDTH=256&HEIGHT=256&FORMAT=image/png&TRANSPARENT=true"
            ))
        }
        RadarLayer::NoaaOpenGeoEchoTops => {
            let (minx, miny, maxx, maxy) = tile_to_epsg3857_bbox(z, wx, y);
            Some(format!(
                "https://opengeo.ncep.noaa.gov/geoserver/conus/conus_neet_v18/ows?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=conus_neet_v18&STYLES=&CRS=EPSG:3857&BBOX={minx:.2},{miny:.2},{maxx:.2},{maxy:.2}&WIDTH=256&HEIGHT=256&FORMAT=image/png&TRANSPARENT=true"
            ))
        }
        RadarLayer::NoaaGoesEastIr => Some(format!(
            "https://mesonet.agron.iastate.edu/cache/tile.py/1.0.0/goes-east-ir-4km-900913/{z}/{wx}/{y}.png"
        )),
        RadarLayer::NoaaGoesEastVis => Some(format!(
            "https://mesonet.agron.iastate.edu/cache/tile.py/1.0.0/goes-east-vis-1km-900913/{z}/{wx}/{y}.png"
        )),
        RadarLayer::NoaaGoesWestIr => Some(format!(
            "https://mesonet.agron.iastate.edu/cache/tile.py/1.0.0/goes-west-ir-4km-900913/{z}/{wx}/{y}.png"
        )),
        RadarLayer::NoaaMrmsPrecip24h => Some(format!(
            "https://mesonet.agron.iastate.edu/cache/tile.py/1.0.0/q2-p24h-900913/{z}/{wx}/{y}.png"
        )),
        RadarLayer::EcccCanadaRadar => {
            let (minx, miny, maxx, maxy) = tile_to_epsg3857_bbox(z, wx, y);
            Some(format!(
                "https://geo.weather.gc.ca/geomet?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=RADAR_1KM_RRAI&STYLES=&CRS=EPSG:3857&BBOX={minx:.2},{miny:.2},{maxx:.2},{maxy:.2}&WIDTH=256&HEIGHT=256&FORMAT=image/png&TRANSPARENT=true"
            ))
        }
        RadarLayer::NasaGibsViirs => {
            if z > 9 {
                return None;
            }
            // Note: NASA GIBS WMTS uses {z}/{y}/{x} ordering!
            Some(format!(
                "https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/VIIRS_SNPP_CorrectedReflectance_TrueColor/default/GoogleMapsCompatible_Level9/{z}/{y}/{wx}.jpg"
            ))
        }
    }
}

// ------------------------------------------------------------ Official Agency Fetchers

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

pub fn parse_nws_alerts(v: &Value) -> Vec<AlertItem> {
    let mut out = Vec::new();
    for feat in v["features"].as_array().cloned().unwrap_or_default().into_iter().take(40) {
        let p = &feat["properties"];
        let event = p["event"].as_str().unwrap_or("").to_string();
        if event.is_empty() {
            continue;
        }
        out.push(AlertItem {
            id: p["id"].as_str().unwrap_or("").to_string(),
            event,
            severity: p["severity"].as_str().unwrap_or("Unknown").to_string(),
            urgency: p["urgency"].as_str().unwrap_or("").to_string(),
            certainty: p["certainty"].as_str().unwrap_or("").to_string(),
            headline: p["headline"].as_str().unwrap_or("").to_string(),
            area: p["areaDesc"].as_str().unwrap_or("").to_string(),
            description: p["description"].as_str().unwrap_or("").to_string(),
            instruction: p["instruction"].as_str().unwrap_or("").to_string(),
            expires: p["expires"].as_str().unwrap_or("").to_string(),
            sender: p["senderName"].as_str().unwrap_or("NWS").to_string(),
        });
    }
    out
}

fn fetch_nws_alerts(lat: f64, lon: f64) -> (Vec<AlertItem>, Vec<AlertItem>, bool) {
    let mut ok = false;
    let local = agent()
        .get(&format!("https://api.weather.gov/alerts/active?point={lat:.4},{lon:.4}"))
        .set("Accept", "application/geo+json")
        .call()
        .ok()
        .and_then(|r| {
            ok = true;
            r.into_json::<Value>().ok()
        })
        .map(|v| parse_nws_alerts(&v))
        .unwrap_or_default();

    let national = agent()
        .get("https://api.weather.gov/alerts/active?severity=Extreme,Severe&limit=25")
        .set("Accept", "application/geo+json")
        .call()
        .ok()
        .and_then(|r| {
            ok = true;
            r.into_json::<Value>().ok()
        })
        .map(|v| parse_nws_alerts(&v))
        .unwrap_or_default();

    (local, national, ok)
}

/// Fetches nearest official NOAA/NWS ASOS station AND the latest meteorologist-written Area Forecast Discussion (AFD).
fn fetch_nws_station_and_afd(lat: f64, lon: f64) -> (Option<StationObs>, Option<AfdProduct>) {
    let ag = agent();
    let Ok(r) = ag
        .get(&format!("https://api.weather.gov/points/{lat:.4},{lon:.4}"))
        .set("Accept", "application/geo+json")
        .call()
    else {
        return (None, None);
    };
    let Ok(pts) = r.into_json::<Value>() else {
        return (None, None);
    };
    let cwa = pts["properties"]["cwa"].as_str().unwrap_or("").to_string();

    // 1. Official ASOS observation
    let station = pts["properties"]["observationStations"].as_str().and_then(|stations_url| {
        let st_list: Value = ag.get(stations_url).set("Accept", "application/geo+json").call().ok()?.into_json().ok()?;
        let first = st_list["features"].as_array()?.first()?;
        let st_id = first["properties"]["stationIdentifier"].as_str().unwrap_or("").to_string();
        let st_name = first["properties"]["name"].as_str().unwrap_or(&st_id).to_string();
        let obs: Value = ag
            .get(&format!("https://api.weather.gov/stations/{st_id}/observations/latest"))
            .set("Accept", "application/geo+json")
            .call()
            .ok()?
            .into_json()
            .ok()?;
        let op = &obs["properties"];
        Some(StationObs {
            station_id: st_id,
            station_name: st_name,
            raw_metar: op["rawMessage"].as_str().unwrap_or("").to_string(),
            temp_c: op["temperature"]["value"].as_f64(),
            wind_kmh: op["windSpeed"]["value"].as_f64(),
            pressure_hpa: op["barometricPressure"]["value"].as_f64().map(|pa| pa / 100.0),
            text_desc: op["textDescription"].as_str().unwrap_or("").to_string(),
        })
    });

    // 2. Official Meteorologist Area Forecast Discussion (AFD)
    let afd = if !cwa.is_empty() {
        ag.get(&format!("https://api.weather.gov/products/types/AFD/locations/{cwa}"))
            .set("Accept", "application/ld+json")
            .call()
            .ok()
            .and_then(|r| r.into_json::<Value>().ok())
            .and_then(|v| {
                let latest_url = v["@graph"].as_array()?.first()?["@id"].as_str()?;
                let prod: Value = ag.get(latest_url).set("Accept", "application/ld+json").call().ok()?.into_json().ok()?;
                let text = prod["productText"].as_str().unwrap_or("").trim().to_string();
                if text.is_empty() {
                    return None;
                }
                Some(AfdProduct {
                    office: format!("NWS {cwa}"),
                    issued_at: prod["issuanceTime"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " "),
                    text,
                })
            })
    } else {
        None
    };

    (station, afd)
}

pub fn parse_hex_rgb(hex: &str, code: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    if h.len() == 6 && h.is_ascii() {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    match code {
        "HIGH" => [255, 0, 255],
        "MDT" => [230, 50, 50],
        "ENH" => [235, 145, 45],
        "SLGT" => [240, 210, 45],
        "MRGL" => [80, 185, 85],
        _ => [130, 195, 130],
    }
}

pub fn parse_spc_geojson(day: u8, v: &Value) -> Vec<SpcOutlookArea> {
    let mut out = Vec::new();
    for feat in v["features"].as_array().cloned().unwrap_or_default() {
        let props = &feat["properties"];
        let code = props["LABEL"].as_str().unwrap_or("").to_string();
        let label = props["LABEL2"].as_str().unwrap_or(&code).to_string();
        if label.is_empty() {
            continue;
        }
        let fill = props["fill"].as_str().unwrap_or("");
        let color = parse_hex_rgb(fill, &code);

        let mut polygons = Vec::new();
        let geom = &feat["geometry"];
        let gtype = geom["type"].as_str().unwrap_or("");
        let coords = &geom["coordinates"];
        if gtype == "Polygon" {
            if let Some(ring) = coords.get(0).and_then(|r| r.as_array()) {
                let pts: Vec<(f64, f64)> = ring
                    .iter()
                    .filter_map(|p| Some((p.get(1)?.as_f64()?, p.get(0)?.as_f64()?)))
                    .collect();
                if pts.len() >= 3 {
                    polygons.push(pts);
                }
            }
        } else if gtype == "MultiPolygon" {
            for poly in coords.as_array().cloned().unwrap_or_default() {
                if let Some(ring) = poly.get(0).and_then(|r| r.as_array()) {
                    let pts: Vec<(f64, f64)> = ring
                        .iter()
                        .filter_map(|p| Some((p.get(1)?.as_f64()?, p.get(0)?.as_f64()?)))
                        .collect();
                    if pts.len() >= 3 {
                        polygons.push(pts);
                    }
                }
            }
        }
        out.push(SpcOutlookArea { day, code, label, color, polygons });
    }
    out
}

/// Fetches live official NOAA Storm Prediction Center Day 1 & Day 2 Convective Outlooks.
fn fetch_spc_outlooks() -> (Vec<SpcOutlookArea>, Vec<SpcOutlookArea>, bool) {
    let ag = agent();
    let mut ok = false;
    let d1 = ag
        .get("https://www.spc.noaa.gov/products/outlook/day1otlk_cat.nolyr.geojson")
        .call()
        .ok()
        .and_then(|r| {
            ok = true;
            r.into_json::<Value>().ok()
        })
        .map(|v| parse_spc_geojson(1, &v))
        .unwrap_or_default();
    let d2 = ag
        .get("https://www.spc.noaa.gov/products/outlook/day2otlk_cat.nolyr.geojson")
        .call()
        .ok()
        .and_then(|r| {
            ok = true;
            r.into_json::<Value>().ok()
        })
        .map(|v| parse_spc_geojson(2, &v))
        .unwrap_or_default();
    (d1, d2, ok)
}

/// Fetches live official NOAA Aviation Weather Center Global METAR & Airport TAF (works worldwide!).
fn fetch_awc_metar_taf(lat: f64, lon: f64) -> Option<AwcObservation> {
    let ag = agent();
    // Try 1.2° bounding box first, widen to 3.0° if sparse
    let mut arr_obs: Vec<Value> = Vec::new();
    for delta in [1.2_f64, 3.0_f64] {
        let url = format!(
            "https://aviationweather.gov/api/data/metar?bbox={:.3},{:.3},{:.3},{:.3}&format=json",
            (lat - delta).max(-89.0),
            (lon - delta).max(-180.0),
            (lat + delta).min(89.0),
            (lon + delta).min(180.0),
        );
        if let Ok(r) = ag.get(&url).call() {
            if let Ok(v) = r.into_json::<Value>() {
                if let Some(a) = v.as_array() {
                    if !a.is_empty() {
                        arr_obs = a.clone();
                        break;
                    }
                }
            }
        }
    }
    if arr_obs.is_empty() {
        return None;
    }
    // Pick nearest station by Haversine distance
    let best = arr_obs
        .into_iter()
        .min_by(|a, b| {
            let da = haversine_km(lat, lon, f(&a["lat"]), f(&a["lon"]));
            let db = haversine_km(lat, lon, f(&b["lat"]), f(&b["lon"]));
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })?;

    let icao = best["icaoId"].as_str().unwrap_or("").to_string();
    let name = best["name"].as_str().unwrap_or(&icao).to_string();
    let raw_metar = best["rawOb"].as_str().unwrap_or("").to_string();
    let visib = best["visib"]
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| best["visib"].as_f64().map(|n| format!("{n:.1} SM")))
        .unwrap_or_default();
    let flight_cat = best["fltCat"].as_str().unwrap_or("VFR").to_string();

    // Fetch official Terminal Aerodrome Forecast (TAF) for that airport if available
    let raw_taf = if !icao.is_empty() {
        ag.get(&format!("https://aviationweather.gov/api/data/taf?ids={icao}&format=json"))
            .call()
            .ok()
            .and_then(|r| r.into_json::<Value>().ok())
            .and_then(|v| v.as_array()?.first()?["rawTAF"].as_str().map(|s| s.to_string()))
            .unwrap_or_default()
    } else {
        String::new()
    };

    Some(AwcObservation {
        icao,
        name,
        raw_metar,
        raw_taf,
        temp_c: best["temp"].as_f64(),
        dewp_c: best["dewp"].as_f64(),
        wind_dir: best["wdir"].as_f64(),
        wind_kt: best["wspd"].as_f64(),
        gust_kt: best["wgst"].as_f64(),
        altim_hpa: best["altim"].as_f64(),
        visib,
        flight_cat,
        report_time: best["reportTime"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " "),
    })
}

/// Fetches live official NOAA Space Weather Prediction Center (SWPC) Scales & Planetary Kp Index.
fn fetch_noaa_space_weather() -> Option<SpaceWeather> {
    let ag = agent();
    let scales: Value = ag
        .get("https://services.swpc.noaa.gov/products/noaa-scales.json")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let now = &scales["0"];
    let r_scale = now["R"]["Scale"].as_str().unwrap_or("0").to_string();
    let r_text = now["R"]["Text"].as_str().unwrap_or("none").to_string();
    let s_scale = now["S"]["Scale"].as_str().unwrap_or("0").to_string();
    let s_text = now["S"]["Text"].as_str().unwrap_or("none").to_string();
    let g_scale = now["G"]["Scale"].as_str().unwrap_or("0").to_string();
    let g_text = now["G"]["Text"].as_str().unwrap_or("none").to_string();
    let updated = format!(
        "{} {}",
        now["DateStamp"].as_str().unwrap_or(""),
        now["TimeStamp"].as_str().unwrap_or("")
    )
    .trim()
    .to_string();

    let mut kp_history: Vec<f32> = Vec::new();
    let mut kp_latest = 0.0_f64;
    if let Ok(r) = ag.get("https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json").call() {
        if let Ok(v) = r.into_json::<Value>() {
            if let Some(arr) = v.as_array() {
                for row in arr.iter().rev().take(24).rev() {
                    if let Some(k) = row["Kp"].as_f64() {
                        kp_history.push(k as f32);
                        kp_latest = k;
                    }
                }
            }
        }
    }

    let aurora_note = if kp_latest >= 7.0 {
        "Strong Geomagnetic Storm (G3+) — Aurora visible to mid-latitudes!".into()
    } else if kp_latest >= 5.0 {
        "Geomagnetic Storm (G1–G2) — Aurora active across northern US, Canada & Northern Europe.".into()
    } else if kp_latest >= 3.5 {
        "Unsettled Magnetosphere — High-latitude aurora possible (Alaska, Canada, Scandinavia).".into()
    } else {
        "Quiet Geomagnetic Field — Normal radio & GPS conditions.".into()
    };

    Some(SpaceWeather {
        updated,
        r_scale,
        r_text,
        s_scale,
        s_text,
        g_scale,
        g_text,
        kp_latest,
        kp_history,
        aurora_note,
    })
}

fn fetch_air_quality(lat: f64, lon: f64) -> Option<AirQuality> {
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}\
&current=us_aqi,european_aqi,pm2_5,pm10,ozone,nitrogen_dioxide,sulphur_dioxide,carbon_monoxide,dust,uv_index\
&hourly=us_aqi&forecast_days=2"
    );
    let v: Value = agent().get(&url).call().ok()?.into_json().ok()?;
    let c = &v["current"];
    let hourly_aqi: Vec<f32> = v["hourly"]["us_aqi"]
        .as_array()
        .map(|a| a.iter().take(24).map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
        .unwrap_or_default();
    Some(AirQuality {
        us_aqi: f(&c["us_aqi"]),
        eu_aqi: f(&c["european_aqi"]),
        pm25: f(&c["pm2_5"]),
        pm10: f(&c["pm10"]),
        ozone: f(&c["ozone"]),
        no2: f(&c["nitrogen_dioxide"]),
        so2: f(&c["sulphur_dioxide"]),
        co: f(&c["carbon_monoxide"]),
        dust: f(&c["dust"]),
        uv_index: f(&c["uv_index"]),
        hourly_aqi,
    })
}

/// Fetches a real 10-level vertical atmospheric sounding (1000 hPa → 200 hPa) from NOAA GFS + winter precip breakdown.
fn fetch_sounding_and_winter(lat: f64, lon: f64) -> (Option<SoundingProfile>, Vec<WinterHour>) {
    let levels_hpa: [u32; 10] = [1000, 925, 850, 700, 600, 500, 400, 300, 250, 200];
    let mut fields = vec![
        "cape".to_string(),
        "freezing_level_height".into(),
        "temperature_2m".into(),
        "rain".into(),
        "snowfall".into(),
        "snow_depth".into(),
    ];
    for p in levels_hpa {
        fields.push(format!("temperature_{p}hPa"));
        fields.push(format!("relative_humidity_{p}hPa"));
        fields.push(format!("wind_speed_{p}hPa"));
        fields.push(format!("wind_direction_{p}hPa"));
        fields.push(format!("geopotential_height_{p}hPa"));
    }
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&hourly={}&models=gfs_seamless&forecast_days=2&timezone=auto",
        fields.join(",")
    );
    let Ok(r) = agent().get(&url).call() else { return (None, vec![]) };
    let Ok(v) = r.into_json::<Value>() else { return (None, vec![]) };
    let h = &v["hourly"];
    let times = h["time"].as_array().cloned().unwrap_or_default();
    let now_idx = 0usize;

    let mut s_levels = Vec::new();
    for p in levels_hpa {
        let tc = h[format!("temperature_{p}hPa")].get(now_idx).map(f).unwrap_or(0.0);
        let rh = h[format!("relative_humidity_{p}hPa")].get(now_idx).map(f).unwrap_or(50.0).clamp(1.0, 100.0);
        let ws = h[format!("wind_speed_{p}hPa")].get(now_idx).map(f).unwrap_or(0.0);
        let wd = h[format!("wind_direction_{p}hPa")].get(now_idx).map(f).unwrap_or(0.0);
        let alt = h[format!("geopotential_height_{p}hPa")].get(now_idx).map(f).unwrap_or(0.0);
        let dew = tc - (100.0 - rh) / 5.0;
        s_levels.push(SoundingLevel {
            pressure_hpa: p,
            altitude_m: alt,
            temp_c: tc,
            dew_c: dew,
            rh,
            wind_kmh: ws,
            wind_dir: wd,
        });
    }

    let cape = h["cape"].get(now_idx).map(f).unwrap_or(0.0);
    let frz = h["freezing_level_height"].get(now_idx).map(f).unwrap_or(0.0);
    let (shear_kt, lapse, lcl) = compute_sounding_indices(&s_levels);
    let storm_mode_hint = if cape >= 1500.0 && shear_kt >= 35.0 {
        "Supercell / Organized Severe Risk".into()
    } else if cape >= 800.0 && shear_kt >= 25.0 {
        "Multicell / Squall Line Capable".into()
    } else if cape >= 300.0 {
        "Isolated Pulse Convective".into()
    } else {
        "Stable / Non-Convective Profile".into()
    };

    let sounding = if !s_levels.is_empty() {
        Some(SoundingProfile {
            levels: s_levels,
            cape_jkg: cape,
            freezing_level_m: frz,
            bulk_shear_0_6km_kt: shear_kt,
            lapse_rate_mid: lapse,
            lcl_m: lcl,
            storm_mode_hint,
        })
    } else {
        None
    };

    let mut winter = Vec::new();
    for (i, tv) in times.iter().take(24).enumerate() {
        let tc = h["temperature_2m"].get(i).map(f).unwrap_or(0.0);
        let rn = h["rain"].get(i).map(f).unwrap_or(0.0);
        let sn = h["snowfall"].get(i).map(f).unwrap_or(0.0);
        let sd = h["snow_depth"].get(i).map(f).unwrap_or(0.0);
        let fz = h["freezing_level_height"].get(i).map(f).unwrap_or(0.0);
        let ptype = if sn > 0.05 && rn > 0.05 {
            "Wintry Mix / Sleet"
        } else if sn > 0.05 {
            "Snow"
        } else if rn > 0.05 && tc <= 0.5 {
            "Freezing Rain"
        } else if rn > 0.05 {
            "Rain"
        } else {
            "Dry"
        };
        winter.push(WinterHour {
            time: tv.as_str().unwrap_or("").to_string(),
            temp_c: tc,
            rain_mm: rn,
            snowfall_cm: sn,
            snow_depth_m: sd,
            freezing_m: fz,
            ptype: ptype.into(),
        });
    }
    (sounding, winter)
}

pub fn compute_sounding_indices(levels: &[SoundingLevel]) -> (f64, f64, f64) {
    let sfc = levels.first();
    let mid500 = levels.iter().find(|l| l.pressure_hpa == 500);
    let l700 = levels.iter().find(|l| l.pressure_hpa == 700);
    let shear_kt = if let (Some(a), Some(b)) = (sfc, mid500) {
        let ax = a.wind_kmh * a.wind_dir.to_radians().sin();
        let ay = a.wind_kmh * a.wind_dir.to_radians().cos();
        let bx = b.wind_kmh * b.wind_dir.to_radians().sin();
        let by = b.wind_kmh * b.wind_dir.to_radians().cos();
        ((bx - ax).hypot(by - ay)) * 0.539957
    } else {
        0.0
    };
    let lapse = if let (Some(a), Some(b)) = (l700, mid500) {
        let dz_km = ((b.altitude_m - a.altitude_m) / 1000.0).max(0.5);
        (a.temp_c - b.temp_c) / dz_km
    } else {
        6.5
    };
    let lcl = sfc.map(|a| (125.0 * (a.temp_c - a.dew_c)).max(100.0)).unwrap_or(1000.0);
    (shear_kt, lapse, lcl)
}

/// Official 5-Agency Numerical Model Suite: NOAA GFS, NOAA HRRR, ECMWF IFS, DWD ICON, ECCC GEM.
fn fetch_multi_models(lat: f64, lon: f64) -> Vec<ModelSeries> {
    let specs: [(&str, &str, &str, [u8; 3]); 5] = [
        ("NOAA GFS", "NOAA NCEP (US)", "gfs_seamless", [55, 142, 240]),
        ("NOAA HRRR", "NOAA NCEP 3km (US)", "gfs_hrrr", [245, 166, 35]),
        ("ECMWF IFS", "ECMWF (Europe)", "ecmwf_ifs025", [18, 194, 185]),
        ("DWD ICON", "Deutscher Wetterdienst", "icon_seamless", [236, 91, 98]),
        ("ECCC GEM", "Environment Canada", "gem_seamless", [162, 108, 240]),
    ];
    let mut out = Vec::new();
    for (label, agency, slug, color) in specs {
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&hourly=temperature_2m,precipitation,wind_speed_10m&models={slug}&forecast_days=2"
        );
        if let Ok(r) = agent().get(&url).call() {
            if let Ok(v) = r.into_json::<Value>() {
                let h = &v["hourly"];
                let temps: Vec<f32> = h["temperature_2m"]
                    .as_array()
                    .map(|a| a.iter().take(36).filter_map(|x| x.as_f64()).map(|x| x as f32).collect())
                    .unwrap_or_default();
                let precip: Vec<f32> = h["precipitation"]
                    .as_array()
                    .map(|a| a.iter().take(36).map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                    .unwrap_or_default();
                let wind: Vec<f32> = h["wind_speed_10m"]
                    .as_array()
                    .map(|a| a.iter().take(36).map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                    .unwrap_or_default();
                if !temps.is_empty() {
                    out.push(ModelSeries {
                        name: label.into(),
                        agency: agency.into(),
                        temps,
                        precip,
                        wind,
                        color,
                    });
                }
            }
        }
    }
    out
}

fn fetch_nhc_hurricanes() -> (Vec<HurricaneItem>, bool) {
    let Ok(r) = agent().get("https://www.nhc.noaa.gov/CurrentStorms.json").call() else {
        return (vec![], false);
    };
    let Ok(v) = r.into_json::<Value>() else { return (vec![], false) };
    let mut out = Vec::new();
    for s in v["activeStorms"].as_array().cloned().unwrap_or_default() {
        out.push(HurricaneItem {
            name: s["name"].as_str().unwrap_or("Invest").to_string(),
            classification: s["classification"].as_str().unwrap_or("Tropical System").to_string(),
            wind_kt: format!("{} kt", s["intensity"].as_str().unwrap_or("—")),
            pressure_mb: format!("{} mb", s["pressure"].as_str().unwrap_or("—")),
            movement: format!(
                "{} @ {} kt",
                s["movementDir"].as_i64().map(|d| format!("{d}°")).unwrap_or_default(),
                s["movementSpeed"].as_i64().unwrap_or(0)
            ),
            lat: s["latitude"].as_str().unwrap_or("").to_string(),
            lon: s["longitude"].as_str().unwrap_or("").to_string(),
            advisory_url: s["publicAdvisory"]["url"].as_str().unwrap_or("https://www.nhc.noaa.gov/").to_string(),
        });
    }
    (out, true)
}

pub fn spawn_archive_fetch(shared: SharedProWeather, lat: f64, lon: f64, start_date: String, end_date: String) {
    std::thread::spawn(move || {
        let url = format!(
            "https://archive-api.open-meteo.com/v1/archive?latitude={lat:.4}&longitude={lon:.4}&start_date={start_date}&end_date={end_date}&daily=temperature_2m_max,temperature_2m_min,precipitation_sum,snowfall_sum,wind_speed_10m_max&timezone=auto"
        );
        let mut days = Vec::new();
        if let Ok(r) = agent().get(&url).call() {
            if let Ok(v) = r.into_json::<Value>() {
                let d = &v["daily"];
                if let Some(times) = d["time"].as_array() {
                    for (i, t) in times.iter().enumerate() {
                        days.push(ArchiveDay {
                            date: t.as_str().unwrap_or("").to_string(),
                            max_c: d["temperature_2m_max"].get(i).map(f).unwrap_or(0.0),
                            min_c: d["temperature_2m_min"].get(i).map(f).unwrap_or(0.0),
                            precip_mm: d["precipitation_sum"].get(i).map(f).unwrap_or(0.0),
                            snowfall_cm: d["snowfall_sum"].get(i).map(f).unwrap_or(0.0),
                            max_wind_kmh: d["wind_speed_10m_max"].get(i).map(f).unwrap_or(0.0),
                        });
                    }
                }
            }
        }
        if let Ok(mut g) = shared.lock() {
            g.archive_days = days;
            g.status = "ERA5 / NOAA reanalysis archive loaded.".into();
        }
    });
}

/// Refreshes all official agency weather feeds in parallel for minimal latency.
pub fn spawn_pro_refresh(shared: SharedProWeather, lat: f64, lon: f64) {
    if let Ok(mut g) = shared.lock() {
        if g.loading {
            return;
        }
        g.loading = true;
        g.status = "Connecting to official NOAA, SPC, NHC, AWC, SWPC & agency feeds…".into();
    }
    std::thread::spawn(move || {
        let t_alerts = std::thread::spawn(move || fetch_nws_alerts(lat, lon));
        let t_nws = std::thread::spawn(move || fetch_nws_station_and_afd(lat, lon));
        let t_spc = std::thread::spawn(fetch_spc_outlooks);
        let t_awc = std::thread::spawn(move || fetch_awc_metar_taf(lat, lon));
        let t_swpc = std::thread::spawn(fetch_noaa_space_weather);
        let t_nhc = std::thread::spawn(fetch_nhc_hurricanes);
        let t_aqi = std::thread::spawn(move || fetch_air_quality(lat, lon));
        let t_snd = std::thread::spawn(move || fetch_sounding_and_winter(lat, lon));
        let t_mod = std::thread::spawn(move || fetch_multi_models(lat, lon));

        let (local_alerts, national_alerts, nws_alerts_ok) = t_alerts.join().unwrap_or_default();
        let (station, afd) = t_nws.join().unwrap_or_default();
        let (spc_day1, spc_day2, spc_ok) = t_spc.join().unwrap_or_default();
        let awc = t_awc.join().unwrap_or(None);
        let space = t_swpc.join().unwrap_or(None);
        let (hurricanes, nhc_ok) = t_nhc.join().unwrap_or_default();
        let aqi = t_aqi.join().unwrap_or(None);
        let (sounding, winter) = t_snd.join().unwrap_or_default();
        let models = t_mod.join().unwrap_or_default();

        let sources = vec![
            SourceStatus {
                agency: "NOAA / National Weather Service".into(),
                feed: "Forecasts, Warnings, ASOS & Area Forecast Discussions".into(),
                host: "api.weather.gov".into(),
                online: nws_alerts_ok,
                on_demand: false,
                detail: if let Some(ref a) = afd {
                    format!("Active ({}, {} local / {} severe alerts)", a.office, local_alerts.len(), national_alerts.len())
                } else {
                    format!("{} local · {} national alerts", local_alerts.len(), national_alerts.len())
                },
                portal_url: "https://www.weather.gov/".into(),
            },
            SourceStatus {
                agency: "NOAA NCEP openGeo".into(),
                feed: "Direct CONUS Base Reflectivity & Storm Echo Tops WMS".into(),
                host: "opengeo.ncep.noaa.gov".into(),
                online: false,
                on_demand: true,
                detail: "Direct live radar tiles available in Radar & Satellite".into(),
                portal_url: "https://opengeo.ncep.noaa.gov/".into(),
            },
            SourceStatus {
                agency: "NOAA NEXRAD & NESDIS GOES (IEM)".into(),
                feed: "50-Min 11-Frame NEXRAD Loop, GOES-East/West & MRMS 24h".into(),
                host: "mesonet.agron.iastate.edu".into(),
                online: false,
                on_demand: true,
                detail: "11-frame official Level-III NEXRAD mosaic & GOES tiles".into(),
                portal_url: "https://www.ncei.noaa.gov/products/radar/next-generation-weather-radar".into(),
            },
            SourceStatus {
                agency: "NOAA Storm Prediction Center (SPC)".into(),
                feed: "Day 1 & Day 2 Convective Outlooks (GeoJSON + Map Overlay)".into(),
                host: "www.spc.noaa.gov".into(),
                online: spc_ok,
                on_demand: false,
                detail: format!("{} Day 1 · {} Day 2 outlook areas", spc_day1.len(), spc_day2.len()),
                portal_url: "https://www.spc.noaa.gov/".into(),
            },
            SourceStatus {
                agency: "NOAA National Hurricane Center (NHC)".into(),
                feed: "Active Atlantic & Pacific Tropical Cyclones".into(),
                host: "www.nhc.noaa.gov".into(),
                online: nhc_ok,
                on_demand: false,
                detail: if hurricanes.is_empty() {
                    "No active tropical cyclones".into()
                } else {
                    format!("{} active system(s)", hurricanes.len())
                },
                portal_url: "https://www.nhc.noaa.gov/".into(),
            },
            SourceStatus {
                agency: "NOAA Aviation Weather Center (AWC)".into(),
                feed: "Worldwide Airport METAR & Official TAF Bulletins".into(),
                host: "aviationweather.gov".into(),
                online: awc.is_some(),
                on_demand: false,
                detail: awc
                    .as_ref()
                    .map(|a| format!("Nearest: {} ({})", a.icao, a.flight_cat))
                    .unwrap_or_else(|| "Standby for nearby ICAO station".into()),
                portal_url: "https://aviationweather.gov/".into(),
            },
            SourceStatus {
                agency: "NOAA Space Weather Prediction Center".into(),
                feed: "R/S/G Solar & Geomagnetic Scales + Planetary Kp Index".into(),
                host: "services.swpc.noaa.gov".into(),
                online: space.is_some(),
                on_demand: false,
                detail: space
                    .as_ref()
                    .map(|s| format!("Kp {:.2} · R{} S{} G{}", s.kp_latest, s.r_scale, s.s_scale, s.g_scale))
                    .unwrap_or_else(|| "Unavailable".into()),
                portal_url: "https://www.swpc.noaa.gov/".into(),
            },
            SourceStatus {
                agency: "MET Norway (Norwegian Met Institute)".into(),
                feed: "Official Global Forecasts (International Primary Source)".into(),
                host: "api.met.no".into(),
                online: false,
                on_demand: true,
                detail: "Automatic official global forecast outside US borders".into(),
                portal_url: "https://www.met.no/en".into(),
            },
            SourceStatus {
                agency: "Environment & Climate Change Canada".into(),
                feed: "Direct 1km Canadian Weather Radar WMS (MSC GeoMet)".into(),
                host: "geo.weather.gc.ca".into(),
                online: false,
                on_demand: true,
                detail: "Direct live Canadian radar layer in Radar & Satellite".into(),
                portal_url: "https://weather.gc.ca/".into(),
            },
            SourceStatus {
                agency: "NASA Earthdata GIBS".into(),
                feed: "Suomi NPP VIIRS True Color Global Satellite WMTS".into(),
                host: "gibs.earthdata.nasa.gov".into(),
                online: false,
                on_demand: true,
                detail: "Global true-color satellite layer in Radar & Satellite".into(),
                portal_url: "https://worldview.earthdata.nasa.gov/".into(),
            },
            SourceStatus {
                agency: "NOAA GFS/HRRR · ECMWF · DWD · ECCC · CAMS".into(),
                feed: "5-Agency Numerical Models, Vertical Soundings & Air Quality".into(),
                host: "open-meteo.com (Official NWP Open Data)".into(),
                online: !models.is_empty() || sounding.is_some(),
                on_demand: false,
                detail: format!("{} national models active · {} AQI", models.len(), if aqi.is_some() { "CAMS/EPA" } else { "Pending" }),
                portal_url: "https://www.ecmwf.int/".into(),
            },
        ];

        if let Ok(mut g) = shared.lock() {
            g.last_lat = lat;
            g.last_lon = lon;
            g.fetched_at = crate::fsutil::now_secs();
            g.local_alerts = local_alerts;
            g.national_alerts = national_alerts;
            g.afd = afd;
            g.spc_day1 = spc_day1;
            g.spc_day2 = spc_day2;
            g.awc = awc;
            g.space = space;
            g.aqi = aqi;
            g.sounding = sounding;
            g.models = models;
            g.winter = winter;
            g.hurricanes = hurricanes;
            g.station = station;
            g.sources = sources;
            g.loading = false;
            g.status = "All official meteorological agency feeds up to date.".into();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_tile_roundtrip_and_wms_bbox() {
        let (tx, ty) = lat_lon_to_tile(35.2226, -97.4395, 7);
        let (lat, lon) = tile_to_lat_lon(tx, ty, 7);
        assert!((lat - 35.2226).abs() < 0.001);
        assert!((lon - -97.4395).abs() < 0.001);
        let dist = haversine_km(35.2226, -97.4395, 35.4676, -97.5164);
        assert!(dist > 24.0 && dist < 32.0);
        // Zoom 0 single tile spans full Web Mercator world (-20037508..+20037508)
        let (minx, miny, maxx, maxy) = tile_to_epsg3857_bbox(0, 0, 0);
        assert!((minx + 20_037_508.34).abs() < 1.0);
        assert!((maxx - 20_037_508.34).abs() < 1.0);
        assert!((miny + 20_037_508.34).abs() < 1.0);
        assert!((maxy - 20_037_508.34).abs() < 1.0);
    }

    #[test]
    fn sounding_indices_compute_shear_and_lapse() {
        let levels = vec![
            SoundingLevel { pressure_hpa: 1000, altitude_m: 100.0, temp_c: 26.0, dew_c: 18.0, rh: 62.0, wind_kmh: 20.0, wind_dir: 170.0 },
            SoundingLevel { pressure_hpa: 700, altitude_m: 3100.0, temp_c: 8.0, dew_c: 0.0, rh: 50.0, wind_kmh: 55.0, wind_dir: 230.0 },
            SoundingLevel { pressure_hpa: 500, altitude_m: 5700.0, temp_c: -12.0, dew_c: -22.0, rh: 40.0, wind_kmh: 95.0, wind_dir: 260.0 },
        ];
        let (shear, lapse, lcl) = compute_sounding_indices(&levels);
        assert!(shear > 35.0, "expected strong 0-6km shear, got {shear}");
        assert!(lapse > 7.0, "expected steep lapse rate, got {lapse}");
        assert!((lcl - 1000.0).abs() < 5.0);
    }

    #[test]
    fn official_radar_urls_point_to_agency_hosts() {
        let u1 = overlay_tile_url(RadarLayer::NoaaOpenGeoRefl, 5, 7, 12, 0).unwrap();
        assert!(u1.starts_with("https://opengeo.ncep.noaa.gov/"));
        let u2 = overlay_tile_url(RadarLayer::EcccCanadaRadar, 5, 8, 10, 0).unwrap();
        assert!(u2.starts_with("https://geo.weather.gc.ca/"));
        let u3 = overlay_tile_url(RadarLayer::NasaGibsViirs, 4, 4, 6, 0).unwrap();
        assert!(u3.starts_with("https://gibs.earthdata.nasa.gov/"));
        let u4 = overlay_tile_url(RadarLayer::NoaaNexradLoop, 5, 7, 12, 0).unwrap();
        assert!(u4.contains("nexrad-n0q-900913-m50m"));
    }

    #[test]
    fn zoom_toward_cursor_preserves_anchor_and_scale() {
        let (nlat, nlon) = zoom_toward_cursor(35.0, -97.0, 5, 7, 120.0, -80.0);
        // Cursor was east (+dx) and north (-dy) of center, so new center shifts east & north!
        assert!(nlon > -97.0 && nlat > 35.0, "got ({nlat}, {nlon})");
        let mpp = meters_per_pixel(35.0, 6);
        assert!(mpp > 1800.0 && mpp < 2200.0, "got {mpp}");
    }
}
