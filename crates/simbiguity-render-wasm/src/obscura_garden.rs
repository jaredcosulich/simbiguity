//! The garden outside the camera obscura, and the upside-down picture of
//! it that the hole throws into the room.
//!
//! The garden is drawn procedurally (shapes and a fixed hash, no image
//! file), so it is the same on every machine and costs nothing to ship.

use simbiguity_math::float;
use simbiguity_render::Texture;
use simbiguity_texture::image::srgb8;

/// `tan` of the half-angle across the picture: the hole is drawn
/// throwing a 53° wide view of the garden.
pub const HALF_WIDTH: f64 = 0.5;

/// The garden picture's size, texels.
pub const PICTURE: (u32, u32) = (384, 256);

/// `tan` of the half-angle up and down the picture (same aspect).
pub const HALF_HEIGHT: f64 = HALF_WIDTH * PICTURE.1 as f64 / PICTURE.0 as f64;

/// A small, fixed integer hash to scatter flowers and leaves: the same
/// garden every time, on every machine.
fn hash(x: i64, y: i64) -> f64 {
    let mut h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)) as u64;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f64 / 65_535.0
}

fn garden_f32(gx: f64, gy: f64) -> [f32; 3] {
    let horizon = 0.45;
    let in_range = |v: f64, lo: f32, hi: f32| v >= f64::from(lo) && v <= f64::from(hi);
    // The shed: cream walls, a red roof, a window with glazing bars, a door.
    if in_range(gx, 0.6, 0.82) && in_range(gy, 0.32, 0.52) {
        if in_range(gx, 0.66, 0.72) && in_range(gy, 0.4, 0.47) {
            let bar = float::abs(gx - 0.69) < 0.003 || float::abs(gy - 0.435) < 0.004;
            return if bar {
                [0.8, 0.8, 0.78]
            } else {
                [0.05, 0.08, 0.14]
            };
        }
        if in_range(gx, 0.75, 0.79) && gy <= 0.46 {
            return [0.05, 0.2, 0.08];
        }
        return [0.75, 0.68, 0.5];
    }
    let roof_half = 0.13 * (0.64 - gy) / 0.12;
    if in_range(gy, 0.52, 0.64) && float::abs(gx - 0.71) <= roof_half {
        return [0.55, 0.08, 0.05];
    }
    // The tree: a trunk and a round, speckled crown.
    let (dx, dy) = ((gx - 0.25) * 1.5, gy - 0.66);
    if dx * dx + dy * dy < 0.15 * 0.15 {
        let leaf = hash((gx * 160.0) as i64, (gy * 160.0) as i64) as f32;
        return [0.04 + 0.05 * leaf, 0.12 + 0.18 * leaf, 0.03];
    }
    if float::abs(gx - 0.25) < 0.018 && in_range(gy, 0.3, 0.56) {
        return [0.18, 0.1, 0.05];
    }
    // The picket fence.
    if in_range(gy, 0.22, 0.3) {
        let x = gx / 0.025;
        if x - float::floor(x) < 0.45 || float::abs(gy - 0.25) < 0.006 {
            return [0.85, 0.85, 0.82];
        }
    }
    // The flower bed: red and yellow flowers on dark earth.
    if in_range(gy, 0.06, 0.18) {
        let h = hash((gx * 90.0) as i64, (gy * 90.0) as i64);
        if h > 0.72 {
            return [0.8, 0.05, 0.04];
        }
        if h > 0.5 {
            return [0.85, 0.7, 0.05];
        }
        return [0.06, 0.04, 0.02];
    }
    // Sky and hills.
    let hills = horizon + 0.05 * float::sin(gx * 7.0) + 0.025 * float::sin(gx * 19.0 + 1.0) + 0.02;
    if gy > hills {
        let t = ((gy - horizon) / (1.0 - horizon)).clamp(0.0, 1.0) as f32;
        return [0.75 - 0.35 * t, 0.85 - 0.25 * t, 1.0 - 0.05 * t];
    }
    if gy > horizon - 0.06 {
        return [0.16, 0.26, 0.2];
    }
    // The lawn, with mowing stripes that run away from the eye.
    let s = (gx - 0.5) / (horizon - gy + 0.05);
    let k: f32 = if float::floor(s * 2.5) as i64 % 2 == 0 {
        1.15
    } else {
        0.9
    };
    [0.12 * k, 0.32 * k, 0.07 * k]
}

/// The garden as seen from inside the room looking out through the hole:
/// linear colour (relative luminance, white paint = 1) at `gx` (0 left to
/// 1 right) and `gy` (0 bottom to 1 top). A blue sky, hills, a striped
/// lawn, a tree, a red-roofed shed, a white picket fence and a flower bed:
/// plenty of fine edges for blur to soften.
pub fn garden(gx: f64, gy: f64) -> [f64; 3] {
    garden_f32(gx, gy).map(f64::from)
}

/// The picture the hole throws, as an sRGB texture. A pinhole sends each
/// ray straight on, so light from the garden's top arrives at the bottom
/// of the wall: texel `(u, v)` (projector right and up) is the garden at
/// `(u, 1 − v)`. Each texel is also dimmed by `cos θ` of its angle from
/// the axis: the hole looks smaller from the side, the fourth `cos θ` of
/// the `cos⁴ θ` law that the light's own `cos θ / d²` does not supply.
pub fn picture() -> Texture {
    let (w, h) = PICTURE;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for j in 0..h {
        let v = (f64::from(j) + 0.5) / f64::from(h);
        for i in 0..w {
            let u = (f64::from(i) + 0.5) / f64::from(w);
            let (tx, ty) = ((2.0 * u - 1.0) * HALF_WIDTH, (2.0 * v - 1.0) * HALF_HEIGHT);
            let cos = 1.0 / float::sqrt(1.0 + tx * tx + ty * ty);
            let c = garden_f32(u, 1.0 - v);
            pixels.extend([
                srgb8(f64::from(c[0]) * cos),
                srgb8(f64::from(c[1]) * cos),
                srgb8(f64::from(c[2]) * cos),
                255,
            ]);
        }
    }
    Texture {
        width: w,
        height: h,
        pixels,
        srgb: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The garden has a blue sky above the horizon and green lawn below,
    /// so the picture has something recognisable to turn upside down.
    #[test]
    fn the_garden_has_sky_above_and_lawn_below() {
        let sky = garden(0.5, 0.9);
        let lawn = garden(0.45, 0.35);
        assert!(sky[2] > sky[0], "{sky:?}");
        assert!(lawn[1] > lawn[0] && lawn[1] > lawn[2], "{lawn:?}");
    }

    /// The hole turns the garden upside down: the picture's top row (v =
    /// 1, the wall's top) is the garden's bottom (the flower bed's earth)
    /// and its bottom row is the sky.
    #[test]
    fn the_picture_is_upside_down() {
        let t = picture();
        let (w, h) = (t.width as usize, t.height as usize);
        let px = |i: usize, j: usize| &t.pixels[(j * w + i) * 4..(j * w + i) * 4 + 3];
        let bottom = px(w / 2, 1);
        let top = px(w / 2, h - 2);
        assert!(bottom[2] > 200, "sky at the bottom: {bottom:?}");
        assert!(top[2] < 100, "ground at the top: {top:?}");
    }

    /// The scatter hash is a fixed function: the same cell always gives
    /// the same value, every value lies in 0..=1, and neighbouring cells
    /// differ, so the flowers are scattered but never move.
    #[test]
    fn the_scatter_hash_is_fixed_and_in_range() {
        assert_eq!(hash(3, 7), hash(3, 7));
        assert_ne!(hash(3, 7), hash(4, 7));
        for x in -20..20 {
            for y in -20..20 {
                let h = hash(x, y);
                assert!((0.0..=1.0).contains(&h), "{x},{y}: {h}");
            }
        }
    }

    /// The picture's corners are dimmer than its centre even where the
    /// garden is the same colour: the hole seen from the side is smaller,
    /// one factor of cos θ. A corner at tan = (0.5, 0.33) is dimmed to
    /// 1/√(1 + 0.25 + 0.11) ≈ 0.86.
    #[test]
    fn the_picture_dims_towards_its_corners() {
        let t = picture();
        assert_eq!((t.width, t.height), PICTURE);
        assert_eq!(t.pixels.len(), (PICTURE.0 * PICTURE.1 * 4) as usize);
        // Sky is the same colour all along a row near the garden's top
        // (the picture's bottom row); compare its middle with its end.
        let w = t.width as usize;
        let row = 2usize;
        let mid = t.pixels[(row * w + w / 2) * 4 + 2];
        let edge = t.pixels[(row * w + 1) * 4 + 2];
        assert!(edge < mid, "edge {edge} should be dimmer than middle {mid}");
    }

    /// The picture's opening is the same shape as the picture: the
    /// half-angles keep the 3:2 texture undistorted.
    #[test]
    fn the_projector_keeps_the_picture_s_shape() {
        let aspect = PICTURE.0 as f64 / PICTURE.1 as f64;
        assert!((HALF_WIDTH / HALF_HEIGHT - aspect).abs() < 1e-12);
    }
}
