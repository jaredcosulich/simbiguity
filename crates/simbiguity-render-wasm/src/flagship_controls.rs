//! Camera, walking, preset/mode/seed switching, lazy probe baking, exposure,
//! and reset C ABI exports for the flagship period room bridge.

use simbiguity_math::Vec3;
use simbiguity_render::{device_tier, DeviceTier, TierProbe};

use crate::flagship::{with_view_i32_f64, with_view_i32_f64s, with_view_i32_u32};
use crate::flagship_scene::{FlagshipPreset, FlagshipViewMode};
use crate::status::{fail_str, ERR_PARAM, OK};

/// Lazily bakes live irradiance and reflection probes for flagship handle
/// `handle` when constructed without eager probe baking; no-op when probes
/// already exist. Returns `OK` (`0`) or `ERR_HANDLE`.
#[no_mangle]
pub extern "C" fn render_flagship_bake_probes(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| {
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
    with_view_i32_f64s(handle, &[d_yaw, d_pitch, 0.0, 0.0, 0.0], |v, a| {
        v.look_delta(a[0], a[1]);
        OK
    })
}

/// Places the flagship room's character controller and camera at eye `(x, y, z)`
/// looking along `(yaw_rad, pitch_rad)` radians. Rejects non-finite input with
/// [`ERR_PARAM`].
#[no_mangle]
pub extern "C" fn render_flagship_set_pose(
    handle: u32,
    x: f64,
    y: f64,
    z: f64,
    yaw_rad: f64,
    pitch_rad: f64,
) -> i32 {
    if !(x + y + z + yaw_rad + pitch_rad).is_finite() {
        return fail_str(ERR_PARAM, "non-finite pose");
    }
    with_view_i32_f64s(handle, &[x, y, z, yaw_rad, pitch_rad], |v, a| {
        v.set_pose(Vec3::new(a[0], a[1], a[2]), a[3], a[4]);
        OK
    })
}

/// Steps walking physics, cloth curtain simulation, and eye auto-exposure.
#[no_mangle]
pub extern "C" fn render_flagship_step(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    with_view_i32_f64s(handle, &[forward, strafe, dt, 0.0, 0.0], |v, a| {
        v.step(a[0], a[1], a[2]);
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
    with_view_i32_u32(handle, 0, |v, _| {
        v.invalidate_segments();
        OK
    })
}

/// Updates the room's lived-in `age_years` (`0..=100`) and `use_level`
/// (`0..=1`), restyling cached per-vertex wear streams in place. Returns `0`
/// on success or `1` on an invalid handle.
#[no_mangle]
pub extern "C" fn render_flagship_set_lived_in(handle: u32, age_years: f64, use_level: f64) -> u32 {
    let status = with_view_i32_f64s(handle, &[age_years, use_level, 0.0, 0.0, 0.0], |v, a| {
        v.set_lived_in(a[0], a[1]);
        OK
    });
    if status == OK {
        0
    } else {
        1
    }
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
    with_view_i32_u32(handle, 0, |v, _| {
        v.rebuild_view(v.room.mode, v.room.seed);
        OK
    })
}
