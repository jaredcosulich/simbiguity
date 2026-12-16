//! Microscopy-style RGBA8 rasterization for [`super::Crystal`].

use simbiguity_math::float;

use super::lattice::{axial_to_xy, xy_to_axial, OUT_OF_BOUNDS, SQRT_3};
use super::types::CrystalModel;
use super::Crystal;

impl Crystal {
    /// Rasterizes the crystal into a caller-provided RGBA8 pixel buffer of size
    /// `width * height * 4` on a deep winter-sky backdrop, shading facets by
    /// crystal mass and growth-layer age so multi-layer flakes show both core
    /// and outer arms clearly.
    pub fn rasterize_rgba(&self, width: usize, height: usize, out: &mut [u8]) {
        if width == 0 || height == 0 || out.len() < width * height * 4 {
            return;
        }
        let fit_radius = (f64::from(self.state.max_radius.max(10)) * 1.18)
            .min(f64::from(self.lattice.radius))
            .max(12.0);
        let half_span = SQRT_3 * fit_radius;
        let max_step = self.state.step_count.max(1) as f64;
        let aspect = width as f64 / height as f64;
        let show_prism_inset = self.state.c_to_a_ratio >= 1.25;

        for py in 0..height {
            let ny = 1.0 - 2.0 * ((py as f64 + 0.5) / height as f64);
            for px in 0..width {
                let nx = (2.0 * ((px as f64 + 0.5) / width as f64) - 1.0) * aspect;
                let r_bg = float::sqrt(nx * nx + ny * ny).clamp(0.0, 1.5);
                let fade = 1.0 - (r_bg / 1.4).clamp(0.0, 1.0);
                let mut bg = [
                    (11.0 + 18.0 * fade) as u8,
                    (22.0 + 30.0 * fade) as u8,
                    (42.0 + 44.0 * fade) as u8,
                ];

                let wx = nx * half_span;
                let wy = ny * half_span;
                let (q, r) = xy_to_axial(wx, wy);
                let idx_px = (py * width + px) * 4;

                if let Some(cell_idx) = self.lattice.index_of(q, r) {
                    if self.is_cell_frozen(cell_idx) {
                        let rgb = self.shade_frozen_cell(cell_idx, q, r, wx, wy, max_step);
                        out[idx_px..idx_px + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                        continue;
                    }
                    self.apply_vapor_halo(cell_idx, &mut bg);
                }

                if show_prism_inset {
                    if let Some(rgb) = self.prism_inset_pixel(nx, ny, aspect) {
                        out[idx_px..idx_px + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                        continue;
                    }
                }

                out[idx_px..idx_px + 4].copy_from_slice(&[bg[0], bg[1], bg[2], 255]);
            }
        }
    }

    #[inline]
    fn is_cell_frozen(&self, cell_idx: usize) -> bool {
        match self.model {
            CrystalModel::Reiter => self.reiter_s[cell_idx] >= 1.0,
            CrystalModel::GravnerGriffeath => self.gg_attached[cell_idx],
        }
    }

    fn shade_frozen_cell(
        &self,
        cell_idx: usize,
        q: i32,
        r: i32,
        wx: f64,
        wy: f64,
        max_step: f64,
    ) -> [u8; 3] {
        let [cx, cy] = axial_to_xy(q, r);
        let dx = wx - cx;
        let dy = wy - cy;
        let cell_edge = float::sqrt(dx * dx + dy * dy).clamp(0.0, 1.0);
        let age = (f64::from(self.frozen_step[cell_idx]) / max_step).clamp(0.0, 1.0);

        let mut fn_count = 0u32;
        for &nb in &self.lattice.neighbors[cell_idx] {
            if nb != OUT_OF_BOUNDS && self.is_cell_frozen(nb as usize) {
                fn_count += 1;
            }
        }
        let rim = if fn_count < 6 { 1.0 } else { 0.0 };
        let ice_mass = match self.model {
            CrystalModel::Reiter => (self.reiter_s[cell_idx] - 1.0).clamp(0.0, 1.2),
            CrystalModel::GravnerGriffeath => (self.gg_crystal[cell_idx] * 0.4).clamp(0.0, 1.2),
        };
        let ridge = (1.0 - 0.16 * cell_edge) + 0.14 * rim;
        [
            ((175.0 + 72.0 * age + 18.0 * ice_mass) * ridge).clamp(0.0, 255.0) as u8,
            ((222.0 + 30.0 * age + 10.0 * ice_mass) * ridge).clamp(0.0, 255.0) as u8,
            ((246.0 + 9.0 * age + 4.0 * ice_mass) * ridge).clamp(0.0, 255.0) as u8,
        ]
    }

    fn apply_vapor_halo(&self, cell_idx: usize, bg: &mut [u8; 3]) {
        let vapor = match self.model {
            CrystalModel::Reiter => self.reiter_s[cell_idx] / self.beta.max(0.05),
            CrystalModel::GravnerGriffeath => self.gg_vapor[cell_idx] / self.gg.rho.max(0.05),
        };
        let depleted = (1.0 - vapor).clamp(0.0, 1.0);
        bg[0] = bg[0].saturating_add((depleted * 18.0) as u8);
        bg[1] = bg[1].saturating_add((depleted * 42.0) as u8);
        bg[2] = bg[2].saturating_add((depleted * 66.0) as u8);
    }

    fn prism_inset_pixel(&self, nx: f64, ny: f64, aspect: f64) -> Option<[u8; 3]> {
        let ix = nx - 0.62 * aspect;
        let iy = ny + 0.64;
        let c_half = 0.24;
        let a_half = (c_half / self.state.c_to_a_ratio.clamp(1.25, 6.5)).clamp(0.025, 0.14);
        if ix.abs() <= c_half && iy.abs() <= a_half {
            let facet = 1.0 - 0.35 * (iy / a_half).abs();
            Some([
                (195.0 * facet) as u8,
                (232.0 * facet) as u8,
                (252.0 * facet) as u8,
            ])
        } else {
            None
        }
    }
}
