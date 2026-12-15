//! # Quakes quickstart: Hanks–Kanamori magnitude, S−P lag, and stick-slip period
//!
//! Reproduces three worked seismology benchmarks from `tests/acceptance.rs`:
//!
//! - Hanks–Kanamori moment magnitude `Mw(1e18 N·m) = (2/3)(18 - 9.1) = 5.933`
//!   (`moment_magnitude_of_1e18`).
//! - Crustal S−P wave lag at `100 km` (`Vp = 6.0 km/s, Vs = 3.5 km/s`) equals
//!   `100/3.5 - 100/6.0 = 11.905 s` (`s_minus_p_time_at_100_km`).
//! - A stepped `SingleBlock` spring-block oscillator (`k = 4.0, Fs = 2.4,
//!   Fd = 1.0, v = 0.28`) matches the exact analytical stick period
//!   `T_stick = 2(Fs - Fd)/(k * v) = 2.500 s` (`single_block_stick_slip_period`)
//!   and restores cleanly from a `Snapshot`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-quakes --example quakes_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_quakes::{
    arrival_times_for_distance, moment_magnitude, QuakesError, SingleBlock, SingleBlockConfig,
    WaveModel,
};

struct Quickstart {
    mw_1e18: f64,
    sp_lag_100km_s: f64,
    theoretical_stick_s: f64,
    measured_stick_s: f64,
    slip_count: u64,
    restored_slip_count: u64,
}

fn run() -> Result<Quickstart, QuakesError> {
    let mw_1e18 = moment_magnitude(1.0e18)?;
    let wave_model = WaveModel::new(6.0, 3.5)?;
    let sp_lag_100km_s = arrival_times_for_distance(100.0, wave_model)?.s_minus_p_s;

    let mut block = SingleBlock::new(SingleBlockConfig::default())?;
    let theoretical_stick_s = block.theoretical_stick_period();
    for _ in 0..400 {
        block.step(Seconds(0.05));
    }
    let snap = block.snapshot();
    let slip_count = block.state().slip_count;

    block.step(Seconds(5.0));
    block.restore(&snap);
    let restored_slip_count = block.state().slip_count;
    let measured_stick_s =
        block
            .state()
            .last_stick_duration_s
            .ok_or(QuakesError::InsufficientData {
                reason: "no completed stick interval yet",
            })?;

    Ok(Quickstart {
        mw_1e18,
        sp_lag_100km_s,
        theoretical_stick_s,
        measured_stick_s,
        slip_count,
        restored_slip_count,
    })
}

fn main() -> Result<(), QuakesError> {
    let q = run()?;
    println!("Seismology formulas & single spring-block stick-slip");
    println!(
        "  Hanks-Kanamori Mw(1e18 N*m):  {:.4}   (textbook 5.9333)",
        q.mw_1e18
    );
    println!(
        "  crustal S-P lag at 100 km:    {:.4} s (textbook 11.9048 s)",
        q.sp_lag_100km_s
    );
    println!(
        "  stick period (simulated):     {:.6} s (textbook 2(Fs-Fd)/(k*v) = {:.6} s)",
        q.measured_stick_s, q.theoretical_stick_s
    );
    println!(
        "  completed slips:              {} (snapshot restored to {})",
        q.slip_count, q.restored_slip_count
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hanks–Kanamori `Mw(1e18 N·m)` is `5.933 ± 1e-3`, crustal S−P lag at
    /// `100 km` is `11.905 ± 1e-3 s`, and the stepped `SingleBlock` reproduces
    /// its analytical stick period `2.5 s` within `1e-6` relative error.
    #[test]
    fn moment_magnitude_sp_lag_and_stick_slip_period() {
        let q = run().expect("quakes quickstart parameters are valid");
        assert!(
            (q.mw_1e18 - 5.933).abs() <= 1e-3,
            "mw_1e18 = {:.6}",
            q.mw_1e18
        );
        assert!(
            (q.sp_lag_100km_s - 11.905).abs() <= 1e-3,
            "sp_lag_100km_s = {:.6}",
            q.sp_lag_100km_s
        );
        assert!(q.slip_count >= 3, "slip_count = {}", q.slip_count);
        assert_eq!(q.restored_slip_count, q.slip_count);
        let ratio = q.measured_stick_s / q.theoretical_stick_s;
        assert!(
            (ratio - 1.0).abs() <= 1e-6,
            "stick period ratio = {ratio:.12} (measured={}, theory={})",
            q.measured_stick_s,
            q.theoretical_stick_s
        );
    }
}
