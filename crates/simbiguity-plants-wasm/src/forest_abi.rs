//! `extern "C"` WASM exports for individual-based forest gap dynamics
//! (`plants_forest_*`).

use std::cell::RefCell;
use std::vec::Vec;

use crate::forest::{ForestPreset, ForestView};
use crate::status::{fail_plant_error, fail_static, ERR_HANDLE, ERR_PARAM, OK};

thread_local! {
    static FOREST_SLOTS: RefCell<Vec<Option<ForestView>>> = const { RefCell::new(Vec::new()) };
}

fn insert_forest(view: ForestView) -> u32 {
    FOREST_SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some(pos) = slots.iter().position(Option::is_none) {
            slots[pos] = Some(view);
            (pos + 1) as u32
        } else {
            slots.push(Some(view));
            slots.len() as u32
        }
    })
}

#[inline(never)]
fn bad_forest_handle(zero: bool) -> i32 {
    fail_static(
        ERR_HANDLE,
        if zero {
            "invalid forest handle 0"
        } else {
            "unknown or freed forest handle"
        },
    )
}

#[inline(never)]
fn with_forest_ptr_f32(h: u32, f: fn(&ForestView) -> *const f32) -> *const f32 {
    let mut out = core::ptr::null();
    dispatch_forest(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
pub(crate) fn with_forest_u32(h: u32, f: fn(&ForestView) -> u32) -> u32 {
    let mut out = 0;
    dispatch_forest(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn dispatch_forest(h: u32, f: &mut dyn FnMut(&mut ForestView)) {
    if h == 0 {
        bad_forest_handle(true);
        return;
    }
    FOREST_SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                bad_forest_handle(false);
            }
        }
    });
}

#[inline]
pub(crate) fn with_forest<T>(h: u32, mut out: T, f: impl FnOnce(&mut ForestView) -> T) -> T {
    let mut f = Some(f);
    dispatch_forest(h, &mut |view| {
        if let Some(cb) = f.take() {
            out = cb(view);
        }
    });
    out
}

/// Creates a forest gap-dynamics stand (`0` succession, `1` storm-gap,
/// `2` plantation) deterministically seeded by `seed`. Returns handle, or `0` on failure.
#[no_mangle]
pub extern "C" fn plants_forest_new(preset: u32, seed: u32) -> u32 {
    let Some(p) = ForestPreset::from_code(preset) else {
        fail_static(ERR_PARAM, "forest preset must be 0..=2");
        return 0;
    };
    match ForestView::new(p, u64::from(seed)) {
        Ok(view) => insert_forest(view),
        Err(e) => {
            fail_plant_error(e);
            0
        }
    }
}

/// Frees forest handle `h`.
#[no_mangle]
pub extern "C" fn plants_forest_free(h: u32) -> i32 {
    if h == 0 {
        return bad_forest_handle(true);
    }
    FOREST_SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => bad_forest_handle(false),
        }
    })
}

/// Advances forest `h` by `years` annual steps (capped at year 500).
#[no_mangle]
pub extern "C" fn plants_forest_step(h: u32, years: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.step_years(years);
        OK
    })
}

/// Deterministically scrubs forest `h` to `year` (`0..=500`).
#[no_mangle]
pub extern "C" fn plants_forest_set_year(h: u32, year: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.set_year(year);
        OK
    })
}

/// Applies a windthrow storm patch centered at `(cx, cz)` with `radius` metres
/// and `severity ∈ [0, 1]`. Returns number of felled trees, or negative on error.
#[no_mangle]
pub extern "C" fn plants_forest_storm(h: u32, cx: f64, cz: f64, radius: f64, severity: f64) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.trigger_storm(cx, cz, radius, severity) as i32
    })
}

/// Disturbs all canopy/disturbance grid cells in `[ix0..=ix1] × [iz0..=iz1]`.
/// Returns number of felled trees, or negative on error.
#[no_mangle]
pub extern "C" fn plants_forest_disturb_rect(
    h: u32,
    ix0: u32,
    iz0: u32,
    ix1: u32,
    iz1: u32,
) -> i32 {
    with_forest(h, ERR_HANDLE, |v| v.disturb_rect(ix0, iz0, ix1, iz1) as i32)
}

/// Fells the nearest/tallest tree at `(x, z)` metres, returning its `tree_id`
/// (or `0` if none within picking range, or negative on invalid handle).
#[no_mangle]
pub extern "C" fn plants_forest_fell_at(h: u32, x: f64, z: f64) -> i32 {
    with_forest(h, ERR_HANDLE, |v| v.fell_at(x, z) as i32)
}

/// Expands individual tree `tree_id` via `Forest::to_plant` and writes its JSON
/// branch/leaf summary to the forest text buffer, returning byte length.
#[no_mangle]
pub extern "C" fn plants_forest_inspect_tree(h: u32, tree_id: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| match v.inspect_tree_as_plant(tree_id) {
        Ok(len) => len as i32,
        Err(e) => fail_plant_error(e),
    })
}

/// Pointer to packed living tree instances (`10` floats per tree).
#[no_mangle]
pub extern "C" fn plants_forest_instances_ptr(h: u32) -> *const f32 {
    with_forest_ptr_f32(h, ForestView::instances_ptr)
}

/// Float count (`tree_count * 10`) of packed living tree instances.
#[no_mangle]
pub extern "C" fn plants_forest_instances_len(h: u32) -> u32 {
    with_forest_u32(h, |v| v.instances_len() as u32)
}

/// Pointer to packed fallen logs (`8` floats per log).
#[no_mangle]
pub extern "C" fn plants_forest_fallen_ptr(h: u32) -> *const f32 {
    with_forest_ptr_f32(h, ForestView::fallen_ptr)
}

/// Float count (`fallen_count * 8`) of packed fallen logs.
#[no_mangle]
pub extern "C" fn plants_forest_fallen_len(h: u32) -> u32 {
    with_forest_u32(h, |v| v.fallen_len() as u32)
}

/// Pointer to `nx × nz` forest-floor Beer–Lambert relative light values.
#[no_mangle]
pub extern "C" fn plants_forest_light_grid_ptr(h: u32) -> *const f32 {
    with_forest_ptr_f32(h, ForestView::light_grid_ptr)
}

/// Float count (`nx * nz`) of the forest-floor light grid.
#[no_mangle]
pub extern "C" fn plants_forest_light_grid_len(h: u32) -> u32 {
    with_forest_u32(h, |v| v.light_grid_len() as u32)
}

/// Pointer to species composition & self-thinning history (`12` floats per year).
#[no_mangle]
pub extern "C" fn plants_forest_history_ptr(h: u32) -> *const f32 {
    with_forest_ptr_f32(h, ForestView::history_ptr)
}

/// Float count (`years * 12`) of the species composition history buffer.
#[no_mangle]
pub extern "C" fn plants_forest_history_len(h: u32) -> u32 {
    with_forest_u32(h, |v| v.history_len() as u32)
}

/// Writes live forest stand readouts as UTF-8 JSON and returns byte length.
#[no_mangle]
pub extern "C" fn plants_forest_readouts(h: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| v.write_readouts() as i32)
}

/// Pointer to the UTF-8 JSON buffer written by `plants_forest_readouts` or
/// `plants_forest_inspect_tree`.
#[no_mangle]
pub extern "C" fn plants_forest_text_ptr(h: u32) -> *const u8 {
    with_forest(h, core::ptr::null(), |v| v.text_ptr())
}
