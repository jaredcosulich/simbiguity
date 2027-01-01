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
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::fft::FftPlan;
#[cfg(target_arch = "wasm32")]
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
    n_mask: usize,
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
    #[inline(never)]
    pub(crate) fn generate(seed: u64, n: usize, tile_span_m: f64) -> Self {
        let mut rng = Rng::new(seed ^ 0x517C_C1B7_2722_0A95);
        #[cfg(not(target_arch = "wasm32"))]
        let (u_along, u_cross, u_vert) = {
            let plan = FftPlan::new(n).ok();
            let scratch_len = plan.as_ref().map_or(0, FftPlan::scratch_len_2d);
            let mut im = vec![0.0; n * n];
            let mut scratch_re = vec![0.0; scratch_len];
            let mut scratch_im = vec![0.0; scratch_len];
            // Integral length scales for neutral 10 m surface layer (Kaimal 1972).
            let u_along = synthesize_kaimal_component(
                &mut rng,
                plan.as_ref(),
                n,
                tile_span_m,
                33.0,
                10.0,
                SIGMA_U_OVER_USTAR,
                &mut im,
                &mut scratch_re,
                &mut scratch_im,
            );
            let u_cross = synthesize_kaimal_component(
                &mut rng,
                plan.as_ref(),
                n,
                tile_span_m,
                9.5,
                10.0,
                SIGMA_V_OVER_USTAR,
                &mut im,
                &mut scratch_re,
                &mut scratch_im,
            );
            let u_vert = synthesize_kaimal_component(
                &mut rng,
                plan.as_ref(),
                n,
                tile_span_m,
                5.3,
                10.0,
                SIGMA_W_OVER_USTAR,
                &mut im,
                &mut scratch_re,
                &mut scratch_im,
            );
            (u_along, u_cross, u_vert)
        };
        #[cfg(target_arch = "wasm32")]
        let (u_along, u_cross, u_vert) = {
            let u_along = synthesize_kaimal_component(
                &mut rng,
                n,
                tile_span_m,
                33.0,
                10.0,
                SIGMA_U_OVER_USTAR,
            );
            let u_cross = synthesize_kaimal_component(
                &mut rng,
                n,
                tile_span_m,
                9.5,
                10.0,
                SIGMA_V_OVER_USTAR,
            );
            let u_vert = synthesize_kaimal_component(
                &mut rng,
                n,
                tile_span_m,
                5.3,
                10.0,
                SIGMA_W_OVER_USTAR,
            );
            (u_along, u_cross, u_vert)
        };
        Self {
            n,
            n_mask: if n.is_power_of_two() { n - 1 } else { 0 },
            tile_span_m,
            u_along,
            u_cross,
            u_vert,
        }
    }

    /// Precomputes the periodic 1D cell indices and fractional weight along one
    /// horizontal axis (`0..n`) for coordinate `coord` shifted by `adv`.
    #[inline(never)]
    pub(crate) fn x_axis_index(&self, coord: f64, adv: f64) -> (usize, usize, f64) {
        let u = wrap_unit((coord - adv) / self.tile_span_m) * (self.n as f64);
        let raw = u as usize;
        let tx = u - raw as f64;
        if self.n_mask != 0 {
            let i0 = raw & self.n_mask;
            (i0, (i0 + 1) & self.n_mask, tx)
        } else {
            let i0 = raw % self.n;
            (i0, (i0 + 1) % self.n, tx)
        }
    }

    /// Precomputes the periodic 1D row offsets (`j * n`) and fractional weight
    /// along the Z axis for coordinate `z` shifted by `adv_z`.
    #[inline]
    pub(crate) fn z_axis_index(&self, z: f64, adv_z: f64) -> (usize, usize, f64) {
        let (j0, j1, tz) = self.x_axis_index(z, adv_z);
        (j0 * self.n, j1 * self.n, tz)
    }

    /// Evaluates the normalized `(u_along, u_vert, u_cross)` fluctuation vector
    /// (for `u* = 1`) at world horizontal coordinates `(x, z)` shifted by
    /// frozen-turbulence advection `(advection.x, advection.y)`.
    pub(crate) fn sample_local(&self, x: f64, z: f64, advection: Vec2) -> (f64, f64, f64) {
        let (i0, i1, tx) = self.x_axis_index(x, advection.x);
        let (r0, r1, tz) = self.z_axis_index(z, advection.y);
        let a = bilerp_rows(&self.u_along, r0, r1, i0, i1, tx, tz);
        let c = bilerp_rows(&self.u_cross, r0, r1, i0, i1, tx, tz);
        let w = bilerp_rows(&self.u_vert, r0, r1, i0, i1, tx, tz);
        (a, w, c)
    }

    /// Evaluates normalized horizontal `(u_along, u_cross)` fluctuations using
    /// precomputed 1D axis indices from [`Self::x_axis_index`] and
    /// [`Self::z_axis_index`], skipping the vertical component.
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn sample_horiz_indexed(
        &self,
        ix: (usize, usize, f64),
        iz: (usize, usize, f64),
    ) -> (f64, f64) {
        let (i0, i1, tx) = ix;
        let (r0, r1, tz) = iz;
        let a = bilerp_rows(&self.u_along, r0, r1, i0, i1, tx, tz);
        let c = bilerp_rows(&self.u_cross, r0, r1, i0, i1, tx, tz);
        (a, c)
    }

    /// Evaluates the world-space turbulent velocity perturbation (m/s) scaled by
    /// local friction velocity `u_star` and aligned with mean wind unit vector
    /// `dir_xz`.
    #[inline(never)]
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
    pub(crate) fn gust_envelope_at(&self, x: f64, z: f64, advection: Vec2) -> f64 {
        let ix = self.x_axis_index(x, advection.x);
        let iz = self.z_axis_index(z, advection.y);
        self.gust_envelope_indexed(ix, iz)
    }

    /// Dimensionless gust envelope in `[0, 1]` using precomputed 1D axis
    /// indices from [`Self::x_axis_index`] and [`Self::z_axis_index`].
    pub(crate) fn gust_envelope_indexed(
        &self,
        ix: (usize, usize, f64),
        iz: (usize, usize, f64),
    ) -> f64 {
        let (i0, i1, tx) = ix;
        let (r0, r1, tz) = iz;
        let ua = bilerp_rows(&self.u_along, r0, r1, i0, i1, tx, tz);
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
/// Hermitian-symmetric Fourier modes, normalized to `target_sigma`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn synthesize_kaimal_component(
    rng: &mut Rng,
    #[cfg(not(target_arch = "wasm32"))] plan: Option<&FftPlan>,
    n: usize,
    tile_span_m: f64,
    shape_c: f64,
    ref_height_m: f64,
    target_sigma: f64,
    #[cfg(not(target_arch = "wasm32"))] im: &mut [f64],
    #[cfg(not(target_arch = "wasm32"))] scratch_re: &mut [f64],
    #[cfg(not(target_arch = "wasm32"))] scratch_im: &mut [f64],
) -> Vec<f64> {
    let total = n * n;
    #[cfg(not(target_arch = "wasm32"))]
    let mut field = {
        im.fill(0.0);
        vec![0.0; total]
    };
    #[cfg(target_arch = "wasm32")]
    let mut spec = vec![Complex::ZERO; total];
    let dk = TAU / tile_span_m;
    let half = n / 2;
    #[cfg(not(target_arch = "wasm32"))]
    let (stride, amp_tbl) = {
        let stride = half + 1;
        // Exploits 8-fold octant symmetry of isotropic k_mag = sqrt(kr^2 + kc^2):
        // computes powf/sqrt once per unique unordered pair (|kr|, |kc|) instead of
        // 4x redundantly, while visiting modes and drawing rng.normal() in the
        // exact canonical order for bit-identical turbulence tiles.
        let mut amp_tbl = vec![0.0; stride * stride];
        for a in 0..=half {
            let ka = a as f64 * dk;
            let ka2 = ka * ka;
            for b in 0..=a {
                if a == 0 && b == 0 {
                    continue;
                }
                let kb = b as f64 * dk;
                let k_mag = sqrt(ka2 + kb * kb);
                let f_norm = (k_mag * ref_height_m) / TAU;
                // 2D isotropic power spectrum E_2D(k) ∝ E_1D(k) / k.
                let power = kaimal_spectral_weight(f_norm, shape_c) / k_mag.max(1e-9);
                let amp = sqrt(power.max(0.0));
                amp_tbl[a * stride + b] = amp;
                amp_tbl[b * stride + a] = amp;
            }
        }
        (stride, amp_tbl)
    };

    // Populate Hermitian-symmetric spectrum so the inverse 2D FFT is purely real.
    for r in 0..n {
        let ar = r.min(n - r);
        #[cfg(target_arch = "wasm32")]
        let kr = ar as f64 * dk;
        for c in 0..=half {
            // Skip modes whose conjugate partner was already visited on c == 0 or c == half.
            if (c == 0 || c == half) && r > half {
                continue;
            }
            if r == 0 && c == 0 {
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            let amp = amp_tbl[ar * stride + c];
            #[cfg(target_arch = "wasm32")]
            let amp = {
                let kc = c as f64 * dk;
                let k_mag = sqrt(kr * kr + kc * kc);
                let f_norm = (k_mag * ref_height_m) / TAU;
                let power = kaimal_spectral_weight(f_norm, shape_c) / k_mag.max(1e-9);
                sqrt(power.max(0.0))
            };

            let is_self_conjugate = (r == 0 || r == half) && (c == 0 || c == half);
            let (re_v, im_v) = if is_self_conjugate {
                (rng.normal() * amp, 0.0)
            } else {
                (
                    rng.normal() * amp * core::f64::consts::FRAC_1_SQRT_2,
                    rng.normal() * amp * core::f64::consts::FRAC_1_SQRT_2,
                )
            };

            #[cfg(not(target_arch = "wasm32"))]
            {
                field[r * n + c] = re_v;
                im[r * n + c] = im_v;
                if !is_self_conjugate {
                    let r_conj = (n - r) % n;
                    let c_conj = (n - c) % n;
                    field[r_conj * n + c_conj] = re_v;
                    im[r_conj * n + c_conj] = -im_v;
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                let mode = Complex::new(re_v, im_v);
                spec[r * n + c] = mode;
                if !is_self_conjugate {
                    let r_conj = (n - r) % n;
                    let c_conj = (n - c) % n;
                    spec[r_conj * n + c_conj] = mode.conj();
                }
            }
        }
    }

    // `n` is always a power of two (TURBULENCE_GRID_N = 64).
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = plan {
        let _ = p.ifft2d_soa_unnormalized(&mut field, im, scratch_re, scratch_im);
        let inv = 1.0 / (total as f64);
        for v in &mut field {
            *v *= inv;
        }
    }
    #[cfg(target_arch = "wasm32")]
    let mut field = {
        let _ = ifft2d(&mut spec, n, n);
        spec.into_iter().map(|v| v.re).collect::<Vec<f64>>()
    };

    let mut sum = 0.0;
    for &v in &field {
        sum += v;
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
fn fast_floor(x: f64) -> f64 {
    if x.abs() < 4_503_599_627_370_496.0 {
        let i = x as i64;
        let fi = i as f64;
        if fi > x {
            (i - 1) as f64
        } else {
            fi
        }
    } else {
        floor(x)
    }
}

#[inline]
fn wrap_unit(x: f64) -> f64 {
    let f = x - fast_floor(x);
    if f >= 1.0 || f == 0.0 {
        0.0
    } else {
        f
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn bilerp_rows(grid: &[f64], r0: usize, r1: usize, i0: usize, i1: usize, tx: f64, tz: f64) -> f64 {
    let v00 = grid[r0 + i0];
    let v10 = grid[r0 + i1];
    let v01 = grid[r1 + i0];
    let v11 = grid[r1 + i1];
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
