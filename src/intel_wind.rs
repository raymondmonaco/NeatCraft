//! Global wind for the Intel section, from NOAA's GFS model on its public S3 bucket.
//!
//! A GFS file holds hundreds of fields. Its index lists where each one starts, so only the two wind
//! fields for the chosen height are downloaded, about 150 KB. They come as GRIB2 messages, and
//! [`decode_grib`] reads the one packing that GFS uses for them.

use crate::intel::{claim, get_text, FetchError};
use crate::intel_feeds::get_bytes;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const NX: usize = 360;
const NY: usize = 181;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindLevel {
    Ground,
    Low,
    Middle,
    Jet,
}

impl WindLevel {
    pub const ALL: [WindLevel; 4] = [WindLevel::Ground, WindLevel::Low, WindLevel::Middle, WindLevel::Jet];

    pub fn label(self) -> &'static str {
        match self {
            WindLevel::Ground => "Near the ground",
            WindLevel::Low => "1.5 km up",
            WindLevel::Middle => "5.5 km up",
            WindLevel::Jet => "10.5 km up (jet stream)",
        }
    }

    /// How the GFS index names the height.
    fn key(self) -> &'static str {
        match self {
            WindLevel::Ground => "10 m above ground",
            WindLevel::Low => "850 mb",
            WindLevel::Middle => "500 mb",
            WindLevel::Jet => "250 mb",
        }
    }

    /// Wind speed, in m/s, that gets the strongest colour.
    pub fn top_speed(self) -> f32 {
        match self {
            WindLevel::Ground => 25.0,
            WindLevel::Low => 35.0,
            WindLevel::Middle => 50.0,
            WindLevel::Jet => 80.0,
        }
    }
}

/// Eastward and northward wind in m/s on a one degree grid, from the north pole down.
pub struct WindField {
    u: Vec<f32>,
    v: Vec<f32>,
    /// The time that the forecast is for.
    pub valid: i64,
}

impl WindField {
    pub fn at(&self, lat: f64, lon: f64) -> (f32, f32) {
        let (x, y) = (lon.rem_euclid(360.0), (90.0 - lat).clamp(0.0, 180.0));
        let (x0, y0) = (x as usize % NX, (y as usize).min(NY - 2));
        let (fx, fy) = ((x - x.floor()) as f32, (y - y0 as f64) as f32);
        let g = |a: &[f32]| {
            let c = |x: usize, y: usize| a[y * NX + x % NX];
            (c(x0, y0) * (1.0 - fx) + c(x0 + 1, y0) * fx) * (1.0 - fy) + (c(x0, y0 + 1) * (1.0 - fx) + c(x0 + 1, y0 + 1) * fx) * fy
        };
        (g(&self.u), g(&self.v))
    }
}

struct Bits<'a> {
    b: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, n: usize) -> Option<u32> {
        if n > 32 || self.at + n > self.b.len() * 8 {
            return None;
        }
        let mut v = 0u64;
        for _ in 0..n {
            v = v << 1 | (self.b[self.at / 8] >> (7 - self.at % 8) & 1) as u64;
            self.at += 1;
        }
        Some(v as u32)
    }

    fn align(&mut self) {
        self.at = self.at.div_ceil(8) * 8;
    }
}

/// GRIB writes negative numbers as a sign bit and a size, not as two's complement.
fn signed(b: &[u8]) -> i64 {
    let v = b.iter().fold(0i64, |a, x| a << 8 | *x as i64);
    let top = 1i64 << (b.len() * 8 - 1);
    if v & top != 0 { -(v & (top - 1)) } else { v }
}

/// Reads one GRIB2 message on the global one degree grid: data template 5.3 (complex packing with
/// spatial differences) with no missing values, which is what GFS uses for wind.
pub fn decode_grib(b: &[u8]) -> Option<Vec<f32>> {
    if b.get(..4)? != b"GRIB" || *b.get(7)? != 2 {
        return None;
    }
    let (mut s5, mut s7): (Option<&[u8]>, Option<&[u8]>) = (None, None);
    let mut i = 16;
    while b.get(i..i + 4)? != b"7777" {
        let n = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize;
        let s = b.get(i..i.checked_add(n)?).filter(|s| s.len() > 5)?;
        match s[4] {
            3 => {
                let n = |k: usize| Some(u32::from_be_bytes(s.get(k..k + 4)?.try_into().ok()?) as usize);
                // Rows from the north, columns eastward from Greenwich.
                if n(30)? != NX || n(34)? != NY || n(46)? != 90_000_000 || n(50)? != 0 || *s.get(71)? != 0 {
                    return None;
                }
            }
            5 => s5 = Some(s),
            6 if s[5] != 255 => return None,
            7 => s7 = Some(&s[5..]),
            _ => {}
        }
        i += n;
    }
    let (h, d) = (s5?, s7?);
    let be = |a: usize, n: usize| Some(h.get(a..a + n)?.iter().fold(0usize, |v, x| v << 8 | *x as usize));
    if be(9, 2)? != 3 || be(5, 4)? != NX * NY || h.get(22)? != &0 {
        return None;
    }
    let base = f32::from_be_bytes(h.get(11..15)?.try_into().ok()?) as f64;
    let (e, dec) = (signed(h.get(15..17)?), signed(h.get(17..19)?));
    let (nbits, groups) = (h[19] as usize, be(31, 4)?);
    let (w_ref, w_bits) = (h[35] as u32, h[36] as usize);
    let (l_ref, l_step, l_last, l_bits) = (be(37, 4)?, h[41] as usize, be(42, 4)?, *h.get(46)? as usize);
    let (order, extra) = (*h.get(47)? as usize, *h.get(48)? as usize);
    if !(1..=2).contains(&order) || !(1..=4).contains(&extra) || groups == 0 || groups > NX * NY {
        return None;
    }

    let first: Vec<i64> = (0..order).map(|k| Some(signed(d.get(k * extra..(k + 1) * extra)?))).collect::<Option<_>>()?;
    let least = signed(d.get(order * extra..(order + 1) * extra)?);
    let mut r = Bits { b: d, at: (order + 1) * extra * 8 };
    let mut row = |n: usize| -> Option<Vec<u32>> {
        let v = (0..groups).map(|_| r.take(n)).collect();
        r.align();
        v
    };
    let (refs, widths, lens) = (row(nbits)?, row(w_bits)?, row(l_bits)?);
    let mut x: Vec<i64> = Vec::with_capacity(NX * NY);
    for g in 0..groups {
        let len = if g + 1 == groups { l_last } else { l_ref + l_step * lens[g] as usize };
        if x.len() + len > NX * NY {
            return None;
        }
        for _ in 0..len {
            x.push(refs[g] as i64 + r.take((w_ref + widths[g]) as usize)? as i64);
        }
    }
    if x.len() != NX * NY {
        return None;
    }
    x[..order].copy_from_slice(&first);
    for i in order..x.len() {
        x[i] += least + if order == 1 { x[i - 1] } else { 2 * x[i - 1] - x[i - 2] };
    }
    let (two, ten) = (2f64.powi(e as i32), 10f64.powi(-dec as i32));
    Some(x.into_iter().map(|v| ((base + v as f64 * two) * ten) as f32).collect())
}

/// Start and end of a field in a GFS file, from its index.
fn byte_range(idx: &str, field: &str, level: &str) -> Option<(u64, u64)> {
    let start = |l: &str| l.split(':').nth(1)?.parse::<u64>().ok();
    let mut lines = idx.lines();
    let want = format!(":{field}:{level}:");
    let a = start(lines.find(|l| l.contains(&want))?)?;
    let b = start(lines.next()?)?;
    (b > a && b - a < 2 << 20).then_some((a, b - 1))
}

/// The model run and forecast hour to use for a moment, given how many runs back to go.
/// A run starts every six hours and its files appear about four hours later.
fn run_for(t: i64, now: i64, back: i64) -> (i64, i64) {
    let six = 6 * 3600;
    let newest = (now - 4 * 3600).div_euclid(six) * six;
    let run = t.div_euclid(six).min(newest.div_euclid(six)) * six - back * six;
    (run, ((t - run) as f64 / 10_800.0).round() as i64 * 3)
}

fn load(level: WindLevel, t: i64) -> Result<WindField, FetchError> {
    let mut last = FetchError::BadData;
    for back in 0..3 {
        let (run, hour) = run_for(t, crate::fsutil::now_secs(), back);
        let d = chrono::DateTime::from_timestamp(run, 0).ok_or(FetchError::BadData)?;
        let url = format!("https://noaa-gfs-bdp-pds.s3.amazonaws.com/gfs.{}/atmos/gfs.t{}z.pgrb2.1p00.f{hour:03}", d.format("%Y%m%d/%H"), d.format("%H"));
        let idx = match get_text(&format!("{url}.idx")) {
            Ok(t) => t,
            // Not published yet, so use the run before.
            Err(FetchError::Status(c)) if c < 500 => {
                last = FetchError::Status(c);
                continue;
            }
            Err(e) => return Err(e),
        };
        let field = |f: &str| {
            let r = byte_range(&idx, f, level.key()).ok_or(FetchError::BadData)?;
            decode_grib(&get_bytes(&url, Some(r), 2 << 20)?.0).ok_or(FetchError::BadData)
        };
        return Ok(WindField { u: field("UGRD")?, v: field("VGRD")?, valid: run + hour * 3600 });
    }
    Err(last)
}

type Fields = HashMap<(WindLevel, i64), Arc<WindField>>;

/// Wind fields loaded so far, by height and three-hour step.
#[derive(Default)]
pub struct Winds {
    fields: Mutex<Fields>,
    feed: crate::intel::SharedFeed<()>,
}

impl Winds {
    /// The field for a moment, loading it if needed. Gives the nearest one while it loads.
    pub fn get(self: &Arc<Self>, level: WindLevel, t: i64) -> Option<Arc<WindField>> {
        let step = (t as f64 / 10_800.0).round() as i64;
        let (hit, near) = {
            let f = self.fields.lock().ok()?;
            let near = f.iter().filter(|(k, _)| k.0 == level).min_by_key(|(k, _)| (k.1 - step).abs()).map(|x| x.1.clone());
            (f.contains_key(&(level, step)), near)
        };
        if !hit && claim(&self.feed, crate::fsutil::now_secs()) {
            let me = self.clone();
            std::thread::spawn(move || {
                let got = load(level, step * 10_800);
                if let (Ok(mut s), Ok(mut f)) = (me.feed.lock(), me.fields.lock()) {
                    s.loading = false;
                    match got {
                        Ok(w) => {
                            if f.len() >= 24 {
                                f.clear();
                            }
                            f.insert((level, step), Arc::new(w));
                            (s.error, s.next_try, s.at) = (None, 0, crate::fsutil::now_secs());
                        }
                        Err(e) => {
                            s.error = Some(e.text("NOAA"));
                            s.next_try = crate::fsutil::now_secs() + 120;
                        }
                    }
                }
            });
        }
        near
    }

    pub fn error(&self) -> Option<String> {
        self.feed.lock().ok()?.error.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_a_real_gfs_field() {
        // Eastward wind at 10 m, GFS run 2026-12-29 18:00 UTC, hour 3. The expected numbers come
        // from ECMWF's ecCodes reading the same file.
        let v = decode_grib(include_bytes!("../assets/intel/test-wind.grb2")).unwrap();
        assert_eq!(v.len(), 65160);
        for (i, want) in [(0, 7.94524), (4, 7.74524), (30000, -2.51476), (65159, -1.91476)] {
            assert!((v[i] - want).abs() < 1e-3, "{i}: {} is not {want}", v[i]);
        }
        let (lo, hi) = v.iter().fold((0f32, 0f32), |a, x| (a.0.min(*x), a.1.max(*x)));
        assert!((lo + 21.72476).abs() < 1e-3 && (hi - 24.92524).abs() < 1e-3);
    }

    #[test]
    fn bad_messages_are_refused() {
        let good = include_bytes!("../assets/intel/test-wind.grb2");
        assert!(decode_grib(b"").is_none() && decode_grib(b"<html>").is_none());
        // Cut short, and with bytes changed at many places: never a panic.
        for n in (0..good.len()).step_by(997) {
            assert!(decode_grib(&good[..n]).is_none());
        }
        for i in 0..400 {
            let mut b = good.to_vec();
            b[i] = !b[i];
            let _ = decode_grib(&b);
        }
    }

    #[test]
    fn index_ranges() {
        let idx = "1:0:d=x:UGRD:250 mb:3 hour fcst:\n2:100:d=x:VGRD:250 mb:3 hour fcst:\n3:250:d=x:ABSV:250 mb:3 hour fcst:";
        assert_eq!(byte_range(idx, "VGRD", "250 mb"), Some((100, 249)));
        assert_eq!(byte_range(idx, "VGRD", "850 mb"), None);
    }

    #[test]
    fn picks_a_run_that_is_out() {
        let h = 3600;
        // At 05:00 the 00:00 run is out. At 03:00 it isn't, so the evening run is used.
        assert_eq!(run_for(5 * h, 5 * h, 0), (0, 6));
        assert_eq!(run_for(24 * h + 3 * h, 24 * h + 3 * h, 0), (18 * h, 9));
        assert_eq!(run_for(9 * h, 24 * h, 0), (6 * h, 3));
        assert_eq!(run_for(9 * h, 24 * h, 1), (0, 9));
    }

    #[test]
    fn wind_is_interpolated_and_wraps() {
        let mut u = vec![0f32; NX * NY];
        (u[90 * NX + 359], u[90 * NX]) = (10.0, 20.0);
        let w = WindField { u, v: vec![0.0; NX * NY], valid: 0 };
        assert!((w.at(0.0, -0.5).0 - 15.0).abs() < 1e-3);
        assert!((w.at(0.0, 0.0).0 - 20.0).abs() < 1e-3);
        let _ = (w.at(90.0, 180.0), w.at(-90.0, -180.0));
    }
}
