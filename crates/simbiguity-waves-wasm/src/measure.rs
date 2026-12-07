//! Measuring what the simulations did: the note a recording plays, the
//! slice of it a spectrum looks at, and the fringe spacing on the tank's
//! screen. Plain functions over plain data, so each is tested natively.

use simbiguity_waves::audio::{self, SAMPLE_RATE};
use simbiguity_waves::{fringe_spacing, DoubleSlit, Tank};

/// Periods of steady pattern to average before reporting a fringe spacing.
pub const AVERAGE_PERIODS: f64 = 2.0;

/// How far either side of the textbook note to look for the measured one:
/// half an octave (a factor of √2).
const HALF_OCTAVE: f64 = core::f64::consts::SQRT_2;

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
}
