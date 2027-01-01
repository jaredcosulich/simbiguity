//! Spectral ocean and lake surface via Tessendorf's inverse FFT.
//!
//! Builds a tiling square patch of water from the JONSWAP or Pierson–Moskowitz
//! wave spectrum ([`crate::spectrum`]), steps every Fourier mode analytically
//! using the finite-depth dispersion relation `ω² = g·k·tanh(k·h)`, and
//! transforms back to spatial height, horizontal chop displacement, surface
//! normals, vertical velocity and Jacobian whitecap foam in two packed 2D
//! inverse FFTs per step.
//!
//! [`OceanCascades`] combines three non-repeating patch scales (swell,
//! wind waves and fine chop) with disjoint wavenumber bands so total variance
//! is conserved with zero double-counting and no visible tiling to the horizon.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{FftPlan, Vec3};

use crate::error::WaveError;
use crate::ocean_normals_f64::compute_normals_and_foam_soa_f64;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use crate::ocean_normals_f64::compute_normals_and_foam_soa_f64_rows;
pub use crate::ocean_params::{OceanParams, OceanSnapshot};
use crate::ocean_phasor_f64::{
    fill_packed_spectra_f64, rotate_and_fill_packed_spectra_f64, SpectrumTablesF64,
};
use crate::ocean_phasor_state_f64::PhasorStateF64;
use crate::ocean_spectrum::{build_initial_spectrum, detect_active_max_z};

/// Result of preparing a single cascade for parallel stepping at time `t`.
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
#[derive(Debug, Clone, Copy)]
pub(crate) enum ParallelStepPlan {
    /// Cascade was already evaluated at exact time `t`.
    Skipped,
    /// Spectrum has zero energy; spatial buffers were cleared.
    Flat,
    /// Active rows `0..=max_z` need spectrum fill and inverse FFTs.
    Active {
        max_z: usize,
        fused_renorm: Option<bool>,
    },
}

/// Disjoint row band of one [`Ocean`] patch prepared for parallel normal and
/// foam finalisation.
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
pub(crate) struct SurfaceFinalizeBand<'a> {
    params: OceanParams,
    z_start: usize,
    z_end: usize,
    dx: &'a [f64],
    h: &'a [f64],
    dz: &'a [f64],
    disp: &'a mut [Vec3],
    normals: &'a mut [Vec3],
    foam: &'a mut [f64],
}

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
impl SurfaceFinalizeBand<'_> {
    /// Evaluates displacement, unit normals, and Jacobian whitecap foam for
    /// this band's row range `z_start..z_end`.
    pub(crate) fn finalize(&mut self) {
        compute_normals_and_foam_soa_f64_rows(
            self.params.resolution,
            self.params.patch_size,
            self.params.foam_threshold,
            self.z_start,
            self.z_end,
            self.dx,
            self.h,
            self.dz,
            self.disp,
            self.normals,
            self.foam,
        );
    }
}

/// One periodic Tessendorf FFT ocean patch.
#[derive(Debug, Clone)]
pub struct Ocean {
    pub(crate) params: OceanParams,
    time: f64,
    initialized: bool,
    /// Largest upper-half row `iz` with non-zero spectrum energy (`None` if flat).
    active_max_z: Option<usize>,
    plan: FftPlan,
    /// Upper-half SoA initial complex spectrum `h̃_0(k)` (length `(N/2 + 1) * N`).
    pub(crate) h0_re: Vec<f64>,
    pub(crate) h0_im: Vec<f64>,
    /// Upper-half conjugate partner `h̃_0^*(-k)`.
    pub(crate) h0c_re: Vec<f64>,
    pub(crate) h0c_im: Vec<f64>,
    /// Precomputed dispersion angular frequency `ω(k)` for each upper-half bin.
    pub(crate) omega: Vec<f64>,
    /// `chop * kx / |k|` per upper-half bin (zero at DC and Nyquist).
    pub(crate) chop_kx: Vec<f64>,
    /// `chop * kz / |k|` per upper-half bin (zero at DC and Nyquist).
    pub(crate) chop_kz: Vec<f64>,
    /// Per-bin phasor `(cos(ωt), sin(ωt))` recurrence state.
    pub(crate) phasors: PhasorStateF64,
    /// SoA FFT buffers reused across `step` calls (`buf_a_re = h`, `buf_a_im = Dx`,
    /// `buf_b_re = Dz`, `buf_b_im = vel_y` after inverse 2D FFT).
    pub(crate) buf_a_re: Vec<f64>,
    pub(crate) buf_a_im: Vec<f64>,
    pub(crate) buf_b_re: Vec<f64>,
    pub(crate) buf_b_im: Vec<f64>,
    /// Tiny L1-resident scratch buffers (`8 * N`) for zero-alloc 2D SoA FFTs.
    fft_scratch_re: Vec<f64>,
    fft_scratch_im: Vec<f64>,
    /// Spatial 3D displacement `(Dx, h, Dz)` per grid vertex.
    pub(crate) disp: Vec<Vec3>,
    /// Spatial upward unit surface normals per grid vertex.
    pub(crate) normals: Vec<Vec3>,
    /// Spatial whitecap foam factor `[0, 1]` from the horizontal Jacobian.
    pub(crate) foam: Vec<f64>,
}

impl Ocean {
    /// Builds a new spectral ocean patch and evaluates it at `t = 0`.
    pub fn new(params: OceanParams) -> Result<Ocean, WaveError> {
        let params = params.validate()?;
        let n = params.resolution;
        let total = n * n;
        let plan = FftPlan::new(n).map_err(|_| WaveError::InvalidParameter("resolution"))?;
        let scratch_len = plan.scratch_len_2d();
        let init = build_initial_spectrum(&params);
        let half_total = init.omega.len();
        let h0_re = init.tables[0..half_total].to_vec();
        let h0_im = init.tables[half_total..2 * half_total].to_vec();
        let h0c_re = init.tables[2 * half_total..3 * half_total].to_vec();
        let h0c_im = init.tables[3 * half_total..4 * half_total].to_vec();
        let active_max_z = detect_active_max_z(n, &h0_re, &h0_im, &h0c_re, &h0c_im);

        let mut ocean = Ocean {
            params,
            time: 0.0,
            initialized: false,
            active_max_z,
            plan,
            h0_re,
            h0_im,
            h0c_re,
            h0c_im,
            omega: init.omega,
            chop_kx: init.tables[4 * half_total..5 * half_total].to_vec(),
            chop_kz: init.tables[5 * half_total..6 * half_total].to_vec(),
            phasors: PhasorStateF64::new(half_total),
            buf_a_re: vec![0.0_f64; total],
            buf_a_im: vec![0.0_f64; total],
            buf_b_re: vec![0.0_f64; total],
            buf_b_im: vec![0.0_f64; total],
            fft_scratch_re: vec![0.0_f64; scratch_len],
            fft_scratch_im: vec![0.0_f64; scratch_len],
            disp: vec![Vec3::ZERO; total],
            normals: vec![Vec3::new(0.0, 1.0, 0.0); total],
            foam: vec![0.0; total],
        };
        ocean.step(0.0);
        Ok(ocean)
    }

    /// Evaluates the ocean surface at absolute simulation time `t` (seconds).
    pub fn step(&mut self, t: f64) {
        if !self.prepare_spectrum(t) {
            return;
        }
        let plan = &self.plan;
        if let Some(max_z) = self.active_max_z {
            run_banded_ffts_raw(
                plan,
                self.params.choppiness == 0.0,
                max_z,
                &mut self.buf_a_re,
                &mut self.buf_a_im,
                &mut self.buf_b_re,
                &mut self.buf_b_im,
                &mut self.fft_scratch_re,
                &mut self.fft_scratch_im,
            );
        }
        self.finalize_surface();
    }

    /// Runs this patch's banded 2D inverse FFTs using an external shared
    /// [`FftPlan`] and scratch pair (used by serial [`OceanCascades`]).
    pub(crate) fn run_banded_ffts(
        &mut self,
        plan: &FftPlan,
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) {
        let Some(max_z) = self.active_max_z else {
            return;
        };
        run_banded_ffts_raw(
            plan,
            self.params.choppiness == 0.0,
            max_z,
            &mut self.buf_a_re,
            &mut self.buf_a_im,
            &mut self.buf_b_re,
            &mut self.buf_b_im,
            scratch_re,
            scratch_im,
        );
    }

    /// Phase 1: advances per-bin phasors and fills packed SoA Fourier buffers.
    /// Returns `false` if already evaluated at exact time `t`.
    pub(crate) fn prepare_spectrum(&mut self, t: f64) -> bool {
        if self.initialized && t == self.time {
            return false;
        }
        let dt = t - self.time;
        let prev_time = self.time;
        self.time = t;
        self.initialized = true;

        let Some(max_z) = self.active_max_z else {
            self.buf_a_re.fill(0.0);
            self.buf_a_im.fill(0.0);
            self.buf_b_re.fill(0.0);
            self.buf_b_im.fill(0.0);
            return true;
        };

        let n = self.params.resolution;
        let active_len = (max_z + 1) * n;
        let tbl = SpectrumTablesF64 {
            h0_re: &self.h0_re,
            h0_im: &self.h0_im,
            h0c_re: &self.h0c_re,
            h0c_im: &self.h0c_im,
            omega: &self.omega,
            chop_kx: &self.chop_kx,
            chop_kz: &self.chop_kz,
        };
        if let Some(renorm) =
            self.phasors
                .prepare_fused_step(&self.omega, active_len, t, prev_time, dt)
        {
            rotate_and_fill_packed_spectra_f64(
                n,
                max_z,
                self.params.choppiness == 0.0,
                renorm,
                &tbl,
                &mut self.phasors,
                &mut self.buf_a_re,
                &mut self.buf_a_im,
                &mut self.buf_b_re,
                &mut self.buf_b_im,
            );
        } else {
            fill_packed_spectra_f64(
                n,
                max_z,
                self.params.choppiness == 0.0,
                &tbl,
                &self.phasors.c,
                &self.phasors.s,
                &mut self.buf_a_re,
                &mut self.buf_a_im,
                &mut self.buf_b_re,
                &mut self.buf_b_im,
            );
        }
        true
    }

    /// Returns mutable SoA FFT buffers `(buf_a_re, buf_a_im, buf_b_re, buf_b_im)`
    /// for parallel execution across cascades.
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    pub(crate) fn fft_buffers_mut(&mut self) -> (&mut [f64], &mut [f64], &mut [f64], &mut [f64]) {
        (
            &mut self.buf_a_re,
            &mut self.buf_a_im,
            &mut self.buf_b_re,
            &mut self.buf_b_im,
        )
    }

    /// Zeroes horizontal displacement buffers when `choppiness == 0.0`.
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    pub(crate) fn zero_choppiness_if_needed(&mut self) {
        if self.params.choppiness == 0.0 {
            self.buf_a_im.fill(0.0);
            self.buf_b_re.fill(0.0);
        }
    }

    /// Prepares time/phasor state for a parallel cascade step without filling
    /// Fourier buffers yet.
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    pub(crate) fn begin_parallel_step(&mut self, t: f64) -> ParallelStepPlan {
        if self.initialized && t == self.time {
            return ParallelStepPlan::Skipped;
        }
        let dt = t - self.time;
        let prev_time = self.time;
        self.time = t;
        self.initialized = true;

        let Some(max_z) = self.active_max_z else {
            self.buf_a_re.fill(0.0);
            self.buf_a_im.fill(0.0);
            self.buf_b_re.fill(0.0);
            self.buf_b_im.fill(0.0);
            return ParallelStepPlan::Flat;
        };

        let active_len = (max_z + 1) * self.params.resolution;
        let fused_renorm =
            self.phasors
                .prepare_fused_step(&self.omega, active_len, t, prev_time, dt);
        ParallelStepPlan::Active {
            max_z,
            fused_renorm,
        }
    }

    /// Splits this patch into disjoint [`SurfaceFinalizeBand`] row bands
    /// (8 bands when `resolution >= 8`, 4 when `>= 4`, else 1 band) so worker
    /// threads can compute normals and foam concurrently with full utilisation.
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    pub(crate) fn push_finalize_bands_mut<'a>(
        &'a mut self,
        out: &mut Vec<SurfaceFinalizeBand<'a>>,
    ) {
        let n = self.params.resolution;
        let bands = if n >= 8 {
            8usize
        } else if n >= 4 {
            4usize
        } else {
            1usize
        };
        let rows_per = n / bands;
        let mut disp_rest = self.disp.as_mut_slice();
        let mut norm_rest = self.normals.as_mut_slice();
        let mut foam_rest = self.foam.as_mut_slice();
        for b in 0..bands {
            let z_start = b * rows_per;
            let z_end = if b + 1 == bands {
                n
            } else {
                (b + 1) * rows_per
            };
            let cells = (z_end - z_start) * n;
            let (d, dr) = disp_rest.split_at_mut(cells);
            let (nm, nr) = norm_rest.split_at_mut(cells);
            let (fm, fr) = foam_rest.split_at_mut(cells);
            disp_rest = dr;
            norm_rest = nr;
            foam_rest = fr;
            out.push(SurfaceFinalizeBand {
                params: self.params,
                z_start,
                z_end,
                dx: &self.buf_a_im,
                h: &self.buf_a_re,
                dz: &self.buf_b_re,
                disp: d,
                normals: nm,
                foam: fm,
            });
        }
    }

    /// Phase 3: computes `disp`, `normals`, and `foam` directly from the
    /// transformed SoA displacement grids using [`F64x2`] SIMD.
    pub(crate) fn finalize_surface(&mut self) {
        if self.params.choppiness == 0.0 {
            self.buf_a_im.fill(0.0);
            self.buf_b_re.fill(0.0);
        }
        compute_normals_and_foam_soa_f64(
            self.params.resolution,
            self.params.patch_size,
            self.params.foam_threshold,
            &self.buf_a_im,
            &self.buf_a_re,
            &self.buf_b_re,
            &mut self.disp,
            &mut self.normals,
            &mut self.foam,
        );
    }

    /// Parameters this ocean patch was created with.
    pub fn params(&self) -> &OceanParams {
        &self.params
    }

    /// Current simulated time in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Per-vertex 3D displacement `(Dx, h, Dz)` in metres, row-major `N × N`.
    pub fn displacement(&self) -> &[Vec3] {
        &self.disp
    }

    /// Per-vertex upward unit surface normals, row-major `N × N`.
    pub fn normals(&self) -> &[Vec3] {
        &self.normals
    }

    /// Per-vertex whitecap foam coverage in `[0, 1]`, row-major `N × N`.
    pub fn foam(&self) -> &[f64] {
        &self.foam
    }
}

#[allow(clippy::too_many_arguments)]
fn run_banded_ffts_raw(
    plan: &FftPlan,
    no_chop: bool,
    max_z: usize,
    a_re: &mut [f64],
    a_im: &mut [f64],
    b_re: &mut [f64],
    b_im: &mut [f64],
    scratch_re: &mut [f64],
    scratch_im: &mut [f64],
) {
    if no_chop {
        let _ = plan.ifft2d_soa_unnormalized_banded(a_re, b_im, scratch_re, scratch_im, max_z);
    } else {
        let _ = plan.ifft2d_soa_unnormalized_banded(a_re, a_im, scratch_re, scratch_im, max_z);
        let _ = plan.ifft2d_soa_unnormalized_banded(b_re, b_im, scratch_re, scratch_im, max_z);
    }
}

impl Simulation for Ocean {
    type State = Vec<Vec3>;
    type Input = ();

    fn step(&mut self, dt: Seconds) {
        let next = self.time + dt.0;
        Ocean::step(self, next);
    }

    fn apply(&mut self, _input: ()) {}

    fn state(&self) -> &Vec<Vec3> {
        &self.disp
    }
}

impl Snapshot for Ocean {
    type Snapshot = OceanSnapshot;

    fn snapshot(&self) -> OceanSnapshot {
        OceanSnapshot {
            params: self.params,
            time: self.time,
        }
    }

    fn restore(&mut self, state: &OceanSnapshot) {
        if state.params != self.params {
            if let Ok(rebuilt) = Ocean::new(state.params) {
                *self = rebuilt;
            }
        }
        self.step(state.time);
    }
}

pub use crate::cascades::{OceanCascades, DEFAULT_CASCADE_SIZES};

#[cfg(test)]
mod tests {
    use simbiguity_math::float;

    use super::*;
    use crate::spectrum::SpectrumKind;

    /// Plan acceptance test: a fully developed Pierson–Moskowitz sea at 10 m/s
    /// wind produces significant wave height `H_s = 2.14 m ± 5%` measured
    /// directly from the spatial surface elevation grid.
    #[test]
    fn pierson_moskowitz_significant_height_10ms() {
        let mut params = OceanParams::open_sea(10.0, 500.0, 512.0, 128, 101);
        params.spectrum = SpectrumKind::PiersonMoskowitz;
        params.choppiness = 0.0;
        // Average H_s^2 (variance) across 8 independent realisations so finite
        // Fourier bin sampling variance does not add statistical noise.
        let mut mean_hs_sq = 0.0;
        for seed in 1..=8u64 {
            let mut p = params;
            p.seed = seed * 97;
            let mut ocean = Ocean::new(p).expect("valid PM ocean");
            ocean.step(3.5);
            let hs = ocean.significant_wave_height();
            mean_hs_sq += hs * hs;
        }
        let hs = float::sqrt(mean_hs_sq / 8.0);
        let expected = 2.14;
        let rel_err = (hs - expected).abs() / expected;
        assert!(
            rel_err <= 0.05,
            "expected Pierson-Moskowitz H_s = {expected:.2} m ± 5% at 10 m/s, got {hs:.4} m ({:.2}%)",
            rel_err * 100.0
        );
    }

    /// Same seed and time always produce bit-identical displacement, normals
    /// and foam, and `Simulation` + `Snapshot` restore exact state.
    #[test]
    fn ocean_simulation_and_snapshot_roundtrip() {
        let params = OceanParams::open_sea(9.5, 80.0, 180.0, 32, 42);
        let mut a = Ocean::new(params).expect("ocean a");
        let mut b = Ocean::new(params).expect("ocean b");

        Simulation::step(&mut a, Seconds(1.25));
        Simulation::step(&mut a, Seconds(0.75));
        b.step(2.0);
        assert_eq!(a.time(), 2.0);
        assert_eq!(a.displacement(), b.displacement());
        assert_eq!(a.normals(), b.normals());
        assert_eq!(a.foam(), b.foam());

        let snap = a.snapshot();
        a.step(9.0);
        assert_ne!(a.displacement(), b.displacement());
        a.restore(&snap);
        assert_eq!(a.displacement(), b.displacement());
        assert_eq!(a.state().len(), 32 * 32);
        assert!(a.normal_at(5.0, 7.0).y > 0.0);
        assert!(a.sample_displacement(5.0, 7.0).y.is_finite());
        assert!((0.0..=1.0).contains(&a.foam_at(5.0, 7.0)));
    }

    /// Uniform-`dt` phasor recurrence matches direct `sin_cos` evaluation
    /// across multiple renormalisation intervals (140 steps), and
    /// `choppiness == 0.0` takes the single-FFT shortcut with zero horizontal
    /// displacement.
    #[test]
    fn ocean_phasor_recurrence_and_zero_chop_shortcut_match_reference() {
        let params = OceanParams::open_sea(11.0, 80.0, 200.0, 32, 77);
        let mut stepped = Ocean::new(params).expect("stepped");
        let dt = 0.05;
        for s in 1..=140 {
            stepped.step((s as f64) * dt);
        }
        let mut direct = Ocean::new(params).expect("direct");
        direct.step(140.0 * dt);
        for (a, b) in stepped
            .displacement()
            .iter()
            .zip(direct.displacement().iter())
        {
            assert!((a.x - b.x).abs() <= 1e-9);
            assert!((a.y - b.y).abs() <= 1e-9);
            assert!((a.z - b.z).abs() <= 1e-9);
        }

        let mut no_chop = params;
        no_chop.choppiness = 0.0;
        let mut flat_h = Ocean::new(no_chop).expect("no chop");
        flat_h.step(1.5);
        for d in flat_h.displacement() {
            assert_eq!(d.x, 0.0);
            assert_eq!(d.z, 0.0);
        }
        assert!(flat_h.significant_wave_height() > 0.5);
        assert!(flat_h.velocity_at(1.0, 2.0).y.is_finite());
    }
}
