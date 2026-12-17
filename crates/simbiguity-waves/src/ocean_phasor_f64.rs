//! Double-precision (`f64`) SIMD phasor recurrence and packed-spectrum fill
//! kernels for [`crate::Ocean`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, F64x2};

use crate::ocean_spectrum::is_same_dt;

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

/// Number of uniform-`dt` phasor recurrence steps between SIMD Newton-Raphson
/// unit-circle renormalisations in `f64`.
const PHASOR_RENORM_INTERVAL: u32 = 64;

/// Per-bin `(cos(ωt), sin(ωt))` phasor recurrence state in `f64`.
#[derive(Debug, Clone)]
pub(crate) struct PhasorStateF64 {
    pub c: Vec<f64>,
    pub s: Vec<f64>,
    rotor_c: Vec<f64>,
    rotor_s: Vec<f64>,
    cached_dt: Option<f64>,
    steps: u32,
}

impl PhasorStateF64 {
    /// Initializes all phasors to `(1, 0)` at `t = 0`.
    pub(crate) fn new(len: usize) -> Self {
        Self {
            c: vec![1.0_f64; len],
            s: vec![0.0_f64; len],
            rotor_c: vec![1.0_f64; len],
            rotor_s: vec![0.0_f64; len],
            cached_dt: None,
            steps: 0,
        }
    }

    /// Advances all bins to time `t` using SIMD complex rotation when `dt`
    /// matches the cached step, or exact [`float::sin_cos`] otherwise.
    pub(crate) fn advance(&mut self, omega: &[f64], t: f64, prev_time: f64, dt: f64) {
        if t == 0.0 {
            self.c.fill(1.0);
            self.s.fill(0.0);
            self.steps = 0;
            return;
        }
        if let Some(cdt) = self.cached_dt {
            if dt.is_finite() && dt != 0.0 && is_same_dt(dt, cdt, t) {
                self.rotate_simd();
                return;
            }
        }
        self.seed_exact(omega, t, prev_time, dt);
    }

    fn rotate_simd(&mut self) {
        self.steps += 1;
        let renorm = self.steps >= PHASOR_RENORM_INTERVAL;
        if renorm {
            self.steps = 0;
        }
        let half_v = F64x2::splat(0.5);
        let three_v = F64x2::splat(3.0);
        let len = self.c.len();
        if self.s.len() < len || self.rotor_c.len() < len || self.rotor_s.len() < len {
            return;
        }
        let pairs = len / 2;
        let aligned = pairs * 2;
        let (c_s, s_s) = (&mut self.c[..aligned], &mut self.s[..aligned]);
        let (rc_s, rs_s) = (&self.rotor_c[..aligned], &self.rotor_s[..aligned]);
        for p in 0..pairs {
            let i = p * 2;
            let c = ld2(c_s, i);
            let s = ld2(s_s, i);
            let dc = ld2(rc_s, i);
            let ds = ld2(rs_s, i);
            let mut nc = c * dc - s * ds;
            let mut ns = s * dc + c * ds;
            if renorm {
                let inv = half_v * (three_v - (nc * nc + ns * ns));
                nc *= inv;
                ns *= inv;
            }
            st2(c_s, i, nc);
            st2(s_s, i, ns);
        }
        for i in aligned..len {
            let (c, s) = (self.c[i], self.s[i]);
            let (dc, ds) = (self.rotor_c[i], self.rotor_s[i]);
            let mut nc = c * dc - s * ds;
            let mut ns = s * dc + c * ds;
            if renorm {
                let inv = 0.5 * (3.0 - (nc * nc + ns * ns));
                nc *= inv;
                ns *= inv;
            }
            self.c[i] = nc;
            self.s[i] = ns;
        }
    }

    fn seed_exact(&mut self, omega: &[f64], t: f64, prev_time: f64, dt: f64) {
        let reuse_as_rotor = prev_time == 0.0 && dt.is_finite() && dt != 0.0;
        let compute_rotor = !reuse_as_rotor && dt.is_finite() && dt != 0.0;
        for (i, &w) in omega.iter().enumerate() {
            if w == 0.0 {
                self.c[i] = 1.0;
                self.s[i] = 0.0;
                if reuse_as_rotor || compute_rotor {
                    self.rotor_c[i] = 1.0;
                    self.rotor_s[i] = 0.0;
                }
            } else {
                let (s, c) = float::sin_cos(w * t);
                self.c[i] = c;
                self.s[i] = s;
                if reuse_as_rotor {
                    self.rotor_c[i] = c;
                    self.rotor_s[i] = s;
                } else if compute_rotor {
                    let (ds, dc) = float::sin_cos(w * dt);
                    self.rotor_c[i] = dc;
                    self.rotor_s[i] = ds;
                }
            }
        }
        self.cached_dt = if reuse_as_rotor || compute_rotor {
            Some(dt)
        } else {
            None
        };
        self.steps = 0;
    }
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
    pub phasor_c: &'a [f64],
    pub phasor_s: &'a [f64],
}

/// Fills packed SoA Fourier buffers `(buf_a_re, buf_a_im, buf_b_re, buf_b_im)`
/// for one `n × n` `f64` ocean grid using [`F64x2`] SIMD across interior rows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_packed_spectra_f64(
    n: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF64<'_>,
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let half = n / 2;

    for iz in [0usize, half] {
        let row = iz * n;
        for ix in 0..=half {
            let idx = row + ix;
            let neg_idx = row + ((n - ix) % n);
            fill_scalar_bin_f64(
                idx, neg_idx, no_chop, tbl, buf_a_re, buf_a_im, buf_b_re, buf_b_im,
            );
        }
    }

    let one_v = F64x2::splat(1.0);
    let pairs = n.saturating_sub(2) / 2;
    let simd_end = 1 + pairs * 2;
    for iz in 1..half {
        let row = iz * n;
        let neg_row = (n - iz) * n;
        fill_scalar_bin_f64(
            row, neg_row, no_chop, tbl, buf_a_re, buf_a_im, buf_b_re, buf_b_im,
        );

        for p in 0..pairs {
            let ix = 1 + p * 2;
            let idx = row + ix;
            let m_idx = neg_row + (n - ix - 1);
            let (c, s) = (ld2(tbl.phasor_c, idx), ld2(tbl.phasor_s, idx));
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

        for ix in simd_end..n {
            fill_scalar_bin_f64(
                row + ix,
                neg_row + (n - ix),
                no_chop,
                tbl,
                buf_a_re,
                buf_a_im,
                buf_b_re,
                buf_b_im,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_scalar_bin_f64(
    idx: usize,
    neg_idx: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF64<'_>,
    buf_a_re: &mut [f64],
    buf_a_im: &mut [f64],
    buf_b_re: &mut [f64],
    buf_b_im: &mut [f64],
) {
    let (c, s) = (tbl.phasor_c[idx], tbl.phasor_s[idx]);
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
    use super::*;

    /// Verifies `PhasorStateF64` tracks exact `sin_cos(ωt)` across multiple
    /// renormalisation intervals (200 steps) while keeping unit magnitude,
    /// resetting cleanly at `t = 0` and falling back accurately on irregular `dt`.
    #[test]
    fn phasor_f64_recurrence_renormalizes_and_tracks_exact_trig() {
        let omega = [0.0, 0.5, 1.7, 4.3];
        let mut st = PhasorStateF64::new(omega.len());
        let dt = 0.05;
        let mut t = 0.0;
        for _ in 0..200 {
            let next = t + dt;
            st.advance(&omega, next, t, dt);
            t = next;
        }
        for (i, &w) in omega.iter().enumerate() {
            let (es, ec) = float::sin_cos(w * t);
            let mag = float::sqrt(st.c[i] * st.c[i] + st.s[i] * st.s[i]);
            assert!((mag - 1.0).abs() <= 1e-12, "unit drift {mag}");
            assert!((st.c[i] - ec).abs() <= 1e-10, "cos drift");
            assert!((st.s[i] - es).abs() <= 1e-10, "sin drift");
        }
        // Irregular dt reseeds exact trig.
        let t_jump = t + 0.37;
        st.advance(&omega, t_jump, t, 0.37);
        for (i, &w) in omega.iter().enumerate() {
            let (es, ec) = float::sin_cos(w * t_jump);
            assert_eq!(st.c[i], ec);
            assert_eq!(st.s[i], es);
        }
        st.advance(&omega, 0.0, t_jump, -t_jump);
        assert_eq!(st.c, vec![1.0; 4]);
        assert_eq!(st.s, vec![0.0; 4]);
    }
}
