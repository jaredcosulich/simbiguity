//! [`Simulation`], [`Clone`], and [`Snapshot`] trait implementations for
//! [`Swarm`](super::Swarm).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};

use super::spatial::SpatialIndex;
use super::types::{wrap_unit, LedSource, SwarmInput, SwarmState};
use super::Swarm;

impl Simulation for Swarm {
    type State = SwarmState;
    type Input = SwarmInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SwarmInput::SetEpsilon(eps) if eps.is_finite() && eps >= 0.0 => {
                self.state.params.epsilon = eps;
            }
            SwarmInput::SetVisibilityRadius(r) if !r.is_nan() && r > 0.0 => {
                self.state.params.visibility_radius = r;
                self.spatial = SpatialIndex::build(&self.state.positions, r);
            }
            SwarmInput::SetAdaptationRate(rate) if rate.is_finite() && rate >= 0.0 => {
                self.state.params.adaptation_rate = rate;
            }
            SwarmInput::AddLed {
                period_s,
                position,
                strength,
            } if period_s.is_finite()
                && period_s > 0.0
                && strength.is_finite()
                && strength >= 0.0
                && match position {
                    None => true,
                    Some(p) => p.is_finite(),
                } =>
            {
                self.state.leds.push(LedSource {
                    position,
                    period_s,
                    phase: 0.0,
                    strength,
                    flash_intensity: 0.0,
                    enabled: true,
                });
            }
            SwarmInput::SetLedPeriod { index, period_s }
                if index < self.state.leds.len() && period_s.is_finite() && period_s > 0.0 =>
            {
                self.state.leds[index].period_s = period_s;
            }
            SwarmInput::SetLedEnabled { index, enabled } if index < self.state.leds.len() => {
                self.state.leds[index].enabled = enabled;
            }
            SwarmInput::ClearLeds => {
                self.state.leds.clear();
            }
            SwarmInput::AddOccluder(occ) if occ.min.is_finite() && occ.max.is_finite() => {
                self.state.occluders.push(occ);
            }
            SwarmInput::ClearOccluders => {
                self.state.occluders.clear();
            }
            SwarmInput::NudgePhase { index, delta }
                if index < self.state.phases.len() && delta.is_finite() =>
            {
                self.state.phases[index] = wrap_unit(self.state.phases[index] + delta);
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Clone for Swarm {
    fn clone(&self) -> Self {
        let state = self.state.clone();
        let n = state.positions.len();
        let spatial = SpatialIndex::build(&state.positions, state.params.visibility_radius);
        Self {
            state,
            rng: self.rng.clone(),
            refractory: self.refractory.clone(),
            spatial,
            exp_b_minus_1: self.exp_b_minus_1,
            fired_flag: vec![false; n],
            all_fired: Vec::with_capacity(n),
            wave_firers: Vec::with_capacity(n),
            next_wave: Vec::with_capacity(n),
            pending_pulses: vec![0u32; n],
            touched: Vec::with_capacity(n),
            trigger_phase: vec![0.0; n],
        }
    }
}

impl Snapshot for Swarm {
    type Snapshot = Swarm;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
