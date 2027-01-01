//! Disjoint row-band spectrum fill fused with L1-hot 1D inverse row FFTs for
//! parallel [`crate::OceanCascades`] stepping.

use simbiguity_math::{F64x2, FftPlan};

use crate::ocean::Ocean;
use crate::ocean_phasor_f64::SpectrumTablesF64;

#[inline(always)]
fn ld2(s: &[f64], i: usize) -> F64x2 {
    F64x2::new(s[i], s[i + 1])
}

#[inline(always)]
fn st2(s: &mut [f64], i: usize, v: F64x2) {
    let [a, b] = v.to_array();
    s[i] = a;
    s[i + 1] = b;
}

#[inline(always)]
fn st2_rev(s: &mut [f64], i: usize, v: F64x2) {
    let [a, b] = v.to_array();
    s[i] = b;
    s[i + 1] = a;
}

/// Disjoint upper/mirror row slice pair of one dense [`Ocean`] cascade (`n >= 8`,
/// `active_max_z == n / 2`) that fills packed Fourier rows and immediately runs
/// their 1D inverse row FFTs while each row stays hot in L1 cache.
pub(crate) struct SpectrumRowBand<'a> {
    n: usize,
    z_start: usize,
    z_end: usize,
    lo_z_start: usize,
    no_chop: bool,
    fused_renorm: Option<bool>,
    tbl: SpectrumTablesF64<'a>,
    phasor_c: &'a mut [f64],
    phasor_s: &'a mut [f64],
    rotor_c: &'a [f64],
    rotor_s: &'a [f64],
    up_a_re: &'a mut [f64],
    up_a_im: &'a mut [f64],
    up_b_re: &'a mut [f64],
    up_b_im: &'a mut [f64],
    lo_a_re: &'a mut [f64],
    lo_a_im: &'a mut [f64],
    lo_b_re: &'a mut [f64],
    lo_b_im: &'a mut [f64],
}

fn split_grid_4_bands(s: &mut [f64], n: usize) -> [(&mut [f64], &mut [f64]); 4] {
    let half = n / 2;
    let q = half / 4;
    let (up0, rest) = s.split_at_mut(q * n);
    let (up1, rest) = rest.split_at_mut(q * n);
    let (up2, rest) = rest.split_at_mut(q * n);
    let (up3, rest) = rest.split_at_mut((half + 1 - 3 * q) * n);
    let (lo3, rest) = rest.split_at_mut((half - 3 * q) * n);
    let (lo2, rest) = rest.split_at_mut(q * n);
    let (lo1, lo0) = rest.split_at_mut(q * n);
    [(up0, lo0), (up1, lo1), (up2, lo2), (up3, lo3)]
}

fn split_upper_4_mut(s: &mut [f64], n: usize) -> [&mut [f64]; 4] {
    let q = (n / 2) / 4;
    let (b0, rest) = s.split_at_mut(q * n);
    let (b1, rest) = rest.split_at_mut(q * n);
    let (b2, b3) = rest.split_at_mut(q * n);
    [b0, b1, b2, b3]
}

fn split_upper_4(s: &[f64], n: usize) -> [&[f64]; 4] {
    let q = (n / 2) / 4;
    let (b0, rest) = s.split_at(q * n);
    let (b1, rest) = rest.split_at(q * n);
    let (b2, b3) = rest.split_at(q * n);
    [b0, b1, b2, b3]
}

/// Splits a dense [`Ocean`] cascade (`n >= 8`, `active_max_z == n / 2`) into
/// four disjoint [`SpectrumRowBand`] jobs covering all `n` rows with zero
/// overlaps.
pub(crate) fn split_dense_spectrum_bands(
    ocean: &mut Ocean,
    fused_renorm: Option<bool>,
) -> [SpectrumRowBand<'_>; 4] {
    let n = ocean.params.resolution;
    let half = n / 2;
    let q = half / 4;
    let no_chop = ocean.params.choppiness == 0.0;

    let [a_re0, a_re1, a_re2, a_re3] = split_grid_4_bands(&mut ocean.buf_a_re, n);
    let [a_im0, a_im1, a_im2, a_im3] = split_grid_4_bands(&mut ocean.buf_a_im, n);
    let [b_re0, b_re1, b_re2, b_re3] = split_grid_4_bands(&mut ocean.buf_b_re, n);
    let [b_im0, b_im1, b_im2, b_im3] = split_grid_4_bands(&mut ocean.buf_b_im, n);
    let [pc0, pc1, pc2, pc3] = split_upper_4_mut(&mut ocean.phasors.c, n);
    let [ps0, ps1, ps2, ps3] = split_upper_4_mut(&mut ocean.phasors.s, n);
    let [rc0, rc1, rc2, rc3] = split_upper_4(&ocean.phasors.rotor_c, n);
    let [rs0, rs1, rs2, rs3] = split_upper_4(&ocean.phasors.rotor_s, n);
    let make_tbl = || SpectrumTablesF64 {
        h0_re: &ocean.h0_re,
        h0_im: &ocean.h0_im,
        h0c_re: &ocean.h0c_re,
        h0c_im: &ocean.h0c_im,
        omega: &ocean.omega,
        chop_kx: &ocean.chop_kx,
        chop_kz: &ocean.chop_kz,
    };
    let ranges = [
        (0, q, n - q + 1),
        (q, 2 * q, n - 2 * q + 1),
        (2 * q, 3 * q, n - 3 * q + 1),
        (3 * q, half + 1, half + 1),
    ];

    macro_rules! band {
        ($i:expr, $are:expr, $aim:expr, $bre:expr, $bim:expr, $pc:expr, $ps:expr, $rc:expr, $rs:expr) => {
            SpectrumRowBand {
                n,
                z_start: ranges[$i].0,
                z_end: ranges[$i].1,
                lo_z_start: ranges[$i].2,
                no_chop,
                fused_renorm,
                tbl: make_tbl(),
                phasor_c: $pc,
                phasor_s: $ps,
                rotor_c: $rc,
                rotor_s: $rs,
                up_a_re: $are.0,
                up_a_im: $aim.0,
                up_b_re: $bre.0,
                up_b_im: $bim.0,
                lo_a_re: $are.1,
                lo_a_im: $aim.1,
                lo_b_re: $bre.1,
                lo_b_im: $bim.1,
            }
        };
    }

    [
        band!(0, a_re0, a_im0, b_re0, b_im0, pc0, ps0, rc0, rs0),
        band!(1, a_re1, a_im1, b_re1, b_im1, pc1, ps1, rc1, rs1),
        band!(2, a_re2, a_im2, b_re2, b_im2, pc2, ps2, rc2, rs2),
        band!(3, a_re3, a_im3, b_re3, b_im3, pc3, ps3, rc3, rs3),
    ]
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn transform_row_pair(
    plan: &FftPlan,
    no_chop: bool,
    a_re: &mut [f64],
    a_im: &mut [f64],
    b_re: &mut [f64],
    b_im: &mut [f64],
    sr: &mut [f64],
    si: &mut [f64],
) {
    if no_chop {
        let _ = plan.ifft_soa_unnormalized_with_scratch(a_re, b_im, sr, si);
    } else {
        let _ = plan.ifft_soa_unnormalized_with_scratch(a_re, a_im, sr, si);
        let _ = plan.ifft_soa_unnormalized_with_scratch(b_re, b_im, sr, si);
    }
}

impl SpectrumRowBand<'_> {
    /// Fills this band's upper and mirror rows and immediately runs their 1D
    /// inverse row FFTs while each row pair is hot in L1 cache.
    pub(crate) fn run(&mut self, plan: &FftPlan, sr: &mut [f64], si: &mut [f64]) {
        match self.fused_renorm {
            Some(true) => self.run_mode::<true, true>(plan, sr, si),
            Some(false) => self.run_mode::<true, false>(plan, sr, si),
            None => self.run_mode::<false, false>(plan, sr, si),
        }
    }

    fn run_mode<const ROTATE: bool, const RENORM: bool>(
        &mut self,
        plan: &FftPlan,
        sr: &mut [f64],
        si: &mut [f64],
    ) {
        let n = self.n;
        let half = n / 2;
        let no_chop = self.no_chop;
        let one_v = F64x2::splat(1.0);
        let half_v = F64x2::splat(0.5);
        let three_v = F64x2::splat(3.0);
        let pairs = n.saturating_sub(2) / 2;
        let simd_end = 1 + pairs * 2;

        for iz in self.z_start..self.z_end {
            let local_off = (iz - self.z_start) * n;
            let global_row = iz * n;
            let up_ar = &mut self.up_a_re[local_off..local_off + n];
            let up_ai = &mut self.up_a_im[local_off..local_off + n];
            let up_br = &mut self.up_b_re[local_off..local_off + n];
            let up_bi = &mut self.up_b_im[local_off..local_off + n];
            let pc = &mut self.phasor_c[local_off..local_off + n];
            let ps = &mut self.phasor_s[local_off..local_off + n];
            let rc = &self.rotor_c[local_off..local_off + n];
            let rs = &self.rotor_s[local_off..local_off + n];

            if iz == 0 || iz == half {
                for ix in 0..=half {
                    let (c, s) = step_scalar::<ROTATE, RENORM>(pc, ps, rc, rs, ix);
                    let neg_ix = (n - ix) % n;
                    let m = eval_mode_scalar(&self.tbl, global_row + ix, c, s);
                    write_bin_scalar(m, no_chop, ix, up_ar, up_ai, up_br, up_bi);
                    if neg_ix != ix {
                        write_conj_scalar(m, no_chop, neg_ix, up_ar, up_ai, up_br, up_bi);
                    }
                }
                transform_row_pair(plan, no_chop, up_ar, up_ai, up_br, up_bi, sr, si);
            } else {
                let lo_off = ((n - iz) - self.lo_z_start) * n;
                let lo_ar = &mut self.lo_a_re[lo_off..lo_off + n];
                let lo_ai = &mut self.lo_a_im[lo_off..lo_off + n];
                let lo_br = &mut self.lo_b_re[lo_off..lo_off + n];
                let lo_bi = &mut self.lo_b_im[lo_off..lo_off + n];

                let (c0, s0) = step_scalar::<ROTATE, RENORM>(pc, ps, rc, rs, 0);
                let m0 = eval_mode_scalar(&self.tbl, global_row, c0, s0);
                write_bin_scalar(m0, no_chop, 0, up_ar, up_ai, up_br, up_bi);
                write_conj_scalar(m0, no_chop, 0, lo_ar, lo_ai, lo_br, lo_bi);

                for p in 0..pairs {
                    let ix = 1 + p * 2;
                    let m_ix = n - ix - 1;
                    let (c, s) = step_simd::<ROTATE, RENORM>(pc, ps, rc, rs, ix, half_v, three_v);
                    fill_pair_row_simd(
                        global_row + ix,
                        ix,
                        m_ix,
                        no_chop,
                        one_v,
                        &self.tbl,
                        c,
                        s,
                        up_ar,
                        up_ai,
                        up_br,
                        up_bi,
                        lo_ar,
                        lo_ai,
                        lo_br,
                        lo_bi,
                    );
                }

                for ix in simd_end..n {
                    let (c, s) = step_scalar::<ROTATE, RENORM>(pc, ps, rc, rs, ix);
                    let m = eval_mode_scalar(&self.tbl, global_row + ix, c, s);
                    write_bin_scalar(m, no_chop, ix, up_ar, up_ai, up_br, up_bi);
                    write_conj_scalar(m, no_chop, n - ix, lo_ar, lo_ai, lo_br, lo_bi);
                }

                transform_row_pair(plan, no_chop, up_ar, up_ai, up_br, up_bi, sr, si);
                transform_row_pair(plan, no_chop, lo_ar, lo_ai, lo_br, lo_bi, sr, si);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ScalarMode {
    h_re: f64,
    h_im: f64,
    dh_re: f64,
    dh_im: f64,
    ckx: f64,
    ckz: f64,
}

#[inline(always)]
fn eval_mode_scalar(tbl: &SpectrumTablesF64<'_>, g_idx: usize, c: f64, s: f64) -> ScalarMode {
    let (ar, ai) = (tbl.h0_re[g_idx], tbl.h0_im[g_idx]);
    let (br, bi) = (tbl.h0c_re[g_idx], tbl.h0c_im[g_idx]);
    let w = tbl.omega[g_idx];
    let p_re = ar * c + ai * s;
    let p_im = ai * c - ar * s;
    let q_re = br * c - bi * s;
    let q_im = bi * c + br * s;
    ScalarMode {
        h_re: p_re + q_re,
        h_im: p_im + q_im,
        dh_re: w * (p_im - q_im),
        dh_im: -(w * (p_re - q_re)),
        ckx: tbl.chop_kx[g_idx],
        ckz: tbl.chop_kz[g_idx],
    }
}

#[inline(always)]
fn write_bin_scalar(
    m: ScalarMode,
    no_chop: bool,
    ix: usize,
    ar: &mut [f64],
    ai: &mut [f64],
    br: &mut [f64],
    bi: &mut [f64],
) {
    if no_chop {
        ar[ix] = m.h_re - m.dh_im;
        bi[ix] = m.h_im + m.dh_re;
    } else {
        let scale_a = 1.0 - m.ckx;
        ar[ix] = m.h_re * scale_a;
        ai[ix] = m.h_im * scale_a;
        let dz_re = -(m.ckz * m.h_im);
        let dz_im = m.ckz * m.h_re;
        br[ix] = dz_re - m.dh_im;
        bi[ix] = dz_im + m.dh_re;
    }
}

#[inline(always)]
fn write_conj_scalar(
    m: ScalarMode,
    no_chop: bool,
    neg_ix: usize,
    ar: &mut [f64],
    ai: &mut [f64],
    br: &mut [f64],
    bi: &mut [f64],
) {
    if no_chop {
        ar[neg_ix] = m.h_re + m.dh_im;
        bi[neg_ix] = -m.h_im + m.dh_re;
    } else {
        let scale_neg = 1.0 + m.ckx;
        ar[neg_ix] = m.h_re * scale_neg;
        ai[neg_ix] = -(m.h_im * scale_neg);
        let dz_re = -(m.ckz * m.h_im);
        let dz_im = m.ckz * m.h_re;
        br[neg_ix] = dz_re + m.dh_im;
        bi[neg_ix] = -dz_im + m.dh_re;
    }
}

#[inline(always)]
fn step_scalar<const ROTATE: bool, const RENORM: bool>(
    pc: &mut [f64],
    ps: &mut [f64],
    rc: &[f64],
    rs: &[f64],
    ix: usize,
) -> (f64, f64) {
    if !ROTATE {
        return (pc[ix], ps[ix]);
    }
    let (c, s) = (pc[ix], ps[ix]);
    let (dc, ds) = (rc[ix], rs[ix]);
    let mut nc = c * dc - s * ds;
    let mut ns = s * dc + c * ds;
    if RENORM {
        let inv = 0.5 * (3.0 - (nc * nc + ns * ns));
        nc *= inv;
        ns *= inv;
    }
    pc[ix] = nc;
    ps[ix] = ns;
    (nc, ns)
}

#[inline(always)]
fn step_simd<const ROTATE: bool, const RENORM: bool>(
    pc: &mut [f64],
    ps: &mut [f64],
    rc: &[f64],
    rs: &[f64],
    ix: usize,
    half_v: F64x2,
    three_v: F64x2,
) -> (F64x2, F64x2) {
    if !ROTATE {
        return (ld2(pc, ix), ld2(ps, ix));
    }
    let (c, s) = (ld2(pc, ix), ld2(ps, ix));
    let (dc, ds) = (ld2(rc, ix), ld2(rs, ix));
    let mut nc = c * dc - s * ds;
    let mut ns = s * dc + c * ds;
    if RENORM {
        let inv = half_v * (three_v - (nc * nc + ns * ns));
        nc *= inv;
        ns *= inv;
    }
    st2(pc, ix, nc);
    st2(ps, ix, ns);
    (nc, ns)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn fill_pair_row_simd(
    g_idx: usize,
    ix: usize,
    m_ix: usize,
    no_chop: bool,
    one_v: F64x2,
    tbl: &SpectrumTablesF64<'_>,
    c: F64x2,
    s: F64x2,
    up_ar: &mut [f64],
    up_ai: &mut [f64],
    up_br: &mut [f64],
    up_bi: &mut [f64],
    lo_ar: &mut [f64],
    lo_ai: &mut [f64],
    lo_br: &mut [f64],
    lo_bi: &mut [f64],
) {
    let (ar, ai) = (ld2(tbl.h0_re, g_idx), ld2(tbl.h0_im, g_idx));
    let (br, bi) = (ld2(tbl.h0c_re, g_idx), ld2(tbl.h0c_im, g_idx));
    let w = ld2(tbl.omega, g_idx);
    let p_re = ar * c + ai * s;
    let p_im = ai * c - ar * s;
    let q_re = br * c - bi * s;
    let q_im = bi * c + br * s;
    let h_re = p_re + q_re;
    let h_im = p_im + q_im;
    let dh_re = w * (p_im - q_im);
    let dh_im = -(w * (p_re - q_re));
    if no_chop {
        st2(up_ar, ix, h_re - dh_im);
        st2(up_bi, ix, h_im + dh_re);
        st2_rev(lo_ar, m_ix, h_re + dh_im);
        st2_rev(lo_bi, m_ix, -h_im + dh_re);
    } else {
        let ckx = ld2(tbl.chop_kx, g_idx);
        let ckz = ld2(tbl.chop_kz, g_idx);
        let scale_a = one_v - ckx;
        let scale_neg = one_v + ckx;
        st2(up_ar, ix, h_re * scale_a);
        st2(up_ai, ix, h_im * scale_a);
        st2_rev(lo_ar, m_ix, h_re * scale_neg);
        st2_rev(lo_ai, m_ix, -(h_im * scale_neg));
        let dz_re = -(ckz * h_im);
        let dz_im = ckz * h_re;
        st2(up_br, ix, dz_re - dh_im);
        st2(up_bi, ix, dz_im + dh_re);
        st2_rev(lo_br, m_ix, dz_re + dh_im);
        st2_rev(lo_bi, m_ix, -dz_im + dh_re);
    }
}
