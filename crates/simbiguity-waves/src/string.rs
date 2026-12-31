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

use crate::error::{positive, WaveError};
use crate::line::{End, Line, LineInput, LineParams};

/// How to build a [`WaveString`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StringParams {
    /// Length between the two fixed ends, in metres.
    pub length: f64,
    /// Wave speed `c = √(T/ρ)` in metres per second.
    pub wave_speed: f64,
    /// Damping rate in 1/s (amplitude falls as `e^(−σt)`); zero rings forever.
    pub damping: f64,
    /// Bending stiffness `κ` in m²/s; zero is an ideal flexible string.
    pub stiffness: f64,
    /// Number of grid segments.
    pub segments: usize,
    /// Time step in seconds. For audio, one sample: `1 / sample_rate`.
    pub dt: f64,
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
        })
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
}

impl WaveString {
    /// Builds a string at rest.
    ///
    /// # Errors
    /// Anything [`Line::new`] refuses, notably [`WaveError::CflViolated`]
    /// when `dt` is too large for the grid.
    pub fn new(params: StringParams) -> Result<WaveString, WaveError> {
        let line = Line::new(LineParams {
            length: params.length,
            wave_speed: params.wave_speed,
            segments: params.segments,
            dt: params.dt,
            damping: params.damping,
            stiffness: params.stiffness,
            left: End::Fixed,
            right: End::Fixed,
        })?;
        Ok(WaveString { line })
    }

    /// The textbook frequency of harmonic `n` (1 = the fundamental),
    /// including the stiffness stretch: `n·c/2L·√(1 + B·n²)`.
    pub fn harmonic(&self, n: u32) -> f64 {
        let p = self.line.params();
        let n = f64::from(n);
        let pi = core::f64::consts::PI;
        let b = pi * pi * p.stiffness * p.stiffness
            / (p.wave_speed * p.wave_speed * p.length * p.length);
        n * p.wave_speed / (2.0 * p.length) * simbiguity_math::float::sqrt(1.0 + b * n * n)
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

    /// Advances one time step.
    pub fn advance(&mut self) {
        self.line.advance();
    }
}

/// Leapfrog discrete harmonic frequency in Hz for mode `n` on a fixed-fixed
/// grid of `segments` cells with time step `dt`, Courant number `courant`, and
/// stiffness number `mu = κ·dt/dx²`.
fn discrete_mode_frequency(segments: usize, dt: f64, courant: f64, mu: f64, n: u32) -> f64 {
    let pi = core::f64::consts::PI;
    let theta = f64::from(n) * pi / (2.0 * segments as f64);
    let s = simbiguity_math::float::abs(simbiguity_math::float::sin(theta));
    let arg = if mu > 0.0 {
        let s2 = s * s;
        simbiguity_math::float::sqrt(courant * courant * s2 + 4.0 * mu * mu * s2 * s2)
    } else {
        courant * s
    };
    let clamped = simbiguity_math::clamp_f64(arg, 0.0, 1.0);
    simbiguity_math::float::asin(clamped) / (pi * dt)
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
            damping: 0.0,
            stiffness: 0.0,
            segments,
            dt: dx / wave_speed,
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
            damping: 0.0,
            stiffness: 0.0,
            segments,
            dt: 0.5 * dx / wave_speed,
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
            damping: 0.0,
            stiffness: 0.01,
            segments: 150,
            dt: 1.0 / SAMPLE_RATE,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let flex_same_grid = WaveString::new(StringParams {
            length: 0.65,
            wave_speed: 143.0,
            damping: 0.0,
            stiffness: 0.0,
            segments: 150,
            dt: 1.0 / SAMPLE_RATE,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(stiff.discrete_harmonic(5) > flex_same_grid.discrete_harmonic(5));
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
