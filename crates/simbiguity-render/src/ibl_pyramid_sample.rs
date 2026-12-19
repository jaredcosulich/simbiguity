//! Packed octahedral GGX mip-pyramid layout math, trilinear sampling, uniform
//! pyramid construction, and shared box-parallax reflection projection.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{clamp_f64, float, Vec3};

use crate::probes::oct_encode;

/// Computes the box-parallax-corrected reflection lookup direction from world
/// point `world_pos` along unit reflection ray `refl_dir` inside
/// `[box_min, box_max]` relative to `probe_pos`.
///
/// Shared by both live reflection probes and baked [`crate::BakedLight`], and
/// mirrored line-for-line in `pbr.frag`, `ssr.frag`, `pbr.wgsl`, `ssr.wgsl`.
pub fn box_parallax_direction(
    world_pos: Vec3,
    refl_dir: Vec3,
    box_min: Vec3,
    box_max: Vec3,
    probe_pos: Vec3,
) -> Vec3 {
    let safe_inv = |v: f64| -> f64 {
        if float::abs(v) < 1e-6 {
            if v >= 0.0 {
                1e6
            } else {
                -1e6
            }
        } else {
            1.0 / v
        }
    };
    let ix = safe_inv(refl_dir.x);
    let iy = safe_inv(refl_dir.y);
    let iz = safe_inv(refl_dir.z);
    let tfx = ((box_min.x - world_pos.x) * ix).max((box_max.x - world_pos.x) * ix);
    let tfy = ((box_min.y - world_pos.y) * iy).max((box_max.y - world_pos.y) * iy);
    let tfz = ((box_min.z - world_pos.z) * iz).max((box_max.z - world_pos.z) * iz);
    let t_hit = tfx.min(tfy).min(tfz).max(0.0);
    let hit = world_pos + refl_dir * t_hit;
    (hit - probe_pos).normalize().unwrap_or(refl_dir)
}

/// Inner octahedral resolution of mip level `mip` in a pyramid whose top mip
/// has inner resolution `top_inner`.
#[inline]
pub const fn oct_pyramid_mip_inner(top_inner: u32, mip: u32) -> u32 {
    let shift = if mip > 16 { 16 } else { mip };
    let v = top_inner >> shift;
    if v < 4 {
        4
    } else {
        v
    }
}

/// Returns `(x0, y0, inner, tile)` for mip level `mip` inside a single
/// octahedral mip pyramid with top inner resolution `top_inner`.
pub fn oct_pyramid_mip_rect(top_inner: u32, mip: u32) -> (u32, u32, u32, u32) {
    let top = top_inner.max(4);
    if mip == 0 {
        return (0, 0, top, top + 2);
    }
    let x0 = top + 2;
    let mut y0 = 0u32;
    let mut k = 1u32;
    while k < mip {
        y0 += oct_pyramid_mip_inner(top, k) + 2;
        k += 1;
    }
    let inner = oct_pyramid_mip_inner(top, mip);
    (x0, y0, inner, inner + 2)
}

/// Returns `(width, height)` in texels of one packed octahedral mip pyramid
/// holding `mip_count` roughness levels starting at `top_inner`.
pub fn oct_pyramid_atlas_size(mip_count: u32, top_inner: u32) -> (u32, u32) {
    let top = top_inner.max(4);
    let mips = mip_count.max(1);
    let top_tile = top + 2;
    if mips == 1 {
        return (top_tile, top_tile);
    }
    let col1_w = oct_pyramid_mip_inner(top, 1) + 2;
    let mut col1_h = 0u32;
    for m in 1..mips {
        col1_h += oct_pyramid_mip_inner(top, m) + 2;
    }
    (top_tile + col1_w, top_tile.max(col1_h))
}

/// Fast-path uniform constant-radiance octahedral mip pyramid, returning
/// `(atlas_width, atlas_height, texels)`.
pub fn fill_uniform_oct_pyramid(
    radiance: [f64; 3],
    mip_count: u32,
    top_inner: u32,
) -> (u32, u32, Vec<f32>) {
    let (aw, ah) = oct_pyramid_atlas_size(mip_count, top_inner);
    let n = (aw as usize) * (ah as usize);
    let mut out = vec![0.0f32; n * 4];
    let px = [
        radiance[0] as f32,
        radiance[1] as f32,
        radiance[2] as f32,
        1.0,
    ];
    for chunk in out.chunks_exact_mut(4) {
        chunk.copy_from_slice(&px);
    }
    (aw, ah, out)
}

/// Trilinear lookup into a packed octahedral GGX mip pyramid stored at row
/// `y_offset` of `texels` (atlas stride `atlas_width`). CPU twin of the GPU
/// `sample_oct_pyramid` helper in `pbr.frag` / `ssr.frag` and WGSL.
#[inline(never)]
pub fn sample_oct_pyramid(
    texels: &[f32],
    atlas_width: u32,
    y_offset: u32,
    mip_count: u32,
    top_inner: u32,
    dir: Vec3,
    roughness: f64,
) -> [f64; 3] {
    if texels.is_empty() || atlas_width == 0 || mip_count == 0 {
        return [0.0; 3];
    }
    let Some(d) = dir.normalize() else {
        return [0.0; 3];
    };
    let m_max = mip_count.saturating_sub(1);
    let lod = clamp_f64(roughness, 0.0, 1.0) * f64::from(m_max);
    let m0 = (lod as u32).min(m_max);
    let m1 = (m0 + 1).min(m_max);
    let frac = lod - f64::from(m0);
    let aw = atlas_width as usize;
    let yo = y_offset as usize;
    let oct = oct_encode(d);
    let u = oct[0] * 0.5 + 0.5;
    let v = oct[1] * 0.5 + 0.5;
    let mut out = [0.0f64; 3];
    for step in 0..2usize {
        let (m, mw) = if step == 0 {
            (m0, 1.0 - frac)
        } else {
            (m1, frac)
        };
        if mw <= 1e-6 {
            continue;
        }
        let (rx, ry, inner, tile) = oct_pyramid_mip_rect(top_inner, m);
        let max_u = tile.saturating_sub(1);
        let max_i = f64::from(max_u);
        let inner_f = f64::from(inner);
        let fx = clamp_f64(0.5 + u * inner_f, 0.0, max_i);
        let fy = clamp_f64(0.5 + v * inner_f, 0.0, max_i);
        let x0 = (fx as u32).min(max_u) as usize;
        let y0 = (fy as u32).min(max_u) as usize;
        let x1 = (x0 + 1).min(max_u as usize);
        let y1 = (y0 + 1).min(max_u as usize);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let bx = rx as usize;
        let by = yo + ry as usize;
        for tap in 0..4usize {
            let (x, wx) = if tap & 1 == 0 {
                (x0, 1.0 - tx)
            } else {
                (x1, tx)
            };
            let (y, wy) = if tap & 2 == 0 {
                (y0, 1.0 - ty)
            } else {
                (y1, ty)
            };
            let idx = ((by + y) * aw + bx + x) * 4;
            if let Some(px) = texels.get(idx..idx + 3) {
                let w = mw * wx * wy;
                for k in 0..3 {
                    out[k] += f64::from(px[k]) * w;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `oct_pyramid_atlas_size` and `oct_pyramid_mip_rect` pack 256² sky IBL
    /// into 388×258 and 64² local reflection probes into 100×68 with
    /// non-overlapping mip tiles and floor-clamped inner resolution >= 4.
    #[test]
    fn oct_pyramid_layout_packs_sky_and_probe_sizes_cleanly() {
        assert_eq!(oct_pyramid_atlas_size(5, 256), (388, 258));
        assert_eq!(oct_pyramid_atlas_size(5, 64), (100, 68));
        assert_eq!(oct_pyramid_atlas_size(1, 32), (34, 34));
        assert_eq!(oct_pyramid_mip_inner(64, 0), 64);
        assert_eq!(oct_pyramid_mip_inner(64, 4), 4);
        assert_eq!(oct_pyramid_mip_inner(64, 99), 4);

        let r0 = oct_pyramid_mip_rect(256, 0);
        let r1 = oct_pyramid_mip_rect(256, 1);
        let r2 = oct_pyramid_mip_rect(256, 2);
        assert_eq!(r0, (0, 0, 256, 258));
        assert_eq!(r1, (258, 0, 128, 130));
        assert_eq!(r2, (258, 130, 64, 66));
    }

    /// `box_parallax_direction` re-projects an off-centre reflection ray onto
    /// the room bounding box and points from `probe_pos` to that wall hit,
    /// while remaining unchanged when `world_pos == probe_pos` or on axis-aligned rays.
    #[test]
    fn box_parallax_direction_projects_off_center_reflections_to_wall_hit() {
        let bmin = Vec3::new(-2.0, 0.0, -2.0);
        let bmax = Vec3::new(2.0, 3.0, 2.0);
        let probe = Vec3::new(0.0, 1.5, 0.0);

        // At the probe centre itself, the parallax direction equals the reflection ray.
        let r_center = Vec3::new(0.6, 0.2, 0.774596669).normalize().unwrap();
        let d_center = box_parallax_direction(probe, r_center, bmin, bmax, probe);
        assert!((d_center - r_center).length() < 1e-6);

        // From a point near the floor reflecting straight along +X hits x = +2 at y = 0.2.
        // Viewed from probe at (0, 1.5, 0), the hit lies at (2, -1.3, 0).
        let world = Vec3::new(0.0, 0.2, 0.0);
        let d_wall = box_parallax_direction(world, Vec3::X, bmin, bmax, probe);
        let expected = Vec3::new(2.0, -1.3, 0.0).normalize().unwrap();
        assert!((d_wall - expected).length() < 1e-5);
    }

    /// `fill_uniform_oct_pyramid` and `sample_oct_pyramid` preserve uniform
    /// radiance across every direction and roughness, and return zero on empty
    /// or degenerate inputs.
    #[test]
    fn uniform_pyramid_and_sample_edge_cases() {
        let rad = [12.5, 25.0, 50.0];
        let (w, h, tex) = fill_uniform_oct_pyramid(rad, 5, 32);
        assert_eq!(tex.len(), (w * h * 4) as usize);
        for rough in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let s = sample_oct_pyramid(
                &tex,
                w,
                0,
                5,
                32,
                Vec3::new(-0.4, 0.7, 0.58).normalize().unwrap(),
                rough,
            );
            for k in 0..3 {
                assert!((s[k] - rad[k]).abs() < 1e-4);
            }
        }
        assert_eq!(
            sample_oct_pyramid(&[], 10, 0, 5, 32, Vec3::Y, 0.0),
            [0.0; 3]
        );
        assert_eq!(
            sample_oct_pyramid(&tex, 0, 0, 5, 32, Vec3::Y, 0.0),
            [0.0; 3]
        );
        assert_eq!(
            sample_oct_pyramid(&tex, w, 0, 0, 32, Vec3::Y, 0.0),
            [0.0; 3]
        );
        assert_eq!(
            sample_oct_pyramid(&tex, w, 0, 5, 32, Vec3::ZERO, 0.0),
            [0.0; 3]
        );
    }
}
