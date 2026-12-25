//! JSON readout formatting and packed cutaway profile buffers for
//! `simbiguity-ice-wasm`.

use std::fmt::Write;
use std::string::String;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_ice::{
    anderson_1961_thickness_cm, free_drift_wind_factor, gold_safe_load_kg, lebedev_thickness_cm,
    stefan_thickness_from_fdd, IceColumn, IcePack, LoadClass, GOLD_FAILURE_A, GOLD_RECOMMENDED_A,
    SAFETY_DISCLAIMER, SECONDS_PER_DAY,
};

use crate::presets::PresetKind;

/// Packs the vertical water column profile into `[depth_m, temp_c, salinity_psu, density_kg_m3]`
/// quadruples for `ice_profile_ptr` / `ice_profile_len`.
#[inline(never)]
pub(crate) fn pack_profile_floats(col: &IceColumn, out: &mut Vec<f32>) {
    out.clear();
    let s = col.state();
    let n = s.temp_c.len();
    out.reserve(n * 4);
    for i in 0..n {
        let depth = (i as f64 + 0.5) * s.dz_m;
        out.push(depth as f32);
        out.push(s.temp_c[i] as f32);
        out.push(s.salinity_psu[i] as f32);
        out.push(s.layer_density(i) as f32);
    }
}

/// Formats all physical readouts and the vertical column profile into `out` as JSON.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn format_readouts(
    kind: PresetKind,
    col: &IceColumn,
    pack: &IcePack,
    air_temp_c: f64,
    wind_m_s: f64,
    snowfall_m_per_day: f64,
    salinity_psu: f64,
    active_load: u32,
    is_polar: bool,
    out: &mut String,
) {
    out.clear();
    let s = col.state();
    let ps = pack.state();

    let days = s.elapsed_s / SECONDS_PER_DAY;
    let total_cm = s.total_ice_m() * 100.0;
    let black_cm = s.black_ice_m * 100.0;
    let snow_ice_cm = s.snow_ice_m * 100.0;
    let eff_cm = s.effective_bearing_cm();
    let snow_cm = s.snow_depth_m * 100.0;
    let snow_eq_m = s.snow_equivalent_ice_m();
    let fb_cm = s.freeboard_m() * 100.0;
    let flood_thresh_cm = s.flooding_threshold_m() * 100.0;
    let fdd = s.freezing_degree_days;

    let stefan_cm = stefan_thickness_from_fdd(fdd) * 100.0;
    let anderson_cm = anderson_1961_thickness_cm(fdd);
    let lebedev_cm = lebedev_thickness_cm(fdd);

    let safe_kg = gold_safe_load_kg(s.black_ice_m, s.snow_ice_m, GOLD_RECOMMENDED_A);
    let fail_kg = gold_safe_load_kg(s.black_ice_m, s.snow_ice_m, GOLD_FAILURE_A);
    let load_class = s.load_class();
    let walker_safe = safe_kg >= LoadClass::Person.reference_mass_kg();
    let sled_safe = safe_kg >= LoadClass::Snowmobile.reference_mass_kg();
    let car_safe = safe_kg >= LoadClass::Car.reference_mass_kg();
    let truck_safe = safe_kg >= LoadClass::LightTruck.reference_mass_kg();

    let brine_ppt = s.brine_volume_ppt();
    let permeable = s.is_brine_permeable();
    let pp = pack.params();
    let drift_ratio = free_drift_wind_factor(pp.rho_air, pp.c_air, pp.rho_water, pp.c_water);

    let _ = write!(
        out,
        concat!(
            "{{\"preset\":\"{}\",\"isPolar\":{},\"days\":{:.2},\"airTempC\":{:.1},",
            "\"windMS\":{:.1},\"snowfallCmDay\":{:.2},\"salinityPsu\":{:.1},\"activeLoad\":{},",
            "\"totalIceCm\":{:.2},\"blackIceCm\":{:.2},\"snowIceCm\":{:.2},\"effectiveIceCm\":{:.2},",
            "\"snowDepthCm\":{:.2},\"snowEquivIceM\":{:.2},\"freeboardCm\":{:.2},",
            "\"floodThresholdCm\":{:.2},\"flooded\":{},",
            "\"fdd\":{:.1},\"stefanCm\":{:.2},\"andersonCm\":{:.2},\"lebedevCm\":{:.2},",
            "\"freezingPointC\":{:.3},\"surfaceTempC\":{:.2},\"bedTempC\":{:.2},",
            "\"tempSpreadC\":{:.2},\"turnoverEvents\":{},",
            "\"iceSalinityPsu\":{:.2},\"brineVolumePpt\":{:.2},\"brinePermeable\":{},",
            "\"brineRejectedGM2\":{:.1},",
            "\"goldSafeKg\":{:.0},\"goldFailureKg\":{:.0},\"loadClass\":\"{}\",",
            "\"walkerSafe\":{},\"snowmobileSafe\":{},\"carSafe\":{},\"truckSafe\":{},",
            "\"disclaimer\":\"{}\",",
            "\"openWaterPct\":{:.1},\"maxRidgeM\":{:.2},\"meanPackThickM\":{:.2},",
            "\"driftRatioPct\":{:.2},\"depthM\":{:.1},\"profile\":["
        ),
        kind.slug(),
        is_polar,
        days,
        air_temp_c,
        wind_m_s,
        snowfall_m_per_day * 100.0,
        salinity_psu,
        active_load,
        total_cm,
        black_cm,
        snow_ice_cm,
        eff_cm,
        snow_cm,
        snow_eq_m,
        fb_cm,
        flood_thresh_cm,
        s.flooded,
        fdd,
        stefan_cm,
        anderson_cm,
        lebedev_cm,
        s.surface_freezing_point_c(),
        s.surface_water_temp_c(),
        s.bed_temp_c(),
        s.temp_spread_c(),
        s.turnover_events,
        s.ice_salinity_psu,
        brine_ppt,
        permeable,
        s.brine_rejected_g_m2,
        safe_kg,
        fail_kg,
        load_class.label(),
        walker_safe,
        sled_safe,
        car_safe,
        truck_safe,
        SAFETY_DISCLAIMER,
        ps.open_water_fraction() * 100.0,
        ps.max_ridge_thickness_m(),
        ps.mean_thickness_m(),
        drift_ratio * 100.0,
        s.depth_m,
    );

    for i in 0..s.temp_c.len() {
        if i > 0 {
            out.push(',');
        }
        let z = (i as f64 + 0.5) * s.dz_m;
        let _ = write!(
            out,
            "[{:.2},{:.2},{:.2},{:.2}]",
            z,
            s.temp_c[i],
            s.salinity_psu[i],
            s.layer_density(i),
        );
    }
    out.push_str("]}");
}
