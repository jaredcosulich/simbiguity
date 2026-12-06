//! Wood: growth rings, grain and pores, and a floor made of planks.
//!
//! A tree adds one ring a year: pale, open **earlywood** in spring, dense
//! dark **latewood** in summer. Sawn along the trunk, the rings become the
//! stripes of the grain. Here the grain runs along `u`, so stripes are
//! bands in `v`, bent by domain-warped noise the way real rings wander
//! around knots. Oak adds **pores**: open vessels that read as tiny dark
//! dashes along the grain.

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep, TextureError};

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

/// A `size × size` tile of plain `species` grain covering half a metre,
/// its noise and its [`Figure`] both drawn from `seed`.
pub fn wood(species: &Species, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let figure = Figure::random(&mut Rng::with_stream(seed, 3));
    MaterialMaps::bake(size, 0.5, |u, v| grain(&noise, species, u, v, figure))
}

/// Planks across one floorboard tile.
pub const BOARD_ROWS: u32 = 8;
/// Board lengths per row.
const BOARDS_PER_ROW: u32 = 2;

/// Worn oak floorboards: a 2 m tile of [`BOARD_ROWS`] rows, each row two
/// boards long with staggered end joints. Every board gets its own tint
/// and ring phase from the seeded [`Rng`]; the gaps between boards are
/// dark grooves 4 mm wide and 2 mm deep, and a slow noise field wears the finish off
/// where feet go (paler, rougher).
pub fn floorboards(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    const TILE: f64 = 2.0;
    const GAP: f64 = 0.004;
    let noise = Noise::new(seed);
    let mut rng = Rng::with_stream(seed, 7);
    let mut joints = [0.0f64; BOARD_ROWS as usize];
    let mut boards = [(0.0f64, 0.0f64); (BOARD_ROWS * BOARDS_PER_ROW) as usize];
    for (r, j) in joints.iter_mut().enumerate() {
        *j = rng.next_f64();
        for b in 0..BOARDS_PER_ROW as usize {
            boards[r * BOARDS_PER_ROW as usize + b] = (rng.range(0.82, 1.15), rng.next_f64() * 9.0);
        }
    }
    let species = Species::OAK;
    let rows = f64::from(BOARD_ROWS);
    let per = f64::from(BOARDS_PER_ROW);
    MaterialMaps::bake(size, TILE, |u, v| {
        let rv = v * rows;
        let row = (float::floor(rv) as usize).min(BOARD_ROWS as usize - 1);
        let across = rv - float::floor(rv);
        let along = u - joints[row];
        let along = (along - float::floor(along)) * per;
        let b = (float::floor(along) as usize).min(BOARDS_PER_ROW as usize - 1);
        let along = along - float::floor(along);
        let (tint, phase) = boards[row * BOARDS_PER_ROW as usize + b];
        // Distance to the nearest edge of this board, metres.
        let width = TILE / rows;
        let length = TILE / per;
        let edge = (across.min(1.0 - across) * width).min(along.min(1.0 - along) * length);
        let groove = 1.0 - smoothstep(GAP * 0.4, GAP, edge);
        // Each board is cut from its own log: its own stretch of the noise
        // (offset per row) and its own ring phase.
        let figure = Figure { phase, slant: 0 };
        let mut s = grain(&noise, &species, u, across + 0.37 * row as f64, figure);
        s.albedo = scale3(s.albedo, tint);
        let wear = smoothstep(0.0, 0.6, noise.fbm(u, v, 3, 3, 4, 0.55));
        s.albedo = mix3(s.albedo, scale3([0.62, 0.52, 0.40], tint), 0.35 * wear);
        s.roughness = (s.roughness - 0.25 + 0.4 * wear).clamp(0.05, 1.0);
        s.albedo = mix3(s.albedo, [0.02, 0.015, 0.01], groove);
        s.roughness = s.roughness.max(groove);
        s.height = s.height * (1.0 - groove) - 0.002 * groove;
        s
    })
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
}
