//! `Simulation` and `Snapshot` trait implementations for [`WindField`].

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;

use crate::types::{WindInput, WindSnapshot, WindState};
use crate::{direction_from_degrees, WindField};

impl Simulation for WindField {
    type State = WindState;
    type Input = WindInput;

    fn apply(&mut self, input: Self::Input) {
        match input {
            WindInput::SetMeanWind {
                speed_m_s,
                from_deg,
                reference_height_m,
            } => {
                if speed_m_s.is_finite()
                    && speed_m_s >= 0.0
                    && from_deg.is_finite()
                    && reference_height_m.is_finite()
                    && reference_height_m > 0.0
                {
                    let (dx, dz) = direction_from_degrees(from_deg);
                    self.dir_x = dx;
                    self.dir_z = dz;
                    self.mean_wind_xz = Vec2::new(speed_m_s * dx, speed_m_s * dz);
                    self.state.mean_speed_m_s = speed_m_s;
                    self.state.from_deg = from_deg;
                    self.state.reference_height_m = reference_height_m;
                    self.dirty = true;
                }
            }
            WindInput::SetTurbulenceScale(scale) => {
                if scale.is_finite() && scale >= 0.0 {
                    self.turbulence_scale = scale;
                }
            }
        }
    }

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        if self.dirty {
            let _ = self.resolve_mass_consistent();
        }
        self.state.elapsed_s += dt_s;
        self.state.advection_m = Vec2::new(
            self.state.advection_m.x + self.mean_wind_xz.x * dt_s,
            self.state.advection_m.y + self.mean_wind_xz.y * dt_s,
        );
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for WindField {
    type Snapshot = WindSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        WindSnapshot {
            state: self.state.clone(),
            turbulence_scale: self.turbulence_scale,
            dir_x: self.dir_x,
            dir_z: self.dir_z,
            mean_wind_xz: self.mean_wind_xz,
            solved: self.solved.clone(),
            z0: self.z0.clone(),
            displacement: self.displacement.clone(),
            dirty: self.dirty,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.turbulence_scale = snapshot.turbulence_scale;
        self.dir_x = snapshot.dir_x;
        self.dir_z = snapshot.dir_z;
        self.mean_wind_xz = snapshot.mean_wind_xz;
        self.solved = snapshot.solved.clone();
        self.z0 = snapshot.z0.clone();
        self.displacement = snapshot.displacement.clone();
        self.dirty = snapshot.dirty;
    }
}
