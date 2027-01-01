//! State mutation, summary aggregation, and [`Snapshot`] persistence methods
//! for [`SurfZone`].

use alloc::vec::Vec;

use simbiguity_core::Snapshot;
use simbiguity_math::float::exp;

use crate::currents::MIN_CIRC_DEPTH;
use crate::error::SurfError;
use crate::sim::SurfZone;
use crate::types::{validate_params, SurfSnapshot};

impl SurfZone {
    pub(crate) fn refresh_summary(&mut self) {
        let mut max_setup = 0.0_f64;
        let mut max_rip = 0.0_f64;
        let mut max_long = 0.0_f64;
        let mut foam_sum = 0.0_f64;
        let mut wet_cnt = 0usize;

        for i in 0..self.bed.len() {
            if -self.bed[i] > MIN_CIRC_DEPTH {
                if self.setup[i] > max_setup {
                    max_setup = self.setup[i];
                }
                if -self.vel_x[i] > max_rip {
                    max_rip = -self.vel_x[i];
                }
                let av = self.vel_z[i].abs();
                if av > max_long {
                    max_long = av;
                }
                foam_sum += self.foam[i].clamp(0.0, 1.0);
                wet_cnt += 1;
            }
        }
        self.summary.time = self.time;
        self.summary.max_setup = max_setup;
        self.summary.max_rip_speed = max_rip;
        self.summary.max_longshore_speed = max_long;
        self.summary.mean_foam = if wet_cnt > 0 {
            foam_sum / (wet_cnt as f64)
        } else {
            0.0
        };
    }

    /// Injects a circular Gaussian dye patch at world coordinates `(x_m, z_m)`.
    pub fn inject_dye(&mut self, x_m: f64, z_m: f64, radius_m: f64, amount: f64) {
        if !(x_m.is_finite() && z_m.is_finite() && radius_m.is_finite() && amount.is_finite()) {
            return;
        }
        let r = radius_m.max(self.params.cell_size);
        let inv_2r2 = 0.5 / (r * r);
        let amt = amount.clamp(0.0, 1.5);
        let w = self.params.width;
        let h = self.params.height;
        let dx = self.params.cell_size;
        let lz = h as f64 * dx;

        for iz in 0..h {
            let z = (iz as f64 + 0.5) * dx;
            let mut dz = (z - z_m).abs();
            if dz > 0.5 * lz {
                dz = lz - dz;
            }
            let row = iz * w;
            for ix in 0..w {
                let idx = row + ix;
                if -self.bed[idx] <= 0.02 {
                    continue;
                }
                let x = (ix as f64 + 0.5) * dx;
                let dx_p = x - x_m;
                let g = exp(-(dx_p * dx_p + dz * dz) * inv_2r2);
                if g > 1e-3 {
                    self.dye[idx] = (self.dye[idx] + amt * g).clamp(0.0, 1.5);
                    if self.dye[idx] != 0.0 {
                        self.dye_active = true;
                    }
                }
            }
        }
    }

    /// Updates offshore swell parameters and recomputes the wave field.
    pub fn set_swell(
        &mut self,
        offshore_height: f64,
        wave_period: f64,
        offshore_angle_rad: f64,
    ) -> Result<(), SurfError> {
        let mut next = self.params;
        next.offshore_height = offshore_height;
        next.wave_period = wave_period;
        next.offshore_angle_rad = offshore_angle_rad;
        let _ = validate_params(&next)?;
        self.params = next;
        self.recompute_wave_field();
        self.update_surface_zero();
        self.refresh_summary();
        Ok(())
    }

    /// Updates beach slope and rebuilds the planar or sandbar bathymetry.
    pub fn set_bathymetry(&mut self, beach_slope: f64, bed: Vec<f64>) -> Result<(), SurfError> {
        let len = self.params.width * self.params.height;
        if bed.len() != len {
            return Err(SurfError::SliceLengthMismatch {
                expected: len,
                actual: bed.len(),
            });
        }
        if !beach_slope.is_finite() || beach_slope <= 0.0 || beach_slope > 1.5 {
            return Err(SurfError::InvalidParameter {
                name: "beach_slope",
                value: beach_slope,
            });
        }
        for (i, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(SurfError::InvalidCellValue { index: i, value: b });
            }
        }
        self.params.beach_slope = beach_slope;
        self.bed = bed;
        self.recompute_wave_field();
        self.update_surface_zero();
        self.refresh_summary();
        Ok(())
    }
}

impl Snapshot for SurfZone {
    type Snapshot = SurfSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        SurfSnapshot {
            params: self.params,
            time: self.time,
            rng: self.rng.clone(),
            bed: self.bed.clone(),
            setup: self.setup.clone(),
            vel_x: self.vel_x.clone(),
            vel_z: self.vel_z.clone(),
            surface_elevation: self.surface_elevation.clone(),
            foam: self.foam.clone(),
            dye: self.dye.clone(),
            wetness: self.wetness.clone(),
        }
    }

    fn restore(&mut self, snap: &Self::Snapshot) {
        self.params = snap.params;
        self.time = snap.time;
        self.rng = snap.rng.clone();
        self.bed = snap.bed.clone();
        self.setup = snap.setup.clone();
        self.vel_x = snap.vel_x.clone();
        self.vel_z = snap.vel_z.clone();
        self.surface_elevation = snap.surface_elevation.clone();
        self.foam = snap.foam.clone();
        self.dye = snap.dye.clone();
        self.dye_active = self.dye.iter().any(|&v| v != 0.0);
        self.wetness = snap.wetness.clone();
        self.recompute_wave_field();
        self.refresh_summary();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SurfParams;
    use simbiguity_core::{Seconds, Simulation};

    /// Verifies `inject_dye` ignores non-finite inputs, sets `dye_active` on wet
    /// injection, and `Snapshot::restore` preserves `dye_active` accurately.
    #[test]
    fn dye_injection_and_snapshot_restore_track_active_flag() {
        let params = SurfParams {
            width: 16,
            height: 12,
            ..SurfParams::default()
        };
        let mut sim = SurfZone::planar(params).expect("planar surf zone");
        assert!(!sim.dye_active);

        sim.inject_dye(f64::NAN, 5.0, 3.0, 1.0);
        assert!(!sim.dye_active);

        let dry_snap = sim.snapshot();
        sim.inject_dye(4.0, 6.0, 3.0, 1.0);
        assert!(sim.dye_active);
        let dyed_snap = sim.snapshot();

        sim.restore(&dry_snap);
        assert!(!sim.dye_active);
        sim.restore(&dyed_snap);
        assert!(sim.dye_active);

        // Invalid bathymetry length and slope are rejected without mutating state.
        assert!(matches!(
            sim.set_bathymetry(0.05, alloc::vec![0.0; 4]),
            Err(SurfError::SliceLengthMismatch { .. })
        ));
        assert!(matches!(
            sim.set_bathymetry(-0.1, sim.bed.clone()),
            Err(SurfError::InvalidParameter {
                name: "beach_slope",
                ..
            })
        ));
        sim.step(Seconds(0.1));
        assert!(sim.state().time > 0.0);
    }
}
