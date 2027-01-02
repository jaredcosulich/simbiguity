//! Optimized portable 128-bit `F64x2` staggered-grid face-flux and fused
//! outflow assembly for [`crate::Glacier`].

use simbiguity_math::F64x2;

use crate::glacier::Glacier;
use crate::sia::{deformational_diffusivity, GLEN_N, GRAVITY, H_DRY, ICE_DENSITY};
use crate::sliding::{sliding_diffusivity, SlidingParams};

/// Fused two-lane SIMD deformational + sliding diffusivity, bit-identical per
/// lane to `deformational_diffusivity(hf, g2, a) + sliding_diffusivity(hf, g2, sliding)`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn face_diffusivity_x2(
    hf: F64x2,
    g2: F64x2,
    has_def: bool,
    def_coeff: F64x2,
    has_sliding: bool,
    fast_slide_m2: bool,
    slide_coeff: F64x2,
    sliding: &SlidingParams,
) -> F64x2 {
    let zero = F64x2::splat(0.0);
    let active = hf.gt(F64x2::splat(H_DRY)) & g2.gt(zero);
    if !active.any() {
        return zero;
    }
    let one = F64x2::splat(1.0);
    let h2 = hf * hf;
    let safe_g2 = F64x2::select(active, g2, zero);
    let one_plus_g2 = one + safe_g2;

    let mut d = if has_def {
        let h5 = (h2 * h2) * hf;
        let denom = one_plus_g2 * one_plus_g2.sqrt();
        F64x2::select(active, def_coeff * h5 * (safe_g2 / denom), zero)
    } else {
        zero
    };

    if has_sliding {
        if fast_slide_m2 {
            let h3 = h2 * hf;
            let grad = safe_g2.sqrt();
            let ds = slide_coeff * h3 * (grad / one_plus_g2);
            d += F64x2::select(active, ds, zero);
        } else {
            let [h0, h1] = hf.to_array();
            let [g0, g1] = g2.to_array();
            d += F64x2::new(
                sliding_diffusivity(h0, g0, sliding),
                sliding_diffusivity(h1, g1, sliding),
            );
        }
    }
    d
}

/// Evaluates a single scalar face diffusivity and flux, updating `max_diff_v`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn eval_face_flux_scalar(
    h0: f64,
    h1: f64,
    s_main: f64,
    s_cross: f64,
    a: f64,
    has_sliding: bool,
    sliding: &SlidingParams,
    max_diff_v: &mut F64x2,
) -> f64 {
    if h0 <= H_DRY && h1 <= H_DRY {
        return 0.0;
    }
    let hf = 0.5 * (h0 + h1);
    let g2 = s_main * s_main + s_cross * s_cross;
    let mut d = deformational_diffusivity(hf, g2, a);
    if has_sliding {
        d += sliding_diffusivity(hf, g2, sliding);
    }
    *max_diff_v = max_diff_v.max(F64x2::splat(d));
    -d * s_main
}

impl Glacier {
    pub(crate) fn compute_face_fluxes_and_outflow_fast(&mut self) -> f64 {
        let inv_dx = 1.0 / self.state.cell_size;
        let a = self.params.effective_rate_factor_a();
        let has_def = a > 0.0;
        let rg = ICE_DENSITY * GRAVITY;
        let rg3 = rg * rg * rg;
        let def_coeff = F64x2::splat((2.0 * a / (GLEN_N + 2.0)) * rg3);
        let sliding = self.params.sliding;
        let has_sliding = sliding.sliding_coeff > 0.0;
        let fast_slide_m2 = has_sliding && (sliding.weertman_m - 2.0).abs() < 1e-12;
        let slide_coeff = F64x2::splat(sliding.sliding_coeff * (rg * rg));

        let max_x = self.compute_x_face_fluxes_fast(
            inv_dx,
            a,
            has_def,
            def_coeff,
            has_sliding,
            fast_slide_m2,
            slide_coeff,
        );
        let [m0, m1] = self
            .compute_z_face_fluxes_fast(
                inv_dx,
                a,
                has_def,
                def_coeff,
                has_sliding,
                fast_slide_m2,
                slide_coeff,
                max_x,
            )
            .to_array();
        if m0 > m1 {
            m0
        } else {
            m1
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_x_face_fluxes_fast(
        &mut self,
        inv_dx: f64,
        a: f64,
        has_def: bool,
        def_coeff: F64x2,
        has_sliding: bool,
        fast_slide_m2: bool,
        slide_coeff: F64x2,
    ) -> F64x2 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let sliding = self.params.sliding;
        let zero = F64x2::splat(0.0);
        let half = F64x2::splat(0.5);
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
        let mut max_diff_v = zero;

        let thick = &self.state.thickness;
        let surf = &self.surface;
        let x_stride = w - 1;

        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            let row_prev = iz.saturating_sub(1) * w;
            let row_next = (iz + 1).min(h_rows - 1) * w;
            let z_scale = if iz > 0 && iz + 1 < h_rows {
                0.25 * inv_dx
            } else {
                0.5 * inv_dx
            };
            let z_scale_v = F64x2::splat(z_scale);

            let th_r = &thick[row..row + w];
            let sc = &surf[row..row + w];
            let sp = &surf[row_prev..row_prev + w];
            let sn = &surf[row_next..row_next + w];
            let fx = &mut self.flux_x[f_row..f_row + x_stride];
            let out_r = &mut self.outflow[row..row + w];

            // Carry outgoing flux from the prior lane so `out_r` is written cleanly
            // without a separate `outflow.fill(0.0)` pass.
            let mut carry = 0.0_f64;
            let mut ix = 0usize;
            while ix + 2 <= x_stride {
                let h0 = F64x2::from_array([th_r[ix], th_r[ix + 1]]);
                let h1 = F64x2::from_array([th_r[ix + 1], th_r[ix + 2]]);
                let wet = h0.gt(h_dry_v) | h1.gt(h_dry_v);
                if !wet.any() {
                    fx[ix] = 0.0;
                    fx[ix + 1] = 0.0;
                    out_r[ix] = carry;
                    out_r[ix + 1] = 0.0;
                    carry = 0.0;
                    ix += 2;
                    continue;
                }
                let hf = half * (h0 + h1);
                let sx = (F64x2::from_array([sc[ix + 1], sc[ix + 2]])
                    - F64x2::from_array([sc[ix], sc[ix + 1]]))
                    * inv_dx_v;
                let sz = ((F64x2::from_array([sn[ix], sn[ix + 1]])
                    - F64x2::from_array([sp[ix], sp[ix + 1]]))
                    + (F64x2::from_array([sn[ix + 1], sn[ix + 2]])
                        - F64x2::from_array([sp[ix + 1], sp[ix + 2]])))
                    * z_scale_v;
                let g2 = sx * sx + sz * sz;
                let d = F64x2::select(
                    wet,
                    face_diffusivity_x2(
                        hf,
                        g2,
                        has_def,
                        def_coeff,
                        has_sliding,
                        fast_slide_m2,
                        slide_coeff,
                        &sliding,
                    ),
                    zero,
                );
                max_diff_v = max_diff_v.max(d);
                let fv = F64x2::select(wet, -d * sx, zero);
                let [f0, f1] = fv.to_array();
                fx[ix] = f0;
                fx[ix + 1] = f1;
                let [p0, p1] = F64x2::select(fv.gt(zero), fv, zero).to_array();
                let [n0, n1] = F64x2::select(fv.lt(zero), fv, zero).to_array();
                out_r[ix] = carry + p0;
                out_r[ix + 1] = p1 - n0;
                carry = -n1;
                ix += 2;
            }
            if ix < x_stride {
                let sx = (sc[ix + 1] - sc[ix]) * inv_dx;
                let sz = ((sn[ix] - sp[ix]) + (sn[ix + 1] - sp[ix + 1])) * z_scale;
                let f = eval_face_flux_scalar(
                    th_r[ix],
                    th_r[ix + 1],
                    sx,
                    sz,
                    a,
                    has_sliding,
                    &sliding,
                    &mut max_diff_v,
                );
                fx[ix] = f;
                if f > 0.0 {
                    out_r[ix] = carry + f;
                    carry = 0.0;
                } else if f < 0.0 {
                    out_r[ix] = carry;
                    carry = -f;
                } else {
                    out_r[ix] = carry;
                    carry = 0.0;
                }
            }
            out_r[x_stride] = carry;
        }
        max_diff_v
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_z_face_fluxes_fast(
        &mut self,
        inv_dx: f64,
        a: f64,
        has_def: bool,
        def_coeff: F64x2,
        has_sliding: bool,
        fast_slide_m2: bool,
        slide_coeff: F64x2,
        mut max_diff_v: F64x2,
    ) -> F64x2 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let sliding = self.params.sliding;
        let zero = F64x2::splat(0.0);
        let half = F64x2::splat(0.5);
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
        let q_inv_dx_v = F64x2::splat(0.25 * inv_dx);

        let thick = &self.state.thickness;
        let surf = &self.surface;
        let simd_len = (w - 2) & !1;

        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;

            let th0 = &thick[row0..row0 + w];
            let th1 = &thick[row1..row1 + w];
            let s0 = &surf[row0..row0 + w];
            let s1 = &surf[row1..row1 + w];
            let fz = &mut self.flux_z[row0..row0 + w];
            let (out0, out1) = self.outflow[row0..row0 + 2 * w].split_at_mut(w);

            let f_left = eval_face_flux_scalar(
                th0[0],
                th1[0],
                (s1[0] - s0[0]) * inv_dx,
                ((s0[1] - s0[0]) + (s1[1] - s1[0])) * (0.5 * inv_dx),
                a,
                has_sliding,
                &sliding,
                &mut max_diff_v,
            );
            fz[0] = f_left;
            if f_left > 0.0 {
                out0[0] += f_left;
            } else if f_left < 0.0 {
                out1[0] -= f_left;
            }

            let mut off = 0usize;
            while off + 2 <= simd_len {
                let ix = 1 + off;
                let h0 = F64x2::from_array([th0[ix], th0[ix + 1]]);
                let h1 = F64x2::from_array([th1[ix], th1[ix + 1]]);
                let wet = h0.gt(h_dry_v) | h1.gt(h_dry_v);
                if !wet.any() {
                    fz[ix] = 0.0;
                    fz[ix + 1] = 0.0;
                    off += 2;
                    continue;
                }
                let hf = half * (h0 + h1);
                let sz = (F64x2::from_array([s1[ix], s1[ix + 1]])
                    - F64x2::from_array([s0[ix], s0[ix + 1]]))
                    * inv_dx_v;
                let sx = ((F64x2::from_array([s0[ix + 1], s0[ix + 2]])
                    - F64x2::from_array([s0[ix - 1], s0[ix]]))
                    + (F64x2::from_array([s1[ix + 1], s1[ix + 2]])
                        - F64x2::from_array([s1[ix - 1], s1[ix]])))
                    * q_inv_dx_v;
                let g2 = sx * sx + sz * sz;
                let d = F64x2::select(
                    wet,
                    face_diffusivity_x2(
                        hf,
                        g2,
                        has_def,
                        def_coeff,
                        has_sliding,
                        fast_slide_m2,
                        slide_coeff,
                        &sliding,
                    ),
                    zero,
                );
                max_diff_v = max_diff_v.max(d);
                let fz_v = F64x2::select(wet, -d * sz, zero);
                let [f0, f1] = fz_v.to_array();
                fz[ix] = f0;
                fz[ix + 1] = f1;
                let pos = F64x2::select(fz_v.gt(zero), fz_v, zero);
                let neg = F64x2::select(fz_v.lt(zero), fz_v, zero);
                let [a0, a1] = (F64x2::from_array([out0[ix], out0[ix + 1]]) + pos).to_array();
                let [b0, b1] = (F64x2::from_array([out1[ix], out1[ix + 1]]) - neg).to_array();
                out0[ix] = a0;
                out0[ix + 1] = a1;
                out1[ix] = b0;
                out1[ix + 1] = b1;
                off += 2;
            }

            for ix in (1 + simd_len)..w {
                let ix_next = (ix + 1).min(w - 1);
                let x_scale = if ix + 1 < w {
                    0.25 * inv_dx
                } else {
                    0.5 * inv_dx
                };
                let f = eval_face_flux_scalar(
                    th0[ix],
                    th1[ix],
                    (s1[ix] - s0[ix]) * inv_dx,
                    ((s0[ix_next] - s0[ix - 1]) + (s1[ix_next] - s1[ix - 1])) * x_scale,
                    a,
                    has_sliding,
                    &sliding,
                    &mut max_diff_v,
                );
                fz[ix] = f;
                if f > 0.0 {
                    out0[ix] += f;
                } else if f < 0.0 {
                    out1[ix] -= f;
                }
            }
        }
        max_diff_v
    }
}
