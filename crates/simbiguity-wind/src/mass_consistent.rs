//! Sherman (1978) mass-consistent 3D wind solver on a terrain-following grid.
//!
//! Given a terrain heightfield `h(x, z)` and an initial logarithmic boundary-layer
//! wind field `v₀`, this module minimizes the weighted variational adjustment
//!
//! ```text
//! E(v, λ) = ∫ [ α₁² ((u − u₀)² + (w − w₀)²) + α₂² (v_y − v_{y0})² + λ (∇ · v) ] dV
//! ```
//!
//! subject to zero flow through the ground (`W = 0` at `η = 0`) and open
//! boundaries (`λ = 0`) at the domain lid and lateral edges. Solving the
//! resulting symmetric positive-definite elliptic Poisson system via
//! horizontal semi-coarsening multigrid-preconditioned conjugate gradient
//! (MGPCG) drives discrete divergence below `10⁻⁶ s⁻¹`, bends flow smoothly
//! around and over hills, and accelerates flow over gentle sinusoidal ridges
//! `h(x) = a·cos(kx)` under a uniform approach wind by Sherman's exact linear
//! speed-up `ΔS(y) = r·a·k·sinh(rk(H − y))/cosh(rkH)` where `r = α₂/α₁`
//! (Sherman 1978; Taylor & Lee 1984).

mod fluxes;
mod level;
mod multigrid;
#[cfg(test)]
mod pcg;
mod poisson;
#[cfg(test)]
mod sinusoid_tests;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::ln;
use simbiguity_math::Vec3;

use crate::error::WindError;
use crate::profile::stretched_eta_faces;

use fluxes::{
    compute_terrain_and_friction, populate_eta_fluxes, populate_x_fluxes, populate_z_fluxes,
    project_fluxes, reconstruct_cell_velocities,
};
#[cfg(test)]
use fluxes::{populate_uniform_x_fluxes, populate_uniform_z_fluxes};
use multigrid::{MgScratch, ShermanMultigrid};
use poisson::solve_poisson_mgpcg;

/// Selects how initial unprojected horizontal fluxes are populated before the
/// Sherman (1978) divergence-free projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApproachWind {
    /// Neutral logarithmic boundary-layer profile with downwind lee sheltering
    /// (the default production solver).
    LogLawWithLeeShelter,
    /// Spatially uniform horizontal wind without lee sheltering, used for
    /// linear-theory sinusoidal ridge verification.
    #[cfg(test)]
    Uniform,
}

/// Default horizontal-to-vertical precision ratio `α₂ / α₁` calibrated to
/// Taylor & Lee (1984) neutral ridge speed-up (`ΔS ≈ 1.6 · H / L`).
pub const DEFAULT_ALPHA_RATIO: f64 = 1.25;

/// Default vertical stretching exponent for near-ground layer clustering.
pub const DEFAULT_VERTICAL_STRETCH: f64 = 1.75;

/// Blending height (m) at which horizontally varying roughness profiles match
/// the regional upper-layer wind (Wieringa 1986).
pub const BLENDING_HEIGHT_M: f64 = 80.0;

/// Scratch space for the mass-consistent Poisson solver, reused across steps
/// to eliminate memory allocations in the simulation loop.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub(crate) struct MassConsistentScratch {
    /// Dh/dx terrain slopes, size `nx * nz`.
    pub dh_dx: Vec<f64>,
    /// Dh/dz terrain slopes, size `nx * nz`.
    pub dh_dz: Vec<f64>,
    /// Staggered X-face Jacobian fluxes `U = J_x * u`, size `(nx + 1) * ny * nz`.
    pub u_flux: Vec<f64>,
    /// Staggered Z-face Jacobian fluxes `V = J_z * w`, size `nx * ny * (nz + 1)`.
    pub w_flux: Vec<f64>,
    /// Staggered η-face contravariant vertical fluxes `W`, size `nx * (ny + 1) * nz`.
    pub eta_flux: Vec<f64>,
    /// Vertical coupling coefficients, size `ny + 1`.
    pub cy_unit: Vec<f64>,
    /// Right-hand side residual vector `r`, size `nx * ny * nz`.
    pub r: Vec<f64>,
    /// Column-averaged X-face thickness, size `(nx + 1) * nz`.
    pub jx: Vec<f64>,
    /// Column-averaged Z-face thickness, size `nx * (nz + 1)`.
    pub jz: Vec<f64>,
    /// Preconditioner diagonal, size `nx * ny * nz`.
    pub diag: Vec<f64>,
    /// Thomas algorithm superdiagonal factors, size `nx * ny * nz`.
    pub thomas_c_prime: Vec<f64>,
    /// Thomas algorithm inverted pivot denominators, size `nx * ny * nz`.
    pub thomas_inv_denom: Vec<f64>,
    /// Solved potential / Lagrange multiplier λ, size `nx * ny * nz`.
    pub x: Vec<f64>,
    /// Preconditioned residual vector, size `nx * ny * nz`.
    pub z: Vec<f64>,
    /// Conjugate search direction vector, size `nx * ny * nz`.
    pub p: Vec<f64>,
    /// Matrix-vector product / post-solve residual buffer, size `nx * ny * nz`.
    pub ap: Vec<f64>,
    /// Cached horizontal semi-coarsening multigrid hierarchy (rebuilt only if terrain changes).
    pub mg: Option<ShermanMultigrid>,
    /// Reusable per-level scratch storage for [`ShermanMultigrid::v_cycle`].
    pub mg_scratch: Option<MgScratch>,
    /// Reusable conjugate gradient scratch vectors.
    pub cg_scratch: simbiguity_math::CgScratch,
    /// Iteration count recorded by the most recent MGPCG solve.
    pub last_pcg_iterations: u32,
}

impl MassConsistentScratch {
    /// Creates a preallocated scratch space sized for an `nx × ny × nz` grid.
    #[inline(never)]
    pub(crate) fn new(nx: usize, ny: usize, nz: usize) -> Self {
        let h_count = nx * nz;
        let n = h_count * ny;
        Self {
            dh_dx: vec![0.0; h_count],
            dh_dz: vec![0.0; h_count],
            u_flux: vec![0.0; (nx + 1) * ny * nz],
            w_flux: vec![0.0; nx * ny * (nz + 1)],
            eta_flux: vec![0.0; nx * (ny + 1) * nz],
            cy_unit: vec![0.0; ny + 1],
            r: vec![0.0; n],
            jx: vec![0.0; (nx + 1) * nz],
            jz: vec![0.0; nx * (nz + 1)],
            diag: vec![0.0; n],
            thomas_c_prime: vec![0.0; n],
            thomas_inv_denom: vec![0.0; n],
            x: vec![0.0; n],
            z: vec![0.0; n],
            p: vec![0.0; n],
            ap: vec![0.0; n],
            mg: None,
            mg_scratch: None,
            cg_scratch: simbiguity_math::CgScratch::new(n),
            last_pcg_iterations: 0,
        }
    }
}

/// Solved steady 3D mass-consistent wind field on a terrain-following staggered
/// grid.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MassConsistentField {
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub cell_size: f64,
    pub y_top: f64,
    pub eta_faces: Vec<f64>,
    pub eta_centers: Vec<f64>,
    pub eta_ln_step: Vec<f64>,
    pub d_eta: Vec<f64>,
    /// Column thickness `J(ix, iz) = y_top - h(ix, iz)` (m).
    pub j_col: Vec<f64>,
    /// Cell-centered reconstructed physical velocity `(u, v_y, w)` (m/s),
    /// indexed as `(iz * nx + ix) * ny + iy`.
    pub cell_vel: Vec<Vec3>,
    /// Local friction velocity `u*(ix, iz)` (m/s) per horizontal cell.
    pub u_star: Vec<f64>,
    /// Maximum discrete divergence `max |∇·v|` across all cells (s⁻¹).
    pub max_divergence: f64,
}

impl MassConsistentField {
    /// Pre-allocates buffers for a mass-consistent wind field.
    #[inline(never)]
    pub(crate) fn new(nx: usize, ny: usize, nz: usize, cell_size: f64) -> Self {
        let h_count = nx * nz;
        let n = h_count * ny;
        let eta_faces = stretched_eta_faces(ny, DEFAULT_VERTICAL_STRETCH);
        let mut eta_centers = Vec::with_capacity(ny);
        let mut d_eta = Vec::with_capacity(ny);
        for iy in 0..ny {
            eta_centers.push(0.5 * (eta_faces[iy] + eta_faces[iy + 1]));
            d_eta.push(eta_faces[iy + 1] - eta_faces[iy]);
        }
        let mut eta_ln_step = Vec::with_capacity(ny.saturating_sub(1));
        for iy in 0..ny.saturating_sub(1) {
            let e0 = eta_centers[iy].max(1e-12);
            let e1 = eta_centers[iy + 1].max(e0 + 1e-12);
            eta_ln_step.push(ln(e1 / e0));
        }
        Self {
            nx,
            ny,
            nz,
            cell_size,
            y_top: 0.0,
            eta_faces,
            eta_centers,
            eta_ln_step,
            d_eta,
            j_col: vec![0.0; h_count],
            cell_vel: vec![Vec3::ZERO; n],
            u_star: vec![0.0; h_count],
            max_divergence: 0.0,
        }
    }

    /// Builds and solves the mass-consistent wind field over `heights` and
    /// roughness map `z0` / `displacement`.
    #[allow(clippy::too_many_arguments)]
    #[allow(dead_code)]
    pub(crate) fn solve(
        nx: usize,
        ny: usize,
        nz: usize,
        cell_size: f64,
        domain_height: f64,
        heights: &[f64],
        z0: &[f64],
        displacement: &[f64],
        mean_speed: f64,
        dir_x: f64,
        dir_z: f64,
        ref_height: f64,
        alpha_ratio: f64,
    ) -> Result<Self, WindError> {
        let mut field = Self::new(nx, ny, nz, cell_size);
        let mut scratch = MassConsistentScratch::new(nx, ny, nz);
        field.solve_in_place(
            &mut scratch,
            domain_height,
            heights,
            z0,
            displacement,
            mean_speed,
            dir_x,
            dir_z,
            ref_height,
            alpha_ratio,
            ApproachWind::LogLawWithLeeShelter,
        )?;
        Ok(field)
    }

    /// Solves the mass-consistent wind field in place, reusing preallocated buffers
    /// and `scratch` to avoid allocations.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn solve_in_place(
        &mut self,
        scratch: &mut MassConsistentScratch,
        domain_height: f64,
        heights: &[f64],
        z0: &[f64],
        displacement: &[f64],
        mean_speed: f64,
        dir_x: f64,
        dir_z: f64,
        ref_height: f64,
        alpha_ratio: f64,
        approach: ApproachWind,
    ) -> Result<(), WindError> {
        let h_max = compute_terrain_and_friction(
            self,
            scratch,
            domain_height,
            heights,
            z0,
            displacement,
            mean_speed,
            ref_height,
        );

        if mean_speed <= 1e-12 {
            self.cell_vel.fill(Vec3::ZERO);
            self.max_divergence = 0.0;
            scratch.last_pcg_iterations = 0;
            return Ok(());
        }

        match approach {
            ApproachWind::LogLawWithLeeShelter => {
                populate_x_fluxes(
                    self,
                    scratch,
                    heights,
                    z0,
                    displacement,
                    dir_x,
                    dir_z,
                    h_max,
                );
                populate_z_fluxes(
                    self,
                    scratch,
                    heights,
                    z0,
                    displacement,
                    dir_x,
                    dir_z,
                    h_max,
                );
            }
            #[cfg(test)]
            ApproachWind::Uniform => {
                populate_uniform_x_fluxes(self, scratch, mean_speed * dir_x);
                populate_uniform_z_fluxes(self, scratch, mean_speed * dir_z);
            }
        }
        populate_eta_fluxes(self, scratch);

        // Solve symmetric positive-definite Poisson system A * lambda = b
        // via allocation-free horizontal semi-coarsening MGPCG.
        let k_v = 1.0 / (alpha_ratio * alpha_ratio);
        solve_poisson_mgpcg(
            self.nx,
            self.ny,
            self.nz,
            self.cell_size,
            &self.eta_centers,
            &self.d_eta,
            &self.j_col,
            k_v,
            scratch,
        )?;

        project_fluxes(self, scratch, k_v);
        self.max_divergence = reconstruct_cell_velocities(self, scratch);

        Ok(())
    }

    /// Trilinearly interpolates the solved steady wind velocity (m/s) at world
    /// position `pos` over heightfield `heights`.
    pub(crate) fn sample(&self, pos: Vec3, heights: &[f64]) -> Vec3 {
        let (ix, iz, t) = crate::grid_coords_2d(self.nx, self.nz, self.cell_size, pos.x, pos.z);
        let terrain_h = crate::sample_2d_at_grid(heights, self.nx, ix, iz, t);
        self.sample_at_grid(pos.y, ix, iz, t, terrain_h)
    }

    /// Trilinearly interpolates the solved steady wind velocity (m/s) using
    /// precomputed horizontal grid indices `(ix, iz)`, fractional weights `t`,
    /// and bilinear terrain height `terrain_h`.
    #[inline(never)]
    pub(crate) fn sample_at_grid(
        &self,
        y: f64,
        ix: (usize, usize),
        iz: (usize, usize),
        t: (f64, f64),
        terrain_h: f64,
    ) -> Vec3 {
        let agl = y - terrain_h;
        if agl <= 0.0 {
            return Vec3::ZERO;
        }
        let local_j = (self.y_top - terrain_h).max(1e-6);
        let eta = (agl / local_j).clamp(0.0, 1.0);

        let (ix0, ix1) = ix;
        let (iz0, iz1) = iz;
        let (tx, tz) = t;
        let nx = self.nx;
        let ny = self.ny;
        let c00 = (iz0 * nx + ix0) * ny;
        let c10 = (iz0 * nx + ix1) * ny;
        let c01 = (iz1 * nx + ix0) * ny;
        let c11 = (iz1 * nx + ix1) * ny;

        // Locate bracketing vertical layer centers and interpolate in ln(η)
        // so neutral logarithmic wind profiles are reconstructed without
        // linear-interpolation sag between stretched vertical layers.
        if eta <= self.eta_centers[0] {
            let frac = (eta / self.eta_centers[0].max(1e-12)).clamp(0.0, 1.0);
            let v_top = self.sample_horiz_cols(c00, c10, c01, c11, tx, tz, 0);
            return v_top * frac;
        }
        if eta >= self.eta_centers[ny - 1] {
            return self.sample_horiz_cols(c00, c10, c01, c11, tx, tz, ny - 1);
        }

        let mut iy0 = 0;
        for k in 0..(ny - 1) {
            if eta <= self.eta_centers[k + 1] {
                iy0 = k;
                break;
            }
        }
        let iy1 = iy0 + 1;
        let e0 = self.eta_centers[iy0].max(1e-12);
        let ty = (ln(eta / e0) / self.eta_ln_step[iy0]).clamp(0.0, 1.0);
        let v0 = self.sample_horiz_cols(c00, c10, c01, c11, tx, tz, iy0);
        let v1 = self.sample_horiz_cols(c00, c10, c01, c11, tx, tz, iy1);
        v0 + (v1 - v0) * ty
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn sample_horiz_cols(
        &self,
        c00: usize,
        c10: usize,
        c01: usize,
        c11: usize,
        tx: f64,
        tz: f64,
        iy: usize,
    ) -> Vec3 {
        let vel = &self.cell_vel;
        let v00 = vel[c00 + iy];
        let v10 = vel[c10 + iy];
        let v01 = vel[c01 + iy];
        let v11 = vel[c11 + iy];
        let v0 = v00 + (v10 - v00) * tx;
        let v1 = v01 + (v11 - v01) * tx;
        v0 + (v1 - v0) * tz
    }
}

#[inline]
pub(crate) fn cell_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * nx + ix) * ny + iy
}

#[inline]
pub(crate) fn u_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * (nx + 1) + ix) * ny + iy
}

#[inline]
pub(crate) fn w_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * nx + ix) * ny + iy
}

#[inline]
pub(crate) fn e_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * nx + ix) * (ny + 1) + iy
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that over flat terrain the mass-consistent solver preserves
    /// the exact neutral logarithmic profile with zero discrete divergence.
    #[test]
    fn flat_terrain_preserves_log_law_with_zero_divergence() {
        let nx = 16;
        let nz = 16;
        let ny = 12;
        let heights = vec![0.0; nx * nz];
        let z0 = vec![0.03; nx * nz];
        let disp = vec![0.0; nx * nz];
        let field = MassConsistentField::solve(
            nx,
            ny,
            nz,
            20.0,
            200.0,
            &heights,
            &z0,
            &disp,
            7.08432,
            1.0,
            0.0,
            10.0,
            DEFAULT_ALPHA_RATIO,
        )
        .expect("flat solve should succeed");
        assert!(
            field.max_divergence < 1e-12,
            "div = {}",
            field.max_divergence
        );
        let v = field.sample(Vec3::new(160.0, 10.0, 160.0), &heights);
        assert!((v.x - 7.08432).abs() < 0.05, "got u = {}", v.x);
        assert!(v.y.abs() < 1e-9);
    }

    /// Confirms that a 2D ridge accelerates flow at the crest, shelters the lee
    /// behind it, and satisfies discrete divergence <= 1e-6 s^-1 everywhere.
    #[test]
    fn ridge_crest_speeds_up_and_lee_is_sheltered() {
        let nx = 48;
        let nz = 12;
        let ny = 16;
        let cell_size = 40.0;
        let h_peak = 50.0;
        let half_len = 250.0;
        let cx = (nx as f64 * 0.5) * cell_size;
        let mut heights = vec![0.0; nx * nz];
        #[allow(clippy::needless_range_loop)]
        #[allow(clippy::needless_range_loop)]
        for iz in 0..nz {
            for ix in 0..nx {
                let x = (ix as f64 + 0.5) * cell_size - cx;
                let r = x / half_len;
                heights[iz * nx + ix] = h_peak / (1.0 + r * r);
            }
        }
        let z0 = vec![0.03; nx * nz];
        let disp = vec![0.0; nx * nz];
        let field = MassConsistentField::solve(
            nx,
            ny,
            nz,
            cell_size,
            400.0,
            &heights,
            &z0,
            &disp,
            10.0,
            1.0,
            0.0,
            10.0,
            DEFAULT_ALPHA_RATIO,
        )
        .expect("ridge solve should succeed");

        assert!(
            field.max_divergence <= 1e-6,
            "max divergence {} exceeded 1e-6",
            field.max_divergence
        );

        let mid_z = (nz as f64 * 0.5) * cell_size;
        let u_upwind = field
            .sample(Vec3::new(2.0 * cell_size, 10.0, mid_z), &heights)
            .x;
        let u_crest = field
            .sample(Vec3::new(cx, h_peak + 10.0, mid_z), &heights)
            .x;
        let lee_x = cx + 1.1 * half_len;
        let lee_ix = ((lee_x / cell_size) as usize).min(nx - 1);
        let lee_h = heights[(nz / 2) * nx + lee_ix];
        let u_lee = field
            .sample(Vec3::new(lee_x, lee_h + 10.0, mid_z), &heights)
            .x;

        let delta_s = (u_crest - u_upwind) / u_upwind;
        assert!(
            (delta_s - 0.32).abs() <= 0.08,
            "expected ΔS = 0.32 ± 0.08, got {delta_s:.3} (upwind={u_upwind:.2}, crest={u_crest:.2})"
        );
        assert!(
            u_lee < u_upwind,
            "lee wind ({u_lee:.2}) should be slower than upwind ({u_upwind:.2})"
        );
    }
}
