//! Double-precision (`f64`) SIMD packed-spectrum fill kernels (plain and
//! fused with steady-state phasor rotation) for [`crate::Ocean`].

use simbiguity_math::F64x2;

use crate::ocean_phasor_state_f64::PhasorStateF64;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn ld2(s: &[f64], i: usize) -> F64x2 {
    F64x2::new(s[i], s[i + 1])
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn st2(s: &mut [f64], i: usize, v: F64x2) {
    let [a, b] = v.to_array();
    s[i] = a;
    s[i + 1] = b;
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn st2_rev(s: &mut [f64], i: usize, v: F64x2) {
    let [a, b] = v.to_array();
    s[i] = b;
    s[i + 1] = a;
}

/// Read-only `f64` spectrum tables needed to populate packed FFT buffers.
pub(crate) struct SpectrumTablesF64<'a> {
    pub h0_re: &'a [f64],
    pub h0_im: &'a [f64],
    pub h0c_re: &'a [f64],
    pub h0c_im: &'a [f64],
    pub omega: &'a [f64],
    pub chop_kx: &'a [f64],
    pub chop_kz: &'a [f64],
}

/// Zero-cost abstraction supplying `(cos(ωt), sin(ωt))` phasors either by
/// reading precomputed slices or by rotating a [`PhasorStateF64`] in place.
trait PhasorSourceF64 {
    fn next_scalar(&mut self, idx: usize) -> (f64, f64);
    fn next_simd(&mut self, idx: usize) -> (F64x2, F64x2);
}

struct ReadPhasorsF64<'a> {
    c: &'a [f64],
    s: &'a [f64],
}

impl PhasorSourceF64 for ReadPhasorsF64<'_> {
    #[inline(always)]
    fn next_scalar(&mut self, idx: usize) -> (f64, f64) {
        (self.c[idx], self.s[idx])
    }

    #[inline(always)]
    fn next_simd(&mut self, idx: usize) -> (F64x2, F64x2) {
        (ld2(self.c, idx), ld2(self.s, idx))
    }
}

struct RotatePhasorsF64<'a, const RENORM: bool> {
    phasors: &'a mut PhasorStateF64,
    half_v: F64x2,
    three_v: F64x2,
}

impl<const RENORM: bool> PhasorSourceF64 for RotatePhasorsF64<'_, RENORM> {
    #[inline(always)]
    fn next_scalar(&mut self, idx: usize) -> (f64, f64) {
        let (c, s) = (self.phasors.c[idx], self.phasors.s[idx]);
        let (dc, ds) = (self.phasors.rotor_c[idx], self.phasors.rotor_s[idx]);
        let mut nc = c * dc - s * ds;
        let mut ns = s * dc + c * ds;
        if RENORM {
            let inv = 0.5 * (3.0 - (nc * nc + ns * ns));
            nc *= inv;
            ns *= inv;
        }
        self.phasors.c[idx] = nc;
        self.phasors.s[idx] = ns;
        (nc, ns)
    }

    #[inline(always)]
    fn next_simd(&mut self, idx: usize) -> (F64x2, F64x2) {
        let c = ld2(&self.phasors.c, idx);
        let s = ld2(&self.phasors.s, idx);
        let dc = ld2(&self.phasors.rotor_c, idx);
        let ds = ld2(&self.phasors.rotor_s, idx);
        let mut nc = c * dc - s * ds;
        let mut ns = s * dc + c * ds;
        if RENORM {
            let inv = self.half_v * (self.three_v - (nc * nc + ns * ns));
            nc *= inv;
            ns *= inv;
        }
        st2(&mut self.phasors.c, idx, nc);
        st2(&mut self.phasors.s, idx, ns);
        (nc, ns)
    }
}

/// Fills packed SoA Fourier buffers `(buf_a_re, buf_a_im, buf_b_re, buf_b_im)`
/// for active rows `0..=active_max_z` (and their conjugate mirrors) of one
/// `n × n` `f64` ocean grid using [`F64x2`] SIMD across interior rows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_packed_spectra_f64(
    n: usize,
    active_max_z: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF64<'_>,
    phasor_c: &[f64],
    phasor_s: &[f64],
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let mut src = ReadPhasorsF64 {
        c: phasor_c,
        s: phasor_s,
    };
    fill_packed_spectra_with(
        n,
        active_max_z,
        no_chop,
        tbl,
        &mut src,
        buf_a_re,
        buf_a_im,
        buf_b_re,
        buf_b_im,
    );
}

/// Fuses steady-state uniform-`dt` phasor rotation (with optional unit-circle
/// renormalisation) into the packed SoA Fourier buffer fill for active rows
/// `0..=active_max_z`, avoiding a separate pass over `phasor_c` and `phasor_s`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rotate_and_fill_packed_spectra_f64(
    n: usize,
    active_max_z: usize,
    no_chop: bool,
    renorm: bool,
    tbl: &SpectrumTablesF64<'_>,
    phasors: &mut PhasorStateF64,
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let half_v = F64x2::splat(0.5);
    let three_v = F64x2::splat(3.0);
    if renorm {
        let mut src = RotatePhasorsF64::<true> {
            phasors,
            half_v,
            three_v,
        };
        fill_packed_spectra_with(
            n,
            active_max_z,
            no_chop,
            tbl,
            &mut src,
            buf_a_re,
            buf_a_im,
            buf_b_re,
            buf_b_im,
        );
    } else {
        let mut src = RotatePhasorsF64::<false> {
            phasors,
            half_v,
            three_v,
        };
        fill_packed_spectra_with(
            n,
            active_max_z,
            no_chop,
            tbl,
            &mut src,
            buf_a_re,
            buf_a_im,
            buf_b_re,
            buf_b_im,
        );
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn fill_packed_spectra_with<S: PhasorSourceF64>(
    n: usize,
    active_max_z: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF64<'_>,
    src: &mut S,
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let half = n / 2;
    let max_z = active_max_z.min(half);

    for ix in 0..=half {
        let (c, s) = src.next_scalar(ix);
        let neg_idx = (n - ix) % n;
        fill_scalar_bin_f64(
            ix, neg_idx, no_chop, tbl, c, s, buf_a_re, buf_a_im, buf_b_re, buf_b_im,
        );
    }
    if max_z == half {
        let row = half * n;
        for ix in 0..=half {
            let idx = row + ix;
            let (c, s) = src.next_scalar(idx);
            let neg_idx = row + ((n - ix) % n);
            fill_scalar_bin_f64(
                idx, neg_idx, no_chop, tbl, c, s, buf_a_re, buf_a_im, buf_b_re, buf_b_im,
            );
        }
    }

    let one_v = F64x2::splat(1.0);
    let pairs = n.saturating_sub(2) / 2;
    let simd_end = 1 + pairs * 2;
    let interior_end = max_z.min(half.saturating_sub(1));
    for iz in 1..=interior_end {
        let row = iz * n;
        let neg_row = (n - iz) * n;
        let (c0, s0) = src.next_scalar(row);
        fill_scalar_bin_f64(
            row, neg_row, no_chop, tbl, c0, s0, buf_a_re, buf_a_im, buf_b_re, buf_b_im,
        );

        for p in 0..pairs {
            let ix = 1 + p * 2;
            let idx = row + ix;
            let m_idx = neg_row + (n - ix - 1);
            let (c, s) = src.next_simd(idx);
            fill_simd_pair_f64(
                idx, m_idx, no_chop, one_v, tbl, c, s, buf_a_re, buf_a_im, buf_b_re, buf_b_im,
            );
        }

        for ix in simd_end..n {
            let idx = row + ix;
            let (c, s) = src.next_scalar(idx);
            fill_scalar_bin_f64(
                idx,
                neg_row + (n - ix),
                no_chop,
                tbl,
                c,
                s,
                buf_a_re,
                buf_a_im,
                buf_b_re,
                buf_b_im,
            );
        }
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn fill_simd_pair_f64(
    idx: usize,
    m_idx: usize,
    no_chop: bool,
    one_v: F64x2,
    tbl: &SpectrumTablesF64<'_>,
    c: F64x2,
    s: F64x2,
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let (ar, ai) = (ld2(tbl.h0_re, idx), ld2(tbl.h0_im, idx));
    let (br, bi) = (ld2(tbl.h0c_re, idx), ld2(tbl.h0c_im, idx));
    let w = ld2(tbl.omega, idx);

    let p_re = ar * c + ai * s;
    let p_im = ai * c - ar * s;
    let q_re = br * c - bi * s;
    let q_im = bi * c + br * s;
    let h_re = p_re + q_re;
    let h_im = p_im + q_im;
    let dh_re = w * (p_im - q_im);
    let dh_im = -(w * (p_re - q_re));

    if no_chop {
        st2(buf_a_re, idx, h_re - dh_im);
        st2(buf_b_im, idx, h_im + dh_re);
        st2_rev(buf_a_re, m_idx, h_re + dh_im);
        st2_rev(buf_b_im, m_idx, -h_im + dh_re);
    } else {
        let ckx = ld2(tbl.chop_kx, idx);
        let ckz = ld2(tbl.chop_kz, idx);
        let scale_a = one_v - ckx;
        let scale_neg = one_v + ckx;

        st2(buf_a_re, idx, h_re * scale_a);
        st2(buf_a_im, idx, h_im * scale_a);
        st2_rev(buf_a_re, m_idx, h_re * scale_neg);
        st2_rev(buf_a_im, m_idx, -(h_im * scale_neg));

        let dz_re = -(ckz * h_im);
        let dz_im = ckz * h_re;
        st2(buf_b_re, idx, dz_re - dh_im);
        st2(buf_b_im, idx, dz_im + dh_re);
        st2_rev(buf_b_re, m_idx, dz_re + dh_im);
        st2_rev(buf_b_im, m_idx, -dz_im + dh_re);
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_scalar_bin_f64(
    idx: usize,
    neg_idx: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF64<'_>,
    c: f64,
    s: f64,
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let (ar, ai) = (tbl.h0_re[idx], tbl.h0_im[idx]);
    let (br, bi) = (tbl.h0c_re[idx], tbl.h0c_im[idx]);
    let w = tbl.omega[idx];

    let p_re = ar * c + ai * s;
    let p_im = ai * c - ar * s;
    let q_re = br * c - bi * s;
    let q_im = bi * c + br * s;
    let h_re = p_re + q_re;
    let h_im = p_im + q_im;
    let dh_re = w * (p_im - q_im);
    let dh_im = -(w * (p_re - q_re));

    if no_chop {
        buf_a_re[idx] = h_re - dh_im;
        buf_b_im[idx] = h_im + dh_re;
        if neg_idx != idx {
            buf_a_re[neg_idx] = h_re + dh_im;
            buf_b_im[neg_idx] = -h_im + dh_re;
        }
    } else {
        let ckx = tbl.chop_kx[idx];
        let scale_a = 1.0 - ckx;
        buf_a_re[idx] = h_re * scale_a;
        buf_a_im[idx] = h_im * scale_a;

        let ckz = tbl.chop_kz[idx];
        let dz_re = -(ckz * h_im);
        let dz_im = ckz * h_re;
        buf_b_re[idx] = dz_re - dh_im;
        buf_b_im[idx] = dz_im + dh_re;

        if neg_idx != idx {
            let scale_neg = 1.0 + ckx;
            buf_a_re[neg_idx] = h_re * scale_neg;
            buf_a_im[neg_idx] = -(h_im * scale_neg);
            buf_b_re[neg_idx] = dz_re + dh_im;
            buf_b_im[neg_idx] = -dz_im + dh_re;
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use crate::ocean_params::OceanParams;
    use crate::ocean_spectrum::build_initial_spectrum;

    use super::*;

    /// Verifies fused `rotate_and_fill_packed_spectra_f64` produces bit-identical
    /// packed Fourier grids to separate `PhasorStateF64::advance` +
    /// `fill_packed_spectra_f64` across regular and renormalisation steps, for
    /// both choppy and zero-chop modes and banded/full `active_max_z`.
    #[test]
    fn fused_rotate_and_fill_matches_separate_advance_and_fill() {
        let n = 16usize;
        let total = n * n;
        for (no_chop, active_max_z) in [(false, n / 2), (true, n / 2), (false, 3)] {
            let mut params = OceanParams::open_sea(10.0, 100.0, 120.0, n, 42);
            if no_chop {
                params.choppiness = 0.0;
            }
            let init = build_initial_spectrum(&params);
            let half_total = init.omega.len();
            let tbl = SpectrumTablesF64 {
                h0_re: &init.tables[0..half_total],
                h0_im: &init.tables[half_total..2 * half_total],
                h0c_re: &init.tables[2 * half_total..3 * half_total],
                h0c_im: &init.tables[3 * half_total..4 * half_total],
                omega: &init.omega,
                chop_kx: &init.tables[4 * half_total..5 * half_total],
                chop_kz: &init.tables[5 * half_total..6 * half_total],
            };

            let mut sep_phasors = PhasorStateF64::new(half_total);
            let mut fused_phasors = PhasorStateF64::new(half_total);
            let active_len = (active_max_z + 1) * n;
            let dt = 0.05;
            let mut prev_t = 0.0;
            // Step across a full renormalisation interval (65 steps) to exercise
            // both `RENORM = false` and `RENORM = true`.
            for step in 1..=66 {
                let t = (step as f64) * dt;
                sep_phasors.advance(&init.omega, t, prev_t, dt);
                let (mut sa_re, mut sa_im, mut sb_re, mut sb_im) = (
                    vec![0.0; total],
                    vec![0.0; total],
                    vec![0.0; total],
                    vec![0.0; total],
                );
                fill_packed_spectra_f64(
                    n,
                    active_max_z,
                    no_chop,
                    &tbl,
                    &sep_phasors.c,
                    &sep_phasors.s,
                    &mut sa_re,
                    &mut sa_im,
                    &mut sb_re,
                    &mut sb_im,
                );

                let (mut fa_re, mut fa_im, mut fb_re, mut fb_im) = (
                    vec![0.0; total],
                    vec![0.0; total],
                    vec![0.0; total],
                    vec![0.0; total],
                );
                if let Some(renorm) =
                    fused_phasors.prepare_fused_step(&init.omega, active_len, t, prev_t, dt)
                {
                    rotate_and_fill_packed_spectra_f64(
                        n,
                        active_max_z,
                        no_chop,
                        renorm,
                        &tbl,
                        &mut fused_phasors,
                        &mut fa_re,
                        &mut fa_im,
                        &mut fb_re,
                        &mut fb_im,
                    );
                } else {
                    fill_packed_spectra_f64(
                        n,
                        active_max_z,
                        no_chop,
                        &tbl,
                        &fused_phasors.c,
                        &fused_phasors.s,
                        &mut fa_re,
                        &mut fa_im,
                        &mut fb_re,
                        &mut fb_im,
                    );
                }

                assert_eq!(fa_re, sa_re, "a_re mismatch at step {step}");
                assert_eq!(fa_im, sa_im, "a_im mismatch at step {step}");
                assert_eq!(fb_re, sb_re, "b_re mismatch at step {step}");
                assert_eq!(fb_im, sb_im, "b_im mismatch at step {step}");
                prev_t = t;
            }
        }
    }
}
