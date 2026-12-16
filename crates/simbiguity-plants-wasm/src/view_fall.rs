//! Falling-leaf and autorotating-samara methods on [`GardenView`].

use simbiguity_plants::PlantError;

use crate::fall::{FallMode, ProbeKind};
use crate::view::GardenView;

impl GardenView {
    /// Advances falling leaves and autorotating samaras (and active wind sway)
    /// by `dt` seconds (`0..=2.0`), updating 3D instance buffers and the flat
    /// WASM export buffer. Works in still air (`wind == 0`) as well as wind.
    pub fn step_fall(&mut self, dt: f64) -> Result<(), PlantError> {
        if !(dt.is_finite() && (0.0..=2.0).contains(&dt)) {
            return Err(PlantError::InvalidParameter(
                "dt must be finite and in 0..=2 s",
            ));
        }
        if dt <= 0.0 {
            return Ok(());
        }
        let mut rem = dt;
        let step = 1.0 / 30.0;
        while rem > 1e-9 {
            let h = rem.min(step);
            if self.wind.wind_speed_m_s > 1e-9 {
                self.wind.step_slice(
                    h,
                    self.focal_offset,
                    &mut self.focal_sway,
                    self.sapling.as_mut(),
                );
            }
            if self.fall.active {
                self.fall
                    .step(h, &self.wind.wind_field, self.wind.wind_speed_m_s);
            }
            rem -= h;
        }
        self.sync_deformed_geometry();
        Ok(())
    }

    /// Switches the autumn falling-object batch mode (`Mixed`, `Leaves`,
    /// `Samaras`, `Compare`) and repopulates the canopy shower.
    pub fn set_fall_mode(&mut self, mode: FallMode) {
        self.fall.mode = mode;
        if self.fall.active {
            self.repopulate_fall();
            self.sync_fall_instances();
        }
    }

    /// Drops one specimen in the single-leaf/samara trajectory panel and
    /// computes its exact Rust path.
    pub fn drop_single(&mut self, kind: ProbeKind) {
        self.fall.probe_kind = kind;
        self.fall.recompute_probe(self.wind.wind_speed_m_s);
    }

    /// Number of packed falling leaf & samara instances (stride 12 floats each).
    pub fn fall_instance_count(&self) -> usize {
        self.fall.packed_instances.len() / 12
    }

    /// Pointer to the packed falling leaf & samara instance buffer.
    pub fn fall_instances_ptr(&self) -> *const f32 {
        self.fall.packed_instances.as_ptr()
    }

    /// Float count of the packed falling instance buffer.
    pub fn fall_instances_len(&self) -> usize {
        self.fall.packed_instances.len()
    }

    /// Pointer to the single-drop trajectory `[x, y, angle_rad, series_id]` buffer.
    pub fn fall_trajectory_ptr(&self) -> *const f32 {
        self.fall.trajectory.as_ptr()
    }

    /// Float count of the single-drop trajectory buffer.
    pub fn fall_trajectory_len(&self) -> usize {
        self.fall.trajectory.len()
    }

    pub(crate) fn repopulate_fall(&mut self) {
        if self.fall.active {
            self.fall.populate_from_plant(
                &self.plant,
                self.focal_offset,
                &self.wind.wind_field,
                self.wind.wind_speed_m_s,
                self.seed,
            );
        }
    }

    pub(crate) fn advance_wind_deterministic(&mut self, seconds: f64) {
        let mut rem = seconds.max(0.0);
        let dt = 1.0 / 30.0;
        while rem > 1e-9 {
            let h = rem.min(dt);
            self.wind.step_slice(
                h,
                self.focal_offset,
                &mut self.focal_sway,
                self.sapling.as_mut(),
            );
            if self.fall.active {
                self.fall
                    .step(h, &self.wind.wind_field, self.wind.wind_speed_m_s);
            }
            rem -= h;
        }
        self.sync_deformed_geometry();
    }

    pub(crate) fn sync_fall_instances(&mut self) {
        if !self.fall.active {
            return;
        }
        if let Some(set) = self.scene.instance_sets.get_mut(1) {
            set.transforms = self.fall.collect_leaf_instances();
        }
        if let Some(set) = self.scene.instance_sets.get_mut(2) {
            set.transforms = self.fall.collect_samara_instances();
        }
    }
}
