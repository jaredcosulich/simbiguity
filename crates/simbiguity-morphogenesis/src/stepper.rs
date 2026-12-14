//! Explicit finite-difference stepping kernels for flat periodic planes and
//! conservative surfaces of revolution (cylinders and tapering tails).

use simbiguity_math::float;

use crate::domain::DomainKind;
use crate::pattern::Pattern;

impl Pattern {
    pub(crate) fn rebuild_metric_cache(&mut self) {
        let w = self.domain.width;
        let dx = self.domain.dx(self.scale);
        let inv_dx2 = 1.0 / (dx * dx);
        for x in 0..w {
            let dy = self.domain.dy_at_col(x, self.scale);
            self.inv_dy2_col[x] = 1.0 / (dy * dy);
            let r_c = self.domain.radius_at_col(x, self.scale);
            let r_l = if x == 0 {
                0.0
            } else {
                0.5 * (self.domain.radius_at_col(x - 1, self.scale) + r_c) / r_c
            };
            let r_r = if x + 1 == w {
                0.0
            } else {
                0.5 * (self.domain.radius_at_col(x + 1, self.scale) + r_c) / r_c
            };
            self.r_left[x] = r_l * inv_dx2;
            self.r_right[x] = r_r * inv_dx2;
        }
    }

    pub(crate) fn step_single(&mut self, dt: f64) {
        let growth = self.domain.growth_rate;
        let dilution = if growth > 0.0 { 2.0 * growth } else { 0.0 };

        match self.domain.kind {
            DomainKind::Plane { .. } => self.step_plane(dt, dilution),
            DomainKind::Cylinder { .. } | DomainKind::TaperedCylinder { .. } => {
                self.step_surface_of_revolution(dt, dilution)
            }
        }

        core::mem::swap(&mut self.u, &mut self.u_next);
        core::mem::swap(&mut self.v, &mut self.v_next);

        if growth > 0.0 {
            self.scale *= float::exp(growth * dt);
            if !matches!(self.domain.kind, DomainKind::Plane { .. }) {
                self.rebuild_metric_cache();
            }
        }
    }

    /// Branchless fast-path for doubly periodic planes: separates interior
    /// rows/columns from the 4 perimeter edges so LLVM auto-vectorizes the
    /// bulk stencil.
    fn step_plane(&mut self, dt: f64, dilution: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let dx = self.domain.dx(self.scale);
        let dy = self.domain.dy_at_col(0, self.scale);
        let inv_dx2 = 1.0 / (dx * dx);
        let inv_dy2 = 1.0 / (dy * dy);
        let (d_u, d_v) = self.model.diffusions();
        let du_x = d_u * inv_dx2;
        let du_y = d_u * inv_dy2;
        let dv_x = d_v * inv_dx2;
        let dv_y = d_v * inv_dy2;

        let u = &self.u;
        let v = &self.v;
        let u_next = &mut self.u_next;
        let v_next = &mut self.v_next;
        let model = self.model;

        // Fast interior rows and columns (no boundary wrap branches).
        if w > 2 && h > 2 {
            for y in 1..(h - 1) {
                let row = y * w;
                let row_up = (y - 1) * w;
                let row_dn = (y + 1) * w;
                for x in 1..(w - 1) {
                    let i = row + x;
                    let uc = u[i];
                    let vc = v[i];
                    let lap_ux = (u[i - 1] - uc) + (u[i + 1] - uc);
                    let lap_uy = (u[row_up + x] - uc) + (u[row_dn + x] - uc);
                    let lap_vx = (v[i - 1] - vc) + (v[i + 1] - vc);
                    let lap_vy = (v[row_up + x] - vc) + (v[row_dn + x] - vc);
                    let (ru, rv) = model.react(uc, vc);
                    u_next[i] = uc + dt * (du_x * lap_ux + du_y * lap_uy + ru - dilution * uc);
                    v_next[i] = vc + dt * (dv_x * lap_vx + dv_y * lap_vy + rv - dilution * vc);
                }
            }
        }

        // Top and bottom rows (all columns).
        for &y in &[0usize, h - 1] {
            let row = y * w;
            let row_up = (if y == 0 { h - 1 } else { y - 1 }) * w;
            let row_dn = (if y + 1 == h { 0 } else { y + 1 }) * w;
            for x in 0..w {
                let xl = if x == 0 { w - 1 } else { x - 1 };
                let xr = if x + 1 == w { 0 } else { x + 1 };
                let i = row + x;
                let uc = u[i];
                let vc = v[i];
                let lap_ux = (u[row + xl] - uc) + (u[row + xr] - uc);
                let lap_uy = (u[row_up + x] - uc) + (u[row_dn + x] - uc);
                let lap_vx = (v[row + xl] - vc) + (v[row + xr] - vc);
                let lap_vy = (v[row_up + x] - vc) + (v[row_dn + x] - vc);
                let (ru, rv) = model.react(uc, vc);
                u_next[i] = uc + dt * (du_x * lap_ux + du_y * lap_uy + ru - dilution * uc);
                v_next[i] = vc + dt * (dv_x * lap_vx + dv_y * lap_vy + rv - dilution * vc);
            }
        }

        // Left and right columns for interior rows.
        if h > 2 {
            for y in 1..(h - 1) {
                let row = y * w;
                let row_up = (y - 1) * w;
                let row_dn = (y + 1) * w;
                for &x in &[0usize, w - 1] {
                    let xl = if x == 0 { w - 1 } else { x - 1 };
                    let xr = if x + 1 == w { 0 } else { x + 1 };
                    let i = row + x;
                    let uc = u[i];
                    let vc = v[i];
                    let lap_ux = (u[row + xl] - uc) + (u[row + xr] - uc);
                    let lap_uy = (u[row_up + x] - uc) + (u[row_dn + x] - uc);
                    let lap_vx = (v[row + xl] - vc) + (v[row + xr] - vc);
                    let lap_vy = (v[row_up + x] - vc) + (v[row_dn + x] - vc);
                    let (ru, rv) = model.react(uc, vc);
                    u_next[i] = uc + dt * (du_x * lap_ux + du_y * lap_uy + ru - dilution * uc);
                    v_next[i] = vc + dt * (dv_x * lap_vx + dv_y * lap_vy + rv - dilution * vc);
                }
            }
        }
    }

    /// Conservative Laplace–Beltrami step for cylinders and tapering tails
    /// (zero-flux Neumann at `x = 0` and `x = width - 1`, periodic around `y`).
    fn step_surface_of_revolution(&mut self, dt: f64, dilution: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let (d_u, d_v) = self.model.diffusions();

        let u = &self.u;
        let v = &self.v;
        let u_next = &mut self.u_next;
        let v_next = &mut self.v_next;
        let r_left = &self.r_left;
        let r_right = &self.r_right;
        let inv_dy2_col = &self.inv_dy2_col;
        let model = self.model;

        for y in 0..h {
            let row = y * w;
            let row_up = (if y == 0 { h - 1 } else { y - 1 }) * w;
            let row_dn = (if y + 1 == h { 0 } else { y + 1 }) * w;
            for x in 0..w {
                let i = row + x;
                let uc = u[i];
                let vc = v[i];
                let xl = if x == 0 { 0 } else { x - 1 };
                let xr = if x + 1 == w { w - 1 } else { x + 1 };

                let rl = r_left[x];
                let rr = r_right[x];
                let idy2 = inv_dy2_col[x];

                let lap_u = rr * (u[row + xr] - uc) - rl * (uc - u[row + xl])
                    + idy2 * ((u[row_up + x] - uc) + (u[row_dn + x] - uc));
                let lap_v = rr * (v[row + xr] - vc) - rl * (vc - v[row + xl])
                    + idy2 * ((v[row_up + x] - vc) + (v[row_dn + x] - vc));

                let (ru, rv) = model.react(uc, vc);
                u_next[i] = uc + dt * (d_u * lap_u + ru - dilution * uc);
                v_next[i] = vc + dt * (d_v * lap_v + rv - dilution * vc);
            }
        }
    }
}
