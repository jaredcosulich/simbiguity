//! WebAssembly browser bridge for `simbiguity-weather`.
//!
//! Exposes three flat evaluation entry points (`weather_parcel_eval`,
//! `weather_night_eval`, `weather_jar_eval`) that write their outputs into a
//! reusable `f64` buffer read by JavaScript via a `Float64Array` view over
//! linear memory (`site/js/engines/weather.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

pub mod eval;

use alloc::string::String;
use alloc::vec::Vec;

/// Reusable flat `f64` output buffer read by JS via `weather_out_ptr`.
static mut OUT_F64: Vec<f64> = Vec::new();
/// Last error message bytes read by JS via `weather_last_error_ptr`.
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

fn weather_error_str(err: &simbiguity_weather::WeatherError) -> &'static str {
    use simbiguity_weather::WeatherError;
    match err {
        WeatherError::InvalidParameter(_) => "invalid weather parameter",
        WeatherError::EmptyScript => "empty weather script",
        WeatherError::ScriptOutOfOrder(_) => "weather script keyframes out of order",
    }
}

unsafe fn fail(msg: impl Into<String>) -> u32 {
    LAST_ERR = msg.into();
    OUT_F64.clear();
    0
}

/// Bridge ABI version checked by `site/js/engines/weather.js` on load.
#[no_mangle]
pub extern "C" fn weather_abi_version() -> u32 {
    1
}

/// Pointer to the flat `f64` output buffer from the most recent evaluation.
#[no_mangle]
pub unsafe extern "C" fn weather_out_ptr() -> *const f64 {
    OUT_F64.as_ptr()
}

/// Number of `f64` values currently stored in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn weather_out_len() -> usize {
    OUT_F64.len()
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn weather_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn weather_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Evaluates a rising surface air parcel through an atmospheric sounding:
/// exact and Espy LCL, LFC, equilibrium level (cloud top), CAPE, CIN, and the
/// full vertical temperature/buoyancy profile.
///
/// Returns `1` on success, `0` on failure (check `weather_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn weather_parcel_eval(
    surface_temp_c: f64,
    surface_dew_point_c: f64,
    env_lapse_k_per_km: f64,
    cap_altitude_m: f64,
    cap_strength_c: f64,
    tropopause_m: f64,
) -> u32 {
    clear_err();
    match eval::eval_parcel(
        surface_temp_c,
        surface_dew_point_c,
        env_lapse_k_per_km,
        cap_altitude_m,
        cap_strength_c,
        tropopause_m,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(weather_error_str(&e)),
    }
}

/// Evaluates a nocturnal surface energy-balance night: cooling grass and air,
/// dew or frost accumulation, radiation-fog liquid water content, and
/// horizontal visibility through the night.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn weather_night_eval(
    initial_surface_c: f64,
    initial_air_c: f64,
    dew_point_c: f64,
    net_longwave: f64,
    cloud_cover: f64,
    wind_speed: f64,
    hours: f64,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_night(
        initial_surface_c,
        initial_air_c,
        dew_point_c,
        net_longwave,
        cloud_cover,
        wind_speed,
        hours,
        seed,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(weather_error_str(&e)),
    }
}

/// Evaluates the sealed-jar water cycle: evaporation by Magnus vapour pressure,
/// approach to saturation, and condensation onto a cooler lid.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn weather_jar_eval(
    water_temp_c: f64,
    air_temp_c: f64,
    lid_temp_c: f64,
    initial_rh: f64,
    minutes: f64,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_jar(
        water_temp_c,
        air_temp_c,
        lid_temp_c,
        initial_rh,
        minutes,
        seed,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(weather_error_str(&e)),
    }
}
