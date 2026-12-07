//! Many reactions stepped together on the fixed clock.
//!
//! Each tracked reaction has a **progress** (its *extent of reaction*):
//! 0 for untouched, 1 for complete. One object can carry several (a letter
//! has ink that browns and paper that scorches), and a surface can be split
//! into small patches that each carry their own, so a half-browned letter
//! stays half-browned, patch by patch, through saves and replays.
//!
//! The engine does not know where temperatures and light come from. A
//! program reads them from the heat engine, the sky or the renderer and
//! passes the numbers in with [`Reactions::set_conditions`] (or the
//! [`ReactionInput`]s); this engine says how far each reaction has gone.

use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::catalog::{Reaction, Threshold};
use crate::error::{in_range, ChemistryError};
use crate::rates::{advance_progress, Conditions};

/// Names one tracked reaction in a [`Reactions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReactionId(pub usize);

/// A change requested from outside, applied before the next step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReactionInput {
    /// Sets the temperature `id` sees, K.
    SetTemperature {
        /// Which reaction.
        id: ReactionId,
        /// Temperature, K.
        kelvin: f64,
    },
    /// Sets the illuminance falling on `id`, lux.
    SetLight {
        /// Which reaction.
        id: ReactionId,
        /// Illuminance, lux.
        lux: f64,
    },
}

/// Everything an observer can read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReactionsState {
    /// Simulated time since the start, s.
    pub time: f64,
    /// Each reaction's progress, 0..=1, in [`ReactionId`] order.
    pub progress: Vec<f64>,
    /// The error from the last [`Simulation::step`] or [`Simulation::apply`]
    /// that was refused, if any (the `try_` and `set_` methods return it
    /// directly instead).
    pub last_error: Option<ChemistryError>,
}

/// A set of reactions, each with its own progress and conditions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reactions {
    reactions: Vec<Reaction>,
    conditions: Vec<Conditions>,
    state: ReactionsState,
}

/// Checks that `conditions` are physical: a temperature above absolute zero
/// and a finite, non-negative illuminance.
fn check_conditions(conditions: Conditions) -> Result<Conditions, ChemistryError> {
    in_range(
        conditions.kelvin,
        f64::MIN_POSITIVE,
        f64::MAX,
        "temperature",
    )?;
    in_range(conditions.lux, 0.0, f64::MAX, "illuminance")?;
    Ok(conditions)
}

impl Reactions {
    /// No reactions yet, at time zero.
    pub fn new() -> Reactions {
        Reactions::default()
    }

    /// Starts tracking `reaction` at `progress` (0 for fresh) under
    /// `conditions`, and returns its id.
    pub fn add(
        &mut self,
        reaction: Reaction,
        progress: f64,
        conditions: Conditions,
    ) -> Result<ReactionId, ChemistryError> {
        let progress = in_range(progress, 0.0, 1.0, "progress")?;
        let conditions = check_conditions(conditions)?;
        self.reactions.push(reaction);
        self.conditions.push(conditions);
        self.state.progress.push(progress);
        Ok(ReactionId(self.reactions.len() - 1))
    }

    fn check(&self, id: ReactionId) -> Result<usize, ChemistryError> {
        if id.0 < self.reactions.len() {
            Ok(id.0)
        } else {
            Err(ChemistryError::UnknownReaction)
        }
    }

    /// How many reactions are tracked.
    pub fn len(&self) -> usize {
        self.reactions.len()
    }

    /// Whether no reactions are tracked.
    pub fn is_empty(&self) -> bool {
        self.reactions.is_empty()
    }

    /// Simulated time, s.
    pub fn time(&self) -> f64 {
        self.state.time
    }

    /// The reaction `id` tracks.
    pub fn reaction(&self, id: ReactionId) -> Result<&Reaction, ChemistryError> {
        Ok(&self.reactions[self.check(id)?])
    }

    /// `id`'s progress, 0..=1.
    pub fn progress(&self, id: ReactionId) -> Result<f64, ChemistryError> {
        Ok(self.state.progress[self.check(id)?])
    }

    /// The conditions `id` sees.
    pub fn conditions(&self, id: ReactionId) -> Result<Conditions, ChemistryError> {
        Ok(self.conditions[self.check(id)?])
    }

    /// `id`'s current rate constant, 1/s.
    pub fn rate(&self, id: ReactionId) -> Result<f64, ChemistryError> {
        let i = self.check(id)?;
        Ok(self.reactions[i].law.rate(self.conditions[i]))
    }

    /// The furthest visible change `id` has reached, if any.
    pub fn visible_change(
        &self,
        id: ReactionId,
    ) -> Result<Option<&'static Threshold>, ChemistryError> {
        let i = self.check(id)?;
        Ok(self.reactions[i].visible_change(self.state.progress[i]))
    }

    /// Whether `id` has reached its visible change called `name` (false if
    /// it has no change of that name).
    pub fn has_reached(&self, id: ReactionId, name: &str) -> Result<bool, ChemistryError> {
        let i = self.check(id)?;
        Ok(self.reactions[i]
            .threshold(name)
            .is_some_and(|t| self.state.progress[i] >= t.progress))
    }

    /// Sets everything `id` sees at once.
    pub fn set_conditions(
        &mut self,
        id: ReactionId,
        conditions: Conditions,
    ) -> Result<(), ChemistryError> {
        let i = self.check(id)?;
        self.conditions[i] = check_conditions(conditions)?;
        Ok(())
    }

    /// Sets the temperature `id` sees, K.
    pub fn set_temperature(&mut self, id: ReactionId, kelvin: f64) -> Result<(), ChemistryError> {
        let lux = self.conditions(id)?.lux;
        self.set_conditions(id, Conditions { kelvin, lux })
    }

    /// Sets the illuminance on `id`, lux.
    pub fn set_light(&mut self, id: ReactionId, lux: f64) -> Result<(), ChemistryError> {
        let kelvin = self.conditions(id)?.kelvin;
        self.set_conditions(id, Conditions { kelvin, lux })
    }

    /// Advances every reaction by `dt`, each at the rate its conditions give.
    /// The update is exact for conditions held constant over the step.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), ChemistryError> {
        let dt = in_range(dt.get(), 0.0, f64::MAX, "time step")?;
        for ((p, r), c) in self
            .state
            .progress
            .iter_mut()
            .zip(&self.reactions)
            .zip(&self.conditions)
        {
            *p = advance_progress(*p, r.law.rate(*c), dt);
        }
        self.state.time += dt;
        Ok(())
    }
}

impl Simulation for Reactions {
    type State = ReactionsState;
    type Input = ReactionInput;

    fn step(&mut self, dt: Seconds) {
        self.state.last_error = self.try_step(dt).err();
    }

    fn apply(&mut self, input: ReactionInput) {
        let result = match input {
            ReactionInput::SetTemperature { id, kelvin } => self.set_temperature(id, kelvin),
            ReactionInput::SetLight { id, lux } => self.set_light(id, lux),
        };
        self.state.last_error = result.err();
    }

    fn state(&self) -> &ReactionsState {
        &self.state
    }
}

impl Snapshot for Reactions {
    type Snapshot = Reactions;

    fn snapshot(&self) -> Reactions {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Reactions) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{lemon_juice_ink, paper_scorch, radium_226_decay, red_lake_fading};
    use crate::rates::celsius_to_kelvin;
    use simbiguity_core::Rng;

    fn hot() -> Conditions {
        Conditions {
            kelvin: celsius_to_kelvin(160.0),
            lux: 0.0,
        }
    }

    fn letter() -> (Reactions, ReactionId, ReactionId) {
        let mut r = Reactions::new();
        let ink = r.add(lemon_juice_ink(), 0.0, hot()).unwrap();
        let paper = r.add(paper_scorch(), 0.0, hot()).unwrap();
        (r, ink, paper)
    }

    /// However hot, bright or long the steps, and from any starting point,
    /// progress stays within 0..=1: a reaction cannot be more than complete
    /// or less than untouched. Checked over 2000 seeded random runs.
    #[test]
    fn progress_never_exceeds_one() {
        let mut rng = Rng::new(7);
        let mut beyond = 0;
        for _ in 0..2000 {
            let mut r = Reactions::new();
            let conditions = Conditions {
                kelvin: rng.range(1.0, 3000.0),
                lux: rng.range(0.0, 1.0e6),
            };
            r.add(lemon_juice_ink(), rng.range(0.0, 1.0), conditions)
                .unwrap();
            r.add(red_lake_fading(), rng.range(0.0, 1.0), conditions)
                .unwrap();
            for _ in 0..5 {
                r.try_step(Seconds(rng.range(0.0, 1.0e9))).unwrap();
            }
            beyond += r
                .state()
                .progress
                .iter()
                .filter(|p| !(0.0..=1.0).contains(*p))
                .count();
        }
        assert_eq!(beyond, 0);
    }

    /// Restoring a snapshot and replaying the same steps and inputs gives
    /// bit-identical progress: the basis for undo, replay and puzzle checks.
    #[test]
    fn chemistry_snapshot_replay_is_bit_identical() {
        let (mut r, ink, _) = letter();
        let saved = r.snapshot();
        let play = |r: &mut Reactions| {
            for i in 0..300 {
                if i == 100 {
                    r.apply(ReactionInput::SetTemperature {
                        id: ink,
                        kelvin: 380.0,
                    });
                }
                r.step(Seconds(1.0));
            }
            r.state()
                .progress
                .iter()
                .map(|p| p.to_bits())
                .collect::<Vec<_>>()
        };
        let first = play(&mut r);
        r.restore(&saved);
        let second = play(&mut r);
        let differing: u32 = first
            .iter()
            .zip(&second)
            .map(|(a, b)| (a ^ b).count_ones())
            .sum();
        assert_eq!(differing, 0);
    }

    /// Each reaction runs at its own rate under the same heat: after a
    /// minute at 160 °C the ink is well ahead of the paper.
    #[test]
    fn reactions_step_at_their_own_rates() {
        let (mut r, ink, paper) = letter();
        r.try_step(Seconds(60.0)).unwrap();
        assert!(r.progress(ink).unwrap() > 10.0 * r.progress(paper).unwrap());
        assert_eq!(r.time(), 60.0);
    }

    /// Ids are checked: asking about a reaction that was never added is an
    /// error, not a panic or a wrong answer.
    #[test]
    fn unknown_ids_are_refused() {
        let (r, _, _) = letter();
        assert_eq!(
            r.progress(ReactionId(9)),
            Err(ChemistryError::UnknownReaction)
        );
        assert!(r.rate(ReactionId(9)).is_err());
    }

    /// Unphysical inputs are refused with the parameter named: progress
    /// past 1, a temperature at absolute zero, negative light, a negative
    /// step.
    #[test]
    fn unphysical_inputs_are_refused() {
        let (mut r, ink, _) = letter();
        assert!(r.add(radium_226_decay(), 1.5, hot()).is_err());
        assert_eq!(
            r.set_temperature(ink, 0.0),
            Err(ChemistryError::InvalidParameter("temperature"))
        );
        assert_eq!(
            r.set_light(ink, -1.0),
            Err(ChemistryError::InvalidParameter("illuminance"))
        );
        assert!(r.try_step(Seconds(-1.0)).is_err());
    }

    /// Setting the temperature leaves the light alone and vice versa, so a
    /// heat engine and a sky can each pass in their own number.
    #[test]
    fn temperature_and_light_are_set_separately() {
        let (mut r, ink, _) = letter();
        r.set_light(ink, 300.0).unwrap();
        r.set_temperature(ink, 350.0).unwrap();
        assert_eq!(
            r.conditions(ink),
            Ok(Conditions {
                kelvin: 350.0,
                lux: 300.0
            })
        );
    }

    /// Setting both conditions at once replaces them for that reaction only,
    /// and an unknown id or unphysical conditions are refused without
    /// changing anything.
    #[test]
    fn set_conditions_replaces_both_for_one_reaction() {
        let (mut r, ink, paper) = letter();
        let lit = Conditions {
            kelvin: 300.0,
            lux: 500.0,
        };
        assert_eq!(r.set_conditions(ink, lit), Ok(()));
        assert_eq!(r.conditions(ink), Ok(lit));
        assert_eq!(r.conditions(paper), Ok(hot()));
        assert_eq!(
            r.set_conditions(ReactionId(5), lit),
            Err(ChemistryError::UnknownReaction)
        );
        let frozen = Conditions {
            kelvin: -1.0,
            lux: 0.0,
        };
        assert!(r.set_conditions(ink, frozen).is_err());
        assert_eq!(r.conditions(ink), Ok(lit));
    }

    /// Through the `Simulation` interface a refused input is recorded in
    /// the state instead of returned, and the next good one clears it.
    #[test]
    fn simulation_records_the_last_error() {
        let (mut r, ink, _) = letter();
        r.apply(ReactionInput::SetLight {
            id: ink,
            lux: f64::NAN,
        });
        assert_eq!(
            r.state().last_error,
            Some(ChemistryError::InvalidParameter("illuminance"))
        );
        r.apply(ReactionInput::SetLight { id: ink, lux: 10.0 });
        assert_eq!(r.state().last_error, None);
    }

    /// The named visible change follows progress: fresh ink shows nothing,
    /// and after a minute at 160 °C it has at least begun to show.
    #[test]
    fn visible_change_follows_progress() {
        let (mut r, ink, _) = letter();
        assert_eq!(r.visible_change(ink), Ok(None));
        assert_eq!(r.has_reached(ink, "faintly visible"), Ok(false));
        r.try_step(Seconds(60.0)).unwrap();
        assert_eq!(r.has_reached(ink, "faintly visible"), Ok(true));
        assert_eq!(r.has_reached(ink, "no such change"), Ok(false));
        assert_eq!(r.len(), 2);
        assert!(!r.is_empty());
        assert!(r.reaction(ink).is_ok());
    }
}
