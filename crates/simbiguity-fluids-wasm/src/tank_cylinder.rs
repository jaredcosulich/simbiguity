//! Cylinder-wake preset (`Re = 40..=150`) and live Strouhal-number tracker
//! for [`crate::tank::TankView`].

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_fluids::wake::{
    effective_diameter, pressure_and_shear_force, strouhal, williamson_strouhal,
};
use simbiguity_fluids::{
    Advection, Boundaries, Boundary, Fluid, FluidError, FluidInput, FluidParams, Preconditioner,
};

use crate::tank::{TankView, TANK_NX, TANK_NY, TANK_PIXELS_PER_CELL};

/// Minimum Reynolds number supported by the Cylinder wake tank preset.
pub const CYLINDER_RE_MIN: f64 = 40.0;
/// Maximum Reynolds number supported by the Cylinder wake tank preset.
pub const CYLINDER_RE_MAX: f64 = 150.0;
/// Default Reynolds number for the Cylinder wake tank preset.
pub const CYLINDER_RE_DEFAULT: f64 = 100.0;
/// Free-stream inflow speed for the Cylinder wake tank preset, m/s.
pub const CYLINDER_INFLOW: f64 = 0.25;
/// Nominal cylinder diameter in the 60 cm × 40 cm tank, metres (10 cells at standard scale).
pub const CYLINDER_DIAMETER: f64 = 0.05;
/// Laminar vortex-shedding onset Reynolds number below which the wake stays steady.
const SHEDDING_ONSET_RE: f64 = 47.0;
/// Grid cells across for the interactive Cylinder wake preset (4 multigrid levels, ~3× faster than 120×80).
const CYLINDER_NX: usize = 72;
/// Grid cells down for the interactive Cylinder wake preset (matches the 3:2 tank canvas).
const CYLINDER_NY: usize = 48;
/// Cell size for the interactive Cylinder wake preset, metres (same 60 cm × 40 cm tray).
const CYLINDER_CELL: f64 = 0.60 / CYLINDER_NX as f64;
/// Rolling window of upward lift zero crossings used to estimate live Strouhal number.
const MAX_STORED_CROSSINGS: usize = 8;

/// Live cylinder-wake state and Strouhal tracker for a [`TankView`] constructed
/// via [`TankView::cylinder_wake`].
pub(crate) struct CylinderWake {
    pub(crate) reynolds: f64,
    pub(crate) u_inf: f64,
    pub(crate) d_eff: f64,
    pub(crate) centre: [f64; 2],
    pub(crate) settle_time: f64,
    pub(crate) prev_time: f64,
    pub(crate) prev_cl: f64,
    pub(crate) has_prev: bool,
    pub(crate) peak_cl: f64,
    pub(crate) crossings: Vec<f64>,
    pub(crate) measured_strouhal: f64,
}

impl TankView {
    /// A 2D channel tank with a circular cylinder obstacle, uniform inflow on
    /// the left, open outlet on the right, periodic sides, upstream dye
    /// streaklines, and live Strouhal-number tracking at Reynolds number `re`
    /// (`40..=150`).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn cylinder_wake(
        re: f64,
        scale: usize,
        preconditioner: Preconditioner,
    ) -> Result<TankView, FluidError> {
        if !(1..=2).contains(&scale) {
            return Err(FluidError::InvalidParameter("tank scale (1 or 2)"));
        }
        if !(re.is_finite() && (CYLINDER_RE_MIN..=CYLINDER_RE_MAX).contains(&re)) {
            return Err(FluidError::InvalidParameter("reynolds number (40 to 150)"));
        }
        let nx = CYLINDER_NX * scale;
        let ny = CYLINDER_NY * scale;
        let cell = CYLINDER_CELL / scale as f64;
        let dt = 0.8 * cell / CYLINDER_INFLOW;
        let mut params = FluidParams::air(nx, ny, 1, cell, dt);
        params.boundaries = Boundaries {
            x: [Boundary::Inflow(CYLINDER_INFLOW), Boundary::Open],
            y: [Boundary::Periodic, Boundary::Periodic],
            z: [Boundary::Wall, Boundary::Wall],
        };
        params.gravity = 0.0;
        params.vorticity = 0.0;
        params.advection = Advection::MacCormack;
        params.viscosity = CYLINDER_INFLOW * CYLINDER_DIAMETER / re;
        params.pressure_tolerance = 1e-4;
        params.max_iterations = 80;
        params.preconditioner = preconditioner;

        let mut fluid = Fluid::new(params)?;
        let cx = 0.15;
        let cy = 0.5 * (ny as f64) * cell;
        let radius = 0.5 * CYLINDER_DIAMETER;
        let solid_cells = fluid.add_solid_disc([cx, cy], radius);
        let d_eff = effective_diameter(solid_cells, cell);
        let nu = CYLINDER_INFLOW * d_eff / re;
        fluid.set_viscosity(nu)?;

        // Uniform inflow plus a deterministic near-wake perturbation so the
        // vortex street develops promptly in the interactive demo.
        fluid.apply(FluidInput::Push {
            centre: [cx, cy, 0.0],
            radius: 100.0,
            velocity: [CYLINDER_INFLOW, 0.0, 0.0],
        });
        fluid.apply(FluidInput::Push {
            centre: [cx + 1.5 * CYLINDER_DIAMETER, cy, 0.0],
            radius: CYLINDER_DIAMETER,
            velocity: [CYLINDER_INFLOW, 0.08 * CYLINDER_INFLOW, 0.0],
        });

        let width = TANK_NX * TANK_PIXELS_PER_CELL;
        let height = TANK_NY * TANK_PIXELS_PER_CELL;
        let mut view = TankView {
            fluid,
            image: vec![0; width * height * 4],
            width,
            height,
            cylinder: Some(CylinderWake {
                reynolds: re,
                u_inf: CYLINDER_INFLOW,
                d_eff,
                centre: [cx, cy],
                settle_time: 6.0 * d_eff / CYLINDER_INFLOW,
                prev_time: 0.0,
                prev_cl: 0.0,
                has_prev: false,
                peak_cl: 0.0,
                crossings: Vec::new(),
                measured_strouhal: 0.0,
            }),
        };
        view.inject_upstream_dye();
        view.fluid.advance();
        Ok(view)
    }

    /// Updates the Reynolds number (`40..=150`) of a cylinder-wake tank in
    /// place by adjusting viscosity and resetting the Strouhal measurement
    /// window. Returns an error on a plain stir tank or out-of-range `re`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn set_reynolds(&mut self, re: f64) -> Result<(), FluidError> {
        if !(re.is_finite() && (CYLINDER_RE_MIN..=CYLINDER_RE_MAX).contains(&re)) {
            return Err(FluidError::InvalidParameter("reynolds number (40 to 150)"));
        }
        let Some(cyl) = &mut self.cylinder else {
            return Err(FluidError::InvalidParameter("not a cylinder wake tank"));
        };
        let nu = cyl.u_inf * cyl.d_eff / re;
        self.fluid.set_viscosity(nu)?;
        let now = self.fluid.fields().time;
        let needs_kick = re >= SHEDDING_ONSET_RE && cyl.peak_cl < 0.01;
        let kick_centre = [cyl.centre[0] + 1.5 * CYLINDER_DIAMETER, cyl.centre[1], 0.0];
        let u_inf = cyl.u_inf;
        cyl.reynolds = re;
        cyl.crossings.clear();
        cyl.measured_strouhal = 0.0;
        cyl.has_prev = false;
        cyl.settle_time = now + 4.0 * cyl.d_eff / cyl.u_inf;
        if needs_kick {
            self.fluid.apply(FluidInput::Push {
                centre: kick_centre,
                radius: CYLINDER_DIAMETER,
                velocity: [u_inf, 0.02 * u_inf, 0.0],
            });
        }
        Ok(())
    }

    /// Whether this tank is running the Cylinder wake preset.
    pub fn is_cylinder_wake(&self) -> bool {
        self.cylinder.is_some()
    }

    /// Current Reynolds number for a cylinder-wake tank, or `0.0` on a stir tank.
    pub fn reynolds(&self) -> f64 {
        self.cylinder.as_ref().map_or(0.0, |c| c.reynolds)
    }

    /// Live measured Strouhal number `St = f · D_eff / U`, or `0.0` while
    /// steady or before two upward lift crossings have been recorded.
    pub fn measured_strouhal(&self) -> f64 {
        self.cylinder.as_ref().map_or(0.0, |c| c.measured_strouhal)
    }

    /// Williamson (1996) reference Strouhal number at the current Reynolds
    /// number, or `0.0` below shedding onset (`Re < 47`) or on a stir tank.
    pub fn williamson_strouhal(&self) -> f64 {
        match &self.cylinder {
            Some(c) if c.reynolds >= SHEDDING_ONSET_RE => williamson_strouhal(c.reynolds),
            _ => 0.0,
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn inject_upstream_dye(&mut self) {
        let Some(cyl) = &self.cylinder else {
            return;
        };
        let dt = self.fluid.params().dt;
        let cy = cyl.centre[1];
        let x_inj = 0.035;
        let offset = 0.48 * CYLINDER_DIAMETER;
        let radius = 0.012;
        let dose = 12.0 * dt;
        for y in [cy - offset, cy, cy + offset] {
            self.fluid.apply(FluidInput::Inject {
                centre: [x_inj, y, 0.0],
                radius,
                smoke: dose,
                temperature: None,
            });
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn sample_cylinder_wake(&mut self) {
        let [_, fy] = pressure_and_shear_force(&self.fluid);
        let t = self.fluid.fields().time;
        let dt = self.fluid.params().dt;
        let Some(cyl) = &mut self.cylinder else {
            return;
        };
        let dyn_scale = 0.5 * cyl.u_inf * cyl.u_inf * cyl.d_eff;
        let cl = if dyn_scale > 0.0 { fy / dyn_scale } else { 0.0 };
        let decay = simbiguity_math::float::exp(-dt * cyl.u_inf / (3.0 * cyl.d_eff));
        cyl.peak_cl = (cyl.peak_cl * decay).max(cl.abs());

        if t >= cyl.settle_time && cyl.has_prev && cyl.prev_cl <= 0.0 && cl > 0.0 {
            if cyl.peak_cl > 0.015 {
                let denom = cl - cyl.prev_cl;
                let frac = if denom > 0.0 {
                    -cyl.prev_cl / denom
                } else {
                    0.0
                };
                let t_cross = cyl.prev_time + frac * (t - cyl.prev_time);
                cyl.crossings.push(t_cross);
                if cyl.crossings.len() > MAX_STORED_CROSSINGS {
                    let excess = cyl.crossings.len() - MAX_STORED_CROSSINGS;
                    cyl.crossings.drain(0..excess);
                }
                if let Some((st_val, _spread)) = strouhal(&cyl.crossings, cyl.d_eff, cyl.u_inf) {
                    cyl.measured_strouhal = st_val;
                }
            } else {
                cyl.crossings.clear();
                cyl.measured_strouhal = 0.0;
            }
        } else if t >= cyl.settle_time && cyl.peak_cl <= 0.01 {
            cyl.crossings.clear();
            cyl.measured_strouhal = 0.0;
        }

        cyl.prev_time = t;
        cyl.prev_cl = cl;
        cyl.has_prev = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `TankView::cylinder_wake` validates Reynolds and scale bounds, places
    /// solid cylinder cells, injects upstream dye, renders the solid obstacle
    /// in dark slate, and reports Williamson's reference Strouhal number.
    #[test]
    fn cylinder_wake_validates_params_renders_solid_and_updates_reynolds() {
        assert!(TankView::cylinder_wake(30.0, 1, Preconditioner::Multigrid).is_err());
        assert!(TankView::cylinder_wake(200.0, 1, Preconditioner::Multigrid).is_err());
        assert!(TankView::cylinder_wake(f64::NAN, 1, Preconditioner::Multigrid).is_err());
        assert!(TankView::cylinder_wake(100.0, 0, Preconditioner::Multigrid).is_err());
        assert!(TankView::cylinder_wake(100.0, 3, Preconditioner::Multigrid).is_err());

        let mut cyl = TankView::cylinder_wake(100.0, 1, Preconditioner::Multigrid)
            .expect("valid cylinder wake");
        assert!(cyl.is_cylinder_wake());
        assert_eq!(cyl.reynolds(), 100.0);
        assert_eq!(cyl.measured_strouhal(), 0.0);
        assert!((cyl.williamson_strouhal() - 0.164335).abs() < 1e-5);
        assert!(cyl.fluid.total_smoke() > 0.0);
        assert!(cyl.fluid.grid().solids().iter().filter(|&&s| s).count() >= 24);

        cyl.advance(3);
        cyl.render();
        let solid_pixels = cyl
            .image
            .chunks_exact(4)
            .filter(|px| *px == [44, 52, 66, 255])
            .count();
        assert!(
            solid_pixels > 500,
            "expected solid cylinder pixels in render"
        );

        // Switching to Re = 40 drops viscosity up and clears Williamson St below onset.
        let nu_100 = cyl.fluid.params().viscosity;
        cyl.set_reynolds(40.0).expect("set Re=40");
        assert_eq!(cyl.reynolds(), 40.0);
        assert_eq!(cyl.williamson_strouhal(), 0.0);
        assert!(cyl.fluid.params().viscosity > nu_100 * 2.0);

        // Switching to Re = 150 updates Williamson St and lowers viscosity.
        cyl.set_reynolds(150.0).expect("set Re=150");
        assert_eq!(cyl.reynolds(), 150.0);
        assert!((cyl.williamson_strouhal() - 0.1834233).abs() < 1e-5);
        assert!(cyl.fluid.params().viscosity < nu_100);
        assert!(cyl.set_reynolds(10.0).is_err());

        // Plain stir tank rejects `set_reynolds` and reports zero Strouhal/Re.
        let mut stir = TankView::new().expect("plain stir tank");
        assert!(!stir.is_cylinder_wake());
        assert_eq!(stir.reynolds(), 0.0);
        assert_eq!(stir.measured_strouhal(), 0.0);
        assert_eq!(stir.williamson_strouhal(), 0.0);
        assert!(stir.set_reynolds(100.0).is_err());
    }

    /// Running the interactive 120×80 cylinder-wake tank past settle time stays
    /// steady at Re = 40 (`measured_strouhal == 0`) and develops periodic
    /// vortex shedding with a live Strouhal readout at Re = 100 and Re = 150.
    #[test]
    fn cylinder_wake_demo_stays_steady_at_re40_and_measures_strouhal_at_re100_re150() {
        let mut r40 = TankView::cylinder_wake(40.0, 1, Preconditioner::Multigrid).expect("Re 40");
        r40.advance(250);
        assert_eq!(
            r40.measured_strouhal(),
            0.0,
            "Re=40 tank should remain steady, got St={}",
            r40.measured_strouhal()
        );

        let mut r100 =
            TankView::cylinder_wake(100.0, 1, Preconditioner::Multigrid).expect("Re 100");
        r100.advance(300);
        let st100 = r100.measured_strouhal();
        assert!(
            (0.12..=0.22).contains(&st100),
            "Re=100 demo tank should measure St near 0.164, got {st100}"
        );

        let mut r150 =
            TankView::cylinder_wake(150.0, 1, Preconditioner::Multigrid).expect("Re 150");
        r150.advance(300);
        let st150 = r150.measured_strouhal();
        assert!(
            (0.14..=0.24).contains(&st150),
            "Re=150 demo tank should measure St near 0.183, got {st150}"
        );
        assert!(
            st150 > st100,
            "expected demo tank St(150)={st150} > St(100)={st100}"
        );
    }
}
