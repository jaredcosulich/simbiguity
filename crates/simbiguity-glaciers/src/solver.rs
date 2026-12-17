//! Conservative staggered-grid Shallow-Ice Approximation (SIA) face-flux
//! assembly and CFL substep orchestration for [`crate::Glacier`].

use simbiguity_math::stencil::zip2_slice;
use simbiguity_math::F64x2;

use crate::glacier::Glacier;
use crate::params::Boundary;
use crate::sia::{deformational_diffusivity, deformational_diffusivity_x2, H_DRY};
use crate::sliding::{sliding_diffusivity, sliding_diffusivity_x2};

/// Safety factor on the explicit 2D diffusion stability limit (`Δt ≤ cfl·Δx²/D`).
const DIFFUSION_CFL: f64 = 0.18;

impl Glacier {
    #[inline]
    pub(crate) fn is_open_boundary_cell(&self, ix: usize, iz: usize) -> bool {
        let w = self.state.width;
        let h = self.state.height;
        match self.boundary {
            Boundary::Closed => false,
            Boundary::Open => ix == 0 || ix + 1 == w || iz == 0 || iz + 1 == h,
            Boundary::OpenEnds => ix == 0 || ix + 1 == w,
        }
    }

    pub(crate) fn run_substep_impl<const USE_SIMD: bool>(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let n = self.state.width * self.state.height;
        if USE_SIMD {
            zip2_slice(
                &self.state.bed[..n],
                &self.state.thickness[..n],
                &mut self.surface[..n],
                |b, h| b + h,
                |b, h| b + h,
            );
        } else {
            for i in 0..n {
                self.surface[i] = self.state.bed[i] + self.state.thickness[i];
            }
        }

        let max_diffusivity = if USE_SIMD {
            self.compute_face_fluxes()
        } else {
            self.compute_face_fluxes_scalar()
        };
        let sub_dt = if max_diffusivity > 0.0 {
            (DIFFUSION_CFL * dx * dx / max_diffusivity).min(max_dt)
        } else {
            max_dt
        };

        if USE_SIMD {
            self.apply_flux_limiter_and_update(sub_dt);
            self.apply_mass_balance_and_calving(sub_dt);
        } else {
            self.apply_flux_limiter_and_update_scalar(sub_dt);
            self.apply_mass_balance_and_calving_scalar(sub_dt);
        }
        sub_dt
    }

    fn compute_x_face_fluxes(&mut self, inv_dx: f64, a: f64) -> F64x2 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let sliding = self.params.sliding;
        let has_sliding = sliding.sliding_coeff > 0.0;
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

            let mut ix = 0;
            while ix + 2 <= x_stride {
                let h0 = F64x2::from_array([th_r[ix], th_r[ix + 1]]);
                let h1 = F64x2::from_array([th_r[ix + 1], th_r[ix + 2]]);
                let wet = h0.gt(h_dry_v) | h1.gt(h_dry_v);
                if !wet.any() {
                    fx[ix] = 0.0;
                    fx[ix + 1] = 0.0;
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
                let mut d = deformational_diffusivity_x2(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity_x2(hf, g2, &sliding);
                }
                d = F64x2::select(wet, d, zero);
                max_diff_v = max_diff_v.max(d);
                let [f0, f1] = F64x2::select(wet, -d * sx, zero).to_array();
                fx[ix] = f0;
                fx[ix + 1] = f1;
                ix += 2;
            }
            if ix < x_stride {
                let h0 = th_r[ix];
                let h1 = th_r[ix + 1];
                if h0 <= H_DRY && h1 <= H_DRY {
                    fx[ix] = 0.0;
                } else {
                    let hf = 0.5 * (h0 + h1);
                    let sx = (sc[ix + 1] - sc[ix]) * inv_dx;
                    let sz = ((sn[ix] - sp[ix]) + (sn[ix + 1] - sp[ix + 1])) * z_scale;
                    let g2 = sx * sx + sz * sz;
                    let mut d = deformational_diffusivity(hf, g2, a);
                    if has_sliding {
                        d += sliding_diffusivity(hf, g2, &sliding);
                    }
                    max_diff_v = max_diff_v.max(F64x2::splat(d));
                    fx[ix] = -d * sx;
                }
            }
        }
        max_diff_v
    }

    fn compute_z_face_fluxes(&mut self, inv_dx: f64, a: f64, mut max_diff_v: F64x2) -> F64x2 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let sliding = self.params.sliding;
        let has_sliding = sliding.sliding_coeff > 0.0;
        let zero = F64x2::splat(0.0);
        let half = F64x2::splat(0.5);
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
        let q_inv_dx_v = F64x2::splat(0.25 * inv_dx);

        let thick = &self.state.thickness;
        let surf = &self.surface;
        let inner = w - 2;
        let simd_len = inner & !1;

        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;

            let th0 = &thick[row0..row0 + w];
            let th1 = &thick[row1..row1 + w];
            let s0 = &surf[row0..row0 + w];
            let s1 = &surf[row1..row1 + w];
            let fz = &mut self.flux_z[row0..row0 + w];

            {
                let h0 = th0[0];
                let h1 = th1[0];
                if h0 <= H_DRY && h1 <= H_DRY {
                    fz[0] = 0.0;
                } else {
                    let hf = 0.5 * (h0 + h1);
                    let sz = (s1[0] - s0[0]) * inv_dx;
                    let sx = ((s0[1] - s0[0]) + (s1[1] - s1[0])) * (0.5 * inv_dx);
                    let g2 = sx * sx + sz * sz;
                    let mut d = deformational_diffusivity(hf, g2, a);
                    if has_sliding {
                        d += sliding_diffusivity(hf, g2, &sliding);
                    }
                    max_diff_v = max_diff_v.max(F64x2::splat(d));
                    fz[0] = -d * sz;
                }
            }

            let mut off = 0;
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
                let mut d = deformational_diffusivity_x2(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity_x2(hf, g2, &sliding);
                }
                d = F64x2::select(wet, d, zero);
                max_diff_v = max_diff_v.max(d);
                let [f0, f1] = F64x2::select(wet, -d * sz, zero).to_array();
                fz[ix] = f0;
                fz[ix + 1] = f1;
                off += 2;
            }

            for ix in (1 + simd_len)..w {
                let h0 = th0[ix];
                let h1 = th1[ix];
                if h0 <= H_DRY && h1 <= H_DRY {
                    fz[ix] = 0.0;
                    continue;
                }
                let hf = 0.5 * (h0 + h1);
                let sz = (s1[ix] - s0[ix]) * inv_dx;
                let ix_prev = ix - 1;
                let ix_next = (ix + 1).min(w - 1);
                let x_scale = if ix + 1 < w {
                    0.25 * inv_dx
                } else {
                    0.5 * inv_dx
                };
                let sx = ((s0[ix_next] - s0[ix_prev]) + (s1[ix_next] - s1[ix_prev])) * x_scale;
                let g2 = sx * sx + sz * sz;
                let mut d = deformational_diffusivity(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity(hf, g2, &sliding);
                }
                max_diff_v = max_diff_v.max(F64x2::splat(d));
                fz[ix] = -d * sz;
            }
        }
        max_diff_v
    }

    /// Evaluates Mahaffy staggered-grid diffusivities and interior face fluxes
    /// using row slices and [`F64x2`], returning the peak diffusivity (`m²/s`).
    fn compute_face_fluxes(&mut self) -> f64 {
        let inv_dx = 1.0 / self.state.cell_size;
        let a = self.params.effective_rate_factor_a();
        let max_x = self.compute_x_face_fluxes(inv_dx, a);
        let [m0, m1] = self.compute_z_face_fluxes(inv_dx, a, max_x).to_array();
        if m0 > m1 {
            m0
        } else {
            m1
        }
    }

    fn compute_face_fluxes_scalar(&mut self) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let inv_dx = 1.0 / self.state.cell_size;
        let a = self.params.effective_rate_factor_a();
        let sliding = self.params.sliding;
        let has_sliding = sliding.sliding_coeff > 0.0;
        let mut max_diffusivity = 0.0_f64;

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

            for ix in 0..x_stride {
                let i0 = row + ix;
                let i1 = i0 + 1;
                let h0 = self.state.thickness[i0];
                let h1 = self.state.thickness[i1];
                if h0 <= H_DRY && h1 <= H_DRY {
                    self.flux_x[f_row + ix] = 0.0;
                    continue;
                }
                let hf = 0.5 * (h0 + h1);
                let sx = (self.surface[i1] - self.surface[i0]) * inv_dx;
                let sz = ((self.surface[row_next + ix] - self.surface[row_prev + ix])
                    + (self.surface[row_next + ix + 1] - self.surface[row_prev + ix + 1]))
                    * z_scale;
                let g2 = sx * sx + sz * sz;
                let mut d = deformational_diffusivity(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity(hf, g2, &sliding);
                }
                if d > max_diffusivity {
                    max_diffusivity = d;
                }
                self.flux_x[f_row + ix] = -d * sx;
            }
        }

        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;
            for ix in 0..w {
                let i0 = row0 + ix;
                let i1 = row1 + ix;
                let h0 = self.state.thickness[i0];
                let h1 = self.state.thickness[i1];
                if h0 <= H_DRY && h1 <= H_DRY {
                    self.flux_z[row0 + ix] = 0.0;
                    continue;
                }
                let hf = 0.5 * (h0 + h1);
                let sz = (self.surface[i1] - self.surface[i0]) * inv_dx;
                let ix_prev = ix.saturating_sub(1);
                let ix_next = (ix + 1).min(w - 1);
                let x_scale = if ix > 0 && ix + 1 < w {
                    0.25 * inv_dx
                } else {
                    0.5 * inv_dx
                };
                let sx = ((self.surface[row0 + ix_next] - self.surface[row0 + ix_prev])
                    + (self.surface[row1 + ix_next] - self.surface[row1 + ix_prev]))
                    * x_scale;
                let g2 = sx * sx + sz * sz;
                let mut d = deformational_diffusivity(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity(hf, g2, &sliding);
                }
                if d > max_diffusivity {
                    max_diffusivity = d;
                }
                self.flux_z[row0 + ix] = -d * sz;
            }
        }

        max_diffusivity
    }
}
