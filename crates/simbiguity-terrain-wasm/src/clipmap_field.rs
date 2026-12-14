//! Adapter exposing a `simbiguity-terrain` grid plus river/lake/layer masks as
//! a `simbiguity_render::Heightfield` for the geometry clipmap.

use simbiguity_math::float;
use simbiguity_render::Heightfield as RenderHeightfield;

/// Borrowed view over a terrain grid and its derived render masks.
pub(crate) struct ErodedClipmapField<'a> {
    pub width: usize,
    pub height: usize,
    pub cell_size: f64,
    pub origin_x: f64,
    pub origin_z: f64,
    pub heights: &'a [f64],
    pub lake_depth: &'a [f64],
    pub water_depth: &'a [f64],
    pub sediment: &'a [f64],
    pub layers: &'a [u8],
    pub river_mask: &'a [u8],
    pub lake_mask: &'a [u8],
    pub is_storm: bool,
}

impl<'a> ErodedClipmapField<'a> {
    fn sample_elev(&self, ix: usize, iz: usize) -> f64 {
        let cx = ix.min(self.width - 1);
        let cz = iz.min(self.height - 1);
        let i = cz * self.width + cx;
        // Lakes render at their flat water surface elevation; dry beds at bedrock height.
        let h = self.heights[i];
        let lake = self.lake_depth[i];
        if !self.is_storm && lake > 0.05 {
            h + lake
        } else {
            h
        }
    }

    fn grid_coords(&self, x: f64, z: f64) -> (f64, f64, usize, usize, usize, usize, f64, f64) {
        let gx = simbiguity_math::clamp_f64(
            (x - self.origin_x) / self.cell_size,
            0.0,
            (self.width - 1) as f64,
        );
        let gz = simbiguity_math::clamp_f64(
            (z - self.origin_z) / self.cell_size,
            0.0,
            (self.height - 1) as f64,
        );
        let x0 = float::floor(gx) as usize;
        let z0 = float::floor(gz) as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.height - 1);
        (gx, gz, x0, z0, x1, z1, gx - x0 as f64, gz - z0 as f64)
    }
}

impl<'a> RenderHeightfield for ErodedClipmapField<'a> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        let (_, _, x0, z0, x1, z1, fx, fz) = self.grid_coords(x, z);
        let h00 = self.sample_elev(x0, z0);
        let h10 = self.sample_elev(x1, z0);
        let h01 = self.sample_elev(x0, z1);
        let h11 = self.sample_elev(x1, z1);
        let h0 = h00 + (h10 - h00) * fx;
        let h1 = h01 + (h11 - h01) * fx;
        h0 + (h1 - h0) * fz
    }

    fn surface_at(&self, x: f64, z: f64) -> (u8, u8) {
        let (gx, gz, x0, z0, x1, z1, fx, fz) = self.grid_coords(x, z);
        let ix = (float::round(gx) as usize).min(self.width - 1);
        let iz = (float::round(gz) as usize).min(self.height - 1);
        let i = iz * self.width + ix;

        let bilerp_u8 = |buf: &[u8]| -> f64 {
            let v00 = f64::from(buf[z0 * self.width + x0]);
            let v10 = f64::from(buf[z0 * self.width + x1]);
            let v01 = f64::from(buf[z1 * self.width + x0]);
            let v11 = f64::from(buf[z1 * self.width + x1]);
            let a = v00 + (v10 - v00) * fx;
            let b = v01 + (v11 - v01) * fx;
            a + (b - a) * fz
        };

        let layer = if self.is_storm && self.sediment[i] > 0.025 {
            5u8
        } else {
            self.layers[i]
        };

        let water = if !self.is_storm {
            let lake_b = bilerp_u8(self.lake_mask);
            if lake_b > 14.0 {
                let code = 128.0 + (lake_b * 0.5).clamp(0.0, 127.0);
                code as u8
            } else {
                let river_b = bilerp_u8(self.river_mask);
                (river_b * 0.5).clamp(0.0, 127.0) as u8
            }
        } else {
            // In storm mode, tint active carved gullies while leaving dry
            // hillslopes earth-toned.
            let w00 = self.water_depth[z0 * self.width + x0];
            let w10 = self.water_depth[z0 * self.width + x1];
            let w01 = self.water_depth[z1 * self.width + x0];
            let w11 = self.water_depth[z1 * self.width + x1];
            let wd = (w00 + (w10 - w00) * fx) * (1.0 - fz) + (w01 + (w11 - w01) * fx) * fz;
            let river_b = bilerp_u8(self.river_mask);
            if wd > 0.045 || river_b > 90.0 {
                let t = ((wd - 0.04) / 0.22)
                    .max((river_b - 90.0) / 165.0)
                    .clamp(0.0, 1.0);
                ((10.0 + t * 117.0) as u8).clamp(1, 127)
            } else {
                0
            }
        };

        (water, layer)
    }
}
