//! Tungsten-bulb creation and filament photometry exports for the circuits
//! WASM bridge.

use simbiguity_circuits::Component;
use simbiguity_core::Simulation;

use crate::slot::{with_slot, Slot};
use crate::status::{fail, ERR_KIND, OK};

/// Resolves `(rated_power, kelvin)` for an incandescent bulb from the last
/// solve, or returns an error status for a non-bulb or missing solution.
fn bulb_power_and_kelvin(s: &Slot, id: u32) -> Result<(f64, f64), i32> {
    let id = s.part(id)?;
    let Some(sol) = s.sim.state().solution() else {
        return Err(fail(ERR_KIND, "the circuit has no solution"));
    };
    match *s.sim.circuit().component(id) {
        Component::TungstenBulb {
            rated_power, blown, ..
        } => {
            let kelvin = if blown {
                simbiguity_circuits::filament::AMBIENT_KELVIN
            } else {
                sol.filament_kelvin(id)
                    .unwrap_or(simbiguity_circuits::filament::AMBIENT_KELVIN)
            };
            Ok((rated_power, kelvin))
        }
        Component::Bulb {
            rated_power, blown, ..
        } => {
            let kelvin = if blown {
                simbiguity_circuits::filament::AMBIENT_KELVIN
            } else {
                simbiguity_circuits::filament::kelvin_for_power(rated_power, sol.power(id))
            };
            Ok((rated_power, kelvin))
        }
        _ => Err(fail(
            ERR_KIND,
            crate::slot::fmt_num("component ", id.index(), " is not a bulb"),
        )),
    }
}

/// A tungsten-filament bulb rated `watts` at `volts` whose resistance and
/// light output follow its filament temperature; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_tungsten_bulb(
    h: u32,
    a: u32,
    b: u32,
    volts: f64,
    watts: f64,
) -> i32 {
    with_slot(h, |s| s.place(Component::tungsten_bulb(volts, watts), a, b))
}

/// A bulb's filament temperature in kelvin from the last solve; `NaN` (with
/// a message in `circuits_last_error_*`) for a bad handle, a non-bulb, or no
/// solution.
#[no_mangle]
pub extern "C" fn circuits_bulb_kelvin(h: u32, id: u32) -> f64 {
    let mut out = f64::NAN;
    with_slot(h, |s| match bulb_power_and_kelvin(s, id) {
        Ok((_, kelvin)) => {
            out = kelvin;
            OK
        }
        Err(e) => e,
    });
    out
}

/// A bulb's luminous flux in lumens from the last solve, computed from its
/// filament temperature and tungsten spectral emissivity; `NaN` (with a
/// message in `circuits_last_error_*`) for a bad handle, a non-bulb, or no
/// solution.
#[no_mangle]
pub extern "C" fn circuits_bulb_lumens(h: u32, id: u32) -> f64 {
    let mut out = f64::NAN;
    with_slot(h, |s| match bulb_power_and_kelvin(s, id) {
        Ok((rated_power, kelvin)) => {
            out = simbiguity_circuits::filament_light::lumens(rated_power, kelvin);
            OK
        }
        Err(e) => e,
    });
    out
}
