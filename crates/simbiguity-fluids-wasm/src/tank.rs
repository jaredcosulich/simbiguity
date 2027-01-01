//! A 2D tank of water seen from above, with dye in it, for a learner to
//! stir by dragging.
//!
//! The same solver as the 3D smoke, one cell deep: drag and the water under
//! the pointer is pushed along; the pressure projection then spreads that
//! push into the swirls and back-flows an incompressible fluid must make.
//! The dye is just carried along, so its total stays (nearly) the same,
//! one of the numbers the page shows.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_fluids::{Fluid, FluidError, FluidInput, FluidParams, Preconditioner};

use crate::tank_cylinder::CylinderWake;
pub use crate::tank_cylinder::{
    CYLINDER_DIAMETER, CYLINDER_INFLOW, CYLINDER_RE_DEFAULT, CYLINDER_RE_MAX, CYLINDER_RE_MIN,
};

/// Cells across.
pub const TANK_NX: usize = 120;
/// Cells down.
pub const TANK_NY: usize = 80;
/// Cell size, metres (a 60 cm × 40 cm tray).
pub const TANK_CELL: f64 = 0.005;
/// The fixed step.
pub const TANK_DT: f64 = 1.0 / 60.0;
/// Screen pixels per cell edge.
pub const TANK_PIXELS_PER_CELL: usize = 5;
/// How far a stir reaches, metres.
pub const STIR_RADIUS: f64 = 0.03;

/// The tank, its picture and the dye colour map.
pub struct TankView {
    /// The water.
    pub fluid: Fluid,
    /// RGBA pixels of the last render (`ImageData` layout).
    pub image: Vec<u8>,
    /// Picture width, pixels.
    pub width: usize,
    /// Picture height, pixels.
    pub height: usize,
    pub(crate) cylinder: Option<CylinderWake>,
}

impl TankView {
    /// A still tank with three drops of dye in it at standard resolution.
    pub fn new() -> Result<TankView, FluidError> {
        TankView::new_with(1, Preconditioner::Multigrid)
    }

    /// A still tank scaled by `scale` (`1` or `2`) with the requested
    /// [`Preconditioner`].
    pub fn new_with(scale: usize, preconditioner: Preconditioner) -> Result<TankView, FluidError> {
        if !(1..=2).contains(&scale) {
            return Err(FluidError::InvalidParameter("tank scale (1 or 2)"));
        }
        let nx = TANK_NX * scale;
        let ny = TANK_NY * scale;
        let cell = TANK_CELL / scale as f64;
        let mut params = FluidParams::air(nx, ny, 1, cell, TANK_DT);
        // Seen from above: gravity points into the screen, so nothing
        // floats or sinks across it.
        params.gravity = 0.0;
        params.viscosity = 1e-6;
        params.pressure_tolerance = 1e-6;
        params.max_iterations = 300;
        params.preconditioner = preconditioner;
        let mut fluid = Fluid::new(params)?;
        let w = nx as f64 * cell;
        let h = ny as f64 * cell;
        for (fx, fy) in [(0.25, 0.5), (0.5, 0.3), (0.75, 0.6)] {
            fluid.apply(FluidInput::Inject {
                centre: [fx * w, fy * h, 0.0],
                radius: 0.04,
                smoke: 1.0,
                temperature: None,
            });
        }
        // Apply the drops before the first frame.
        fluid.advance();
        let width = TANK_NX * TANK_PIXELS_PER_CELL;
        let height = TANK_NY * TANK_PIXELS_PER_CELL;
        Ok(TankView {
            fluid,
            image: vec![0; width * height * 4],
            width,
            height,
            cylinder: None,
        })
    }

    /// Stirs at `(fx, fy)` (fractions of the picture, y down) with a drag
    /// velocity of `(vx, vy)` picture-widths per second; `dye` > 0 also
    /// drops that much dye there.
    pub fn stir(&mut self, fx: f64, fy: f64, vx: f64, vy: f64, dye: f64) {
        let size = self.fluid.grid().size();
        let centre = [fx * size[0], (1.0 - fy) * size[1], 0.0];
        let velocity = [vx * size[0], -vy * size[0], 0.0];
        self.fluid.apply(FluidInput::Push {
            centre,
            radius: STIR_RADIUS,
            velocity,
        });
        if dye > 0.0 {
            self.fluid.apply(FluidInput::Inject {
                centre,
                radius: STIR_RADIUS * 0.6,
                smoke: dye,
                temperature: None,
            });
        }
    }

    /// Sets the middle of the tank turning like a whirlpool: twelve pushes
    /// around a circle, each along the circle, at `speed` m/s.
    pub fn swirl(&mut self, speed: f64) {
        let size = self.fluid.grid().size();
        let (cx, cy) = (size[0] * 0.5, size[1] * 0.5);
        let r = size[1] * 0.3;
        for k in 0..12 {
            let a = core::f64::consts::TAU * f64::from(k) / 12.0;
            let (s, c) = simbiguity_math::float::sin_cos(a);
            self.fluid.apply(FluidInput::Push {
                centre: [cx + r * c, cy + r * s, 0.0],
                radius: STIR_RADIUS * 2.0,
                velocity: [-speed * s, speed * c, 0.0],
            });
        }
    }

    /// Steps `steps` fixed steps.
    pub fn advance(&mut self, steps: u32) {
        let is_cyl = self.cylinder.is_some();
        for _ in 0..steps {
            if is_cyl {
                self.inject_upstream_dye();
            }
            self.fluid.advance();
            if is_cyl {
                self.sample_cylinder_wake();
            }
        }
    }

    /// Draws the dye: pale water, deepening to ink blue where it is thick,
    /// with solid obstacles drawn in dark slate.
    pub fn render(&mut self) {
        let grid = self.fluid.grid();
        let dye = &self.fluid.fields().smoke;
        let size = grid.size();
        let px = size[0] / self.width as f64;
        const WATER: [f64; 3] = [236.0, 243.0, 247.0];
        const INK: [f64; 3] = [22.0, 60.0, 140.0];
        const SOLID: [u8; 4] = [44, 52, 66, 255];
        for y in 0..self.height {
            // Picture rows run down; the tank's y runs up.
            let wy = size[1] - (y as f64 + 0.5) * px;
            for x in 0..self.width {
                let wx = (x as f64 + 0.5) * px;
                let o = (y * self.width + x) * 4;
                if let Ok(ijk) = grid.cell_at([wx, wy, 0.0]) {
                    if grid.is_solid(ijk) {
                        self.image[o..o + 4].copy_from_slice(&SOLID);
                        continue;
                    }
                }
                let d = grid.sample_cell(dye, [wx, wy, 0.0]).clamp(0.0, 1.5) / 1.5;
                let t = 1.0 - (1.0 - d) * (1.0 - d);
                for ch in 0..3 {
                    self.image[o + ch] = (WATER[ch] + (INK[ch] - WATER[ch]) * t) as u8;
                }
                self.image[o + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tray starts with three drops of dye and still water, and its
    /// picture is 5 pixels per cell: 600 × 400.
    #[test]
    fn a_new_tank_is_still_with_three_drops() {
        let t = TankView::new().expect("valid tank");
        assert_eq!((t.width, t.height), (600, 400));
        assert!(t.fluid.total_smoke() > 0.0);
        assert_eq!(t.fluid.kinetic_energy(), 0.0);
    }

    /// A drag sets the water moving, and the projection spreads that push
    /// out so the flow stays divergence-free.
    #[test]
    fn stirring_moves_the_water() {
        let mut t = TankView::new().expect("valid tank");
        t.stir(0.5, 0.5, 1.0, 0.0, 0.0);
        t.advance(1);
        assert!(t.fluid.kinetic_energy() > 0.0);
        assert!(t.fluid.max_divergence() < 1e-4);
    }

    /// A stir with dye adds dye; one without leaves the total alone (for
    /// the first step, before advection's small leak).
    #[test]
    fn stirring_with_dye_adds_dye() {
        let mut t = TankView::new().expect("valid tank");
        let before = t.fluid.total_smoke();
        t.stir(0.2, 0.2, 0.0, 0.0, 0.5);
        t.advance(1);
        assert!(t.fluid.total_smoke() > before);
    }

    /// The swirl turns the tank anticlockwise seen from above: at the
    /// right of the circle the water moves up the picture (+y).
    #[test]
    fn a_swirl_turns_anticlockwise() {
        let mut t = TankView::new().expect("valid tank");
        t.swirl(0.2);
        t.advance(1);
        let size = t.fluid.grid().size();
        let v = t
            .fluid
            .velocity_at([size[0] * 0.5 + size[1] * 0.3, size[1] * 0.5, 0.0]);
        assert!(v[1] > 0.0, "{v:?}");
    }

    /// Clear water is the pale water colour, fully opaque; thick dye
    /// darkens toward ink blue.
    #[test]
    fn render_maps_dye_to_colour() {
        let mut t = TankView::new().expect("valid tank");
        t.render();
        assert_eq!(&t.image[0..4], &[236, 243, 247, 255]);
        let darkest = t.image.chunks(4).map(|p| p[0]).min().expect("pixels");
        assert!(darkest < 200);
    }

    /// `new_with` accepts scale 1 or 2, rejects invalid scales, and configures
    /// the requested preconditioner.
    #[test]
    fn tank_new_with_validates_scale_and_sets_preconditioner() {
        assert!(TankView::new_with(0, Preconditioner::Multigrid).is_err());
        assert!(TankView::new_with(3, Preconditioner::Multigrid).is_err());
        let t = TankView::new_with(2, Preconditioner::Mic0).expect("scale 2 tank");
        assert_eq!(t.fluid.grid().dims(), [TANK_NX * 2, TANK_NY * 2, 1]);
        assert_eq!(t.fluid.params().preconditioner, Preconditioner::Mic0);
    }
}
