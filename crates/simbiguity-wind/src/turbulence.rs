//! Synthetic Kaimal-spectrum atmospheric turbulence with Taylor's frozen-eddy
//! advection.
//!
//! Neutral surface-layer velocity fluctuations follow the Kaimal et al. (1972)
//! spectrum (`n S_u(n) / u*² = 105 f / (1 + 33 f)^{5/3}`), giving textbook
//! root-mean-square intensity ratios `σ_u / u* ≈ 2.4`, `σ_v / u* ≈ 1.9`, and
//! `σ_w / u* ≈ 1.25` (Stull 1988, §9.5; Panofsky & Dutton 1984).
//!
//! A periodic 2D spectral tile is synthesized once from a seeded [`Rng`] via
//! [`simbiguity_math::fft::ifft2d`] and advected downwind at the mean wind
//! velocity (`x_eff = x − U · t`), so visible gust patches roll across the
//! terrain at the mean wind speed and remain bit-identical across native and
//! WebAssembly builds.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::fft::{ifft2d, Complex};
use simbiguity_math::float::{floor, powf, sqrt};
use simbiguity_math::{Vec2, Vec3};

/// Standard neutral surface-layer longitudinal turbulence ratio `σ_u / u*`.
pub const SIGMA_U_OVER_USTAR: f64 = 2.4;

/// Standard neutral surface-layer lateral turbulence ratio `σ_v / u*`.
pub const SIGMA_V_OVER_USTAR: f64 = 1.9;

/// Standard neutral surface-layer vertical turbulence ratio `σ_w / u*`.
pub const SIGMA_W_OVER_USTAR: f64 = 1.25;

/// Default periodic spectral tile resolution (`N × N`, power of two).
pub const TURBULENCE_GRID_N: usize = 64;

/// Default physical side length (m) of the periodic spectral tile.
pub const TURBULENCE_TILE_SPAN_M: f64 = 256.0;

/// Pre-synthesized periodic Kaimal turbulence tile normalized to unit friction
/// velocity (`u* = 1 m/s`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpectralTurbulence {
    n: usize,
    tile_span_m: f64,
    /// Along-wind fluctuation normalized to `σ = SIGMA_U_OVER_USTAR` (for `u* = 1`).
    u_along: Vec<f64>,
    /// Cross-wind fluctuation normalized to `σ = SIGMA_V_OVER_USTAR` (for `u* = 1`).
    u_cross: Vec<f64>,
    /// Vertical fluctuation normalized to `σ = SIGMA_W_OVER_USTAR` (for `u* = 1`).
    u_vert: Vec<f64>,
}

impl SpectralTurbulence {
    /// Generates a deterministic Kaimal-spectrum turbulence tile from `seed`.
    pub(crate) fn generate(seed: u64, n: usize, tile_span_m: f64) -> Self {
        let mut rng = Rng::new(seed ^ 0x517C_C1B7_2722_0A95);
        // Integral length scales for neutral 10 m surface layer (Kaimal 1972).
        let u_along =
            synthesize_kaimal_component(&mut rng, n, tile_span_m, 33.0, 10.0, SIGMA_U_OVER_USTAR);
        let u_cross =
            synthesize_kaimal_component(&mut rng, n, tile_span_m, 9.5, 10.0, SIGMA_V_OVER_USTAR);
        let u_vert =
            synthesize_kaimal_component(&mut rng, n, tile_span_m, 5.3, 10.0, SIGMA_W_OVER_USTAR);
        Self {
            n,
            tile_span_m,
            u_along,
            u_cross,
            u_vert,
        }
    }

    /// Evaluates the normalized `(u_along, u_vert, u_cross)` fluctuation vector
    /// (for `u* = 1`) at world horizontal coordinates `(x, z)` shifted by
    /// frozen-turbulence advection `(advection.x, advection.y)`.
    #[inline]
    pub(crate) fn sample_local(&self, x: f64, z: f64, advection: Vec2) -> (f64, f64, f64) {
        let sx = x - advection.x;
        let sz = z - advection.y;
        let n_f = self.n as f64;
        let u = wrap_unit(sx / self.tile_span_m) * n_f;
        let v = wrap_unit(sz / self.tile_span_m) * n_f;
        let i0 = (floor(u) as usize) % self.n;
        let j0 = (floor(v) as usize) % self.n;
        let i1 = (i0 + 1) % self.n;
        let j1 = (j0 + 1) % self.n;
        let tx = u - floor(u);
        let tz = v - floor(v);

        let a = bilerp(&self.u_along, self.n, (i0, i1), (j0, j1), (tx, tz));
        let c = bilerp(&self.u_cross, self.n, (i0, i1), (j0, j1), (tx, tz));
        let w = bilerp(&self.u_vert, self.n, (i0, i1), (j0, j1), (tx, tz));
        (a, w, c)
    }

    /// Evaluates the world-space turbulent velocity perturbation (m/s) scaled by
    /// local friction velocity `u_star` and aligned with mean wind unit vector
    /// `dir_xz`.
    #[inline]
    pub(crate) fn velocity_at(
        &self,
        pos: Vec3,
        agl: f64,
        z0: f64,
        u_star: f64,
        dir_xz: Vec2,
        advection: Vec2,
    ) -> Vec3 {
        if u_star <= 1e-12 || agl <= z0 {
            return Vec3::ZERO;
        }
        let (ua, uv, uc) = self.sample_local(pos.x, pos.z, advection);
        // Smooth damping right at the roughness height so ground velocity vanishes.
        let near_ground = ((agl - z0) / (z0 * 4.0).max(0.5)).clamp(0.0, 1.0);
        let scale = u_star * near_ground;
        // Cross-wind unit vector perpendicular to (dir_x, dir_z): (-dir_z, dir_x).
        let vx = scale * (ua * dir_xz.x - uc * dir_xz.y);
        let vz = scale * (ua * dir_xz.y + uc * dir_xz.x);
        // Vertical fluctuations vanish at the ground (impermeable surface).
        let vert_scale = scale * (agl / 6.0).clamp(0.0, 1.0);
        let vy = vert_scale * uv;
        Vec3::new(vx, vy, vz)
    }

    /// Dimensionless gust envelope in `[0, 1]` for visualising travelling gust
    /// patches: `0.5` is mean wind, `1.0` is a `+2.5 σ` gust peak, `0.0` is a
    /// `−2.5 σ` lull.
    #[inline]
    pub(crate) fn gust_envelope_at(&self, x: f64, z: f64, advection: Vec2) -> f64 {
        let (ua, _, _) = self.sample_local(x, z, advection);
        let norm = ua / (2.5 * SIGMA_U_OVER_USTAR);
        (0.5 + 0.5 * norm).clamp(0.0, 1.0)
    }

    /// Spatial standard deviation of the raw along-wind tile (should equal
    /// [`SIGMA_U_OVER_USTAR`]).
    #[cfg(test)]
    pub(crate) fn raw_sigma_u(&self) -> f64 {
        let mean: f64 = self.u_along.iter().sum::<f64>() / self.u_along.len() as f64;
        let var: f64 = self
            .u_along
            .iter()
            .map(|v| (v - mean) * (v - mean))
            .sum::<f64>()
            / self.u_along.len() as f64;
        sqrt(var)
    }
}

/// Evaluates the 1D Kaimal spectral density weight `f / (1 + c · f)^(5/3)`.
pub fn kaimal_spectral_weight(freq_norm: f64, shape_c: f64) -> f64 {
    if !(freq_norm.is_finite() && freq_norm > 0.0 && shape_c.is_finite() && shape_c > 0.0) {
        return 0.0;
    }
    let denom = powf(1.0 + shape_c * freq_norm, 5.0 / 3.0);
    freq_norm / denom
}

/// Synthesizes one real-valued zero-mean periodic 2D Kaimal-spectrum field via
/// Hermitian-symmetric Fourier modes and [`ifft2d`], normalized to `target_sigma`.
fn synthesize_kaimal_component(
    rng: &mut Rng,
    n: usize,
    tile_span_m: f64,
    shape_c: f64,
    ref_height_m: f64,
    target_sigma: f64,
) -> Vec<f64> {
    let mut spec = vec![Complex::ZERO; n * n];
    let dk = TAU / tile_span_m;
    let half = n / 2;

    // Populate Hermitian-symmetric spectrum so the inverse 2D FFT is purely real.
    for r in 0..n {
        let kr = signed_freq(r, n) as f64 * dk;
        for c in 0..=half {
            // Skip modes whose conjugate partner was already visited on c == 0 or c == half.
            if (c == 0 || c == half) && r > half {
                continue;
            }
            if r == 0 && c == 0 {
                spec[0] = Complex::ZERO;
                continue;
            }
            let kc = signed_freq(c, n) as f64 * dk;
            let k_mag = sqrt(kr * kr + kc * kc);
            let f_norm = (k_mag * ref_height_m) / TAU;
            // 2D isotropic power spectrum E_2D(k) ∝ E_1D(k) / k.
            let power = kaimal_spectral_weight(f_norm, shape_c) / k_mag.max(1e-9);
            let amp = sqrt(power.max(0.0));

            let is_self_conjugate = (r == 0 || r == half) && (c == 0 || c == half);
            let mode = if is_self_conjugate {
                Complex::new(rng.normal() * amp, 0.0)
            } else {
                let re = rng.normal() * amp * core::f64::consts::FRAC_1_SQRT_2;
                let im = rng.normal() * amp * core::f64::consts::FRAC_1_SQRT_2;
                Complex::new(re, im)
            };

            spec[r * n + c] = mode;
            if !is_self_conjugate {
                let r_conj = (n - r) % n;
                let c_conj = (n - c) % n;
                spec[r_conj * n + c_conj] = mode.conj();
            }
        }
    }

    // `n` is always a power of two (TURBULENCE_GRID_N = 64).
    let _ = ifft2d(&mut spec, n, n);

    let mut field = Vec::with_capacity(n * n);
    let mut sum = 0.0;
    for v in &spec {
        field.push(v.re);
        sum += v.re;
    }
    let mean = sum / (field.len() as f64);
    let mut var = 0.0;
    for v in &mut field {
        *v -= mean;
        var += *v * *v;
    }
    let sigma = sqrt(var / (field.len() as f64));
    if sigma > 1e-15 {
        let gain = target_sigma / sigma;
        for v in &mut field {
            *v *= gain;
        }
    }
    field
}

#[inline]
fn signed_freq(i: usize, n: usize) -> isize {
    if i <= n / 2 {
        i as isize
    } else {
        i as isize - n as isize
    }
}

#[inline]
fn wrap_unit(x: f64) -> f64 {
    let f = x - floor(x);
    if f >= 1.0 {
        0.0
    } else {
        f
    }
}

#[inline]
fn bilerp(grid: &[f64], n: usize, ix: (usize, usize), iz: (usize, usize), t: (f64, f64)) -> f64 {
    let (i0, i1) = ix;
    let (j0, j1) = iz;
    let (tx, tz) = t;
    let v00 = grid[j0 * n + i0];
    let v10 = grid[j0 * n + i1];
    let v01 = grid[j1 * n + i0];
    let v11 = grid[j1 * n + i1];
    let v0 = v00 + (v10 - v00) * tx;
    let v1 = v01 + (v11 - v01) * tx;
    v0 + (v1 - v0) * tz
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Confirms the Kaimal spectral density peaks at intermediate frequencies
    /// and decays smoothly at both DC and high wavenumbers.
    #[test]
    fn kaimal_spectrum_peaks_and_decays() {
        assert_eq!(kaimal_spectral_weight(0.0, 33.0), 0.0);
        let low = kaimal_spectral_weight(0.002, 33.0);
        let peak = kaimal_spectral_weight(0.045, 33.0);
        let high = kaimal_spectral_weight(5.0, 33.0);
        assert!(
            peak > low && peak > high,
            "low={low}, peak={peak}, high={high}"
        );
    }

    /// Verifies synthesized Kaimal turbulence has zero mean, matches σ_u / u* = 2.4,
    /// and is bit-identical across runs with the same seed.
    #[test]
    fn kaimal_tile_matches_neutral_sigma_and_is_deterministic() {
        let a = SpectralTurbulence::generate(42, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M);
        let b = SpectralTurbulence::generate(42, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M);
        assert_eq!(a, b);
        let sigma = a.raw_sigma_u();
        assert!(
            (sigma - SIGMA_U_OVER_USTAR).abs() < 1e-9,
            "expected σ_u/u* = 2.4, got {sigma}"
        );
    }
}
