//! Stateless C-ABI exports for Nagylaki's closed-form step-cline reference
//! width and allele-frequency profile.

use crate::status;

fn map_f64_result(res: Result<f64, simbiguity_evolution::EvolutionError>) -> f64 {
    match res {
        Ok(v) => v,
        Err(e) => {
            status::set_display_error(&e);
            f64::NAN
        }
    }
}

/// Nagylaki's closed-form step-cline width `w = √(3m / s)` in demes, or `NaN`
/// (with `evolution_last_error_*` populated) if `migration` or `s` is invalid.
#[no_mangle]
pub extern "C" fn evolution_step_cline_width(migration: f64, s: f64) -> f64 {
    status::clear_error();
    map_f64_result(simbiguity_evolution::step_cline_width(migration, s))
}

/// Closed-form step-cline allele frequency `p(x)` at signed distance `x`
/// (in demes) from the environmental step, or `NaN` on invalid parameters.
#[no_mangle]
pub extern "C" fn evolution_step_cline_frequency(migration: f64, s: f64, x: f64) -> f64 {
    status::clear_error();
    map_f64_result(simbiguity_evolution::step_cline_frequency(migration, s, x))
}
