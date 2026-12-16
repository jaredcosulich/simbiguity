//! # Surf quickstart: Airy dispersion, Iribarren breaking, and 2D beach surf
//!
//! Evaluates exact Airy gravity-wave dispersion, classifies a steep plunging
//! beach break via the Iribarren surf-similarity number (`ξ₀ = tan β / √(H₀ / L₀)`),
//! verifies McCowan depth-limited breaking (`H_b / h_b ≈ 0.78`), and steps a
//! deterministic `SurfZone` with `Snapshot::restore`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-surf --example surf_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_surf::{
    breaking_onset_planar, classify_breaker, deep_wavelength, iribarren_from_period, wavenumber,
    BreakerType, SurfError, SurfParams, SurfZone, GRAVITY, MCCOWAN_GAMMA,
};

struct Quickstart {
    iribarren: f64,
    breaker_type: BreakerType,
    breaking_ratio: f64,
    dispersion_rel_err: f64,
    restored_time: f64,
}

fn run() -> Result<Quickstart, SurfError> {
    let period_s = 10.0;
    let omega = 2.0 * core::f64::consts::PI / period_s;
    let l0 = deep_wavelength(period_s);
    let h_mid = 0.15 * l0;
    let k = wavenumber(omega, h_mid);
    let dispersion_rel_err =
        (omega * omega - GRAVITY * k * (k * h_mid).tanh()).abs() / (omega * omega);

    let iribarren = iribarren_from_period(0.10, 1.6, period_s);
    let breaker_type = classify_breaker(iribarren);
    let (h_b, h_wave) = breaking_onset_planar(1.5, period_s, 0.0, MCCOWAN_GAMMA);
    let breaking_ratio = h_wave / h_b;

    let mut sim = SurfZone::planar(SurfParams {
        width: 48,
        height: 12,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: period_s,
        offshore_angle_rad: 0.0,
        beach_slope: 0.06,
        gamma_b: MCCOWAN_GAMMA,
        ..SurfParams::default()
    })?;
    let snap = sim.snapshot();
    for _ in 0..10 {
        sim.step(Seconds(0.1));
    }
    sim.restore(&snap);
    let restored_time = sim.state().time;

    Ok(Quickstart {
        iribarren,
        breaker_type,
        breaking_ratio,
        dispersion_rel_err,
        restored_time,
    })
}

fn main() -> Result<(), SurfError> {
    let q = run()?;
    println!("Coastal surf quickstart (T = 10 s, tan β = 0.10, H₀ = 1.6 m)");
    println!(
        "  Iribarren number:  {:.3} ({:?})",
        q.iribarren, q.breaker_type
    );
    println!("  McCowan H_b / h_b: {:.4} (target 0.78)", q.breaking_ratio);
    println!(
        "  Dispersion error:  {:.2e} (<= 1e-6)",
        q.dispersion_rel_err
    );
    println!("  Restored time:     {:.2} s", q.restored_time);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies coastal Airy dispersion residual, plunging Iribarren
    /// classification, McCowan breaking ratio, and Snapshot::restore.
    #[test]
    fn surf_quickstart_matches_coastal_laws() {
        let q = run().expect("surf quickstart parameters are valid");
        assert!(q.dispersion_rel_err <= 1e-6);
        assert_eq!(q.breaker_type, BreakerType::Plunging);
        assert!((q.breaking_ratio - 0.78).abs() <= 0.03);
        assert_eq!(q.restored_time, 0.0);
    }
}
