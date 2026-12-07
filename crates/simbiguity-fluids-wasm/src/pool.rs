//! Liquid water seen from the side, as if through the glass of a narrow
//! tank: a tap filling a basin, a tank emptying through a hole, and a
//! pebble dropped into a still pond.
//!
//! Each scene is a 2D [`Liquid`] (one cell deep) drawn as finished RGBA
//! pixels, like the stirred tank: the water is wherever the smoothed
//! particle density ([`particle_density`]) is at least ½, shaded darker
//! with depth, with a bright line along the surface.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_fluids::{
    particle_density, Drain, FluidError, Liquid, LiquidInput, LiquidParams, Splash, Tap, GRAVITY,
};

/// Cells across.
pub const POOL_NX: usize = 96;
/// Cells up.
pub const POOL_NY: usize = 64;
/// Cell size, metres (a 96 cm × 64 cm tank).
pub const POOL_CELL: f64 = 0.01;
/// The fixed step: 1/240 s keeps the fastest water (about 3 m/s) under a
/// third of a cell per step.
pub const POOL_DT: f64 = 1.0 / 240.0;
/// Screen pixels per cell edge.
pub const POOL_PIXELS_PER_CELL: usize = 6;
/// Numbers in the pool readouts buffer: simulated time (s), water volume
/// (litres per centimetre of tank depth), water level above the floor or
/// hole (m), the jet's speed (m/s), Torricelli's √(2gh) for that level
/// (m/s), the fastest water (m/s).
pub const POOL_READOUT_COUNT: usize = 6;

/// Which scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolKind {
    /// A tap pouring into an empty basin.
    Fill,
    /// A tall tank of water emptying through a hole in its side.
    Drain,
    /// A still pond, with a pebble dropped in.
    Ripple,
}

impl PoolKind {
    /// Scene `0`, `1` or `2`.
    pub fn from_u32(k: u32) -> Option<PoolKind> {
        match k {
            0 => Some(PoolKind::Fill),
            1 => Some(PoolKind::Drain),
            2 => Some(PoolKind::Ripple),
            _ => None,
        }
    }
}

/// Basin walls for the fill scene, metres: the floor's top and the two
/// sides' inner edges and height.
const BASIN_FLOOR: f64 = 0.04;
const BASIN_LEFT: f64 = 0.15;
const BASIN_RIGHT: f64 = 0.81;
const BASIN_TOP: f64 = 0.36;

/// The tank with a hole: the reservoir's floor, the wall's inner face and
/// the hole's height.
const TANK_FLOOR: f64 = 0.20;
const TANK_WALL: f64 = 0.55;
const HOLE: f64 = 0.03;

/// The pond's still depth, metres.
const POND_DEPTH: f64 = 0.22;

/// Seconds between the pond's own pebbles.
const PEBBLE_EVERY: f64 = 3.0;

/// Where the pond's own pebbles land, as fractions of its width, in turn.
const PEBBLE_SPOTS: [f64; 4] = [0.3, 0.7, 0.45, 0.6];

/// Whole fixed steps in `seconds`.
fn float_steps(seconds: f64) -> u64 {
    simbiguity_math::float::round(seconds / POOL_DT) as u64
}

/// A scene: the water and its picture.
pub struct PoolView {
    /// Which scene this is.
    pub kind: PoolKind,
    /// The water.
    pub liquid: Liquid,
    /// RGBA pixels of the last render.
    pub image: Vec<u8>,
    /// Picture width, pixels.
    pub width: usize,
    /// Picture height, pixels.
    pub height: usize,
    /// The readouts, refreshed by [`PoolView::measure`].
    pub readouts: [f64; POOL_READOUT_COUNT],
}

impl PoolView {
    /// Builds scene `kind`.
    pub fn new(kind: PoolKind) -> Result<PoolView, FluidError> {
        let mut params = LiquidParams::water(POOL_NX, POOL_NY, 1, POOL_CELL, POOL_DT);
        params.pressure_tolerance = 1e-5;
        params.max_iterations = 300;
        params.seed = 7 + kind as u64;
        let mut liquid = Liquid::new(params)?;
        let w = POOL_NX as f64 * POOL_CELL;
        let z = [0.0, 1.0];
        match kind {
            PoolKind::Fill => {
                liquid.add_solid_box([0.0, 0.0, z[0]], [w, BASIN_FLOOR, z[1]]);
                for x in [BASIN_LEFT - 0.03, BASIN_RIGHT] {
                    liquid.add_solid_box([x, 0.0, z[0]], [x + 0.03, BASIN_TOP, z[1]]);
                }
                liquid.apply(LiquidInput::AddTap(Tap {
                    centre: [0.32, 0.58, 0.0],
                    radius: 0.012,
                    velocity: [0.0, -0.6, 0.0],
                    rate: 1.2e-4,
                }));
                // Overflow runs off both sides into drains on the floor.
                for (lo, hi) in [(0.0, BASIN_LEFT - 0.03), (BASIN_RIGHT + 0.03, w)] {
                    liquid.apply(LiquidInput::AddDrain(Drain {
                        lo: [lo, 0.0, z[0]],
                        hi: [hi, BASIN_FLOOR + 0.015, z[1]],
                    }));
                }
            }
            PoolKind::Drain => {
                liquid.add_solid_box([0.0, 0.0, z[0]], [TANK_WALL + 0.03, TANK_FLOOR, z[1]]);
                liquid.add_solid_box(
                    [TANK_WALL, TANK_FLOOR + HOLE, z[0]],
                    [TANK_WALL + 0.03, 0.64, z[1]],
                );
                liquid.fill_box([0.0, TANK_FLOOR, z[0]], [TANK_WALL, 0.62, z[1]]);
                liquid.apply(LiquidInput::AddDrain(Drain {
                    lo: [TANK_WALL + 0.03, 0.0, z[0]],
                    hi: [w, 0.02, z[1]],
                }));
            }
            PoolKind::Ripple => {
                liquid.fill_box([0.0, 0.0, z[0]], [w, POND_DEPTH, z[1]]);
            }
        }
        let width = POOL_NX * POOL_PIXELS_PER_CELL;
        let height = POOL_NY * POOL_PIXELS_PER_CELL;
        let mut view = PoolView {
            kind,
            liquid,
            image: vec![0; width * height * 4],
            width,
            height,
            readouts: [0.0; POOL_READOUT_COUNT],
        };
        if kind == PoolKind::Ripple {
            view.drop_pebble(0.5);
        }
        view.measure();
        Ok(view)
    }

    /// Drops a pebble into the water at `fx` (a fraction of the picture's
    /// width): the stone's impact pushes the water within 6 cm of it down
    /// at up to 2.5 m/s, and the surface springs back in ripples.
    pub fn drop_pebble(&mut self, fx: f64) {
        let size = self.liquid.grid().size();
        let x = fx.clamp(0.02, 0.98) * size[0];
        let top = self.surface_at(x);
        self.liquid.apply(LiquidInput::Splash(Splash {
            centre: [x, top, 0.0],
            radius: 0.06,
            velocity: [0.0, -2.5, 0.0],
        }));
    }

    /// The height of the water's surface at `x` (metres), from the water in
    /// that column.
    fn surface_at(&self, x: f64) -> f64 {
        let i = ((x / POOL_CELL) as usize).min(POOL_NX - 1);
        self.liquid.column_depth(i, 0)
    }

    /// Steps `steps` fixed steps.
    pub fn advance(&mut self, steps: u32) {
        for _ in 0..steps {
            self.liquid.advance();
            if self.kind == PoolKind::Ripple {
                // The pond drops a pebble by itself every few seconds, at a
                // fixed cycle of spots, so it is never left still for long.
                let step = self.liquid.fields().steps;
                let every = float_steps(PEBBLE_EVERY);
                if step % every == 0 {
                    let spot = PEBBLE_SPOTS[((step / every) as usize) % PEBBLE_SPOTS.len()];
                    self.drop_pebble(spot);
                }
            }
        }
        self.measure();
    }

    /// Refreshes the readouts.
    pub fn measure(&mut self) {
        let f = self.liquid.fields();
        // A 2D tank is one cell (1 cm) deep: litres per centimetre of depth.
        let litres = self.liquid.volume() * 1000.0;
        let (level, jet) = match self.kind {
            PoolKind::Fill => {
                let cols =
                    ((BASIN_LEFT / POOL_CELL) as usize)..((BASIN_RIGHT / POOL_CELL) as usize);
                let n = cols.len() as f64;
                let depth: f64 = cols.map(|i| self.liquid.column_depth(i, 0)).sum::<f64>() / n;
                (depth, 0.0)
            }
            PoolKind::Drain => {
                let cols = 2..((TANK_WALL / POOL_CELL) as usize - 2);
                let n = cols.len() as f64;
                let depth: f64 = cols.map(|i| self.liquid.column_depth(i, 0)).sum::<f64>() / n;
                // Height of the surface above the middle of the hole.
                let head = (depth - 0.5 * HOLE).max(0.0);
                (head, self.jet_speed())
            }
            PoolKind::Ripple => {
                let mid = POOL_NX / 2;
                (self.liquid.column_depth(mid, 0) - POND_DEPTH, 0.0)
            }
        };
        let torricelli = if self.kind == PoolKind::Drain {
            simbiguity_math::float::sqrt(2.0 * GRAVITY * level)
        } else {
            0.0
        };
        self.readouts = [
            f.time,
            litres,
            level,
            jet,
            torricelli,
            self.liquid.max_speed(),
        ];
    }

    /// How fast the jet leaves the hole: the speed of the fastest tenth of
    /// the water just outside it (the jet's core, away from its edges,
    /// which drag on the hole's sides).
    pub fn jet_speed(&self) -> f64 {
        let x0 = TANK_WALL + 0.04;
        let mut vx: Vec<f64> = self
            .liquid
            .particles()
            .iter()
            .filter(|p| p.position[0] > x0 && p.position[0] < x0 + 0.08)
            .filter(|p| p.position[1] > TANK_FLOOR - 0.08)
            .map(|p| p.velocity[0])
            .collect();
        if vx.len() < 5 {
            return 0.0;
        }
        vx.sort_by(f64::total_cmp);
        vx[vx.len() * 9 / 10]
    }

    /// Draws the scene: pale air, stone-grey solids, water deepening from
    /// sky blue at the surface to deep blue below, and a bright surface line.
    pub fn render(&mut self) {
        let field = particle_density(
            self.liquid.grid(),
            self.liquid.particles(),
            self.liquid.particles_per_cell(),
            2,
            POOL_CELL * 1.8,
        );
        let grid = self.liquid.grid();
        let size = grid.size();
        let px = POOL_CELL / POOL_PIXELS_PER_CELL as f64;
        const AIR_TOP: [f64; 3] = [233.0, 240.0, 246.0];
        const AIR_LOW: [f64; 3] = [246.0, 247.0, 244.0];
        const STONE: [f64; 3] = [120.0, 116.0, 108.0];
        const SHALLOW: [f64; 3] = [120.0, 186.0, 226.0];
        const DEEP: [f64; 3] = [22.0, 78.0, 150.0];
        const FOAM: [f64; 3] = [235.0, 247.0, 255.0];
        const TAP: [f64; 3] = [70.0, 74.0, 82.0];
        let taps = self.liquid.taps().to_vec();
        // Walk each column of pixels from the top down, counting how far
        // below the water's surface we are, so deeper water reads darker.
        for x in 0..self.width {
            let wx = (x as f64 + 0.5) * px;
            let mut depth = 0.0;
            for y in 0..self.height {
                let wy = size[1] - (y as f64 + 0.5) * px;
                let fy = y as f64 / self.height as f64;
                let p = [wx, wy, 0.5 * POOL_CELL];
                let o = (y * self.width + x) * 4;
                let mut colour = lerp3(AIR_TOP, AIR_LOW, fy);
                let solid = grid.cell_at(p).map(|c| grid.is_solid(c)).unwrap_or(true);
                let d = if solid { 0.0 } else { field.sample(p) };
                if d >= 0.5 {
                    depth += px;
                } else if d < 0.25 {
                    // Clear air: the next water below starts a new surface.
                    depth = 0.0;
                }
                if solid {
                    colour = STONE;
                } else {
                    if d >= 0.5 {
                        colour = lerp3(SHALLOW, DEEP, (depth / 0.25).min(1.0));
                        // A bright line along the top surface only.
                        if depth <= 2.0 * px {
                            colour = lerp3(FOAM, colour, depth / (2.0 * px));
                        }
                    } else if d > 0.38 {
                        // A soft edge, so the surface is not jagged.
                        colour = lerp3(colour, SHALLOW, (d - 0.38) / 0.12);
                    }
                }
                for t in &taps {
                    // The spout: a short dark pipe just above where water appears.
                    if (wx - t.centre[0]).abs() < t.radius + 0.008
                        && wy > t.centre[1] + t.radius
                        && wy < size[1]
                    {
                        colour = TAP;
                    }
                }
                for (byte, c) in self.image[o..o + 3].iter_mut().zip(colour) {
                    *byte = c.clamp(0.0, 255.0) as u8;
                }
                self.image[o + 3] = 255;
            }
        }
    }
}

/// The colour a fraction `t` of the way from `a` to `b` (clamped to the
/// two ends).
fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(kind: PoolKind) -> PoolView {
        PoolView::new(kind).expect("the scene builds")
    }

    /// The RGB of pixel `(x, y)` (from the top left).
    fn pixel(v: &PoolView, x: usize, y: usize) -> [u8; 3] {
        let o = (y * v.width + x) * 4;
        [v.image[o], v.image[o + 1], v.image[o + 2]]
    }

    /// Scenes 0, 1 and 2 are the basin, the leaking tank and the pond;
    /// any other number is no scene.
    #[test]
    fn pool_kinds_are_numbered_zero_to_two() {
        assert_eq!(PoolKind::from_u32(0), Some(PoolKind::Fill));
        assert_eq!(PoolKind::from_u32(1), Some(PoolKind::Drain));
        assert_eq!(PoolKind::from_u32(2), Some(PoolKind::Ripple));
        assert_eq!(PoolKind::from_u32(3), None);
    }

    /// The basin starts empty, its tap turning on with the first step, and
    /// after one second it holds what the tap poured: 1.2 × 10⁻⁴ m³/s for
    /// 1 s is 0.12 litres, to within a few particles.
    #[test]
    fn the_basin_fills_at_the_taps_rate() {
        let mut v = scene(PoolKind::Fill);
        assert_eq!(v.readouts[1], 0.0);
        v.advance(240);
        assert_eq!(v.liquid.taps().len(), 1);
        assert!((v.readouts[0] - 1.0).abs() < 1e-9);
        assert!(
            (v.readouts[1] - 0.12).abs() < 0.005,
            "litres {}",
            v.readouts[1]
        );
        assert!(v.readouts[2] > 0.0, "the basin has some depth");
    }

    /// The leaking tank starts about 40 cm above its hole, so Torricelli's
    /// √(2gh) reads about 2.8 m/s. A fifth of a second later the jet is
    /// out and running at close to that speed.
    #[test]
    fn the_tanks_jet_runs_near_torricellis_speed() {
        let mut v = scene(PoolKind::Drain);
        assert!(
            (v.readouts[2] - 0.405).abs() < 0.01,
            "head {}",
            v.readouts[2]
        );
        assert_eq!(v.readouts[3], 0.0, "no jet before the first step");
        assert_eq!(v.jet_speed(), 0.0, "no water outside the hole yet");
        v.advance(48);
        let (jet, torricelli) = (v.readouts[3], v.readouts[4]);
        assert_eq!(v.jet_speed(), jet, "the readout is jet_speed");
        assert!((torricelli - float_sqrt(2.0 * GRAVITY * v.readouts[2])).abs() < 1e-12);
        assert!(
            (jet - torricelli).abs() < 0.2 * torricelli,
            "jet {jet}, √(2gh) {torricelli}"
        );
    }

    /// The pond starts 22 cm deep with a pebble already falling in: after
    /// one step the water under it is moving at metres per second, and the
    /// surface is still 22 cm up away from the splash.
    #[test]
    fn the_pond_starts_with_a_pebble() {
        let mut v = scene(PoolKind::Ripple);
        assert!((v.surface_at(0.05) - POND_DEPTH).abs() < 1e-9);
        v.advance(1);
        assert!(v.readouts[5] > 1.0, "fastest {}", v.readouts[5]);
    }

    /// A pebble lands where it is dropped, clamped to stay inside the
    /// pond, and pushes only the water under it.
    #[test]
    fn a_dropped_pebble_pushes_the_water_where_it_lands() {
        let mut still = scene(PoolKind::Ripple);
        // A fresh pond without the opening pebble.
        still.liquid = Liquid::new(still.liquid.params().clone()).expect("valid");
        still.liquid.fill_box([0.0; 3], [0.96, POND_DEPTH, 1.0]);
        still.drop_pebble(2.0);
        still.advance(1);
        let moving: Vec<f64> = still
            .liquid
            .particles()
            .iter()
            .filter(|p| p.velocity[1] < -0.5)
            .map(|p| p.position[0])
            .collect();
        assert!(!moving.is_empty());
        assert!(
            moving.iter().all(|x| *x > 0.96 * 0.98 - 0.1),
            "pushed at the clamped spot"
        );
    }

    /// The pond drops its own pebbles every 3 s (720 steps), cycling
    /// through four fixed spots so a replay is identical.
    #[test]
    fn the_ponds_own_pebbles_are_on_a_fixed_clock() {
        assert_eq!(float_steps(PEBBLE_EVERY), 720);
        assert_eq!(PEBBLE_SPOTS.len(), 4);
    }

    /// The picture: every pixel opaque; the stone floor of the basin grey,
    /// deep pond water bluer than it is red, and the air above pale.
    #[test]
    fn render_draws_stone_water_and_air() {
        let mut basin = scene(PoolKind::Fill);
        basin.render();
        assert!(basin.image.chunks(4).all(|p| p[3] == 255));
        assert_eq!(
            pixel(&basin, basin.width / 2, basin.height - 2),
            [120, 116, 108]
        );
        let mut pond = scene(PoolKind::Ripple);
        pond.render();
        let deep = pixel(&pond, 20, pond.height - 4);
        assert!(deep[2] > deep[0] + 50, "deep water is blue: {deep:?}");
        let air = pixel(&pond, 20, 4);
        assert!(air.iter().all(|c| *c > 220), "air is pale: {air:?}");
    }

    /// Colour blending: halfway from black to white is mid-grey, and
    /// fractions past either end stay at that end.
    #[test]
    fn lerp3_blends_and_clamps() {
        let (black, white) = ([0.0; 3], [255.0; 3]);
        assert_eq!(lerp3(black, white, 0.5), [127.5; 3]);
        assert_eq!(lerp3(black, white, 2.0), white);
        assert_eq!(lerp3(black, white, -1.0), black);
    }

    fn float_sqrt(x: f64) -> f64 {
        simbiguity_math::float::sqrt(x)
    }
}
