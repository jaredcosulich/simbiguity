//! Input application, taps, and splashes for [`super::Liquid`].

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::emitters::Splash;
use crate::grid::Grid;

use super::extrapolate::face_touches_mask;
use super::motion::{cell_of, dot3, sub3};
use super::{Liquid, LiquidInput, Particle};

impl Liquid {
    /// Applies one queued [`LiquidInput`] immediately.
    pub(super) fn apply_now(&mut self, input: LiquidInput) {
        match input {
            LiquidInput::Fill { lo, hi } => {
                self.fill_box(lo, hi);
            }
            LiquidInput::AddTap(t) => {
                if t.validate().is_ok() {
                    self.taps.push(t);
                    self.owed.push(0.0);
                }
            }
            LiquidInput::ClearTaps => {
                self.taps.clear();
                self.owed.clear();
            }
            LiquidInput::AddDrain(d) => self.drains.push(d),
            LiquidInput::Splash(s) => self.apply_splash(s),
        }
    }

    /// Applies a smooth velocity bump `s` to particles and any deep
    /// narrow-band interior grid faces inside its radius.
    fn apply_splash(&mut self, s: Splash) {
        if !(s.radius.is_finite() && s.radius > 0.0) {
            return;
        }
        let inv_r2 = 1.0 / (s.radius * s.radius);
        for p in &mut self.state.particles {
            let d = sub3(p.position, s.centre);
            let r2 = dot3(d, d) * inv_r2;
            if r2 < 1.0 {
                // A smooth bump: 1 at the centre, 0 at the edge.
                let w = (1.0 - r2) * (1.0 - r2);
                for a in 0..3 {
                    if self.grid.active(a) {
                        p.velocity[a] += (s.velocity[a] - p.velocity[a]) * w;
                    }
                }
            }
        }
        if self.state.interior.iter().any(|&v| v) {
            apply_splash_to_interior(&self.grid, &self.state.interior, &mut self.state.u, s);
        }
    }

    /// Each tap adds the particles it owes for this step, scattered (by the
    /// seeded generator) across its spout.
    pub(super) fn pour(&mut self, dt: f64) {
        let pv = self.particle_volume();
        let size = self.grid.size();
        for (t, owed) in self.taps.iter().zip(self.owed.iter_mut()) {
            *owed += t.rate * dt / pv;
            // Whole particles only; the remainder waits for the next step.
            let count = float::floor(*owed);
            *owed -= count;
            let mut placed = 0.0;
            while placed < count {
                let mut p = t.centre;
                for (a, coord) in p.iter_mut().enumerate() {
                    if self.grid.active(a) {
                        *coord += self.rng.range(-t.radius, t.radius);
                    } else {
                        *coord = 0.5 * size[a];
                    }
                }
                if let Some(c) = cell_of(&self.grid, p) {
                    if !self.grid.solids()[c] {
                        self.state.particles.push(Particle {
                            position: p,
                            velocity: t.velocity,
                        });
                        self.state.poured += pv;
                    }
                }
                placed += 1.0;
            }
        }
    }
}

/// Applies splash `s` to every grid face bordering a deep narrow-band
/// `interior` cell, then re-imposes wall boundary conditions.
fn apply_splash_to_interior(grid: &Grid, interior: &[bool], u: &mut [Vec<f64>; 3], s: Splash) {
    let inv_r2 = 1.0 / (s.radius * s.radius);
    for (a, field) in u.iter_mut().enumerate() {
        if !grid.active(a) {
            continue;
        }
        for (f, v) in field.iter_mut().enumerate() {
            let ijk = grid.face_ijk(a, f);
            if !face_touches_mask(grid, interior, a, ijk) {
                continue;
            }
            let p = crate::advect::face_position(grid, a, ijk);
            let d = sub3(p, s.centre);
            let r2 = dot3(d, d) * inv_r2;
            if r2 < 1.0 {
                let w = (1.0 - r2) * (1.0 - r2);
                *v += (s.velocity[a] - *v) * w;
            }
        }
        grid.impose(a, field);
    }
}
