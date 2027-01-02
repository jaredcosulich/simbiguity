//! 256-bit AVX2 explicit substep kernel for 2D staggered-grid power-law
//! nonlinear diffusion with positivity-preserving flux limiting and linear
//! elevation-clamped source/sink forcing.
//!
//! Uses only IEEE-754 `+`, `-`, `*`, `/`, `sqrt`, and exact comparisons — no
//! FMA — so every lane is bit-identical to the scalar and 128-bit `F64x2`
//! implementations across x86_64, aarch64, and WebAssembly.

#![allow(unsafe_code)]

#[cfg(all(target_arch = "x86_64", feature = "std"))]
mod flux_x;
#[cfg(all(target_arch = "x86_64", feature = "std"))]
mod flux_z;
#[cfg(all(target_arch = "x86_64", feature = "std"))]
mod row_update;

/// Physical and numerical parameters for an adaptive CFL step of a 2D
/// staggered-grid power-law nonlinear diffusion PDE.
#[derive(Debug, Clone, Copy)]
pub struct StaggeredPowerLawParams {
    /// Grid width in cells (`>= 2`).
    pub width: usize,
    /// Grid height in cells (`>= 2`).
    pub height: usize,
    /// Horizontal cell spacing `dx` (`> 0`).
    pub cell_size: f64,
    /// Explicit diffusion CFL safety factor.
    pub cfl: f64,
    /// Total duration to advance across up to `max_substeps` adaptive substeps.
    pub total_dt: f64,
    /// Maximum adaptive substeps allowed in one step call.
    pub max_substeps: usize,
    /// Minimum wet thickness threshold (`H_DRY`).
    pub h_dry: f64,
    /// Precomputed deformational diffusivity coefficient (`<= 0` disables).
    pub def_coeff: f64,
    /// Precomputed quadratic sliding diffusivity coefficient (`<= 0` disables).
    pub slide_coeff: f64,
    /// Domain boundary policy: `0` = closed, `1` = open all edges, `2` = open x-ends.
    pub boundary_mode: u8,
    /// Effective equilibrium-line altitude.
    pub effective_ela: f64,
    /// Linear vertical balance gradient (`yr⁻¹`).
    pub balance_gradient: f64,
    /// Precipitation multiplier applied to positive accumulation.
    pub precip_scale: f64,
    /// Maximum accumulation rate (`m/yr`).
    pub max_accumulation: f64,
    /// Minimum ablation rate (`m/yr`).
    pub min_ablation: f64,
    /// Seconds per Julian year divisor.
    pub seconds_per_year: f64,
}

/// Output of an adaptive CFL step from [`staggered_powerlaw_diffusion_step_avx2`].
#[derive(Debug, Clone, Copy)]
pub struct StaggeredStepResult {
    /// Total simulated time advanced (`total_dt - remaining.max(0.0)`).
    pub elapsed_dt: f64,
    /// Number of adaptive substeps executed.
    pub substeps: usize,
}

/// Executes an entire bit-exact IEEE-754 adaptive CFL step (up to
/// `params.max_substeps` substeps) using 256-bit AVX2 (`__m256d`, zero FMA)
/// when running on `x86_64` with `std` and runtime AVX2 support.
///
/// Keeping the entire substep loop inside one `#[target_feature(enable = "avx2")]`
/// entry avoids per-substep `vzeroupper` transitions, while splitting each
/// pass into its own `#[inline(never)]` AVX2 helper keeps live YMM register
/// pressure well below 16 registers per loop.
/// Returns `None` on targets without runtime AVX2 (or if slice lengths are
/// insufficient) so callers fall back to the portable 128-bit `F64x2` path.
#[allow(clippy::too_many_arguments)]
pub fn staggered_powerlaw_diffusion_step_avx2(
    params: &StaggeredPowerLawParams,
    bed: &[f64],
    thickness: &mut [f64],
    surface: &mut [f64],
    flux_x: &mut [f64],
    flux_z: &mut [f64],
    outflow: &mut [f64],
    scale: &mut [f64],
    cumulative_mass_balance_m3: &mut f64,
    calving_outflow_volume_m3: &mut f64,
) -> Option<StaggeredStepResult> {
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    {
        if !std::arch::is_x86_feature_detected!("avx2") {
            return None;
        }
        let w = params.width;
        let h = params.height;
        if w < 2 || h < 2 {
            return None;
        }
        let n = w.checked_mul(h)?;
        let x_len = (w - 1).checked_mul(h)?;
        let z_len = w.checked_mul(h - 1)?;
        if bed.len() < n
            || thickness.len() < n
            || surface.len() < n
            || flux_x.len() < x_len
            || flux_z.len() < z_len
            || outflow.len() < n
            || scale.len() < n
        {
            return None;
        }
        // SAFETY: Runtime check above confirmed AVX2 is available on this CPU,
        // and every slice length was validated against `(w, h, n, x_len, z_len)`.
        Some(unsafe {
            step_avx2_inner(
                params,
                bed,
                thickness,
                surface,
                flux_x,
                flux_z,
                outflow,
                scale,
                cumulative_mass_balance_m3,
                calving_outflow_volume_m3,
            )
        })
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "std")))]
    {
        let _ = (
            params,
            bed,
            thickness,
            surface,
            flux_x,
            flux_z,
            outflow,
            scale,
            cumulative_mass_balance_m3,
            calving_outflow_volume_m3,
        );
        None
    }
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn sqrt_sd(x: f64) -> f64 {
    use core::arch::x86_64::*;
    _mm_cvtsd_f64(_mm_sqrt_sd(_mm_setzero_pd(), _mm_set_sd(x)))
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn scalar_diffusivity(
    hf: f64,
    g2: f64,
    h_dry: f64,
    has_def: bool,
    def_coeff: f64,
    has_sliding: bool,
    slide_coeff: f64,
) -> f64 {
    if hf <= h_dry || g2 <= 0.0 {
        return 0.0;
    }
    let h2 = hf * hf;
    let one_plus_g2 = 1.0 + g2;
    let mut d = 0.0;
    if has_def {
        let h5 = (h2 * h2) * hf;
        let denom = one_plus_g2 * sqrt_sd(one_plus_g2);
        d += def_coeff * h5 * (g2 / denom);
    }
    if has_sliding {
        let h3 = h2 * hf;
        let grad = sqrt_sd(g2);
        d += slide_coeff * h3 * (grad / one_plus_g2);
    }
    d
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn scalar_balance_rate(s: f64, p: &StaggeredPowerLawParams) -> f64 {
    let raw = p.balance_gradient * (s - p.effective_ela);
    let scaled = if raw > 0.0 { raw * p.precip_scale } else { raw };
    let clamped = scaled.max(p.min_ablation).min(p.max_accumulation);
    clamped / p.seconds_per_year
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn eval_diffusivity_x4<const BOTH: bool>(
    hf: core::arch::x86_64::__m256d,
    g2: core::arch::x86_64::__m256d,
    wet: core::arch::x86_64::__m256d,
    h_dry_v: core::arch::x86_64::__m256d,
    zero: core::arch::x86_64::__m256d,
    one: core::arch::x86_64::__m256d,
    has_def: bool,
    def_coeff_v: core::arch::x86_64::__m256d,
    has_sliding: bool,
    slide_coeff_v: core::arch::x86_64::__m256d,
) -> core::arch::x86_64::__m256d {
    use core::arch::x86_64::*;
    let active = _mm256_and_pd(
        _mm256_cmp_pd(hf, h_dry_v, _CMP_GT_OQ),
        _mm256_cmp_pd(g2, zero, _CMP_GT_OQ),
    );
    let safe_g2 = _mm256_blendv_pd(zero, g2, active);
    let one_plus_g2 = _mm256_add_pd(one, safe_g2);
    let h2 = _mm256_mul_pd(hf, hf);

    let d_sum = if BOTH || (has_def && has_sliding) {
        let h3 = _mm256_mul_pd(h2, hf);
        let h5 = _mm256_mul_pd(_mm256_mul_pd(h2, h2), hf);
        let sqrt_opg = _mm256_sqrt_pd(one_plus_g2);
        let grad = _mm256_sqrt_pd(safe_g2);
        let denom = _mm256_mul_pd(one_plus_g2, sqrt_opg);
        let d_def = _mm256_mul_pd(
            _mm256_mul_pd(def_coeff_v, h5),
            _mm256_div_pd(safe_g2, denom),
        );
        let d_slide = _mm256_mul_pd(
            _mm256_mul_pd(slide_coeff_v, h3),
            _mm256_div_pd(grad, one_plus_g2),
        );
        _mm256_add_pd(d_def, d_slide)
    } else if has_def {
        let h5 = _mm256_mul_pd(_mm256_mul_pd(h2, h2), hf);
        let denom = _mm256_mul_pd(one_plus_g2, _mm256_sqrt_pd(one_plus_g2));
        _mm256_mul_pd(
            _mm256_mul_pd(def_coeff_v, h5),
            _mm256_div_pd(safe_g2, denom),
        )
    } else if has_sliding {
        let h3 = _mm256_mul_pd(h2, hf);
        let grad = _mm256_sqrt_pd(safe_g2);
        _mm256_mul_pd(
            _mm256_mul_pd(slide_coeff_v, h3),
            _mm256_div_pd(grad, one_plus_g2),
        )
    } else {
        zero
    };
    _mm256_blendv_pd(zero, d_sum, _mm256_and_pd(wet, active))
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
unsafe fn step_avx2_inner(
    p: &StaggeredPowerLawParams,
    bed: &[f64],
    thickness: &mut [f64],
    surface: &mut [f64],
    flux_x: &mut [f64],
    flux_z: &mut [f64],
    outflow: &mut [f64],
    scale: &mut [f64],
    cumulative_mass_balance_m3: &mut f64,
    calving_outflow_volume_m3: &mut f64,
) -> StaggeredStepResult {
    use core::arch::x86_64::*;

    let n = p.width * p.height;
    let dx = p.cell_size;
    let cell_area = dx * dx;
    let cfl_dx2 = p.cfl * dx * dx;
    let both = p.def_coeff > 0.0 && p.slide_coeff > 0.0;

    let mut i = 0usize;
    while i + 4 <= n {
        let s = _mm256_add_pd(
            _mm256_loadu_pd(bed.as_ptr().add(i)),
            _mm256_loadu_pd(thickness.as_ptr().add(i)),
        );
        _mm256_storeu_pd(surface.as_mut_ptr().add(i), s);
        i += 4;
    }
    while i < n {
        *surface.as_mut_ptr().add(i) = *bed.as_ptr().add(i) + *thickness.as_ptr().add(i);
        i += 1;
    }

    let mut remaining = p.total_dt;
    let mut substeps = 0usize;

    while remaining > 1e-9 && substeps < p.max_substeps {
        let max_diff = if both {
            let max_x = flux_x::flux_x_avx2::<true>(p, thickness, surface, flux_x, outflow);
            flux_z::flux_z_avx2::<true>(p, thickness, surface, flux_z, outflow, max_x)
        } else {
            let max_x = flux_x::flux_x_avx2::<false>(p, thickness, surface, flux_x, outflow);
            flux_z::flux_z_avx2::<false>(p, thickness, surface, flux_z, outflow, max_x)
        };
        let sub_dt = if max_diff > 0.0 {
            (cfl_dx2 / max_diff).min(remaining)
        } else {
            remaining
        };
        let (realized_dh_sum, calved_dh_sum) = row_update::limiter_and_row_update_avx2(
            p, sub_dt, bed, thickness, surface, flux_x, flux_z, outflow, scale,
        );
        *cumulative_mass_balance_m3 += realized_dh_sum * cell_area;
        *calving_outflow_volume_m3 += calved_dh_sum * cell_area;
        remaining -= sub_dt;
        substeps += 1;
        if sub_dt <= 0.0 {
            break;
        }
    }

    StaggeredStepResult {
        elapsed_dt: p.total_dt - remaining.max(0.0),
        substeps,
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    fn sample_params(width: usize, height: usize, boundary_mode: u8) -> StaggeredPowerLawParams {
        StaggeredPowerLawParams {
            width,
            height,
            cell_size: 200.0,
            cfl: 0.18,
            total_dt: 31_557_600.0,
            max_substeps: 64,
            h_dry: 1e-6,
            def_coeff: 1.5e-11,
            slide_coeff: 1.2e-9,
            boundary_mode,
            effective_ela: 2700.0,
            balance_gradient: 0.006,
            precip_scale: 1.0,
            max_accumulation: 2.5,
            min_ablation: -8.0,
            seconds_per_year: 31_557_600.0,
        }
    }

    /// Verifies `staggered_powerlaw_diffusion_step_avx2` rejects undersized grids
    /// and short scratch buffers by returning `None`.
    #[test]
    fn rejects_invalid_dimensions_and_short_buffers() {
        let mut thick = vec![10.0; 16];
        let mut surf = vec![0.0; 16];
        let mut fx = vec![0.0; 12];
        let mut fz = vec![0.0; 12];
        let mut out = vec![0.0; 16];
        let mut sc = vec![1.0; 16];
        let bed = vec![2800.0; 16];
        let (mut mb, mut calv) = (0.0, 0.0);

        let too_narrow = sample_params(1, 4, 0);
        assert!(staggered_powerlaw_diffusion_step_avx2(
            &too_narrow,
            &bed,
            &mut thick,
            &mut surf,
            &mut fx,
            &mut fz,
            &mut out,
            &mut sc,
            &mut mb,
            &mut calv,
        )
        .is_none());

        let short_fx = sample_params(4, 4, 0);
        assert!(staggered_powerlaw_diffusion_step_avx2(
            &short_fx,
            &bed,
            &mut thick,
            &mut surf,
            &mut fx[..4],
            &mut fz,
            &mut out,
            &mut sc,
            &mut mb,
            &mut calv,
        )
        .is_none());
    }

    /// Verifies `staggered_powerlaw_diffusion_step_avx2` advances wet grids
    /// across closed, open, and open-ends boundaries, plus narrow (`w < 8`) and
    /// odd-width grids, preserving non-negative thickness and finite volume totals.
    #[test]
    fn advances_boundaries_and_non_multiple_widths_cleanly() {
        for &(w, h, mode, def_c, slide_c, precip) in &[
            (13, 9, 0u8, 1.5e-11, 1.2e-9, 1.0),
            (12, 8, 1u8, 1.5e-11, 0.0, 1.2),
            (6, 5, 2u8, 0.0, 1.2e-9, 0.8),
            (10, 6, 0u8, 0.0, 0.0, 1.0),
        ] {
            let mut p = sample_params(w, h, mode);
            p.def_coeff = def_c;
            p.slide_coeff = slide_c;
            p.precip_scale = precip;
            let n = w * h;
            let bed: Vec<f64> = (0..n)
                .map(|i| 3100.0 - 45.0 * (i % w) as f64 + 15.0 * (i / w) as f64)
                .collect();
            let mut thick: Vec<f64> = bed
                .iter()
                .map(|&b| ((b - 2750.0) * 0.15).clamp(0.0, 80.0))
                .collect();
            let mut surf = vec![0.0; n];
            let mut fx = vec![0.0; (w - 1) * h];
            let mut fz = vec![0.0; w * (h - 1)];
            let mut out = vec![0.0; n];
            let mut sc = vec![1.0; n];
            let (mut mb, mut calv) = (0.0, 0.0);

            if let Some(res) = staggered_powerlaw_diffusion_step_avx2(
                &p, &bed, &mut thick, &mut surf, &mut fx, &mut fz, &mut out, &mut sc, &mut mb,
                &mut calv,
            ) {
                assert!(res.substeps >= 1);
                assert!(res.elapsed_dt > 0.0);
                assert!(mb.is_finite() && calv.is_finite() && calv >= 0.0);
                for (i, (&t, &s)) in thick.iter().zip(&surf).enumerate() {
                    assert!(t.is_finite() && t >= 0.0, "cell {i}: bad thickness {t}");
                    assert_eq!(s.to_bits(), (bed[i] + t).to_bits());
                }
            }
        }
    }
}
