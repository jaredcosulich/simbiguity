//! JSON readout formatting for the Watson & Lovelock [`Daisyworld`] scene.

use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_life::{Daisyworld, DaisyworldSweepPoint, CLASSIC_OPTIMUM_TEMP_C, ZERO_CELSIUS};

use crate::readouts::{push_kv_bool, push_kv_f, push_kv_str};

/// Summary of the viable daisy luminosity band across a sweep.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViableSweepSummary {
    /// Lowest luminosity where total daisy coverage exceeds `0.05`.
    pub viable_l_min: f64,
    /// Highest luminosity where total daisy coverage exceeds `0.05`.
    pub viable_l_max: f64,
    /// Temperature spread (`max - min` in kelvin) across the viable band.
    pub spread_k: f64,
}

/// Computes the viable luminosity band and temperature spread from `sweep`.
pub fn sweep_viable_summary(sweep: &[DaisyworldSweepPoint]) -> ViableSweepSummary {
    let mut min_t = f64::INFINITY;
    let mut max_t = f64::NEG_INFINITY;
    let mut viable_l_min = 0.0;
    let mut viable_l_max = 0.0;
    let mut found_viable = false;
    for pt in sweep {
        if pt.total_coverage > 0.05 {
            if !found_viable {
                viable_l_min = pt.luminosity;
                found_viable = true;
            }
            viable_l_max = pt.luminosity;
            if pt.planet_temp_c < min_t {
                min_t = pt.planet_temp_c;
            }
            if pt.planet_temp_c > max_t {
                max_t = pt.planet_temp_c;
            }
        }
    }
    ViableSweepSummary {
        viable_l_min,
        viable_l_max,
        spread_k: if found_viable { max_t - min_t } else { 0.0 },
    }
}

/// Classifies the current Daisyworld regime into a concise status sentence.
pub fn daisyworld_status(
    lifeless: bool,
    total_coverage: f64,
    black_coverage: f64,
    white_coverage: f64,
    bare_temp_c: f64,
) -> &'static str {
    if lifeless {
        "Lifeless bare planet — temperature climbs unchecked with the star"
    } else if total_coverage <= 0.01 {
        if bare_temp_c < CLASSIC_OPTIMUM_TEMP_C {
            "Too cold for daisies — frozen bare planet awaiting brighter sun"
        } else {
            "Thermal collapse — star too bright for any daisy to survive"
        }
    } else if black_coverage > 0.05 && white_coverage > 0.05 {
        "Self-regulating mix — black and white daisies hold temperature steady"
    } else if black_coverage >= white_coverage {
        "Black daisies dominate — absorbing sunlight to warm a cool young star"
    } else {
        "White daisies dominate — reflecting sunlight to cool a bright star"
    }
}

/// Writes JSON readouts for the Watson & Lovelock [`Daisyworld`] scene.
pub fn write_daisyworld_json(
    out: &mut String,
    world: &Daisyworld,
    sweep: &[DaisyworldSweepPoint],
    lifeless: bool,
) {
    out.clear();
    let (black, white) = if lifeless {
        (0.0, 0.0)
    } else {
        world.coverage()
    };
    let total = if lifeless {
        0.0
    } else {
        world.total_coverage()
    };
    let bare_ground = (1.0 - total).max(0.0);
    let bare_k = world.bare_temperature_k();
    let bare_c = bare_k - ZERO_CELSIUS;
    let planet_k = if lifeless {
        bare_k
    } else {
        world.planet_temperature_k()
    };
    let planet_c = planet_k - ZERO_CELSIUS;
    let albedo = if lifeless {
        world.state().params.ground_albedo
    } else {
        world.planetary_albedo()
    };
    let black_temp_c = world.local_temperature_c(0).unwrap_or(bare_c);
    let white_temp_c = world.local_temperature_c(1).unwrap_or(bare_c);
    let summary = sweep_viable_summary(sweep);
    let status = daisyworld_status(lifeless, total, black, white, bare_c);

    out.push_str("{\"scene\":\"daisyworld\"");
    push_kv_f(out, "luminosity", world.luminosity(), 3);
    push_kv_bool(out, "lifeless", lifeless);
    push_kv_f(out, "planet_temp_c", planet_c, 2);
    push_kv_f(out, "planet_temp_k", planet_k, 2);
    push_kv_f(out, "bare_temp_c", bare_c, 2);
    push_kv_f(out, "bare_temp_k", bare_k, 2);
    push_kv_f(out, "cooling_delta_c", planet_c - bare_c, 2);
    push_kv_f(out, "black_coverage", black, 4);
    push_kv_f(out, "white_coverage", white, 4);
    push_kv_f(out, "total_coverage", total, 4);
    push_kv_f(out, "bare_ground", bare_ground, 4);
    push_kv_f(out, "planetary_albedo", albedo, 4);
    push_kv_f(out, "black_temp_c", black_temp_c, 2);
    push_kv_f(out, "white_temp_c", white_temp_c, 2);
    push_kv_f(out, "sweep_temp_spread_k", summary.spread_k, 2);
    push_kv_f(out, "viable_l_min", summary.viable_l_min, 2);
    push_kv_f(out, "viable_l_max", summary.viable_l_max, 2);
    push_kv_str(out, "status", status);
    out.push('}');
}
