//! # Aurora quickstart: dipole loss cone, Boris energy conservation, and curtain
//!
//! Demonstrates three textbook magnetospheric results from `simbiguity-aurora`:
//!
//! - **Dipole loss cone** at `L = 2.5`, `100 km` altitude:
//!   `sin²(α_lc) = B_eq / B_atm`, giving `α_lc ≈ 11.57°` (see acceptance test
//!   `loss_cone_angle_matches_dipole_formula`)
//! - **Symplectic Boris pusher** on an equatorial `5 keV` electron at `L = 4.5`
//!   over 500 gyro-steps: kinetic energy drift `<= 1e-10` (see acceptance test
//!   `boris_integrator_conserves_kinetic_energy`)
//! - **Kelvin-Helmholtz `AuroraCurtainSim`** stepped via `Simulation::step`,
//!   with collisional quenching placing the `630.0 nm` oxygen red peak
//!   `>= 80 km` above the `557.7 nm` green peak (see acceptance tests
//!   `oxygen_red_peaks_above_green_by_quenching` and
//!   `aurora_curtain_deterministic`)
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-aurora --example aurora_quickstart
//! ```

use simbiguity_aurora::{
    AuroraConfig, AuroraCurtainSim, AuroraError, ChargedParticle, DipoleField,
    DEFAULT_ATMOSPHERE_ALT_KM,
};
use simbiguity_core::{Seconds, Simulation};

struct Quickstart {
    loss_cone_deg: f64,
    sin2_loss_cone: f64,
    field_ratio_eq_to_atm: f64,
    max_rel_energy_drift: f64,
    peak_green_km: f64,
    peak_red_km: f64,
    curtain_time_s: f64,
}

fn run() -> Result<Quickstart, AuroraError> {
    let dipole = DipoleField::earth();
    let l_shell = 2.5;
    let alpha_lc = dipole.loss_cone_angle_rad(l_shell, DEFAULT_ATMOSPHERE_ALT_KM)?;
    let lat_foot = dipole.footprint_latitude_rad(l_shell, DEFAULT_ATMOSPHERE_ALT_KM)?;
    let b_eq = dipole.field_magnitude_on_shell(l_shell, 0.0);
    let b_atm = dipole.field_magnitude_on_shell(l_shell, lat_foot);

    let mut electron =
        ChargedParticle::electron_at_equator(&dipole, 4.5, 5.0, 35.0_f64.to_radians())?;
    let k0 = electron.kinetic_energy_j();
    let mut max_rel_energy_drift = 0.0_f64;
    for _ in 0..500 {
        let dt = 0.12 / electron.gyrofrequency_rad_s(&dipole);
        electron.step_boris(&dipole, dt);
        let drift = (electron.kinetic_energy_j() - k0).abs() / k0;
        max_rel_energy_drift = max_rel_energy_drift.max(drift);
    }

    let config = AuroraConfig {
        ray_count: 32,
        kp_index: 7.0,
        electron_energy_kev: 10.5,
        shear_rate: 0.85,
        span: 112.0,
        seed: 0x0A05_0AA1,
    };
    let mut curtain = AuroraCurtainSim::new(config)?;
    for _ in 0..20 {
        curtain.step(Seconds(0.05));
    }
    let (peak_green_km, peak_red_km, _peak_violet_km) =
        curtain.state().emission_model().peak_altitudes_km();

    Ok(Quickstart {
        loss_cone_deg: alpha_lc.to_degrees(),
        sin2_loss_cone: alpha_lc.sin().powi(2),
        field_ratio_eq_to_atm: b_eq / b_atm,
        max_rel_energy_drift,
        peak_green_km,
        peak_red_km,
        curtain_time_s: curtain.state().time_s,
    })
}

fn main() -> Result<(), AuroraError> {
    let q = run()?;
    println!("Earth dipole loss cone at L = 2.5, 100 km precipitation altitude");
    println!(
        "  loss-cone angle α_lc:  {:.2}°  (sin² α_lc = {:.6}, B_eq/B_atm = {:.6})",
        q.loss_cone_deg, q.sin2_loss_cone, q.field_ratio_eq_to_atm
    );
    println!(
        "  Boris 500-step drift:  {:.2e}  (symplectic kinetic-energy conservation <= 1e-10)",
        q.max_rel_energy_drift
    );
    println!(
        "  substorm curtain ({:.2} s): 557.7 nm green peak {:.1} km, 630.0 nm red peak {:.1} km (Δ = {:.1} km >= 80 km)",
        q.curtain_time_s,
        q.peak_green_km,
        q.peak_red_km,
        q.peak_red_km - q.peak_green_km
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At L = 2.5, Earth's equatorial loss cone satisfies sin^2(alpha_lc) =
    /// B_eq / B_atm (~11.57 deg), the Boris pusher conserves electron kinetic
    /// energy to <= 1e-10, and collisional quenching places the 630 nm red
    /// aurora peak at least 80 km above the 557.7 nm green peak.
    #[test]
    fn dipole_loss_cone_boris_energy_and_red_above_green() {
        let q = run().expect("aurora quickstart parameters are valid");
        assert!(
            (q.sin2_loss_cone - q.field_ratio_eq_to_atm).abs() <= 1e-12,
            "sin^2(alpha_lc) = {} vs B_eq/B_atm = {}",
            q.sin2_loss_cone,
            q.field_ratio_eq_to_atm
        );
        assert!(
            (q.loss_cone_deg - 11.57).abs() < 0.05,
            "loss cone = {:.4} deg",
            q.loss_cone_deg
        );
        assert!(
            q.max_rel_energy_drift <= 1e-10,
            "Boris energy drift = {:.3e}",
            q.max_rel_energy_drift
        );
        assert!(
            q.peak_red_km - q.peak_green_km >= 80.0,
            "red ({:.1} km) - green ({:.1} km) < 80 km",
            q.peak_red_km,
            q.peak_green_km
        );
        assert!((q.curtain_time_s - 1.0).abs() < 1e-12);
    }
}
