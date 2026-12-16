//! # Snow quickstart: Stefan's law pond ice growth
//!
//! Evaluates Stefan's closed-form freezing law
//! `h(t) = sqrt(2 * k_ice * delta_T * t / (rho_ice * L_f))` for bare freshwater
//! ice at `-10 °C` (`k_ice = 2.2 W/(m·K)`, `rho_ice = 917 kg/m³`,
//! `L_f = 334 kJ/kg`), then steps a `SnowCover` simulation in 1-hour steps
//! through 1 day (`11.14 cm`) and 4 days (`22.28 cm`, exact `h ∝ sqrt(t)`
//! doubling), taking a `Snapshot` at each milestone. Matches
//! `tests::stefan_ice_after_one_day_minus_10c` and
//! `tests::ice_thickness_grows_as_sqrt_time`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-snow --example snow_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_snow::{
    stefan_thickness, SnowCover, SnowElement, SnowError, SnowInput, WeatherInputs,
    DEFAULT_ICE_CONDUCTIVITY, DEFAULT_ICE_DENSITY, LATENT_HEAT_FUSION_J_PER_KG,
};

struct Quickstart {
    analytic_day1_cm: f64,
    simulated_day1_cm: f64,
    simulated_day4_cm: f64,
    sqrt_time_ratio: f64,
}

fn run() -> Result<Quickstart, SnowError> {
    let day_s = 86_400.0;
    let analytic_day1_cm = stefan_thickness(
        10.0,
        day_s,
        DEFAULT_ICE_CONDUCTIVITY,
        DEFAULT_ICE_DENSITY,
        LATENT_HEAT_FUSION_J_PER_KG,
    ) * 100.0;

    let ground = SnowElement::new(Vec3::Y, 1.0)?;
    let mut cover = SnowCover::new(vec![ground])?;
    cover.apply(SnowInput::Weather(WeatherInputs {
        air_temp_c: -10.0,
        precip_mm_per_h: 0.0,
        ..WeatherInputs::default()
    }));

    for _ in 0..24 {
        cover.step(Seconds(3600.0));
    }
    let day1_snap = cover.snapshot();
    let simulated_day1_cm = day1_snap.state().ice.thickness_cm();

    for _ in 0..72 {
        cover.step(Seconds(3600.0));
    }
    let day4_snap = cover.snapshot();
    let simulated_day4_cm = day4_snap.state().ice.thickness_cm();

    Ok(Quickstart {
        analytic_day1_cm,
        simulated_day1_cm,
        simulated_day4_cm,
        sqrt_time_ratio: simulated_day4_cm / simulated_day1_cm,
    })
}

fn main() -> Result<(), SnowError> {
    let q = run()?;
    println!("Stefan's law bare pond ice growth at -10 °C");
    println!(
        "  1-day analytic thickness:  {:.4} cm (textbook 11.14 cm)",
        q.analytic_day1_cm
    );
    println!(
        "  1-day SnowCover snapshot:  {:.4} cm (24 hourly steps)",
        q.simulated_day1_cm
    );
    println!(
        "  4-day SnowCover snapshot:  {:.4} cm (textbook 22.28 cm)",
        q.simulated_day4_cm
    );
    println!(
        "  4-day / 1-day ratio:       {:.6}   (textbook sqrt(4) = 2.000000)",
        q.sqrt_time_ratio
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At -10 °C with standard freshwater constants, bare pond ice reaches
    /// 11.14 cm after 1 day (matching Stefan's closed-form law) and doubles to
    /// 22.28 cm after 4 days (h proportional to sqrt(t)).
    #[test]
    fn stefan_ice_growth_matches_closed_form_and_sqrt_time() {
        let q = run().expect("snow quickstart parameters are valid");
        assert!(
            (q.simulated_day1_cm - 11.1).abs() / 11.1 < 0.01,
            "1-day ice = {:.4} cm",
            q.simulated_day1_cm
        );
        assert!(
            (q.simulated_day1_cm - q.analytic_day1_cm).abs() < 1e-10,
            "simulated ({}) vs analytic ({})",
            q.simulated_day1_cm,
            q.analytic_day1_cm
        );
        assert!(
            (q.sqrt_time_ratio - 2.0).abs() < 1e-10,
            "4-day / 1-day ratio = {}",
            q.sqrt_time_ratio
        );
    }
}
