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
use core::f64::consts::{FRAC_1_SQRT_2, TAU};

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::{Complex, FftPlan, Vec3};

use crate::error::WaveError;
use crate::ocean_grid::{bilerp_f64, bilerp_vec3, compute_normals_and_foam, invert_chop};
pub use crate::ocean_params::{OceanParams, OceanSnapshot};
use crate::spectrum::{dispersion_omega, jonswap_parameters, wave_spectrum_2d, wavelength};

/// One periodic Tessendorf FFT ocean patch.
#[derive(Debug, Clone)]
pub struct Ocean {
    params: OceanParams,
    time: f64,
    plan: FftPlan,
    /// Initial complex spectrum `h̃_0(k)` (row-major `N × N`).
    h0: Vec<Complex>,
    /// Pre-indexed conjugate partner `h̃_0^*(-k)` to avoid index arithmetic per step.
    h0_conj_neg: Vec<Complex>,
    /// Precomputed dispersion angular frequency `ω(k)` for each bin.
    omega: Vec<f64>,
    /// `chop * kx / |k|` per bin (zero at DC and Nyquist).
    chop_kx: Vec<f64>,
    /// `chop * kz / |k|` per bin (zero at DC and Nyquist).
    chop_kz: Vec<f64>,
    /// Scratch buffers reused across `step` calls (zero per-step allocation).
    buf_a: Vec<Complex>,
    buf_b: Vec<Complex>,
    fft_scratch: Vec<Complex>,
    /// Spatial 3D displacement `(Dx, h, Dz)` per grid vertex.
    disp: Vec<Vec3>,
    /// Spatial vertical surface velocity `dh/dt` (m/s) per grid vertex.
    vel_y: Vec<f64>,
    /// Spatial upward unit surface normals per grid vertex.
    normals: Vec<Vec3>,
    /// Spatial whitecap foam factor `[0, 1]` from the horizontal Jacobian.
    foam: Vec<f64>,
}

impl Ocean {
    /// Builds a new spectral ocean patch and evaluates it at `t = 0`.
    pub fn new(params: OceanParams) -> Result<Ocean, WaveError> {
        let params = params.validate()?;
        let n = params.resolution;
        let total = n * n;
        let plan = FftPlan::new(n).map_err(|_| WaveError::InvalidParameter("resolution"))?;

        let dk = TAU / params.patch_size;
        let dk2 = dk * dk;
        let half = n / 2;

        let mut rng = Rng::new(params.seed);
        let mut h0 = vec![Complex::ZERO; total];
        let mut omega = vec![0.0_f64; total];
        let mut chop_kx = vec![0.0_f64; total];
        let mut chop_kz = vec![0.0_f64; total];

        for iz in 0..n {
            let mz = if iz <= half {
                iz as isize
            } else {
                iz as isize - n as isize
            };
            let kz = (mz as f64) * dk;
            for ix in 0..n {
                let mx = if ix <= half {
                    ix as isize
                } else {
                    ix as isize - n as isize
                };
                let kx = (mx as f64) * dk;
                let idx = iz * n + ix;

                let k = float::sqrt(kx * kx + kz * kz);
                if k <= 1e-12 || k < params.k_min || k >= params.k_max {
                    // Consume two normals anyway? No — skip DC/out-of-band deterministically.
                    continue;
                }
                let w = dispersion_omega(k, params.depth);
                omega[idx] = w;
                if ix != half {
                    chop_kx[idx] = params.choppiness * (kx / k);
                }
                if iz != half {
                    chop_kz[idx] = params.choppiness * (kz / k);
                }

                let psi = wave_spectrum_2d(
                    kx,
                    kz,
                    params.wind_speed,
                    params.wind_dir,
                    params.fetch,
                    params.depth,
                    params.spectrum,
                    params.swell,
                );
                if psi > 0.0 {
                    // E[|h0(k)|²] = 0.5 * Ψ(k) * Δk² so E[|h̃(k,t)|²] = 0.5*(Ψ(k)+Ψ(-k))*Δk²,
                    // summing over all k to exact m0 = ∬ Ψ(k) d²k.
                    let amp = float::sqrt(0.5 * psi * dk2);
                    let xi_r = rng.normal() * FRAC_1_SQRT_2;
                    let xi_i = rng.normal() * FRAC_1_SQRT_2;
                    h0[idx] = Complex::new(xi_r * amp, xi_i * amp);
                }
            }
        }

        let mut h0_conj_neg = vec![Complex::ZERO; total];
        for iz in 0..n {
            let neg_z = (n - iz) % n;
            for ix in 0..n {
                let neg_x = (n - ix) % n;
                h0_conj_neg[iz * n + ix] = h0[neg_z * n + neg_x].conj();
            }
        }

        let mut ocean = Ocean {
            params,
            time: 0.0,
            plan,
            h0,
            h0_conj_neg,
            omega,
            chop_kx,
            chop_kz,
            buf_a: vec![Complex::ZERO; total],
            buf_b: vec![Complex::ZERO; total],
            fft_scratch: vec![Complex::ZERO; total],
            disp: vec![Vec3::ZERO; total],
            vel_y: vec![0.0; total],
            normals: vec![Vec3::new(0.0, 1.0, 0.0); total],
            foam: vec![0.0; total],
        };
        ocean.step(0.0);
        Ok(ocean)
    }

    /// Evaluates the ocean surface at absolute simulation time `t` (seconds).
    pub fn step(&mut self, t: f64) {
        self.time = t;
        let n = self.params.resolution;
        let half = n / 2;

        // Fill Hermitian-paired Fourier modes for rows 0..=N/2 and mirror to
        // rows N/2+1..N so we only evaluate `sin_cos` on half the grid.
        for iz in 0..=half {
            let row = iz * n;
            let neg_z = (n - iz) % n;
            let neg_row = neg_z * n;
            let max_ix = if iz == 0 || iz == half { half + 1 } else { n };
            for ix in 0..max_ix {
                let idx = row + ix;
                let w = self.omega[idx];
                let (h_re, h_im, dh_re, dh_im) = if w == 0.0 {
                    (0.0, 0.0, 0.0, 0.0)
                } else {
                    let (s, c) = float::sin_cos(w * t);
                    // e^{-i ω t} = c - i s; e^{+i ω t} = c + i s
                    let a = self.h0[idx];
                    let b = self.h0_conj_neg[idx];
                    let p_re = a.re * c + a.im * s;
                    let p_im = a.im * c - a.re * s;
                    let q_re = b.re * c - b.im * s;
                    let q_im = b.im * c + b.re * s;
                    let h_re = p_re + q_re;
                    let h_im = p_im + q_im;
                    // ∂h̃/∂t = -i ω (a e^{-iωt} - b e^{+iωt})
                    let d_re = p_re - q_re;
                    let d_im = p_im - q_im;
                    let dh_re = w * d_im;
                    let dh_im = -w * d_re;
                    (h_re, h_im, dh_re, dh_im)
                };

                // Pack buf_a = H + i·Dx_hat where Dx_hat = +i·chop_kx·H => i·Dx_hat = -chop_kx·H.
                let ckx = self.chop_kx[idx];
                let scale_a = 1.0 - ckx;
                self.buf_a[idx] = Complex::new(h_re * scale_a, h_im * scale_a);

                // Pack buf_b = Dz_hat + i·dHdt where Dz_hat = +i·chop_kz·H = (-chop_kz·h_im, +chop_kz·h_re).
                let ckz = self.chop_kz[idx];
                let dz_re = -ckz * h_im;
                let dz_im = ckz * h_re;
                self.buf_b[idx] = Complex::new(dz_re - dh_im, dz_im + dh_re);

                // Mirror to conjugate partner (-kx, -kz) when distinct.
                let neg_x = (n - ix) % n;
                let neg_idx = neg_row + neg_x;
                if neg_idx != idx {
                    // H(-k) = conj(H(k)); chop(-k) = -chop(k); dHdt(-k) = conj(dHdt(k)).
                    let scale_neg = 1.0 + ckx;
                    self.buf_a[neg_idx] = Complex::new(h_re * scale_neg, -h_im * scale_neg);
                    self.buf_b[neg_idx] = Complex::new(dz_re + dh_im, -dz_im + dh_re);
                }
            }
        }

        let _ = self
            .plan
            .ifft2d_square_unnormalized(&mut self.buf_a, &mut self.fft_scratch);
        let _ = self
            .plan
            .ifft2d_square_unnormalized(&mut self.buf_b, &mut self.fft_scratch);

        let total = n * n;
        for i in 0..total {
            let a = self.buf_a[i];
            let b = self.buf_b[i];
            self.disp[i] = Vec3::new(a.im, a.re, b.re);
            self.vel_y[i] = b.im;
        }

        compute_normals_and_foam(
            self.params.resolution,
            self.params.patch_size,
            self.params.foam_threshold,
            &self.disp,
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

    /// Bilinearly interpolated displacement `(Dx, h, Dz)` at grid coordinates `(x, z)`.
    pub fn sample_displacement(&self, x: f64, z: f64) -> Vec3 {
        bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.disp,
            x,
            z,
        )
    }

    /// Surface height (m) at world `(x, z)` at the current time, accounting
    /// for horizontal choppiness via two fixed-point inversion steps.
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = self.invert_chop(x, z);
        bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.disp,
            gx,
            gz,
        )
        .y
    }

    /// Surface normal at world `(x, z)` at the current time.
    pub fn normal_at(&self, x: f64, z: f64) -> Vec3 {
        let (gx, gz) = self.invert_chop(x, z);
        let n = bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.normals,
            gx,
            gz,
        );
        let len = n.length();
        if len > 1e-12 {
            Vec3::new(n.x / len, n.y / len, n.z / len)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        }
    }

    /// Surface foam intensity in `[0, 1]` at world `(x, z)` at the current time.
    pub fn foam_at(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = self.invert_chop(x, z);
        bilerp_f64(
            self.params.resolution,
            self.params.patch_size,
            &self.foam,
            gx,
            gz,
        )
    }

    /// Approximate water surface orbital velocity `(vx, vy, vz)` (m/s) at
    /// world `(x, z)` for buoyancy and floating-object drift.
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec3 {
        let (gx, gz) = self.invert_chop(x, z);
        let vy = bilerp_f64(
            self.params.resolution,
            self.params.patch_size,
            &self.vel_y,
            gx,
            gz,
        );
        let h = bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.disp,
            gx,
            gz,
        )
        .y;
        // Progressive linear wave horizontal orbital speed at the surface is
        // in phase with elevation: u = h · ω_p / tanh(k_p · depth) along wind_dir.
        let (_, omega_p, _) = jonswap_parameters(self.params.wind_speed, self.params.fetch);
        let lam = wavelength(TAU / omega_p.max(1e-3), self.params.depth);
        let kp = if lam > 1e-6 { TAU / lam } else { 0.1 };
        let kh = kp * self.params.depth;
        let t = if !self.params.depth.is_finite() || kh > 20.0 {
            1.0
        } else {
            float::tanh(kh).max(0.15)
        };
        let u_horiz = h * (omega_p / t);
        let (s, c) = float::sin_cos(self.params.wind_dir);
        Vec3::new(u_horiz * c, vy, u_horiz * s)
    }

    /// Significant wave height `H_s = 4 · √Var(h)` measured directly from the
    /// current spatial surface elevation grid (metres).
    pub fn significant_wave_height(&self) -> f64 {
        let n = self.disp.len() as f64;
        if n <= 0.0 {
            return 0.0;
        }
        let mean = self.disp.iter().map(|d| d.y).sum::<f64>() / n;
        let var = self
            .disp
            .iter()
            .map(|d| {
                let dy = d.y - mean;
                dy * dy
            })
            .sum::<f64>()
            / n;
        4.0 * float::sqrt(var)
    }

    /// Fraction of grid vertices currently carrying visible whitecap foam (`> 0.05`).
    pub fn foam_coverage(&self) -> f64 {
        if self.foam.is_empty() {
            return 0.0;
        }
        let active = self.foam.iter().filter(|&&f| f > 0.05).count();
        (active as f64) / (self.foam.len() as f64)
    }

    fn invert_chop(&self, x: f64, z: f64) -> (f64, f64) {
        invert_chop(
            self.params.resolution,
            self.params.patch_size,
            self.params.choppiness,
            &self.disp,
            x,
            z,
        )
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
}
