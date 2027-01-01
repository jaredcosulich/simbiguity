//! Measuring what the simulations did: the note a recording plays, the
//! slice of it a spectrum looks at, and the fringe spacing on the tank's
//! screen. Plain functions over plain data, so each is tested natively.

use simbiguity_waves::audio::{self, SAMPLE_RATE};
use simbiguity_waves::{fringe_spacing, DoubleSlit, Tank};

/// Periods of steady pattern to average before reporting a fringe spacing.
pub const AVERAGE_PERIODS: f64 = 2.0;

/// First zero `j_{0,1}` of the Bessel function `J_0`.
pub const BESSEL_J01: f64 = 2.404_825_557_695_773;

/// First zero `j_{1,1}` of the Bessel function `J_1`.
pub const BESSEL_J11: f64 = 3.831_705_970_207_512_5;

/// Textbook inharmonic overtone ratio `f_{1,1} / f_{0,1} = j_{1,1} / j_{0,1}`
/// for a circular drum.
pub const DRUM_OVERTONE_RATIO: f64 = BESSEL_J11 / BESSEL_J01;

/// Minimum simulated time (in periods of the lowest mode) before reporting a
/// resonant tank's measured overtone ratio.
pub const RESONANT_MIN_PERIODS: f64 = 8.0;

/// Minimum amplitude ratio of the overtone peak relative to the fundamental
/// peak required before reporting an overtone ratio (prevents a dead-centre
/// strike with no nodal-diameter mode from locking onto spectral sidelobes).
const OVERTONE_MIN_RELATIVE_AMPLITUDE: f64 = 0.05;

/// How far either side of the textbook note to look for the measured one:
/// half an octave (a factor of √2).
const HALF_OCTAVE: f64 = core::f64::consts::SQRT_2;

/// Measures the overtone frequency ratio `f_high / f_low` from a probe time
/// series sampled every `dt_sample` seconds using [`audio::peak_frequency`]
/// and [`audio::amplitude_at`].
///
/// Returns `None` until at least [`RESONANT_MIN_PERIODS`] periods of
/// `f_low_expected` have been recorded, or if the overtone peak is absent
/// (for instance when a circular drum is struck dead centre).
pub fn measured_overtone_ratio(
    samples: &[f64],
    dt_sample: f64,
    f_low_expected: f64,
    f_high_expected: f64,
) -> Option<f64> {
    if samples.len() < 32
        || !(dt_sample > 0.0 && f_low_expected > 0.0 && f_high_expected > f_low_expected)
    {
        return None;
    }
    let duration = (samples.len() - 1) as f64 * dt_sample;
    if duration < RESONANT_MIN_PERIODS / f_low_expected {
        return None;
    }
    let sample_rate = 1.0 / dt_sample;
    let f_low = audio::peak_frequency(
        samples,
        sample_rate,
        f_low_expected * 0.75,
        f_low_expected * 1.25,
    )?;
    let mag_low = audio::amplitude_at(samples, sample_rate, f_low);
    let f_high = audio::peak_frequency(
        samples,
        sample_rate,
        f_high_expected * 0.85,
        f_high_expected * 1.15,
    )?;
    let mag_high = audio::amplitude_at(samples, sample_rate, f_high);
    if mag_low <= 0.0 || mag_high < OVERTONE_MIN_RELATIVE_AMPLITUDE * mag_low {
        return None;
    }
    Some(f_high / f_low)
}

/// The fundamental heard in `recorded`: the loudest frequency within half an
/// octave of the `expected` textbook one, using the first half second.
/// `None` if nothing has been recorded.
pub fn measured_fundamental(recorded: &[f64], expected: f64) -> Option<f64> {
    let window = recorded.len().min((SAMPLE_RATE / 2.0) as usize);
    audio::peak_frequency(
        &recorded[..window],
        SAMPLE_RATE,
        expected / HALF_OCTAVE,
        expected * HALF_OCTAVE,
    )
}

/// The part of a recording a spectrum is computed over: the first quarter
/// second, which is plenty to separate harmonics a few hertz apart and keeps
/// the chart quick to draw.
pub fn spectrum_window(recorded: &[f64]) -> &[f64] {
    &recorded[..recorded.len().min((SAMPLE_RATE / 4.0) as usize)]
}

/// Ramps the last 50 ms down to silence, so a recording that stops while
/// the string still rings ends softly instead of with a click.
pub fn fade_out(samples: &mut [f32]) {
    let n = samples.len().min((SAMPLE_RATE * 0.05) as usize);
    let start = samples.len() - n;
    for (k, s) in samples[start..].iter_mut().enumerate() {
        *s *= 1.0 - k as f32 / n as f32;
    }
}

/// The fringe spacing on the screen of a [`DoubleSlit`] tank, in metres.
/// `None` until the pattern has `settled` and been averaged for
/// [`AVERAGE_PERIODS`] periods, or if fewer than three bright fringes show.
pub fn measured_spacing(tank: &Tank, setup: &DoubleSlit, settled: bool) -> Option<f64> {
    let period = setup.wavelength / DoubleSlit::WAVE_SPEED;
    let ready = setup.settle_time() + AVERAGE_PERIODS * period;
    if !settled || tank.time() < ready {
        return None;
    }
    let profile = tank.screen(setup.screen_x()).ok()?;
    fringe_spacing(&profile, tank.params().spacing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn tone(frequency: f64, seconds: f64) -> Vec<f64> {
        (0..(seconds * SAMPLE_RATE) as usize)
            .map(|i| (2.0 * core::f64::consts::PI * frequency * i as f64 / SAMPLE_RATE).sin())
            .collect()
    }

    /// A 196 Hz tone (the G below middle C) is measured as 196 Hz when the
    /// textbook expects 200 Hz: the search looks half an octave either side,
    /// about 141 to 283 Hz, so a slightly flat note is still found.
    #[test]
    fn measured_fundamental_finds_a_note_near_the_expected_one() {
        let f = measured_fundamental(&tone(196.0, 1.0), 200.0).unwrap_or(f64::NAN);
        assert!((f - 196.0).abs() < 0.05, "{f}");
    }

    /// Nothing recorded means nothing to measure.
    #[test]
    fn measured_fundamental_of_silence_is_none() {
        assert_eq!(measured_fundamental(&[], 110.0), None);
    }

    /// The spectrum looks at the first quarter second: 11 025 samples of a
    /// 1 s recording, and all of a shorter one.
    #[test]
    fn spectrum_window_is_a_quarter_second() {
        assert_eq!(spectrum_window(&[0.0; 44_100]).len(), 11_025);
        assert_eq!(spectrum_window(&[0.0; 100]).len(), 100);
    }

    /// The fade leaves the start alone and ramps the last 50 ms (2205
    /// samples) from full volume down toward zero, so playback ends without
    /// a click.
    #[test]
    fn fade_out_ramps_the_last_fifty_milliseconds() {
        let mut s = [1.0_f32; 10_000];
        fade_out(&mut s);
        assert_eq!(s[0], 1.0);
        assert_eq!(s[10_000 - 2205], 1.0);
        assert!((s[10_000 - 1102] - 0.5).abs() < 0.01);
        assert!(s[9_999] < 1e-3);
    }

    /// A recording shorter than the fade is faded over its whole length, and
    /// an empty one is left alone instead of dividing by zero.
    #[test]
    fn fade_out_handles_short_recordings() {
        let mut short = [1.0_f32; 4];
        fade_out(&mut short);
        assert_eq!(short, [1.0, 0.75, 0.5, 0.25]);
        fade_out(&mut []);
    }

    /// Before the ripples have reached the screen and settled there is no
    /// fringe spacing to report: the demo shows "waves on their way" instead
    /// of a misleading number.
    #[test]
    fn no_fringe_spacing_before_the_pattern_settles() {
        let setup = DoubleSlit {
            wavelength: 0.04,
            separation: 0.2,
            slit_width: 0.02,
            screen_distance: 0.9,
            half_height: 0.45,
            cells_per_wavelength: 10.0,
            courant: 0.6,
        };
        let tank = setup.build().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(measured_spacing(&tank, &setup, false), None);
        assert_eq!(measured_spacing(&tank, &setup, true), None);
    }

    /// `measured_overtone_ratio` recovers the Bessel ratio 1.59334 from a
    /// two-tone drum recording, waits until at least `RESONANT_MIN_PERIODS`
    /// periods have elapsed, returns `None` when the overtone is absent (as
    /// in a dead-centre strike), and rejects invalid inputs.
    #[test]
    fn measured_overtone_ratio_recovers_bessel_ratio_and_guards_edges() {
        let dt = 0.01;
        let f01 = 0.85053;
        let f11 = 1.35519;
        let two_tone: Vec<f64> = (0..1800)
            .map(|k| {
                let t = k as f64 * dt;
                (2.0 * core::f64::consts::PI * f01 * t).cos()
                    + 0.6 * (2.0 * core::f64::consts::PI * f11 * t).cos()
            })
            .collect();
        let got = measured_overtone_ratio(&two_tone, dt, f01, f11).unwrap_or(f64::NAN);
        assert!(
            (got - DRUM_OVERTONE_RATIO).abs() < 0.005,
            "expected ~{DRUM_OVERTONE_RATIO:.5}, got {got:.5}"
        );

        // Fewer than RESONANT_MIN_PERIODS periods yields None.
        assert_eq!(
            measured_overtone_ratio(&two_tone[..500], dt, f01, f11),
            None
        );

        // Pure fundamental (no overtone) yields None.
        let axisym: Vec<f64> = (0..1800)
            .map(|k| (2.0 * core::f64::consts::PI * f01 * k as f64 * dt).cos())
            .collect();
        assert_eq!(measured_overtone_ratio(&axisym, dt, f01, f11), None);

        // Degenerate or invalid arguments return None.
        assert_eq!(measured_overtone_ratio(&[1.0; 10], dt, f01, f11), None);
        assert_eq!(measured_overtone_ratio(&two_tone, 0.0, f01, f11), None);
        assert_eq!(measured_overtone_ratio(&two_tone, dt, f11, f01), None);
        assert_eq!(measured_overtone_ratio(&[0.0; 1800], dt, f01, f11), None);
    }
}
