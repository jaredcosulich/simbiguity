//! Conservative upwind X/Y advection and Thorndike/Hibler pressure-ridging
//! kernels for [`IcePack`].

use simbiguity_math::simd::F64x2;

use crate::pack::IcePack;
use crate::pack_ridge::{ridge_cell_scalar, ridge_pair_simd};

impl IcePack {
    fn advect_x_fluxes_simd(&mut self, inv_dx: f64) {
        let w = self.state.width;
        let h = self.state.height;
        let has_land = self.has_land;
        let half = F64x2::splat(0.5);
        let zero = F64x2::splat(0.0);
        let inv_dx_v = F64x2::splat(inv_dx);
        let cfl_lo = F64x2::splat(-0.45);
        let cfl_hi = F64x2::splat(0.45);

        for y in 0..h {
            let row = y * w;
            let land_r = &self.state.land[row..row + w];
            let vu_r = &self.vel_u[row..row + w];
            let vol_r = &self.state.volume[row..row + w];
            let area_r = &self.state.concentration[row..row + w];
            let nv_r = &mut self.next_vol[row..row + w];
            let na_r = &mut self.next_area[row..row + w];

            let (mut prev_fv, mut prev_fa, mut prev_active) =
                if !has_land || (!land_r[0] && !land_r[1]) {
                    let uf = 0.5 * (vu_r[0] + vu_r[1]);
                    let cfl = (uf * inv_dx).clamp(-0.45, 0.45);
                    let (fv, fa) = if cfl >= 0.0 {
                        (cfl * vol_r[0], cfl * area_r[0])
                    } else {
                        (cfl * vol_r[1], cfl * area_r[1])
                    };
                    nv_r[0] = vol_r[0] - fv;
                    na_r[0] = area_r[0] - fa;
                    (fv, fa, true)
                } else {
                    nv_r[0] = vol_r[0];
                    na_r[0] = area_r[0];
                    (0.0, 0.0, false)
                };

            let mut x = 1;
            while x + 2 < w {
                if !has_land || (prev_active && !land_r[x] && !land_r[x + 1] && !land_r[x + 2]) {
                    let u_l = F64x2::from_array([vu_r[x], vu_r[x + 1]]);
                    let u_r = F64x2::from_array([vu_r[x + 1], vu_r[x + 2]]);
                    let cfl = (half * (u_l + u_r) * inv_dx_v).clamp(cfl_lo, cfl_hi);
                    let pos = cfl.ge(zero);
                    let v_l = F64x2::from_array([vol_r[x], vol_r[x + 1]]);
                    let v_r = F64x2::from_array([vol_r[x + 1], vol_r[x + 2]]);
                    let a_l = F64x2::from_array([area_r[x], area_r[x + 1]]);
                    let a_r = F64x2::from_array([area_r[x + 1], area_r[x + 2]]);
                    let fv = F64x2::select(pos, cfl * v_l, cfl * v_r);
                    let fa = F64x2::select(pos, cfl * a_l, cfl * a_r);
                    let [fv0, fv1] = fv.to_array();
                    let [fa0, fa1] = fa.to_array();

                    let [nv0, nv1] = ((v_l + F64x2::new(prev_fv, fv0)) - fv).to_array();
                    let [na0, na1] = ((a_l + F64x2::new(prev_fa, fa0)) - fa).to_array();
                    nv_r[x] = nv0;
                    nv_r[x + 1] = nv1;
                    na_r[x] = na0;
                    na_r[x + 1] = na1;
                    prev_fv = fv1;
                    prev_fa = fa1;
                } else {
                    for k in x..(x + 2) {
                        let mut v = vol_r[k];
                        let mut a = area_r[k];
                        if prev_active {
                            v += prev_fv;
                            a += prev_fa;
                        }
                        if !land_r[k] && !land_r[k + 1] {
                            let cfl = (0.5 * (vu_r[k] + vu_r[k + 1]) * inv_dx).clamp(-0.45, 0.45);
                            let (fv, fa) = if cfl >= 0.0 {
                                (cfl * vol_r[k], cfl * area_r[k])
                            } else {
                                (cfl * vol_r[k + 1], cfl * area_r[k + 1])
                            };
                            v -= fv;
                            a -= fa;
                            prev_fv = fv;
                            prev_fa = fa;
                            prev_active = true;
                        } else {
                            prev_active = false;
                        }
                        nv_r[k] = v;
                        na_r[k] = a;
                    }
                }
                x += 2;
            }

            while x + 1 < w {
                let mut v = vol_r[x];
                let mut a = area_r[x];
                if prev_active {
                    v += prev_fv;
                    a += prev_fa;
                }
                if !has_land || (!land_r[x] && !land_r[x + 1]) {
                    let cfl = (0.5 * (vu_r[x] + vu_r[x + 1]) * inv_dx).clamp(-0.45, 0.45);
                    let (fv, fa) = if cfl >= 0.0 {
                        (cfl * vol_r[x], cfl * area_r[x])
                    } else {
                        (cfl * vol_r[x + 1], cfl * area_r[x + 1])
                    };
                    v -= fv;
                    a -= fa;
                    prev_fv = fv;
                    prev_fa = fa;
                    prev_active = true;
                } else {
                    prev_active = false;
                }
                nv_r[x] = v;
                na_r[x] = a;
                x += 1;
            }

            let last = w - 1;
            nv_r[last] = if prev_active {
                vol_r[last] + prev_fv
            } else {
                vol_r[last]
            };
            na_r[last] = if prev_active {
                area_r[last] + prev_fa
            } else {
                area_r[last]
            };
        }
    }

    /// Fused Y-direction upwind advection + ridging pass for open-ocean grids
    /// (`!self.has_land`), streaming each row straight from registers into final
    /// state while matching scalar float order bit-for-bit.
    #[cfg(not(target_arch = "wasm32"))]
    fn advect_y_and_ridge_no_land(&mut self, inv_dx: f64, ridge_vol_scale: f64) {
        let w = self.state.width;
        let h = self.state.height;
        let simd_w = w & !1;
        let half = F64x2::splat(0.5);
        let zero = F64x2::splat(0.0);
        let inv_dx_v = F64x2::splat(inv_dx);
        let cfl_lo = F64x2::splat(-0.45);
        let cfl_hi = F64x2::splat(0.45);
        let ridge_m1 = ridge_vol_scale - 1.0;
        let ridge_m1_v = F64x2::splat(ridge_m1);

        for y in 0..(h - 1) {
            let row = y * w;
            let next_row = row + w;
            let vv_b = &self.vel_v[row..row + w];
            let vv_t = &self.vel_v[next_row..next_row + w];
            let (nv_head, nv_tail) = self.next_vol.split_at_mut(next_row);
            let nv_b = &nv_head[row..row + w];
            let nv_t = &mut nv_tail[..w];
            let (na_head, na_tail) = self.next_area.split_at_mut(next_row);
            let na_b = &na_head[row..row + w];
            let na_t = &mut na_tail[..w];

            let (vol_head, vol_tail) = self.state.volume.split_at_mut(next_row);
            let vol_b = &mut vol_head[row..row + w];
            let vol_t = &vol_tail[..w];
            let (conc_head, conc_tail) = self.state.concentration.split_at_mut(next_row);
            let conc_b = &mut conc_head[row..row + w];
            let conc_t = &conc_tail[..w];
            let thick_b = &mut self.state.thickness[row..row + w];
            let ridge_b = &mut self.state.ridge_thickness[row..row + w];

            let mut x = 0;
            while x < simd_w {
                let vf = half
                    * (F64x2::from_array([vv_b[x], vv_b[x + 1]])
                        + F64x2::from_array([vv_t[x], vv_t[x + 1]]));
                let cfl = (vf * inv_dx_v).clamp(cfl_lo, cfl_hi);
                let pos = cfl.ge(zero);
                let fv = F64x2::select(
                    pos,
                    cfl * F64x2::from_array([vol_b[x], vol_b[x + 1]]),
                    cfl * F64x2::from_array([vol_t[x], vol_t[x + 1]]),
                );
                let fa = F64x2::select(
                    pos,
                    cfl * F64x2::from_array([conc_b[x], conc_b[x + 1]]),
                    cfl * F64x2::from_array([conc_t[x], conc_t[x + 1]]),
                );
                let v_final = F64x2::from_array([nv_b[x], nv_b[x + 1]]) - fv;
                let a_final = F64x2::from_array([na_b[x], na_b[x + 1]]) - fa;
                let [nvt0, nvt1] = (F64x2::from_array([nv_t[x], nv_t[x + 1]]) + fv).to_array();
                let [nat0, nat1] = (F64x2::from_array([na_t[x], na_t[x + 1]]) + fa).to_array();
                nv_t[x] = nvt0;
                nv_t[x + 1] = nvt1;
                na_t[x] = nat0;
                na_t[x + 1] = nat1;

                ridge_pair_simd(
                    v_final, a_final, x, ridge_m1_v, vol_b, conc_b, thick_b, ridge_b,
                );
                x += 2;
            }
            if simd_w < w {
                let k = simd_w;
                let cfl = (0.5 * (vv_b[k] + vv_t[k]) * inv_dx).clamp(-0.45, 0.45);
                let (fv, fa) = if cfl >= 0.0 {
                    (cfl * vol_b[k], cfl * conc_b[k])
                } else {
                    (cfl * vol_t[k], cfl * conc_t[k])
                };
                nv_t[k] += fv;
                na_t[k] += fa;
                ridge_cell_scalar(
                    nv_b[k] - fv,
                    na_b[k] - fa,
                    ridge_m1,
                    &mut vol_b[k],
                    &mut conc_b[k],
                    &mut thick_b[k],
                    &mut ridge_b[k],
                );
            }
        }

        // Ridge final row `h - 1`.
        let last_row = (h - 1) * w;
        let nv_l = &self.next_vol[last_row..last_row + w];
        let na_l = &self.next_area[last_row..last_row + w];
        let vol_l = &mut self.state.volume[last_row..last_row + w];
        let conc_l = &mut self.state.concentration[last_row..last_row + w];
        let thick_l = &mut self.state.thickness[last_row..last_row + w];
        let ridge_l = &mut self.state.ridge_thickness[last_row..last_row + w];
        let mut x = 0;
        while x < simd_w {
            ridge_pair_simd(
                F64x2::from_array([nv_l[x], nv_l[x + 1]]),
                F64x2::from_array([na_l[x], na_l[x + 1]]),
                x,
                ridge_m1_v,
                vol_l,
                conc_l,
                thick_l,
                ridge_l,
            );
            x += 2;
        }
        if simd_w < w {
            ridge_cell_scalar(
                nv_l[simd_w],
                na_l[simd_w],
                ridge_m1,
                &mut vol_l[simd_w],
                &mut conc_l[simd_w],
                &mut thick_l[simd_w],
                &mut ridge_l[simd_w],
            );
        }
    }

    fn advect_y_and_ridge_with_land(&mut self, inv_dx: f64, ridge_vol_scale: f64) {
        let w = self.state.width;
        let h = self.state.height;
        let simd_w = w & !1;
        let half = F64x2::splat(0.5);
        let zero = F64x2::splat(0.0);
        let inv_dx_v = F64x2::splat(inv_dx);
        let cfl_lo = F64x2::splat(-0.45);
        let cfl_hi = F64x2::splat(0.45);

        for y in 0..(h - 1) {
            let row = y * w;
            let next_row = row + w;
            let land_b = &self.state.land[row..row + w];
            let land_t = &self.state.land[next_row..next_row + w];
            let vv_b = &self.vel_v[row..row + w];
            let vv_t = &self.vel_v[next_row..next_row + w];
            let vol_b = &self.state.volume[row..row + w];
            let vol_t = &self.state.volume[next_row..next_row + w];
            let area_b = &self.state.concentration[row..row + w];
            let area_t = &self.state.concentration[next_row..next_row + w];
            let (nv_head, nv_tail) = self.next_vol.split_at_mut(next_row);
            let nv_b = &mut nv_head[row..row + w];
            let nv_t = &mut nv_tail[..w];
            let (na_head, na_tail) = self.next_area.split_at_mut(next_row);
            let na_b = &mut na_head[row..row + w];
            let na_t = &mut na_tail[..w];

            let mut x = 0;
            while x < simd_w {
                if !land_b[x] && !land_b[x + 1] && !land_t[x] && !land_t[x + 1] {
                    let vf = half
                        * (F64x2::from_array([vv_b[x], vv_b[x + 1]])
                            + F64x2::from_array([vv_t[x], vv_t[x + 1]]));
                    let cfl = (vf * inv_dx_v).clamp(cfl_lo, cfl_hi);
                    let pos = cfl.ge(zero);
                    let fv = F64x2::select(
                        pos,
                        cfl * F64x2::from_array([vol_b[x], vol_b[x + 1]]),
                        cfl * F64x2::from_array([vol_t[x], vol_t[x + 1]]),
                    );
                    let fa = F64x2::select(
                        pos,
                        cfl * F64x2::from_array([area_b[x], area_b[x + 1]]),
                        cfl * F64x2::from_array([area_t[x], area_t[x + 1]]),
                    );
                    let [nvb0, nvb1] = (F64x2::from_array([nv_b[x], nv_b[x + 1]]) - fv).to_array();
                    let [nvt0, nvt1] = (F64x2::from_array([nv_t[x], nv_t[x + 1]]) + fv).to_array();
                    let [nab0, nab1] = (F64x2::from_array([na_b[x], na_b[x + 1]]) - fa).to_array();
                    let [nat0, nat1] = (F64x2::from_array([na_t[x], na_t[x + 1]]) + fa).to_array();
                    nv_b[x] = nvb0;
                    nv_b[x + 1] = nvb1;
                    nv_t[x] = nvt0;
                    nv_t[x + 1] = nvt1;
                    na_b[x] = nab0;
                    na_b[x + 1] = nab1;
                    na_t[x] = nat0;
                    na_t[x + 1] = nat1;
                } else {
                    for k in x..(x + 2) {
                        if !land_b[k] && !land_t[k] {
                            let cfl = (0.5 * (vv_b[k] + vv_t[k]) * inv_dx).clamp(-0.45, 0.45);
                            let (fv, fa) = if cfl >= 0.0 {
                                (cfl * vol_b[k], cfl * area_b[k])
                            } else {
                                (cfl * vol_t[k], cfl * area_t[k])
                            };
                            nv_b[k] -= fv;
                            nv_t[k] += fv;
                            na_b[k] -= fa;
                            na_t[k] += fa;
                        }
                    }
                }
                x += 2;
            }
            if simd_w < w && !land_b[simd_w] && !land_t[simd_w] {
                let k = simd_w;
                let cfl = (0.5 * (vv_b[k] + vv_t[k]) * inv_dx).clamp(-0.45, 0.45);
                let (fv, fa) = if cfl >= 0.0 {
                    (cfl * vol_b[k], cfl * area_b[k])
                } else {
                    (cfl * vol_t[k], cfl * area_t[k])
                };
                nv_b[k] -= fv;
                nv_t[k] += fv;
                na_b[k] -= fa;
                na_t[k] += fa;
            }
        }

        let n = self.state.volume.len();
        let simd_n = n & !1;
        let ridge_m1 = ridge_vol_scale - 1.0;
        let ridge_m1_v = F64x2::splat(ridge_m1);
        let land = &self.state.land;
        let next_vol = &self.next_vol;
        let next_area = &self.next_area;
        let vol = &mut self.state.volume;
        let conc = &mut self.state.concentration;
        let thick = &mut self.state.thickness;
        let ridge = &mut self.state.ridge_thickness;

        let mut i = 0;
        while i < simd_n {
            if !land[i] && !land[i + 1] {
                ridge_pair_simd(
                    F64x2::from_array([next_vol[i], next_vol[i + 1]]),
                    F64x2::from_array([next_area[i], next_area[i + 1]]),
                    i,
                    ridge_m1_v,
                    vol,
                    conc,
                    thick,
                    ridge,
                );
            } else {
                for k in i..(i + 2) {
                    if !land[k] {
                        ridge_cell_scalar(
                            next_vol[k],
                            next_area[k],
                            ridge_m1,
                            &mut vol[k],
                            &mut conc[k],
                            &mut thick[k],
                            &mut ridge[k],
                        );
                    }
                }
            }
            i += 2;
        }
        if simd_n < n && !land[simd_n] {
            ridge_cell_scalar(
                next_vol[simd_n],
                next_area[simd_n],
                ridge_m1,
                &mut vol[simd_n],
                &mut conc[simd_n],
                &mut thick[simd_n],
                &mut ridge[simd_n],
            );
        }
    }

    pub(crate) fn advect_and_ridge_substep(&mut self, inv_dx: f64, ridge_vol_scale: f64) {
        self.advect_x_fluxes_simd(inv_dx);
        #[cfg(not(target_arch = "wasm32"))]
        if !self.has_land {
            self.advect_y_and_ridge_no_land(inv_dx, ridge_vol_scale);
            return;
        }
        self.advect_y_and_ridge_with_land(inv_dx, ridge_vol_scale);
    }
}
