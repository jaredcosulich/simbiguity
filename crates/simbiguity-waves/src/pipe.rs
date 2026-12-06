//! An air column in a pipe: organ pipes, flutes, clarinets, bottles.
//!
//! ## The physics
//!
//! Sound in a pipe is a pressure wave travelling at the speed of sound
//! `c ≈ 343 m/s` (air at 20 °C). What the ends do decides the notes:
//!
//! * An **open** end lets the air spill out, so the pressure there stays at
//!   room pressure: a pressure **node**.
//! * A **closed** end stops the air moving, so pressure piles up there: a
//!   pressure **antinode**.
//!
//! An **open–open** pipe (a flute, an open organ pipe) fits half-wavelengths,
//! just like a string, and plays every harmonic: `fₙ = n·c/2L`.
//!
//! A **closed–open** pipe (a stopped organ pipe, a clarinet, a bottle) fits
//! *quarter*-wavelengths. Its fundamental `c/4L` is an octave below an open
//! pipe of the same length, and it plays only the **odd** harmonics
//! `(2n−1)·c/4L`, which gives it its hollow sound.
//!
//! ## End correction
//!
//! The pressure node sits a little *outside* an open end, because the air
//! just beyond the opening still moves with the column. For an unflanged
//! pipe of radius `r` the node is `0.61·r` beyond the end (Levine &
//! Schwinger, 1948), so the pipe sounds as if it were that much longer. The
//! simulation runs the column over this **effective length**.

use simbiguity_core::Seconds;

use crate::error::{positive, WaveError};
use crate::line::{End, Line, LineInput, LineParams};

/// The speed of sound in dry air at 20 °C, in metres per second.
pub const SPEED_OF_SOUND: f64 = 343.0;

/// How far beyond an open, unflanged end the pressure node sits, as a
/// multiple of the pipe's radius (Levine & Schwinger).
pub const END_CORRECTION: f64 = 0.61;

/// What is at one end of a [`Pipe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeEnd {
    /// Open to the room: a pressure node, `0.61·r` beyond the end.
    Open,
    /// Stopped: a pressure antinode right at the end.
    Closed,
}

impl PipeEnd {
    fn boundary(self) -> End {
        match self {
            PipeEnd::Open => End::Fixed,
            PipeEnd::Closed => End::Free,
        }
    }
}

/// How to build a [`Pipe`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipeParams {
    /// The pipe's physical length in metres.
    pub length: f64,
    /// Its inner radius in metres (sets the end correction).
    pub radius: f64,
    /// The left end.
    pub left: PipeEnd,
    /// The right end.
    pub right: PipeEnd,
    /// Speed of sound in m/s; [`SPEED_OF_SOUND`] for air.
    pub speed_of_sound: f64,
    /// Damping rate in 1/s, standing in for sound radiated and lost to the walls.
    pub damping: f64,
    /// Steps per second; one step per audio sample.
    pub sample_rate: f64,
}

impl PipeParams {
    /// A pipe in air with no damping, stepped at `sample_rate`.
    pub fn new(
        length: f64,
        radius: f64,
        left: PipeEnd,
        right: PipeEnd,
        sample_rate: f64,
    ) -> PipeParams {
        PipeParams {
            length,
            radius,
            left,
            right,
            speed_of_sound: SPEED_OF_SOUND,
            damping: 0.0,
            sample_rate,
        }
    }

    /// How many ends are open (0, 1 or 2).
    pub fn open_ends(&self) -> u32 {
        u32::from(self.left == PipeEnd::Open) + u32::from(self.right == PipeEnd::Open)
    }

    /// The acoustic length: the physical length plus `0.61·r` per open end.
    pub fn effective_length(&self) -> f64 {
        self.length + END_CORRECTION * self.radius * f64::from(self.open_ends())
    }

    /// True when exactly one end is closed: the quarter-wave, odd-harmonic case.
    pub fn is_stopped(&self) -> bool {
        self.left != self.right
    }

    /// The textbook frequency of the `n`-th resonance (1 = fundamental):
    /// `n·c/2L` with both ends alike, `(2n−1)·c/4L` with one closed.
    pub fn resonance(&self, n: u32) -> f64 {
        let n = f64::from(n);
        let l = self.effective_length();
        if self.is_stopped() {
            (2.0 * n - 1.0) * self.speed_of_sound / (4.0 * l)
        } else {
            n * self.speed_of_sound / (2.0 * l)
        }
    }

    /// The physical length that makes this kind of pipe sound `frequency`,
    /// after the end correction is taken off. A pipe maker's calculation.
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] if the frequency is not positive or
    /// so high that the pipe would need a negative length.
    pub fn length_for(&self, frequency: f64) -> Result<f64, WaveError> {
        positive(frequency, "frequency")?;
        let waves = if self.is_stopped() { 4.0 } else { 2.0 };
        let acoustic = self.speed_of_sound / (waves * frequency);
        let physical = acoustic - END_CORRECTION * self.radius * f64::from(self.open_ends());
        positive(
            physical,
            "frequency (pipe would be shorter than its end correction)",
        )
    }
}

/// An air column. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipe {
    params: PipeParams,
    line: Line,
}

impl Pipe {
    /// Builds a silent pipe. The grid is the finest the CFL limit allows at
    /// one step per sample.
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] for a non-positive length, speed or
    /// sample rate, a negative radius, or a pipe too short to grid.
    pub fn new(params: PipeParams) -> Result<Pipe, WaveError> {
        positive(params.length, "length")?;
        positive(params.speed_of_sound, "speed of sound")?;
        positive(params.sample_rate, "sample rate")?;
        crate::error::non_negative(params.radius, "radius")?;
        let l = params.effective_length();
        let segments =
            simbiguity_math::float::floor(l * params.sample_rate / params.speed_of_sound);
        if !(2.0..=1.0e6).contains(&segments) {
            return Err(WaveError::InvalidParameter(
                "segments (pipe too short or too long for this sample rate)",
            ));
        }
        let line = Line::new(LineParams {
            length: l,
            wave_speed: params.speed_of_sound,
            segments: segments as usize,
            dt: 1.0 / params.sample_rate,
            damping: params.damping,
            stiffness: 0.0,
            left: params.left.boundary(),
            right: params.right.boundary(),
        })?;
        Ok(Pipe { params, line })
    }

    /// The parameters this pipe was built from.
    pub fn params(&self) -> &PipeParams {
        &self.params
    }

    /// The pressure in the column (relative to room pressure), node by node
    /// across the effective length.
    pub fn line(&self) -> &Line {
        &self.line
    }

    /// Puffs a smooth pressure pulse in near the left end, which excites
    /// every resonance the pipe has (the low ones most): a tap on the pipe,
    /// or the first breath.
    pub fn blow(&mut self, amplitude: f64) {
        use simbiguity_core::Simulation;
        let l = self.params.effective_length();
        self.line.apply(LineInput::Pulse {
            position: 0.15 * l,
            width: l / 10.0,
            amplitude,
        });
    }

    /// Where the pipe's microphone sits, as a fraction of the effective
    /// length from the left end. No resonance below the 14th has a pressure
    /// node there, so it hears every note the pipe can play.
    pub const MICROPHONE: f64 = 0.07;

    /// What a microphone just inside the left end hears: the pressure there.
    pub fn listen(&self) -> f64 {
        let x = Self::MICROPHONE * self.params.effective_length();
        self.line.sample(x).unwrap_or(0.0)
    }

    /// Advances one step (one audio sample).
    pub fn advance(&mut self) {
        self.line.advance();
    }
}

impl simbiguity_core::Simulation for Pipe {
    type State = Line;
    type Input = LineInput;

    fn step(&mut self, dt: Seconds) {
        self.line.step(dt);
    }

    fn apply(&mut self, input: LineInput) {
        self.line.apply(input);
    }

    fn state(&self) -> &Line {
        &self.line
    }
}

impl simbiguity_core::Snapshot for Pipe {
    type Snapshot = Pipe;

    fn snapshot(&self) -> Pipe {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Pipe) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{self, SAMPLE_RATE};
    use alloc::vec::Vec;

    fn pipe(p: PipeParams) -> Pipe {
        Pipe::new(p).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Blows into the pipe and records `seconds` of what its microphone hears.
    fn record(mut p: Pipe, seconds: f64) -> Vec<f64> {
        p.blow(1.0);
        (0..(seconds * SAMPLE_RATE) as usize)
            .map(|_| {
                p.advance();
                p.listen()
            })
            .collect()
    }

    /// The acceptance test for stopped pipes. Close one end of a 60 cm pipe
    /// and it fits quarter-wavelengths, so only odd multiples of its
    /// fundamental can ring: f, 3f, 5f, … We record the simulated pipe and
    /// measure the 2nd harmonic (2f), which must be under 2% of the
    /// fundamental, while the 3rd harmonic is clearly there.
    #[test]
    fn closed_pipe_has_only_odd_harmonics() {
        let params = PipeParams::new(0.6, 0.02, PipeEnd::Closed, PipeEnd::Open, SAMPLE_RATE);
        let f = params.resonance(1);
        let sound = record(pipe(params), 0.5);
        let a = |freq: f64| audio::amplitude_at(&sound, SAMPLE_RATE, freq);
        // Plan: relative amplitude of the 2nd harmonic is 0, within ±2%.
        const EXPECTED: f64 = 0.0;
        const TOLERANCE: f64 = 0.02;
        let second = a(2.0 * f) / a(f);
        assert!(
            (second - EXPECTED).abs() <= TOLERANCE,
            "2nd harmonic at {second} of the fundamental"
        );
        assert!(a(3.0 * f) / a(f) > 0.05, "3rd harmonic missing");
    }

    /// The acceptance test for the end correction. Middle C (C4) is
    /// 261.6 Hz. An open pipe of radius 2 cm needs an acoustic length of
    /// c/2f = 343 / 523.2 = 0.6556 m, but each open end adds 0.61·r = 1.22 cm,
    /// so the pipe maker cuts it 2.44 cm shorter, to 0.6312 m. Simulating that
    /// pipe must sound 261.6 Hz within 1%. Without the correction it would
    /// sound 3.9% sharp.
    #[test]
    fn open_pipe_with_end_correction() {
        let design = PipeParams::new(1.0, 0.02, PipeEnd::Open, PipeEnd::Open, SAMPLE_RATE);
        let length = design.length_for(261.6).unwrap_or(f64::NAN);
        assert!((length - 0.631_181).abs() < 1e-5, "length {length}");
        let params = PipeParams { length, ..design };
        let sound = record(pipe(params), 0.5);
        let f = audio::peak_frequency(&sound, SAMPLE_RATE, 200.0, 320.0).unwrap_or(f64::NAN);
        assert!((f - 261.6).abs() < 2.616, "measured {f} Hz");
        assert!(SPEED_OF_SOUND / (2.0 * length) > 1.03 * 261.6);
    }

    /// Closing one end of a pipe drops it an octave: a 60 cm stopped pipe's
    /// fundamental c/4L is half the open pipe's c/2L (ignoring the ends'
    /// corrections, which here have radius zero).
    #[test]
    fn a_stopped_pipe_sounds_an_octave_lower() {
        let open = PipeParams::new(0.6, 0.0, PipeEnd::Open, PipeEnd::Open, SAMPLE_RATE);
        let stopped = PipeParams::new(0.6, 0.0, PipeEnd::Closed, PipeEnd::Open, SAMPLE_RATE);
        assert!((open.resonance(1) - 343.0 / 1.2).abs() < 1e-9);
        assert!((stopped.resonance(1) - open.resonance(1) / 2.0).abs() < 1e-9);
        // The stopped pipe's series runs 1, 3, 5 × its fundamental.
        assert!((stopped.resonance(3) - 5.0 * stopped.resonance(1)).abs() < 1e-9);
    }

    /// The end correction counts open ends: 0.61·r for each. A 2 cm pipe
    /// gains 2.44 cm open at both ends, 1.22 cm with one closed, and nothing
    /// closed at both.
    #[test]
    fn effective_length_adds_a_correction_per_open_end() {
        let at = |l, r| PipeParams::new(0.5, 0.02, l, r, SAMPLE_RATE).effective_length();
        assert!((at(PipeEnd::Open, PipeEnd::Open) - 0.5244).abs() < 1e-12);
        assert!((at(PipeEnd::Closed, PipeEnd::Open) - 0.5122).abs() < 1e-12);
        assert!((at(PipeEnd::Closed, PipeEnd::Closed) - 0.5).abs() < 1e-12);
    }

    /// Counting ends: an open pipe has two open ends, a stopped pipe one, a
    /// pipe closed at both ends none. Only the pipe with exactly one closed
    /// end is "stopped" (the quarter-wave, odd-harmonic case): closed at
    /// both ends, it fits half-wavelengths again, like an open pipe.
    #[test]
    fn open_ends_and_stopped_pipes() {
        let p = |l, r| PipeParams::new(0.5, 0.02, l, r, SAMPLE_RATE);
        assert_eq!(p(PipeEnd::Open, PipeEnd::Open).open_ends(), 2);
        assert_eq!(p(PipeEnd::Closed, PipeEnd::Open).open_ends(), 1);
        assert_eq!(p(PipeEnd::Closed, PipeEnd::Closed).open_ends(), 0);
        assert!(!p(PipeEnd::Open, PipeEnd::Open).is_stopped());
        assert!(p(PipeEnd::Open, PipeEnd::Closed).is_stopped());
        assert!(!p(PipeEnd::Closed, PipeEnd::Closed).is_stopped());
    }

    /// A frequency so high that the pipe would be shorter than its own end
    /// correction has no real pipe, and zero hertz has none either.
    #[test]
    fn length_for_refuses_impossible_notes() {
        let design = PipeParams::new(1.0, 0.02, PipeEnd::Open, PipeEnd::Open, SAMPLE_RATE);
        assert!(design.length_for(20_000.0).is_err());
        assert!(design.length_for(0.0).is_err());
    }

    /// A pipe too short to hold two grid cells at the audio rate (1 mm) is
    /// refused, as is a negative radius.
    #[test]
    fn unbuildable_pipes_are_refused() {
        assert!(Pipe::new(PipeParams::new(
            0.001,
            0.0,
            PipeEnd::Open,
            PipeEnd::Open,
            SAMPLE_RATE
        ))
        .is_err());
        assert!(Pipe::new(PipeParams::new(
            0.5,
            -0.01,
            PipeEnd::Open,
            PipeEnd::Open,
            SAMPLE_RATE
        ))
        .is_err());
    }
}
