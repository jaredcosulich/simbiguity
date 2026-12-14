//! JSON readout formatter for the 3D dunes sidebar and Bagnold flux-vs-wind chart.

use std::fmt::Write as _;
use std::string::String;

use simbiguity_aeolian::{
    bagnold_flux, saltation_hop_cells, threshold_friction_velocity, volumetric_flux, DuneField,
    GrainMaterial,
};
use simbiguity_core::Simulation;
use simbiguity_wind::log_law_speed;

use crate::presets::{MaterialKind, SceneKind};

/// Formats live aeolian simulation metrics and Bagnold flux-vs-wind curve points
/// as JSON into `out`.
pub(crate) fn format_readouts(
    out: &mut String,
    kind: SceneKind,
    mat_kind: MaterialKind,
    u_star: f64,
    from_deg: f64,
    initial_volume_m3: f64,
    field: &DuneField,
) {
    out.clear();
    let mat = field.material();
    let state = field.state();
    let u_t = threshold_friction_velocity(&mat);
    let q_mass = bagnold_flux(&mat, u_star);
    let q_vol = volumetric_flux(&mat, u_star);
    let hop_cells = saltation_hop_cells(&mat, u_star);
    let wind_10m = log_law_speed(10.0, u_star, mat_kind.roughness_z0_m(), 0.0);
    let saltating = u_star >= u_t && q_mass > 0.0;

    let vol_rel_err_pct = if initial_volume_m3 > 1e-12 {
        ((state.total_volume_m3 - initial_volume_m3) / initial_volume_m3) * 100.0
    } else {
        0.0
    };

    // Sample 33 evenly spaced u* points in [0.0, 0.80] m/s for the Bagnold cube-law chart.
    let sand_ref = GrainMaterial::sand();
    let snow_ref = GrainMaterial::fresh_snow();
    let sand_ut = threshold_friction_velocity(&sand_ref);
    let snow_ut = threshold_friction_velocity(&snow_ref);

    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"material\":\"{}\",\"material_label\":\"{}\",\"is_snow\":{},",
        kind.slug(),
        mat_kind.slug(),
        mat_kind.label(),
        if mat_kind.is_snow() { "true" } else { "false" },
    );
    let _ = write!(
        out,
        "\"elapsed_hours\":{:.2},\"u_star\":{:.4},\"u_star_t\":{:.4},\"wind_10m\":{:.2},\"from_deg\":{:.1},",
        state.elapsed_s / 3600.0,
        u_star,
        u_t,
        wind_10m,
        from_deg,
    );
    let _ = write!(
        out,
        "\"saltating\":{},\"flux_kg_m_s\":{:.6},\"vol_flux_m2_s\":{:.7},\"hop_m\":{:.1},",
        if saltating { "true" } else { "false" },
        q_mass,
        q_vol,
        (hop_cells as f64) * field.cell_size(),
    );
    let _ = write!(
        out,
        "\"grain_mm\":{:.2},\"bulk_density\":{:.0},\"repose_deg\":{:.1},\"max_height_m\":{:.2},\"max_slope_deg\":{:.1},",
        mat.grain_diameter_m * 1000.0,
        mat.bulk_density_kg_m3,
        mat.angle_of_repose_deg,
        state.max_height_m,
        state.max_slope_deg,
    );
    let _ = write!(
        out,
        "\"shadowed_pct\":{:.1},\"total_volume_m3\":{:.1},\"volume_drift_pct\":{:.5},\"sand_ut\":{:.4},\"snow_ut\":{:.4},",
        state.shadowed_fraction * 100.0,
        state.total_volume_m3,
        vol_rel_err_pct,
        sand_ut,
        snow_ut,
    );

    const CURVE_N: usize = 41;
    let _ = write!(out, "\"curve_u\":[");
    for i in 0..CURVE_N {
        if i > 0 {
            out.push(',');
        }
        let u = (i as f64) * 0.02;
        let _ = write!(out, "{u:.3}");
    }
    let _ = write!(out, "],\"curve_q_active\":[");
    for i in 0..CURVE_N {
        if i > 0 {
            out.push(',');
        }
        let u = (i as f64) * 0.02;
        let _ = write!(out, "{:.6}", bagnold_flux(&mat, u));
    }
    let _ = write!(out, "],\"curve_q_sand\":[");
    for i in 0..CURVE_N {
        if i > 0 {
            out.push(',');
        }
        let u = (i as f64) * 0.02;
        let _ = write!(out, "{:.6}", bagnold_flux(&sand_ref, u));
    }
    let _ = write!(out, "],\"curve_q_snow\":[");
    for i in 0..CURVE_N {
        if i > 0 {
            out.push(',');
        }
        let u = (i as f64) * 0.02;
        let _ = write!(out, "{:.6}", bagnold_flux(&snow_ref, u));
    }
    out.push_str("]}");
}
