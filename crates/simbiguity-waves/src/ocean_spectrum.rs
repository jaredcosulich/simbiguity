//! Shared initial spectral ocean construction, time-step matching, orbital
//! horizontal velocity, and multi-cascade band partitioning helpers shared by
//! [`crate::Ocean`], [`crate::OceanF32`], [`crate::OceanCascades`], and
//! [`crate::OceanCascadesF32`].

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_1_SQRT_2, TAU};

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::ocean_params::OceanParams;
use crate::spectrum::{
    dispersion_omega, jonswap_parameters, phase_speed, wave_spectrum_2d, wavelength,
};

/// Upper-half (`(N/2 + 1) × N`) initial Tessendorf Fourier tables generated
/// deterministically in `f64` from [`OceanParams`].
///
/// `tables` packs six contiguous `omega.len()` planes in order:
/// `[h0_re, h0_im, h0c_re, h0c_im, chop_kx, chop_kz]`.
pub(crate) struct InitialSpectrum {
    pub omega: Vec<f64>,
    pub tables: Vec<f64>,
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn eval_mode_spectrum(kx: f64, kz: f64, params: &OceanParams) -> f64 {
    wave_spectrum_2d(
        kx,
        kz,
        params.wind_speed,
        params.wind_dir,
        params.fetch,
        params.depth,
        params.spectrum,
        params.swell,
    )
}

/// Builds the deterministic upper-half complex spectrum `h̃_0(k)`, conjugate
/// partner `h̃_0^*(-k)`, dispersion frequencies `ω(k)`, and choppiness
/// wavenumber factors for `params`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn build_initial_spectrum(params: &OceanParams) -> InitialSpectrum {
    let n = params.resolution;
    let total = n * n;
    let half = n / 2;
    let half_total = (half + 1) * n;
    let dk = TAU / params.patch_size;
    let dk2 = dk * dk;

    let mut rng = Rng::new(params.seed);
    let mut h0_full = vec![0.0_f64; 2 * total];
    let mut omega = vec![0.0_f64; half_total];
    let mut tables = vec![0.0_f64; 6 * half_total];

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
                continue;
            }
            if iz <= half {
                omega[idx] = dispersion_omega(k, params.depth);
                if ix != half {
                    tables[4 * half_total + idx] = params.choppiness * (kx / k);
                }
                if iz != half {
                    tables[5 * half_total + idx] = params.choppiness * (kz / k);
                }
            }

            let psi = eval_mode_spectrum(kx, kz, params);
            if psi > 0.0 {
                let amp = float::sqrt(0.5 * psi * dk2);
                let xi_r = rng.normal() * FRAC_1_SQRT_2;
                let xi_i = rng.normal() * FRAC_1_SQRT_2;
                h0_full[idx] = xi_r * amp;
                h0_full[total + idx] = xi_i * amp;
            }
        }
    }

    for iz in 0..=half {
        let neg_z = (n - iz) % n;
        for ix in 0..n {
            let idx = iz * n + ix;
            let neg_x = (n - ix) % n;
            let neg_idx = neg_z * n + neg_x;
            tables[idx] = h0_full[idx];
            tables[half_total + idx] = h0_full[total + idx];
            tables[2 * half_total + idx] = h0_full[neg_idx];
            tables[3 * half_total + idx] = -h0_full[total + neg_idx];
        }
    }

    InitialSpectrum { omega, tables }
}

/// Finds the largest upper-half row index `iz` in `0..=n/2` carrying any
/// non-zero initial Fourier amplitude (`h0` or `h0c`), or `None` if flat.
pub(crate) fn detect_active_max_z(
    n: usize,
    h0_re: &[f64],
    h0_im: &[f64],
    h0c_re: &[f64],
    h0c_im: &[f64],
) -> Option<usize> {
    let half = n / 2;
    for iz in (0..=half).rev() {
        let start = iz * n;
        let end = start + n;
        let has_energy = h0_re[start..end].iter().any(|&v| v != 0.0)
            || h0_im[start..end].iter().any(|&v| v != 0.0)
            || h0c_re[start..end].iter().any(|&v| v != 0.0)
            || h0c_im[start..end].iter().any(|&v| v != 0.0);
        if has_energy {
            return Some(iz);
        }
    }
    None
}

/// Returns whether two time steps agree within IEEE-754 accumulation drift.
#[inline]
pub(crate) fn is_same_dt(dt: f64, cached_dt: f64, t: f64) -> bool {
    let scale = float::abs(t).max(float::abs(cached_dt)).max(1.0);
    float::abs(dt - cached_dt) <= 1e-12 * scale
}

/// Computes horizontal progressive-wave orbital velocity `(vx, vz)` at the water
/// surface from elevation `h` and `params`.
#[inline]
pub(crate) fn orbital_horizontal_velocity(params: &OceanParams, h: f64) -> (f64, f64) {
    let (_, omega_p, _) = jonswap_parameters(params.wind_speed, params.fetch);
    let lam = wavelength(TAU / omega_p.max(1e-3), params.depth);
    let kp = if lam > 1e-6 { TAU / lam } else { 0.1 };
    let kh = kp * params.depth;
    let t = if !params.depth.is_finite() || kh > 20.0 {
        1.0
    } else {
        float::tanh(kh).max(0.15)
    };
    let u_horiz = h * (omega_p / t);
    let (s, c) = float::sin_cos(params.wind_dir);
    (u_horiz * c, u_horiz * s)
}

/// Builds the three disjoint wavenumber-band [`OceanParams`] configurations for
/// swell, mid wind-sea, and detail cascades.
pub(crate) fn cascade_band_params(params: OceanParams, patch_sizes: [f64; 3]) -> [OceanParams; 3] {
    let k_cut_01 = TAU / (patch_sizes[1] * 0.55);
    let k_cut_12 = TAU / (patch_sizes[2] * 0.55);
    let bands = [
        (0.0, k_cut_01),
        (k_cut_01, k_cut_12),
        (k_cut_12, f64::INFINITY),
    ];
    let seeds = [
        params.seed,
        params.seed.wrapping_add(0x9e37_79b9_7f4a_7c15),
        params.seed.wrapping_add(0xbf58_476d_1ce4_e5b9),
    ];
    [
        OceanParams {
            patch_size: patch_sizes[0],
            seed: seeds[0],
            k_min: bands[0].0,
            k_max: bands[0].1,
            ..params
        },
        OceanParams {
            patch_size: patch_sizes[1],
            seed: seeds[1],
            k_min: bands[1].0,
            k_max: bands[1].1,
            ..params
        },
        OceanParams {
            patch_size: patch_sizes[2],
            seed: seeds[2],
            k_min: bands[2].0,
            k_max: bands[2].1,
            ..params
        },
    ]
}

/// Builds the four disjoint wavenumber-band [`OceanParams`] configurations for
/// long ocean swell, wind sea, medium chop, and fine capillary-gravity ripples
/// spanning wavelengths from ~50 cm up to 500 m.
pub(crate) fn cascade_band_params_4(
    params: OceanParams,
    patch_sizes: [f64; 4],
) -> [OceanParams; 4] {
    let k_cut_01 = TAU / (patch_sizes[1] * 0.55);
    let k_cut_12 = TAU / (patch_sizes[2] * 0.55);
    let k_cut_23 = TAU / (patch_sizes[3] * 0.55);
    let bands = [
        (0.0, k_cut_01),
        (k_cut_01, k_cut_12),
        (k_cut_12, k_cut_23),
        (k_cut_23, f64::INFINITY),
    ];
    let seeds = [
        params.seed,
        params.seed.wrapping_add(0x9e37_79b9_7f4a_7c15),
        params.seed.wrapping_add(0xbf58_476d_1ce4_e5b9),
        params.seed.wrapping_add(0x94d0_49bb_1331_11eb),
    ];
    [
        OceanParams {
            patch_size: patch_sizes[0],
            seed: seeds[0],
            k_min: bands[0].0,
            k_max: bands[0].1,
            ..params
        },
        OceanParams {
            patch_size: patch_sizes[1],
            seed: seeds[1],
            k_min: bands[1].0,
            k_max: bands[1].1,
            ..params
        },
        OceanParams {
            patch_size: patch_sizes[2],
            seed: seeds[2],
            k_min: bands[2].0,
            k_max: bands[2].1,
            ..params
        },
        OceanParams {
            patch_size: patch_sizes[3],
            seed: seeds[3],
            k_min: bands[3].0,
            k_max: bands[3].1,
            ..params
        },
    ]
}

/// Dominant spectral peak wavelength (metres) for `params`.
pub(crate) fn dominant_wavelength_for(params: &OceanParams) -> f64 {
    let (_, omega_p, _) = jonswap_parameters(params.wind_speed, params.fetch);
    wavelength(TAU / omega_p.max(1e-3), params.depth)
}

/// Dominant spectral peak phase speed (m/s) for `params`.
pub(crate) fn dominant_phase_speed_for(params: &OceanParams) -> f64 {
    let lam = dominant_wavelength_for(params);
    if lam <= 1e-6 {
        return 0.0;
    }
    phase_speed(TAU / lam, params.depth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cascades::DEFAULT_CASCADE_SIZES;

    /// Verifies `is_same_dt`, `orbital_horizontal_velocity`,
    /// `cascade_band_params`, and dominant peak wave metrics behave cleanly.
    #[test]
    fn shared_ocean_spectrum_helpers_preserve_invariants() {
        assert!(is_same_dt(0.016, 0.016 + 1e-14, 10.0));
        assert!(!is_same_dt(0.016, 0.020, 10.0));

        let params = OceanParams::open_sea(10.0, 80.0, 250.0, 16, 42);
        let init = build_initial_spectrum(&params);
        assert_eq!(init.omega.len(), 9 * 16);
        assert_eq!(init.tables.len(), 6 * 9 * 16);
        assert_eq!(init.omega[0], 0.0);
        assert!(init.omega[1] > 0.0);

        let (vx, vz) = orbital_horizontal_velocity(&params, 1.0);
        assert!(vx.is_finite() && vz.is_finite() && (vx * vx + vz * vz) > 0.0);

        let bands = cascade_band_params(params, DEFAULT_CASCADE_SIZES);
        assert_eq!(bands[0].k_min, 0.0);
        assert_eq!(bands[0].k_max, bands[1].k_min);
        assert_eq!(bands[1].k_max, bands[2].k_min);
        assert!(bands[2].k_max.is_infinite());

        let lam = dominant_wavelength_for(&params);
        let c = dominant_phase_speed_for(&params);
        assert!(lam > 10.0 && c > 2.0);

        let zeros = vec![0.0_f64; 9 * 16];
        assert_eq!(
            detect_active_max_z(16, &zeros, &zeros, &zeros, &zeros),
            None
        );
        let mut banded = zeros.clone();
        banded[3 * 16 + 5] = 0.25;
        assert_eq!(
            detect_active_max_z(16, &banded, &zeros, &zeros, &zeros),
            Some(3)
        );
    }
}
