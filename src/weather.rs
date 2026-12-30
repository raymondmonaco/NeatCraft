//! Official Agency-First Weather Engine:
//! 1. US & Territories: NOAA / National Weather Service (`api.weather.gov` — official Gridpoint
//!    Hourly + 7-Day Meteorologist Forecast + nearest official ASOS/METAR observation station).
//! 2. Worldwide (non-US): MET Norway (`api.met.no/weatherapi/locationforecast/2.0/compact` —
//!    official Norwegian Meteorological Institute global forecast).
//! 3. Resilience fallback: NOAA GFS / ECMWF Open Data if an agency API is temporarily unreachable.
//! Sun and moon astronomy is computed locally using NOAA solar equations.

use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const REFRESH_SECS: i64 = 30 * 60;

#[derive(Clone, Debug, Default)]
pub struct Current {
    pub temp: f64,
    pub feels: f64,
    pub humidity: f64,
    pub dew_point: f64,
    pub wind: f64,
    pub wind_dir: f64,
    pub pressure: f64,
    pub visibility_km: f64,
    pub uv: f64,
    pub cloud: f64,
    pub code: i64,
    pub is_day: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Hour {
    pub time: String,
    pub temp: f64,
    pub rain: f64,
    pub code: i64,
    pub cloud: f64,
    pub cloud_low: f64,
    pub cloud_mid: f64,
    pub cloud_high: f64,
    pub humidity: f64,
    pub dew_point: f64,
    pub wind: f64,
    pub jet: f64,
    pub visibility_km: f64,
    pub uv: f64,
    pub is_day: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Day {
    pub date: String,
    pub code: i64,
    pub max: f64,
    pub min: f64,
    pub rain: f64,
    pub sunrise: String,
    pub sunset: String,
    pub uv: f64,
    pub wind: f64,
}

/// Official human-written forecast period from NOAA / National Weather Service (`api.weather.gov`).
#[derive(Clone, Debug, Default)]
pub struct NwsPeriod {
    pub name: String,
    pub is_daytime: bool,
    pub temp_c: f64,
    pub wind: String,
    pub precip_prob: f64,
    pub short_forecast: String,
    pub detailed_forecast: String,
}

#[derive(Clone, Debug, Default)]
pub struct Weather {
    pub place: String,
    pub lat: f64,
    pub lon: f64,
    pub timezone: String,
    /// Full attribution of the official meteorological agency serving this forecast.
    pub source: String,
    /// Short badge label (e.g. "NOAA / NWS · OUN" or "MET Norway").
    pub source_short: String,
    /// Official NWS Weather Forecast Office code (e.g. "OUN") when in the US.
    pub office: String,
    /// Nearest official NOAA NEXRAD radar site ID (e.g. "KTLX") when in the US.
    pub radar_station: String,
    /// Official NOAA/NWS meteorologist-written 14-period forecast (US locations).
    pub detailed_periods: Vec<NwsPeriod>,
    pub current: Current,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
}

#[derive(Clone, Debug, Default)]
pub struct WeatherState {
    pub data: Option<Weather>,
    pub loading: bool,
    pub error: Option<String>,
    pub fetched_at: i64,
    pub search: Vec<Place>,
    pub searching: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub timezone: String,
}

pub type SharedWeather = Arc<Mutex<WeatherState>>;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .user_agent("NeatCraft-Weather/1.0 (https://neatcraft.app; contact@neatcraft.app)")
        .build()
}

pub fn describe(code: i64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51 | 53 | 55 | 56 | 57 => "Drizzle",
        61 | 63 | 66 => "Rain",
        65 | 67 => "Heavy rain",
        71 | 73 | 75 | 77 => "Snow",
        80 | 81 => "Showers",
        82 => "Heavy showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "—",
    }
}

/// Simple glyph keyword for drawing the condition.
pub fn icon(code: i64, day: bool) -> &'static str {
    match code {
        0 | 1 => {
            if day {
                "sun"
            } else {
                "moon"
            }
        }
        2 => "partly",
        3 | 45 | 48 => "cloud",
        71..=77 | 85 | 86 => "snow",
        95..=99 => "storm",
        51..=67 | 80..=82 => "rain",
        _ => "cloud",
    }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn arr<'a>(v: &'a Value, k: &str) -> Vec<&'a Value> {
    v[k].as_array().map(|a| a.iter().collect()).unwrap_or_default()
}

/// Maps an official NOAA/NWS `shortForecast` phrase to our standard WMO weather code.
pub fn nws_text_to_code(s: &str) -> i64 {
    let l = s.to_lowercase();
    if l.contains("hail") {
        96
    } else if l.contains("thunder") || l.contains("t-storm") || l.contains("storm") {
        95
    } else if l.contains("blizzard") || l.contains("snow") || l.contains("flurr") || l.contains("sleet") {
        73
    } else if l.contains("heavy rain") {
        65
    } else if l.contains("shower") {
        80
    } else if l.contains("rain") {
        61
    } else if l.contains("drizzle") {
        51
    } else if l.contains("fog") || l.contains("mist") || l.contains("haze") {
        45
    } else if l.contains("overcast") || l.contains("mostly cloudy") || l.contains("cloudy") {
        3
    } else if l.contains("partly") {
        2
    } else if l.contains("mostly clear") || l.contains("mostly sunny") || l.contains("fair") {
        1
    } else {
        0
    }
}

/// Maps an official MET Norway `symbol_code` to our standard WMO weather code.
pub fn metno_symbol_to_code(sym: &str) -> i64 {
    let l = sym.to_lowercase();
    if l.contains("thunder") {
        95
    } else if l.contains("snow") || l.contains("sleet") {
        73
    } else if l.contains("heavyrain") {
        65
    } else if l.contains("rainshowers") {
        80
    } else if l.contains("lightrain") {
        51
    } else if l.contains("rain") {
        61
    } else if l.contains("fog") {
        45
    } else if l.contains("cloudy") && !l.contains("partly") {
        3
    } else if l.contains("partlycloudy") {
        2
    } else if l.contains("fair") {
        1
    } else {
        0
    }
}

/// Parses NWS wind strings such as `"13 mph"` or `"10 to 15 mph"` into km/h.
pub fn parse_nws_wind_kmh(s: &str) -> f64 {
    let nums: Vec<f64> = s
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    if nums.is_empty() {
        return 0.0;
    }
    let avg_mph = nums.iter().sum::<f64>() / nums.len() as f64;
    if s.to_lowercase().contains("kt") {
        avg_mph * 1.852
    } else if s.to_lowercase().contains("km") {
        avg_mph
    } else {
        avg_mph * 1.60934
    }
}

fn compass_to_deg(s: &str) -> f64 {
    match s.trim().to_uppercase().as_str() {
        "N" => 0.0,
        "NNE" => 22.5,
        "NE" => 45.0,
        "ENE" => 67.5,
        "E" => 90.0,
        "ESE" => 112.5,
        "SE" => 135.0,
        "SSE" => 157.5,
        "S" => 180.0,
        "SSW" => 202.5,
        "SW" => 225.0,
        "WSW" => 247.5,
        "W" => 270.0,
        "WNW" => 292.5,
        "NW" => 315.0,
        "NNW" => 337.5,
        _ => 0.0,
    }
}

fn to_celsius(val: f64, unit: &str) -> f64 {
    if unit.eq_ignore_ascii_case("F") {
        (val - 32.0) * 5.0 / 9.0
    } else {
        val
    }
}

/// NOAA Wind Chill / Steadman Apparent Temperature (°C).
fn apparent_temp_c(temp_c: f64, rh: f64, wind_kmh: f64) -> f64 {
    if temp_c <= 10.0 && wind_kmh > 4.8 {
        13.12 + 0.6215 * temp_c - 11.37 * wind_kmh.powf(0.16) + 0.3965 * temp_c * wind_kmh.powf(0.16)
    } else if temp_c >= 26.7 && rh >= 40.0 {
        let tf = temp_c * 9.0 / 5.0 + 32.0;
        let hi_f = -42.379
            + 2.04901523 * tf
            + 10.14333127 * rh
            - 0.22475541 * tf * rh
            - 0.00683783 * tf * tf
            - 0.05481717 * rh * rh
            + 0.00122874 * tf * tf * rh
            + 0.00085282 * tf * rh * rh
            - 0.00000199 * tf * tf * rh * rh;
        (hi_f - 32.0) * 5.0 / 9.0
    } else {
        temp_c
    }
}

fn fmt_hhmm_utc(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Primary US Official Source: NOAA / National Weather Service (`api.weather.gov`).
fn fetch_noaa_nws(lat: f64, lon: f64, place: &str) -> Option<Weather> {
    let ag = agent();
    let pts: Value = ag
        .get(&format!("https://api.weather.gov/points/{lat:.4},{lon:.4}"))
        .set("Accept", "application/geo+json")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let props = &pts["properties"];
    let forecast_url = props["forecast"].as_str()?;
    let hourly_url = props["forecastHourly"].as_str()?;
    let stations_url = props["observationStations"].as_str().unwrap_or("");
    let cwa = props["cwa"].as_str().unwrap_or("NWS").to_string();
    let radar_station = props["radarStation"].as_str().unwrap_or("").to_string();
    let tz = props["timeZone"].as_str().unwrap_or("").to_string();

    let city = props["relativeLocation"]["properties"]["city"].as_str().unwrap_or("");
    let st = props["relativeLocation"]["properties"]["state"].as_str().unwrap_or("");
    let resolved_place = if !place.is_empty() && !place.contains("Detecting") {
        place.to_string()
    } else if !city.is_empty() && !st.is_empty() {
        format!("{city}, {st}, US")
    } else {
        place.to_string()
    };

    let f7: Value = ag.get(forecast_url).set("Accept", "application/geo+json").call().ok()?.into_json().ok()?;
    let fh: Value = ag.get(hourly_url).set("Accept", "application/geo+json").call().ok()?.into_json().ok()?;

    // Optional live official ASOS station observation for exact pressure, visibility, & temp
    let obs_props: Option<Value> = if !stations_url.is_empty() {
        ag.get(stations_url)
            .set("Accept", "application/geo+json")
            .call()
            .ok()
            .and_then(|r| r.into_json::<Value>().ok())
            .and_then(|sl| {
                let st_id = sl["features"].as_array()?.first()?["properties"]["stationIdentifier"].as_str()?;
                ag.get(&format!("https://api.weather.gov/stations/{st_id}/observations/latest"))
                    .set("Accept", "application/geo+json")
                    .call()
                    .ok()?
                    .into_json::<Value>()
                    .ok()
                    .map(|o| o["properties"].clone())
            })
    } else {
        None
    };

    // Parse official NOAA/NWS hourly forecast periods
    let h_periods = fh["properties"]["periods"].as_array().cloned().unwrap_or_default();
    if h_periods.is_empty() {
        return None;
    }

    let mut hours = Vec::new();
    for p in h_periods.iter().take(48) {
        let tc = to_celsius(f(&p["temperature"]), p["temperatureUnit"].as_str().unwrap_or("F"));
        let rain = p["probabilityOfPrecipitation"]["value"].as_f64().unwrap_or(0.0);
        let rh = p["relativeHumidity"]["value"].as_f64().unwrap_or(55.0);
        let dp = p["dewpoint"]["value"].as_f64().unwrap_or(tc - (100.0 - rh) / 5.0);
        let wind = parse_nws_wind_kmh(p["windSpeed"].as_str().unwrap_or("0 mph"));
        let short = p["shortForecast"].as_str().unwrap_or("");
        let code = nws_text_to_code(short);
        let cloud = match code {
            0 => 5.0,
            1 => 20.0,
            2 => 50.0,
            3 => 88.0,
            _ => 92.0,
        };
        let is_day = p["isDaytime"].as_bool().unwrap_or(true);
        let t_str = p["startTime"].as_str().unwrap_or("").get(..16).unwrap_or("").to_string();
        hours.push(Hour {
            time: t_str,
            temp: tc,
            rain,
            code,
            cloud,
            cloud_low: cloud * 0.4,
            cloud_mid: cloud * 0.35,
            cloud_high: cloud * 0.25,
            humidity: rh,
            dew_point: dp,
            wind,
            jet: 45.0,
            visibility_km: 16.0,
            uv: if is_day { 5.0 } else { 0.0 },
            is_day,
        });
    }

    // Current conditions: prefer live official ASOS observation where present, fall back to hour[0]
    let h0 = &hours[0];
    let p0 = &h_periods[0];
    let mut cur = Current {
        temp: h0.temp,
        feels: apparent_temp_c(h0.temp, h0.humidity, h0.wind),
        humidity: h0.humidity,
        dew_point: h0.dew_point,
        wind: h0.wind,
        wind_dir: compass_to_deg(p0["windDirection"].as_str().unwrap_or("N")),
        pressure: 1013.2,
        visibility_km: 16.0,
        uv: h0.uv,
        cloud: h0.cloud,
        code: h0.code,
        is_day: h0.is_day,
    };
    if let Some(op) = &obs_props {
        if let Some(t) = op["temperature"]["value"].as_f64() {
            cur.temp = t;
        }
        if let Some(dp) = op["dewpoint"]["value"].as_f64() {
            cur.dew_point = dp;
        }
        if let Some(rh) = op["relativeHumidity"]["value"].as_f64() {
            cur.humidity = rh;
        }
        if let Some(ws) = op["windSpeed"]["value"].as_f64() {
            // NWS observation windSpeed is in km/h (wmoUnit:km_h-1)
            cur.wind = ws;
        }
        if let Some(wd) = op["windDirection"]["value"].as_f64() {
            cur.wind_dir = wd;
        }
        if let Some(bp) = op["barometricPressure"]["value"].as_f64() {
            cur.pressure = bp / 100.0;
        } else if let Some(slp) = op["seaLevelPressure"]["value"].as_f64() {
            cur.pressure = slp / 100.0;
        }
        if let Some(vis) = op["visibility"]["value"].as_f64() {
            cur.visibility_km = vis / 1000.0;
        }
        if let Some(txt) = op["textDescription"].as_str() {
            if !txt.is_empty() {
                cur.code = nws_text_to_code(txt);
            }
        }
        cur.feels = apparent_temp_c(cur.temp, cur.humidity, cur.wind);
    }

    // Parse official NOAA/NWS 7-day / 14-period human-written forecast
    let f_periods = f7["properties"]["periods"].as_array().cloned().unwrap_or_default();
    let mut detailed_periods = Vec::new();
    let mut by_date: BTreeMap<String, Day> = BTreeMap::new();
    for p in &f_periods {
        let name = p["name"].as_str().unwrap_or("").to_string();
        let is_day = p["isDaytime"].as_bool().unwrap_or(true);
        let tc = to_celsius(f(&p["temperature"]), p["temperatureUnit"].as_str().unwrap_or("F"));
        let w_spd = p["windSpeed"].as_str().unwrap_or("");
        let w_dir = p["windDirection"].as_str().unwrap_or("");
        let wind_str = format!("{w_spd} {w_dir}").trim().to_string();
        let wind_kmh = parse_nws_wind_kmh(w_spd);
        let rain = p["probabilityOfPrecipitation"]["value"].as_f64().unwrap_or(0.0);
        let short = p["shortForecast"].as_str().unwrap_or("").to_string();
        let detailed = p["detailedForecast"].as_str().unwrap_or("").to_string();
        let code = nws_text_to_code(&short);
        detailed_periods.push(NwsPeriod {
            name,
            is_daytime: is_day,
            temp_c: tc,
            wind: wind_str,
            precip_prob: rain,
            short_forecast: short,
            detailed_forecast: detailed,
        });

        let date = p["startTime"].as_str().unwrap_or("").get(..10).unwrap_or("").to_string();
        if !date.is_empty() {
            let entry = by_date.entry(date.clone()).or_insert_with(|| {
                let noon = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.and_hms_opt(12, 0, 0))
                    .map(|dt| dt.and_utc().timestamp())
                    .unwrap_or_else(crate::fsutil::now_secs);
                let (sr, ss) = sun_times(lat, lon, noon)
                    .map(|(r, s)| (fmt_hhmm_utc(r), fmt_hhmm_utc(s)))
                    .unwrap_or_default();
                Day {
                    date: date.clone(),
                    code,
                    max: tc,
                    min: tc,
                    rain,
                    sunrise: sr,
                    sunset: ss,
                    uv: 5.0,
                    wind: wind_kmh,
                }
            });
            entry.max = entry.max.max(tc);
            entry.min = entry.min.min(tc);
            entry.rain = entry.rain.max(rain);
            entry.wind = entry.wind.max(wind_kmh);
            if is_day {
                entry.code = code;
            }
        }
    }

    let days: Vec<Day> = by_date.into_values().take(7).collect();
    let office_tag = if radar_station.is_empty() {
        format!("WFO {cwa}")
    } else {
        format!("WFO {cwa} · {radar_station}")
    };

    Some(Weather {
        place: resolved_place,
        lat,
        lon,
        timezone: tz,
        source: format!("NOAA / National Weather Service ({office_tag}) · api.weather.gov"),
        source_short: format!("NOAA / NWS · {cwa}"),
        office: cwa,
        radar_station,
        detailed_periods,
        current: cur,
        hours,
        days,
    })
}

/// Primary International Official Source: MET Norway (Norwegian Meteorological Institute, `api.met.no`).
fn fetch_met_norway(lat: f64, lon: f64, place: &str) -> Option<Weather> {
    let url = format!("https://api.met.no/weatherapi/locationforecast/2.0/compact?lat={lat:.4}&lon={lon:.4}");
    let v: Value = agent().get(&url).call().ok()?.into_json().ok()?;
    let ts = v["properties"]["timeseries"].as_array()?;
    if ts.is_empty() {
        return None;
    }

    let mut hours = Vec::new();
    let mut by_date: BTreeMap<String, Day> = BTreeMap::new();
    for item in ts.iter().take(72) {
        let t_raw = item["time"].as_str().unwrap_or("");
        let det = &item["data"]["instant"]["details"];
        let tc = f(&det["air_temperature"]);
        let rh = f(&det["relative_humidity"]);
        let wind_ms = f(&det["wind_speed"]);
        let wind_kmh = wind_ms * 3.6;
        let wind_dir = f(&det["wind_from_direction"]);
        let cloud = f(&det["cloud_area_fraction"]);
        let sym = item["data"]["next_1_hours"]["summary"]["symbol_code"]
            .as_str()
            .or_else(|| item["data"]["next_6_hours"]["summary"]["symbol_code"].as_str())
            .or_else(|| item["data"]["next_12_hours"]["summary"]["symbol_code"].as_str())
            .unwrap_or("cloudy");
        let code = metno_symbol_to_code(sym);
        let is_day = !sym.ends_with("_night");
        let precip_mm = item["data"]["next_1_hours"]["details"]["precipitation_amount"]
            .as_f64()
            .or_else(|| item["data"]["next_6_hours"]["details"]["precipitation_amount"].as_f64())
            .unwrap_or(0.0);
        let rain_prob = if precip_mm > 1.5 {
            85.0
        } else if precip_mm > 0.2 {
            60.0
        } else if precip_mm > 0.0 {
            30.0
        } else {
            0.0
        };
        let dp = tc - (100.0 - rh) / 5.0;

        if hours.len() < 48 {
            hours.push(Hour {
                time: t_raw.get(..16).unwrap_or(t_raw).to_string(),
                temp: tc,
                rain: rain_prob,
                code,
                cloud,
                cloud_low: cloud * 0.4,
                cloud_mid: cloud * 0.35,
                cloud_high: cloud * 0.25,
                humidity: rh,
                dew_point: dp,
                wind: wind_kmh,
                jet: 45.0,
                visibility_km: 16.0,
                uv: if is_day { 4.0 } else { 0.0 },
                is_day,
            });
        }

        let date = t_raw.get(..10).unwrap_or("").to_string();
        if !date.is_empty() {
            let entry = by_date.entry(date.clone()).or_insert_with(|| {
                let noon = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.and_hms_opt(12, 0, 0))
                    .map(|dt| dt.and_utc().timestamp())
                    .unwrap_or_else(crate::fsutil::now_secs);
                let (sr, ss) = sun_times(lat, lon, noon)
                    .map(|(r, s)| (fmt_hhmm_utc(r), fmt_hhmm_utc(s)))
                    .unwrap_or_default();
                Day {
                    date: date.clone(),
                    code,
                    max: tc,
                    min: tc,
                    rain: rain_prob,
                    sunrise: sr,
                    sunset: ss,
                    uv: 4.0,
                    wind: wind_kmh,
                }
            });
            entry.max = entry.max.max(tc);
            entry.min = entry.min.min(tc);
            entry.rain = entry.rain.max(rain_prob);
            entry.wind = entry.wind.max(wind_kmh);
            if is_day {
                entry.code = code;
            }
            let _ = wind_dir;
        }
    }

    let first = &ts[0];
    let d0 = &first["data"]["instant"]["details"];
    let h0 = hours.first().cloned().unwrap_or_default();
    let cur = Current {
        temp: h0.temp,
        feels: apparent_temp_c(h0.temp, h0.humidity, h0.wind),
        humidity: h0.humidity,
        dew_point: h0.dew_point,
        wind: h0.wind,
        wind_dir: f(&d0["wind_from_direction"]),
        pressure: f(&d0["air_pressure_at_sea_level"]),
        visibility_km: 16.0,
        uv: h0.uv,
        cloud: h0.cloud,
        code: h0.code,
        is_day: h0.is_day,
    };

    Some(Weather {
        place: place.to_string(),
        lat,
        lon,
        timezone: "UTC".into(),
        source: "MET Norway · Norwegian Meteorological Institute (api.met.no)".into(),
        source_short: "MET Norway".into(),
        office: String::new(),
        radar_station: String::new(),
        detailed_periods: Vec::new(),
        current: cur,
        hours,
        days: by_date.into_values().take(7).collect(),
    })
}

/// Resilience fallback: Open-Meteo open-data mirror of NOAA GFS & ECMWF IFS.
fn fetch_open_data_fallback(lat: f64, lon: f64, place: &str) -> Result<Weather, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
&current=temperature_2m,apparent_temperature,relative_humidity_2m,dew_point_2m,wind_speed_10m,wind_direction_10m,pressure_msl,visibility,uv_index,cloud_cover,weather_code,is_day\
&hourly=temperature_2m,precipitation_probability,weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,cloud_cover_high,relative_humidity_2m,dew_point_2m,wind_speed_10m,wind_speed_250hPa,visibility,uv_index,is_day\
&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset,uv_index_max,wind_speed_10m_max\
&timezone=auto&forecast_days=7"
    );
    let v: Value = agent().get(&url).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
    let c = &v["current"];
    let mut w = Weather {
        place: place.to_string(),
        lat,
        lon,
        timezone: v["timezone"].as_str().unwrap_or("").to_string(),
        source: "NOAA GFS / ECMWF Open Data Mirror (Fallback)".into(),
        source_short: "NOAA GFS / ECMWF".into(),
        current: Current {
            temp: f(&c["temperature_2m"]),
            feels: f(&c["apparent_temperature"]),
            humidity: f(&c["relative_humidity_2m"]),
            dew_point: f(&c["dew_point_2m"]),
            wind: f(&c["wind_speed_10m"]),
            wind_dir: f(&c["wind_direction_10m"]),
            pressure: f(&c["pressure_msl"]),
            visibility_km: f(&c["visibility"]) / 1000.0,
            uv: f(&c["uv_index"]),
            cloud: f(&c["cloud_cover"]),
            code: c["weather_code"].as_i64().unwrap_or(0),
            is_day: c["is_day"].as_i64().unwrap_or(1) == 1,
        },
        ..Default::default()
    };
    let h = &v["hourly"];
    let times = arr(h, "time");
    let get = |k: &str, i: usize| h[k].get(i).map(f).unwrap_or(0.0);
    for (i, t) in times.iter().enumerate() {
        w.hours.push(Hour {
            time: t.as_str().unwrap_or("").to_string(),
            temp: get("temperature_2m", i),
            rain: get("precipitation_probability", i),
            code: h["weather_code"].get(i).and_then(|x| x.as_i64()).unwrap_or(0),
            cloud: get("cloud_cover", i),
            cloud_low: get("cloud_cover_low", i),
            cloud_mid: get("cloud_cover_mid", i),
            cloud_high: get("cloud_cover_high", i),
            humidity: get("relative_humidity_2m", i),
            dew_point: get("dew_point_2m", i),
            wind: get("wind_speed_10m", i),
            jet: get("wind_speed_250hPa", i),
            visibility_km: get("visibility", i) / 1000.0,
            uv: get("uv_index", i),
            is_day: h["is_day"].get(i).and_then(|x| x.as_i64()).unwrap_or(1) == 1,
        });
    }
    let d = &v["daily"];
    for (i, t) in arr(d, "time").iter().enumerate() {
        let g = |k: &str| d[k].get(i).map(f).unwrap_or(0.0);
        let s = |k: &str| d[k].get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
        w.days.push(Day {
            date: t.as_str().unwrap_or("").to_string(),
            code: d["weather_code"].get(i).and_then(|x| x.as_i64()).unwrap_or(0),
            max: g("temperature_2m_max"),
            min: g("temperature_2m_min"),
            rain: g("precipitation_probability_max"),
            sunrise: s("sunrise"),
            sunset: s("sunset"),
            uv: g("uv_index_max"),
            wind: g("wind_speed_10m_max"),
        });
    }
    Ok(w)
}

/// Official Agency-First fetch: NOAA/NWS (US) → MET Norway (Global) → Open-Data fallback.
pub fn fetch(lat: f64, lon: f64, place: &str) -> Result<Weather, String> {
    if let Some(w) = fetch_noaa_nws(lat, lon, place) {
        return Ok(w);
    }
    if let Some(w) = fetch_met_norway(lat, lon, place) {
        return Ok(w);
    }
    fetch_open_data_fallback(lat, lon, place)
}

/// Approximate location from the public IP (used when no place is chosen).
pub fn locate_by_ip() -> Option<Place> {
    let v: Value = agent().get("https://ipwho.is/").call().ok()?.into_json().ok()?;
    if !v["success"].as_bool().unwrap_or(false) {
        return None;
    }
    Some(Place {
        name: format!("{}, {}", v["city"].as_str().unwrap_or(""), v["country_code"].as_str().unwrap_or("")),
        lat: f(&v["latitude"]),
        lon: f(&v["longitude"]),
        timezone: v["timezone"]["id"].as_str().unwrap_or("").to_string(),
    })
}

pub fn search(q: &str) -> Vec<Place> {
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language=en&name={}", urlencode(q));
    let Ok(r) = agent().get(&url).call() else { return vec![] };
    let Ok(v) = r.into_json::<Value>() else { return vec![] };
    arr(&v, "results")
        .iter()
        .map(|x| {
            let admin = x["admin1"].as_str().unwrap_or("");
            let country = x["country"].as_str().unwrap_or("");
            let mut name = x["name"].as_str().unwrap_or("").to_string();
            if !admin.is_empty() && admin != name {
                name = format!("{name}, {admin}");
            }
            if !country.is_empty() {
                name = format!("{name}, {country}");
            }
            Place { name, lat: f(&x["latitude"]), lon: f(&x["longitude"]), timezone: x["timezone"].as_str().unwrap_or("").to_string() }
        })
        .collect()
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Starts a refresh in the background. `lat == lon == 0` means "find me by IP".
pub fn refresh(state: &SharedWeather, lat: f64, lon: f64, place: String) {
    if let Ok(mut s) = state.lock() {
        if s.loading {
            return;
        }
        s.loading = true;
    }
    let st = state.clone();
    std::thread::spawn(move || {
        let (lat, lon, place) = if lat == 0.0 && lon == 0.0 {
            match locate_by_ip() {
                Some(p) => (p.lat, p.lon, p.name),
                None => (lat, lon, place),
            }
        } else {
            (lat, lon, place)
        };
        let r = if lat == 0.0 && lon == 0.0 { Err("Couldn't find your location. Choose a place in Weather settings.".to_string()) } else { fetch(lat, lon, &place) };
        if let Ok(mut s) = st.lock() {
            s.loading = false;
            s.fetched_at = crate::fsutil::now_secs();
            match r {
                Ok(w) => {
                    s.data = Some(w);
                    s.error = None;
                }
                Err(e) => s.error = Some(e),
            }
        }
    });
}

pub fn start_search(state: &SharedWeather, q: String) {
    if let Ok(mut s) = state.lock() {
        s.searching = true;
    }
    let st = state.clone();
    std::thread::spawn(move || {
        let r = search(&q);
        if let Ok(mut s) = st.lock() {
            s.search = r;
            s.searching = false;
        }
    });
}

// ---------------------------------------------------------------- stargazing

#[derive(Clone, Debug)]
pub struct SkyHour {
    pub time: String,
    pub cloud: f64,
    /// 1 (poor) .. 5 (excellent)
    pub seeing: u8,
    pub transparency: u8,
    pub score: u8,
}

pub fn sky(h: &Hour) -> SkyHour {
    let mut seeing: f64 = 5.0;
    if h.jet > 60.0 {
        seeing -= 1.0;
    }
    if h.jet > 100.0 {
        seeing -= 1.0;
    }
    if h.jet > 150.0 {
        seeing -= 1.0;
    }
    if h.wind > 20.0 {
        seeing -= 1.0;
    }
    let spread = h.temp - h.dew_point;
    let mut transparency: f64 = 5.0;
    if h.humidity > 70.0 {
        transparency -= 1.0;
    }
    if h.humidity > 85.0 || spread < 2.0 {
        transparency -= 1.0;
    }
    if h.visibility_km > 0.0 && h.visibility_km < 20.0 {
        transparency -= 1.0;
    }
    if h.cloud_high > 30.0 {
        transparency -= 1.0;
    }
    let seeing = seeing.clamp(1.0, 5.0) as u8;
    let transparency = transparency.clamp(1.0, 5.0) as u8;
    let clear = (1.0 - h.cloud / 100.0).clamp(0.0, 1.0);
    let score = ((clear * 3.0) + (seeing as f64 + transparency as f64) / 10.0 * 2.0).round().clamp(0.0, 5.0) as u8;
    SkyHour { time: h.time.clone(), cloud: h.cloud, seeing, transparency, score }
}

pub fn rating_word(n: u8) -> &'static str {
    match n {
        5 => "Excellent",
        4 => "Good",
        3 => "Average",
        2 => "Poor",
        _ => "Bad",
    }
}

// ---------------------------------------------------------------- sun and moon

pub fn moon_phase(unix: i64) -> (f64, f64) {
    let days = unix as f64 / 86400.0 + 2440587.5 - 2451550.1;
    let synodic = 29.530588853;
    let phase = (days / synodic).rem_euclid(1.0);
    let illum = (1.0 - (phase * std::f64::consts::TAU).cos()) / 2.0;
    (phase, illum)
}

pub fn moon_name(phase: f64) -> &'static str {
    match (phase * 8.0).round() as i32 % 8 {
        0 => "New Moon",
        1 => "Waxing Crescent",
        2 => "First Quarter",
        3 => "Waxing Gibbous",
        4 => "Full Moon",
        5 => "Waning Gibbous",
        6 => "Last Quarter",
        _ => "Waning Crescent",
    }
}

/// Sunrise and sunset (unix seconds) for a date at a place (NOAA solar equations).
pub fn sun_times(lat: f64, lon: f64, unix_noonish: i64) -> Option<(i64, i64)> {
    let jd = unix_noonish as f64 / 86400.0 + 2440587.5;
    let n = (jd - 2451545.0 + 0.0008).round();
    let j_star = n - lon / 360.0;
    let m = (357.5291 + 0.98560028 * j_star).rem_euclid(360.0).to_radians();
    let c = 1.9148 * m.sin() + 0.02 * (2.0 * m).sin() + 0.0003 * (3.0 * m).sin();
    let lambda = (m.to_degrees() + c + 180.0 + 102.9372).rem_euclid(360.0).to_radians();
    let j_transit = 2451545.0 + j_star + 0.0053 * m.sin() - 0.0069 * (2.0 * lambda).sin();
    let decl = (lambda.sin() * 23.4397f64.to_radians().sin()).asin();
    let cos_w = ((-0.833f64).to_radians().sin() - lat.to_radians().sin() * decl.sin()) / (lat.to_radians().cos() * decl.cos());
    if !(-1.0..=1.0).contains(&cos_w) {
        return None;
    }
    let w = cos_w.acos().to_degrees();
    let rise = j_transit - w / 360.0;
    let set = j_transit + w / 360.0;
    let to_unix = |j: f64| ((j - 2440587.5) * 86400.0) as i64;
    Some((to_unix(rise), to_unix(set)))
}

pub fn wind_dir_name(deg: f64) -> &'static str {
    const N: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    N[((deg / 45.0).round() as usize) % 8]
}

pub fn fmt_temp(c: f64, use_f: bool) -> String {
    if use_f {
        format!("{:.0}°", c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.0}°", c)
    }
}

/// Miles for people who read temperatures in Fahrenheit, kilometres for everyone else.
pub fn fmt_wind(kmh: f64, use_f: bool) -> String {
    if use_f {
        format!("{:.0} mph", kmh * 0.621371)
    } else {
        format!("{kmh:.0} km/h")
    }
}

/// One-line summary for the daily report and the menu bar.
pub fn summary(w: &Weather, use_f: bool) -> String {
    let today = w.days.first();
    match today {
        Some(d) => format!(
            "{}: {} now, {}. High {}, low {}, {:.0}% chance of rain. ({})",
            w.place,
            fmt_temp(w.current.temp, use_f),
            describe(w.current.code).to_lowercase(),
            fmt_temp(d.max, use_f),
            fmt_temp(d.min, use_f),
            d.rain,
            w.source_short
        ),
        None => format!("{}: {} now, {}.", w.place, fmt_temp(w.current.temp, use_f), describe(w.current.code).to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sun() {
        let (r, s) = super::sun_times(51.507, -0.128, 1718971200).unwrap();
        assert!((r - 1718941380).abs() < 600, "{r}");
        assert!((s - 1719001260).abs() < 600, "{s}");
    }

    #[test]
    fn official_agency_parsers() {
        assert_eq!(super::nws_text_to_code("Chance Showers And Thunderstorms"), 95);
        assert_eq!(super::nws_text_to_code("Mostly Sunny"), 1);
        assert_eq!(super::metno_symbol_to_code("partlycloudy_day"), 2);
        assert_eq!(super::metno_symbol_to_code("heavyrainandthunder"), 95);
        let kmh = super::parse_nws_wind_kmh("10 to 15 mph");
        assert!(kmh > 19.0 && kmh < 21.0, "got {kmh}");
    }
}
