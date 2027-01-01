//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`]
//! implementations for [`crate::LavaFlow`].

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::active_box::{ActiveBox, RowSpan};
use crate::{LavaFlow, LavaInput, LavaSnapshot, LavaState};

impl Simulation for LavaFlow {
    type State = LavaState;
    type Input = LavaInput;

    fn step(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt);
    }

    fn apply(&mut self, input: LavaInput) {
        match input {
            LavaInput::SetVent {
                x,
                z,
                effusion_rate,
                temperature,
            } => {
                let _ = self.set_vent(x, z, effusion_rate, temperature);
            }
            LavaInput::AddVent(v) => {
                let _ = self.add_vent(v.x, v.z, v.effusion_rate, v.temperature);
            }
            LavaInput::ClearVents => self.clear_vents(),
            LavaInput::SetLavaKind(kind) => {
                let _ = self.set_lava_kind(kind);
            }
            LavaInput::SetCooling(enabled) => {
                self.params.cooling_enabled = enabled;
            }
            LavaInput::SetBoundary(boundary) => {
                self.boundary = boundary;
            }
        }
    }

    fn state(&self) -> &LavaState {
        &self.state
    }
}

impl Snapshot for LavaFlow {
    type Snapshot = LavaSnapshot;

    fn snapshot(&self) -> LavaSnapshot {
        LavaSnapshot {
            state: self.state.clone(),
            params: self.params,
            vents: self.vents.clone(),
            boundary: self.boundary,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &LavaSnapshot) {
        self.state = snapshot.state.clone();
        self.params = snapshot.params;
        self.vents = snapshot.vents.clone();
        self.boundary = snapshot.boundary;
        self.rng = snapshot.rng.clone();
        for (eta, (&b, &h)) in self
            .eta
            .iter_mut()
            .zip(self.state.bed.iter().zip(self.state.thickness.iter()))
        {
            *eta = b + h;
        }
        let full = ActiveBox::full(self.state.width, self.state.height);
        let full_row = RowSpan::full(self.state.width);
        self.wet_box = Some(full);
        self.touched_box = Some(full);
        self.wet_rows.fill(full_row);
        self.touched_rows.fill(full_row);
        self.fin_rows.fill(RowSpan::EMPTY);
        self.prep_rows.fill(RowSpan::EMPTY);
        self.sync_dry_ambient = false;
    }
}
