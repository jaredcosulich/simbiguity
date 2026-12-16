//! Quickstart example for `simbiguity-hurricanes`.
//!
//! Run with:
//! `cargo run -p simbiguity-hurricanes --example hurricanes_quickstart`

use simbiguity_core::{Seconds, Simulation};
use simbiguity_hurricanes::{
    coriolis_parameter, kaplan_demaria_decay, potential_intensity, HollandVortex, Storm,
    StormConfig, StormEnvironment,
};
use simbiguity_math::Vec2;

fn main() {
    let f20 = coriolis_parameter(20.0);
    let vortex = HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
    let pi = potential_intensity(0.9, 300.0, 200.0, 12_000.0).expect("valid PI");
    let inland_24h = kaplan_demaria_decay(100.0, 24.0);

    println!("f(20N)           = {f20:.6e} s^-1");
    println!(
        "V_grad(R_m)      = {:.2} m/s",
        vortex.gradient_wind_at(40_000.0)
    );
    println!("p(R_m)           = {:.2} hPa", vortex.pressure_at(40_000.0));
    println!("Emanuel PI       = {pi:.2} m/s");
    println!("24 h inland wind = {inland_24h:.2} kt");

    let mut storm =
        Storm::new(StormConfig::default(), StormEnvironment::default(), 42).expect("valid storm");
    for _ in 0..6 {
        storm.step(Seconds(3600.0));
    }
    let surge = storm.surge_at(Vec2::new(60_000.0, 0.0));
    println!(
        "After 6 h: {} ({:.1} m/s, {:.1} hPa), coastal surge = {:.2} m",
        storm.category().label(),
        storm.state().vmax_m_s,
        storm.state().central_pressure_hpa,
        surge.total_m
    );
}
