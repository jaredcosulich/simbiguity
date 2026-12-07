//! Turning the page's frame times into the engine's fixed steps, and
//! deciding when to keep a point for the charts. Shared by the reactions
//! [`View`](crate::view::View) and the [`FlameView`](crate::flame_view::FlameView).
//!
//! A browser frame lasts whatever it lasts (16.7 ms, 33 ms, a second when
//! the tab was hidden) but the engines must step at a fixed `dt` to stay
//! deterministic. [`StepClock`] keeps the leftover time that did not make a
//! whole step and adds it to the next frame, so no simulated time is lost
//! or doubled. [`SampleClock`] keeps the charts' points evenly spaced in
//! simulated time however fast the page runs.

use simbiguity_chemistry::ChemistryError;

use crate::view::{validate_seconds, MAX_STEPS_PER_CALL};

/// How far short of a whole step, as a share of the step, the carried time
/// may fall and still count as one: float round-off, not real time.
pub const STEP_SLACK: f64 = 1e-9;

/// Simulated time asked for but not yet stepped.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StepClock {
    /// Leftover time, less than one step, s.
    pub carry: f64,
}

impl StepClock {
    /// Runs `step` once per whole `dt` that fits in `seconds` plus the
    /// carried remainder, at most [`MAX_STEPS_PER_CALL`] times; returns the
    /// steps taken. Hitting the cap drops the time beyond it (a huge
    /// speed-up must not freeze the page or pile up debt). A refused
    /// `seconds` or a failing step is returned as the error.
    ///
    /// A step counts as whole when the carry is within [`STEP_SLACK`] of
    /// `dt`: subtracting 0.005 two hundred times from 1.0 leaves a hair
    /// under 0.005, not 0.005, and without the slack one second of 5 ms
    /// steps would run 199 of them.
    pub fn run(
        &mut self,
        seconds: f64,
        dt: f64,
        mut step: impl FnMut() -> Result<(), ChemistryError>,
    ) -> Result<usize, ChemistryError> {
        let seconds = validate_seconds(seconds)?;
        self.carry += seconds;
        let mut steps = 0;
        while self.carry >= dt * (1.0 - STEP_SLACK) && steps < MAX_STEPS_PER_CALL {
            step()?;
            self.carry -= dt;
            steps += 1;
        }
        if steps == MAX_STEPS_PER_CALL {
            self.carry = 0.0;
        }
        Ok(steps)
    }
}

/// When the next chart point is due.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleClock {
    next: f64,
    every: f64,
}

impl SampleClock {
    /// A clock that wants a point at time 0 and then every `every` seconds.
    pub fn new(every: f64) -> SampleClock {
        SampleClock { next: 0.0, every }
    }

    /// Whether a point is due at simulated time `t`; if so the next is
    /// booked `every` seconds later. A nanosecond of slack lets float
    /// round-off (0.1 + 0.2 ≠ 0.3) still count as on time.
    pub fn due(&mut self, t: f64) -> bool {
        if t + 1e-9 < self.next {
            return false;
        }
        self.next = t + self.every;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2.5 s of 1 s steps runs two now and carries the half second, so the
    /// next 0.5 s runs one more: no simulated time lost or doubled.
    #[test]
    fn step_clock_carries_the_remainder() {
        let mut clock = StepClock::default();
        let mut n = 0;
        assert_eq!(
            clock.run(2.5, 1.0, || {
                n += 1;
                Ok(())
            }),
            Ok(2)
        );
        assert_eq!(clock.carry, 0.5);
        assert_eq!(
            clock.run(0.5, 1.0, || {
                n += 1;
                Ok(())
            }),
            Ok(1)
        );
        assert_eq!(n, 3);
        assert_eq!(clock.carry, 0.0);
    }

    /// One second of 5 ms steps is exactly 200 steps, and ten seconds of
    /// them in 60 frames of 1/6 s is 2000: float round-off in the carry
    /// must not lose the last step of a run.
    #[test]
    fn step_clock_does_not_lose_steps_to_round_off() {
        let mut clock = StepClock::default();
        assert_eq!(clock.run(1.0, 0.005, || Ok(())), Ok(200));
        let mut total = 0;
        for _ in 0..60 {
            total += clock.run(1.0 / 6.0, 0.005, || Ok(())).unwrap();
        }
        assert_eq!(total, 2000);
    }

    /// A huge request stops at the cap and forgets the rest, so the next
    /// call starts from nothing owed.
    #[test]
    fn step_clock_caps_and_drops_the_excess() {
        let mut clock = StepClock::default();
        assert_eq!(clock.run(1.0e9, 1.0, || Ok(())), Ok(MAX_STEPS_PER_CALL));
        assert_eq!(clock.carry, 0.0);
        assert_eq!(clock.run(0.0, 1.0, || Ok(())), Ok(0));
    }

    /// Time running backwards is refused before any step runs; a step that
    /// fails stops the run and passes its error on.
    #[test]
    fn step_clock_refuses_bad_time_and_passes_step_errors_on() {
        let mut clock = StepClock::default();
        let mut ran = false;
        assert_eq!(
            clock.run(-1.0, 1.0, || {
                ran = true;
                Ok(())
            }),
            Err(ChemistryError::InvalidParameter("seconds to advance"))
        );
        assert!(!ran);
        let broken = ChemistryError::InvalidParameter("time step");
        assert_eq!(clock.run(3.0, 1.0, || Err(broken)), Err(broken));
    }

    /// Points come every `every` seconds of simulated time: with every =
    /// 20 s, steps of 5 s take a point at 0, 20 and 40 s and skip the rest.
    #[test]
    fn sample_clock_spaces_points_evenly() {
        let mut clock = SampleClock::new(20.0);
        let taken: std::vec::Vec<u32> = (0..=9)
            .map(|i| i * 5)
            .filter(|&t| clock.due(t as f64))
            .collect();
        assert_eq!(taken, std::vec![0, 20, 40]);
    }

    /// Round-off a hair short of the booked time still counts as due.
    #[test]
    fn sample_clock_forgives_round_off() {
        let mut clock = SampleClock::new(0.3);
        assert!(clock.due(0.0));
        assert!(clock.due(0.1 + 0.2));
        assert!(!clock.due(0.5));
    }
}
