//! Camera, walking, preset/mode/seed switching, lazy probe baking, exposure,
//! and reset C ABI exports for the flagship period room bridge.

use simbiguity_render::{device_tier, DeviceTier, TierProbe};

use crate::flagship::{
    with_view_i32_0, with_view_i32_dyn, with_view_i32_f64, with_view_i32_u32, FlagshipView,
};
use crate::flagship_scene::{FlagshipPreset, FlagshipViewMode};
use crate::status::OK;

/// Lazily bakes live irradiance and reflection probes for flagship handle
/// `handle` when constructed without eager probe baking; no-op when probes
/// already exist. Returns `OK` (`0`) or `ERR_HANDLE`.
#[no_mangle]
pub extern "C" fn render_flagship_bake_probes(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        v.bake_probes();
        OK
    })
}

/// Switches lighting preset (`0` noon, `1` golden hour, `2` lamplight, `3` moonlight).
#[no_mangle]
pub extern "C" fn render_flagship_set_preset(handle: u32, preset: u32) -> i32 {
    with_view_i32_u32(handle, preset, |v, p| {
        v.set_preset(FlagshipPreset::from_code(p));
        OK
    })
}

/// Switches view mode (`0` room, `1` three-seed chair showcase).
#[no_mangle]
pub extern "C" fn render_flagship_set_mode(handle: u32, mode: u32) -> i32 {
    with_view_i32_u32(handle, mode, |v, m| {
        v.set_mode(FlagshipViewMode::from_code(m));
        OK
    })
}

/// Rebuilds the active view with a new base seed.
#[no_mangle]
pub extern "C" fn render_flagship_set_seed(handle: u32, seed: u32) -> i32 {
    with_view_i32_u32(handle, seed, |v, s| {
        v.set_seed(u64::from(s.max(1)));
        OK
    })
}

/// Turns the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn render_flagship_look(handle: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view_i32_dyn(handle, &mut |v| {
        v.look_delta(d_yaw, d_pitch);
        OK
    })
}

/// Steps walking physics, cloth curtain simulation, and eye auto-exposure.
#[no_mangle]
pub extern "C" fn render_flagship_step(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    with_view_i32_dyn(handle, &mut |v| {
        v.step(forward, strafe, dt);
        OK
    })
}

/// Advances eye auto-exposure by `dt` seconds (leaving walking/cloth unchanged).
#[no_mangle]
pub extern "C" fn render_flagship_step_exposure(handle: u32, dt: f64) -> i32 {
    with_view_i32_f64(handle, dt, |v, d| {
        v.step_exposure(d);
        OK
    })
}

/// Updates dynamic resolution from the latest frame duration in milliseconds.
#[no_mangle]
pub extern "C" fn render_flagship_report_frame_ms(handle: u32, frame_ms: f64) -> i32 {
    with_view_i32_f64(handle, frame_ms, |v, ms| {
        v.report_frame_ms(ms);
        OK
    })
}

/// Overrides the internal dynamic render scale (`0.5..=1.0`) for temporal upscaling.
#[no_mangle]
pub extern "C" fn render_flagship_set_render_scale(handle: u32, scale: f64) -> i32 {
    with_view_i32_f64(handle, scale, |v, s| {
        v.set_render_scale(s);
        OK
    })
}

/// Enables (`enabled != 0`) or disables (`enabled == 0`) volumetric light in
/// the air (froxel shafts) on this flagship view for compare-panel A/B toggle.
#[no_mangle]
pub extern "C" fn render_flagship_set_air(handle: u32, enabled: u32) -> i32 {
    with_view_i32_u32(handle, enabled, |v, e| {
        v.set_air_enabled(e != 0);
        OK
    })
}

/// Enables (`enabled != 0`) or disables (`enabled == 0`) GPU-driven static
/// geometry segments and frustum culling on this flagship view.
#[no_mangle]
pub extern "C" fn render_flagship_set_gpu_driven(handle: u32, enabled: u32) -> i32 {
    with_view_i32_u32(handle, enabled, |v, e| {
        v.set_gpu_driven(e != 0);
        OK
    })
}

/// Invalidates all cached static segments on this flagship view so the next
/// encoded frame re-emits `BeginSegment .. EndSegment`.
#[no_mangle]
pub extern "C" fn render_flagship_invalidate_segments(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        v.invalidate_segments();
        OK
    })
}

/// Applies a device quality tier (`0` Phone, `1` Laptop, `2` Desktop) to the
/// flagship view's look governor and quality-ladder ceiling, refreshing readouts.
#[no_mangle]
pub extern "C" fn render_flagship_set_tier(handle: u32, tier: u32) -> i32 {
    with_view_i32_u32(handle, tier, |v, t| {
        v.set_tier(DeviceTier::from_code(t));
        OK
    })
}

/// Classifies measured device signals into a quality tier code (`0` Phone,
/// `1` Laptop, `2` Desktop) without requiring a scene handle.
#[no_mangle]
pub extern "C" fn render_tier_classify(
    probe_ms: f64,
    software: u32,
    max_texture_dim: u32,
    coarse: u32,
    physical_pixels: u32,
) -> u32 {
    let probe = TierProbe {
        probe_ms,
        software: software != 0,
        max_texture_dim,
        coarse_pointer: coarse != 0,
        physical_pixels,
    };
    device_tier::classify(&probe).code()
}

/// Resets camera and curtain to the default pose for the current preset/mode.
#[no_mangle]
pub extern "C" fn render_flagship_reset(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        let gpu_driven = v.is_gpu_driven();
        let air_enabled = v.is_air_enabled();
        let tier = v.tier;
        *v = FlagshipView::new_inner(v.room.preset, v.room.mode, v.room.seed, v.prebake_probes);
        v.set_gpu_driven(gpu_driven);
        v.set_air_enabled(air_enabled);
        if tier != DeviceTier::Desktop {
            v.set_tier(tier);
        }
        OK
    })
}
