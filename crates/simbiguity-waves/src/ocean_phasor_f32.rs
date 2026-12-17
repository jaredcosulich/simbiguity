//! Single-precision (`f32`) SIMD phasor recurrence and packed-spectrum fill
//! kernels for [`crate::OceanF32`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F32x4;

use crate::ocean_spectrum::is_same_dt;

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn ld4(s: &[f32], i: usize) -> F32x4 {
    F32x4::new(s[i], s[i + 1], s[i + 2], s[i + 3])
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn st4(s: &mut [f32], i: usize, v: F32x4) {
    let [a, b, c, d] = v.to_array();
    s[i] = a;
    s[i + 1] = b;
    s[i + 2] = c;
    s[i + 3] = d;
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn st4_rev(s: &mut [f32], i: usize, v: F32x4) {
    let [a, b, c, d] = v.to_array();
    s[i] = d;
    s[i + 1] = c;
    s[i + 2] = b;
    s[i + 3] = a;
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
fn sin_cos_f32(angle: f64) -> (f32, f32) {
    let (s, c) = float::sin_cos(angle);
    (s as f32, c as f32)
}

/// Number of uniform-`dt` phasor recurrence steps between SIMD Newton-Raphson
/// unit-circle renormalisations in `f32`.
const PHASOR_RENORM_INTERVAL_F32: u32 = 16;

/// Per-bin `(cos(ωt), sin(ωt))` phasor recurrence state in `f32`, packed as
/// four contiguous planes `[c | s | rotor_c | rotor_s]`.
#[derive(Debug, Clone)]
pub(crate) struct PhasorStateF32 {
    len: usize,
    data: Vec<f32>,
    cached_dt: Option<f64>,
    steps: u32,
}

impl PhasorStateF32 {
    /// Initializes all `f32` phasors to `(1, 0)` at `t = 0`.
    pub(crate) fn new(len: usize) -> Self {
        let mut data = vec![0.0_f32; 4 * len];
        data[..len].fill(1.0);
        data[2 * len..3 * len].fill(1.0);
        Self {
            len,
            data,
            cached_dt: None,
            steps: 0,
        }
    }

    #[inline]
    pub(crate) fn c(&self) -> &[f32] {
        &self.data[..self.len]
    }

    #[inline]
    pub(crate) fn s(&self) -> &[f32] {
        &self.data[self.len..2 * self.len]
    }

    /// Advances all bins to time `t` using four-wide [`F32x4`] complex rotation
    /// on uniform `dt`, or exact `f64` [`float::sin_cos`] cast to `f32` otherwise.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn advance(&mut self, omega_f64: &[f64], t: f64, prev_time: f64, dt: f64) {
        let len = self.len;
        if t == 0.0 {
            self.data[..len].fill(1.0);
            self.data[len..2 * len].fill(0.0);
            self.steps = 0;
            return;
        }
        if let Some(cdt) = self.cached_dt {
            if dt.is_finite() && dt != 0.0 && is_same_dt(dt, cdt, t) {
                self.rotate_simd();
                return;
            }
        }
        self.seed_exact(omega_f64, t, prev_time, dt);
    }

    fn rotate_simd(&mut self) {
        self.steps += 1;
        let renorm = self.steps >= PHASOR_RENORM_INTERVAL_F32;
        if renorm {
            self.steps = 0;
        }
        let len = self.len;
        let (cs, rotors) = self.data.split_at_mut(2 * len);
        let (c_all, s_all) = cs.split_at_mut(len);
        let (rc_all, rs_all) = rotors.split_at(len);

        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        let aligned = {
            let half_v = F32x4::splat(0.5);
            let three_v = F32x4::splat(3.0);
            let quads = len / 4;
            let aligned = quads * 4;
            let (c_s, s_s) = (&mut c_all[..aligned], &mut s_all[..aligned]);
            let (rc_s, rs_s) = (&rc_all[..aligned], &rs_all[..aligned]);
            for p in 0..quads {
                let i = p * 4;
                let c = ld4(c_s, i);
                let s = ld4(s_s, i);
                let dc = ld4(rc_s, i);
                let ds = ld4(rs_s, i);
                let mut nc = c * dc - s * ds;
                let mut ns = s * dc + c * ds;
                if renorm {
                    let inv = half_v * (three_v - (nc * nc + ns * ns));
                    nc *= inv;
                    ns *= inv;
                }
                st4(c_s, i, nc);
                st4(s_s, i, ns);
            }
            aligned
        };
        #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
        let aligned = 0usize;

        for i in aligned..len {
            let (c, s) = (c_all[i], s_all[i]);
            let (dc, ds) = (rc_all[i], rs_all[i]);
            let mut nc = c * dc - s * ds;
            let mut ns = s * dc + c * ds;
            if renorm {
                let inv = 0.5_f32 * (3.0_f32 - (nc * nc + ns * ns));
                nc *= inv;
                ns *= inv;
            }
            c_all[i] = nc;
            s_all[i] = ns;
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn seed_exact(&mut self, omega_f64: &[f64], t: f64, prev_time: f64, dt: f64) {
        let reuse_as_rotor = prev_time == 0.0 && dt.is_finite() && dt != 0.0;
        let compute_rotor = !reuse_as_rotor && dt.is_finite() && dt != 0.0;
        let len = self.len;
        for (i, &w) in omega_f64.iter().enumerate() {
            if w == 0.0 {
                self.data[i] = 1.0;
                self.data[len + i] = 0.0;
                if reuse_as_rotor || compute_rotor {
                    self.data[2 * len + i] = 1.0;
                    self.data[3 * len + i] = 0.0;
                }
            } else {
                let (sf, cf) = sin_cos_f32(w * t);
                self.data[i] = cf;
                self.data[len + i] = sf;
                if reuse_as_rotor {
                    self.data[2 * len + i] = cf;
                    self.data[3 * len + i] = sf;
                } else if compute_rotor {
                    let (ds, dc) = sin_cos_f32(w * dt);
                    self.data[2 * len + i] = dc;
                    self.data[3 * len + i] = ds;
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

/// Read-only `f32` spectrum tables needed to populate packed FFT buffers.
pub(crate) struct SpectrumTablesF32<'a> {
    pub h0_re: &'a [f32],
    pub h0_im: &'a [f32],
    pub h0c_re: &'a [f32],
    pub h0c_im: &'a [f32],
    pub omega: &'a [f32],
    pub chop_kx: &'a [f32],
    pub chop_kz: &'a [f32],
    pub phasor_c: &'a [f32],
    pub phasor_s: &'a [f32],
}

/// Fills packed SoA Fourier buffers `(h, dx, dz, vel_y)` for one `n × n` `f32`
/// display ocean grid using four-wide [`F32x4`] SIMD across interior rows.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_packed_spectra_f32(
    n: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF32<'_>,
    h: &mut [f32],
    dx: &mut [f32],
    dz: &mut [f32],
    vel_y: &mut [f32],
) {
    let half = n / 2;

    for iz in [0usize, half] {
        let row = iz * n;
        for ix in 0..=half {
            let idx = row + ix;
            let neg_idx = row + ((n - ix) % n);
            fill_scalar_bin_f32(idx, neg_idx, no_chop, tbl, h, dx, dz, vel_y);
        }
    }

    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    let (one_v, quads, simd_end) = {
        let q = n.saturating_sub(2) / 4;
        (F32x4::splat(1.0), q, 1 + q * 4)
    };
    #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
    let simd_end = 1usize;

    for iz in 1..half {
        let row = iz * n;
        let neg_row = (n - iz) * n;
        fill_scalar_bin_f32(row, neg_row, no_chop, tbl, h, dx, dz, vel_y);

        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        for p in 0..quads {
            let ix = 1 + p * 4;
            let idx = row + ix;
            let m_idx = neg_row + (n - ix - 3);
            let (c, s) = (ld4(tbl.phasor_c, idx), ld4(tbl.phasor_s, idx));
            let (ar, ai) = (ld4(tbl.h0_re, idx), ld4(tbl.h0_im, idx));
            let (br, bi) = (ld4(tbl.h0c_re, idx), ld4(tbl.h0c_im, idx));
            let w = ld4(tbl.omega, idx);

            let p_re = ar * c + ai * s;
            let p_im = ai * c - ar * s;
            let q_re = br * c - bi * s;
            let q_im = bi * c + br * s;
            let h_re = p_re + q_re;
            let h_im = p_im + q_im;
            let dh_re = w * (p_im - q_im);
            let dh_im = -(w * (p_re - q_re));

            if no_chop {
                st4(h, idx, h_re - dh_im);
                st4(vel_y, idx, h_im + dh_re);
                st4_rev(h, m_idx, h_re + dh_im);
                st4_rev(vel_y, m_idx, -h_im + dh_re);
            } else {
                let ckx = ld4(tbl.chop_kx, idx);
                let ckz = ld4(tbl.chop_kz, idx);
                let scale_a = one_v - ckx;
                let scale_neg = one_v + ckx;

                st4(h, idx, h_re * scale_a);
                st4(dx, idx, h_im * scale_a);
                st4_rev(h, m_idx, h_re * scale_neg);
                st4_rev(dx, m_idx, -(h_im * scale_neg));

                let dz_re = -(ckz * h_im);
                let dz_im = ckz * h_re;
                st4(dz, idx, dz_re - dh_im);
                st4(vel_y, idx, dz_im + dh_re);
                st4_rev(dz, m_idx, dz_re + dh_im);
                st4_rev(vel_y, m_idx, -dz_im + dh_re);
            }
        }

        for ix in simd_end..n {
            fill_scalar_bin_f32(row + ix, neg_row + (n - ix), no_chop, tbl, h, dx, dz, vel_y);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_scalar_bin_f32(
    idx: usize,
    neg_idx: usize,
    no_chop: bool,
    tbl: &SpectrumTablesF32<'_>,
    h: &mut [f32],
    dx: &mut [f32],
    dz: &mut [f32],
    vel_y: &mut [f32],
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
        h[idx] = h_re - dh_im;
        vel_y[idx] = h_im + dh_re;
        if neg_idx != idx {
            h[neg_idx] = h_re + dh_im;
            vel_y[neg_idx] = -h_im + dh_re;
        }
    } else {
        let ckx = tbl.chop_kx[idx];
        let scale_a = 1.0_f32 - ckx;
        h[idx] = h_re * scale_a;
        dx[idx] = h_im * scale_a;

        let ckz = tbl.chop_kz[idx];
        let dz_re = -(ckz * h_im);
        let dz_im = ckz * h_re;
        dz[idx] = dz_re - dh_im;
        vel_y[idx] = dz_im + dh_re;

        if neg_idx != idx {
            let scale_neg = 1.0_f32 + ckx;
            h[neg_idx] = h_re * scale_neg;
            dx[neg_idx] = -(h_im * scale_neg);
            dz[neg_idx] = dz_re + dh_im;
            vel_y[neg_idx] = -dz_im + dh_re;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `PhasorStateF32` keeps unit-circle accuracy across multiple
    /// `f32` renormalisation intervals (128 steps) and reseeds cleanly on
    /// irregular `dt` or `t = 0`.
    #[test]
    fn phasor_f32_recurrence_renormalizes_and_tracks_exact_trig() {
        let omega = [0.0, 0.5, 1.7, 4.3];
        let mut st = PhasorStateF32::new(omega.len());
        let dt = 0.05;
        let mut t = 0.0;
        for _ in 0..128 {
            let next = t + dt;
            st.advance(&omega, next, t, dt);
            t = next;
        }
        for (i, &w) in omega.iter().enumerate() {
            let (es, ec) = float::sin_cos(w * t);
            let (ci, si) = (st.c()[i], st.s()[i]);
            let mag = float::sqrt(f64::from(ci * ci + si * si));
            assert!((mag - 1.0).abs() <= 1e-5, "f32 unit drift {mag}");
            assert!((f64::from(ci) - ec).abs() <= 1e-3, "f32 cos drift");
            assert!((f64::from(si) - es).abs() <= 1e-3, "f32 sin drift");
        }
        let t_jump = t + 0.37;
        st.advance(&omega, t_jump, t, 0.37);
        for (i, &w) in omega.iter().enumerate() {
            let (es, ec) = float::sin_cos(w * t_jump);
            assert_eq!(st.c()[i], ec as f32);
            assert_eq!(st.s()[i], es as f32);
        }
        st.advance(&omega, 0.0, t_jump, -t_jump);
        assert_eq!(st.c(), &[1.0_f32; 4]);
        assert_eq!(st.s(), &[0.0_f32; 4]);
    }
}
