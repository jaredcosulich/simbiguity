//! Single-precision (`f32`) display-path spectral ocean patch driven by
//! [`simbiguity_math::F32x4`] SIMD phasor recurrence and [`FftPlanF32`]
//! radix-4 SoA inverse FFTs.
//!
//! Keeps identical JONSWAP / Pierson–Moskowitz initial spectrum construction
//! (using `f64` and [`simbiguity_core::Rng`]) while executing every frame's
//! spectrum advance, inverse 2D FFT, and normal/foam evaluation in four-wide
//! `f32` SIMD for interactive browser rendering and real-time cascades. Results
//! remain bit-identical between native x86/ARM, SIMD WebAssembly (`simd128`),
//! and scalar WebAssembly builds.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, FftPlanF32, Vec3};

use crate::error::WaveError;
use crate::ocean_grid::{bilerp_f32, invert_chop_f32};
use crate::ocean_normals_f32::compute_normals_and_foam_soa_f32;
use crate::ocean_params::OceanParams;
use crate::ocean_phasor_f32::{fill_packed_spectra_f32, PhasorStateF32, SpectrumTablesF32};
use crate::ocean_spectrum::{build_initial_spectrum, orbital_horizontal_velocity};

/// Packed `f32` spectral table slab indices inside [`OceanF32::tables`].
const TABLE_PLANES: usize = 7;
/// Packed `f32` per-vertex surface field planes inside [`OceanF32::fields`]:
/// `[h, dx, dz, vel_y, norm_x, norm_y, norm_z, foam]`.
const FIELD_PLANES: usize = 8;

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn copy_f64_to_f32(dst: &mut [f32], src: &[f64]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = s as f32;
    }
}

/// One periodic Tessendorf FFT ocean patch evaluated in single precision (`f32`)
/// for interactive display cascades.
///
/// Cache-line aligned so multi-cascade arrays (`[OceanF32; 4]`) never false-share
/// per-cascade state fields across parallel worker threads.
#[cfg_attr(
    any(not(target_arch = "wasm32"), target_feature = "atomics"),
    repr(align(64))
)]
#[derive(Debug, Clone)]
pub struct OceanF32 {
    params: OceanParams,
    time: f64,
    initialized: bool,
    plan: FftPlanF32,
    half_total: usize,
    total: usize,
    omega_f64: Vec<f64>,
    phasors: PhasorStateF32,
    /// Single contiguous `f32` slab holding:
    /// - `[0 .. 7 * half_total)`: `[h0_re, h0_im, h0c_re, h0c_im, chop_kx, chop_kz, omega_f32]`
    /// - `[fields_off .. fields_off + 8 * total)`: `[h, dx, dz, vel_y, norm_x, norm_y, norm_z, foam]`
    /// - `[scratch_off ..)`: `[fft_scratch_re, fft_scratch_im]`
    buf: Vec<f32>,
}

impl OceanF32 {
    /// Builds a new display-precision (`f32`) spectral ocean patch evaluated at `t = 0`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new(params: OceanParams) -> Result<OceanF32, WaveError> {
        let mut ocean = Self::new_unstepped(params)?;
        ocean.step(0.0);
        Ok(ocean)
    }

    /// Builds an `f32` ocean patch without running the initial `t = 0` step so
    /// [`crate::OceanCascadesF32`] can step all three patches through one shared plan.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn new_unstepped(params: OceanParams) -> Result<OceanF32, WaveError> {
        let params = params.validate()?;
        let n = params.resolution;
        let total = n * n;
        let plan = FftPlanF32::new(n).map_err(|_| WaveError::InvalidParameter("resolution"))?;
        let scratch_len = plan.scratch_len_2d();
        let init = build_initial_spectrum(&params);
        let half_total = init.omega.len();

        let tables_len = TABLE_PLANES * half_total;
        let fields_len = FIELD_PLANES * total;
        let mut buf = vec![0.0_f32; tables_len + fields_len + 2 * scratch_len];
        copy_f64_to_f32(&mut buf[..6 * half_total], &init.tables);
        copy_f64_to_f32(&mut buf[6 * half_total..tables_len], &init.omega);
        buf[tables_len + 5 * total..tables_len + 6 * total].fill(1.0);

        Ok(OceanF32 {
            params,
            time: 0.0,
            initialized: false,
            plan,
            half_total,
            total,
            omega_f64: init.omega,
            phasors: PhasorStateF32::new(half_total),
            buf,
        })
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    fn field(&self, plane: usize) -> &[f32] {
        let start = TABLE_PLANES * self.half_total + plane * self.total;
        &self.buf[start..start + self.total]
    }

    /// Evaluates the ocean surface at absolute simulation time `t` (seconds).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(&mut self, t: f64) {
        if !self.prepare_spectrum(t) {
            return;
        }
        let total = self.total;
        let fields_off = TABLE_PLANES * self.half_total;
        let scratch_off = fields_off + FIELD_PLANES * total;
        let (before_scratch, scratch) = self.buf.split_at_mut(scratch_off);
        let scratch_half = scratch.len() / 2;
        let (sr, si) = scratch.split_at_mut(scratch_half);
        let (f01, f23) = before_scratch[fields_off..fields_off + 4 * total].split_at_mut(2 * total);
        let (h, dx) = f01.split_at_mut(total);
        let (dz, vel_y) = f23.split_at_mut(total);
        if self.params.choppiness == 0.0 {
            let _ = self.plan.ifft2d_soa_unnormalized(h, vel_y, sr, si);
            dx.fill(0.0);
            dz.fill(0.0);
        } else {
            let _ = self.plan.ifft2d_soa_unnormalized(h, dx, sr, si);
            let _ = self.plan.ifft2d_soa_unnormalized(dz, vel_y, sr, si);
        }
        self.finalize_surface();
    }

    /// Phase 1: advances per-bin phasors and fills packed SoA Fourier grids.
    /// Returns `false` if already evaluated at exact time `t`.
    pub(crate) fn prepare_spectrum(&mut self, t: f64) -> bool {
        if self.initialized && t == self.time {
            return false;
        }
        let dt = t - self.time;
        let prev_time = self.time;
        self.time = t;
        self.initialized = true;

        self.phasors.advance(&self.omega_f64, t, prev_time, dt);
        let m = self.half_total;
        let total = self.total;
        let (tables, rest) = self.buf.split_at_mut(TABLE_PLANES * m);
        let tbl = SpectrumTablesF32 {
            h0_re: &tables[0..m],
            h0_im: &tables[m..2 * m],
            h0c_re: &tables[2 * m..3 * m],
            h0c_im: &tables[3 * m..4 * m],
            chop_kx: &tables[4 * m..5 * m],
            chop_kz: &tables[5 * m..6 * m],
            omega: &tables[6 * m..7 * m],
            phasor_c: self.phasors.c(),
            phasor_s: self.phasors.s(),
        };
        let (f01, f23) = rest[..4 * total].split_at_mut(2 * total);
        let (h, dx) = f01.split_at_mut(total);
        let (dz, vel_y) = f23.split_at_mut(total);
        fill_packed_spectra_f32(
            self.params.resolution,
            self.params.choppiness == 0.0,
            &tbl,
            h,
            dx,
            dz,
            vel_y,
        );
        true
    }

    /// Returns mutable SoA FFT buffer pairs `(h, dx)` and `(dz, vel_y)` for
    /// batched execution across cascades.
    pub(crate) fn fft_buffers_mut(&mut self) -> (&mut [f32], &mut [f32], &mut [f32], &mut [f32]) {
        let total = self.total;
        let fields_off = TABLE_PLANES * self.half_total;
        let (f01, f23) = self.buf[fields_off..fields_off + 4 * total].split_at_mut(2 * total);
        let (h, dx) = f01.split_at_mut(total);
        let (dz, vel_y) = f23.split_at_mut(total);
        (h, dx, dz, vel_y)
    }

    /// Phase 3: computes SoA surface normals and whitecap foam from the
    /// transformed displacement grids.
    pub(crate) fn finalize_surface(&mut self) {
        let total = self.total;
        let fields_off = TABLE_PLANES * self.half_total;
        let fields = &mut self.buf[fields_off..fields_off + FIELD_PLANES * total];
        let (disp, out) = fields.split_at_mut(4 * total);
        let (f01, f23) = disp.split_at_mut(2 * total);
        let (h, dx) = f01.split_at_mut(total);
        let (dz, _) = f23.split_at_mut(total);
        if self.params.choppiness == 0.0 {
            dx.fill(0.0);
            dz.fill(0.0);
        }
        let (n01, n23) = out.split_at_mut(2 * total);
        let (norm_x, norm_y) = n01.split_at_mut(total);
        let (norm_z, foam) = n23.split_at_mut(total);
        compute_normals_and_foam_soa_f32(
            self.params.resolution,
            self.params.patch_size as f32,
            self.params.foam_threshold as f32,
            dx,
            h,
            dz,
            norm_x,
            norm_y,
            norm_z,
            foam,
        );
    }

    /// Parameters this display ocean patch was created with.
    pub fn params(&self) -> &OceanParams {
        &self.params
    }

    /// Current simulated time in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Per-vertex horizontal `Dx` displacement (m), row-major `N × N`.
    pub fn dx(&self) -> &[f32] {
        self.field(1)
    }

    /// Per-vertex surface elevation `h` (m), row-major `N × N`.
    pub fn height(&self) -> &[f32] {
        self.field(0)
    }

    /// Per-vertex horizontal `Dz` displacement (m), row-major `N × N`.
    pub fn dz(&self) -> &[f32] {
        self.field(2)
    }

    /// Per-vertex surface normal X component, row-major `N × N`.
    pub fn norm_x(&self) -> &[f32] {
        self.field(4)
    }

    /// Per-vertex surface normal Y component, row-major `N × N`.
    pub fn norm_y(&self) -> &[f32] {
        self.field(5)
    }

    /// Per-vertex surface normal Z component, row-major `N × N`.
    pub fn norm_z(&self) -> &[f32] {
        self.field(6)
    }

    /// Per-vertex whitecap foam coverage in `[0, 1]`, row-major `N × N`.
    pub fn foam(&self) -> &[f32] {
        self.field(7)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn world_to_grid(&self, x: f64, z: f64) -> (f64, f64) {
        invert_chop_f32(
            self.params.resolution,
            self.params.patch_size,
            self.params.choppiness,
            self.dx(),
            self.dz(),
            x,
            z,
        )
    }

    /// Surface height (m) at world `(x, z)` at the current time.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = self.world_to_grid(x, z);
        bilerp_f32(
            self.params.resolution,
            self.params.patch_size,
            self.height(),
            gx,
            gz,
        )
    }

    /// Surface foam intensity in `[0, 1]` at world `(x, z)` at the current time.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn foam_at(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = self.world_to_grid(x, z);
        bilerp_f32(
            self.params.resolution,
            self.params.patch_size,
            self.foam(),
            gx,
            gz,
        )
    }

    /// Approximate water surface orbital velocity `(vx, vy, vz)` (m/s) at world `(x, z)`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec3 {
        let (gx, gz) = self.world_to_grid(x, z);
        let vy = bilerp_f32(
            self.params.resolution,
            self.params.patch_size,
            self.field(3),
            gx,
            gz,
        );
        let h = bilerp_f32(
            self.params.resolution,
            self.params.patch_size,
            self.height(),
            gx,
            gz,
        );
        let (vx, vz) = orbital_horizontal_velocity(&self.params, h);
        Vec3::new(vx, vy, vz)
    }

    /// Significant wave height `H_s = 4 · √Var(h)` measured from the elevation grid (m).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn significant_wave_height(&self) -> f64 {
        let h = self.height();
        let n = h.len() as f64;
        if n <= 0.0 {
            return 0.0;
        }
        let mean = h.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
        let var = h
            .iter()
            .map(|&v| {
                let dy = f64::from(v) - mean;
                dy * dy
            })
            .sum::<f64>()
            / n;
        4.0 * float::sqrt(var)
    }

    /// Fraction of grid vertices carrying visible whitecap foam (`> 0.05`).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn foam_coverage(&self) -> f64 {
        let foam = self.foam();
        if foam.is_empty() {
            return 0.0;
        }
        let active = foam.iter().filter(|&&f| f > 0.05_f32).count();
        (active as f64) / (foam.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ocean;

    /// Verifies `OceanF32` matches the `f64` reference `Ocean` in elevation,
    /// horizontal chop, normals, foam, and orbital velocity across uniform
    /// phasor steps and zero-choppiness mode.
    #[test]
    fn ocean_f32_matches_f64_reference_and_zero_chop_shortcut() {
        let params = OceanParams::open_sea(11.0, 80.0, 200.0, 32, 42);
        let mut o64 = Ocean::new(params).expect("f64 ocean");
        let mut o32 = OceanF32::new(params).expect("f32 ocean");
        for step in 1..=40 {
            let t = (step as f64) * 0.05;
            o64.step(t);
            o32.step(t);
        }
        assert_eq!(o32.time(), o64.time());
        assert_eq!(o32.params(), o64.params());
        assert!((o32.significant_wave_height() - o64.significant_wave_height()).abs() <= 1e-3);
        assert!((o32.height_at(7.5, -13.25) - o64.height_at(7.5, -13.25)).abs() <= 1e-3);
        assert!((o32.foam_at(7.5, -13.25) - o64.foam_at(7.5, -13.25)).abs() <= 1e-3);
        assert!((o32.velocity_at(7.5, -13.25).y - o64.velocity_at(7.5, -13.25).y).abs() <= 1e-2);
        assert!((o32.foam_coverage() - o64.foam_coverage()).abs() <= 0.01);
        for (i, d64) in o64.displacement().iter().enumerate() {
            assert!((f64::from(o32.dx()[i]) - d64.x).abs() <= 1e-3);
            assert!((f64::from(o32.height()[i]) - d64.y).abs() <= 1e-3);
            assert!((f64::from(o32.dz()[i]) - d64.z).abs() <= 1e-3);
        }
        for (i, n64) in o64.normals().iter().enumerate() {
            assert!((f64::from(o32.norm_x()[i]) - n64.x).abs() <= 2e-3);
            assert!((f64::from(o32.norm_y()[i]) - n64.y).abs() <= 2e-3);
            assert!((f64::from(o32.norm_z()[i]) - n64.z).abs() <= 2e-3);
        }

        // Zero choppiness uses the single-FFT shortcut with zero dx/dz.
        let mut no_chop = params;
        no_chop.choppiness = 0.0;
        let mut f32_nc = OceanF32::new(no_chop).expect("f32 no chop");
        f32_nc.step(1.25);
        assert!(f32_nc.dx().iter().all(|&v| v == 0.0));
        assert!(f32_nc.dz().iter().all(|&v| v == 0.0));
        assert!(f32_nc.significant_wave_height() > 0.5);
    }
}
