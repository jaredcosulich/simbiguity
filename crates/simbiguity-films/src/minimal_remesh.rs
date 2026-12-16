//! Periodic tangential re-equalisation helpers for [`crate::minimal::SoapMesh`]
//! so triangles stay well-shaped along catenoid meridians and tetrahedral
//! Plateau borders without biasing minimal-surface equilibrium.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::{float, Vec3};

use crate::minimal::{SoapMesh, SoapMeshKind};

impl SoapMesh {
    pub(crate) fn reset_mesh_topology(
        &mut self,
        vertices: Vec<Vec3>,
        triangles: Vec<[usize; 3]>,
        fixed: Vec<bool>,
        pinched: bool,
    ) {
        let n = vertices.len();
        self.state.vertices = vertices;
        self.state.triangles = triangles;
        self.state.fixed = fixed;
        self.state.pinched = pinched;
        self.vel.clear();
        self.vel.resize(n, Vec3::ZERO);
        self.grad_scratch.resize(n, Vec3::ZERO);
        self.stiff_scratch.resize(n, 0.0);
    }

    pub(crate) fn accumulate_area_gradient(&mut self) {
        self.grad_scratch.fill(Vec3::ZERO);
        self.stiff_scratch.fill(0.0);
        for &[i0, i1, i2] in &self.state.triangles {
            let p0 = self.state.vertices[i0];
            let p1 = self.state.vertices[i1];
            let p2 = self.state.vertices[i2];

            let e01 = p1 - p0;
            let e02 = p2 - p0;
            let cross = e01.cross(e02);
            let area2 = cross.length();
            if area2 <= 1e-18 {
                continue;
            }
            let inv_2a = 0.5 / area2;

            let e12 = p2 - p1;
            let e20 = p0 - p2;

            self.grad_scratch[i0] += cross.cross(e12) * inv_2a;
            self.grad_scratch[i1] += cross.cross(e20) * inv_2a;
            self.grad_scratch[i2] += cross.cross(e01) * inv_2a;

            self.stiff_scratch[i0] += e12.dot(e12) * inv_2a;
            self.stiff_scratch[i1] += e20.dot(e20) * inv_2a;
            self.stiff_scratch[i2] += e01.dot(e01) * inv_2a;
        }
    }

    pub(crate) fn equalise_tetra_borders(&mut self) {
        let SoapMeshKind::TetrahedralFrame {
            border_polylines, ..
        } = &self.kind
        else {
            return;
        };
        let polys = border_polylines.clone();
        for poly in &polys {
            let m = poly.len();
            if m < 3 {
                continue;
            }
            let mut pts = Vec::with_capacity(m);
            for &idx in poly {
                pts.push(self.state.vertices[idx]);
            }
            let mut arc = vec![0.0; m];
            for k in 1..m {
                arc[k] = arc[k - 1] + (pts[k] - pts[k - 1]).length();
            }
            let total = arc[m - 1];
            if total <= 1e-12 {
                continue;
            }
            for (k, &v_idx) in poly.iter().enumerate().take(m - 1).skip(1) {
                let target = total * (k as f64 / (m - 1) as f64);
                let mut seg = 0usize;
                while seg + 1 < m - 1 && arc[seg + 1] < target {
                    seg += 1;
                }
                let span = (arc[seg + 1] - arc[seg]).max(1e-15);
                let t = float::clamp_f64((target - arc[seg]) / span, 0.0, 1.0);
                let p_new = pts[seg] + (pts[seg + 1] - pts[seg]) * t;
                self.state.vertices[v_idx] = p_new;
            }
        }

        // Tangential Laplacian smoothing on interior sheet vertices (non-fixed,
        // non-border) so triangles adjacent to borders stay well-shaped with
        // zero normal bias (purely in-plane relaxation).
        let n_verts = self.state.vertices.len();
        // (nbr_sum, norm_sum, count; count == u32::MAX marks border/fixed)
        let mut acc = vec![(Vec3::ZERO, Vec3::ZERO, 0u32); n_verts];
        for (i, &is_fixed) in self.state.fixed.iter().enumerate() {
            if is_fixed {
                acc[i].2 = u32::MAX;
            }
        }
        for poly in &polys {
            for &idx in poly {
                acc[idx].2 = u32::MAX;
            }
        }
        for &[i0, i1, i2] in &self.state.triangles {
            let p0 = self.state.vertices[i0];
            let p1 = self.state.vertices[i1];
            let p2 = self.state.vertices[i2];
            let cr = (p1 - p0).cross(p2 - p0);
            for (v, a, b) in [(i0, p1, p2), (i1, p2, p0), (i2, p0, p1)] {
                if acc[v].2 != u32::MAX {
                    acc[v].0 += a + b;
                    acc[v].1 += cr;
                    acc[v].2 += 2;
                }
            }
        }
        for (i, &(nbr_sum, norm_sum, cnt)) in acc.iter().enumerate() {
            if cnt == 0 || cnt == u32::MAX {
                continue;
            }
            let avg = nbr_sum * (1.0 / cnt as f64);
            let mut disp = (avg - self.state.vertices[i]) * 0.35;
            let nlen = norm_sum.length();
            if nlen > 1e-12 {
                let nhat = norm_sum * (1.0 / nlen);
                disp = disp - nhat * disp.dot(nhat);
            }
            self.state.vertices[i] += disp;
        }
    }

    pub(crate) fn equalise_catenoid_rings(&mut self, n_theta: usize, n_z: usize) {
        let mut ring_z = vec![0.0; n_z + 1];
        let mut ring_r = vec![0.0; n_z + 1];
        for iz in 0..=n_z {
            let mut sz = 0.0;
            let mut sr = 0.0;
            for it in 0..n_theta {
                let v = self.state.vertices[iz * n_theta + it];
                sz += v.z;
                sr += float::sqrt(v.x * v.x + v.y * v.y);
            }
            ring_z[iz] = sz / n_theta as f64;
            ring_r[iz] = sr / n_theta as f64;
        }
        let mut arc = vec![0.0; n_z + 1];
        for iz in 1..=n_z {
            let dr = ring_r[iz] - ring_r[iz - 1];
            let dz = ring_z[iz] - ring_z[iz - 1];
            arc[iz] = arc[iz - 1] + float::sqrt(dr * dr + dz * dz);
        }
        let total_arc = arc[n_z];
        if total_arc <= 1e-12 {
            return;
        }
        let mut new_r = ring_r.clone();
        let mut new_z = ring_z.clone();
        for iz in 1..n_z {
            let target = total_arc * (iz as f64 / n_z as f64);
            let mut seg = 0usize;
            while seg + 1 < n_z && arc[seg + 1] < target {
                seg += 1;
            }
            let span = (arc[seg + 1] - arc[seg]).max(1e-15);
            let t = float::clamp_f64((target - arc[seg]) / span, 0.0, 1.0);
            new_r[iz] = ring_r[seg] + (ring_r[seg + 1] - ring_r[seg]) * t;
            new_z[iz] = ring_z[seg] + (ring_z[seg + 1] - ring_z[seg]) * t;
        }
        for iz in 1..n_z {
            let r_target = new_r[iz];
            let z_target = new_z[iz];
            for it in 0..n_theta {
                let idx = iz * n_theta + it;
                let angle = 2.0 * PI * (it as f64 / n_theta as f64);
                let (sa, ca) = float::sin_cos(angle);
                self.state.vertices[idx] = Vec3::new(r_target * ca, r_target * sa, z_target);
            }
        }
    }
}
