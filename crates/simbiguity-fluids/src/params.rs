//! What you hand the solver: the box, the air, and what disturbs it.
//!
//! [`FluidParams`] fixes the grid and the physical constants once, at
//! construction. [`Emitter`]s keep feeding smoke, heat and motion in every
//! step; [`FluidInput`]s are one-off changes (a stir, a puff) applied at the
//! start of the next step, so they land at a known step and replay exactly.

use crate::error::{finite, non_negative, positive, FluidError};
use crate::grid::Boundaries;
use crate::poisson::Preconditioner;

/// Standard gravity, m/s².
pub const GRAVITY: f64 = 9.81;

/// Kinematic viscosity of air at 20 °C, m²/s.
pub const AIR_VISCOSITY: f64 = 1.5e-5;

/// How velocity, smoke and heat are carried along the flow each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Advection {
    /// First-order semi-Lagrangian advection with a midpoint backtrace:
    /// unconditionally stable and bit-identical to the crate's default, at
    /// the cost of extra numerical dissipation on swirls and sharp edges.
    #[default]
    SemiLagrangian,
    /// Second-order MacCormack advection with the Selle et al. (2008)
    /// min/max limiter: cancels leading interpolation error and falls back
    /// to the semi-Lagrangian sample whenever the correction would create a
    /// new local extremum.
    MacCormack,
}

/// Everything that sets up a fluid simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluidParams {
    /// Cells along x.
    pub nx: usize,
    /// Cells along y (up).
    pub ny: usize,
    /// Cells along z (1 = a 2D simulation).
    pub nz: usize,
    /// Cell size, metres.
    pub cell_size: f64,
    /// The fixed time step, seconds.
    pub dt: f64,
    /// What each side of the box does.
    pub boundaries: Boundaries,
    /// Kinematic viscosity `ν`, m²/s. Air is 1.5e-5, which on a
    /// centimetre grid is far smaller than the blurring advection already
    /// adds, so smoke demos leave it at 0 and skip the solve.
    pub viscosity: f64,
    /// How fast smoke spreads on its own, m²/s.
    pub smoke_diffusion: f64,
    /// The room's temperature, °C. Air at this temperature feels no
    /// buoyancy.
    pub ambient_temperature: f64,
    /// Thermal expansion coefficient `β`, 1/K: how much lighter air gets
    /// per degree. For air, about 1/293.
    pub thermal_expansion: f64,
    /// How heavy smoke is: a smoke density of 1 pulls down with this many
    /// m/s². Soot is heavier than air; steam is lighter (use a negative
    /// value).
    pub smoke_weight: f64,
    /// Gravity, m/s², pointing down −y.
    pub gravity: f64,
    /// How fast hot air cools back to the room, 1/s.
    pub cooling_rate: f64,
    /// How fast smoke thins out (fades from view), 1/s.
    pub smoke_decay: f64,
    /// A steady acceleration on the whole fluid, m/s² (a pressure gradient
    /// driving a pipe, or a draught).
    pub body_force: [f64; 3],
    /// Vorticity confinement strength `ε` (0 = off): puts back the small
    /// swirls that semi-Lagrangian interpolation smooths away.
    pub vorticity: f64,
    /// The pressure solve stops once no cell's divergence exceeds this
    /// (1/s).
    pub pressure_tolerance: f64,
    /// The most conjugate-gradient iterations one solve may take.
    pub max_iterations: u32,
    /// Preconditioner for the pressure solve (`Multigrid` by default).
    pub preconditioner: Preconditioner,
    /// Advection scheme for velocity, smoke and temperature
    /// (`Advection::SemiLagrangian` by default).
    pub advection: Advection,
    /// Seed for the turbulence of emitters.
    pub seed: u64,
}

impl FluidParams {
    /// Still room air in a closed box of `nx × ny × nz` cells, each
    /// `cell_size` metres, stepped every `dt` seconds.
    pub fn air(nx: usize, ny: usize, nz: usize, cell_size: f64, dt: f64) -> FluidParams {
        FluidParams {
            nx,
            ny,
            nz,
            cell_size,
            dt,
            boundaries: Boundaries::closed(),
            viscosity: 0.0,
            smoke_diffusion: 0.0,
            ambient_temperature: 20.0,
            thermal_expansion: 1.0 / 293.0,
            smoke_weight: 0.0,
            gravity: GRAVITY,
            cooling_rate: 0.0,
            smoke_decay: 0.0,
            body_force: [0.0; 3],
            vorticity: 0.0,
            pressure_tolerance: 1e-6,
            max_iterations: 400,
            preconditioner: Preconditioner::Multigrid,
            advection: Advection::SemiLagrangian,
            seed: 1,
        }
    }

    /// Checks every number is physically meaningful: sizes and steps
    /// positive, rates and coefficients not negative, nothing NaN.
    pub fn validate(&self) -> Result<(), FluidError> {
        positive(self.cell_size, "cell size")?;
        positive(self.dt, "time step")?;
        non_negative(self.viscosity, "viscosity")?;
        non_negative(self.smoke_diffusion, "smoke diffusion")?;
        finite(self.ambient_temperature, "ambient temperature")?;
        non_negative(self.thermal_expansion, "thermal expansion")?;
        finite(self.smoke_weight, "smoke weight")?;
        non_negative(self.gravity, "gravity")?;
        non_negative(self.cooling_rate, "cooling rate")?;
        non_negative(self.smoke_decay, "smoke decay")?;
        for f in self.body_force {
            finite(f, "body force")?;
        }
        non_negative(self.vorticity, "vorticity")?;
        positive(self.pressure_tolerance, "pressure tolerance")?;
        if self.max_iterations == 0 {
            return Err(FluidError::InvalidParameter("max iterations"));
        }
        self.boundaries.validate()?;
        Ok(())
    }
}

/// Something that keeps putting smoke, heat and motion into the fluid: a
/// candle wick, a kettle spout, a vent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emitter {
    /// Centre, metres.
    pub centre: [f64; 3],
    /// Radius, metres. Cells whose centres lie within it are fed.
    pub radius: f64,
    /// Smoke added per second (density units/s).
    pub smoke_rate: f64,
    /// The temperature the emitter holds its cells at, °C.
    pub temperature: f64,
    /// The velocity it blows out at, m/s.
    pub velocity: [f64; 3],
    /// Random sideways wobble, m/s: a flickering flame. Drawn from the
    /// simulation's seeded RNG, so it repeats exactly.
    pub jitter: f64,
}

/// A change requested from outside, applied at the start of the next step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FluidInput {
    /// Stir: set the velocity within `radius` of `centre` to `velocity`
    /// (fading to nothing at the edge).
    Push {
        /// Where, metres.
        centre: [f64; 3],
        /// How far, metres.
        radius: f64,
        /// To what, m/s.
        velocity: [f64; 3],
    },
    /// Drop in a puff of smoke (and heat) within `radius` of `centre`.
    Inject {
        /// Where, metres.
        centre: [f64; 3],
        /// How far, metres.
        radius: f64,
        /// Smoke density added.
        smoke: f64,
        /// Temperature to set, °C (`None` leaves it).
        temperature: Option<f64>,
    },
    /// Adds a continuous source.
    AddEmitter(Emitter),
    /// Removes every source.
    ClearEmitters,
    /// Stops everything: still air, no smoke, room temperature.
    Calm,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Room air out of the box: 20 °C, β = 1/293 per kelvin (so 1 K warmer
    /// air is 1/293 lighter), standard gravity, a closed box and no
    /// viscosity. These defaults are what every demo starts from.
    #[test]
    fn air_starts_as_still_room_air() {
        let p = FluidParams::air(4, 5, 6, 0.01, 0.02);
        assert_eq!([p.nx, p.ny, p.nz], [4, 5, 6]);
        assert_eq!(p.ambient_temperature, 20.0);
        assert_eq!(p.thermal_expansion, 1.0 / 293.0);
        assert_eq!(p.gravity, GRAVITY);
        assert_eq!(p.boundaries, Boundaries::closed());
        assert_eq!(p.viscosity, 0.0);
        assert_eq!(p.advection, Advection::SemiLagrangian);
        assert_eq!(Advection::default(), Advection::SemiLagrangian);
        assert!(p.validate().is_ok());
    }

    /// A zero time step or a zero-sized cell would divide by zero inside
    /// the solver, so validation names the bad parameter instead.
    #[test]
    fn validate_rejects_a_zero_step_or_cell() {
        let mut p = FluidParams::air(4, 4, 1, 0.01, 0.0);
        assert_eq!(p.validate(), Err(FluidError::InvalidParameter("time step")));
        p.dt = 0.01;
        p.cell_size = 0.0;
        assert_eq!(p.validate(), Err(FluidError::InvalidParameter("cell size")));
    }

    /// Negative viscosity would make the flow sharpen itself and blow up,
    /// and a NaN body force would poison every cell, so both are refused.
    #[test]
    fn validate_rejects_negative_viscosity_and_nan_forces() {
        let mut p = FluidParams::air(4, 4, 1, 0.01, 0.01);
        p.viscosity = -1.0;
        assert_eq!(p.validate(), Err(FluidError::InvalidParameter("viscosity")));
        p.viscosity = 0.0;
        p.body_force = [0.0, f64::NAN, 0.0];
        assert_eq!(
            p.validate(),
            Err(FluidError::InvalidParameter("body force"))
        );
    }

    /// A solver allowed zero iterations could never improve its guess.
    #[test]
    fn validate_rejects_zero_iterations() {
        let mut p = FluidParams::air(4, 4, 1, 0.01, 0.01);
        p.max_iterations = 0;
        assert_eq!(
            p.validate(),
            Err(FluidError::InvalidParameter("max iterations"))
        );
    }

    /// `FluidParams::validate` checks boundary velocities too: a sliding wall
    /// with a normal component or a non-finite inflow speed is refused before
    /// constructing the solver.
    #[test]
    fn validate_rejects_invalid_sliding_and_inflow_boundaries() {
        use crate::grid::Boundary;

        let mut p = FluidParams::air(4, 4, 1, 0.01, 0.01);
        p.boundaries.y[1] = Boundary::Sliding([1.0, 0.2, 0.0]);
        assert_eq!(
            p.validate(),
            Err(FluidError::InvalidParameter(
                "sliding wall normal velocity must be zero"
            ))
        );

        p.boundaries.y[1] = Boundary::Sliding([1.0, 0.0, 0.0]);
        assert!(p.validate().is_ok());

        p.boundaries.x[0] = Boundary::Inflow(f64::NAN);
        assert_eq!(
            p.validate(),
            Err(FluidError::InvalidParameter("inflow speed"))
        );
    }
}
