//! Pure evaluation kernels for the `simbiguity-weather-wasm` browser bridge.
//!
//! Each function populates a flat `Vec<f64>` matching the decoding layout in
//! `site/js/engines/weather.js` so native unit tests and WebAssembly share the
//! exact same numerical code.

use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_weather::moist::STANDARD_PRESSURE_HPA;
use simbiguity_weather::{
    dry_lapse_rate, lifting_condensation_level, moist_lapse_rate, relative_humidity,
    saturation_vapour_pressure, ClosedJar, ClosedJarConfig, NightSurface, NightSurfaceConfig,
    Parcel, ParcelResult, Sounding, WeatherError,
};

fn clamp_range(x: f64, lo: f64, hi: f64) -> f64 {
    if !x.is_finite() || x <= lo {
        lo
    } else if x >= hi {
        hi
    } else {
        x
    }
}

/// Builds the interactive atmospheric sounding and lifts a surface parcel
/// through it, returning both the [`Sounding`] and [`ParcelResult`].
pub fn compute_parcel_lift(
    surface_temp_c: f64,
    surface_dew_point_c: f64,
    env_lapse_k_per_km: f64,
    cap_altitude_m: f64,
    cap_strength_c: f64,
    tropopause_m: f64,
) -> Result<(Sounding, ParcelResult), WeatherError> {
    let t_s = clamp_range(surface_temp_c, -20.0, 45.0);
    let td_s = clamp_range(surface_dew_point_c, -35.0, t_s);
    let lapse_km = clamp_range(env_lapse_k_per_km, 0.0, 9.8);
    let lapse_m = lapse_km * 1e-3;
    let trop_m = clamp_range(tropopause_m, 4_000.0, 15_000.0);
    let cap_str = clamp_range(cap_strength_c, 0.0, 10.0);
    let cap_z = clamp_range(cap_altitude_m, 1_500.0, trop_m);

    let lcl_est = lifting_condensation_level(t_s, td_s);
    let top_m = (trop_m + 2_500.0).min(16_000.0);
    let use_mixed_bl = lapse_km > 3.0;
    let bl_top = if use_mixed_bl {
        lcl_est.min(1_800.0)
    } else {
        0.0
    };
    let cap_depth = 450.0;
    let has_cap = cap_str > 0.05 && cap_altitude_m > 0.0;

    let sounding = Sounding::from_sampler(top_m, 64, STANDARD_PRESSURE_HPA, |z| {
        let t = if z <= bl_top && bl_top > 1.0 {
            t_s - 0.0095 * z
        } else {
            let t_bl = t_s - 0.0095 * bl_top;
            let z_above_bl = (z - bl_top).max(0.0);
            if !has_cap {
                let dz = z_above_bl.min((trop_m - bl_top).max(0.0));
                t_bl - lapse_m * dz
            } else if z <= cap_z {
                t_bl - lapse_m * z_above_bl
            } else {
                let t_at_cap = t_bl - lapse_m * (cap_z - bl_top).max(0.0);
                if z <= cap_z + cap_depth {
                    let frac = (z - cap_z) / cap_depth;
                    t_at_cap + cap_str * frac
                } else {
                    let post_lapse = lapse_m.min(0.0056);
                    let dz_post =
                        (z - (cap_z + cap_depth)).min((trop_m - (cap_z + cap_depth)).max(0.0));
                    (t_at_cap + cap_str) - post_lapse * dz_post
                }
            }
        };
        let t = clamp_range(t, -95.0, 55.0);
        let spread0 = (t_s - td_s).max(0.0);
        let td = if z <= bl_top && bl_top > 1.0 {
            td_s - 0.0018 * z
        } else if has_cap && z > cap_z {
            t - (spread0 + 8.0)
        } else {
            t - (spread0 + 0.0014 * z)
        };
        (t, clamp_range(td, -105.0, t))
    })?;

    let parcel = Parcel::surface(t_s, td_s)?;
    let res = parcel.lift(&sounding);
    Ok((sounding, res))
}

/// Evaluates a lifted surface parcel through an interactive atmospheric
/// sounding and packs the summary plus vertical profile into `out`.
pub fn eval_parcel(
    surface_temp_c: f64,
    surface_dew_point_c: f64,
    env_lapse_k_per_km: f64,
    cap_altitude_m: f64,
    cap_strength_c: f64,
    tropopause_m: f64,
    out: &mut Vec<f64>,
) -> Result<(), WeatherError> {
    out.clear();
    let t_s = clamp_range(surface_temp_c, -20.0, 45.0);
    let td_s = clamp_range(surface_dew_point_c, -35.0, t_s);
    let (sounding, res) = compute_parcel_lift(
        surface_temp_c,
        surface_dew_point_c,
        env_lapse_k_per_km,
        cap_altitude_m,
        cap_strength_c,
        tropopause_m,
    )?;
    let p_lcl = sounding.pressure_at(res.lcl_m);
    let moist_at_lcl_km = moist_lapse_rate(res.lcl_temp_c, p_lcl) * 1000.0;
    let sfc_rh = relative_humidity(t_s, td_s);

    // Header (13 floats).
    out.push(res.lcl_m);
    out.push(res.espy_lcl_m);
    out.push(res.lcl_temp_c);
    out.push(res.lfc_m.unwrap_or(-1.0));
    out.push(res.equilibrium_level_m.unwrap_or(-1.0));
    out.push(res.cape_j_per_kg);
    out.push(res.cin_j_per_kg);
    out.push(res.max_updraft_m_s);
    out.push(dry_lapse_rate() * 1000.0);
    out.push(moist_at_lcl_km);
    out.push(sfc_rh);
    out.push(sounding.top_altitude_m());
    out.push(res.profile.len() as f64);

    for pt in &res.profile {
        let env_td = sounding.dew_point_at(pt.altitude_m);
        out.push(pt.altitude_m);
        out.push(pt.pressure_hpa);
        out.push(pt.parcel_temp_c);
        out.push(pt.env_temp_c);
        out.push(env_td);
        out.push(pt.buoyancy_m_s2);
        out.push(if pt.saturated { 1.0 } else { 0.0 });
    }
    Ok(())
}

/// Evaluates a nocturnal surface cooling, dew/frost and radiation-fog run and
/// packs the final summary plus time series into `out`.
#[allow(clippy::too_many_arguments)]
pub fn eval_night(
    initial_surface_c: f64,
    initial_air_c: f64,
    dew_point_c: f64,
    net_longwave: f64,
    cloud_cover: f64,
    wind_speed: f64,
    hours: f64,
    seed: u32,
    out: &mut Vec<f64>,
) -> Result<(), WeatherError> {
    out.clear();
    let t_air = clamp_range(initial_air_c, -25.0, 35.0);
    let t_surf = clamp_range(initial_surface_c, -25.0, 35.0);
    let td = clamp_range(dew_point_c, -35.0, t_air);
    let lw = clamp_range(net_longwave, 0.0, 140.0);
    let cloud = clamp_range(cloud_cover, 0.0, 1.0);
    let wind = clamp_range(wind_speed, 0.0, 12.0);
    let total_h = clamp_range(hours, 1.0, 16.0);

    let cfg = NightSurfaceConfig {
        initial_surface_temp_c: t_surf,
        initial_air_temp_c: t_air,
        initial_dew_point_c: td,
        net_longwave_w_per_m2: lw,
        cloud_cover: cloud,
        wind_speed_m_s: wind,
        ..NightSurfaceConfig::CLEAR_CALM_NIGHT
    };
    let mut sim = NightSurface::new(cfg, u64::from(seed))?;

    let steps = 60usize;
    let dt_s = (total_h * 3600.0) / steps as f64;
    let mut series = Vec::with_capacity((steps + 1) * 8);
    let mut dew_onset_h = -1.0;
    let mut fog_onset_h = -1.0;

    let push_sample = |s: &simbiguity_weather::NightSurfaceState, buf: &mut Vec<f64>| {
        buf.push(s.elapsed_s / 3600.0);
        buf.push(s.surface_temp_c);
        buf.push(s.air_temp_c);
        buf.push(s.dew_point_c);
        buf.push(s.dew_mm);
        buf.push(s.frost_mm);
        buf.push(s.fog_lwc_g_per_m3);
        buf.push(s.visibility_m);
    };

    push_sample(sim.state(), &mut series);
    for _ in 0..steps {
        sim.step(Seconds(dt_s));
        let st = sim.state();
        if dew_onset_h < 0.0 && (st.dew_mm > 1e-4 || st.frost_mm > 1e-4) {
            dew_onset_h = st.elapsed_s / 3600.0;
        }
        if fog_onset_h < 0.0 && st.visibility_m < 1_000.0 {
            fog_onset_h = st.elapsed_s / 3600.0;
        }
        push_sample(st, &mut series);
    }

    let fin = sim.state();
    // Header (11 floats).
    out.push(fin.surface_temp_c);
    out.push(fin.air_temp_c);
    out.push(fin.dew_point_c);
    out.push(fin.relative_humidity);
    out.push(fin.dew_mm);
    out.push(fin.frost_mm);
    out.push(fin.fog_lwc_g_per_m3);
    out.push(fin.visibility_m);
    out.push(dew_onset_h);
    out.push(fog_onset_h);
    out.push((steps + 1) as f64);

    out.extend_from_slice(&series);
    Ok(())
}

/// Evaluates the closed-jar water-cycle simulation and packs final state plus
/// time series into `out`.
pub fn eval_jar(
    water_temp_c: f64,
    air_temp_c: f64,
    lid_temp_c: f64,
    initial_rh: f64,
    minutes: f64,
    seed: u32,
    out: &mut Vec<f64>,
) -> Result<(), WeatherError> {
    out.clear();
    let tw = clamp_range(water_temp_c, 2.0, 60.0);
    let ta = clamp_range(air_temp_c, 0.0, 60.0);
    let tl = clamp_range(lid_temp_c, 0.0, 60.0);
    let rh0 = clamp_range(initial_rh, 0.05, 1.0);
    let mins = clamp_range(minutes, 2.0, 120.0);

    let cfg = ClosedJarConfig {
        water_temp_c: tw,
        air_temp_c: ta,
        lid_temp_c: tl,
        initial_rh: rh0,
        ..ClosedJarConfig::ISOTHERMAL_JAR
    };
    let mut jar = ClosedJar::new(cfg, u64::from(seed))?;

    let steps = 60usize;
    let dt_s = (mins * 60.0) / steps as f64;
    let mut series = Vec::with_capacity((steps + 1) * 6);

    let push_sample = |s: &simbiguity_weather::ClosedJarState, buf: &mut Vec<f64>| {
        buf.push(s.elapsed_s / 60.0);
        buf.push(s.relative_humidity);
        buf.push(s.vapour_pressure_hpa);
        buf.push(s.vapour_mass_g);
        buf.push(s.lid_condensate_g);
        buf.push(s.dew_point_c);
    };

    push_sample(jar.state(), &mut series);
    for _ in 0..steps {
        jar.step(Seconds(dt_s));
        push_sample(jar.state(), &mut series);
    }

    let fin = jar.state();
    // Header (12 floats).
    out.push(fin.vapour_pressure_hpa);
    out.push(fin.saturation_pressure_hpa);
    out.push(saturation_vapour_pressure(tw));
    out.push(saturation_vapour_pressure(tl));
    out.push(fin.relative_humidity);
    out.push(fin.dew_point_c);
    out.push(fin.vapour_mass_g);
    out.push(fin.lid_condensate_g);
    out.push(fin.evaporation_rate_g_per_h);
    out.push(fin.condensation_rate_g_per_h);
    out.push(if fin.lid_misting { 1.0 } else { 0.0 });
    out.push((steps + 1) as f64);

    out.extend_from_slice(&series);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs parcel summary header and 7-float vertical profile rows with -1 sentinels for stable soundings.
    #[test]
    fn eval_parcel_packs_header_and_profile() {
        let mut out = Vec::new();
        eval_parcel(25.0, 15.0, 6.8, 2600.0, 3.5, 11500.0, &mut out).expect("parcel eval");
        assert!(out.len() >= 13);
        let count = out[12] as usize;
        assert_eq!(out.len(), 13 + count * 7);
        assert!((out[1] - 1250.0).abs() < 1e-6, "Espy LCL = 1250 m");
        assert!((out[0] - 1250.0).abs() < 60.0, "exact LCL near 1250 m");
        assert!((out[8] - 9.77).abs() < 0.01, "dry lapse 9.77 K/km");

        // Isothermal environment has zero CAPE and no EL (-1 sentinel).
        eval_parcel(20.0, 10.0, 0.0, 0.0, 0.0, 11500.0, &mut out).expect("stable parcel");
        assert_eq!(out[4], -1.0);
        assert!(out[5] <= 1e-9);
    }

    /// Packs overnight cooling summary, dew/fog onset hours, and 61 hourly series samples.
    #[test]
    fn eval_night_packs_dew_and_fog_onsets() {
        let mut out = Vec::new();
        eval_night(14.0, 15.0, 11.5, 72.0, 0.0, 0.5, 10.0, 42, &mut out).expect("night eval");
        let count = out[10] as usize;
        assert_eq!(count, 61);
        assert_eq!(out.len(), 11 + count * 8);
        assert!(out[4] > 0.0, "expected dew");
        assert!(out[7] < 1000.0, "expected fog visibility < 1000 m");
        assert!(out[8] > 0.0 && out[8] < 4.0, "dew before midnight");
        assert!(out[9] > out[8] && out[9] <= 10.0, "fog before dawn");
    }

    /// Packs closed-jar equilibrium RH (100%) and cold-lid misting flag with 61 series samples.
    #[test]
    fn eval_jar_packs_saturation_and_misting() {
        let mut out = Vec::new();
        eval_jar(22.0, 22.0, 22.0, 0.30, 60.0, 42, &mut out).expect("iso jar");
        let count = out[11] as usize;
        assert_eq!(count, 61);
        assert_eq!(out.len(), 12 + count * 6);
        assert!(
            (out[4] - 1.0).abs() <= 0.01,
            "isothermal jar reaches 100% RH"
        );

        eval_jar(32.0, 26.0, 14.0, 0.35, 45.0, 42, &mut out).expect("misting jar");
        assert_eq!(out[10], 1.0, "cold lid misting flag should be set");
        assert!(out[7] > 0.005, "lid condensate > 5 mg");
    }
}
