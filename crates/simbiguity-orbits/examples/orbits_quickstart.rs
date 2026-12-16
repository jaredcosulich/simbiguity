//! # Orbits & the solar system quickstart
//!
//! Integrates the J2000 Solar System for one sidereal year with Yoshida4,
//! computes an Earth-to-Mars Hohmann transfer, and locates the Sun–Earth L1
//! Lagrange point.
//!
//! ```text
//! cargo run -p simbiguity-orbits --example orbits_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_orbits::{
    hohmann, l1_distance_from_secondary, period, BodyId, OrbitsError, System, AU, DAY,
    GM_EARTH_MOON, GM_SUN,
};

fn run() -> Result<(f64, f64, f64), OrbitsError> {
    let mut sys = System::solar_system_j2000();
    let e0 = sys.energy();
    for _ in 0..365 {
        sys.step(Seconds(DAY));
    }
    let rel_err = ((sys.energy() - e0) / e0).abs();
    let earth_a = sys.osculating_elements(BodyId(3))?.a;
    let earth_period_d = period(earth_a, GM_SUN)? / DAY;
    let mars = hohmann(1.000_002_61 * AU, 1.523_710_34 * AU, GM_SUN)?;
    let mu_se = GM_EARTH_MOON / (GM_SUN + GM_EARTH_MOON);
    let _l1_km = l1_distance_from_secondary(mu_se, AU)? / 1000.0;
    Ok((earth_period_d, mars.total / 1000.0, rel_err))
}

fn main() -> Result<(), OrbitsError> {
    let (earth_period_d, mars_dv_km_s, rel_err) = run()?;
    println!(
        "Earth osculating period = {earth_period_d:.4} d, Earth->Mars Hohmann Δv = {mars_dv_km_s:.3} km/s, |ΔE/E0| = {rel_err:.2e}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The headless quickstart integrates one year of the solar system with
    /// tiny symplectic energy wobble and accurate Earth–Mars Hohmann Δv.
    #[test]
    fn quickstart_solar_system_and_hohmann() {
        let (period_d, dv_km_s, rel_err) = run().expect("quickstart succeeds");
        assert!((period_d - 365.256).abs() < 1.0);
        assert!((dv_km_s - 5.594).abs() < 0.01);
        assert!(rel_err < 1e-6);
    }
}
