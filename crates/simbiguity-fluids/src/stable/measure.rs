//! Read-only field measurements and texture readouts for [`super::Fluid`].

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::poisson::cell_divergence;

use super::Fluid;

impl Fluid {
    /// The velocity at `p` (metres), interpolated, m/s.
    pub fn velocity_at(&self, p: [f64; 3]) -> [f64; 3] {
        self.grid.velocity_at(&self.state.u, p)
    }

    /// The divergence of cell `c` (1/s): how fast fluid is being created
    /// (positive) or destroyed there. Incompressible flow keeps it at zero.
    pub fn divergence(&self, c: usize) -> f64 {
        cell_divergence(&self.grid, &self.state.u, c)
    }

    /// The largest |divergence| over all cells, 1/s.
    pub fn max_divergence(&self) -> f64 {
        (0..self.grid.cell_count()).fold(0.0, |m, c| m.max(float::abs(self.divergence(c))))
    }

    /// All the smoke in the box: density summed over cells times cell
    /// volume (or area, in 2D).
    pub fn total_smoke(&self) -> f64 {
        let h = self.params.cell_size;
        let vol = if self.grid.is_2d() { h * h } else { h * h * h };
        self.state.smoke.iter().sum::<f64>() * vol
    }

    /// Kinetic energy per unit density, `½Σ|u|²` times the cell volume
    /// (faces of each component summed separately), m⁵/s².
    pub fn kinetic_energy(&self) -> f64 {
        let h = self.params.cell_size;
        let vol = if self.grid.is_2d() { h * h } else { h * h * h };
        0.5 * vol
            * self
                .state
                .u
                .iter()
                .flat_map(|f| f.iter())
                .map(|v| v * v)
                .sum::<f64>()
    }

    /// The smoke as one byte per cell (x fastest, then y, then z),
    /// `density × scale` clamped to 0–255: ready to upload as a 3D texture.
    pub fn smoke_bytes(&self, scale: f64, out: &mut Vec<u8>) {
        out.clear();
        out.extend(self.state.smoke.iter().map(|s| {
            let v = (s * scale * 255.0).clamp(0.0, 255.0);
            float::round(v) as u8
        }));
    }
}
