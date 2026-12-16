//! Unified [`Fault`] facade combining any of the three fault models
//! ([`SingleBlock`], [`OfcFault`], [`BurridgeKnopoff`]) with analytic seismic
//! wave shaking queries ([`Fault::shaking_at`]) and Gutenberg–Richter statistics.

use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::block::{SingleBlock, SingleBlockConfig, SingleBlockInput, SingleBlockState};
use crate::burridge_knopoff::{BkConfig, BkInput, BkState, BurridgeKnopoff};
use crate::error::QuakesError;
use crate::magnitude::{aki_b_value, QuakeEvent};
use crate::ofc::{OfcConfig, OfcFault, OfcInput, OfcState};
use crate::waves::{ground_shaking_at, GroundMotion, WaveModel};

/// Underlying fault mechanics model selected for a [`Fault`].
#[derive(Debug, Clone, PartialEq)]
pub enum FaultModel {
    /// Exact single spring-block stick-slip oscillator.
    SingleBlock(SingleBlock),
    /// Olami–Feder–Christensen 2D cellular fault.
    Ofc(OfcFault),
    /// Burridge–Knopoff 1D velocity-weakening spring-block chain.
    BurridgeKnopoff(BurridgeKnopoff),
}

/// Observable state exposed by [`Fault`].
#[derive(Debug, Clone, PartialEq)]
pub struct FaultState {
    /// Current elapsed simulation time in seconds.
    pub time_s: f64,
    /// Total earthquake events recorded.
    pub event_count: usize,
    /// Crustal wave propagation model used for [`Fault::shaking_at`].
    pub wave_model: WaveModel,
    /// Model-specific state snapshot.
    pub kind: FaultStateKind,
}

/// Model-specific state payload inside [`FaultState`].
#[derive(Debug, Clone, PartialEq)]
pub enum FaultStateKind {
    /// Single-block state.
    SingleBlock(SingleBlockState),
    /// OFC cellular fault state.
    Ofc(OfcState),
    /// Burridge–Knopoff chain state.
    BurridgeKnopoff(BkState),
}

/// External inputs accepted by [`Fault`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FaultInput {
    /// Forward an input to a [`SingleBlock`] fault.
    SingleBlock(SingleBlockInput),
    /// Forward an input to an [`OfcFault`].
    Ofc(OfcInput),
    /// Forward an input to a [`BurridgeKnopoff`] chain.
    BurridgeKnopoff(BkInput),
    /// Replace the analytic wave propagation model.
    SetWaveModel(WaveModel),
}

/// Saved snapshot of a [`Fault`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct FaultSnapshot {
    inner: Fault,
}

/// High-level earthquake fault simulator unifying stick-slip mechanics, event
/// catalogue tracking, and point-queried seismic ground shaking.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    model: FaultModel,
    wave_model: WaveModel,
    state: FaultState,
}

impl Fault {
    /// Builds a single spring-block fault.
    pub fn single_block(config: SingleBlockConfig) -> Result<Self, QuakesError> {
        let block = SingleBlock::new(config)?;
        Ok(Self::from_model(
            FaultModel::SingleBlock(block),
            WaveModel::CRUSTAL_DEFAULT,
        ))
    }

    /// Builds an Olami–Feder–Christensen cellular fault.
    pub fn ofc(config: OfcConfig, seed: u64) -> Result<Self, QuakesError> {
        let ofc = OfcFault::new(config, seed)?;
        Ok(Self::from_model(
            FaultModel::Ofc(ofc),
            WaveModel::CRUSTAL_DEFAULT,
        ))
    }

    /// Builds a Burridge–Knopoff velocity-weakening spring-block chain.
    pub fn burridge_knopoff(config: BkConfig, seed: u64) -> Result<Self, QuakesError> {
        let bk = BurridgeKnopoff::new(config, seed)?;
        Ok(Self::from_model(
            FaultModel::BurridgeKnopoff(bk),
            WaveModel::CRUSTAL_DEFAULT,
        ))
    }

    /// Replaces the wave propagation model used by [`Fault::shaking_at`].
    pub fn with_wave_model(mut self, wave_model: WaveModel) -> Result<Self, QuakesError> {
        wave_model.validate()?;
        self.wave_model = wave_model;
        self.sync_state();
        Ok(self)
    }

    fn from_model(model: FaultModel, wave_model: WaveModel) -> Self {
        let state = build_fault_state(&model, wave_model);
        Self {
            model,
            wave_model,
            state,
        }
    }

    fn sync_state(&mut self) {
        self.state = build_fault_state(&self.model, self.wave_model);
    }

    /// Advances the fault by `dt` seconds (convenience wrapper for [`Simulation::step`]).
    pub fn step(&mut self, dt: Seconds) {
        <Self as Simulation>::step(self, dt);
    }

    /// Returns the elapsed simulation time in seconds.
    pub fn time_s(&self) -> f64 {
        self.state.time_s
    }

    /// Returns the active [`WaveModel`].
    pub fn wave_model(&self) -> WaveModel {
        self.wave_model
    }

    /// Borrows the underlying [`FaultModel`].
    pub fn model(&self) -> &FaultModel {
        &self.model
    }

    /// Returns the chronological earthquake catalogue recorded by the fault.
    pub fn events(&self) -> &[QuakeEvent] {
        match &self.model {
            FaultModel::SingleBlock(b) => b.events(),
            FaultModel::Ofc(o) => o.events(),
            FaultModel::BurridgeKnopoff(bk) => bk.events(),
        }
    }

    /// Computes Aki's maximum-likelihood Gutenberg–Richter *b*-value across the
    /// catalogue for events at or above `completeness_mw`.
    pub fn b_value(&self, completeness_mw: f64) -> Result<f64, QuakesError> {
        let mags: Vec<f64> = self.events().iter().map(|e| e.magnitude).collect();
        aki_b_value(&mags, completeness_mw)
    }

    /// Evaluates the instantaneous superposed analytic P+S ground shaking at 3D
    /// observation point `pos_km` (km) and time `time_s` (s) from recent catalogue
    /// earthquakes.
    ///
    /// Scans backward from the most recent events so steady-state games pay O(recent)
    /// work with zero heap allocations.
    pub fn shaking_at(&self, pos_km: Vec3, time_s: f64) -> GroundMotion {
        let events = self.events();
        let mut vx = 0.0;
        let mut vy = 0.0;
        let mut vz = 0.0;
        let mut p_env = 0.0;
        let mut s_env = 0.0;
        let mut max_pgv = 0.0;

        // Scan most recent events first; skip events whose waves cannot possibly still be active.
        let max_lookback_s = 600.0;
        let mut checked = 0usize;
        for ev in events.iter().rev() {
            if ev.time_s > time_s {
                continue;
            }
            if time_s - ev.time_s > max_lookback_s {
                break;
            }
            let m = ground_shaking_at(ev, pos_km, time_s, self.wave_model);
            vx += m.velocity_m_s.x;
            vy += m.velocity_m_s.y;
            vz += m.velocity_m_s.z;
            p_env += m.p_envelope_m_s;
            s_env += m.s_envelope_m_s;
            if m.pgv_m_s > max_pgv {
                max_pgv = m.pgv_m_s;
            }
            checked += 1;
            if checked >= 64 {
                break;
            }
        }

        let amp = float::sqrt(vx * vx + vy * vy + vz * vz);
        GroundMotion {
            velocity_m_s: Vec3::new(vx, vy, vz),
            amplitude_m_s: amp,
            p_envelope_m_s: p_env,
            s_envelope_m_s: s_env,
            pgv_m_s: max_pgv,
        }
    }
}

fn build_fault_state(model: &FaultModel, wave_model: WaveModel) -> FaultState {
    match model {
        FaultModel::SingleBlock(b) => {
            let s = b.state().clone();
            FaultState {
                time_s: s.time_s,
                event_count: s.events.len(),
                wave_model,
                kind: FaultStateKind::SingleBlock(s),
            }
        }
        FaultModel::Ofc(o) => {
            let s = o.state().clone();
            FaultState {
                time_s: s.time_s,
                event_count: s.events.len(),
                wave_model,
                kind: FaultStateKind::Ofc(s),
            }
        }
        FaultModel::BurridgeKnopoff(bk) => {
            let s = bk.state().clone();
            FaultState {
                time_s: s.time_s,
                event_count: s.events.len(),
                wave_model,
                kind: FaultStateKind::BurridgeKnopoff(s),
            }
        }
    }
}

impl Simulation for Fault {
    type State = FaultState;
    type Input = FaultInput;

    fn step(&mut self, dt: Seconds) {
        match &mut self.model {
            FaultModel::SingleBlock(b) => b.step(dt),
            FaultModel::Ofc(o) => o.step(dt),
            FaultModel::BurridgeKnopoff(bk) => bk.step(dt),
        }
        self.sync_state();
    }

    fn apply(&mut self, input: Self::Input) {
        match (input, &mut self.model) {
            (FaultInput::SingleBlock(i), FaultModel::SingleBlock(b)) => b.apply(i),
            (FaultInput::Ofc(i), FaultModel::Ofc(o)) => o.apply(i),
            (FaultInput::BurridgeKnopoff(i), FaultModel::BurridgeKnopoff(bk)) => bk.apply(i),
            (FaultInput::SetWaveModel(w), _) if w.validate().is_ok() => {
                self.wave_model = w;
            }
            _ => {}
        }
        self.sync_state();
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Fault {
    type Snapshot = FaultSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        FaultSnapshot {
            inner: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.inner.clone();
    }
}
