//! Flat C-ABI exports (`snow_crystal_*`) driving [`CrystalView`] for the
//! interactive "Grow a snowflake" studio and native-vs-WASM determinism checks.

use std::boxed::Box;
use std::format;

use crate::crystal_view::CrystalView;
use crate::status;

fn crystal_ref<'a>(handle: usize) -> Option<&'a CrystalView> {
    if handle == 0 {
        status::set_error("null snow crystal handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `snow_crystal_new` via
    // `Box::into_raw` and freed once by `snow_crystal_free`.
    Some(unsafe { &*(handle as *const CrystalView) })
}

fn crystal_mut<'a>(handle: usize) -> Option<&'a mut CrystalView> {
    if handle == 0 {
        status::set_error("null snow crystal handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `snow_crystal_new` via
    // `Box::into_raw` and freed once by `snow_crystal_free`.
    Some(unsafe { &mut *(handle as *mut CrystalView) })
}

/// Allocates a snow-crystal studio handle (`model_code`: `0` = Reiter,
/// `1` = Gravner–Griffeath) and returns its opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn snow_crystal_new(
    model_code: u32,
    temp_c: f64,
    supersaturation: f64,
    radius: u32,
    seed: u64,
) -> usize {
    status::clear_error();
    match CrystalView::new(model_code, temp_c, supersaturation, radius, seed) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a snow-crystal handle allocated by [`snow_crystal_new`].
#[no_mangle]
pub extern "C" fn snow_crystal_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `snow_crystal_new`.
        let _ = unsafe { Box::from_raw(handle as *mut CrystalView) };
    }
}

/// Updates the ambient temperature (°C) and fractional supersaturation on a
/// crystal handle.
#[no_mangle]
pub extern "C" fn snow_crystal_set_conditions(
    handle: usize,
    temp_c: f64,
    supersaturation: f64,
) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.set_conditions(temp_c, supersaturation);
    0
}

/// Advances the snow crystal by `steps` growth iterations.
#[no_mangle]
pub extern "C" fn snow_crystal_step(handle: usize, steps: u32) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.step_many(steps);
    0
}

/// Clears the queued Nakaya cloud-layer descent path on `handle`.
#[no_mangle]
pub extern "C" fn snow_crystal_clear_path(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.clear_path();
    0
}

/// Appends a `(temp_c, supersaturation, steps)` layer to the descent path.
#[no_mangle]
pub extern "C" fn snow_crystal_push_layer(
    handle: usize,
    temp_c: f64,
    supersaturation: f64,
    steps: u32,
) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.push_layer(temp_c, supersaturation, steps);
    0
}

/// Resets the crystal and grows it sequentially along its queued descent path.
#[no_mangle]
pub extern "C" fn snow_crystal_run_path(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.run_path();
    0
}

/// Resets the crystal back to its single central seed cell.
#[no_mangle]
pub extern "C" fn snow_crystal_reset(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.reset();
    0
}

/// Rasterizes the crystal into an internal `width × height` RGBA8 pixel buffer
/// and returns its byte length (`-1` on error).
#[no_mangle]
pub extern "C" fn snow_crystal_render(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.render_rgba(width, height).len() as i32
}

/// Pointer to the RGBA8 buffer filled by [`snow_crystal_render`].
#[no_mangle]
pub extern "C" fn snow_crystal_pixels_ptr(handle: usize) -> *const u8 {
    crystal_ref(handle).map_or(core::ptr::null(), |v| v.pixels_ptr())
}

/// Formats live crystal telemetry as JSON and returns byte length (`-1` on error).
#[no_mangle]
pub extern "C" fn snow_crystal_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = crystal_mut(handle) else {
        return -1;
    };
    view.write_readouts().len() as i32
}

/// Pointer to the JSON buffer filled by [`snow_crystal_readouts`].
#[no_mangle]
pub extern "C" fn snow_crystal_text_ptr(handle: usize) -> *const u8 {
    crystal_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint over the snow-crystal state.
#[no_mangle]
pub extern "C" fn snow_crystal_fingerprint(handle: usize) -> u64 {
    crystal_ref(handle).map_or(0, |v| v.crystal.fingerprint())
}
