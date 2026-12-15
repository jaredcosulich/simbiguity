//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-snow`.

use simbiguity_core::{Fingerprint, Rng, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_snow::{SnowCover, SnowElement, SnowInput, WeatherInputs};

const DT: Seconds = Seconds(600.0);

fn build_sim(scenario: u32, seed: u32) -> Option<SnowCover> {
    let mut rng = Rng::new(u64::from(seed));
    let specs: [(Vec3, f64, f64); 8] = [
        (Vec3::new(0.0, 1.0, 0.0), 1.0, 6.0),
        (Vec3::new(0.35, 0.93, 0.0), 0.95, 4.0),
        (Vec3::new(-0.35, 0.93, 0.0), 0.95, 4.0),
        (Vec3::new(0.0, 0.85, 0.52), 0.90, 3.5),
        (Vec3::new(0.0, 0.85, -0.52), 0.90, 3.5),
        (Vec3::new(0.82, 0.57, 0.0), 1.0, 2.5),
        (Vec3::new(0.0, 1.0, 0.0), 0.25, 2.0),
        (Vec3::new(0.15, 0.98, 0.1), 0.80, 5.0),
    ];
    let mut elements = Vec::with_capacity(specs.len());
    for (normal, sky, area) in specs {
        let depth = 0.05 + rng.range(0.0, 0.05);
        let elem = SnowElement::new(normal, sky)
            .ok()?
            .with_area(area)
            .ok()?
            .with_snow(depth, 140.0)
            .ok()?;
        elements.push(elem);
    }

    let mut sim = SnowCover::new(elements).ok()?.with_pond_element(0).ok()?;
    let weather = if scenario == 0 {
        WeatherInputs {
            air_temp_c: -4.5,
            precip_mm_per_h: 3.2,
            wind: Vec3::new(5.5, 0.0, 1.2),
            cloud_cover: 0.85,
            relative_humidity: 0.82,
            direct_solar_w_m2: 60.0,
            diffuse_solar_w_m2: 45.0,
            sun_direction: Vec3::new(0.3, 0.45, 0.84),
        }
    } else {
        WeatherInputs {
            air_temp_c: 2.5,
            precip_mm_per_h: 0.0,
            wind: Vec3::new(2.0, 0.0, 0.5),
            cloud_cover: 0.15,
            relative_humidity: 0.55,
            direct_solar_w_m2: 520.0,
            diffuse_solar_w_m2: 90.0,
            sun_direction: Vec3::new(0.2, 0.65, 0.73),
        }
    };
    sim.apply(SnowInput::Weather(weather));
    Some(sim)
}

fn fingerprint_sim(sim: &SnowCover) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.elapsed_s)
        .f64(st.ice.thickness_m)
        .f64(st.ice.freezing_degree_days)
        .f64(st.cumulative_runoff_mm)
        .f64(st.cumulative_rain_mm)
        .f64(st.cumulative_shed_mm);
    for e in &st.elements {
        fp.f64(e.depth_m)
            .f64(e.density_kg_m3)
            .f64(e.age_s)
            .f64(e.temperature_c)
            .f64(e.liquid_water_kg_m2)
            .f64(e.frost_kg_m2);
    }
    fp.finish()
}

/// Steps the snow cover simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the snow cover simulation `steps` times, verifies `Snapshot` replay
/// across `k` steps, and returns the post-replay fingerprint (or `0` on mismatch).
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    simbiguity_core::determinism::replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Verifies native snow determinism probe and snapshot replay against `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
