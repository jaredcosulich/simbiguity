//! WebAssembly bridge for `simbiguity-bioelectric`.
//!
//! Exposes three flat evaluation entry points (`bioelectric_head_eval`,
//! `bioelectric_heart_eval`, `bioelectric_silent_eval`) that write results
//! into a reusable `f64` output buffer so JavaScript can read them with a
//! single `Float64Array` view over WASM memory.

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_bioelectric::{
    apply_reference, deg_to_rad, fibonacci_cap, montage_10_20_with_ears, montage_32, rad_to_deg,
    sarvas_radial_field, ConcentricSpheres, CurrentDipole, HomogeneousSphere, LeadField, LeadSwap,
    Reference, Torso, VolumeConductor, BRAIN_CONDUCTIVITY, DEFAULT_HEAD_RADIUS,
    TYPICAL_HEART_DIPOLE_MOMENT,
};
use simbiguity_math::{float, Vec3};

mod determinism;
pub use determinism::{bioelectric_det_probe, bioelectric_det_replay, bioelectric_fingerprint};
#[cfg(test)]
mod error_tests;

/// Reusable flat `f64` output buffer read by JS via `bioelectric_out_ptr`.
static mut OUT_F64: Vec<f64> = Vec::new();
/// Last error message bytes read by JS via `bioelectric_last_error_ptr`.
static mut LAST_ERR: String = String::new();

fn bioelectric_error_str(err: &simbiguity_bioelectric::BioelectricError) -> &'static str {
    use simbiguity_bioelectric::BioelectricError;
    match err {
        BioelectricError::NonFiniteInput => "bioelectric input contains NaN or infinity",
        BioelectricError::NonPositiveConductivity { .. } => "conductivity must be positive",
        BioelectricError::InvalidShellRadii => "invalid concentric shell radii",
        BioelectricError::SourceOutsideConductor { .. } => "source lies outside conductor",
        BioelectricError::SensorInsideConductor { .. } => "sensor lies inside conductor",
        BioelectricError::SingularObservation => "sensor coincides with current dipole position",
        BioelectricError::InvalidReference { .. } => "invalid reference electrode index",
        BioelectricError::DimensionMismatch { .. } => "lead field dimension mismatch",
        BioelectricError::InvalidParameter { .. } => "parameter must be positive and finite",
        BioelectricError::NoNullSpace => "lead field has no silent null space",
        BioelectricError::SingularSystem => "regularized linear system is singular",
    }
}

/// Records an error message and returns `0` (failure).
unsafe fn fail(msg: impl Into<String>) -> u32 {
    LAST_ERR = msg.into();
    OUT_F64.clear();
    0
}

/// Clears the last error message.
unsafe fn clear_err() {
    LAST_ERR.clear();
}

/// Browser ABI version spoken by this bridge (`bioelectric_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/bioelectric.js` on load.
#[no_mangle]
pub extern "C" fn bioelectric_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the flat `f64` output buffer from the most recent evaluation.
#[no_mangle]
pub unsafe extern "C" fn bioelectric_out_ptr() -> *const f64 {
    OUT_F64.as_ptr()
}

/// Number of `f64` values currently stored in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn bioelectric_out_len() -> usize {
    OUT_F64.len()
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn bioelectric_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn bioelectric_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Maps a 2D normalized topoplot coordinate `(u, v)` with `u² + v² ≤ 1` onto
/// the upper spherical head cap (`0°..105°` from Cz), returning `None` outside
/// the circle. `u = +1` is right ear (`+X`), `v = -1` is nose (`+Z`).
fn disk_to_sphere(u: f64, v: f64, radius: f64) -> Option<Vec3> {
    let rho = float::sqrt(u * u + v * v);
    if rho > 1.0 {
        return None;
    }
    let max_polar = 105.0 * (PI / 180.0);
    let theta = rho * max_polar;
    let (sin_t, cos_t) = float::sin_cos(theta);
    let (ux, uz) = if rho > 1e-12 {
        (u / rho, -v / rho)
    } else {
        (0.0, 0.0)
    };
    Some(Vec3::new(
        radius * sin_t * ux,
        radius * cos_t,
        radius * sin_t * uz,
    ))
}

/// Projects a 3D scalp point onto the 2D topoplot disk `(u, v) ∈ [-1, 1]²`.
fn sphere_to_disk(p: Vec3) -> (f64, f64) {
    let Some(hat) = p.normalize() else {
        return (0.0, 0.0);
    };
    let theta = float::acos(hat.y.clamp(-1.0, 1.0));
    let max_polar = 105.0 * (PI / 180.0);
    let rho = theta / max_polar;
    let horiz = float::sqrt(hat.x * hat.x + hat.z * hat.z);
    if horiz <= 1e-12 {
        (0.0, 0.0)
    } else {
        (rho * (hat.x / horiz), -rho * (hat.z / horiz))
    }
}

/// Evaluates EEG scalp potential (in µV) and MEG radial magnetic field (in fT)
/// for a current dipole `(pos_x, pos_y, pos_z)` (m) with moment
/// `(mom_x, mom_y, mom_z)` (A·m).
///
/// - `model_id`: `0` = infinite medium, `1` = homogeneous sphere, `2` = 4-shell head
/// - `ref_id`: `0` = common average, `1` = linked ears (A1/A2), `2` = Cz
/// - `grid_res`: topoplot grid width/height (clamped to `8..=65`)
///
/// Output layout in `OUT_F64`:
/// - `[0..6]`: `[grid_res, eeg_min_uv, eeg_max_uv, meg_max_abs_ft, radial_fraction, dipole_radius_mm]`
/// - `[6 .. 6 + 19*3]`: 19 electrodes `[u, v, potential_uv]` in 10–20 order
/// - next `grid_res * grid_res`: EEG topoplot values in µV (`NaN` outside head disk)
/// - next `grid_res * grid_res`: MEG `B_r` topoplot values in fT (`NaN` outside head disk)
#[no_mangle]
pub unsafe extern "C" fn bioelectric_head_eval(
    pos_x: f64,
    pos_y: f64,
    pos_z: f64,
    mom_x: f64,
    mom_y: f64,
    mom_z: f64,
    model_id: u32,
    ref_id: u32,
    grid_res: u32,
) -> u32 {
    clear_err();
    let res = (grid_res as usize).clamp(8, 65);
    let head_r = DEFAULT_HEAD_RADIUS;
    let meg_r = head_r + 0.025; // Magnetometer helmet 2.5 cm outside scalp

    let dipole = CurrentDipole::new(
        Vec3::new(pos_x, pos_y, pos_z),
        Vec3::new(mom_x, mom_y, mom_z),
    );
    let conductor = match model_id {
        0 => VolumeConductor::Infinite {
            conductivity: BRAIN_CONDUCTIVITY,
        },
        1 => VolumeConductor::Sphere(HomogeneousSphere::default_head()),
        _ => VolumeConductor::Shells(ConcentricSpheres::four_shell_head()),
    };

    let electrodes = match montage_10_20_with_ears(head_r) {
        Ok(e) => e,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };
    let elec_positions: Vec<Vec3> = electrodes.iter().map(|e| e.position).collect();

    // Build grid points inside the topoplot circle.
    let mut eeg_grid_points = Vec::with_capacity(res * res);
    let mut meg_grid_points = Vec::with_capacity(res * res);
    let mut grid_indices = Vec::with_capacity(res * res);

    for gy in 0..res {
        let v = -1.0 + 2.0 * (gy as f64 + 0.5) / res as f64;
        for gx in 0..res {
            let u = -1.0 + 2.0 * (gx as f64 + 0.5) / res as f64;
            if let Some(p_scalp) = disk_to_sphere(u, v, head_r) {
                grid_indices.push(Some(eeg_grid_points.len()));
                eeg_grid_points.push(p_scalp);
                meg_grid_points.push(p_scalp * (meg_r / head_r));
            } else {
                grid_indices.push(None);
            }
        }
    }

    // Evaluate all electrodes + all grid points in one batch (shares shell factors).
    let mut all_sensors = Vec::with_capacity(elec_positions.len() + eeg_grid_points.len());
    all_sensors.extend_from_slice(&elec_positions);
    all_sensors.extend_from_slice(&eeg_grid_points);

    let all_raw = match conductor.potentials(&dipole, &all_sensors) {
        Ok(v) => v,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };

    // Compute reference offset from the 10-20 montage (indices 0..19, ears 19, 20; Cz is 9).
    let ref_offset = match ref_id {
        1 => 0.5 * (all_raw[19] + all_raw[20]),
        2 => all_raw[9],
        _ => all_raw[..19].iter().sum::<f64>() / 19.0,
    };

    let mut elec_uv = Vec::with_capacity(19);
    for &v in &all_raw[..19] {
        elec_uv.push((v - ref_offset) * 1e6);
    }

    let mut eeg_min = f64::INFINITY;
    let mut eeg_max = f64::NEG_INFINITY;
    let mut eeg_grid_uv = vec![f64::NAN; res * res];
    for (cell, maybe_idx) in grid_indices.iter().enumerate() {
        if let Some(idx) = *maybe_idx {
            let uv = (all_raw[elec_positions.len() + idx] - ref_offset) * 1e6;
            eeg_grid_uv[cell] = uv;
            if uv < eeg_min {
                eeg_min = uv;
            }
            if uv > eeg_max {
                eeg_max = uv;
            }
        }
    }

    // Evaluate MEG radial magnetic field on the helmet grid (in fT = 1e15 * T).
    let mut meg_max_abs = 0.0_f64;
    let mut meg_grid_ft = vec![f64::NAN; res * res];
    for (cell, maybe_idx) in grid_indices.iter().enumerate() {
        if let Some(idx) = *maybe_idx {
            let br = match sarvas_radial_field(&dipole, meg_grid_points[idx], head_r) {
                Ok(val) => val * 1e15,
                Err(e) => return fail(bioelectric_error_str(&e)),
            };
            meg_grid_ft[cell] = br;
            let ab = float::abs(br);
            if ab > meg_max_abs {
                meg_max_abs = ab;
            }
        }
    }

    let mom_len = dipole.moment_magnitude();
    let radial_frac = if mom_len > 1e-30 {
        float::abs(dipole.radial_component()) / mom_len
    } else {
        0.0
    };

    let mut out = Vec::with_capacity(6 + 19 * 3 + 2 * res * res);
    out.push(res as f64);
    out.push(eeg_min);
    out.push(eeg_max);
    out.push(meg_max_abs);
    out.push(radial_frac);
    out.push(dipole.position.length() * 1e3);

    for (i, elec) in electrodes.iter().take(19).enumerate() {
        let (u, v) = sphere_to_disk(elec.position);
        out.push(u);
        out.push(v);
        out.push(elec_uv[i]);
    }
    out.extend_from_slice(&eeg_grid_uv);
    out.extend_from_slice(&meg_grid_ft);

    OUT_F64 = out;
    1
}

/// Evaluates the rotating heart dipole, Einthoven's triangle, peak limb/augmented
/// leads (in mV), and a full synthesized P–QRS–T cardiac cycle.
///
/// - `axis_deg`: frontal-plane electrical axis in degrees (`-90..=180`)
/// - `swap_id`: `0` = None, `1` = LA↔RA, `2` = RA↔LL, `3` = LA↔LL
/// - `mislabel_ii_iii`: `1` swaps printed Lead II & III labels (breaking Einthoven's law)
/// - `samples`: number of P–QRS–T cycle samples (clamped to `32..=256`)
///
/// Output layout in `OUT_F64`:
/// - `[0..8]`: `[lead_i_mv, lead_ii_mv, lead_iii_mv, avr_mv, avl_mv, avf_mv, einthoven_residual_mv, estimated_axis_deg]`
/// - `[8 .. 8 + 6*samples]`: interleaved `[I, II, III, aVR, aVL, aVF]` in mV per sample
#[no_mangle]
pub unsafe extern "C" fn bioelectric_heart_eval(
    axis_deg: f64,
    swap_id: u32,
    mislabel_ii_iii: u32,
    samples: u32,
) -> u32 {
    clear_err();
    let n_samples = (samples as usize).clamp(32, 256);
    let swap = match swap_id {
        1 => LeadSwap::LaRa,
        2 => LeadSwap::RaLl,
        3 => LeadSwap::LaLl,
        _ => LeadSwap::None,
    };
    let torso = Torso::standard();
    let axis_rad = deg_to_rad(axis_deg);
    let mut peak = match torso.leads_for_axis(axis_rad, TYPICAL_HEART_DIPOLE_MOMENT, swap) {
        Ok(l) => l,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };
    if mislabel_ii_iii != 0 {
        peak = peak.with_mislabeled_ii_iii();
    }
    let cycle =
        match torso.synth_pqrst_cycle(axis_rad, TYPICAL_HEART_DIPOLE_MOMENT, swap, n_samples) {
            Ok(c) => c,
            Err(e) => return fail(bioelectric_error_str(&e)),
        };

    let mut out = Vec::with_capacity(8 + 6 * n_samples);
    out.push(peak.lead_i * 1e3);
    out.push(peak.lead_ii * 1e3);
    out.push(peak.lead_iii * 1e3);
    out.push(peak.avr * 1e3);
    out.push(peak.avl * 1e3);
    out.push(peak.avf * 1e3);
    out.push(peak.einthoven_residual() * 1e3);
    out.push(rad_to_deg(peak.estimated_axis_radians()));

    for sample in cycle {
        let s = if mislabel_ii_iii != 0 {
            sample.with_mislabeled_ii_iii()
        } else {
            sample
        };
        out.push(s.lead_i * 1e3);
        out.push(s.lead_ii * 1e3);
        out.push(s.lead_iii * 1e3);
        out.push(s.avr * 1e3);
        out.push(s.avl * 1e3);
        out.push(s.avf * 1e3);
    }

    OUT_F64 = out;
    1
}

/// Evaluates the Helmholtz silent-source demonstration and minimum-norm
/// localization inside a 32-electrode spherical glass globe with 18 cortical
/// candidate source sites (54 source unknowns > 32 sensors).
///
/// - `true_idx`: index of the active cortical dipole (`0..18`)
/// - `silent_amp`: multiplier for the unit-norm null-space source (in units of 10 nA·m)
/// - `lambda_scale`: relative regularization strength (e.g. `1e-3`)
///
/// Output layout in `OUT_F64`:
/// - `[0..8]`: `[32.0, 18.0, max_sensor_diff_uv, silent_norm_nam, true_norm_nam, combined_norm_nam, mne_loc_error_mm, peak_idx]`
/// - next `32 * 5`: `[sx, sy, sz, v_true_uv, v_combined_uv]` per sensor
/// - next `18 * 12`: `[px, py, pz, true_x, true_y, true_z, comb_x, comb_y, comb_z, mne_x, mne_y, mne_z]` (positions in m, moments in nA·m)
#[no_mangle]
pub unsafe extern "C" fn bioelectric_silent_eval(
    true_idx: u32,
    silent_amp: f64,
    lambda_scale: f64,
) -> u32 {
    clear_err();
    let head_r = DEFAULT_HEAD_RADIUS;
    let sensors = match montage_32(head_r) {
        Ok(s) => s,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };
    let sources = match fibonacci_cap(head_r * 0.80, 18, 100.0 * (PI / 180.0)) {
        Ok(s) => s,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };
    let conductor = VolumeConductor::Sphere(HomogeneousSphere::default_head());
    let lf = match LeadField::build_eeg(&conductor, &sensors, &sources, Reference::Average) {
        Ok(l) => l,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };

    let idx = (true_idx as usize) % sources.len();
    let true_pos = sources[idx];
    // Tangential unit direction perpendicular to true_pos.
    let r_hat = true_pos.normalize().unwrap_or(Vec3::Y);
    let helper = if float::abs(r_hat.y) < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let tang = r_hat.cross(helper).normalize().unwrap_or(Vec3::X);

    let dipole_mag = 10e-9; // 10 nA·m
    let n = 3 * sources.len();
    let mut q_true = vec![0.0; n];
    q_true[3 * idx] = tang.x * dipole_mag;
    q_true[3 * idx + 1] = tang.y * dipole_mag;
    q_true[3 * idx + 2] = tang.z * dipole_mag;

    // Build a deterministic smooth seed across interior sites so the silent
    // source shows a dramatic multi-dipole pattern in the globe.
    let mut seed = vec![0.0; n];
    for c in 0..sources.len() {
        let angle = c as f64 * 1.1;
        let (s, co) = float::sin_cos(angle);
        seed[3 * c] = co;
        seed[3 * c + 1] = s;
        seed[3 * c + 2] = co - s;
    }
    let q_null = match lf
        .null_space_source(Some(&seed))
        .or_else(|_| lf.null_space_source(None))
    {
        Ok(q) => q,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };

    let mut q_combined = vec![0.0; n];
    for i in 0..n {
        q_combined[i] = q_true[i] + silent_amp * dipole_mag * q_null[i];
    }

    let v_true = match lf.forward(&q_true) {
        Ok(v) => v,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };
    let v_combined = match lf.forward(&q_combined) {
        Ok(v) => v,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };

    // Scale lambda relative to mean diagonal of L L^T.
    let mut trace = 0.0;
    for r in 0..lf.sensor_count() {
        for &val in lf.matrix().row(r) {
            trace += val * val;
        }
    }
    let mean_diag = (trace / lf.sensor_count() as f64).max(1e-30);
    let lambda = (lambda_scale.clamp(1e-8, 1.0)) * mean_diag;
    let q_mne = match lf.minimum_norm(&v_combined, lambda) {
        Ok(q) => q,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };

    let peak_pos = match lf.peak_source_position(&q_mne) {
        Ok(p) => p,
        Err(e) => return fail(bioelectric_error_str(&e)),
    };
    let loc_err_mm = peak_pos.distance(true_pos) * 1e3;
    let peak_idx = sources.iter().position(|&p| p == peak_pos).unwrap_or(0);

    let mut max_diff_uv = 0.0_f64;
    for (&vt, &vc) in v_true.iter().zip(v_combined.iter()) {
        let diff = float::abs(vc - vt) * 1e6;
        if diff > max_diff_uv {
            max_diff_uv = diff;
        }
    }

    let norm_nam = |q: &[f64]| -> f64 {
        let s: f64 = q.iter().map(|x| x * x).sum();
        float::sqrt(s) * 1e9
    };
    // Ensure apply_reference is exercised cleanly if needed.
    let v_true_ref = apply_reference(&v_true, Reference::Average).unwrap_or(v_true);
    let v_comb_ref = apply_reference(&v_combined, Reference::Average).unwrap_or(v_combined);

    let mut out = Vec::with_capacity(8 + sensors.len() * 5 + sources.len() * 12);
    out.push(sensors.len() as f64);
    out.push(sources.len() as f64);
    out.push(max_diff_uv);
    out.push(float::abs(silent_amp) * dipole_mag * 1e9);
    out.push(norm_nam(&q_true));
    out.push(norm_nam(&q_combined));
    out.push(loc_err_mm);
    out.push(peak_idx as f64);

    for (i, &s) in sensors.iter().enumerate() {
        out.push(s.x);
        out.push(s.y);
        out.push(s.z);
        out.push(v_true_ref[i] * 1e6);
        out.push(v_comb_ref[i] * 1e6);
    }
    for (c, &p) in sources.iter().enumerate() {
        out.push(p.x);
        out.push(p.y);
        out.push(p.z);
        out.push(q_true[3 * c] * 1e9);
        out.push(q_true[3 * c + 1] * 1e9);
        out.push(q_true[3 * c + 2] * 1e9);
        out.push(q_combined[3 * c] * 1e9);
        out.push(q_combined[3 * c + 1] * 1e9);
        out.push(q_combined[3 * c + 2] * 1e9);
        out.push(q_mne[3 * c] * 1e9);
        out.push(q_mne[3 * c + 1] * 1e9);
        out.push(q_mne[3 * c + 2] * 1e9);
    }

    OUT_F64 = out;
    1
}
