//! 2D hurricane cloud-coverage texture resampling using precomputed 1D bilinear
//! taps and in-place RGBA8 pixel updates.

use std::vec::Vec;

use simbiguity_hurricanes::Storm;
use simbiguity_math::float::clamp_f64;
use simbiguity_render::{Scene, TextureId};

use crate::ocean_textures::to_u8;
use crate::scene::COVERAGE_TEX_SIZE;

/// Precomputed 1D bilinear resampling taps for baking `Storm::cloud_coverage()`
/// into the `COVERAGE_TEX_SIZE × COVERAGE_TEX_SIZE` RGBA8 texture in place.
pub(crate) struct CoverageResampleTable {
    gw: usize,
    gh: usize,
    x_taps: Vec<(usize, usize, f64)>,
    y_taps: Vec<(usize, usize, f64)>,
}

impl CoverageResampleTable {
    pub(crate) fn new(gw: usize, gh: usize) -> Self {
        let size = COVERAGE_TEX_SIZE as usize;
        let mut table = Self {
            gw: 0,
            gh: 0,
            x_taps: Vec::with_capacity(size),
            y_taps: Vec::with_capacity(size),
        };
        table.ensure_dims(gw, gh);
        table
    }

    pub(crate) fn ensure_dims(&mut self, gw: usize, gh: usize) {
        if self.gw == gw && self.gh == gh {
            return;
        }
        let size = COVERAGE_TEX_SIZE as usize;
        self.gw = gw;
        self.gh = gh;
        self.x_taps.clear();
        self.y_taps.clear();
        let max_x = gw.saturating_sub(1);
        let max_y = gh.saturating_sub(1);
        let inv_size = 1.0 / size as f64;
        for tx in 0..size {
            let u = (tx as f64 + 0.5) * inv_size;
            let gx = clamp_f64(u * max_x as f64, 0.0, max_x as f64);
            let x0 = (gx as usize).min(max_x);
            let x1 = (x0 + 1).min(max_x);
            self.x_taps.push((x0, x1, gx - x0 as f64));
        }
        for tz in 0..size {
            // Render Z increases southward, while physics Y increases northward.
            let v_render = (tz as f64 + 0.5) * inv_size;
            let v_phys = 1.0 - v_render;
            let gy = clamp_f64(v_phys * max_y as f64, 0.0, max_y as f64);
            let y0 = (gy as usize).min(max_y);
            let y1 = (y0 + 1).min(max_y);
            self.y_taps.push((y0, y1, gy - y0 as f64));
        }
    }
}

/// Bakes `Storm::cloud_coverage()` into the 2D linear coverage map texture in place.
pub(crate) fn bake_coverage_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    storm: &Storm,
    table: &mut CoverageResampleTable,
) {
    let (gw, gh) = storm.grid_dims();
    let cov = storm.cloud_coverage();
    let size = COVERAGE_TEX_SIZE as usize;
    table.ensure_dims(gw, gh);

    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let expected = size * size * 4;
    if tex.pixels.len() != expected {
        tex.pixels.resize(expected, 0);
    }
    let pixels = &mut tex.pixels;

    for (tz, &(y0, y1, ty)) in table.y_taps.iter().enumerate() {
        let one_minus_ty = 1.0 - ty;
        let row0 = &cov[y0 * gw..(y0 + 1) * gw];
        let row1 = &cov[y1 * gw..(y1 + 1) * gw];
        let dst_row = &mut pixels[tz * size * 4..(tz + 1) * size * 4];

        for (px, &(x0, x1, tx_f)) in dst_row.chunks_exact_mut(4).zip(table.x_taps.iter()) {
            let a = row0[x0];
            let b = row0[x1];
            let c = row1[x0];
            let d = row1[x1];
            let val = (a + (b - a) * tx_f) * one_minus_ty + (c + (d - c) * tx_f) * ty;
            let byte = to_u8(val);
            px[0] = byte;
            px[1] = byte;
            px[2] = byte;
            px[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::vec;

    use simbiguity_hurricanes::{Storm, StormConfig, StormEnvironment};
    use simbiguity_render::{Scene, Texture, TextureId};

    use super::*;

    /// Verifies `CoverageResampleTable` builds bounded in-range taps, flips the
    /// render-Z / physics-Y axis, caches unchanged dimensions, and rebuilds on resize.
    #[test]
    fn coverage_resample_table_caches_dims_and_updates_on_resize() {
        let size = COVERAGE_TEX_SIZE as usize;
        let mut table = CoverageResampleTable::new(16, 12);
        assert_eq!(table.x_taps.len(), size);
        assert_eq!(table.y_taps.len(), size);
        // Top render row (tz = 0) samples the northernmost physics row (y = 11).
        assert_eq!(table.y_taps[0].0, 10);
        assert_eq!(table.y_taps[0].1, 11);
        // Bottom render row (tz = size - 1) samples the southernmost physics row (y = 0).
        assert_eq!(table.y_taps[size - 1].0, 0);

        // Sentinel confirms cache hit skips rebuild for identical (gw, gh).
        table.x_taps[0] = (999, 999, 0.0);
        table.ensure_dims(16, 12);
        assert_eq!(table.x_taps[0].0, 999);

        // Resizing rebuilds all taps within the new grid bounds.
        table.ensure_dims(32, 32);
        assert!(table
            .x_taps
            .iter()
            .all(|&(x0, x1, f)| x0 < 32 && x1 < 32 && (0.0..=1.0).contains(&f)));
        assert!(table
            .y_taps
            .iter()
            .all(|&(y0, y1, f)| y0 < 32 && y1 < 32 && (0.0..=1.0).contains(&f)));
    }

    /// Verifies `bake_coverage_texture` writes grayscale RGBA8 pixels in place without
    /// reallocating the backing buffer and ignores out-of-bounds texture IDs safely.
    #[test]
    fn bake_coverage_texture_updates_in_place_and_handles_oob_id() {
        let cfg = StormConfig {
            grid_width: 32,
            grid_height: 32,
            ..StormConfig::default()
        };
        let storm = Storm::new(cfg, StormEnvironment::default(), 7).expect("storm");
        let mut scene = Scene::new();
        let expected_len = (COVERAGE_TEX_SIZE * COVERAGE_TEX_SIZE * 4) as usize;
        let tex_id = scene.add_texture(Texture {
            width: COVERAGE_TEX_SIZE,
            height: COVERAGE_TEX_SIZE,
            pixels: vec![0u8; expected_len],
            srgb: false,
        });
        let ptr_before = scene.textures[tex_id.0 as usize].pixels.as_ptr();
        let mut table = CoverageResampleTable::new(32, 32);

        bake_coverage_texture(&mut scene, tex_id, &storm, &mut table);
        let tex = &scene.textures[tex_id.0 as usize];
        assert_eq!(
            tex.pixels.as_ptr(),
            ptr_before,
            "must update pixels in place"
        );
        assert_eq!(tex.pixels.len(), expected_len);
        assert!(tex
            .pixels
            .chunks_exact(4)
            .all(|px| px[0] == px[1] && px[1] == px[2] && px[3] == 255));
        assert!(
            tex.pixels.chunks_exact(4).any(|px| px[0] > 32),
            "storm clouds should be non-empty"
        );

        // Out-of-bounds texture ID is a safe no-op.
        bake_coverage_texture(&mut scene, TextureId(999), &storm, &mut table);
    }
}
