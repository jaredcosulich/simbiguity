//! # Waves quickstart: plucked guitar A string fundamental and energy conservation
//!
//! Builds a 65 cm lossless guitar A string with wave speed `c = 143 m/s`,
//! verifies its fundamental frequency `f1 = c / (2L) = 110 Hz`, plucks it, and
//! steps the string through [`Simulation::step`] and [`Snapshot`] to verify
//! discrete leapfrog energy conservation.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-waves --example waves_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_waves::audio::SAMPLE_RATE;
use simbiguity_waves::{StringParams, WaveError, WaveString};

struct Quickstart {
    fundamental_hz: f64,
    initial_energy: f64,
    final_energy: f64,
    steps: u64,
}

fn run() -> Result<Quickstart, WaveError> {
    let length_m = 0.65;
    let wave_speed_mps = 143.0;
    let params = StringParams::for_audio(length_m, wave_speed_mps, SAMPLE_RATE)?;
    let mut string = WaveString::new(params)?;
    let fundamental_hz = string.fundamental();

    string.pluck(0.2 * length_m, 0.005);
    string.step(Seconds(params.dt));
    let initial_energy = string.state().energy();

    for _ in 0..10 {
        string.step(Seconds(0.01));
    }
    let snap = string.snapshot();
    let final_energy = snap.state().energy();
    let steps = snap.state().steps();

    Ok(Quickstart {
        fundamental_hz,
        initial_energy,
        final_energy,
        steps,
    })
}

fn main() -> Result<(), WaveError> {
    let q = run()?;
    let rel_drift = (q.final_energy - q.initial_energy).abs() / q.initial_energy;
    println!("Guitar A string: L = 0.65 m, wave speed c = 143.0 m/s");
    println!(
        "  fundamental frequency: {:.4} Hz (textbook c / 2L = 110.0000 Hz)",
        q.fundamental_hz
    );
    println!(
        "  energy after {} steps: {:.6e} (relative drift {:.3e})",
        q.steps, q.final_energy, rel_drift
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 65 cm string with wave speed 143 m/s has exact fundamental
    /// `c / (2L) = 110 Hz`, and stepping a plucked lossless `WaveString` via
    /// `Simulation::step` conserves its discrete energy within 1e-6.
    #[test]
    fn guitar_a_string_fundamental_is_c_over_two_l() {
        let q = run().expect("audio-rate guitar string parameters are valid");
        assert!(
            (q.fundamental_hz - 110.0).abs() < 1e-9,
            "fundamental = {} Hz",
            q.fundamental_hz
        );
        assert!(q.steps > 4_000, "expected ~4411 steps, got {}", q.steps);
        assert!(q.initial_energy > 0.0, "plucked string must carry energy");
        let rel_drift = (q.final_energy - q.initial_energy).abs() / q.initial_energy;
        assert!(rel_drift < 1e-6, "relative energy drift = {rel_drift}");
    }
}
