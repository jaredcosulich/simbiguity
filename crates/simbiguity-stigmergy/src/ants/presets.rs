//! Preset arenas (`double_bridge`, `foraging_arena`) and obstacle geometry for [`super::Colony`].

use alloc::vec;
use simbiguity_math::{float, Vec2};

use crate::error::StigmergyError;

use super::types::{BridgeMonitor, ColonyConfig, FoodSource, Nest, CHANNEL_FOOD, CHANNEL_HOME};
use super::Colony;

impl Colony {
    /// Constructs Goss & Deneubourg's (1989) asymmetric double-bridge
    /// experiment with branch length ratio `branch_ratio` (`>= 1.0`, e.g. `2.0`).
    ///
    /// The nest sits on the left and a large food reservoir sits on the right,
    /// joined by an upper short corridor and a lower detoured corridor whose
    /// centreline length is `branch_ratio` times the short corridor.
    pub fn double_bridge(
        branch_ratio: f64,
        ant_count: usize,
        seed: u64,
    ) -> Result<Self, StigmergyError> {
        if !(branch_ratio.is_finite() && (1.0..=3.5).contains(&branch_ratio)) {
            return Err(StigmergyError::InvalidParameter {
                name: "branch_ratio",
                value: branch_ratio,
            });
        }
        let width = 96usize;
        let height = 64usize;
        let config = ColonyConfig {
            width,
            height,
            cell_size: 1.0,
            ant_count,
            speed: 0.95,
            sensor_distance: 4.0,
            sensor_angle: 0.58,
            turn_rate: 0.38,
            wander_noise: 0.12,
            deneubourg_k: 0.10,
            deneubourg_n: 2.0,
            deposit_amount: 1.15,
            deposit_decay: 0.985,
            diffusion: 0.10,
            evaporation: 0.015,
            max_concentration: 35.0,
            seed,
        };
        let z_fork = 18.0;
        let nest = Nest {
            x: 11.0,
            z: z_fork,
            radius: 4.5,
        };
        let food = FoodSource::new(85.0, z_fork, 4.5, 100_000.0);
        let mut colony = Self::new(config, nest, vec![food])?;

        // Start with the entire arena walled off, then carve the nest chamber,
        // food chamber, and the two asymmetric bridges.
        colony.obstacles.fill(true);
        colony.carve_disc(11.0, z_fork, 7.5);
        colony.carve_disc(85.0, z_fork, 7.5);
        colony.carve_segment(11.0, z_fork, 23.0, z_fork, 3.2);
        colony.carve_segment(73.0, z_fork, 85.0, z_fork, 3.2);

        let z_short = 9.0;
        let short_diag = float::sqrt(7.0 * 7.0 + (z_fork - z_short) * (z_fork - z_short));
        let short_len = 2.0 * short_diag + 36.0;

        colony.carve_segment(23.0, z_fork, 30.0, z_short, 2.8);
        colony.carve_segment(30.0, z_short, 66.0, z_short, 2.8);
        colony.carve_segment(66.0, z_short, 73.0, z_fork, 2.8);

        let target_long = (short_len * branch_ratio).max(short_len);
        let half_extra = ((target_long - 44.0) * 0.5).max(8.0);
        let dz_long = float::sqrt((half_extra * half_extra - 9.0).max(64.0));
        let z_long = float::clamp_f64(z_fork + dz_long, z_fork + 9.0, (height - 6) as f64);

        colony.carve_segment(23.0, z_fork, 26.0, z_long, 2.8);
        colony.carve_segment(26.0, z_long, 70.0, z_long, 2.8);
        colony.carve_segment(70.0, z_long, 73.0, z_fork, 2.8);

        colony.bridge_monitor = Some(BridgeMonitor {
            x_min: 27.0,
            x_max: 69.0,
            z_split: z_fork + 2.0,
        });

        for ant in &mut colony.ants {
            ant.heading = colony.rng.range(-0.9, 0.9);
        }
        Ok(colony)
    }

    /// Constructs an open foraging arena with a central barrier that ants must
    /// route around, suitable for obstacle painting and moving-food demos.
    pub fn foraging_arena(ant_count: usize, seed: u64) -> Result<Self, StigmergyError> {
        let config = ColonyConfig {
            width: 96,
            height: 64,
            cell_size: 1.0,
            ant_count,
            speed: 0.9,
            sensor_distance: 4.5,
            sensor_angle: 0.55,
            turn_rate: 0.34,
            wander_noise: 0.16,
            deneubourg_k: 0.10,
            deneubourg_n: 2.0,
            deposit_amount: 1.1,
            deposit_decay: 0.992,
            diffusion: 0.14,
            evaporation: 0.011,
            max_concentration: 35.0,
            seed,
        };
        let nest = Nest {
            x: 16.0,
            z: 32.0,
            radius: 4.5,
        };
        let food = FoodSource::new(78.0, 24.0, 5.0, 20_000.0);
        let mut colony = Self::new(config, nest, vec![food])?;
        colony.paint_segment_obstacle(48.0, 22.0, 48.0, 46.0, 2.6, true);
        Ok(colony)
    }

    /// Sets or clears an obstacle cell at grid index `(ix, iz)`.
    pub fn set_obstacle_cell(&mut self, ix: usize, iz: usize, blocked: bool) {
        if ix < self.config.width && iz < self.config.height {
            let idx = iz * self.config.width + ix;
            self.obstacles[idx] = blocked;
            if blocked {
                self.trail.set_cell(CHANNEL_HOME, ix, iz, 0.0);
                self.trail.set_cell(CHANNEL_FOOD, ix, iz, 0.0);
            }
        }
    }

    /// Paints or erases a circular obstacle brush at world `(x, z)` with
    /// `radius`, never sealing over the nest or active food centres.
    pub fn paint_obstacle_circle(&mut self, x: f64, z: f64, radius: f64, blocked: bool) {
        if !(x.is_finite() && z.is_finite() && radius.is_finite() && radius > 0.0) {
            return;
        }
        let cs = self.config.cell_size;
        let r2 = radius * radius;
        let min_x = float::floor((x - radius) / cs).max(0.0) as usize;
        let max_x = (float::floor((x + radius) / cs) as usize).min(self.config.width - 1);
        let min_z = float::floor((z - radius) / cs).max(0.0) as usize;
        let max_z = (float::floor((z + radius) / cs) as usize).min(self.config.height - 1);

        for iz in min_z..=max_z {
            let cz = (iz as f64 + 0.5) * cs;
            for ix in min_x..=max_x {
                let cx = (ix as f64 + 0.5) * cs;
                let dx = cx - x;
                let dz = cz - z;
                if dx * dx + dz * dz <= r2 {
                    if blocked && self.overlaps_landmark(cx, cz) {
                        continue;
                    }
                    self.set_obstacle_cell(ix, iz, blocked);
                }
            }
        }
    }

    fn overlaps_landmark(&self, cx: f64, cz: f64) -> bool {
        let ndx = cx - self.nest.x;
        let ndz = cz - self.nest.z;
        let nr = self.nest.radius + 1.5;
        if ndx * ndx + ndz * ndz <= nr * nr {
            return true;
        }
        for food in &self.foods {
            let fdx = cx - food.x;
            let fdz = cz - food.z;
            let fr = food.radius + 1.5;
            if fdx * fdx + fdz * fdz <= fr * fr {
                return true;
            }
        }
        false
    }

    fn carve_disc(&mut self, cx: f64, cz: f64, radius: f64) {
        self.paint_obstacle_circle(cx, cz, radius, false);
    }

    fn carve_segment(&mut self, x0: f64, z0: f64, x1: f64, z1: f64, half_width: f64) {
        self.paint_segment_obstacle(x0, z0, x1, z1, half_width, false);
    }

    fn paint_segment_obstacle(
        &mut self,
        x0: f64,
        z0: f64,
        x1: f64,
        z1: f64,
        half_width: f64,
        blocked: bool,
    ) {
        let ab = Vec2::new(x1 - x0, z1 - z0);
        let ab_len2 = ab.length_squared().max(1e-12);
        let r2 = half_width * half_width;
        let cs = self.config.cell_size;
        for iz in 0..self.config.height {
            let cz = (iz as f64 + 0.5) * cs;
            for ix in 0..self.config.width {
                let cx = (ix as f64 + 0.5) * cs;
                let ap = Vec2::new(cx - x0, cz - z0);
                let t = float::clamp_f64(ap.dot(ab) / ab_len2, 0.0, 1.0);
                let proj_x = x0 + ab.x * t;
                let proj_z = z0 + ab.y * t;
                let dx = cx - proj_x;
                let dz = cz - proj_z;
                if dx * dx + dz * dz <= r2 {
                    self.obstacles[iz * self.config.width + ix] = blocked;
                }
            }
        }
    }
}
