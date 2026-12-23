//! Measured-gloss benchmark comparing `simbiguity_render::brdf::brdf_in_frame`
//! against real-world isotropic materials measured by EPFL's gonioreflectometer
//! ([`crate::measured_brdf_data::MEASURED_BRDFS`]).
//!
//! For each material, a deterministic multi-level coarse-to-fine grid search
//! ([`fit_ggx_material`]) fits `(base_color, roughness, metallic)` in log-space
//! RMSE so that sharp specular highlights do not swamp the diffuse tail, then
//! scores the fitted isotropic GGX + Lambert model in:
//! - `log_rmse`: root-mean-square error of `ln(f_r + ε)` across the full
//!   `6 × 17 × 3` in-plane `(θᵢ, θₒ, RGB)` table;
//! - `peak_angle_error_deg`: mean angular offset between the measured and
//!   modelled specular peak across non-normal incidences (`θᵢ > 0°`);
//! - `delta_e_45_0`: CIEDE2000 colour error at the colorimetric `45° / 0°`
//!   geometry under CIE D65.

use core::f64::consts::PI;

use simbiguity_colour::{cie::white_point, delta_e_2000, Spectrum, Xyz};
use simbiguity_math::{float, Vec3};
use simbiguity_render::brdf::brdf_in_frame;
use simbiguity_render::scene::Material;

pub use crate::ground_truth::measured_brdf_fit::fit_ggx_material;
use crate::ground_truth::xyz_to_lab_scaled;
use crate::measured_brdf_data::{
    MeasuredBrdf, MEASURED_BRDFS, MEASURED_BRDF_COUNT, MEASURED_THETA_I_COUNT,
    MEASURED_THETA_O_COUNT,
};

/// Log-space floor (`sr⁻¹`) preventing near-zero channels (e.g. blue channel
/// of a saturated yellow pigment) from dominating `ln(f_r + ε)` while keeping
/// three orders of magnitude of highlight dynamic range.
pub const LOG_RMSE_EPS: f64 = 1e-2;

/// Benchmark report comparing `simbiguity_render::brdf::brdf_in_frame` against
/// one measured isotropic BRDF table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasuredBrdfReport {
    /// Short material slug (`MEASURED_BRDFS[index].name`).
    pub material_name: &'static str,
    /// Human-readable material label.
    pub label: &'static str,
    /// Material category (`"glossy"`, `"matte"`, `"metal"`, `"satin"`).
    pub category: &'static str,
    /// Upstream `.bsdf` download URL.
    pub source_url: &'static str,
    /// SPDX licence identifier (`"CC0-1.0"`).
    pub licence: &'static str,
    /// Fitted linear-sRGB base colour `[r, g, b]` in `[0, 1]`.
    pub fitted_base_color: [f64; 3],
    /// Fitted perceptual GGX roughness in `[MIN_ROUGHNESS, 1.0]`.
    pub fitted_roughness: f64,
    /// Fitted metallic factor in `[0.0, 1.0]`.
    pub fitted_metallic: f64,
    /// Root-mean-square error of `ln(f_model + ε) − ln(f_meas + ε)` over all
    /// `6 × 17 × 3` in-plane samples.
    pub log_rmse: f64,
    /// Mean angular error (degrees) between measured and modelled specular
    /// peak across non-normal incidences (`θᵢ > 0°`).
    pub peak_angle_error_deg: f64,
    /// CIEDE2000 colour error at the colorimetric `45° / 0°` geometry under D65.
    pub delta_e_45_0: f64,
}

/// Converts degrees to radians without `f64::to_radians` (keeps `no_std` clean).
#[inline]
fn deg_to_rad(deg: f64) -> f64 {
    deg * (PI / 180.0)
}

/// Unit direction in the local tangent frame (`n = +Z`, `t = +X`, `b = +Y`)
/// lying in the `x–z` plane of incidence at signed polar angle `theta_deg`.
#[inline]
pub fn in_plane_dir(theta_deg: f64) -> Vec3 {
    let rad = deg_to_rad(theta_deg);
    Vec3::new(float::sin(rad), 0.0, float::cos(rad))
}

/// Evaluates `simbiguity_render::brdf::brdf_in_frame` over the `6 × 17`
/// in-plane grid defined by `theta_i_deg` and `theta_o_deg`.
pub fn evaluate_model_grid(
    theta_i_deg: &[f64; MEASURED_THETA_I_COUNT],
    theta_o_deg: &[f64; MEASURED_THETA_O_COUNT],
    material: &Material,
) -> [[[f64; 3]; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT] {
    let n = Vec3::Z;
    let t = Vec3::X;
    let b = Vec3::Y;
    let v_dirs: [Vec3; MEASURED_THETA_O_COUNT] = theta_o_deg.map(in_plane_dir);
    let mut out = [[[0.0_f64; 3]; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT];
    for (ii, &ti) in theta_i_deg.iter().enumerate() {
        let l = in_plane_dir(ti);
        for (io, &v) in v_dirs.iter().enumerate() {
            out[ii][io] = brdf_in_frame(n, t, b, v, l, material, None);
        }
    }
    out
}

/// Computes `log_rmse` between two `6 × 17 × 3` BRDF grids using [`LOG_RMSE_EPS`].
pub fn grid_log_rmse(
    model: &[[[f64; 3]; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    measured: &[[[f64; 3]; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
) -> f64 {
    let mut sum_sq = 0.0_f64;
    let mut count = 0usize;
    for ii in 0..MEASURED_THETA_I_COUNT {
        for io in 0..MEASURED_THETA_O_COUNT {
            for k in 0..3 {
                let dm = float::ln(model[ii][io][k].max(0.0) + LOG_RMSE_EPS);
                let dt = float::ln(measured[ii][io][k].max(0.0) + LOG_RMSE_EPS);
                let err = dm - dt;
                sum_sq += err * err;
                count += 1;
            }
        }
    }
    float::sqrt(sum_sq / count as f64)
}

/// Finds the outgoing angle `θₒ` (degrees) of peak luminance in one slice.
pub fn peak_outgoing_angle_deg(
    theta_o_deg: &[f64; MEASURED_THETA_O_COUNT],
    slice: &[[f64; 3]; MEASURED_THETA_O_COUNT],
) -> f64 {
    let mut best_io = 0usize;
    let mut best_lum = -1.0_f64;
    for (io, &[r, g, b]) in slice.iter().enumerate() {
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if lum > best_lum {
            best_lum = lum;
            best_io = io;
        }
    }
    theta_o_deg[best_io]
}

/// Computes the CIEDE2000 colour error at colorimetric `45° / 0°` geometry
/// (`θᵢ = 45°`, `θₒ = 0°`), converting BRDF `f_r` to diffuse reflectance factor
/// `R = π · f_r` and CIE Lab under D65 via `xyz_to_lab_scaled`.
pub fn delta_e_at_45_0(measured_rgb: [f64; 3], model_rgb: [f64; 3]) -> f64 {
    let d65_wp = white_point(&Spectrum::d65()).unwrap_or(Xyz::new(0.95047, 1.0, 1.08883));
    let y_scale = 1.0 / PI;
    let meas_lab = xyz_to_lab_scaled(Xyz::from_linear_srgb(measured_rgb), y_scale, d65_wp);
    let model_lab = xyz_to_lab_scaled(Xyz::from_linear_srgb(model_rgb), y_scale, d65_wp);
    delta_e_2000(meas_lab, model_lab)
}

/// Scores a specific [`Material`] against `table` without re-fitting, useful
/// both inside [`evaluate_measured_brdf`] and for regression checks with a
/// deliberately loosened roughness.
pub fn score_material_against_measured(
    table: &MeasuredBrdf,
    material: &Material,
) -> MeasuredBrdfReport {
    let model_grid = evaluate_model_grid(&table.theta_i_deg, &table.theta_o_deg, material);
    let log_rmse = grid_log_rmse(&model_grid, &table.rgb);

    // Peak angle error across non-normal incidences (indices 1..6: 15..75 deg).
    let mut peak_err_sum = 0.0_f64;
    let mut peak_count = 0usize;
    for (meas_slice, model_slice) in table.rgb.iter().zip(model_grid.iter()).skip(1) {
        let meas_peak = peak_outgoing_angle_deg(&table.theta_o_deg, meas_slice);
        let model_peak = peak_outgoing_angle_deg(&table.theta_o_deg, model_slice);
        peak_err_sum += (meas_peak - model_peak).abs();
        peak_count += 1;
    }
    let peak_angle_error_deg = peak_err_sum / peak_count.max(1) as f64;

    // 45 deg / 0 deg colorimetric geometry: theta_i index 3 (45 deg), theta_o index 8 (0 deg).
    let delta_e_45_0 = delta_e_at_45_0(table.rgb[3][8], model_grid[3][8]);

    MeasuredBrdfReport {
        material_name: table.name,
        label: table.label,
        category: table.category,
        source_url: table.source_url,
        licence: table.licence,
        fitted_base_color: material.color.map(f64::from),
        fitted_roughness: f64::from(material.roughness),
        fitted_metallic: f64::from(material.metallic),
        log_rmse,
        peak_angle_error_deg,
        delta_e_45_0,
    }
}

/// Fits simbiguity's isotropic GGX + Lambert [`Material`] to
/// `MEASURED_BRDFS[index]` and evaluates `simbiguity_render::brdf::brdf_in_frame`
/// against the measured table.
pub fn evaluate_measured_brdf(index: usize) -> MeasuredBrdfReport {
    let table = &MEASURED_BRDFS[index.min(MEASURED_BRDF_COUNT - 1)];
    let fitted = fit_ggx_material(&table.theta_i_deg, &table.theta_o_deg, &table.rgb);
    score_material_against_measured(table, &fitted)
}

/// Looks up a measured BRDF index by material slug (`MEASURED_BRDFS[i].name`).
pub fn measured_brdf_index_by_name(name: &str) -> Option<usize> {
    MEASURED_BRDFS.iter().position(|m| m.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::brdf::ggx_d;

    /// Helper functions map in-plane angles to unit vectors, report zero error
    /// on identical grids and 45°/0° colours, locate slice peaks, and look up
    /// materials by slug.
    #[test]
    fn measured_brdf_helpers_cover_geometry_metrics_and_lookup() {
        let up = in_plane_dir(0.0);
        assert!((up.x).abs() < 1e-12 && (up.z - 1.0).abs() < 1e-12);
        let d45 = in_plane_dir(45.0);
        assert!((d45.length() - 1.0).abs() < 1e-12);

        let table = &MEASURED_BRDFS[0];
        assert!(grid_log_rmse(&table.rgb, &table.rgb) <= 1e-12);
        assert!(delta_e_at_45_0([0.1, 0.2, 0.15], [0.1, 0.2, 0.15]) <= 1e-9);
        assert!(delta_e_at_45_0([0.05, 0.25, 0.05], [0.25, 0.05, 0.05]) > 10.0);
        assert_eq!(
            peak_outgoing_angle_deg(&table.theta_o_deg, &table.rgb[0]),
            0.0
        );

        assert_eq!(measured_brdf_index_by_name("ilm-l3-37-dark-green"), Some(0));
        assert_eq!(measured_brdf_index_by_name("laika-ceiling-paint"), Some(1));
        assert_eq!(measured_brdf_index_by_name("cc-ibiza-sunset"), Some(2));
        assert_eq!(measured_brdf_index_by_name("satin-white"), Some(3));
        assert_eq!(measured_brdf_index_by_name("unknown-material"), None);
    }

    /// Required acceptance test: a synthetic BRDF table generated directly from
    /// `brdf_in_frame` is recovered by `fit_ggx_material` with `log_rmse <= 0.001`
    /// for both glossy dielectric and rough metallic ground truths.
    #[test]
    fn measured_brdf_fit_recovers_synthetic_ggx() {
        let theta_i = MEASURED_BRDFS[0].theta_i_deg;
        let theta_o = MEASURED_BRDFS[0].theta_o_deg;

        for truth in [
            Material::pbr([0.12, 0.42, 0.24], 0.22, 0.0),
            Material::pbr([0.85, 0.52, 0.18], 0.35, 0.92),
        ] {
            let synthetic = evaluate_model_grid(&theta_i, &theta_o, &truth);
            let fitted = fit_ggx_material(&theta_i, &theta_o, &synthetic);
            let recovered = evaluate_model_grid(&theta_i, &theta_o, &fitted);
            let rmse = grid_log_rmse(&recovered, &synthetic);
            assert!(
                rmse <= 0.001,
                "synthetic GGX fit log_rmse {rmse:.6} exceeds 0.001 (truth={truth:?}, fitted={fitted:?})"
            );
        }
    }

    /// Target acceptance test: each of the four EPFL RGL measured materials
    /// fits within the 0.35 (±10%) log-RMSE target and its pinned floor, and
    /// deliberately loosening GGX roughness breaks the glossy floor.
    #[test]
    fn measured_brdf_log_rmse() {
        let target_max = 0.35_f64;
        let rel_tol = 0.10_f64;
        let floors = [
            ("ilm-l3-37-dark-green", 0.15_f64),
            ("laika-ceiling-paint", 0.14),
            ("cc-ibiza-sunset", 0.38),
            ("satin-white", 0.34),
        ];
        for (i, &(name, floor)) in floors.iter().enumerate() {
            let rep = evaluate_measured_brdf(i);
            assert_eq!(rep.material_name, name);
            assert!(
                rep.log_rmse <= target_max,
                "{name} log_rmse {:.4} exceeds {target_max:.2} target",
                rep.log_rmse
            );
            assert!(
                rep.log_rmse <= target_max * (1.0 + rel_tol),
                "{name} log_rmse {:.4} exceeds target + 10%",
                rep.log_rmse
            );
            assert!(
                rep.log_rmse <= floor,
                "{name} log_rmse {:.4} exceeds pinned floor {floor:.2}",
                rep.log_rmse
            );
        }

        // Deliberately loosening GGX roughness on the glossy material must fail its floor.
        let glossy_table = &MEASURED_BRDFS[0];
        let rep = evaluate_measured_brdf(0);
        let loosened = Material::pbr(
            rep.fitted_base_color.map(|c| c as f32),
            0.75,
            rep.fitted_metallic as f32,
        );
        let degraded = score_material_against_measured(glossy_table, &loosened);
        assert!(
            degraded.log_rmse > 0.15,
            "loosened roughness should exceed glossy 0.15 floor, got {:.4}",
            degraded.log_rmse
        );
    }

    /// Target acceptance test: colorimetric 45°/0° colour error (`delta_e_45_0`)
    /// stays within 3.0 (±10%) ΔE₀₀ and each material's pinned floor.
    #[test]
    fn measured_brdf_delta_e_45_0() {
        let target_max = 3.0_f64;
        let rel_tol = 0.10_f64;
        let floors = [
            ("ilm-l3-37-dark-green", 2.50_f64),
            ("laika-ceiling-paint", 0.30),
            ("cc-ibiza-sunset", 3.20),
            ("satin-white", 1.40),
        ];
        for (i, &(name, floor)) in floors.iter().enumerate() {
            let rep = evaluate_measured_brdf(i);
            assert_eq!(rep.material_name, name);
            assert!(
                rep.delta_e_45_0 <= target_max,
                "{name} delta_e_45_0 {:.3} exceeds {target_max:.1} target",
                rep.delta_e_45_0
            );
            assert!(
                rep.delta_e_45_0 <= target_max * (1.0 + rel_tol),
                "{name} delta_e_45_0 {:.3} exceeds target + 10%",
                rep.delta_e_45_0
            );
            assert!(
                rep.delta_e_45_0 <= floor,
                "{name} delta_e_45_0 {:.3} exceeds pinned floor {floor:.2}",
                rep.delta_e_45_0
            );
        }
    }

    /// Target timing guard (`crates/simbiguity-reference/timing-inventory.toml`):
    /// evaluating the full `6 × 17` in-plane GGX BRDF grid stays within 3.0×
    /// (±0.3) of a plain `ggx_d` reference loop across interleaved rounds.
    #[test]
    fn measured_brdf_eval_ratio() {
        let table = &MEASURED_BRDFS[0];
        let mat = Material::pbr([0.04, 0.10, 0.06], 0.12, 0.0);
        let a = f64::from(mat.roughness) * f64::from(mat.roughness);
        let l_dirs: [Vec3; MEASURED_THETA_I_COUNT] = table.theta_i_deg.map(in_plane_dir);
        let v_dirs: [Vec3; MEASURED_THETA_O_COUNT] = table.theta_o_deg.map(in_plane_dir);
        let n = Vec3::Z;

        const ROUNDS: usize = 7;
        const GRID_REPS: usize = 500;
        const REF_REPS_PER_POINT: usize = 12;
        const MAX_RATIO: f64 = 3.3;

        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            ROUNDS,
            || {
                let mut acc = 0.0_f64;
                for _ in 0..GRID_REPS {
                    let g = evaluate_model_grid(&table.theta_i_deg, &table.theta_o_deg, &mat);
                    acc += g[3][8][1];
                }
                std::hint::black_box(acc);
            },
            || {
                let mut acc = 0.0_f64;
                for _ in 0..GRID_REPS {
                    for &l in &l_dirs {
                        for &v in &v_dirs {
                            let h = (v + l).normalize().unwrap_or(n);
                            let nh = n.dot(h).clamp(0.0, 1.0);
                            for _ in 0..REF_REPS_PER_POINT {
                                acc += ggx_d(nh, a);
                            }
                        }
                    }
                }
                std::hint::black_box(acc);
            },
        );

        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "measured_brdf_eval_ratio",
        ) {
            panic!("{msg}");
        }
    }
}
