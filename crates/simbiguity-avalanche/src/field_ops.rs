//! Terrain modifiers (slab release, crown fracture trigger, V-shaped berm),
//! bilinear point sampling, deterministic FNV-1a fingerprinting, and aggregate
//! field diagnostics for [`crate::AvalancheField`].

use simbiguity_core::Rng;
use simbiguity_math::float::{atan, clamp_f64, cos, exp, sin, sqrt};

use crate::powder::optical_density;
use crate::savage_hutter::{compute_bed_geometry, BedGeometry};
use crate::state::{AvalancheSample, AvalancheState};
use crate::voellmy::{impact_pressure_pa, DRY_DEPTH_EPS};

/// Cheap bilinearly interpolated point query at world coordinates `(x_m, z_m)`.
pub(crate) fn sample_state_at(
    state: &AvalancheState,
    geom: &BedGeometry,
    x_m: f64,
    z_m: f64,
) -> AvalancheSample {
    let w = state.width;
    let h = state.height;
    let dx = state.cell_size;
    let fx = clamp_f64(x_m / dx - 0.5, 0.0, (w - 1) as f64);
    let fz = clamp_f64(z_m / dx - 0.5, 0.0, (h - 1) as f64);
    let ix0 = (fx as usize).min(w - 2);
    let iz0 = (fz as usize).min(h - 2);
    let tx = fx - ix0 as f64;
    let tz = fz - iz0 as f64;

    let i00 = iz0 * w + ix0;
    let i10 = i00 + 1;
    let i01 = i00 + w;
    let i11 = i01 + 1;

    let bilerp = |arr: &[f64]| -> f64 {
        let a = arr[i00] * (1.0 - tx) + arr[i10] * tx;
        let b = arr[i01] * (1.0 - tx) + arr[i11] * tx;
        a * (1.0 - tz) + b * tz
    };

    let bed_m = bilerp(&state.bed);
    let depth_m = bilerp(&state.depth);
    let snowpack_m = bilerp(&state.snowpack);
    let qx = bilerp(&state.qx);
    let qz = bilerp(&state.qz);
    let (velocity_x, velocity_z) = if depth_m > DRY_DEPTH_EPS {
        (qx / depth_m, qz / depth_m)
    } else {
        (0.0, 0.0)
    };
    let speed_mps = sqrt(velocity_x * velocity_x + velocity_z * velocity_z);
    let impact_pa = impact_pressure_pa(state.params.density, speed_mps);
    let powder_density = bilerp(&state.powder_density);
    let powder_height_m = bilerp(&state.powder_height);
    let opt = optical_density(powder_density, state.powder_params.optical_kappa);
    let c = clamp_f64(bilerp(&geom.cos_theta), 0.0, 1.0);
    let slope_deg =
        atan(sqrt((1.0 - c * c).max(0.0)) / c.max(1.0e-6)) * (180.0 / core::f64::consts::PI);

    AvalancheSample {
        bed_m,
        depth_m,
        snowpack_m,
        speed_mps,
        velocity_x,
        velocity_z,
        impact_pressure_pa: impact_pa,
        powder_density,
        powder_height_m,
        optical_density: opt,
        slope_deg,
    }
}

/// Bit-exact 64-bit FNV-1a fingerprint over all dynamic fields.
pub(crate) fn fingerprint_state(state: &AvalancheState) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |acc: &mut u64, v: f64| {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        *acc ^= bits;
        *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for &v in &state.depth {
        mix(&mut hash, v);
    }
    for &v in &state.qx {
        mix(&mut hash, v);
    }
    for &v in &state.qz {
        mix(&mut hash, v);
    }
    for &v in &state.snowpack {
        mix(&mut hash, v);
    }
    for &v in &state.powder_density {
        mix(&mut hash, v);
    }
    for &v in &state.powder_height {
        mix(&mut hash, v);
    }
    hash
}

/// Computes mean flow speed across all cells with `h > 0.05 m`.
pub(crate) fn mean_active_speed_on_state(state: &AvalancheState) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for i in 0..state.depth.len() {
        let hi = state.depth[i];
        if hi > 0.05 {
            let u = state.qx[i] / hi;
            let w = state.qz[i] / hi;
            sum += sqrt(u * u + w * w);
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f64
    }
}

/// Releases an elliptical snow slab, carving its footprint from basal snowpack.
pub(crate) fn release_slab_on_state(
    state: &mut AvalancheState,
    rng: &mut Rng,
    center_x: f64,
    center_z: f64,
    radius_x: f64,
    radius_z: f64,
    depth_m: f64,
) {
    if !(depth_m.is_finite() && depth_m > 0.0 && radius_x > 0.0 && radius_z > 0.0) {
        return;
    }
    let w = state.width;
    let h = state.height;
    let dx = state.cell_size;
    let inv_rx2 = 1.0 / (radius_x * radius_x);
    let inv_rz2 = 1.0 / (radius_z * radius_z);

    for iz in 0..h {
        let wz = (iz as f64 + 0.5) * dx;
        let dz = wz - center_z;
        for ix in 0..w {
            let wx = (ix as f64 + 0.5) * dx;
            let dx_c = wx - center_x;
            let r2 = dx_c * dx_c * inv_rx2 + dz * dz * inv_rz2;
            if r2 <= 1.0 {
                let idx = iz * w + ix;
                let edge = if dx_c < -0.55 * radius_x {
                    clamp_f64((1.0 - r2) * 3.2, 0.0, 1.0)
                } else {
                    sqrt((1.0 - r2).max(0.0))
                };
                let jitter = 0.94 + 0.12 * rng.next_f64();
                let slab = depth_m * edge * jitter;
                state.depth[idx] += slab;
                let carved = slab.min(state.snowpack[idx]);
                state.snowpack[idx] -= carved;
            }
        }
    }
    refresh_state_diagnostics(state);
    state.initial_volume_m3 = state.total_volume_m3;
}

/// Fractures undisturbed basal snowpack within `radius_m` into mobile flow depth.
pub(crate) fn trigger_crown_on_state(state: &mut AvalancheState, x: f64, z: f64, radius_m: f64) {
    if !(radius_m.is_finite() && radius_m > 0.0) {
        return;
    }
    let w = state.width;
    let h = state.height;
    let dx = state.cell_size;
    let r2_max = radius_m * radius_m;
    for iz in 0..h {
        let wz = (iz as f64 + 0.5) * dx;
        let dz = wz - z;
        for ix in 0..w {
            let wx = (ix as f64 + 0.5) * dx;
            let dx_c = wx - x;
            let r2 = dx_c * dx_c + dz * dz;
            if r2 <= r2_max {
                let idx = iz * w + ix;
                let available = state.snowpack[idx];
                let falloff = clamp_f64(1.35 * (1.0 - r2 / r2_max), 0.0, 1.0);
                let release = if available > 0.05 {
                    available * falloff
                } else {
                    1.4 * falloff
                };
                state.snowpack[idx] = (available - release).max(0.0);
                state.depth[idx] += release;
            }
        }
    }
    refresh_state_diagnostics(state);
    if state.initial_volume_m3 <= 0.0 {
        state.initial_volume_m3 = state.total_volume_m3;
    }
}

/// Raises a V-shaped earth deflection berm and recomputes bed slope geometry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_berm_on_state(
    state: &mut AvalancheState,
    geom: &mut BedGeometry,
    apex_x: f64,
    apex_z: f64,
    height_m: f64,
    arm_length_m: f64,
    half_angle_rad: f64,
    width_m: f64,
) {
    if !(height_m.is_finite() && height_m > 0.0 && arm_length_m > 0.0 && width_m > 0.0) {
        return;
    }
    let w = state.width;
    let h = state.height;
    let dx = state.cell_size;
    let ca = cos(half_angle_rad);
    let sa = sin(half_angle_rad);
    let inv_w2 = 1.0 / (width_m * width_m);

    for iz in 0..h {
        let wz = (iz as f64 + 0.5) * dx;
        let rz = wz - apex_z;
        for ix in 0..w {
            let wx = (ix as f64 + 0.5) * dx;
            let rx = wx - apex_x;
            let mut min_d2 = f64::INFINITY;
            for sign in [-1.0_f64, 1.0_f64] {
                let dir_x = ca;
                let dir_z = sign * sa;
                let proj = clamp_f64(rx * dir_x + rz * dir_z, 0.0, arm_length_m);
                let px = rx - proj * dir_x;
                let pz = rz - proj * dir_z;
                let d2 = px * px + pz * pz;
                if d2 < min_d2 {
                    min_d2 = d2;
                }
            }
            let ridge = height_m * exp(-min_d2 * inv_w2);
            if ridge > 0.02 {
                let idx = iz * w + ix;
                state.bed[idx] += ridge;
            }
        }
    }
    *geom = compute_bed_geometry(&state.bed, w, h, dx);
}

/// Recomputes peak speed, dynamic impact pressure, total volume, front runout,
/// and stick-stop arrest status across all grid cells.
pub(crate) fn refresh_state_diagnostics(state: &mut AvalancheState) {
    let w = state.width;
    let h = state.height;
    let dx = state.cell_size;
    let cell_area = dx * dx;
    let mut peak_v = 0.0_f64;
    let mut total_vol = 0.0_f64;
    let mut front_x = 0.0_f64;

    for iz in 0..h {
        let row = iz * w;
        for ix in 0..w {
            let idx = row + ix;
            let hi = state.depth[idx];
            total_vol += hi * cell_area;
            if hi > 0.05 {
                let vx = state.qx[idx] / hi;
                let vz = state.qz[idx] / hi;
                let v = sqrt(vx * vx + vz * vz);
                if v > peak_v {
                    peak_v = v;
                }
                let x_m = (ix as f64 + 0.5) * dx;
                if x_m > front_x {
                    front_x = x_m;
                }
            }
        }
    }

    state.peak_speed_mps = peak_v;
    state.peak_impact_pa = impact_pressure_pa(state.params.density, peak_v);
    state.total_volume_m3 = total_vol;
    state.front_x_m = front_x;
    state.is_arrested = peak_v < 0.02;
}
