//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-weather-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_weather::{Climate, WeatherSim};

use crate::cloud_scene::CloudSceneView;

const DT: Seconds = Seconds(60.0);

fn build_sim(scenario: u32, seed: u32) -> Option<WeatherSim> {
    let start_hour = if scenario == 1 { 18.0 } else { 6.0 };
    WeatherSim::new(u64::from(seed), Climate::TEMPERATE_SPRING, start_hour).ok()
}

fn fingerprint_sim(sim: &WeatherSim) -> u64 {
    let w = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(w.hour)
        .u32(w.day)
        .f64(w.cloud_cover)
        .f64(w.rain_mm_per_h)
        .f64(w.wind.x)
        .f64(w.wind.y)
        .f64(w.gust_speed)
        .f64(w.temperature_c)
        .f64(w.dew_point_c)
        .f64(w.relative_humidity);
    fp.finish()
}

pub(crate) fn fingerprint_cloud_scene(view: &CloudSceneView) -> u64 {
    let c = &view.cloud_layer;
    let mut fp = Fingerprint::new();
    fp.f64(c.base_m)
        .f64(c.top_m)
        .f64(c.cover)
        .f64(c.time_s)
        .f64(c.extinction)
        .f64(c.sun_lux)
        .f64(c.sky_nits)
        .u32(c.frame_index)
        .f64(view.scene.ev100)
        .u8(u8::from(view.scene.medium.is_active()))
        .f64(view.scene.medium.extinction_at(Vec3::new(0.0, 20.0, 0.0)))
        .f64(view.camera.yaw)
        .f64(view.camera.pitch)
        .f64(view.camera.distance)
        .u32(view.cloud_volume.size);
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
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
