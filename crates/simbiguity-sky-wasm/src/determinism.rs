//! Determinism probes and golden-fingerprint tests for `simbiguity-sky-wasm`.

use simbiguity_core::Fingerprint;
use simbiguity_sky::tides::{
    boston_station, equilibrium_components_jd, pensacola_station, predict_jd, san_francisco_station,
};
use simbiguity_sky::{night_sky, Place, UtcDateTime};

/// Evaluates hourly harmonic tide predictions, equilibrium tidal components,
/// and Krisciunas-Schaefer night-sky illumination and hashes all outputs.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let station = match scenario % 3 {
        0 => boston_station(),
        1 => pensacola_station(),
        _ => san_francisco_station(),
    };
    let start_hour = f64::from(seed % 24);
    let jd0 = UtcDateTime::new(2025, 6, 12, start_hour)
        .and_then(|dt| dt.julian_day())
        .unwrap_or(2_460_838.5);

    let mut fp = Fingerprint::new();
    let count = steps.min(64);
    for step in 0..=count {
        let jd = jd0 + f64::from(step) / 24.0;
        let height = predict_jd(&station, jd);
        let eq = equilibrium_components_jd(jd, &station.place);
        fp.f64(height)
            .f64(eq.total_m)
            .f64(eq.lunar_m)
            .f64(eq.solar_m)
            .f64(eq.lunar_zenith_deg)
            .f64(eq.solar_zenith_deg)
            .f64(eq.elongation_deg)
            .f64(eq.moon_distance_km);
    }

    let night_hour = 3.5 + 0.1 * f64::from(seed % 10);
    if let Ok(ns) = UtcDateTime::new(2025, 6, 12, night_hour)
        .and_then(|when| Place::new(35.65, -83.53).and_then(|place| night_sky(&when, &place)))
    {
        fp.f64(ns.moon.apparent_altitude)
            .f64(ns.moon.azimuth)
            .f64(ns.moon.phase.illuminated_fraction)
            .f64(ns.moon.phase.phase_angle)
            .f64(ns.moonlight.lux)
            .f64(ns.moonlight.lux_horizontal)
            .f64(ns.glow_lux)
            .f64(ns.horizontal_lux())
            .f64(ns.moonlight.color_temperature)
            .f64(ns.sun_elevation);
    }

    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs `probe` twice at `steps + k` and returns the digest when both runs
/// match bit-for-bit, or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    /// Verifies that the sky bridge's probe and replay exports match every
    /// golden case recorded in `determinism.toml`.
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
