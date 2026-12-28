//! WebAssembly browser bridge for `simbiguity-sky`.
//!
//! Exports a flat C ABI (`sky_*`) with zero external dependencies, consumed by
//! `site/js/engines/sky.js` and the interactive Tides demo.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

use simbiguity_sky::coords::{
    apparent_sidereal_time, ecliptic_to_equatorial, julian_centuries, mean_obliquity, nutation,
    wrap_180,
};
use simbiguity_sky::moon::{moon_ecliptic, sun_ecliptic};
use simbiguity_sky::tides::{
    boston_station, constituent_period_hours, equilibrium_components_jd, high_low_in_range,
    julian_day_to_utc, mean_lunar_equilibrium_amplitude, mean_solar_equilibrium_amplitude,
    next_high_low, pensacola_station, predict_jd, san_francisco_station, ConstituentId, PortTides,
    TideExtremumKind,
};
use simbiguity_sky::{night_sky, Place, SkyError, UtcDateTime};

mod determinism;

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut LAST_ERROR: String = String::new();

fn write_sky_error(out: &mut String, err: &SkyError) {
    out.clear();
    match err {
        SkyError::InvalidDate(what) => {
            out.push_str("invalid date or time: ");
            out.push_str(what);
        }
        SkyError::InvalidPlace(what) => {
            out.push_str("invalid place: ");
            out.push_str(what);
        }
        SkyError::InvalidParameter(what) => {
            out.push_str("invalid parameter: ");
            out.push_str(what);
        }
        SkyError::InvalidCatalog(_) => {
            out.push_str("unreadable star catalogue");
        }
    }
}

fn set_error(err: SkyError) -> i32 {
    unsafe {
        write_sky_error(&mut LAST_ERROR, &err);
    }
    -1
}

fn set_error_msg(msg: &str) -> i32 {
    unsafe {
        LAST_ERROR.clear();
        LAST_ERROR.push_str(msg);
    }
    -1
}

fn write_out_buf(out: Vec<f64>) -> i32 {
    let len = out.len() as i32;
    unsafe {
        OUT_BUF = out;
    }
    len
}

fn station_by_index(station_idx: u32) -> Result<PortTides, SkyError> {
    match station_idx {
        0 => Ok(boston_station()),
        1 => Ok(pensacola_station()),
        2 => Ok(san_francisco_station()),
        _ => Err(SkyError::InvalidParameter("unknown station index (0..=2)")),
    }
}

fn constituent_index(id: ConstituentId) -> f64 {
    use ConstituentId::*;
    match id {
        M2 => 0.0,
        S2 => 1.0,
        N2 => 2.0,
        K2 => 3.0,
        K1 => 4.0,
        O1 => 5.0,
        P1 => 6.0,
        Q1 => 7.0,
        Nu2 => 8.0,
        L2 => 9.0,
        TwoN2 => 10.0,
        Mu2 => 11.0,
        T2 => 12.0,
        J1 => 13.0,
        OO1 => 14.0,
        S1 => 15.0,
        M4 => 16.0,
        M6 => 17.0,
        S4 => 18.0,
        MS4 => 19.0,
        Mf => 20.0,
        Mm => 21.0,
        Ssa => 22.0,
        Sa => 23.0,
    }
}

/// Browser ABI version spoken by this bridge (`sky_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn sky_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn sky_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn sky_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Pointer to the most recent output `f64` buffer written by a sky call.
#[no_mangle]
pub unsafe extern "C" fn sky_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn sky_out_len() -> usize {
    OUT_BUF.len()
}

/// Computes equilibrium tide components and lunar/solar zenith geometry at a
/// UTC date/time and geographic `(lat_deg, lon_deg)`.
#[no_mangle]
pub extern "C" fn sky_tides_equilibrium(
    year: i32,
    month: u32,
    day: u32,
    hours: f64,
    lat_deg: f64,
    lon_deg: f64,
) -> i32 {
    let dt = match UtcDateTime::new(year, month, day, hours) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let place = match Place::new(lat_deg, lon_deg) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let jd = match dt.julian_day() {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let eq = equilibrium_components_jd(jd, &place);
    write_out_buf(vec![
        eq.total_m,
        eq.lunar_m,
        eq.solar_m,
        eq.lunar_zenith_deg,
        eq.solar_zenith_deg,
        eq.elongation_deg,
        eq.moon_distance_km,
        mean_lunar_equilibrium_amplitude(),
        mean_solar_equilibrium_amplitude(),
    ])
}

/// Samples the equilibrium tidal bulge around all longitudes at `lat_deg`
/// alongside the equatorial reference bulge, plus sub-lunar and sub-solar
/// longitudes and declinations for orbital diagrams.
#[no_mangle]
pub extern "C" fn sky_tides_equilibrium_bulge_ring(
    year: i32,
    month: u32,
    day: u32,
    hours: f64,
    lat_deg: f64,
    samples: u32,
) -> i32 {
    let dt = match UtcDateTime::new(year, month, day, hours) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    if !(lat_deg.is_finite() && (-90.0..=90.0).contains(&lat_deg)) {
        return set_error(SkyError::InvalidPlace("latitude must be -90..=90"));
    }
    let n = samples.clamp(12, 360) as usize;
    let jd = match dt.julian_day() {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };

    let t = julian_centuries(jd);
    let (dpsi, deps) = nutation(t);
    let eps = mean_obliquity(t) + deps;
    let ast = apparent_sidereal_time(jd, dpsi, eps);

    let moon = moon_ecliptic(jd);
    let moon_lon_app = moon.longitude + dpsi;
    let moon_eq = ecliptic_to_equatorial(moon_lon_app, moon.latitude, eps);
    let (sun_lon, _) = sun_ecliptic(jd);
    let sun_eq = ecliptic_to_equatorial(sun_lon, 0.0, eps);

    let moon_sub_lon = wrap_180(moon_eq.right_ascension - ast);
    let sun_sub_lon = wrap_180(sun_eq.right_ascension - ast);
    let mut elongation = (moon_lon_app - sun_lon) % 360.0;
    if elongation < 0.0 {
        elongation += 360.0;
    }

    let mut eq_hi = f64::NEG_INFINITY;
    let mut eq_lo = f64::INFINITY;
    let mut lat_hi = f64::NEG_INFINITY;
    let mut lat_lo = f64::INFINITY;

    let mut ring = Vec::with_capacity(n * 5);
    for i in 0..n {
        let lon = -180.0 + (360.0 * (i as f64) / (n as f64));
        let p_lat = match Place::new(lat_deg, lon) {
            Ok(p) => p,
            Err(e) => return set_error(e),
        };
        let p_eq = match Place::new(0.0, lon) {
            Ok(p) => p,
            Err(e) => return set_error(e),
        };
        let c_lat = equilibrium_components_jd(jd, &p_lat);
        let c_eq = equilibrium_components_jd(jd, &p_eq);
        if c_eq.total_m > eq_hi {
            eq_hi = c_eq.total_m;
        }
        if c_eq.total_m < eq_lo {
            eq_lo = c_eq.total_m;
        }
        if c_lat.total_m > lat_hi {
            lat_hi = c_lat.total_m;
        }
        if c_lat.total_m < lat_lo {
            lat_lo = c_lat.total_m;
        }
        ring.push(lon);
        ring.push(c_lat.lunar_m);
        ring.push(c_lat.solar_m);
        ring.push(c_lat.total_m);
        ring.push(c_eq.total_m);
    }

    let mut out = Vec::with_capacity(9 + ring.len());
    out.push(elongation);
    out.push(moon_sub_lon);
    out.push(sun_sub_lon);
    out.push(moon_eq.declination);
    out.push(sun_eq.declination);
    out.push(moon.distance_km);
    out.push(eq_hi - eq_lo);
    out.push(lat_hi - lat_lo);
    out.push(n as f64);
    out.extend_from_slice(&ring);
    write_out_buf(out)
}

/// Evaluates harmonic tide predictions, high/low turning points, and daily
/// lunar elongation for one bundled NOAA station (`0 = Boston`,
/// `1 = Pensacola`, `2 = San Francisco`) starting at `year-month-day 00:00 UTC`.
///
/// `cursor_hours` is the current scrub offset (hours after start) at which
/// instant height, equilibrium components and next high/low are queried.
#[no_mangle]
pub extern "C" fn sky_tides_station_predict(
    station_idx: u32,
    year: i32,
    month: u32,
    day: u32,
    cursor_hours: f64,
    span_hours: f64,
    step_hours: f64,
) -> i32 {
    let station = match station_by_index(station_idx) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };
    let start = match UtcDateTime::new(year, month, day, 0.0) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    if !(cursor_hours.is_finite() && cursor_hours >= 0.0) {
        return set_error_msg("cursor_hours must be finite and non-negative");
    }
    if !(span_hours.is_finite() && span_hours > 0.0 && span_hours <= 24.0 * 62.0) {
        return set_error_msg("span_hours must be in (0, 1488]");
    }
    if !(step_hours.is_finite() && (0.1..=24.0).contains(&step_hours)) {
        return set_error_msg("step_hours must be in [0.1, 24]");
    }

    let jd0 = match start.julian_day() {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let jd_cur = jd0 + cursor_hours / 24.0;
    let cur_dt = match julian_day_to_utc(jd_cur) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let cur_height = predict_jd(&station, jd_cur);
    let cur_eq = equilibrium_components_jd(jd_cur, &station.place);
    let next = match next_high_low(&station, &cur_dt) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let extrema = match high_low_in_range(&station, &start, span_hours) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };

    let n_samples = ((span_hours / step_hours) as usize).min(2000) + 1;
    let n_days = ((span_hours / 24.0) as usize).min(62) + 1;

    let mut out = Vec::with_capacity(15 + n_samples * 2 + extrema.len() * 3 + n_days * 2);
    out.push(cur_height);
    out.push(station.datum_offset_m);
    out.push(station.form_number());
    out.push(station.place.latitude());
    out.push(station.place.longitude());
    out.push(cur_eq.elongation_deg);
    out.push(cur_eq.lunar_m);
    out.push(cur_eq.solar_m);
    out.push((next.next_high.julian_day - jd0) * 24.0);
    out.push(next.next_high.height_m);
    out.push((next.next_low.julian_day - jd0) * 24.0);
    out.push(next.next_low.height_m);

    out.push(n_samples as f64);
    for i in 0..n_samples {
        let h = ((i as f64) * step_hours).min(span_hours);
        out.push(h);
        out.push(predict_jd(&station, jd0 + h / 24.0));
    }

    out.push(extrema.len() as f64);
    for e in &extrema {
        out.push(if e.kind == TideExtremumKind::High {
            1.0
        } else {
            0.0
        });
        out.push((e.julian_day - jd0) * 24.0);
        out.push(e.height_m);
    }

    out.push(n_days as f64);
    for d in 0..n_days {
        let h = ((d as f64) * 24.0).min(span_hours);
        let eq_d = equilibrium_components_jd(jd0 + h / 24.0, &station.place);
        out.push(h);
        out.push(eq_d.elongation_deg);
    }

    write_out_buf(out)
}

/// Returns the harmonic constituent table for bundled station `station_idx`:
/// `[count, (constituent_id, period_hours, amplitude_m, phase_deg) * count]`.
#[no_mangle]
pub extern "C" fn sky_tides_station_constituents(station_idx: u32) -> i32 {
    let station = match station_by_index(station_idx) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };
    let mut out = Vec::with_capacity(1 + station.constituents.len() * 4);
    out.push(station.constituents.len() as f64);
    for c in &station.constituents {
        out.push(constituent_index(c.id));
        out.push(constituent_period_hours(c.id));
        out.push(c.amplitude_m);
        out.push(c.phase_deg);
    }
    write_out_buf(out)
}

/// Evaluates the Krisciunas–Schaefer night sky and moonlight at UTC date/time
/// and geographic coordinates `(lat_deg, lon_deg)`.
///
/// Writes 10 `f64` values into `OUT_BUF`:
/// `[moon_alt_deg, moon_az_deg, illuminated_fraction, phase_angle_deg,
/// moon_lux, moon_lux_horizontal, glow_lux, horizontal_lux, color_temp_k,
/// sun_elevation_deg]`.
#[no_mangle]
pub extern "C" fn sky_night_sky(
    year: i32,
    month: u32,
    day: u32,
    hour_utc: f64,
    lat_deg: f64,
    lon_deg: f64,
) -> i32 {
    let when = match UtcDateTime::new(year, month, day, hour_utc) {
        Ok(w) => w,
        Err(e) => return set_error(e),
    };
    let place = match Place::new(lat_deg, lon_deg) {
        Ok(p) => p,
        Err(e) => return set_error(e),
    };
    let ns = match night_sky(&when, &place) {
        Ok(ns) => ns,
        Err(e) => return set_error(e),
    };
    write_out_buf(vec![
        ns.moon.apparent_altitude,
        ns.moon.azimuth,
        ns.moon.phase.illuminated_fraction,
        ns.moon.phase.phase_angle,
        ns.moonlight.lux,
        ns.moonlight.lux_horizontal,
        ns.glow_lux,
        ns.horizontal_lux(),
        ns.moonlight.color_temperature,
        ns.sun_elevation,
    ])
}

/// Runs a deterministic tides and night-sky probe for `(scenario, seed,
/// steps)` and returns its 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn sky_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Re-runs the deterministic sky probe for `steps + k` steps twice and returns
/// the fingerprint when both runs match bit-for-bit, or `0` on mismatch.
#[no_mangle]
pub extern "C" fn sky_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns a 64-bit FNV-1a fingerprint of the current `OUT_BUF` output buffer,
/// falling back to a default determinism probe when the buffer is empty.
#[no_mangle]
pub extern "C" fn sky_fingerprint() -> u64 {
    // SAFETY: WASM is single-threaded; reads the bridge output buffer only.
    let slice: &[f64] = unsafe { OUT_BUF.as_slice() };
    if slice.is_empty() {
        return determinism::probe(0, 1, 1);
    }
    let mut fp = simbiguity_core::Fingerprint::new();
    fp.usize(slice.len());
    fp.f64s(slice);
    fp.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serialises unit tests that share the single-threaded WASM `OUT_BUF` /
    /// `LAST_ERROR` statics when `cargo test` runs them in parallel on native.
    static ABI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The ABI version export reports version 1 and equilibrium calls populate
    /// the output buffer with finite lunar, solar and total heights.
    #[test]
    fn sky_tides_equilibrium_writes_valid_buffer() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(sky_abi_version(), 1);
        let len = sky_tides_equilibrium(2025, 3, 14, 12.0, 0.0, 0.0);
        assert_eq!(len, 9);
        unsafe {
            assert_eq!(sky_out_len(), 9);
            let slice = core::slice::from_raw_parts(sky_out_ptr(), sky_out_len());
            assert!((slice[0] - (slice[1] + slice[2])).abs() < 1e-12);
            assert!((slice[7] - 0.357).abs() < 0.005);
            assert!((slice[8] / slice[7] - 0.459).abs() < 0.01);
        }
    }

    /// Bulge-ring sampling returns the requested longitude count and reports
    /// larger equatorial range than high-latitude range near an equatorial moon.
    #[test]
    fn sky_tides_bulge_ring_reports_equator_vs_high_latitude() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let len = sky_tides_equilibrium_bulge_ring(2025, 3, 14, 12.0, 65.0, 72);
        assert_eq!(len, 9 + 72 * 5);
        unsafe {
            let slice = core::slice::from_raw_parts(sky_out_ptr(), sky_out_len());
            let eq_range = slice[6];
            let lat_range = slice[7];
            assert!(eq_range > 3.0 * lat_range);
        }
    }

    /// Station prediction returns curves, extrema and constituent tables for
    /// all three bundled NOAA stations and rejects invalid indices cleanly.
    #[test]
    fn sky_tides_station_predict_and_constituents_cover_all_stations() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for idx in 0..=2 {
            let len = sky_tides_station_predict(idx, 2025, 7, 1, 12.0, 72.0, 1.0);
            assert!(len > 150, "station {idx} buffer too short: {len}");
            let clen = sky_tides_station_constituents(idx);
            assert!(clen > 10, "station {idx} constituents too short: {clen}");
        }
        assert_eq!(sky_tides_station_predict(9, 2025, 7, 1, 0.0, 24.0, 1.0), -1);
        unsafe {
            assert!(sky_last_error_len() > 0);
        }
    }

    /// Night-sky export returns 10 Krisciunas–Schaefer moonlight values for a
    /// valid Smoky Mountains midnight and rejects invalid dates or places.
    #[test]
    fn sky_night_sky_writes_ten_values_and_validates() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let len = sky_night_sky(2025, 6, 12, 3.5, 35.65, -83.53);
        assert_eq!(len, 10);
        unsafe {
            assert_eq!(sky_out_len(), 10);
            let slice = core::slice::from_raw_parts(sky_out_ptr(), sky_out_len());
            assert!(
                slice[2] > 0.9 && slice[2] <= 1.0,
                "illuminated fraction {}",
                slice[2]
            );
            assert!(
                slice[7] > 0.01 && slice[7] < 0.5,
                "horizontal lux {}",
                slice[7]
            );
            assert!(
                slice[8] > 3000.0 && slice[8] < 6000.0,
                "color temp {}",
                slice[8]
            );
            assert!(slice[9] < -10.0, "sun below horizon {}", slice[9]);
        }
        assert_eq!(sky_night_sky(2025, 13, 1, 0.0, 35.65, -83.53), -1);
        assert_eq!(sky_night_sky(2025, 6, 12, 3.5, 95.0, -83.53), -1);
    }
}
