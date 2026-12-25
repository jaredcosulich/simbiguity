//! CPU reference for bilinear-weighted percentage-closer shadow filtering.
//!
//! Mirrors `site/js/shaders/pbr.frag`'s 12-tap Poisson-disc PCF filter:
//! compares each tap's four surrounding distance texels individually against
//! the receiver distance and blends the four 0/1 results by the sub-texel
//! position, enforces a [`MIN_FILTER_TEXELS`] radius floor, and rotates the
//! disc per frame with temporal interleaved gradient noise.

use simbiguity_math::float;

use crate::shadow::MAX_FILTER_TEXELS;

/// The narrowest PCF filter radius, in texels. A floor above 1 texel ensures
/// near-hard (sun/moon) penumbrae still span enough texels for bilinear
/// comparisons to smooth away texel stair-steps.
pub const MIN_FILTER_TEXELS: f64 = 1.5;

/// Number of bilinear-filtered PCF taps per shadow evaluation.
pub const PCF_TAPS: usize = 12;

/// Twelve low-discrepancy points on the unit disc (golden-angle Vogel spiral)
/// used for bilinear-weighted percentage-closer filtering. Matches `POISSON_12`
/// in `site/js/shaders/pbr.frag`.
pub const POISSON_DISK_12: [[f64; 2]; PCF_TAPS] = [
    [0.204_124, 0.000_000],
    [-0.260_699, 0.238_822],
    [0.039_904, -0.454_688],
    [0.328_595, 0.428_593],
    [-0.603_011, -0.106_664],
    [0.571_225, -0.363_367],
    [-0.191_064, 0.710_747],
    [-0.364_379, -0.701_590],
    [0.790_557, 0.288_710],
    [-0.822_442, 0.339_492],
    [0.396_472, -0.847_237],
    [0.292_982, 0.934_074],
];

/// Clamps a penumbra radius in texels to `[MIN_FILTER_TEXELS, MAX_FILTER_TEXELS]`
/// so near-hard shadows still span enough texels for smooth bilinear filtering.
pub fn filter_radius_texels(penumbra_texels: f64) -> f64 {
    penumbra_texels.clamp(MIN_FILTER_TEXELS, MAX_FILTER_TEXELS)
}

/// Deterministic per-pixel, per-frame PCF disc rotation angle (radians) using
/// temporal interleaved gradient noise offset by the TAA frame step. Mirrors
/// `pbr.frag` so TAA integrates many disc rotations over a 16-frame cycle.
pub fn shadow_rotation_angle(frag_x: f64, frag_y: f64, frame: u64) -> f64 {
    let step = (frame % crate::taa::JITTER_PERIOD) as f64;
    let fx = frag_x + 5.588_238 * step;
    let fy = frag_y + 5.588_238 * step;
    let dot = fx * 0.067_110_56 + fy * 0.005_837_15;
    let frac = dot - float::floor(dot);
    let v = 52.982_918_9 * frac;
    core::f64::consts::TAU * (v - float::floor(v))
}

/// Compares `receiver_distance` against a single texel `(ix, iy)` of `map`
/// (`size × size`), returning `1.0` when lit and `0.0` when shadowed.
fn compare_texel(map: &[f32], size: usize, ix: isize, iy: isize, receiver_distance: f64) -> f64 {
    let max_i = (size - 1) as isize;
    let x = ix.max(0).min(max_i) as usize;
    let y = iy.max(0).min(max_i) as usize;
    let stored = f64::from(map[y * size + x]);
    if stored < receiver_distance {
        0.0
    } else {
        1.0
    }
}

/// Bilinear-weighted shadow comparison at normalized `uv` in a `size × size`
/// distance map: compares each of the four surrounding texels against
/// `receiver_distance` individually and blends the four 0/1 results by the
/// sub-texel position. Never averages raw distances.
pub fn compare_bilinear(map: &[f32], size: usize, uv: [f64; 2], receiver_distance: f64) -> f64 {
    if size == 0 || map.len() < size * size {
        return 1.0;
    }
    if uv[0] < 0.0 || uv[0] > 1.0 || uv[1] < 0.0 || uv[1] > 1.0 {
        return 1.0;
    }
    let s = size as f64;
    let px = uv[0] * s - 0.5;
    let py = uv[1] * s - 0.5;
    let ix = float::floor(px) as isize;
    let iy = float::floor(py) as isize;
    let fx = px - ix as f64;
    let fy = py - iy as f64;
    let c00 = compare_texel(map, size, ix, iy, receiver_distance);
    let c10 = compare_texel(map, size, ix + 1, iy, receiver_distance);
    let c01 = compare_texel(map, size, ix, iy + 1, receiver_distance);
    let c11 = compare_texel(map, size, ix + 1, iy + 1, receiver_distance);
    let top = c00 + (c10 - c00) * fx;
    let bot = c01 + (c11 - c01) * fx;
    top + (bot - top) * fy
}

/// CPU reference of `pbr.frag`'s percentage-closer filter over
/// [`POISSON_DISK_12`].
///
/// Evaluates the lit fraction in `[0, 1]` at `uv` on a `size × size` distance
/// map with filter radius `radius_texels` (clamped to [`MIN_FILTER_TEXELS`] on
/// the bilinear path, or `1.0` on the legacy nearest path), disc rotation
/// `angle` (radians), and `receiver_distance`. When `bilinear` is `true`, each
/// tap performs a 2×2 bilinear-weighted comparison ([`compare_bilinear`]);
/// when `false`, each tap snaps to the nearest texel.
///
/// # PCSS blocker-search early-out in `pbr.frag`
///
/// `site/js/shaders/pbr.frag` runs a 12-tap nearest-texel PCSS blocker search
/// at `search = clamp(size * 4.0, MIN_FILTER_TEXELS, MAX_FILTER_TEXELS)` before
/// this PCF loop and returns `1.0` early when `found == 0.0`. For a near-hard
/// sun where `search == MIN_FILTER_TEXELS`, that early return clips the outer
/// 0.5-texel bilinear fringe that `compare_bilinear`'s 2×2 stencil reaches, so
/// WebGL2 parity checks compare near-hard sun penumbrae on active (`found > 0`)
/// pixels.
pub fn filter_lit_fraction(
    map: &[f32],
    size: usize,
    uv: [f64; 2],
    radius_texels: f64,
    angle: f64,
    receiver_distance: f64,
    bilinear: bool,
) -> f64 {
    if size == 0 || map.len() < size * size {
        return 1.0;
    }
    let radius = if bilinear {
        filter_radius_texels(radius_texels)
    } else {
        radius_texels.clamp(1.0, MAX_FILTER_TEXELS)
    };
    let (sa, ca) = float::sin_cos(angle);
    let inv_size = 1.0 / size as f64;
    let mut lit = 0.0;
    for &[ox, oy] in &POISSON_DISK_12 {
        let rx = ox * ca - oy * sa;
        let ry = ox * sa + oy * ca;
        let tap_uv = [
            uv[0] + rx * radius * inv_size,
            uv[1] + ry * radius * inv_size,
        ];
        if tap_uv[0] < 0.0 || tap_uv[0] > 1.0 || tap_uv[1] < 0.0 || tap_uv[1] > 1.0 {
            lit += 1.0;
        } else if bilinear {
            lit += compare_bilinear(map, size, tap_uv, receiver_distance);
        } else {
            let ix = float::floor(tap_uv[0] * size as f64) as isize;
            let iy = float::floor(tap_uv[1] * size as f64) as isize;
            lit += compare_texel(map, size, ix, iy, receiver_distance);
        }
    }
    lit / PCF_TAPS as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shadow::FAR;
    use alloc::vec;
    use alloc::vec::Vec;

    fn tilted_edge_map(size: usize, angle_rad: f64) -> Vec<f32> {
        let (dx, dy) = (angle_rad.cos(), angle_rad.sin());
        let half = size as f64 * 0.5;
        (0..size * size)
            .map(|i| {
                let x = (i % size) as f64 + 0.5 - half;
                let y = (i / size) as f64 + 0.5 - half;
                if x * dy - y * dx > 0.0 {
                    1.0
                } else {
                    FAR
                }
            })
            .collect()
    }

    fn edge_ripple(map: &[f32], size: usize, angle_rad: f64, radius: f64, bilinear: bool) -> f64 {
        let (dx, dy) = (angle_rad.cos(), angle_rad.sin());
        let half = size as f64 * 0.5;
        let samples: Vec<f64> = (0..80)
            .map(|k| {
                let t = -4.0 + k as f64 * 0.1;
                let x = half + t * dx;
                let y = half + t * dy;
                filter_lit_fraction(
                    map,
                    size,
                    [x / size as f64, y / size as f64],
                    radius,
                    0.0,
                    2.0,
                    bilinear,
                )
            })
            .collect();
        let mean = samples.iter().sum::<f64>() / samples.len() as f64;
        samples.iter().fold(0.0f64, |m, s| m.max((s - mean).abs()))
    }

    /// A shadow edge drawn into the map at 30° to its texel grid, and a
    /// receiver slid along that edge at a fixed distance from it. Comparing
    /// each filter tap against one whole texel makes the lit fraction jump at
    /// every texel boundary (the staircase); bilinear-weighted comparisons
    /// keep ripple within 0.02.
    #[test]
    fn filtered_edge_has_no_texel_staircase() {
        let size = 64usize;
        let angle = 30f64.to_radians();
        let map = tilted_edge_map(size, angle);
        let nearest_ripple = edge_ripple(&map, size, angle, 5.0, false);
        assert!(
            nearest_ripple > 0.05,
            "expected legacy nearest path to show texel staircase, got {nearest_ripple:.4}"
        );
        let bilinear_ripple = edge_ripple(&map, size, angle, 5.0, true);
        assert!(
            bilinear_ripple <= 0.02,
            "lit fraction ripples by {bilinear_ripple:.4} along a straight edge"
        );
    }

    /// Far from any shadow edge (fully lit or fully shadowed interior),
    /// bilinear-weighted PCF matches nearest-texel PCF to machine precision.
    #[test]
    fn bilinear_filter_matches_nearest_far_from_edges() {
        let size = 32usize;
        let lit_map = vec![FAR; size * size];
        let shadowed_map = vec![0.5f32; size * size];
        let uv = [0.513, 0.487];
        for (label, map, expected) in [("lit", &lit_map, 1.0), ("shadowed", &shadowed_map, 0.0)] {
            let near = filter_lit_fraction(map, size, uv, 3.0, 0.7, 2.0, false);
            let bi = filter_lit_fraction(map, size, uv, 3.0, 0.7, 2.0, true);
            assert!(
                (bi - near).abs() <= 1e-12,
                "{label}: bilinear {bi} != nearest {near}"
            );
            assert!((bi - expected).abs() <= 1e-12);
        }
    }

    /// A zero-width or sub-texel penumbra is floored to `MIN_FILTER_TEXELS`
    /// (1.5 texels), while wider physical penumbrae pass through up to
    /// `MAX_FILTER_TEXELS`.
    #[test]
    fn filter_never_narrower_than_floor() {
        assert_eq!(MIN_FILTER_TEXELS, 1.5);
        assert_eq!(filter_radius_texels(0.0), 1.5);
        assert_eq!(filter_radius_texels(-2.0), 1.5);
        assert_eq!(filter_radius_texels(0.8), 1.5);
        assert_eq!(filter_radius_texels(4.25), 4.25);
        assert_eq!(filter_radius_texels(100.0), MAX_FILTER_TEXELS);
    }

    /// `compare_bilinear` linearly blends the four surrounding 0/1 comparisons
    /// without averaging distances, and returns 1.0 on empty or out-of-bounds
    /// lookups.
    #[test]
    fn compare_bilinear_blends_comparisons_not_distances() {
        // 2×2 map: left column shadowed (1.0), right column very far (1e30).
        // Averaging distances would yield 5e29 (> 2.0, lit = 1.0); blending
        // comparisons yields exactly 0.5 halfway between texel centres.
        let map = [1.0f32, FAR, 1.0f32, FAR];
        let mid = compare_bilinear(&map, 2, [0.5, 0.5], 2.0);
        assert!((mid - 0.5).abs() < 1e-12, "got {mid}");
        let left_centre = compare_bilinear(&map, 2, [0.25, 0.5], 2.0);
        assert!((left_centre - 0.0).abs() < 1e-12);
        let right_centre = compare_bilinear(&map, 2, [0.75, 0.5], 2.0);
        assert!((right_centre - 1.0).abs() < 1e-12);
        assert_eq!(compare_bilinear(&[], 0, [0.5, 0.5], 2.0), 1.0);
        assert_eq!(compare_bilinear(&map, 2, [-0.1, 0.5], 2.0), 1.0);
        assert_eq!(
            filter_lit_fraction(&[], 0, [0.5, 0.5], 2.0, 0.0, 2.0, true),
            1.0
        );
    }

    /// Per-frame PCF disc rotation is deterministic, bounded to `[0, 2π)`,
    /// changes across consecutive frames in the TAA cycle, and wraps cleanly
    /// at `JITTER_PERIOD`.
    #[test]
    fn shadow_rotation_angle_varies_by_frame_and_wraps() {
        let period = crate::taa::JITTER_PERIOD;
        let a0 = shadow_rotation_angle(120.5, 84.5, 0);
        let a1 = shadow_rotation_angle(120.5, 84.5, 1);
        let a_wrap = shadow_rotation_angle(120.5, 84.5, period);
        assert!((0.0..core::f64::consts::TAU).contains(&a0));
        assert!((0.0..core::f64::consts::TAU).contains(&a1));
        assert!(
            (a0 - a1).abs() > 1e-3,
            "rotation stayed frozen between frames"
        );
        assert!(
            (a0 - a_wrap).abs() < 1e-12,
            "rotation failed to wrap at JITTER_PERIOD"
        );
        let neighbor = shadow_rotation_angle(121.5, 84.5, 0);
        assert!((a0 - neighbor).abs() > 1e-3);
    }
}
