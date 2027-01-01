//! The browser bridge for walking: `walk_*` exports over a
//! [`WalkView`] (the room, the walker and the crosshair). Exports follow
//! the other bridges' rules: plain numbers in, status codes out, bulk data
//! through linear memory, and every decision made in Rust.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_physics::PhysicsError;
use simbiguity_render::{Mesh, Texture};

use crate::status::{fail, ERR_HANDLE, ERR_INDEX, ERR_PARAM, ERR_PHYSICS, OK};
pub use crate::view::{WalkView, REACH, WALK_READOUT_COUNT, WALK_STEP};

/// A live view and the readouts buffer [`walk_readouts`] fills for it.
type Slot = (WalkView, [f64; WALK_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, f: impl FnOnce(&mut WalkView, &mut [f64; WALK_READOUT_COUNT]) -> i32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => fail(ERR_HANDLE, "invalid handle".into()),
        }
    })
}

fn physics_fail(e: PhysicsError) -> i32 {
    match e {
        PhysicsError::InvalidTimeStep | PhysicsError::InvalidParameter => {
            fail(ERR_PARAM, "invalid parameter".into())
        }
        _ => fail(ERR_PHYSICS, "physics error".into()),
    }
}

/// A new walk; returns its handle (from 1), or 0 with the error recorded.
#[no_mangle]
pub extern "C" fn walk_new() -> u32 {
    match WalkView::new() {
        Ok(v) => VIEWS.with(|t| {
            let mut t = t.borrow_mut();
            let slot = Some((v, [0.0; WALK_READOUT_COUNT]));
            if let Some(i) = t.iter().position(Option::is_none) {
                t[i] = slot;
                i as u32 + 1
            } else {
                t.push(slot);
                t.len() as u32
            }
        }),
        Err(e) => {
            physics_fail(e);
            0
        }
    }
}

/// Frees a walk.
#[no_mangle]
pub extern "C" fn walk_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "invalid handle".into()),
        }
    })
}

/// Holds walk input until changed: `forward` and `strafe` in −1..1.
#[no_mangle]
pub extern "C" fn walk_set_input(h: u32, forward: f64, strafe: f64) -> i32 {
    if !(forward.is_finite() && strafe.is_finite()) {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        v.held = (forward.clamp(-1.0, 1.0), strafe.clamp(-1.0, 1.0));
        OK
    })
}

/// Banks `seconds` of real time and runs the fixed steps it owes; returns
/// how many ran.
#[no_mangle]
pub extern "C" fn walk_advance(h: u32, seconds: f64) -> i32 {
    with(h, |v, _| match v.advance(seconds) {
        Ok(n) => n as i32,
        Err(e) => physics_fail(e),
    })
}

/// Advances eye auto-exposure by `dt` seconds (even while standing still).
#[no_mangle]
pub extern "C" fn walk_step_exposure(h: u32, dt: f64) -> i32 {
    if !dt.is_finite() || dt < 0.0 {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        v.step_exposure(dt);
        OK
    })
}

/// Address of the reusable `f32` scratch buffer (`16 × 16 × 3` floats) for
/// passing GPU luminance-reduction RGB samples to [`walk_step_exposure_rgb`].
#[no_mangle]
pub extern "C" fn walk_lum_buf_ptr(h: u32) -> *mut f32 {
    let mut ptr = core::ptr::null_mut();
    with(h, |v, _| {
        ptr = v.lum_buf.as_mut_ptr();
        OK
    });
    ptr
}

/// Advances eye auto-exposure by `dt` seconds from the first `float_len`
/// interleaved RGB floats written into [`walk_lum_buf_ptr`].
#[no_mangle]
pub extern "C" fn walk_step_exposure_rgb(h: u32, float_len: u32, dt: f64) -> i32 {
    if !dt.is_finite() || dt < 0.0 || float_len < 3 {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        let n = (float_len as usize).min(v.lum_buf.len());
        let copy = v.lum_buf[..n].to_vec();
        v.step_exposure_rgb(&copy, dt);
        OK
    })
}

/// Advances the walk view's Rust dynamic-resolution governor from measured
/// frame timings (`cost_ms`, `interval_ms`, `gpu_ms`; pass `< 0` or `NaN` for
/// unavailable `interval_ms` / `gpu_ms`) and returns the next internal render
/// scale (or `NaN` on invalid handle).
#[no_mangle]
pub extern "C" fn walk_step_resolution(h: u32, cost_ms: f64, interval_ms: f64, gpu_ms: f64) -> f64 {
    let mut scale = f64::NAN;
    let interval = (interval_ms.is_finite() && interval_ms >= 0.0).then_some(interval_ms);
    let gpu = (gpu_ms.is_finite() && gpu_ms >= 0.0).then_some(gpu_ms);
    with(h, |v, _| {
        scale = v.step_resolution(cost_ms, interval, gpu);
        OK
    });
    scale
}

/// Configures `[min_scale, max_scale]` bounds on the walk view's Rust
/// dynamic-resolution governor.
#[no_mangle]
pub extern "C" fn walk_set_resolution_bounds(h: u32, min_scale: f64, max_scale: f64) -> i32 {
    if !(min_scale.is_finite() && max_scale.is_finite()) {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        v.set_resolution_bounds(min_scale, max_scale);
        OK
    })
}

/// Overrides the walk view's active dynamic render scale (clamped to bounds).
#[no_mangle]
pub extern "C" fn walk_set_render_scale(h: u32, scale: f64) -> i32 {
    if !scale.is_finite() {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        v.set_render_scale(scale);
        OK
    })
}

/// Returns the walk view's current dynamic internal render scale (`NaN` on invalid handle).
#[no_mangle]
pub extern "C" fn walk_render_scale(h: u32) -> f64 {
    let mut scale = f64::NAN;
    with(h, |v, _| {
        scale = v.render_scale();
        OK
    });
    scale
}

/// Turns by `d_yaw_deg` (positive turns left) and tilts by `d_pitch_deg`.
#[no_mangle]
pub extern "C" fn walk_look(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    if !(d_yaw_deg.is_finite() && d_pitch_deg.is_finite()) {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        v.look(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Puts the walker's soles at `(x, y, z)` facing `yaw_deg`, tilted
/// `pitch_deg`, standing still.
#[no_mangle]
pub extern "C" fn walk_set_pose(
    h: u32,
    x: f64,
    y: f64,
    z: f64,
    yaw_deg: f64,
    pitch_deg: f64,
) -> i32 {
    if ![x, y, z, yaw_deg, pitch_deg].iter().all(|n| n.is_finite()) {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| {
        v.set_pose(
            Vec3::new(x, y, z),
            yaw_deg.to_radians(),
            pitch_deg.to_radians(),
        );
        OK
    })
}

/// Pushes the prop under the crosshair if it is within reach; returns 1
/// if something was pushed, 0 if not.
#[no_mangle]
pub extern "C" fn walk_push(h: u32) -> i32 {
    with(h, |v, _| i32::from(v.push()))
}

/// Puts every loose prop back where it started and dries the ramp.
#[no_mangle]
pub extern "C" fn walk_reset_props(h: u32) -> i32 {
    with(h, |v, _| match v.reset_props() {
        Ok(()) => OK,
        Err(e) => physics_fail(e),
    })
}

/// Sets how wet the ramp is, 0 (dry) … 1 (soaked).
#[no_mangle]
pub extern "C" fn walk_set_ramp_wetness(h: u32, wetness: f64) -> i32 {
    if !wetness.is_finite() {
        return fail(ERR_PARAM, "invalid parameter".into());
    }
    with(h, |v, _| match v.set_ramp_wetness(wetness) {
        Ok(()) => OK,
        Err(e) => physics_fail(e),
    })
}

/// Encodes a frame; returns its length in words (see [`walk_commands_ptr`]).
#[no_mangle]
pub extern "C" fn walk_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Address of the last encoded frame's words.
#[no_mangle]
pub extern "C" fn walk_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Fills the readouts buffer; returns how many numbers it holds.
#[no_mangle]
pub extern "C" fn walk_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        WALK_READOUT_COUNT as i32
    })
}

/// Address of the readouts buffer.
#[no_mangle]
pub extern "C" fn walk_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

/// Number of `f64` values in the walk room's encoded [`simbiguity_geometry::AcousticLayout`].
#[no_mangle]
pub extern "C" fn walk_acoustic_layout_len(h: u32) -> i32 {
    with(h, |v, _| v.acoustic_layout.len() as i32)
}

/// Pointer to the walk room's encoded [`simbiguity_geometry::AcousticLayout`] `f64` buffer.
#[no_mangle]
pub extern "C" fn walk_acoustic_layout_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.acoustic_layout.as_ptr();
        OK
    });
    ptr
}

/// Address of the UTF-8 label of the piece under the crosshair.
#[no_mangle]
pub extern "C" fn walk_target_label_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.target_label().as_ptr();
        OK
    });
    ptr
}

/// Length in bytes of the label at [`walk_target_label_ptr`].
#[no_mangle]
pub extern "C" fn walk_target_label_len(h: u32) -> i32 {
    with(h, |v, _| v.target_label().len() as i32)
}

/// Number of meshes to upload.
#[no_mangle]
pub extern "C" fn walk_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.meshes.len() as i32)
}

fn with_mesh(h: u32, i: u32, f: impl FnOnce(&Mesh) -> i32) -> i32 {
    with(h, |v, _| match v.scene.meshes.get(i as usize) {
        Some(m) => f(m),
        None => fail(ERR_INDEX, "no such mesh".into()),
    })
}

/// Address of mesh `i`'s interleaved vertices.
#[no_mangle]
pub extern "C" fn walk_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`walk_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn walk_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn walk_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// Number of indices at [`walk_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn walk_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

/// Address of mesh `i`'s interleaved UV + tangent surface floats.
#[no_mangle]
pub extern "C" fn walk_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.surface.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`walk_mesh_surface_ptr`] (`0` if the mesh has no UVs).
#[no_mangle]
pub extern "C" fn walk_mesh_surface_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.surface.len() as i32)
}

fn with_texture(h: u32, i: u32, f: impl FnOnce(&Texture) -> i32) -> i32 {
    with(h, |v, _| match v.scene.textures.get(i as usize) {
        Some(t) => f(t),
        None => fail(ERR_INDEX, "no such texture".into()),
    })
}

/// Number of procedural textures registered on the walk scene.
#[no_mangle]
pub extern "C" fn walk_texture_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.textures.len() as i32)
}

/// Width of texture `i` in texels.
#[no_mangle]
pub extern "C" fn walk_texture_width(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.width as i32)
}

/// Height of texture `i` in texels.
#[no_mangle]
pub extern "C" fn walk_texture_height(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.height as i32)
}

/// `1` if texture `i` is sRGB-encoded colour, `0` for linear data maps.
#[no_mangle]
pub extern "C" fn walk_texture_srgb(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| i32::from(t.srgb))
}

/// Address of texture `i`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn walk_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_texture(h, i, |t| {
        ptr = t.pixels.as_ptr();
        OK
    });
    ptr
}

/// Byte length at [`walk_texture_pixels_ptr`].
#[no_mangle]
pub extern "C" fn walk_texture_pixels_len(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.pixels.len() as i32)
}

/// Canonical 64-bit FNV-1a fingerprint of live walk view handle `h`, or `0`
/// if `h` is not a live handle.
pub(crate) fn fingerprint_handle(h: u32) -> u64 {
    VIEWS.with(|t| {
        let t = t.borrow();
        let Some((v, _)) = (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get(i))
            .and_then(Option::as_ref)
        else {
            return 0;
        };
        let mut fp = simbiguity_core::Fingerprint::new();
        let readouts = v.readouts();
        fp.f64s(&readouts)
            .f64(v.ramp_wetness)
            .f64(v.held.0)
            .f64(v.held.1)
            .usize(v.world.bodies.len())
            .usize(v.out.words().len());
        for b in &v.world.bodies {
            fp.f64(b.position.x)
                .f64(b.position.y)
                .f64(b.position.z)
                .f64(b.linear_velocity.x)
                .f64(b.linear_velocity.y)
                .f64(b.linear_velocity.z);
        }
        for &w in v.out.words() {
            fp.u32(w);
        }
        fp.finish()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{last_error, walk_last_error_len, walk_last_error_ptr};
    use std::string::String;

    /// Reads the last error back the way the page does: from the pointer
    /// and byte length in linear memory, decoded as UTF-8.
    fn message_through_exports() -> String {
        let len = walk_last_error_len() as usize;
        // SAFETY: the pointer and length describe the live error string
        // on this thread, and nothing records a new error while we read.
        let bytes = unsafe { core::slice::from_raw_parts(walk_last_error_ptr(), len) };
        String::from_utf8(bytes.to_vec()).unwrap_or_default()
    }

    /// The physics engine has many error kinds, but the page only needs
    /// to know whose fault it was. A bad time step or a bad parameter is
    /// the caller's mistake, so `physics_fail` turns those into
    /// `ERR_PARAM`; anything else (a broken collision mesh, an unknown
    /// material) is the engine refusing, so it becomes `ERR_PHYSICS`. Each
    /// call also leaves a readable message behind for the page to show.
    #[test]
    fn physics_errors_split_into_caller_mistakes_and_engine_refusals() {
        for e in [
            PhysicsError::InvalidTimeStep,
            PhysicsError::InvalidParameter,
        ] {
            assert_eq!(physics_fail(e), ERR_PARAM);
            assert_eq!(last_error(), "invalid parameter");
            assert_eq!(message_through_exports(), "invalid parameter");
        }
        for e in [
            PhysicsError::NonPositiveMass,
            PhysicsError::IndexOutOfBounds,
            PhysicsError::InvalidMesh,
            PhysicsError::DegenerateTriangle(3),
            PhysicsError::UnknownMaterial,
        ] {
            assert_eq!(physics_fail(e), ERR_PHYSICS);
            assert_eq!(last_error(), "physics error");
            assert_eq!(message_through_exports(), "physics error");
        }
    }

    /// Wetting the walk demo's ramp darkens its material, lowers roughness,
    /// raises clearcoat gloss, and keeps procedural textures cached on the scene.
    #[test]
    fn walk_ramp_wetness_darkens_and_turns_glossy() {
        let mut view = WalkView::new().expect("walk view");
        assert!(
            !view.scene.textures.is_empty(),
            "walk scene should cache procedural textures"
        );
        let ramp_idx = view
            .labels
            .iter()
            .position(|l| l.starts_with("Ramp ("))
            .expect("ramp label");
        let dry = view.scene.nodes[ramp_idx].material;
        assert!(dry.maps.triplanar);

        view.set_ramp_wetness(1.0).expect("wet ramp");
        let wet = view.scene.nodes[ramp_idx].material;
        assert!(wet.maps.triplanar);
        assert!(
            wet.color[0] < dry.color[0],
            "wet ramp should darken: dry={:?} wet={:?}",
            dry.color,
            wet.color
        );
        assert!(
            wet.roughness < dry.roughness,
            "wet ramp should get smoother: dry={} wet={}",
            dry.roughness,
            wet.roughness
        );
        assert!(
            wet.clearcoat > dry.clearcoat,
            "wet ramp should gain clearcoat gloss: dry={} wet={}",
            dry.clearcoat,
            wet.clearcoat
        );
    }

    /// Walk mesh surface and texture C ABI exports (plus `with_texture`)
    /// return valid dimensions and non-null pointers for live handles, and
    /// return error codes / null pointers for out-of-range indices or freed
    /// handles.
    #[test]
    fn walk_surface_and_texture_exports_and_fallbacks() {
        let h = walk_new();
        assert_ne!(h, 0);

        let mc = walk_mesh_count(h);
        assert!(mc > 0);
        for i in 0..mc as u32 {
            assert!(walk_mesh_surface_len(h, i) >= 0);
            assert!(!walk_mesh_surface_ptr(h, i).is_null());
        }
        let oob_m = mc as u32;
        assert_eq!(walk_mesh_surface_len(h, oob_m), ERR_INDEX);
        assert!(walk_mesh_surface_ptr(h, oob_m).is_null());

        let tc = walk_texture_count(h);
        assert!(tc > 0);
        for i in 0..tc as u32 {
            let w = walk_texture_width(h, i);
            let ht = walk_texture_height(h, i);
            let srgb = walk_texture_srgb(h, i);
            let plen = walk_texture_pixels_len(h, i);
            assert!(w > 0 && ht > 0);
            assert!(srgb == 0 || srgb == 1);
            assert_eq!(plen, w * ht * 4);
            assert!(!walk_texture_pixels_ptr(h, i).is_null());
        }
        assert_eq!(
            with_texture(h, 0, |t| t.width as i32),
            walk_texture_width(h, 0)
        );
        let oob_t = tc as u32;
        assert_eq!(with_texture(h, oob_t, |t| t.width as i32), ERR_INDEX);
        assert_eq!(walk_texture_width(h, oob_t), ERR_INDEX);
        assert_eq!(walk_texture_height(h, oob_t), ERR_INDEX);
        assert_eq!(walk_texture_srgb(h, oob_t), ERR_INDEX);
        assert_eq!(walk_texture_pixels_len(h, oob_t), ERR_INDEX);
        assert!(walk_texture_pixels_ptr(h, oob_t).is_null());

        assert_eq!(walk_step_exposure(h, -1.0), ERR_PARAM);
        assert_eq!(walk_step_exposure(h, 0.1), OK);
        let lum_ptr = walk_lum_buf_ptr(h);
        assert!(!lum_ptr.is_null());
        unsafe {
            core::slice::from_raw_parts_mut(lum_ptr, 12).fill(2.0);
        }
        assert_eq!(walk_step_exposure_rgb(h, 12, 0.2), OK);
        assert_eq!(walk_step_exposure_rgb(h, 2, 0.2), ERR_PARAM);
        assert_eq!(walk_step_exposure_rgb(h, 12, -0.1), ERR_PARAM);

        assert_eq!(walk_set_resolution_bounds(h, 0.5, 0.85), OK);
        assert!((walk_render_scale(h) - 0.85).abs() < 1e-12);
        let lowered = walk_step_resolution(h, 30.0, 30.0, -1.0);
        assert!((0.5..0.85).contains(&lowered), "lowered={lowered}");
        assert!((walk_render_scale(h) - lowered).abs() < 1e-12);
        assert_eq!(walk_set_render_scale(h, 0.7), OK);
        assert!((walk_render_scale(h) - 0.7).abs() < 1e-12);
        assert_eq!(walk_set_render_scale(h, f64::NAN), ERR_PARAM);
        assert_eq!(walk_set_resolution_bounds(h, f64::NAN, 1.0), ERR_PARAM);

        assert!(walk_acoustic_layout_len(h) > 0);
        assert!(!walk_acoustic_layout_ptr(h).is_null());
        assert_eq!(walk_free(h), OK);
        assert!(walk_lum_buf_ptr(h).is_null());
        assert!(walk_render_scale(h).is_nan());
        assert!(walk_step_resolution(h, 16.0, 16.0, -1.0).is_nan());
        assert_eq!(walk_set_resolution_bounds(h, 0.5, 1.0), ERR_HANDLE);
        assert_eq!(walk_set_render_scale(h, 0.75), ERR_HANDLE);
        assert_eq!(walk_step_exposure_rgb(h, 12, 0.1), ERR_HANDLE);
        assert_eq!(walk_acoustic_layout_len(h), ERR_HANDLE);
        assert!(walk_acoustic_layout_ptr(h).is_null());
        assert_eq!(walk_step_exposure(h, 0.1), ERR_HANDLE);
        assert_eq!(walk_mesh_surface_len(h, 0), ERR_HANDLE);
        assert!(walk_mesh_surface_ptr(h, 0).is_null());
        assert_eq!(walk_texture_count(h), ERR_HANDLE);
        assert_eq!(with_texture(h, 0, |t| t.width as i32), ERR_HANDLE);
        assert_eq!(walk_texture_width(h, 0), ERR_HANDLE);
        assert_eq!(walk_texture_height(h, 0), ERR_HANDLE);
        assert_eq!(walk_texture_srgb(h, 0), ERR_HANDLE);
        assert_eq!(walk_texture_pixels_len(h, 0), ERR_HANDLE);
        assert!(walk_texture_pixels_ptr(h, 0).is_null());
    }
}
