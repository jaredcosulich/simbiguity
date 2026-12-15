//! Deterministic collection of [`Building`] oscillators stepped in lockstep
//! with a seismic [`Fault`] or event list.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{Vec2, Vec3};

use crate::error::QuakesError;
use crate::fault::Fault;
use crate::magnitude::QuakeEvent;
use crate::structures::Building;
use crate::waves::{ground_shaking_at, WaveModel};

/// Observable state of a [`BuildingRow`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingRowState {
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// Total fixed steps executed.
    pub steps: u64,
    /// Current state of every building in the row.
    pub buildings: Vec<Building>,
}

/// External inputs accepted by [`BuildingRow`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BuildingRowInput {
    /// Apply a uniform horizontal base acceleration `(ax, ay)` (m/s²) on
    /// subsequent [`Simulation::step`] calls.
    SetUniformAcceleration(Vec2),
    /// Feed the current horizontal ground velocity `(vx, vy)` (m/s) for a
    /// specific building footprint; [`Simulation::step`] differentiates it by
    /// backward difference.
    SetGroundVelocity {
        /// Building index inside [`BuildingRow`].
        index: usize,
        /// Horizontal ground velocity `(vx, vy)` in m/s.
        velocity_m_s: Vec2,
    },
    /// Reset every building back to rest and zero peak drift readouts.
    Reset,
}

/// Saved snapshot of a [`BuildingRow`] simulation for bit-exact replay.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingRowSnapshot {
    inner: BuildingRow,
}

/// Deterministic collection of [`Building`] oscillators stepped in lockstep
/// with a seismic [`Fault`] or event list.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingRow {
    state: BuildingRowState,
    prev_ground_vel: Vec<Vec2>,
    pending_ground_vel: Vec<Vec2>,
    has_pending_vel: bool,
    uniform_accel: Vec2,
}

impl BuildingRow {
    /// Creates a [`BuildingRow`] from a validated slice or vector of buildings.
    pub fn new(buildings: Vec<Building>) -> Self {
        let n = buildings.len();
        Self {
            state: BuildingRowState {
                time_s: 0.0,
                steps: 0,
                buildings,
            },
            prev_ground_vel: vec![Vec2::ZERO; n],
            pending_ground_vel: vec![Vec2::ZERO; n],
            has_pending_vel: false,
            uniform_accel: Vec2::ZERO,
        }
    }

    /// Creates a town preset with 2-, 6-, and 20-storey building rows placed at
    /// epicentral distances 8, 15, and 25 km east of `epicentre_xy_km` (30
    /// buildings total).
    pub fn valley_town(epicentre_xy_km: Vec2) -> Result<Self, QuakesError> {
        let distances_km = [8.0, 15.0, 25.0];
        let mut buildings = Vec::with_capacity(30);
        // At each epicentral distance: 4 low-rise (2-storey) in front (+Z),
        // 4 mid-rise (6-storey) in the middle, and 2 high-rise (20-storey) in back (-Z)
        // so every height tier is unobstructed from the cutaway camera.
        let layout: [(u32, f64); 10] = [
            (2, 4.2),
            (2, 5.6),
            (2, 7.0),
            (2, 8.4),
            (6, -1.8),
            (6, -0.3),
            (6, 1.2),
            (6, 2.7),
            (20, -7.2),
            (20, -4.6),
        ];
        for &dist in &distances_km {
            let x_km = epicentre_xy_km.x + dist;
            for &(storeys, y_offset) in &layout {
                buildings.push(Building::new(
                    storeys,
                    Vec3::new(x_km, epicentre_xy_km.y + y_offset, 0.0),
                )?);
            }
        }
        Ok(Self::new(buildings))
    }

    /// Returns the buildings in this row.
    #[inline]
    pub fn buildings(&self) -> &[Building] {
        &self.state.buildings
    }

    /// Mutable access to the buildings in this row.
    #[inline]
    pub fn buildings_mut(&mut self) -> &mut [Building] {
        &mut self.state.buildings
    }

    /// Elapsed simulation time in seconds.
    #[inline]
    pub fn time_s(&self) -> f64 {
        self.state.time_s
    }

    /// Resets all buildings and velocity-differentiation history to rest.
    pub fn reset(&mut self) {
        self.state.time_s = 0.0;
        self.state.steps = 0;
        for b in &mut self.state.buildings {
            b.reset();
        }
        self.prev_ground_vel.fill(Vec2::ZERO);
        self.pending_ground_vel.fill(Vec2::ZERO);
        self.has_pending_vel = false;
        self.uniform_accel = Vec2::ZERO;
    }

    /// Advances every building by `dt` seconds by sampling `fault.shaking_at`
    /// at each footprint and backward-differentiating horizontal ground
    /// velocity into base acceleration.
    pub fn step_with_fault(&mut self, dt: Seconds, fault: &Fault) {
        let dt_s = dt.0;
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let next_t = self.state.time_s + dt_s;
        let inv_dt = 1.0 / dt_s;
        for (i, b) in self.state.buildings.iter_mut().enumerate() {
            let gm = fault.shaking_at(b.position_km, next_t);
            let cur_v = Vec2::new(gm.velocity_m_s.x, gm.velocity_m_s.y);
            let prev_v = self.prev_ground_vel[i];
            let accel = Vec2::new((cur_v.x - prev_v.x) * inv_dt, (cur_v.y - prev_v.y) * inv_dt);
            self.prev_ground_vel[i] = cur_v;
            b.step_accel(dt_s, accel);
        }
        self.state.time_s = next_t;
        self.state.steps += 1;
    }

    /// Advances every building by `dt` seconds using a slice of [`QuakeEvent`]s
    /// and a [`WaveModel`] evaluated at absolute observation time `time_s`.
    pub fn step_with_events(
        &mut self,
        dt: Seconds,
        events: &[QuakeEvent],
        time_s: f64,
        wave_model: WaveModel,
    ) {
        let dt_s = dt.0;
        if !dt_s.is_finite() || dt_s <= 0.0 || !time_s.is_finite() {
            return;
        }
        let inv_dt = 1.0 / dt_s;
        for (i, b) in self.state.buildings.iter_mut().enumerate() {
            let mut vx = 0.0;
            let mut vy = 0.0;
            for ev in events {
                let gm = ground_shaking_at(ev, b.position_km, time_s, wave_model);
                vx += gm.velocity_m_s.x;
                vy += gm.velocity_m_s.y;
            }
            let cur_v = Vec2::new(vx, vy);
            let prev_v = self.prev_ground_vel[i];
            let accel = Vec2::new((cur_v.x - prev_v.x) * inv_dt, (cur_v.y - prev_v.y) * inv_dt);
            self.prev_ground_vel[i] = cur_v;
            b.step_accel(dt_s, accel);
        }
        self.state.time_s = time_s;
        self.state.steps += 1;
    }
}

impl Simulation for BuildingRow {
    type State = BuildingRowState;
    type Input = BuildingRowInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.0;
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let inv_dt = 1.0 / dt_s;
        if self.has_pending_vel {
            for (i, b) in self.state.buildings.iter_mut().enumerate() {
                let cur_v = self.pending_ground_vel[i];
                let prev_v = self.prev_ground_vel[i];
                let accel = Vec2::new((cur_v.x - prev_v.x) * inv_dt, (cur_v.y - prev_v.y) * inv_dt);
                self.prev_ground_vel[i] = cur_v;
                b.step_accel(dt_s, accel);
            }
            self.has_pending_vel = false;
        } else {
            let accel = self.uniform_accel;
            for b in &mut self.state.buildings {
                b.step_accel(dt_s, accel);
            }
        }
        self.state.time_s += dt_s;
        self.state.steps += 1;
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            BuildingRowInput::SetUniformAcceleration(a) => {
                if a.x.is_finite() && a.y.is_finite() {
                    self.uniform_accel = a;
                }
            }
            BuildingRowInput::SetGroundVelocity {
                index,
                velocity_m_s,
            } => {
                if index < self.pending_ground_vel.len()
                    && velocity_m_s.x.is_finite()
                    && velocity_m_s.y.is_finite()
                {
                    self.pending_ground_vel[index] = velocity_m_s;
                    self.has_pending_vel = true;
                }
            }
            BuildingRowInput::Reset => self.reset(),
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for BuildingRow {
    type Snapshot = BuildingRowSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        BuildingRowSnapshot {
            inner: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.inner.clone();
    }
}
