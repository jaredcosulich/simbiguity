//! # Weather quickstart: Magnus dew point, Espy cloud base, and sealed-jar saturation
//!
//! Evaluates the Magnus dew point at `20 °C, 50% RH` (`9.26 °C`, matching
//! `derived::tests::dew_point_at_twenty_degrees_half_humidity`) and Espy's
//! lifting condensation level at `T = 25 °C, Td = 15 °C` (`1250 m`, matching
//! `moist_acceptance::espy_cloud_base`), then steps an isothermal `ClosedJar`
//! simulation for one hour and takes a `Snapshot` to verify equilibrium
//! saturation (`RH = 1.0 ± 0.01`) and exact water-mass conservation (matching
//! `moist_acceptance::closed_jar_reaches_saturation`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-weather --example weather_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_weather::{
    dew_point, espy_lcl, lifting_condensation_level, ClosedJar, ClosedJarConfig, WeatherError,
};

struct Quickstart {
    dew_point_c: f64,
    espy_lcl_m: f64,
    exact_lcl_m: f64,
    initial_water_g: f64,
    final_water_g: f64,
    final_rh: f64,
}

fn run() -> Result<Quickstart, WeatherError> {
    let dew_point_c = dew_point(20.0, 0.5);
    let espy_lcl_m = espy_lcl(25.0, 15.0);
    let exact_lcl_m = lifting_condensation_level(25.0, 15.0);

    let mut jar = ClosedJar::new(ClosedJarConfig::ISOTHERMAL_JAR, 7)?;
    let initial_water_g = jar.state().total_water_g();
    for _ in 0..360 {
        jar.step(Seconds(10.0));
    }
    let snap = jar.snapshot();
    let st = snap.state();

    Ok(Quickstart {
        dew_point_c,
        espy_lcl_m,
        exact_lcl_m,
        initial_water_g,
        final_water_g: st.total_water_g(),
        final_rh: st.relative_humidity,
    })
}

fn main() -> Result<(), WeatherError> {
    let q = run()?;
    println!("Moist air thermodynamics and isothermal sealed-jar saturation");
    println!(
        "  Magnus dew point (20 °C, 50% RH): {:.2} °C   (textbook 9.26 °C)",
        q.dew_point_c
    );
    println!(
        "  Espy cloud base (25 °C / 15 °C):  {:.1} m (textbook 1250.0 m)",
        q.espy_lcl_m
    );
    println!(
        "  exact iterative LCL:              {:.1} m (textbook 1250 ± 60 m)",
        q.exact_lcl_m
    );
    println!(
        "  sealed jar equilibrium RH:        {:.4}   (textbook 1.0000 ± 0.01)",
        q.final_rh
    );
    println!(
        "  sealed jar total water mass:      {:.6} g -> {:.6} g (conserved)",
        q.initial_water_g, q.final_water_g
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Magnus dew point at 20 °C / 50% RH is 9.26 °C, Espy and exact LCL at
    /// 25 °C / 15 °C are near 1250 m, and a stepped isothermal ClosedJar
    /// saturates to RH = 1.0 ± 0.01 while conserving total water mass.
    #[test]
    fn dew_point_cloud_base_and_closed_jar_match_textbook() {
        let q = run().expect("weather quickstart parameters are valid");
        assert!(
            (q.dew_point_c - 9.26).abs() <= 0.05,
            "dew point = {:.3} °C",
            q.dew_point_c
        );
        assert!(
            (q.espy_lcl_m - 1250.0).abs() <= 1e-9,
            "Espy LCL = {:.3} m",
            q.espy_lcl_m
        );
        assert!(
            (q.exact_lcl_m - 1250.0).abs() <= 60.0,
            "exact LCL = {:.2} m",
            q.exact_lcl_m
        );
        assert!(
            (q.final_rh - 1.0).abs() <= 0.01,
            "final RH = {:.4}",
            q.final_rh
        );
        assert!(
            (q.final_water_g - q.initial_water_g).abs() < 1e-9,
            "mass drift: start={}, end={}",
            q.initial_water_g,
            q.final_water_g
        );
    }
}
