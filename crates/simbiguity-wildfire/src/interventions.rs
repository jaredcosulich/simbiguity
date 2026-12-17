//! Firefighting interventions (firebreaks, water drops) and spatial point /
//! front / scar queries on [`Wildfire`].

use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, floor, sqrt};
use simbiguity_math::Vec3;

use crate::error::{check_finite, check_non_negative, check_positive, WildfireError};
use crate::mtt::CellBurnState;
use crate::sim::Wildfire;
use crate::types::{BurnSample, FrontCell};

/// Smoke particulate emission factor (kg smoke per kJ of heat released).
///
/// Typical wildland fine-fuel PM/smoke yield is ~15 g/kg fuel burned at
/// `18_608 kJ/kg` ≈ `8.0e-7 kg/kJ`.
const SMOKE_KG_PER_KJ: f64 = 8.0e-7;

impl Wildfire {
    /// Cuts a non-burnable mineral-earth firebreak strip along the segment
    /// `(x0_m, z0_m) -> (x1_m, z1_m)` with half-width `half_width_m` (metres).
    pub fn cut_firebreak_line(
        &mut self,
        x0_m: f64,
        z0_m: f64,
        x1_m: f64,
        z1_m: f64,
        half_width_m: f64,
    ) -> Result<usize, WildfireError> {
        check_finite("x0_m", x0_m)?;
        check_finite("z0_m", z0_m)?;
        check_finite("x1_m", x1_m)?;
        check_finite("z1_m", z1_m)?;
        check_positive("half_width_m", half_width_m)?;

        let min_x = x0_m.min(x1_m) - half_width_m;
        let max_x = x0_m.max(x1_m) + half_width_m;
        let min_z = z0_m.min(z1_m) - half_width_m;
        let max_z = z0_m.max(z1_m) + half_width_m;

        let c0 = clamp_f64(
            floor(min_x / self.cell_size_m),
            0.0,
            (self.width - 1) as f64,
        ) as usize;
        let c1 = clamp_f64(
            floor(max_x / self.cell_size_m),
            0.0,
            (self.width - 1) as f64,
        ) as usize;
        let r0 = clamp_f64(
            floor(min_z / self.cell_size_m),
            0.0,
            (self.height - 1) as f64,
        ) as usize;
        let r1 = clamp_f64(
            floor(max_z / self.cell_size_m),
            0.0,
            (self.height - 1) as f64,
        ) as usize;

        let seg_x = x1_m - x0_m;
        let seg_z = z1_m - z0_m;
        let seg_len_sq = seg_x * seg_x + seg_z * seg_z;
        let r_sq = half_width_m * half_width_m;
        let mut cleared = 0usize;

        for row in r0..=r1 {
            let cz = (row as f64 + 0.5) * self.cell_size_m;
            for col in c0..=c1 {
                let cx = (col as f64 + 0.5) * self.cell_size_m;
                let t = if seg_len_sq > 1e-12 {
                    clamp_f64(
                        ((cx - x0_m) * seg_x + (cz - z0_m) * seg_z) / seg_len_sq,
                        0.0,
                        1.0,
                    )
                } else {
                    0.0
                };
                let px = x0_m + t * seg_x;
                let pz = z0_m + t * seg_z;
                let dist_sq = (cx - px) * (cx - px) + (cz - pz) * (cz - pz);
                if dist_sq <= r_sq {
                    let idx = row * self.width + col;
                    if self.fuel_codes[idx] != 0 {
                        self.fuel_codes[idx] = 0;
                        cleared += 1;
                    }
                }
            }
        }
        if cleared > 0 {
            self.has_non_burnable = true;
            self.invalidate_and_rebuild_frontier();
        }
        Ok(cleared)
    }

    /// Clears fuel in a circular brush centred at `(x_m, z_m)` with `radius_m` (metres).
    pub fn clear_fuel_circle(
        &mut self,
        x_m: f64,
        z_m: f64,
        radius_m: f64,
    ) -> Result<usize, WildfireError> {
        self.cut_firebreak_line(x_m, z_m, x_m, z_m, radius_m)
    }

    /// Drops water/retardant in a circle centred at `(x_m, z_m)` of radius `radius_m`
    /// (metres), raising dead fuel moisture by `moisture_boost` and extinguishing
    /// any active cells pushed to or above moisture of extinction.
    pub fn drop_water(
        &mut self,
        x_m: f64,
        z_m: f64,
        radius_m: f64,
        moisture_boost: f64,
    ) -> Result<usize, WildfireError> {
        check_finite("x_m", x_m)?;
        check_finite("z_m", z_m)?;
        check_positive("radius_m", radius_m)?;
        check_non_negative("moisture_boost", moisture_boost)?;

        let c0 = clamp_f64(
            floor((x_m - radius_m) / self.cell_size_m),
            0.0,
            (self.width - 1) as f64,
        ) as usize;
        let c1 = clamp_f64(
            floor((x_m + radius_m) / self.cell_size_m),
            0.0,
            (self.width - 1) as f64,
        ) as usize;
        let r0 = clamp_f64(
            floor((z_m - radius_m) / self.cell_size_m),
            0.0,
            (self.height - 1) as f64,
        ) as usize;
        let r1 = clamp_f64(
            floor((z_m + radius_m) / self.cell_size_m),
            0.0,
            (self.height - 1) as f64,
        ) as usize;

        let r_sq = radius_m * radius_m;
        let mut wetted = 0usize;
        for row in r0..=r1 {
            let cz = (row as f64 + 0.5) * self.cell_size_m;
            for col in c0..=c1 {
                let cx = (col as f64 + 0.5) * self.cell_size_m;
                let dist_sq = (cx - x_m) * (cx - x_m) + (cz - z_m) * (cz - z_m);
                if dist_sq <= r_sq {
                    let idx = row * self.width + col;
                    let m = &mut self.moisture[idx];
                    m.dead_1h = (m.dead_1h + moisture_boost).min(2.0);
                    m.dead_10h = (m.dead_10h + moisture_boost).min(2.0);
                    m.dead_100h = (m.dead_100h + moisture_boost).min(2.0);
                    wetted += 1;
                }
            }
        }
        if wetted > 0 {
            self.invalidate_and_rebuild_frontier();
        }
        Ok(wetted)
    }

    /// Cheap point query at world position `(x_m, z_m)` returning burn state,
    /// arrival time, fireline intensity, flame length, heat release, and smoke rate.
    pub fn burn_state_at(&self, x_m: f64, z_m: f64) -> Option<BurnSample> {
        let (col, row) = self.world_to_cell(x_m, z_m).ok()?;
        let idx = row * self.width + col;
        let state = self.burn_state[idx];
        let arrival = if self.arrival_s[idx].is_finite() {
            Some(self.arrival_s[idx])
        } else {
            None
        };
        let heat_release = if state == CellBurnState::Burning {
            self.heat_release_map[idx]
        } else {
            0.0
        };
        Some(BurnSample {
            state,
            fuel_code: self.fuel_codes[idx],
            arrival_s: arrival,
            spread_rate_m_s: self.spread_rate_map[idx],
            intensity_kw_m: self.intensity_map[idx],
            flame_length_m: self.flame_length_map[idx],
            heat_release_kw_m2: heat_release,
            smoke_rate_kg_m2_s: heat_release * SMOKE_KG_PER_KJ,
        })
    }

    /// Instantaneous surface heat release rate at `(x_m, z_m)` in kW/m² for
    /// coupling into `simbiguity-thermal` (zero outside active flaming cells).
    #[inline]
    pub fn heat_release_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.burn_state_at(x_m, z_m)
            .map_or(0.0, |s| s.heat_release_kw_m2)
    }

    /// Instantaneous smoke emission rate at `(x_m, z_m)` in kg/(m²·s) for
    /// coupling into `simbiguity-fluids` (zero outside active flaming cells).
    #[inline]
    pub fn smoke_source_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.burn_state_at(x_m, z_m)
            .map_or(0.0, |s| s.smoke_rate_kg_m2_s)
    }

    /// Returns all currently active flaming front cells with their 3D world
    /// positions and local fire behavior metrics.
    pub fn front(&self) -> Vec<FrontCell> {
        let mut out = Vec::with_capacity(self.active_burning.len());
        for &idx in &self.active_burning {
            let col = idx % self.width;
            let row = idx / self.width;
            let x = (col as f64 + 0.5) * self.cell_size_m;
            let z = (row as f64 + 0.5) * self.cell_size_m;
            out.push(FrontCell {
                col,
                row,
                position_m: Vec3::new(x, self.heights[idx], z),
                spread_rate_m_s: self.spread_rate_map[idx],
                intensity_kw_m: self.intensity_map[idx],
                flame_length_m: self.flame_length_map[idx],
            });
        }
        out
    }

    /// Returns `(col, row)` coordinates of all cells currently burning or burned out
    /// (for coupling into vegetation/forest models).
    pub fn burned_cells(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (idx, &st) in self.burn_state.iter().enumerate() {
            if st != CellBurnState::Unburned {
                out.push((idx % self.width, idx / self.width));
            }
        }
        out
    }

    /// Measures the length-to-breadth ratio `(major_span / minor_span)` of the
    /// affected (burning + burned) fire scar along its principal axes.
    ///
    /// Returns `1.0` if fewer than 4 cells are affected.
    pub fn measure_aspect_ratio(&self) -> f64 {
        let mut n = 0.0;
        let mut sx = 0.0;
        let mut sz = 0.0;
        for (idx, &st) in self.burn_state.iter().enumerate() {
            if st != CellBurnState::Unburned {
                sx += (idx % self.width) as f64 + 0.5;
                sz += (idx / self.width) as f64 + 0.5;
                n += 1.0;
            }
        }
        if n < 4.0 {
            return 1.0;
        }
        let mx = sx / n;
        let mz = sz / n;
        let mut cxx = 0.0;
        let mut czz = 0.0;
        let mut cxz = 0.0;
        for (idx, &st) in self.burn_state.iter().enumerate() {
            if st != CellBurnState::Unburned {
                let dx = ((idx % self.width) as f64 + 0.5) - mx;
                let dz = ((idx / self.width) as f64 + 0.5) - mz;
                cxx += dx * dx;
                czz += dz * dz;
                cxz += dx * dz;
            }
        }
        let trace = cxx + czz;
        let diff = cxx - czz;
        let disc = sqrt(diff * diff + 4.0 * cxz * cxz);
        let lam_max = 0.5 * (trace + disc);
        let lam_min = 0.5 * (trace - disc);
        if lam_min <= 1e-12 {
            return 1.0;
        }
        sqrt(lam_max / lam_min)
    }

    pub(crate) fn world_to_cell(
        &self,
        x_m: f64,
        z_m: f64,
    ) -> Result<(usize, usize), WildfireError> {
        let max_x = (self.width as f64) * self.cell_size_m;
        let max_z = (self.height as f64) * self.cell_size_m;
        if x_m < 0.0 || z_m < 0.0 || x_m >= max_x || z_m >= max_z {
            return Err(WildfireError::OutOfBounds {
                reason: "world coordinates outside grid domain",
            });
        }
        let col = (floor(x_m / self.cell_size_m) as usize).min(self.width - 1);
        let row = (floor(z_m / self.cell_size_m) as usize).min(self.height - 1);
        Ok((col, row))
    }
}
