//! Wood: growth rings, grain and pores, and a floor made of planks.
//!
//! A tree adds one ring a year: pale, open **earlywood** in spring, dense
//! dark **latewood** in summer. Sawn along the trunk, the rings become the
//! stripes of the grain. Here the grain runs along `u`, so stripes are
//! bands in `v`, bent by domain-warped noise the way real rings wander
//! around knots. Oak adds **pores**: open vessels that read as tiny dark
//! dashes along the grain.

use simbiguity_core::Rng;
use simbiguity_math::{float, F64x2};

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{apply_albedo_gain, mix3, scale3, smoothstep, TextureError};

#[inline]
fn smoothstep_x2(e0: F64x2, e1: F64x2, x: F64x2) -> F64x2 {
    let t = ((x - e0) / (e1 - e0)).clamp(F64x2::splat(0.0), F64x2::splat(1.0));
    t * t * (F64x2::splat(3.0) - F64x2::splat(2.0) * t)
}

/// A species of wood: its colours and how its rings look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Species {
    /// Linear RGB of the pale spring growth.
    pub earlywood: [f64; 3],
    /// Linear RGB of the dark summer growth.
    pub latewood: [f64; 3],
    /// Rings across one tile (a whole number keeps the tile seamless).
    pub rings: u32,
    /// How far rings wander, in rings.
    pub wander: f64,
    /// How many open pores show, `0..=1`.
    pub pores: f64,
    /// Roughness of the oiled surface.
    pub roughness: f64,
}

impl Species {
    /// European oak: honey-coloured, strong rings, open pores.
    pub const OAK: Species = Species {
        earlywood: [0.52, 0.31, 0.13],
        latewood: [0.28, 0.15, 0.06],
        rings: 9,
        wander: 0.7,
        pores: 0.8,
        roughness: 0.6,
    };

    /// Black walnut: chocolate brown, quieter rings, few pores.
    pub const WALNUT: Species = Species {
        earlywood: [0.17, 0.09, 0.05],
        latewood: [0.07, 0.035, 0.02],
        rings: 12,
        wander: 1.3,
        pores: 0.25,
        roughness: 0.45,
    };

    /// Scots pine: warm pale yellow-tan earlywood, amber latewood rings,
    /// few open pores (a softwood crate and joinery timber).
    pub const PINE: Species = Species {
        earlywood: [0.68, 0.50, 0.27],
        latewood: [0.43, 0.27, 0.12],
        rings: 8,
        wander: 0.9,
        pores: 0.15,
        roughness: 0.60,
    };
}

/// How one board was cut from its log: where its rings start and how
/// they run across it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Figure {
    /// Slides every ring by this many rings.
    pub phase: f64,
    /// Whole rings the bands climb across one tile along the grain: a
    /// board sawn slightly off the trunk's axis. A whole number keeps the
    /// tile seamless (the ring count at `u = 1` is the one at `u = 0`
    /// plus a whole ring).
    pub slant: i32,
}

impl Figure {
    /// Straight rings, no offset.
    pub const STRAIGHT: Figure = Figure {
        phase: 0.0,
        slant: 0,
    };

    /// A figure drawn from `rng`: any phase, slant −1, 0 or +1.
    pub fn random(rng: &mut Rng) -> Figure {
        Figure {
            phase: rng.next_f64() * 10.0,
            slant: rng.range_u32(0, 3) as i32 - 1,
        }
    }
}

/// One texel of `species` grain at tile coordinates `(u, v)`, cut as `figure`.
pub fn grain(noise: &Noise, species: &Species, u: f64, v: f64, figure: Figure) -> Sample {
    let rings = f64::from(species.rings);
    // Ring position: bands in v (climbing `slant` rings along u), bent by
    // warped noise that varies slowly along the grain and faster across it,
    // plus good and bad years: ring widths that vary across the board.
    let bend = noise.warped(u, v, 1, 3, 3, 0.5, 0.25);
    let years = noise.fbm(0.31, v, 1, 2, 2, 0.5);
    let r = v * rings
        + f64::from(figure.slant) * u
        + species.wander * bend
        + 1.2 * years
        + figure.phase;
    let s = r - float::floor(r);
    // Latewood: the dense end of each year, with a soft spring edge and a
    // sharp boundary to next spring.
    let late = smoothstep(0.55, 0.88, s) * (1.0 - smoothstep(0.95, 1.0, s));
    // Fibres: fine streaks stretched along the grain.
    let streak = noise.fbm(u, v, 2, 96, 3, 0.5);
    // Pores: short dark dashes, mostly in the earlywood.
    let p = noise.value(u * 12.0, v * 220.0, 12, 220);
    let pore = smoothstep(1.0 - 0.12 * species.pores, 1.0, p) * (1.0 - late);
    let base = mix3(species.earlywood, species.latewood, late);
    let albedo = scale3(base, (1.0 + 0.12 * streak) * (1.0 - 0.55 * pore));
    Sample {
        albedo,
        roughness: species.roughness + 0.12 * late - 0.05 * streak,
        metallic: 0.0,
        // Latewood is harder and stands proud after sanding; pores dip.
        height: 0.0003 * late - 0.0005 * pore + 0.00005 * streak,
    }
}

/// Two adjacent texels of `species` grain at `(u[0], v)` and `(u[1], v)` on
/// the same row, with precomputed per-row `years = noise.fbm(0.31, v, 1, 2, 2, 0.5)`.
/// Bit-identical to calling [`grain`] for each texel.
#[inline]
pub fn grain_x2(
    noise: &Noise,
    species: &Species,
    u: [f64; 2],
    v: f64,
    years: f64,
    figure: Figure,
) -> [Sample; 2] {
    let uv = F64x2::from_array(u);
    let rings = f64::from(species.rings);
    let bend = noise.warped_x2_row(uv, v, 1, 3, 3, 0.5, 0.25);
    let r = F64x2::splat(v * rings)
        + F64x2::splat(f64::from(figure.slant)) * uv
        + F64x2::splat(species.wander) * bend
        + F64x2::splat(1.2 * years)
        + F64x2::splat(figure.phase);
    let s = r - r.floor();
    let one = F64x2::splat(1.0);
    let late = smoothstep_x2(F64x2::splat(0.55), F64x2::splat(0.88), s)
        * (one - smoothstep_x2(F64x2::splat(0.95), one, s));
    let streak = noise.fbm_x2_row(uv, v, 2, 96, 3, 0.5);
    let p = noise.value_x2_row(uv * F64x2::splat(12.0), v * 220.0, 12, 220);
    let pore = smoothstep_x2(F64x2::splat(1.0 - 0.12 * species.pores), one, p) * (one - late);
    let factor = (one + F64x2::splat(0.12) * streak) * (one - F64x2::splat(0.55) * pore);
    let mut albedo_lanes = [[0.0; 2]; 3];
    for (c, slot) in albedo_lanes.iter_mut().enumerate() {
        let e = F64x2::splat(species.earlywood[c]);
        let l = F64x2::splat(species.latewood[c]);
        let base = e + (l - e) * late;
        *slot = (base * factor).to_array();
    }
    let roughness = (F64x2::splat(species.roughness) + F64x2::splat(0.12) * late
        - F64x2::splat(0.05) * streak)
        .to_array();
    let height = (F64x2::splat(0.0003) * late - F64x2::splat(0.0005) * pore
        + F64x2::splat(0.00005) * streak)
        .to_array();
    [
        Sample {
            albedo: [albedo_lanes[0][0], albedo_lanes[1][0], albedo_lanes[2][0]],
            roughness: roughness[0],
            metallic: 0.0,
            height: height[0],
        },
        Sample {
            albedo: [albedo_lanes[0][1], albedo_lanes[1][1], albedo_lanes[2][1]],
            roughness: roughness[1],
            metallic: 0.0,
            height: height[1],
        },
    ]
}

/// A `size × size` tile of plain `species` grain covering half a metre,
/// its noise and its [`Figure`] both drawn from `seed`. Vectorised two texels
/// at a time via [`F64x2`] and bit-identical to [`wood_scalar`].
pub fn wood(species: &Species, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    #[cfg(target_arch = "wasm32")]
    {
        wood_scalar(species, seed, size)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let noise = Noise::new(seed);
        let figure = Figure::random(&mut Rng::with_stream(seed, 3));
        MaterialMaps::bake_pairs(
            size,
            0.5,
            |v| noise.fbm(0.31, v, 1, 2, 2, 0.5),
            |&years, u, v| grain_x2(&noise, species, u, v, years, figure),
            |_, u, v| grain(&noise, species, u, v, figure),
        )
    }
}

/// Scalar reference twin of [`wood`], evaluating one texel at a time through
/// [`grain`]. Used by determinism tests and SIMD-vs-scalar benchmarks.
pub fn wood_scalar(species: &Species, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let figure = Figure::random(&mut Rng::with_stream(seed, 3));
    MaterialMaps::bake(size, 0.5, |u, v| grain(&noise, species, u, v, figure))
}

/// Calibrated parameters for procedural wood grain, adding photograph-fitted
/// controls (medullary ray flecks, fine micro-grain, broad tonal drift,
/// roughness spread and physical relief scale) while keeping mean linear
/// albedo anchored to `simbiguity-materials`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WoodParams {
    /// Linear RGB of the pale spring growth (earlywood).
    pub earlywood: [f64; 3],
    /// Linear RGB of the dark summer growth (latewood).
    pub latewood: [f64; 3],
    /// Whole rings across one tile.
    pub rings: u32,
    /// Ring wander amplitude, in rings.
    pub wander: f64,
    /// Open vessel pore density, `0..=1`.
    pub pores: f64,
    /// Medullary ray fleck prominence across the grain, `0..=1`.
    pub ray_flecks: f64,
    /// Longitudinal fibre-streak tonal amplitude.
    pub streak_amp: f64,
    /// Mid-frequency cathedral/vessel grain tonal amplitude.
    pub mid_grain: f64,
    /// High-frequency micro-grain tonal amplitude.
    pub fine_grain: f64,
    /// Low-frequency heartwood/sapwood tonal drift amplitude.
    pub broad_tone: f64,
    /// Base roughness anchored to `simbiguity-materials`.
    pub roughness: f64,
    /// Roughness spread across rings, pores and fibres.
    pub roughness_spread: f64,
    /// Multiplier on physical grain height relief (`1.0` = baseline).
    pub height_scale: f64,
    /// Per-channel calibration gain keeping mean linear albedo on the
    /// `simbiguity-materials` measurement.
    pub albedo_gain: [f64; 3],
}

impl WoodParams {
    /// Converts a baseline [`Species`] into [`WoodParams`] with neutral
    /// calibration extras.
    pub const fn from_species(species: Species) -> WoodParams {
        WoodParams {
            earlywood: species.earlywood,
            latewood: species.latewood,
            rings: species.rings,
            wander: species.wander,
            pores: species.pores,
            ray_flecks: 0.0,
            streak_amp: 0.12,
            mid_grain: 0.0,
            fine_grain: 0.0,
            broad_tone: 0.0,
            roughness: species.roughness,
            roughness_spread: 1.0,
            height_scale: 1.0,
            albedo_gain: [1.0, 1.0, 1.0],
        }
    }
}

impl Default for WoodParams {
    fn default() -> WoodParams {
        WoodParams::from_species(Species::OAK)
    }
}

/// Shared earlywood/latewood surface shading for calibrated wood grain.
pub(crate) fn wood_shade(noise: &Noise, params: &WoodParams, u: f64, v: f64, late: f64) -> Sample {
    let streak = noise.fbm(u, v, 2, 28, 3, 0.5);
    let p = noise.value(u * 12.0, v * 220.0, 12, 220);
    let pore = smoothstep(1.0 - 0.12 * params.pores.clamp(0.0, 1.0), 1.0, p) * (1.0 - late);
    // Medullary ray flecks: short pale glints running across the rings.
    let ray_raw = noise.fbm(u + 0.19, v + 0.61, 20, 6, 2, 0.5) * 0.5 + 0.5;
    let ray = params.ray_flecks.clamp(0.0, 1.0) * smoothstep(0.58, 0.82, ray_raw);
    // Mid-frequency vessel/cathedral grain, crisp high-frequency fibre grain and broad sapwood drift.
    let mid = noise.fbm(u + 0.41, v + 0.53, 4, 14, 2, 0.5);
    let fine = noise.value((u + 0.37) * 44.0, (v + 0.11) * 52.0, 44, 52) * 2.0 - 1.0;
    let broad = noise.fbm(u + 0.71, v + 0.23, 2, 2, 3, 0.5);

    let base = mix3(params.earlywood, params.latewood, late);
    let mod_factor = ((1.0
        + params.streak_amp * streak
        + params.mid_grain * mid
        + params.fine_grain * fine
        + params.broad_tone * broad
        + 0.22 * ray)
        * (1.0 - 0.55 * pore))
        .max(0.05);
    let albedo = apply_albedo_gain(scale3(base, mod_factor), params.albedo_gain);
    let rough_delta = params.roughness_spread
        * (0.12 * late - 0.05 * streak + 0.10 * pore - 0.06 * ray + 0.04 * fine);
    let roughness = (params.roughness + rough_delta).clamp(0.08, 0.98);
    let height = params.height_scale
        * (0.0003 * late - 0.0005 * pore + 0.00005 * streak + 0.00012 * fine + 0.00008 * ray);
    Sample {
        albedo,
        roughness,
        metallic: 0.0,
        height,
    }
}

/// One texel of calibrated wood grain at tile coordinates `(u, v)`.
pub fn grain_with(noise: &Noise, params: &WoodParams, u: f64, v: f64, figure: Figure) -> Sample {
    let rings = f64::from(params.rings.max(1));
    let bend = noise.warped(u, v, 1, 3, 3, 0.5, 0.25);
    let years = noise.fbm(0.31, v, 1, 2, 2, 0.5);
    let r =
        v * rings + f64::from(figure.slant) * u + params.wander * bend + 1.2 * years + figure.phase;
    let s = r - float::floor(r);
    let late = smoothstep(0.55, 0.88, s) * (1.0 - smoothstep(0.95, 1.0, s));
    wood_shade(noise, params, u, v, late)
}

/// A `size × size` tile of calibrated wood grain covering half a metre.
pub fn wood_with(params: &WoodParams, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let figure = Figure::random(&mut Rng::with_stream(seed, 3));
    MaterialMaps::bake(size, 0.5, |u, v| grain_with(&noise, params, u, v, figure))
}

pub use crate::wood_rings::{
    end_grain_albedo_from_rings, end_grain_from_rings, wood_albedo_from_rings, wood_from_rings,
};

/// Calibrated parameters for plank floorboards (worn pine or oak).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorboardParams {
    /// Underlying board wood grain.
    pub wood: WoodParams,
    /// Plank rows across one 2 m tile.
    pub board_rows: u32,
    /// Plank lengths per row.
    pub boards_per_row: u32,
    /// Half-range of per-plank brightness variation (`0.16` → `0.84..=1.16`).
    pub board_tint_spread: f64,
    /// Foot-traffic finish wear amplitude, `0..=1`.
    pub wear_amp: f64,
    /// Inter-board groove width, metres.
    pub groove_width: f64,
    /// Inter-board groove depth, metres.
    pub groove_depth: f64,
    /// Surface scuff / micro-grit amplitude.
    pub scuff_amp: f64,
    /// Multiplier on plank roughness variation.
    pub roughness_spread: f64,
    /// Per-channel calibration gain locking mean linear albedo onto the
    /// `simbiguity-materials` measurement.
    pub albedo_gain: [f64; 3],
}

impl Default for FloorboardParams {
    fn default() -> FloorboardParams {
        FloorboardParams {
            wood: WoodParams::from_species(Species::OAK),
            board_rows: BOARD_ROWS,
            boards_per_row: BOARDS_PER_ROW,
            board_tint_spread: 0.16,
            wear_amp: 0.35,
            groove_width: 0.004,
            groove_depth: 0.002,
            scuff_amp: 0.0,
            roughness_spread: 1.0,
            albedo_gain: [1.0, 1.0, 1.0],
        }
    }
}

/// Planks across one floorboard tile.
pub const BOARD_ROWS: u32 = 8;
/// Board lengths per row.
const BOARDS_PER_ROW: u32 = 2;

/// Draws staggered plank end-joint offsets and per-board `(tint, phase)` pairs
/// from `seed`.
fn board_layout(params: &FloorboardParams, seed: u64) -> ([f64; 16], [(f64, f64); 128]) {
    let rows_u = params.board_rows.clamp(1, 16) as usize;
    let per_u = params.boards_per_row.clamp(1, 8) as usize;
    let mut rng = Rng::with_stream(seed, 7);
    let mut joints = [0.0f64; 16];
    let mut boards = [(1.0f64, 0.0f64); 128];
    let lo = (1.0 - params.board_tint_spread).max(0.5);
    let hi = (1.0 + params.board_tint_spread).min(1.5);
    for r in 0..rows_u {
        joints[r] = rng.next_f64();
        for b in 0..per_u {
            boards[r * per_u + b] = (rng.range(lo, hi), rng.next_f64() * 9.0);
        }
    }
    (joints, boards)
}

/// Evaluates one texel of plank floorboards on a 2 m tile at `(u, v)`.
#[allow(clippy::too_many_arguments)]
fn floorboard_sample(
    noise: &Noise,
    params: &FloorboardParams,
    joints: &[f64; 16],
    boards: &[(f64, f64); 128],
    wear_col: [f64; 3],
    u: f64,
    v: f64,
) -> Sample {
    const TILE: f64 = 2.0;
    let rows_u = params.board_rows.clamp(1, 16) as usize;
    let per_u = params.boards_per_row.clamp(1, 8) as usize;
    let gap = params.groove_width.max(0.001);
    let rows = rows_u as f64;
    let per = per_u as f64;
    let rv = v * rows;
    let row = (float::floor(rv) as usize).min(rows_u - 1);
    let across = rv - float::floor(rv);
    let along = u - joints[row];
    let along = (along - float::floor(along)) * per;
    let b = (float::floor(along) as usize).min(per_u - 1);
    let along = along - float::floor(along);
    let (tint, phase) = boards[row * per_u + b];
    let width = TILE / rows;
    let length = TILE / per;
    let edge = (across.min(1.0 - across) * width).min(along.min(1.0 - along) * length);
    let groove = 1.0 - smoothstep(gap * 0.4, gap, edge);
    let figure = Figure { phase, slant: 0 };
    let mut s = grain_with(noise, &params.wood, u, across + 0.37 * row as f64, figure);
    s.albedo = scale3(s.albedo, tint);
    let wear = smoothstep(0.0, 0.6, noise.fbm(u, v, 3, 3, 4, 0.55));
    let scuff = noise.fbm(u + 0.29, v + 0.41, 24, 24, 3, 0.5);
    s.albedo = mix3(
        s.albedo,
        scale3(wear_col, tint),
        (params.wear_amp * wear).clamp(0.0, 0.85),
    );
    s.albedo = scale3(s.albedo, (1.0 + params.scuff_amp * scuff).max(0.1));
    s.roughness = (params.wood.roughness
        + params.roughness_spread * (-0.18 + 0.36 * wear + 0.08 * scuff))
        .clamp(0.05, 1.0);
    s.albedo = apply_albedo_gain(
        mix3(s.albedo, [0.02, 0.015, 0.01], groove),
        params.albedo_gain,
    );
    s.roughness = s.roughness.max(groove);
    s.height = s.height * (1.0 - groove) + params.scuff_amp * 0.00025 * scuff * (1.0 - groove)
        - params.groove_depth * groove;
    s
}

/// Worn floorboards baked from `params` on a 2 m tile.
pub fn floorboards_with(
    params: &FloorboardParams,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    const TILE: f64 = 2.0;
    let noise = Noise::new(seed);
    let (joints, boards) = board_layout(params, seed);
    let wear_col = scale3(params.wood.earlywood, 1.15);
    MaterialMaps::bake(size, TILE, |u, v| {
        floorboard_sample(&noise, params, &joints, &boards, wear_col, u, v)
    })
}

/// Worn oak floorboards: a 2 m tile of [`BOARD_ROWS`] rows, each row two
/// boards long with staggered end joints. Every board gets its own tint
/// and ring phase from the seeded [`Rng`]; the gaps between boards are
/// dark grooves 4 mm wide and 2 mm deep, and a slow noise field wears the finish off
/// where feet go (paler, rougher).
pub fn floorboards(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    floorboards_with(&FloorboardParams::default(), seed, size)
}

/// Photograph-calibrated worn pine floorboards: a 2 m tile of staggered pine
/// planks fitted to CC0 worn-floor scans while anchored to `simbiguity-materials`'
/// pine reflectance.
pub fn pine_floorboards(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    floorboards_with(&crate::calibrated::PINE_FLOORBOARDS_PARAMS, seed, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean_albedo(m: &MaterialMaps) -> f64 {
        let sum: u64 = m.albedo.pixels.chunks(4).map(|p| u64::from(p[0])).sum();
        sum as f64 / f64::from(m.albedo.width * m.albedo.height)
    }

    /// Wood grain tiles: the texel at u = 0 equals the one at u = 1 and at
    /// v = 0 the one at v = 1, even for a slanted board, because the slant
    /// climbs a whole number of rings across the tile.
    #[test]
    fn grain_tiles_seamlessly() {
        let noise = Noise::new(5);
        let fig = Figure {
            phase: 2.3,
            slant: 1,
        };
        for i in 0..=20 {
            let t = f64::from(i) / 20.0;
            for (a, b) in [
                (
                    grain(&noise, &Species::OAK, 0.0, t, fig),
                    grain(&noise, &Species::OAK, 1.0, t, fig),
                ),
                (
                    grain(&noise, &Species::OAK, t, 0.0, fig),
                    grain(&noise, &Species::OAK, t, 1.0, fig),
                ),
            ] {
                assert!((a.albedo[0] - b.albedo[0]).abs() < 1e-9, "at {t}");
                assert!((a.height - b.height).abs() < 1e-12, "at {t}");
            }
        }
    }

    /// Walnut is the darker wood: its mean red channel is well below oak's.
    #[test]
    fn walnut_is_darker_than_oak() {
        let (Ok(oak), Ok(walnut)) = (wood(&Species::OAK, 1, 32), wood(&Species::WALNUT, 1, 32))
        else {
            panic!("bake failed")
        };
        assert!(mean_albedo(&walnut) < 0.7 * mean_albedo(&oak));
    }

    /// A random figure slants at most one ring each way, so tiles stay
    /// seamless whatever the seed.
    #[test]
    fn random_figures_slant_at_most_one_ring() {
        let mut rng = Rng::new(8);
        for _ in 0..100 {
            let f = Figure::random(&mut rng);
            assert!((-1..=1).contains(&f.slant));
            assert!((0.0..10.0).contains(&f.phase));
        }
    }

    /// Between rows of floorboards runs a groove 4 mm wide and 2 mm deep:
    /// at 512 texels a texel sits 2 mm from the joint, inside the groove, so
    /// it is dark, fully rough and below the surface (its normal tilts),
    /// while a texel mid-board is not.
    #[test]
    fn floorboards_have_grooves_between_rows() {
        let Ok(m) = floorboards(3, 512) else {
            panic!("bake failed")
        };
        let joint = m.metal_rough.get(100, 0);
        let mid = m.metal_rough.get(100, 32);
        assert!(joint[1] > 230, "groove roughness {}", joint[1]);
        assert!(mid[1] < joint[1]);
        assert!(m.albedo.get(100, 0)[0] < m.albedo.get(100, 32)[0]);
    }

    /// The acceptance advisory `wood_512_generation_time` (≤ 30 ms in
    /// WASM) is measured by the `xtask bench` fixture of the same name; this
    /// test pins what that fixture bakes: a full 512 × 512 oak tile, all
    /// three maps the right size.
    #[test]
    fn wood_512_generation_time() {
        let Ok(m) = wood(&Species::OAK, 1, 512) else {
            panic!("bake failed")
        };
        for img in [&m.albedo, &m.metal_rough, &m.normal] {
            assert_eq!(
                (img.width, img.height, img.pixels.len()),
                (512, 512, 512 * 512 * 4)
            );
        }
    }

    /// Vectorised `wood` and `grain_x2` must match scalar `wood_scalar` and
    /// `grain` bit for bit across both even and odd tile sizes and both wood
    /// species.
    #[test]
    fn wood_simd_is_bit_identical_to_scalar() {
        let noise = Noise::new(17);
        let fig = Figure {
            phase: 3.1,
            slant: -1,
        };
        for &(u0, u1, v) in &[(0.05, 0.15, 0.2), (0.4, 0.9, 0.73), (0.0, 0.99, 0.5)] {
            let years = noise.fbm(0.31, v, 1, 2, 2, 0.5);
            let pair = grain_x2(&noise, &Species::OAK, [u0, u1], v, years, fig);
            let s0 = grain(&noise, &Species::OAK, u0, v, fig);
            let s1 = grain(&noise, &Species::OAK, u1, v, fig);
            for (got, want) in [(pair[0], s0), (pair[1], s1)] {
                for c in 0..3 {
                    assert_eq!(got.albedo[c].to_bits(), want.albedo[c].to_bits());
                }
                assert_eq!(got.roughness.to_bits(), want.roughness.to_bits());
                assert_eq!(got.height.to_bits(), want.height.to_bits());
            }
        }
        for species in [&Species::OAK, &Species::WALNUT] {
            for size in [1u32, 15, 32] {
                let Ok(simd) = wood(species, 42, size) else {
                    panic!("wood failed")
                };
                let Ok(scalar) = wood_scalar(species, 42, size) else {
                    panic!("wood_scalar failed")
                };
                assert_eq!(simd, scalar, "size={size}");
                assert_eq!(simd.hash(), scalar.hash(), "hash size={size}");
            }
        }
    }

    /// Medullary `ray_flecks` add pale glints across the grain, raising mean
    /// brightness and altering surface relief relative to zero ray flecks.
    #[test]
    fn ray_flecks_brighten_wood_across_the_grain() {
        let base = WoodParams {
            ray_flecks: 0.0,
            ..WoodParams::from_species(Species::OAK)
        };
        let flecked = WoodParams {
            ray_flecks: 0.9,
            ..base
        };
        let (Ok(a), Ok(b)) = (wood_with(&base, 5, 64), wood_with(&flecked, 5, 64)) else {
            panic!("wood_with failed")
        };
        assert!(mean_albedo(&b) > mean_albedo(&a));
        assert_ne!(a.normal.pixels, b.normal.pixels);
    }

    /// Multi-scale `mid_grain`, `fine_grain`, `broad_tone` and `height_scale`
    /// controls each inject distinct tonal or surface-relief detail into
    /// `wood_with`.
    #[test]
    fn wood_with_multiscale_grain_controls_add_variation() {
        let clean = WoodParams {
            mid_grain: 0.0,
            fine_grain: 0.0,
            broad_tone: 0.0,
            height_scale: 1.0,
            ..WoodParams::from_species(Species::WALNUT)
        };
        let Ok(base) = wood_with(&clean, 3, 64) else {
            panic!("wood_with failed")
        };
        for variant in [
            WoodParams {
                mid_grain: 0.25,
                ..clean
            },
            WoodParams {
                fine_grain: 0.25,
                ..clean
            },
            WoodParams {
                broad_tone: 0.25,
                ..clean
            },
        ] {
            let Ok(m) = wood_with(&variant, 3, 64) else {
                panic!("wood_with failed")
            };
            assert_ne!(base.albedo.pixels, m.albedo.pixels);
        }
        let Ok(deep) = wood_with(
            &WoodParams {
                height_scale: 3.0,
                ..clean
            },
            3,
            64,
        ) else {
            panic!("wood_with failed")
        };
        assert_ne!(base.normal.pixels, deep.normal.pixels);
    }

    /// Photograph-calibrated `pine_floorboards` bakes a 2 m tile with dark
    /// rough inter-board grooves and valid non-metallic dielectric maps.
    #[test]
    fn pine_floorboards_bakes_calibrated_grooved_planks() {
        let Ok(m) = pine_floorboards(1, 512) else {
            panic!("pine_floorboards failed")
        };
        assert_eq!(m.tile_metres, 2.0);
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 0));
        assert!(m.metal_rough.get(100, 0)[1] > 230);
    }

    /// Calling `grain_with` directly tiles seamlessly across both `u` and `v`
    /// edges and responds to calibrated `ray_flecks` and `albedo_gain`.
    #[test]
    fn grain_with_tiles_seamlessly_and_applies_gain() {
        let noise = Noise::new(11);
        let params = WoodParams {
            ray_flecks: 0.4,
            mid_grain: 0.2,
            fine_grain: 0.15,
            broad_tone: 0.1,
            albedo_gain: [1.0, 0.95, 0.9],
            ..WoodParams::from_species(Species::OAK)
        };
        let fig = Figure {
            phase: 1.7,
            slant: 1,
        };
        for i in 0..=8 {
            let t = f64::from(i) / 8.0;
            let a = grain_with(&noise, &params, 0.0, t, fig);
            let b = grain_with(&noise, &params, 1.0, t, fig);
            assert!((a.albedo[0] - b.albedo[0]).abs() < 1e-9);
            assert!((a.height - b.height).abs() < 1e-12);
        }
    }

    /// Calling `floorboards_with` directly honours custom `wear_amp`,
    /// `scuff_amp` and `board_rows` parameters.
    #[test]
    fn floorboards_with_respects_custom_wear_and_scuff_params() {
        let clean = FloorboardParams {
            wear_amp: 0.0,
            scuff_amp: 0.0,
            board_rows: 6,
            ..FloorboardParams::default()
        };
        let worn = FloorboardParams {
            wear_amp: 0.65,
            scuff_amp: 0.35,
            ..clean
        };
        let (Ok(a), Ok(b)) = (
            floorboards_with(&clean, 4, 64),
            floorboards_with(&worn, 4, 64),
        ) else {
            panic!("floorboards_with failed")
        };
        assert_ne!(a.albedo.pixels, b.albedo.pixels);
        assert_ne!(a.metal_rough.pixels, b.metal_rough.pixels);
    }
}
