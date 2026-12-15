//! # Rivers quickstart: Manning uniform flow and well-balanced lake at rest
//!
//! Evaluates Manning's open-channel uniform-flow equation
//! `u = (1 / n) * R^(2/3) * S^(1/2)` for a clean gravel-bed channel
//! (`ManningSurface::GravelBed`, `n = 0.030`, `R = 1.0 m`, `S = 0.001`,
//! textbook `1.0541 m/s`, matching
//! `friction::tests::analytic_manning_formula_matches_benchmark`), and steps a
//! `16 × 16` `RiverField` filled to a flat lake surface over submerged bumps
//! and a dry central island (matching `field::tests::lake_at_rest_stays_still`)
//! to verify zero spurious drift (`max_speed <= 1e-12 m/s`), exact volume
//! conservation, and `Snapshot::restore`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-rivers --example rivers_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_rivers::{manning_uniform_velocity, ManningSurface, RiverField, RiversError};

struct Quickstart {
    manning_velocity: f64,
    initial_volume: f64,
    final_volume: f64,
    max_drift_speed: f64,
    restored_time: f64,
}

fn run() -> Result<Quickstart, RiversError> {
    let manning_n = ManningSurface::GravelBed.manning_n();
    let manning_velocity = manning_uniform_velocity(manning_n, 1.0, 0.001);

    let (w, h) = (16usize, 16usize);
    let mut bed = vec![0.0; w * h];
    for z in 0..h {
        for x in 0..w {
            let dx = x as f64 / w as f64 - 0.5;
            let dz = z as f64 / h as f64 - 0.5;
            let island = if dx * dx + dz * dz < 0.03 { 3.5 } else { 0.0 };
            let bump = 0.8 * ((x % 5) as f64 / 4.0) + 0.5 * ((z % 3) as f64 / 2.0);
            bed[z * w + x] = bump + island;
        }
    }

    let mut field = RiverField::new(w, h, &bed, 1.0, manning_n)?;
    field.fill_to_surface(2.0);
    let initial_snap = field.snapshot();
    let initial_volume = field.water_volume();

    for _ in 0..20 {
        field.step(Seconds(0.05));
    }
    let max_drift_speed = field.max_speed();
    let final_volume = field.water_volume();

    field.restore(&initial_snap);
    let restored_time = field.state().time();

    Ok(Quickstart {
        manning_velocity,
        initial_volume,
        final_volume,
        max_drift_speed,
        restored_time,
    })
}

fn main() -> Result<(), RiversError> {
    let q = run()?;
    println!("Shallow-water hydraulics (Manning gravel bed n = 0.030, R = 1 m, S = 0.001)");
    println!(
        "  Manning uniform speed: {:.4} m/s (textbook 1.0541 m/s)",
        q.manning_velocity
    );
    println!(
        "  lake-at-rest max speed: {:.3e} m/s (textbook 0.0 m/s, <= 1e-12)",
        q.max_drift_speed
    );
    println!(
        "  basin water volume:    {:.4} m^3 -> {:.4} m^3 (conserved)",
        q.initial_volume, q.final_volume
    );
    println!(
        "  snapshot restore time: {:.2} s (expected 0.00 s)",
        q.restored_time
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gravel-bed Manning uniform flow (n = 0.03, R = 1 m, S = 0.001) equals
    /// 1.0541 m/s, and a 16x16 bumpy lake with a dry island stays at rest to
    /// <= 1e-12 m/s while conserving volume and restoring cleanly from a snapshot.
    #[test]
    fn manning_velocity_and_lake_at_rest_match_textbook() {
        let q = run().expect("rivers quickstart parameters are valid");
        assert!(
            (q.manning_velocity - 1.054_092_553_389_459_8).abs() < 1e-12,
            "manning velocity = {}",
            q.manning_velocity
        );
        assert!(
            q.max_drift_speed <= 1e-12,
            "lake drifted to max_speed = {:e} m/s",
            q.max_drift_speed
        );
        assert!(q.initial_volume > 0.0);
        assert!(
            (q.final_volume - q.initial_volume).abs() / q.initial_volume <= 1e-12,
            "volume drift: initial={}, final={}",
            q.initial_volume,
            q.final_volume
        );
        assert_eq!(q.restored_time, 0.0);
    }
}
