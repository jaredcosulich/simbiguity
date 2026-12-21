//! Turning one update's rays into a fresh estimate for every texel of a
//! probe's octahedral square.

use simbiguity_math::Vec3;

use super::octahedral::{texel_direction, INNER};
use super::{Probes, ROTATIONS};

/// How sharply the distance map is focused on its texel's direction: the
/// weight of a ray is `cos^DEPTH_SHARPNESS` of its angle to the texel.
pub const DEPTH_SHARPNESS: i32 = 8;

/// One ray's result, kept between tracing and blending.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sample {
    pub(super) dir: Vec3,
    pub(super) radiance: [f64; 3],
    pub(super) distance: f64,
}

fn texel_directions() -> [Vec3; INNER * INNER] {
    #[cfg(any(test, feature = "std"))]
    {
        static DIRS: std::sync::OnceLock<[Vec3; INNER * INNER]> = std::sync::OnceLock::new();
        *DIRS.get_or_init(|| core::array::from_fn(|t| texel_direction(t % INNER, t / INNER)))
    }
    #[cfg(not(any(test, feature = "std")))]
    {
        core::array::from_fn(|t| texel_direction(t % INNER, t / INNER))
    }
}

#[inline]
fn depth_weight(cos: f64) -> f64 {
    let c2 = cos * cos;
    let c4 = c2 * c2;
    c4 * c4
}

/// Turns one update's rays into a fresh estimate for every texel:
/// irradiance `π · Σ cos·L / Σ cos` (the cosine-weighted average radiance
/// over the hemisphere around the texel's direction, times π, is exactly
/// the irradiance a surface facing that way receives) and the
/// `cos^`[`DEPTH_SHARPNESS`]-weighted mean distance and squared distance.
pub(super) fn blend_samples(samples: &[Sample], irr: &mut [[f64; 3]], dist: &mut [[f64; 2]]) {
    let dirs = texel_directions();
    for (t, &dir) in dirs.iter().enumerate() {
        let (mut e0, mut e1, mut e2, mut we) = (0.0, 0.0, 0.0, 0.0);
        let (mut d0, mut d1, mut wd) = (0.0, 0.0, 0.0);
        for s in samples {
            let cos = dir.x * s.dir.x + dir.y * s.dir.y + dir.z * s.dir.z;
            if cos <= 0.0 {
                continue;
            }
            e0 += cos * s.radiance[0];
            e1 += cos * s.radiance[1];
            e2 += cos * s.radiance[2];
            we += cos;
            let w = depth_weight(cos);
            let dist_s = s.distance;
            let wd_s = w * dist_s;
            d0 += wd_s;
            d1 += wd_s * dist_s;
            wd += w;
        }
        if let Some(slot) = irr.get_mut(t) {
            *slot = if we > 0.0 {
                let scale = core::f64::consts::PI / we;
                [e0 * scale, e1 * scale, e2 * scale]
            } else {
                [0.0; 3]
            };
        }
        if let Some(slot) = dist.get_mut(t) {
            *slot = if wd > 0.0 {
                let inv = 1.0 / wd;
                [d0 * inv, d1 * inv]
            } else {
                [0.0; 2]
            };
        }
    }
}

/// Averages the seen rotation slots (`mask` bits `0..rotations`) for one
/// probe and blends that mean into `irr` and `dist`, keeping `hysteresis`
/// of the old estimate.
pub(super) fn blend_rotation_mean(
    rot_irr: &[[f64; 3]],
    rot_dist: &[[f64; 2]],
    mask: u8,
    hysteresis: f64,
    irr: &mut [[f64; 3]],
    dist: &mut [[f64; 2]],
) {
    const TEXELS: usize = INNER * INNER;
    let count = mask.count_ones();
    if count == 0 {
        return;
    }
    let rotations = rot_irr.len() / TEXELS;
    let mut mean_irr = [[0.0; 3]; TEXELS];
    let mut mean_dist = [[0.0; 2]; TEXELS];
    for s in 0..rotations {
        if (mask & (1u8 << s)) == 0 {
            continue;
        }
        let slot_base = s * TEXELS;
        for t in 0..TEXELS {
            if let Some(&si) = rot_irr.get(slot_base + t) {
                for c in 0..3 {
                    mean_irr[t][c] += si[c];
                }
            }
            if let Some(&sd) = rot_dist.get(slot_base + t) {
                for c in 0..2 {
                    mean_dist[t][c] += sd[c];
                }
            }
        }
    }
    let inv = 1.0 / f64::from(count);
    let one_minus_h = 1.0 - hysteresis;
    for t in 0..TEXELS {
        if let Some(old) = irr.get_mut(t) {
            let m = mean_irr[t];
            for c in 0..3 {
                old[c] = hysteresis * old[c] + one_minus_h * (m[c] * inv);
            }
        }
        if let Some(od) = dist.get_mut(t) {
            let md = mean_dist[t];
            for c in 0..2 {
                od[c] = hysteresis * od[c] + one_minus_h * (md[c] * inv);
            }
        }
    }
}

impl Probes {
    /// Stores probe `p`'s freshly shaded rotation-`r` estimate in its slot
    /// and blends the mean of all seen rotations into the displayed texels.
    pub(super) fn record_rotation(&mut self, p: usize, r: usize, samples: &[Sample]) {
        const TEXELS: usize = INNER * INNER;
        let slot_base = (p * ROTATIONS + r) * TEXELS;
        if let (Some(ri), Some(rd)) = (
            self.rotation_irradiance
                .get_mut(slot_base..slot_base + TEXELS),
            self.rotation_distance
                .get_mut(slot_base..slot_base + TEXELS),
        ) {
            blend_samples(samples, ri, rd);
        }
        let Some(seen) = self.rotation_seen.get_mut(p) else {
            return;
        };
        let mask = *seen | (1u8 << r);
        *seen = mask;
        let h = if self.updates.get(p).copied().unwrap_or(0) == 0 {
            0.0
        } else {
            self.settings.hysteresis
        };
        let base = p * TEXELS;
        let rot_base = p * ROTATIONS * TEXELS;
        if let (Some(ri), Some(rd), Some(ir), Some(di)) = (
            self.rotation_irradiance
                .get(rot_base..rot_base + ROTATIONS * TEXELS),
            self.rotation_distance
                .get(rot_base..rot_base + ROTATIONS * TEXELS),
            self.irradiance.get_mut(base..base + TEXELS),
            self.distance.get_mut(base..base + TEXELS),
        ) {
            blend_rotation_mean(ri, rd, mask, h, ir, di);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::octahedral::fibonacci_direction;
    use super::*;
    use alloc::vec::Vec;

    fn even(n: usize, radiance: [f64; 3], distance: f64) -> Vec<Sample> {
        (0..n)
            .map(|k| Sample {
                dir: fibonacci_direction(k, n),
                radiance,
                distance,
            })
            .collect()
    }

    /// The white furnace in miniature: if the same radiance L arrives from
    /// every direction, a surface facing any way receives irradiance
    /// E = π·L (the integral of L·cos θ over a hemisphere). Every texel
    /// must say so.
    #[test]
    fn even_radiance_gives_pi_times_radiance() {
        let samples = even(512, [1.0, 0.5, 0.0], 3.0);
        let mut irr = [[0.0; 3]; INNER * INNER];
        let mut dist = [[0.0; 2]; INNER * INNER];
        blend_samples(&samples, &mut irr, &mut dist);
        let pi = core::f64::consts::PI;
        let near = |a: f64, b: f64| simbiguity_math::float::abs(a - b) < 1e-9;
        for (e, d) in irr.iter().zip(&dist) {
            assert!(near(e[0], pi) && near(e[1], pi / 2.0) && e[2] == 0.0);
            // Every surface 3 m away: mean 3, mean square 9, no variance.
            assert!(near(d[0], 3.0) && near(d[1], 9.0));
        }
    }

    /// Light from one side only: the texels facing it are bright and the
    /// texels facing away get nothing, because a ray only counts for
    /// directions within 90° of it.
    #[test]
    fn light_from_one_side_lights_only_that_side() {
        let samples: Vec<Sample> = even(512, [0.0; 3], 1.0)
            .into_iter()
            .map(|mut s| {
                if s.dir.z > 0.0 {
                    s.radiance = [1.0; 3];
                }
                s
            })
            .collect();
        let mut irr = [[0.0; 3]; INNER * INNER];
        let mut dist = [[0.0; 2]; INNER * INNER];
        blend_samples(&samples, &mut irr, &mut dist);
        let up = irr[0..INNER * INNER]
            .iter()
            .enumerate()
            .map(|(t, e)| (texel_direction(t % INNER, t / INNER).z, e[0]));
        for (z, e) in up {
            if z > 0.9 {
                assert!(e > 2.5, "a texel facing the light gets most of π: {e}");
            }
            if z < -0.9 {
                assert!(e < 0.2, "a texel facing away gets almost nothing: {e}");
            }
        }
    }

    /// No rays at all leaves every texel at zero rather than dividing by
    /// zero.
    #[test]
    fn no_samples_gives_zero() {
        let mut irr = [[9.0; 3]; INNER * INNER];
        let mut dist = [[9.0; 2]; INNER * INNER];
        blend_samples(&[], &mut irr, &mut dist);
        assert!(irr.iter().all(|e| *e == [0.0; 3]));
        assert!(dist.iter().all(|d| *d == [0.0; 2]));
    }

    /// The distance map is focused: with near walls on one side and far
    /// ones on the other, a texel facing the near side reports a short
    /// distance, sharpened by `cos^DEPTH_SHARPNESS`.
    #[test]
    fn distance_map_follows_the_nearest_side() {
        let samples: Vec<Sample> = even(512, [0.0; 3], 0.0)
            .into_iter()
            .map(|mut s| {
                s.distance = if s.dir.x > 0.0 { 1.0 } else { 5.0 };
                s
            })
            .collect();
        let mut irr = [[0.0; 3]; INNER * INNER];
        let mut dist = [[0.0; 2]; INNER * INNER];
        blend_samples(&samples, &mut irr, &mut dist);
        for (t, d) in dist.iter().enumerate() {
            let x = texel_direction(t % INNER, t / INNER).x;
            if x > 0.8 {
                assert!(d[0] < 1.5, "near side {}", d[0]);
            }
            if x < -0.8 {
                assert!(d[0] > 4.5, "far side {}", d[0]);
            }
        }
    }

    /// Cached `texel_directions` matches `texel_direction(x, y)` for every
    /// octahedral texel and returns unit vectors.
    #[test]
    fn texel_directions_match_octahedral_grid() {
        let dirs = texel_directions();
        assert_eq!(dirs.len(), INNER * INNER);
        for (t, &d) in dirs.iter().enumerate() {
            let expected = texel_direction(t % INNER, t / INNER);
            assert_eq!(d, expected);
            assert!((d.length() - 1.0).abs() < 1e-12);
        }
    }

    /// `depth_weight` equals `cos^DEPTH_SHARPNESS` across typical and boundary
    /// cosines.
    #[test]
    fn depth_weight_matches_powi_depth_sharpness() {
        for cos in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let expected = simbiguity_math::float::powf(cos, f64::from(DEPTH_SHARPNESS));
            assert!(
                (depth_weight(cos) - expected).abs() < 1e-12,
                "cos={cos}: got {} vs {expected}",
                depth_weight(cos)
            );
        }
    }

    /// With zero hysteresis and all four rotation slots seen,
    /// `blend_rotation_mean` sets each texel to the exact arithmetic mean of
    /// all four slots for both irradiance and distance.
    #[test]
    fn blend_rotation_mean_averages_all_seen_slots_with_zero_hysteresis() {
        const TEXELS: usize = INNER * INNER;
        let mut rot_irr = alloc::vec![[0.0; 3]; 4 * TEXELS];
        let mut rot_dist = alloc::vec![[0.0; 2]; 4 * TEXELS];
        for s in 0..4 {
            let v = (s + 1) as f64;
            for t in 0..TEXELS {
                rot_irr[s * TEXELS + t] = [v, 2.0 * v, 3.0 * v];
                rot_dist[s * TEXELS + t] = [v, v * v];
            }
        }
        let mut irr = [[99.0; 3]; TEXELS];
        let mut dist = [[99.0; 2]; TEXELS];
        blend_rotation_mean(&rot_irr, &rot_dist, 0b1111, 0.0, &mut irr, &mut dist);
        // Mean of 1, 2, 3, 4 is 2.5; mean of 1, 4, 9, 16 is 7.5.
        for t in 0..TEXELS {
            assert!((irr[t][0] - 2.5).abs() < 1e-12);
            assert!((irr[t][1] - 5.0).abs() < 1e-12);
            assert!((irr[t][2] - 7.5).abs() < 1e-12);
            assert!((dist[t][0] - 2.5).abs() < 1e-12);
            assert!((dist[t][1] - 7.5).abs() < 1e-12);
        }
    }

    /// When only a subset of rotations has been seen, `blend_rotation_mean`
    /// ignores unseen slots completely and divides by the seen slot count so
    /// early updates are not diluted by zeroes or stale data.
    #[test]
    fn blend_rotation_mean_skips_unseen_slots_in_partial_mask() {
        const TEXELS: usize = INNER * INNER;
        let mut rot_irr = alloc::vec![[1000.0; 3]; 4 * TEXELS];
        let mut rot_dist = alloc::vec![[1000.0; 2]; 4 * TEXELS];
        for t in 0..TEXELS {
            rot_irr[t] = [2.0, 4.0, 6.0];
            rot_irr[2 * TEXELS + t] = [6.0, 8.0, 10.0];
            rot_dist[t] = [1.0, 2.0];
            rot_dist[2 * TEXELS + t] = [3.0, 6.0];
        }
        let mut irr = [[0.0; 3]; TEXELS];
        let mut dist = [[0.0; 2]; TEXELS];
        blend_rotation_mean(&rot_irr, &rot_dist, 0b0101, 0.0, &mut irr, &mut dist);
        for t in 0..TEXELS {
            assert!((irr[t][0] - 4.0).abs() < 1e-12);
            assert!((irr[t][1] - 6.0).abs() < 1e-12);
            assert!((irr[t][2] - 8.0).abs() < 1e-12);
            assert!((dist[t][0] - 2.0).abs() < 1e-12);
            assert!((dist[t][1] - 4.0).abs() < 1e-12);
        }
    }

    /// Hysteresis blends `h * old + (1 - h) * mean(seen)` so changes fade in
    /// smoothly and repeated calls against fixed rotation slots converge to
    /// the slot mean without oscillating.
    #[test]
    fn blend_rotation_mean_keeps_old_fraction_with_hysteresis() {
        const TEXELS: usize = INNER * INNER;
        let mut rot_irr = alloc::vec![[0.0; 3]; 4 * TEXELS];
        let mut rot_dist = alloc::vec![[0.0; 2]; 4 * TEXELS];
        for s in 0..4 {
            let v = if s % 2 == 0 { 1.0 } else { 3.0 };
            for t in 0..TEXELS {
                rot_irr[s * TEXELS + t] = [v; 3];
                rot_dist[s * TEXELS + t] = [v, v * v];
            }
        }
        let mut irr = [[0.0; 3]; TEXELS];
        let mut dist = [[0.0; 2]; TEXELS];
        blend_rotation_mean(&rot_irr, &rot_dist, 0b1111, 0.6, &mut irr, &mut dist);
        // Mean irr is 2.0, mean dist is [2.0, 5.0]; first step gives 0.4 * mean.
        assert!((irr[0][0] - 0.8).abs() < 1e-12);
        assert!((dist[0][0] - 0.8).abs() < 1e-12);
        assert!((dist[0][1] - 2.0).abs() < 1e-12);
        for _ in 0..60 {
            blend_rotation_mean(&rot_irr, &rot_dist, 0b1111, 0.6, &mut irr, &mut dist);
        }
        assert!((irr[0][0] - 2.0).abs() < 1e-9);
        assert!((dist[0][0] - 2.0).abs() < 1e-9);
        assert!((dist[0][1] - 5.0).abs() < 1e-9);
    }

    /// An empty seen mask (`0`) leaves displayed irradiance and distance
    /// untouched rather than dividing by zero.
    #[test]
    fn blend_rotation_mean_with_empty_mask_leaves_texels_unchanged() {
        const TEXELS: usize = INNER * INNER;
        let rot_irr = alloc::vec![[5.0; 3]; 4 * TEXELS];
        let rot_dist = alloc::vec![[5.0; 2]; 4 * TEXELS];
        let mut irr = [[1.5, 2.5, 3.5]; TEXELS];
        let mut dist = [[4.0, 16.0]; TEXELS];
        blend_rotation_mean(&rot_irr, &rot_dist, 0, 0.6, &mut irr, &mut dist);
        assert_eq!(irr[0], [1.5, 2.5, 3.5]);
        assert_eq!(dist[0], [4.0, 16.0]);
    }
}
