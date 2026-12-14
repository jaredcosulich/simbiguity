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
use crate::{apply_albedo_gain, mix3, scale3, smoothstep, TextureError};

/// Deep green ground, linear RGB.
pub const GROUND: [f64; 3] = [0.03, 0.085, 0.055];
/// Old-gold print, linear RGB.
pub const PRINT: [f64; 3] = [0.42, 0.31, 0.11];

/// Calibrated parameters for 1920s damask wallpaper, adding photograph-fitted
/// paper fibre, mid-scale ink mottling, ageing and embossed relief controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallpaperParams {
    /// Deep ground paper colour, linear RGB.
    pub ground: [f64; 3],
    /// Raised satin print colour, linear RGB.
    pub print: [f64; 3],
    /// Number of damask medallion repeats per 0.5 m tile (odd integers keep a
    /// medallion centred at `(0.5, 0.5)` and mirror-symmetric across `x = 0.5`).
    pub motif_repeat: u32,
    /// Fine paper fibre tonal amplitude.
    pub fibre_amp: f64,
    /// Broad uneven ageing tonal amplitude.
    pub age_amp: f64,
    /// Mid-scale ink and paper mottling amplitude.
    pub mottle_amp: f64,
    /// Matte paper ground roughness.
    pub ground_roughness: f64,
    /// Satin gold print roughness.
    pub print_roughness: f64,
    /// Roughness variation across paper fibre and mottling.
    pub roughness_spread: f64,
    /// Embossed print height, metres.
    pub relief_height: f64,
    /// Paper fibre micro-height, metres.
    pub paper_height: f64,
    /// Per-channel calibration gain.
    pub albedo_gain: [f64; 3],
}

impl Default for WallpaperParams {
    fn default() -> WallpaperParams {
        WallpaperParams {
            ground: GROUND,
            print: PRINT,
            motif_repeat: 1,
            fibre_amp: 0.05,
            age_amp: 0.06,
            mottle_amp: 0.04,
            ground_roughness: 0.74,
            print_roughness: 0.38,
            roughness_spread: 0.04,
            relief_height: 0.0003,
            paper_height: 0.00003,
            albedo_gain: [1.0, 1.0, 1.0],
        }
    }
}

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

/// Evaluates one texel of damask wallpaper at `(u, v)`.
fn damask_sample(
    noise: &Noise,
    params: &WallpaperParams,
    rep: f64,
    aa: f64,
    u: f64,
    v: f64,
) -> Sample {
    let ru = u * rep - float::floor(u * rep);
    let rv = v * rep - float::floor(v * rep);
    // Nearest motif centre on the diamond lattice: the middle, or a corner.
    let (cx, cy) = (ru - 0.5, rv - 0.5);
    let (kx, ky) = (ru - float::round(ru), rv - float::round(rv));
    let (x, y) = if cx.abs() + cy.abs() <= kx.abs() + ky.abs() {
        (cx, cy)
    } else {
        (kx, ky)
    };
    let m = motif(x.abs(), y, aa);
    let fibre = noise.fbm(u, v, 48, 160, 2, 0.5);
    let mottle = noise.fbm(u + 0.27, v + 0.43, 10, 10, 3, 0.5);
    let age = noise.fbm(u, v, 2, 2, 3, 0.5);
    let base = mix3(params.ground, params.print, m);
    let toned = scale3(
        base,
        ((1.0 + params.fibre_amp * fibre + params.mottle_amp * mottle)
            * (1.0 - params.age_amp * age))
            .max(0.1),
    );
    let base_r = params.ground_roughness + (params.print_roughness - params.ground_roughness) * m;
    Sample {
        albedo: apply_albedo_gain(toned, params.albedo_gain),
        roughness: (base_r + params.roughness_spread * (fibre + 0.5 * mottle)).clamp(0.15, 0.98),
        metallic: 0.3 * m,
        height: params.relief_height * m
            + params.paper_height * fibre
            + 0.4 * params.paper_height * mottle,
    }
}

/// A `size × size` tile of damask wallpaper covering half a metre, baked from
/// `params`.
pub fn damask_with(
    params: &WallpaperParams,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let rep = f64::from(params.motif_repeat.max(1));
    let aa = (1.2 * rep) / f64::from(size.max(1));
    MaterialMaps::bake(size, 0.5, |u, v| {
        damask_sample(&noise, params, rep, aa, u, v)
    })
}

/// A `size × size` tile of photograph-calibrated damask wallpaper covering
/// half a metre: gold satin print (smoother, faintly metallic, raised) on a
/// matte green ground, with paper fibre and uneven ageing.
pub fn damask(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    damask_with(&crate::calibrated::DAMASK_PARAMS, seed, size)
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

    /// Odd `motif_repeat` values tile the damask medallion at higher spatial
    /// frequency while preserving left-to-right mirror symmetry, and
    /// `mottle_amp` controls mid-scale ink variation.
    #[test]
    fn wallpaper_motif_repeat_and_mottle_amp_work() {
        let p1 = WallpaperParams {
            motif_repeat: 1,
            mottle_amp: 0.0,
            ..WallpaperParams::default()
        };
        let p3 = WallpaperParams {
            motif_repeat: 3,
            mottle_amp: 0.4,
            ..p1
        };
        let (Ok(m1), Ok(m3)) = (damask_with(&p1, 2, 64), damask_with(&p3, 2, 64)) else {
            panic!("damask_with failed")
        };
        assert_ne!(m1.metal_rough.pixels, m3.metal_rough.pixels);
        assert_ne!(m1.albedo.pixels, m3.albedo.pixels);
        for x in 0..32 {
            assert_eq!(
                m3.metal_rough.get(x, 12)[2],
                m3.metal_rough.get(63 - x, 12)[2]
            );
        }
    }
}
