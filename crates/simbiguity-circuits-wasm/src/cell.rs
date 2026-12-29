//! Discharging/rechargeable cell creation and state-of-charge exports for the
//! circuits WASM bridge.

use simbiguity_circuits::Component;

use crate::slot::with_slot;
use crate::status::{fail, ERR_KIND, OK};

/// A full battery that runs down, with `+` at node `plus`; returns its
/// component id. `chemistry` indexes [`simbiguity_circuits::Chemistry::ALL`]:
/// 0 alkaline AA, 1 NiMH AA, 2 9 V alkaline, 3 12 V lead-acid.
/// `capacity_ah` is its capacity in amp-hours.
#[no_mangle]
pub extern "C" fn circuits_add_cell(
    h: u32,
    plus: u32,
    minus: u32,
    chemistry: u32,
    capacity_ah: f64,
) -> i32 {
    circuits_add_cell_at(h, plus, minus, chemistry, capacity_ah, 1.0)
}

/// A battery that runs down starting at state of charge `soc` (`0..=1`),
/// with `+` at node `plus`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_cell_at(
    h: u32,
    plus: u32,
    minus: u32,
    chemistry: u32,
    capacity_ah: f64,
    soc: f64,
) -> i32 {
    if !soc.is_finite() || !(0.0..=1.0).contains(&soc) {
        return fail(ERR_KIND, "state of charge must be between 0 and 1");
    }
    let Some(chem) = chemistry_from_code(chemistry) else {
        return fail(
            ERR_KIND,
            crate::slot::fmt_num("unknown chemistry ", chemistry as usize, ""),
        );
    };
    with_slot(h, |s| {
        s.place(Component::cell(chem, capacity_ah, soc), plus, minus)
    })
}

/// The chemistry JS means by `code`: its index in
/// [`simbiguity_circuits::Chemistry::ALL`]. `None` for a code past the end.
pub fn chemistry_from_code(code: u32) -> Option<simbiguity_circuits::Chemistry> {
    simbiguity_circuits::Chemistry::ALL
        .get(code as usize)
        .copied()
}

/// A battery's state of charge, `0..=1` (`1` full). `NaN` (with a message
/// in `sb_last_error_*`) for a bad handle or a part that does not run down.
#[no_mangle]
pub extern "C" fn circuits_state_of_charge(h: u32, id: u32) -> f64 {
    let mut out = f64::NAN;
    with_slot(h, |s| {
        let id = match s.part(id) {
            Ok(id) => id,
            Err(e) => return e,
        };
        match s.sim.circuit().component(id).charge() {
            Some(charge) => {
                out = charge.soc;
                OK
            }
            None => fail(
                ERR_KIND,
                crate::slot::fmt_num("component ", id.index(), " is not a battery that runs down"),
            ),
        }
    });
    out
}
