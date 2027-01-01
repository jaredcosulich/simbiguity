//! Spatial surface sampling and statistical queries on [`Ocean`].

use simbiguity_math::{float, Vec3};

use crate::ocean::Ocean;
use crate::ocean_grid::{bilerp_f64, bilerp_vec3, invert_chop};
use crate::ocean_spectrum::orbital_horizontal_velocity;

impl Ocean {
    /// Bilinearly interpolated displacement `(Dx, h, Dz)` at grid coordinates `(x, z)`.
    pub fn sample_displacement(&self, x: f64, z: f64) -> Vec3 {
        bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.disp,
            x,
            z,
        )
    }

    /// Surface height (m) at world `(x, z)` at the current time, accounting
    /// for horizontal choppiness via two fixed-point inversion steps.
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = self.invert_chop(x, z);
        bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.disp,
            gx,
            gz,
        )
        .y
    }

    /// Surface normal at world `(x, z)` at the current time.
    pub fn normal_at(&self, x: f64, z: f64) -> Vec3 {
        let (gx, gz) = self.invert_chop(x, z);
        let n = bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.normals,
            gx,
            gz,
        );
        let len = n.length();
        if len > 1e-12 {
            Vec3::new(n.x / len, n.y / len, n.z / len)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        }
    }

    /// Surface foam intensity in `[0, 1]` at world `(x, z)` at the current time.
    pub fn foam_at(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = self.invert_chop(x, z);
        bilerp_f64(
            self.params.resolution,
            self.params.patch_size,
            &self.foam,
            gx,
            gz,
        )
    }

    /// Approximate water surface orbital velocity `(vx, vy, vz)` (m/s) at
    /// world `(x, z)` for buoyancy and floating-object drift.
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec3 {
        let (gx, gz) = self.invert_chop(x, z);
        let vy = bilerp_f64(
            self.params.resolution,
            self.params.patch_size,
            &self.buf_b_im,
            gx,
            gz,
        );
        let h = bilerp_vec3(
            self.params.resolution,
            self.params.patch_size,
            &self.disp,
            gx,
            gz,
        )
        .y;
        let (vx, vz) = orbital_horizontal_velocity(&self.params, h);
        Vec3::new(vx, vy, vz)
    }

    /// Significant wave height `H_s = 4 · √Var(h)` measured directly from the
    /// current spatial surface elevation grid (metres).
    pub fn significant_wave_height(&self) -> f64 {
        let n = self.disp.len() as f64;
        if n <= 0.0 {
            return 0.0;
        }
        let mean = self.disp.iter().map(|d| d.y).sum::<f64>() / n;
        let var = self
            .disp
            .iter()
            .map(|d| {
                let dy = d.y - mean;
                dy * dy
            })
            .sum::<f64>()
            / n;
        4.0 * float::sqrt(var)
    }

    /// Fraction of grid vertices currently carrying visible whitecap foam (`> 0.05`).
    pub fn foam_coverage(&self) -> f64 {
        if self.foam.is_empty() {
            return 0.0;
        }
        let active = self.foam.iter().filter(|&&f| f > 0.05).count();
        (active as f64) / (self.foam.len() as f64)
    }

    fn invert_chop(&self, x: f64, z: f64) -> (f64, f64) {
        invert_chop(
            self.params.resolution,
            self.params.patch_size,
            self.params.choppiness,
            &self.disp,
            x,
            z,
        )
    }
}
