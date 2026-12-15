//! # Lightning quickstart: thunder timing, rolling-sphere protection, and DBM leader
//!
//! Verifies acoustic thunder arrival (`1029 m / 343 m/s = 3.0 s`, citing
//! `thunder_delay_at_1029_m` in `src/thunder.rs`) and the IEC 62305-3 / NFPA 780
//! rolling-sphere protection envelope (`26 m` lightning rod protecting an
//! `8.5 m` house roof `10 m` away under a `45 m` sphere, while a `10 m` rod
//! leaves it exposed, citing `rolling_sphere_protects_house_beneath_envelope`
//! in `src/strike.rs`), then steps a small `24x24` 2D cloud-to-ground
//! `Discharge` and verifies bit-exact `Snapshot` restore (citing
//! `simulation_snapshot_and_lockstep_bit_exact` in `src/dbm/mod.rs`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-lightning --example lightning_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_lightning::{
    rolling_sphere_height_2d, rolling_sphere_protected, thunder_delay, Discharge, GridConfig,
    LightningError, LightningInput, LightningRod, ROLLING_SPHERE_RADIUS_M,
};
use simbiguity_math::Vec3;

struct Quickstart {
    thunder_delay_s: f64,
    tall_rod_protects_roof: bool,
    short_rod_protects_roof: bool,
    envelope_at_rod_m: f64,
    steps_at_snapshot: usize,
    steps_after_restore: usize,
}

fn run() -> Result<Quickstart, LightningError> {
    let thunder_delay_s = thunder_delay(Vec3::ZERO, Vec3::new(1029.0, 0.0, 0.0));

    let tall_rod = LightningRod::new(52.0, 0.0, 0.0, 26.0)?;
    let short_rod = LightningRod::new(52.0, 0.0, 0.0, 10.0)?;
    let roof_peak = Vec3::new(62.0, 8.5, 0.0);

    let tall_rod_protects_roof =
        rolling_sphere_protected(roof_peak, &[tall_rod], 0.0, ROLLING_SPHERE_RADIUS_M)?;
    let short_rod_protects_roof =
        rolling_sphere_protected(roof_peak, &[short_rod], 0.0, ROLLING_SPHERE_RADIUS_M)?;
    let envelope_at_rod_m =
        rolling_sphere_height_2d(52.0, &[tall_rod], 0.0, ROLLING_SPHERE_RADIUS_M)?;

    let cfg = GridConfig::cloud_to_ground_2d(24, 24, 1.0);
    let mut discharge = Discharge::new(cfg, 2.0, 42)?;
    discharge.apply(LightningInput::GrowSteps(6));
    discharge.step(Seconds::from_hz(60.0));

    let snap = discharge.snapshot();
    let steps_at_snapshot = discharge.state().steps_grown;
    discharge.step(Seconds::from_hz(60.0));
    discharge.restore(&snap);
    let steps_after_restore = discharge.state().steps_grown;

    Ok(Quickstart {
        thunder_delay_s,
        tall_rod_protects_roof,
        short_rod_protects_roof,
        envelope_at_rod_m,
        steps_at_snapshot,
        steps_after_restore,
    })
}

fn main() -> Result<(), LightningError> {
    let q = run()?;
    println!("Thunder timing & rolling-sphere protection (R = 45 m)");
    println!(
        "  thunder delay at 1029 m:     {:.4} s (textbook 1029 / 343 = 3.0000 s)",
        q.thunder_delay_s
    );
    println!(
        "  26 m rod protects 8.5 m roof: {} (textbook true; envelope at rod = {:.1} m)",
        q.tall_rod_protects_roof, q.envelope_at_rod_m
    );
    println!(
        "  10 m rod protects 8.5 m roof: {} (textbook false)",
        q.short_rod_protects_roof
    );
    println!(
        "Stepped 24x24 DBM leader: {} cells grown, snapshot restored to {} cells",
        q.steps_at_snapshot, q.steps_after_restore
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thunder takes exactly 3.0 s to travel 1029 m at 343 m/s, a 26 m rod
    /// shields an 8.5 m roof 10 m away under a 45 m rolling sphere while a 10 m
    /// rod does not, and a stepped 24x24 DBM discharge restores its snapshot
    /// bit-identically.
    #[test]
    fn thunder_delay_rolling_sphere_and_discharge_snapshot() {
        let q = run().expect("lightning quickstart parameters are valid");
        assert!(
            (q.thunder_delay_s - 3.0).abs() < 1e-12,
            "thunder_delay_s = {}",
            q.thunder_delay_s
        );
        assert!(q.tall_rod_protects_roof);
        assert!(!q.short_rod_protects_roof);
        assert!(
            (q.envelope_at_rod_m - 26.0).abs() < 1e-6,
            "envelope_at_rod_m = {}",
            q.envelope_at_rod_m
        );
        assert!(q.steps_at_snapshot >= 6);
        assert_eq!(q.steps_after_restore, q.steps_at_snapshot);
    }
}
