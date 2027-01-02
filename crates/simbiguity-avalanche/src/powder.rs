//! Coupled suspended powder-snow cloud advection, entrainment from the dense
//! avalanche front, buoyant expansion, turbulent spreading, and particle settling.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::exp;

#[path = "powder_kernel.rs"]
mod powder_kernel;

use crate::error::AvalancheError;
use crate::voellmy::VoellmyParams;
#[cfg(not(target_arch = "wasm32"))]
use crate::voellmy::DRY_DEPTH_EPS;
use powder_kernel::{step_powder_cell_scalar, step_powder_interior_row_simd, PowderCoeffs};

/// Parameters controlling the coupled suspended powder-snow cloud layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowderParams {
    /// Minimum dense-core speed required to lift fine snow into suspension, `m/s`.
    pub suspension_threshold_mps: f64,
    /// Gravitational settling rate of suspended snow particles, `s⁻¹`.
    pub settling_rate: f64,
    /// Lateral turbulent diffusion coefficient of the powder cloud, `m²/s`.
    pub diffusivity_m2_s: f64,
    /// Extinction coefficient mapping column powder density to optical depth.
    pub optical_kappa: f64,
    /// Maximum vertical billowing height of the powder plume, metres.
    pub max_height_m: f64,
}

impl PowderParams {
    /// Validates that every powder-cloud parameter is finite and non-negative.
    pub fn validate(&self) -> Result<(), AvalancheError> {
        let check_nonneg = |name: &'static str, v: f64| {
            if !v.is_finite() || v < 0.0 {
                Err(AvalancheError::InvalidParameter { name, value: v })
            } else {
                Ok(())
            }
        };
        check_nonneg("suspension_threshold_mps", self.suspension_threshold_mps)?;
        check_nonneg("settling_rate", self.settling_rate)?;
        check_nonneg("diffusivity_m2_s", self.diffusivity_m2_s)?;
        check_nonneg("optical_kappa", self.optical_kappa)?;
        check_nonneg("max_height_m", self.max_height_m)?;
        Ok(())
    }
}

impl Default for PowderParams {
    fn default() -> Self {
        Self {
            suspension_threshold_mps: 4.5,
            settling_rate: 0.14,
            diffusivity_m2_s: 16.0,
            optical_kappa: 0.72,
            max_height_m: 65.0,
        }
    }
}

/// Reusable scratch buffers for zero-allocation powder-cloud stepping.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PowderScratch {
    pub(crate) next_rho: Vec<f64>,
    pub(crate) next_height: Vec<f64>,
    pub(crate) next_vx: Vec<f64>,
    pub(crate) next_vz: Vec<f64>,
}

impl PowderScratch {
    pub(crate) fn new(n: usize) -> Self {
        Self {
            next_rho: vec![0.0; n],
            next_height: vec![0.0; n],
            next_vx: vec![0.0; n],
            next_vz: vec![0.0; n],
        }
    }
}

/// Beer-Lambert optical opacity `1 - exp(-κ ρ_p)` in `[0, 1]` for rendering
/// the backlit volumetric powder cloud.
#[inline]
pub fn optical_density(column_density: f64, kappa: f64) -> f64 {
    if column_density <= 0.0 || kappa <= 0.0 {
        return 0.0;
    }
    1.0 - exp(-kappa * column_density)
}

/// Computes total suspended powder mass `Σ ρ Δx²`, mass-weighted centroid
/// `(cx, cz)` in metres, and central variances `(var_x, var_z)` in m².
///
/// Returns all zeros when the cloud contains no positive density.
pub(crate) fn powder_moments(
    width: usize,
    height: usize,
    dx: f64,
    density: &[f64],
) -> (f64, f64, f64, f64, f64) {
    let mut sum_rho = 0.0_f64;
    let mut sum_rx = 0.0_f64;
    let mut sum_rz = 0.0_f64;

    for iz in 0..height {
        let row = iz * width;
        let z = (iz as f64 + 0.5) * dx;
        for ix in 0..width {
            let rho = density[row + ix];
            if rho > 0.0 {
                let x = (ix as f64 + 0.5) * dx;
                sum_rho += rho;
                sum_rx += rho * x;
                sum_rz += rho * z;
            }
        }
    }

    if sum_rho <= 0.0 {
        return (0.0, 0.0, 0.0, 0.0, 0.0);
    }

    let cx = sum_rx / sum_rho;
    let cz = sum_rz / sum_rho;
    let mut sum_dx2 = 0.0_f64;
    let mut sum_dz2 = 0.0_f64;

    for iz in 0..height {
        let row = iz * width;
        let dz = (iz as f64 + 0.5) * dx - cz;
        let dz2 = dz * dz;
        for ix in 0..width {
            let rho = density[row + ix];
            if rho > 0.0 {
                let dx_c = (ix as f64 + 0.5) * dx - cx;
                sum_dx2 += rho * dx_c * dx_c;
                sum_dz2 += rho * dz2;
            }
        }
    }

    let mass = sum_rho * dx * dx;
    (mass, cx, cz, sum_dx2 / sum_rho, sum_dz2 / sum_rho)
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn row_is_quiet(
    width: usize,
    row: usize,
    z_prev: usize,
    z_next: usize,
    has_ent: bool,
    h: &[f64],
    rho: &[f64],
    cloud_h: &[f64],
    pvx: &[f64],
    pvz: &[f64],
) -> bool {
    for ix in 0..width {
        let i = row + ix;
        if rho[i] != 0.0
            || cloud_h[i] != 0.0
            || pvx[i] != 0.0
            || pvz[i] != 0.0
            || rho[z_prev + ix] != 0.0
            || cloud_h[z_prev + ix] != 0.0
            || rho[z_next + ix] != 0.0
            || cloud_h[z_next + ix] != 0.0
            || (has_ent && h[i] > DRY_DEPTH_EPS)
        {
            return false;
        }
    }
    true
}

/// Advances the suspended powder-snow cloud by `dt` seconds using row slices,
/// upwind advection, and 5-point diffusion when `USE_SIMD` is `true`, or the
/// bit-identical scalar reference path when `false`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_powder_cloud<const USE_SIMD: bool>(
    width: usize,
    height: usize,
    dx: f64,
    dt: f64,
    voellmy: &VoellmyParams,
    powder_params: &PowderParams,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    rho: &mut [f64],
    cloud_h: &mut [f64],
    pvx: &mut [f64],
    pvz: &mut [f64],
    scratch: &mut PowderScratch,
) {
    let coeffs = PowderCoeffs::new(dx, dt, powder_params);
    let simd_len = if USE_SIMD { (width - 2) & !1 } else { 0 };
    #[cfg(not(target_arch = "wasm32"))]
    let has_ent = voellmy.powder_entrainment > 0.0;

    for iz in 0..height {
        let row = iz * width;
        let z_prev = iz.saturating_sub(1) * width;
        let z_next = (iz + 1).min(height - 1) * width;

        #[cfg(not(target_arch = "wasm32"))]
        if row_is_quiet(
            width, row, z_prev, z_next, has_ent, h, rho, cloud_h, pvx, pvz,
        ) {
            scratch.next_rho[row..row + width].fill(0.0);
            scratch.next_height[row..row + width].fill(0.0);
            scratch.next_vx[row..row + width].fill(0.0);
            scratch.next_vz[row..row + width].fill(0.0);
            continue;
        }

        let write_scalar = |ix: usize, scratch: &mut PowderScratch| {
            let idx = row + ix;
            let (nr, nc, nvx, nvz) = step_powder_cell_scalar(
                idx,
                row + ix.saturating_sub(1),
                row + (ix + 1).min(width - 1),
                z_prev + ix,
                z_next + ix,
                coeffs,
                voellmy,
                powder_params,
                h,
                qx,
                qz,
                cos_theta,
                rho,
                cloud_h,
                pvx,
                pvz,
            );
            scratch.next_rho[idx] = nr;
            scratch.next_height[idx] = nc;
            scratch.next_vx[idx] = nvx;
            scratch.next_vz[idx] = nvz;
        };

        if simd_len > 0 {
            write_scalar(0, scratch);
            step_powder_interior_row_simd(
                row,
                z_prev,
                z_next,
                width,
                simd_len,
                coeffs,
                voellmy,
                powder_params,
                h,
                qx,
                qz,
                cos_theta,
                rho,
                cloud_h,
                pvx,
                pvz,
                scratch,
            );
            for ix in (1 + simd_len)..width {
                write_scalar(ix, scratch);
            }
        } else {
            for ix in 0..width {
                write_scalar(ix, scratch);
            }
        }
    }

    rho.copy_from_slice(&scratch.next_rho);
    cloud_h.copy_from_slice(&scratch.next_height);
    pvx.copy_from_slice(&scratch.next_vx);
    pvz.copy_from_slice(&scratch.next_vz);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `PowderParams::validate` accepts default and all-zero parameters
    /// while rejecting negative, NaN, and infinite values on every field.
    #[test]
    fn powder_params_validate_checks_all_fields() {
        assert!(PowderParams::default().validate().is_ok());
        let zeros = PowderParams {
            suspension_threshold_mps: 0.0,
            settling_rate: 0.0,
            diffusivity_m2_s: 0.0,
            optical_kappa: 0.0,
            max_height_m: 0.0,
        };
        assert!(zeros.validate().is_ok());

        type Mutator = fn(&mut PowderParams, f64);
        let fields: [(&str, Mutator); 5] = [
            ("suspension_threshold_mps", |p, v| {
                p.suspension_threshold_mps = v
            }),
            ("settling_rate", |p, v| p.settling_rate = v),
            ("diffusivity_m2_s", |p, v| p.diffusivity_m2_s = v),
            ("optical_kappa", |p, v| p.optical_kappa = v),
            ("max_height_m", |p, v| p.max_height_m = v),
        ];
        for (name, set_field) in fields {
            for bad in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let mut p = PowderParams::default();
                set_field(&mut p, bad);
                let err = p.validate().expect_err("invalid powder param must fail");
                match err {
                    AvalancheError::InvalidParameter { name: got, .. } => assert_eq!(got, name),
                    other => panic!("unexpected error variant: {other:?}"),
                }
            }
        }
    }

    /// Verifies `powder_moments` returns zeros for empty clouds, exact centroid
    /// and zero variance for a single cell, and exact central variance for
    /// asymmetric and symmetric multi-cell density distributions.
    #[test]
    fn powder_moments_handles_empty_single_and_multi_cell_clouds() {
        // Empty cloud returns all zeros.
        assert_eq!(
            powder_moments(4, 4, 5.0, &[0.0; 16]),
            (0.0, 0.0, 0.0, 0.0, 0.0)
        );

        // Single cell at (ix=2, iz=1), dx=5.0 -> cx=12.5, cz=7.5, mass=rho*25, var=0.
        let mut single = vec![0.0; 16];
        single[4 + 2] = 3.0;
        let (mass, cx, cz, vx, vz) = powder_moments(4, 4, 5.0, &single);
        assert!((mass - 75.0).abs() < 1e-12);
        assert!((cx - 12.5).abs() < 1e-12);
        assert!((cz - 7.5).abs() < 1e-12);
        assert!(vx.abs() < 1e-12 && vz.abs() < 1e-12);

        // Two equal cells separated by 2*dx along x and 2*dx along z:
        // (ix=1, iz=1) and (ix=3, iz=3) with dx=4.0 -> half-separation = 4.0 m, var = 16.0 m².
        let mut pair = vec![0.0; 25];
        pair[5 + 1] = 2.0;
        pair[3 * 5 + 3] = 2.0;
        let (m2, cx2, cz2, vx2, vz2) = powder_moments(5, 5, 4.0, &pair);
        assert!((m2 - 4.0 * 16.0).abs() < 1e-12);
        assert!((cx2 - 10.0).abs() < 1e-12);
        assert!((cz2 - 10.0).abs() < 1e-12);
        assert!((vx2 - 16.0).abs() < 1e-12);
        assert!((vz2 - 16.0).abs() < 1e-12);

        // Asymmetric masses (1 and 3) at ix=0 (x=1) and ix=2 (x=5), dx=2:
        // cx = (1*1 + 3*5)/4 = 4.0; var_x = (1*9 + 3*1)/4 = 3.0.
        let mut asym = vec![0.0; 6];
        asym[0] = 1.0;
        asym[2] = 3.0;
        let (ma, cxa, cza, vxa, vza) = powder_moments(3, 2, 2.0, &asym);
        assert!((ma - 16.0).abs() < 1e-12);
        assert!((cxa - 4.0).abs() < 1e-12);
        assert!((cza - 1.0).abs() < 1e-12);
        assert!((vxa - 3.0).abs() < 1e-12);
        assert!(vza.abs() < 1e-12);
    }
}
