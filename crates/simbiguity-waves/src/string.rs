//! A vibrating string held at both ends: a guitar, harp or piano string.
//!
//! ## The physics
//!
//! A string under tension `T` with mass per metre `ρ` carries waves at speed
//! `c = √(T/ρ)`. Held at both ends, only waves that fit a whole number of
//! half-wavelengths survive, so the string rings at
//!
//! ```text
//! fₙ = n · c / 2L        (n = 1, 2, 3, …)
//! ```
//!
//! the **harmonic series**. A 65 cm guitar A string with `c = 143 m/s` sounds
//! `143 / 1.3 = 110 Hz`. Where you pluck decides the mix: pluck at the middle
//! and every even harmonic (which has a node there) is missing.
//!
//! Real strings also bend a little. Stiffness `κ` pushes the n-th harmonic
//! sharp by a factor `√(1 + B·n²)` with `B = π²κ²/(c²L²)`, which is why piano
//! tuners stretch their octaves.

use simbiguity_core::Seconds;

use crate::error::{non_negative, positive, WaveError};
use crate::line::{End, Line, LineInput, LineParams};
use crate::string_prewarp::{discrete_mode_frequency, fletcher_frequency, search_audio_stiff_grid};

/// How to build a [`WaveString`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StringParams {
    /// Length between the two fixed ends, in metres.
    pub length: f64,
    /// Physical wave speed `c = √(T/ρ)` in metres per second.
    pub wave_speed: f64,
    /// Damping rate in 1/s (amplitude falls as `e^(−σt)`); zero rings forever.
    pub damping: f64,
    /// Physical bending stiffness `κ` in m²/s; zero is an ideal flexible string.
    pub stiffness: f64,
    /// Number of grid segments.
    pub segments: usize,
    /// Solver time step in seconds. When `substeps == 1` at audio rate, this
    /// is one audio sample: `1 / sample_rate`.
    pub dt: f64,
    /// Internal solver substeps per [`WaveString::advance`] call (minimum 1).
    pub substeps: usize,
    /// Optional pre-warped `(wave_speed, stiffness)` passed to the discrete
    /// leapfrog grid so its discrete modes match the physical Fletcher
    /// partials. `None` runs the solver with the physical parameters directly.
    pub solver_warp: Option<(f64, f64)>,
}

impl Default for StringParams {
    fn default() -> Self {
        Self {
            length: 0.0,
            wave_speed: 0.0,
            damping: 0.0,
            stiffness: 0.0,
            segments: 0,
            dt: 0.0,
            substeps: 1,
            solver_warp: None,
        }
    }
}

impl StringParams {
    /// Parameters for an audio-rate string: one step per sample, and the
    /// finest grid the CFL limit allows (`segments = ⌊L·rate/c⌋`, so the
    /// Courant number is as close to the exact value 1 as it can be).
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] for a non-positive length, speed or
    /// sample rate, or a string too short to fit two segments.
    pub fn for_audio(
        length: f64,
        wave_speed: f64,
        sample_rate: f64,
    ) -> Result<StringParams, WaveError> {
        positive(length, "length")?;
        positive(wave_speed, "wave speed")?;
        positive(sample_rate, "sample rate")?;
        let segments = simbiguity_math::float::floor(length * sample_rate / wave_speed);
        if !(2.0..=1.0e6).contains(&segments) {
            return Err(WaveError::InvalidParameter(
                "segments (string too short or too long for this sample rate)",
            ));
        }
        Ok(StringParams {
            length,
            wave_speed,
            damping: 0.0,
            stiffness: 0.0,
            segments: segments as usize,
            dt: 1.0 / sample_rate,
            substeps: 1,
            solver_warp: None,
        })
    }

    /// Parameters for an audio-rate stiff string (such as a steel piano wire):
    /// picks a segment count, internal substep count `substeps`, and
    /// pre-warped solver `(c', κ')` so `C'² + 4μ'² ≤ 1` and the discrete
    /// partials match Fletcher's stiff-string formula within 1 cent while
    /// [`WaveString::advance`] still steps one audio sample.
    ///
    /// When `stiffness == 0.0`, returns the exact same flexible-string grid as
    /// [`StringParams::for_audio`] (`substeps = 1`, no pre-warp).
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] for a non-positive length, speed or
    /// sample rate, a negative or non-finite stiffness, or a string that
    /// cannot fit at least two stable segments at `sample_rate`.
    pub fn for_audio_stiff(
        length: f64,
        wave_speed: f64,
        stiffness: f64,
        sample_rate: f64,
    ) -> Result<StringParams, WaveError> {
        positive(length, "length")?;
        positive(wave_speed, "wave speed")?;
        non_negative(stiffness, "stiffness")?;
        positive(sample_rate, "sample rate")?;
        if stiffness == 0.0 {
            return Self::for_audio(length, wave_speed, sample_rate);
        }
        let base_segments = simbiguity_math::float::floor(length * sample_rate / wave_speed);
        if base_segments > 1.0e6 {
            return Err(WaveError::InvalidParameter(
                "segments (string too short or too long for this sample rate)",
            ));
        }
        search_audio_stiff_grid(length, wave_speed, stiffness, sample_rate)
    }

    /// The wave speed of a string with `tension` newtons and `linear_density`
    /// kilograms per metre: `c = √(T/ρ)`.
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] if either is not positive.
    pub fn wave_speed_from_tension(tension: f64, linear_density: f64) -> Result<f64, WaveError> {
        positive(tension, "tension")?;
        positive(linear_density, "linear density")?;
        Ok(simbiguity_math::float::sqrt(tension / linear_density))
    }
}

/// A string fixed at both ends. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct WaveString {
    line: Line,
    substeps: usize,
    physical_wave_speed: f64,
    physical_stiffness: f64,
}

impl WaveString {
    /// Builds a string at rest.
    ///
    /// # Errors
    /// Anything [`Line::new`] refuses, notably [`WaveError::CflViolated`]
    /// when `dt` is too large for the grid, or [`WaveError::InvalidParameter`]
    /// if `substeps == 0`.
    pub fn new(params: StringParams) -> Result<WaveString, WaveError> {
        if params.substeps == 0 {
            return Err(WaveError::InvalidParameter("substeps (need at least 1)"));
        }
        positive(params.wave_speed, "wave speed")?;
        non_negative(params.stiffness, "stiffness")?;
        let (line_speed, line_stiffness) = params
            .solver_warp
            .unwrap_or((params.wave_speed, params.stiffness));
        let line = Line::new(LineParams {
            length: params.length,
            wave_speed: line_speed,
            segments: params.segments,
            dt: params.dt,
            damping: params.damping,
            stiffness: line_stiffness,
            left: End::Fixed,
            right: End::Fixed,
        })?;
        Ok(WaveString {
            line,
            substeps: params.substeps,
            physical_wave_speed: params.wave_speed,
            physical_stiffness: params.stiffness,
        })
    }

    /// The textbook frequency of harmonic `n` (1 = the fundamental),
    /// including the stiffness stretch: `n·c/2L·√(1 + B·n²)`.
    ///
    /// Always reports the physical (un-warped) Fletcher partial even when the
    /// underlying grid is pre-warped for audio-rate accuracy.
    pub fn harmonic(&self, n: u32) -> f64 {
        fletcher_frequency(
            self.line.params().length,
            self.physical_wave_speed,
            self.physical_stiffness,
            n,
        )
    }

    /// The frequency of harmonic `n` (1 = the fundamental) produced by the
    /// leapfrog solver on this string's grid:
    /// `f_num = (1 / (π·dt)) · asin(√(C²·sin²(θ) + 4μ²·sin⁴(θ)))`, with
    /// `θ = n·π / (2·segments)`.
    ///
    /// For an ideal string (`stiffness = 0`) at `C = 1`, this equals
    /// [`WaveString::harmonic`] for every resolved mode `n < segments`. At
    /// `C < 1`, numerical dispersion pulls the discrete frequency flat
    /// relative to the textbook pitch.
    pub fn discrete_harmonic(&self, n: u32) -> f64 {
        let p = self.line.params();
        let dx = self.line.dx();
        let mu = if p.stiffness > 0.0 {
            p.stiffness * p.dt / (dx * dx)
        } else {
            0.0
        };
        discrete_mode_frequency(p.segments, p.dt, self.line.courant(), mu, n)
    }

    /// The fundamental frequency `c/2L` (with any stiffness stretch).
    pub fn fundamental(&self) -> f64 {
        self.harmonic(1)
    }

    /// Number of internal solver substeps taken per [`WaveString::advance`].
    pub fn substeps(&self) -> usize {
        self.substeps
    }

    /// Plucks the string at `position` metres from the left end.
    pub fn pluck(&mut self, position: f64, amplitude: f64) {
        use simbiguity_core::Simulation;
        self.line.apply(LineInput::Pluck {
            position,
            amplitude,
        });
    }

    /// The underlying 1D medium (displacement, energy, sampling).
    pub fn line(&self) -> &Line {
        &self.line
    }

    /// Advances one audio sample (`substeps` internal solver steps).
    pub fn advance(&mut self) {
        for _ in 0..self.substeps {
            self.line.advance();
        }
    }
}

impl simbiguity_core::Simulation for WaveString {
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

impl simbiguity_core::Snapshot for WaveString {
    type Snapshot = WaveString;

    fn snapshot(&self) -> WaveString {
        self.clone()
    }

    fn restore(&mut self, snapshot: &WaveString) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{self, SAMPLE_RATE};
    use alloc::vec::Vec;

    /// The guitar A string from the module docs: 65 cm, waves at 143 m/s.
    fn guitar_a() -> WaveString {
        let p = StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        WaveString::new(p).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Plucks at `at` (a fraction of the length) and records `seconds` of the
    /// displacement at a pickup 13% along, one sample per step.
    fn record(mut s: WaveString, at: f64, seconds: f64) -> Vec<f64> {
        let length = s.line().params().length;
        s.pluck(at * length, 0.005);
        let n = (seconds * SAMPLE_RATE) as usize;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            s.advance();
            out.push(s.line().sample(0.13 * length).unwrap_or(0.0));
        }
        out
    }

    /// The acceptance test for strings. A 65 cm string with waves at
    /// 143 m/s should sound c/2L = 143 / 1.3 = 110 Hz, the A two octaves
    /// below concert pitch. We pluck the simulated string, record what a
    /// pickup hears for half a second, and find the loudest frequency near
    /// 110 Hz. It must be within 0.5% of the textbook.
    #[test]
    fn string_fundamental_frequency() {
        let s = guitar_a();
        assert!((s.fundamental() - 110.0).abs() < 1e-9);
        let sound = record(s, 0.2, 0.5);
        let f = audio::peak_frequency(&sound, SAMPLE_RATE, 80.0, 140.0).unwrap_or(f64::NAN);
        assert!((f - 110.0).abs() <= 0.55, "measured {f} Hz");
    }

    /// Pluck a string exactly in the middle and every even harmonic, which
    /// has a node there, is missing: 220 Hz is far quieter than 110 Hz and
    /// 330 Hz. Pluck at a fifth of the way along and 220 Hz is back.
    #[test]
    fn plucking_the_middle_silences_even_harmonics() {
        let middle = record(guitar_a(), 0.5, 0.5);
        let a = |s: &[f64], f: f64| audio::amplitude_at(s, SAMPLE_RATE, f);
        assert!(a(&middle, 220.0) < 0.02 * a(&middle, 110.0));
        assert!(a(&middle, 330.0) > 0.05 * a(&middle, 110.0));
        let fifth = record(guitar_a(), 0.2, 0.5);
        assert!(a(&fifth, 220.0) > 0.2 * a(&fifth, 110.0));
    }

    /// The acceptance test for the solver. With no damping, the scheme's
    /// discrete energy must stay put: after 10 seconds (441 000 steps) of a
    /// plucked string ringing, it has drifted by less than one part in a
    /// million. A leak here would mean the solver is quietly adding or losing
    /// energy, and every sound would slowly swell or fade for no reason.
    #[test]
    fn string_energy_without_damping() {
        let mut s = guitar_a();
        s.pluck(0.2 * 0.65, 0.005);
        s.advance();
        let e0 = s.line().energy();
        for _ in 0..(10.0 * SAMPLE_RATE) as usize {
            s.advance();
        }
        let drift = (s.line().energy() - e0).abs() / e0;
        assert!(drift < 1e-6, "relative drift {drift}");
    }

    /// The same holds for a stiff (piano-like) string: the bending term has
    /// its own energy, and the total is still conserved over a second.
    #[test]
    fn stiff_string_energy_is_conserved() {
        let mut p =
            StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        p.segments = 150;
        p.stiffness = 0.01;
        let mut s = WaveString::new(p).unwrap_or_else(|e| panic!("{e}"));
        s.pluck(0.2 * 0.65, 0.005);
        s.advance();
        let e0 = s.line().energy();
        for _ in 0..SAMPLE_RATE as usize {
            s.advance();
        }
        assert!((s.line().energy() - e0).abs() / e0 < 1e-6);
    }

    /// Stiffness stretches harmonics sharp by √(1 + B·n²): each harmonic is
    /// a little more than n times the fundamental, and the gap grows with n.
    /// A perfectly flexible string has them at exactly n·110 Hz.
    #[test]
    fn stiffness_makes_high_harmonics_sharp() {
        let flexible = guitar_a();
        assert!((flexible.harmonic(5) - 550.0).abs() < 1e-9);
        let mut p =
            StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        p.segments = 150;
        p.stiffness = 0.01;
        let stiff = WaveString::new(p).unwrap_or_else(|e| panic!("{e}"));
        let f1 = stiff.fundamental();
        assert!(stiff.harmonic(5) > 5.0 * f1);
        assert!(stiff.harmonic(10) / (10.0 * f1) > stiff.harmonic(5) / (5.0 * f1));
    }

    /// Mersenne's law: a string at 100 N with 0.01 kg per metre carries waves
    /// at √(T/ρ) = √10 000 = 100 m/s. Zero tension has no answer.
    #[test]
    fn wave_speed_from_tension_is_root_t_over_rho() {
        assert_eq!(
            StringParams::wave_speed_from_tension(100.0, 0.01),
            Ok(100.0)
        );
        assert!(StringParams::wave_speed_from_tension(0.0, 0.01).is_err());
    }

    /// `for_audio` picks the finest grid the CFL limit allows: ⌊L·rate/c⌋ =
    /// ⌊0.65 × 44 100 / 143⌋ = 200 segments, a Courant number just under 1.
    /// A string too short to hold two segments is refused.
    #[test]
    fn for_audio_chooses_the_finest_stable_grid() {
        let p = StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(p.segments, 200);
        let c = WaveString::new(p)
            .map(|s| s.line().courant())
            .unwrap_or(f64::NAN);
        assert!(c <= 1.0 && c > 0.99, "{c}");
        assert!(StringParams::for_audio(0.001, 143.0, SAMPLE_RATE).is_err());
    }

    /// At `C = 1`, `discrete_harmonic(n)` equals the ideal `harmonic(n)` across
    /// resolved modes; at `C = 0.5`, numerical dispersion pulls the discrete
    /// pitch flat to the closed-form leapfrog frequency.
    #[test]
    fn discrete_harmonic_matches_ideal_at_courant_one_and_flattens_below() {
        let length = 1.0;
        let wave_speed = 100.0;
        let segments = 32;
        let dx = length / segments as f64;

        let exact_cfl = WaveString::new(StringParams {
            length,
            wave_speed,
            segments,
            dt: dx / wave_speed,
            ..StringParams::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(exact_cfl.discrete_harmonic(0), 0.0);
        for n in 1..=8 {
            let ideal = exact_cfl.harmonic(n);
            let disc = exact_cfl.discrete_harmonic(n);
            let rel = (disc - ideal).abs() / ideal;
            assert!(rel < 1e-12, "n={n}: discrete={disc} ideal={ideal}");
        }

        let half_cfl = WaveString::new(StringParams {
            length,
            wave_speed,
            segments,
            dt: 0.5 * dx / wave_speed,
            ..StringParams::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let pi = core::f64::consts::PI;
        for n in 1..=4 {
            let ideal = half_cfl.harmonic(n);
            let disc = half_cfl.discrete_harmonic(n);
            assert!(disc < ideal, "n={n}: expected flat detuning");
            let expected = (0.5 * (f64::from(n) * pi / (2.0 * segments as f64)).sin()).asin()
                / (pi * half_cfl.line().params().dt);
            assert!(
                (disc - expected).abs() / expected < 1e-12,
                "n={n}: discrete={disc} expected={expected}"
            );
        }

        // Stiff string: discrete frequency includes the 4μ²·sin⁴(θ) bending term
        // and exceeds the flexible discrete frequency at high harmonics.
        let stiff = WaveString::new(StringParams {
            length: 0.65,
            wave_speed: 143.0,
            stiffness: 0.01,
            segments: 150,
            dt: 1.0 / SAMPLE_RATE,
            ..StringParams::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let flex_same_grid = WaveString::new(StringParams {
            length: 0.65,
            wave_speed: 143.0,
            segments: 150,
            dt: 1.0 / SAMPLE_RATE,
            ..StringParams::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(stiff.discrete_harmonic(5) > flex_same_grid.discrete_harmonic(5));
    }

    /// `for_audio_stiff` collapses to `for_audio` verbatim when stiffness is
    /// zero: one step per sample and no solver pre-warp.
    #[test]
    fn for_audio_stiff_matches_for_audio_at_zero_stiffness() {
        let expected =
            StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        let got = StringParams::for_audio_stiff(0.65, 143.0, 0.0, SAMPLE_RATE)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(got, expected);
        assert_eq!(got.substeps, 1);
        assert_eq!(got.solver_warp, None);
    }

    /// `for_audio_stiff` refuses negative or non-finite stiffness as well as
    /// non-positive length, speed, or sample rate.
    #[test]
    fn for_audio_stiff_refuses_invalid_parameters() {
        assert_eq!(
            StringParams::for_audio_stiff(0.62, 324.4212, -0.1, SAMPLE_RATE),
            Err(WaveError::InvalidParameter("stiffness"))
        );
        assert_eq!(
            StringParams::for_audio_stiff(0.62, 324.4212, f64::NAN, SAMPLE_RATE),
            Err(WaveError::InvalidParameter("stiffness"))
        );
        assert_eq!(
            StringParams::for_audio_stiff(0.62, 324.4212, f64::INFINITY, SAMPLE_RATE),
            Err(WaveError::InvalidParameter("stiffness"))
        );
        assert!(StringParams::for_audio_stiff(0.0, 324.4212, 1.26, SAMPLE_RATE).is_err());
        assert!(StringParams::for_audio_stiff(0.62, 0.0, 1.26, SAMPLE_RATE).is_err());
        assert!(StringParams::for_audio_stiff(0.62, 324.4212, 1.26, 0.0).is_err());
    }

    /// `WaveString::new` refuses `substeps == 0` and negative physical
    /// stiffness so callers cannot construct a frozen or unphysical string.
    #[test]
    fn wave_string_refuses_zero_substeps_and_invalid_physical_params() {
        let mut p =
            StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        p.substeps = 0;
        assert!(matches!(
            WaveString::new(p),
            Err(WaveError::InvalidParameter(_))
        ));

        let mut bad_stiff =
            StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap_or_else(|e| panic!("{e}"));
        bad_stiff.stiffness = -1.0;
        assert_eq!(
            WaveString::new(bad_stiff),
            Err(WaveError::InvalidParameter("stiffness"))
        );
    }

    /// Acceptance test: the audio-rate steel C4 piano wire uses at most 200
    /// node updates per audio sample (`segments * substeps <= 200`), matching
    /// the cost of the 200-segment guitar string.
    #[test]
    fn for_audio_stiff_costs_no_more_than_the_guitar_string() {
        let p = StringParams::for_audio_stiff(0.62, 324.4212, 1.261886, SAMPLE_RATE)
            .unwrap_or_else(|e| panic!("{e}"));
        let cost = p.segments * p.substeps;
        assert!(
            cost <= 200,
            "expected segments*substeps <= 200, got {}*{}={cost}",
            p.segments,
            p.substeps
        );
        let s = WaveString::new(p).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(s.substeps(), p.substeps);
    }

    /// On a pre-warped audio-rate piano string, `harmonic(n)` continues to
    /// report the physical Fletcher frequency while `discrete_harmonic(n)`
    /// tracks the pre-warped leapfrog solver within 0.15 cents across the
    /// first ten partials.
    #[test]
    fn harmonic_reports_physical_fletcher_while_discrete_harmonic_tracks_warped_grid() {
        let p = StringParams::for_audio_stiff(0.62, 324.4212, 1.261886, SAMPLE_RATE)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(p.solver_warp.is_some());
        let s = WaveString::new(p).unwrap_or_else(|e| panic!("{e}"));
        assert!((s.harmonic(1) - 261.6808).abs() < 5e-4);
        assert!((s.harmonic(10) - 2666.6313).abs() < 5e-4);
        for n in 1..=10 {
            let phys = s.harmonic(n);
            let disc = s.discrete_harmonic(n);
            let cents = (1200.0 * (disc / phys).log2()).abs();
            assert!(
                cents <= 0.15,
                "n={n}: phys={phys} disc={disc} ({cents:.4} cents)"
            );
        }
    }

    /// `discrete_mode_frequency` returns 0 for mode 0, hits the exact Nyquist
    /// frequency `1 / (2·dt)` at `n = segments, C = 1`, clamps out-of-range
    /// `asin` arguments without producing NaN, and raises pitch when `mu > 0`.
    #[test]
    fn discrete_mode_frequency_handles_zero_nyquist_and_stiffness() {
        let dt = 1.0e-3;
        assert_eq!(discrete_mode_frequency(32, dt, 0.5, 0.0, 0), 0.0);

        let nyquist = 0.5 / dt;
        let at_nyquist = discrete_mode_frequency(32, dt, 1.0, 0.0, 32);
        assert!(
            (at_nyquist - nyquist).abs() < 1e-12,
            "at_nyquist={at_nyquist} expected={nyquist}"
        );

        let clamped = discrete_mode_frequency(32, dt, 1.0 + 1e-9, 0.0, 32);
        assert!(
            clamped.is_finite() && (clamped - nyquist).abs() < 1e-12,
            "clamped={clamped}"
        );

        let flex = discrete_mode_frequency(32, dt, 0.5, 0.0, 4);
        let stiff = discrete_mode_frequency(32, dt, 0.5, 0.2, 4);
        assert!(stiff > flex, "stiff={stiff} should exceed flex={flex}");
    }
}
