//! Feeds the readers of outside data damaged copies of real answers. They may ignore it, but
//! a crash would let a bad feed close NeatCraft. The same seeds run every time.

use crate::{flights, intel, intel_feeds, weather, weather_pro};
use serde_json::{json, Value};

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

fn leaf(r: &mut Rng) -> Value {
    match r.next(15) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(-1),
        3 => json!(i64::MIN),
        4 => json!(u64::MAX),
        5 => json!(1e308),
        6 => json!(-1e-308),
        7 => json!(""),
        8 => json!("é€😀"),
        9 => json!("ab€x"),
        10 => json!("€€"),
        11 => json!("9999-99-99T99:99:99+99:99"),
        12 => json!([]),
        13 => json!([[1.0], [], [1.0, 2.0, 3.0]]),
        _ => json!({}),
    }
}

fn count(v: &Value) -> usize {
    1 + match v {
        Value::Array(a) => a.iter().map(count).sum(),
        Value::Object(m) => m.values().map(count).sum(),
        _ => 0,
    }
}

/// Puts `new` in place of the `at`th value, counting from the outside in.
fn replace(v: &mut Value, at: &mut usize, new: &Value) -> bool {
    if *at == 0 {
        *v = new.clone();
        return true;
    }
    *at -= 1;
    match v {
        Value::Array(a) => a.iter_mut().any(|x| replace(x, at, new)),
        Value::Object(m) => m.values_mut().any(|x| replace(x, at, new)),
        _ => false,
    }
}

/// Runs a reader on a good answer and then on many damaged copies of it.
fn damage(r: &mut Rng, good: Value, read: &dyn Fn(&Value) -> usize) {
    assert!(read(&good) > 0, "the sample must be one the reader understands: {good}");
    for _ in 0..1500 {
        let mut v = good.clone();
        for _ in 0..1 + r.next(3) {
            let mut at = r.next(count(&v));
            let new = leaf(r);
            replace(&mut v, &mut at, &new);
        }
        read(&v);
    }
}

#[test]
fn outside_data_never_crashes_the_app() {
    let r = &mut Rng(0x9E37_79B9_7F4A_7C15);
    let list = |f: Value| json!({ "features": [f] });
    let square = json!([[[-97.0, 31.0], [-96.0, 31.0], [-96.0, 32.0], [-97.0, 31.0]]]);

    let plane = json!({"hex": "a1b2c3", "flight": "SWA123  ", "r": "N8541W", "t": "B738", "alt_baro": 34000, "gs": 450.0, "track": 90.0, "baro_rate": -64,
        "squawk": "7700", "category": "A3", "lat": 31.0, "lon": -97.0, "seen_pos": 2.0, "dbFlags": 1, "type": "adsb_icao"});
    damage(r, plane.clone(), &|v| flights::parse_aircraft(v, 1.8e9).map(|a| a.position_at(1.8e9 + 9.0)).is_some() as usize);
    damage(r, json!({ "ac": [plane] }), &|v| intel_feeds::parse_military(v, 1.8e9).len());

    let ship = json!([
        list(json!({"mmsi": 1, "geometry": {"coordinates": [22.2, 60.4]}, "properties": {"sog": 11.5, "cog": 90.0, "heading": 511, "timestampExternal": 1_800_000_000_000i64}})),
        [{"mmsi": 1, "name": "KEY SOUTH ", "shipType": 80, "eta": 846976, "destination": "LVLPX", "draught": 50, "callSign": "ABC", "imo": 5}]
    ]);
    damage(r, ship, &|v| intel_feeds::parse_ships(&v[0], &v[1], 1.8e9).len());

    let camera = json!({"data": [{"cctv": {"inService": "true", "location": {"latitude": "34", "longitude": "-118", "locationName": "y", "nearbyPlace": "z"},
        "imageData": {"static": {"currentImageURL": "https://cwwp2.dot.ca.gov/a.jpg", "currentImageUpdateFrequency": "5"}}}}]});
    damage(r, camera, &|v| intel_feeds::parse_caltrans(v).len());
    let incident = json!({"geometry": {"coordinates": [10.0, 20.0]}, "properties": {"eventtype": "FL", "eventid": 3, "alertlevel": "Orange", "name": "x", "iscurrent": "true",
        "fromdate": "2026-12-30T02:14:09", "todate": "2026-12-30T02:14:09", "severitydata": {"severitytext": "x"}, "url": {"report": "https://www.gdacs.org/x"}}});
    damage(r, list(incident), &|v| intel_feeds::parse_gdacs(v).len());
    let storm = |d: &str, lon: f64| json!({"geometry": {"coordinates": [lon, -10.0]}, "properties": {"id": "E1", "title": "Cyclone", "date": d, "magnitudeValue": 35.0,
        "magnitudeUnit": "kts", "categories": [{"id": "severeStorms"}], "sources": [{"url": "https://a.com"}]}});
    damage(r, json!({"features": [storm("2026-12-23T00:00:00Z", 12.0), storm("2026-12-22T00:00:00Z", 10.0)]}), &|v| intel_feeds::parse_eonet(v).len());

    let alert = json!({"geometry": {"type": "Polygon", "coordinates": square}, "properties": {"id": "a", "event": "Flood Warning", "severity": "Severe", "urgency": "x", "certainty": "Likely",
        "headline": "x", "areaDesc": "a; b", "description": "x y", "instruction": "x", "senderName": "NWS", "onset": "2026-12-30T04:00:00-08:00", "ends": "2026-12-30T04:00:00-08:00",
        "expires": "2026-12-30T04:00:00-08:00", "affectedZones": ["z"]}});
    damage(r, list(alert.clone()), &|v| intel_feeds::parse_alerts(v, &|_| Some(vec![vec![]])).len());
    damage(r, list(alert), &|v| weather_pro::parse_nws_alerts(v).len());
    let outlook = json!({"geometry": {"type": "MultiPolygon", "coordinates": [square]}, "properties": {"LABEL": "ENH", "LABEL2": "Enhanced", "fill": "#E6C27F"}});
    damage(r, list(outlook), &|v| weather_pro::parse_spc_geojson(1, v).len());
    let own = json!({"type": "FeatureCollection", "features": [
        {"geometry": {"type": "Point", "coordinates": [1.0, 2.0]}, "properties": {"Name": "Well", "depth": 30}},
        {"geometry": {"type": "Polygon", "coordinates": square}, "properties": null},
        {"geometry": {"type": "LineString", "coordinates": [[1.0, 2.0], [3.0, 4.0]]}, "properties": {}}]});
    damage(r, own, &|v| intel_feeds::parse_geojson(v, "x").len());
    let quake = json!({"id": "us1", "geometry": {"coordinates": [10.0, 20.0, 5.0]}, "properties": {"type": "earthquake", "mag": 5.0, "magType": "mw", "place": "x", "time": 1_800_000_000_000i64,
        "felt": 3, "tsunami": 1, "alert": "green", "status": "reviewed", "url": "https://earthquake.usgs.gov/x"}});
    damage(r, list(quake), &|v| intel::parse_quakes(v).len());
}

#[test]
fn damaged_text_never_crashes_the_app() {
    let r = &mut Rng(42);
    let seeds = [
        "latitude,longitude,bright_ti4,scan,track,acq_date,acq_time,satellite,confidence,version,bright_ti5,frp,daynight\n10.5,-20.25,330.1,0.4,0.5,2026-12-30,0512,N,nominal,2.0NRT,290.1,4.5,N\n",
        "1\t20261230\t202612\t2026\tx\tUSA\tUnited States\t\t\t\t1\t190\t19\t4\t-5.0\t3\t1\t3\t1.5\t4\tAustin, Texas\tUS\tUSTX\t30.26\t-97.74\t1\t20261230051500\thttps://a.com/b\n",
        "<Capabilities><Layer><Name>x</Name><Dimension name=\"time\">2026-12-30T05:00:00Z/2026-12-30T06:00:00Z/PT5M</Dimension></Layer></Capabilities>",
        "15 to 25 mph",
        "#FF€é",
        "[{\"OBJECT_NAME\":\"ISS\",\"EPOCH\":\"2026-12-30T05:00:00\",\"MEAN_MOTION\":15.5,\"ECCENTRICITY\":0.0005,\"INCLINATION\":51.6,\"RA_OF_ASC_NODE\":10,\"ARG_OF_PERICENTER\":20,\"MEAN_ANOMALY\":30,\"NORAD_CAT_ID\":25544,\"BSTAR\":0.0001,\"MEAN_MOTION_DOT\":0,\"MEAN_MOTION_DDOT\":0,\"EPHEMERIS_TYPE\":0,\"ELEMENT_SET_NO\":1,\"REV_AT_EPOCH\":1}]",
        "<item><sparkle:version>1.2</sparkle:version><enclosure url=\"https://a.com/x.zip\"/></item>",
    ];
    let bits = ["é", "€", "\t", ",", "\n", "\"", "-", "99999999999999999999", "", "<", ">", "/", "1e999", "nan"];
    for _ in 0..400 {
        for s in seeds {
            let mut c: Vec<char> = s.chars().collect();
            for _ in 0..1 + r.next(6) {
                let at = r.next(c.len());
                let end = (at + r.next(12)).min(c.len());
                c.splice(at..end, bits[r.next(bits.len())].chars());
                if c.is_empty() {
                    break;
                }
            }
            let t: String = c.into_iter().collect();
            intel_feeds::parse_fires(&t);
            intel_feeds::parse_gdelt(&t);
            intel_feeds::parse_rain_time(&t);
            weather::parse_nws_wind_kmh(&t);
            weather_pro::parse_hex_rgb(&t, "");
            weather_pro::parse_hex_rgb(t.get(..6).unwrap_or("€€"), "");
            for sat in intel::parse_sats(&t, intel::SatGroup::Stations).unwrap_or_default() {
                sat.at(1.8e9);
            }
            crate::apps::appcast_latest(&t);
            crate::vault::import_csv_logins(&t, "personal");
            crate::vault::analyze_phishing_url(&t, &["a.com".into()]);
        }
    }
}
