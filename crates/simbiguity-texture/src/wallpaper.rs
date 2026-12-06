//! Damask wallpaper: a mirrored medallion repeated on a diamond lattice.
//!
//! Damask patterns are built from one motif, mirrored left to right, and
//! repeated on a **half-drop**: each column is shifted half a repeat, so
//! the motifs sit on a diamond lattice. Here the tile holds one motif at
//! its centre and a quarter at each corner, which is exactly that lattice.
//!
//! The motif is drawn with **signed distances**: each shape is a function
//! that is positive inside and negative outside, and a `smoothstep` across
//! about one texel turns it into a soft-edged mask, so the edges are
//! anti-aliased without supersampling.

use simbiguity_math::float;

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep, TextureError};

/// Deep green ground, linear RGB.
pub const GROUND: [f64; 3] = [0.03, 0.085, 0.055];
/// Old-gold print, linear RGB.
pub const PRINT: [f64; 3] = [0.42, 0.31, 0.11];

/// How much of motif coverage `0..=1` is at local motif point `(x, y)`
/// (motif centred on the origin, `x` already mirrored to `|x|`), with
/// edges softened over `aa` tile units.
pub fn motif(x: f64, y: f64, aa: f64) -> f64 {
    let soft = |d: f64| smoothstep(-aa, aa, d);
    let r = float::sqrt(x * x + y * y);
    // Angle from straight up (0) to straight down (π).
    let theta = float::atan2(x, y);
    // Medallion: a scalloped oval, taller than wide.
    let outer = 0.15 + 0.03 * float::cos(6.0 * theta) + 0.035 * float::cos(2.0 * theta);
    let medallion = soft(outer - r);
    // A fine cut line just inside its edge, and a ground ring around the rosette.
    let line = soft(0.006 - (r - 0.78 * outer).abs());
    let ring = soft(0.018 - (r - 0.42 * outer).abs());
    // Central rosette: eight petals.
    let rosette = soft(0.045 + 0.015 * float::cos(8.0 * theta) - r);
    // Finials: pointed teardrops above and below.
    let ay = y.abs();
    let t = ((ay - 0.17) / 0.16).clamp(0.0, 1.0);
    let half = 0.032 * float::sin(core::f64::consts::PI * t) * (1.0 - 0.55 * t);
    let finial = if (0.17..=0.33).contains(&ay) {
        soft(half - x)
    } else {
        0.0
    };
    // Side leaves: two tilted ellipses each side.
    let leaf = |cx: f64, cy: f64, ang: f64| {
        let (s, c) = float::sin_cos(ang);
        let (dx, dy) = (x - cx, y - cy);
        let (lx, ly) = (c * dx + s * dy, -s * dx + c * dy);
        let e = float::sqrt((lx / 0.055) * (lx / 0.055) + (ly / 0.02) * (ly / 0.02));
        soft((1.0 - e) * 0.02)
    };
    let leaves = leaf(0.215, 0.045, 0.6).max(leaf(0.215, -0.045, -0.6));
    let body = (medallion * (1.0 - line) * (1.0 - ring)).max(rosette);
    body.max(finial).max(leaves)
}

/// A `size × size` tile of damask wallpaper covering half a metre: gold
/// satin print (smoother, faintly metallic, raised 0.3 mm) on a matte green
/// ground, with paper fibre and a little uneven ageing.
pub fn damask(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let aa = 1.2 / f64::from(size.max(1));
    MaterialMaps::bake(size, 0.5, |u, v| {
        // Nearest motif centre on the diamond lattice: the middle, or a corner.
        let (cx, cy) = (u - 0.5, v - 0.5);
        let (kx, ky) = (u - float::round(u), v - float::round(v));
        let (x, y) = if cx.abs() + cy.abs() <= kx.abs() + ky.abs() {
            (cx, cy)
        } else {
            (kx, ky)
        };
        let m = motif(x.abs(), y, aa);
        let fibre = noise.fbm(u, v, 48, 160, 2, 0.5);
        let age = noise.fbm(u, v, 2, 2, 3, 0.5);
        let base = mix3(GROUND, PRINT, m);
        Sample {
            albedo: scale3(base, (1.0 + 0.05 * fibre) * (1.0 - 0.06 * age)),
            roughness: 0.74 - 0.36 * m + 0.03 * fibre,
            metallic: 0.3 * m,
            height: 0.0003 * m + 0.00003 * fibre,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The centre of the motif is inside the rosette (fully printed), and a
    /// point between medallions is bare ground.
    #[test]
    fn motif_inside_and_outside() {
        assert!((motif(0.0, 0.0, 0.002) - 1.0).abs() < 1e-9);
        assert_eq!(motif(0.4, 0.4, 0.002), 0.0);
    }

    /// The motif's edge is anti-aliased: across the medallion's rim the
    /// coverage passes through values strictly between 0 and 1.
    #[test]
    fn motif_edge_is_soft() {
        let partial = (0..400).any(|i| {
            let m = motif(0.0, 0.17 + f64::from(i) * 0.0001, 0.004);
            m > 0.05 && m < 0.95
        });
        assert!(partial);
    }

    /// Damask is mirrored left to right: the print (metalness, which only
    /// the motif sets) at texel column x matches column size − 1 − x, a
    /// hallmark of the pattern. Colour also carries unmirrored paper fibre,
    /// so the print map is the one to compare.
    #[test]
    fn damask_print_is_mirror_symmetric() {
        let Ok(m) = damask(1, 64) else {
            panic!("bake failed")
        };
        for y in (0..64).step_by(5) {
            for x in 0..32 {
                assert_eq!(
                    m.metal_rough.get(x, y)[2],
                    m.metal_rough.get(63 - x, y)[2],
                    "({x}, {y})"
                );
            }
        }
    }

    /// The gold print is raised, satin and faintly metallic; the green
    /// ground is matte. So the baked tile has both metallic and non-metal
    /// texels, and the centre (printed) texel is smoother than a corner
    /// gap texel.
    #[test]
    fn print_is_smoother_than_ground() {
        let Ok(m) = damask(1, 64) else {
            panic!("bake failed")
        };
        let centre = m.metal_rough.get(32, 32);
        assert!(centre[2] > 0, "printed texel is faintly metallic");
        let ground = m.metal_rough.get(16, 0);
        assert!(centre[1] < ground[1], "{centre:?} vs {ground:?}");
    }
}
