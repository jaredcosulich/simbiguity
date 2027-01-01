//! WebAssembly browser bridge for [`simbiguity_orbits`].
//!
//! Exports a flat C-ABI (`orbits_*`) over shared linear memory for the 3D
//! Solar System showcase (`site/demos/orbits/`) and native-vs-WASM determinism
//! verification (`orbits_fingerprint`).
#![deny(missing_docs)]

mod determinism;
mod presets;
mod readouts;
mod scene;
mod scene_build;
mod scene_dynamics;
mod scene_geometry;
mod scene_metrics;
mod textures;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::fmt::Write as _;

use simbiguity_orbits::{Integrator, OrbitsError};

pub use determinism::{orbits_det_probe, orbits_det_replay};
pub use presets::{PresetKind, ScaleMode};
pub use scene::OrbitsView;

/// Browser ABI version spoken by `orbits_*` exports.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static INSTANCES: RefCell<Vec<Option<OrbitsView>>> = const { RefCell::new(Vec::new()) };
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn clear_error() {
    LAST_ERROR.with(|e| e.borrow_mut().clear());
}

fn set_error(msg: &str) {
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        guard.push_str(msg);
    });
}

fn set_error_display(err: impl core::fmt::Display) {
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        let _ = write!(guard, "{err}");
    });
}

fn finish_result(res: Option<Result<(), OrbitsError>>) -> i32 {
    match res {
        Some(Ok(())) => 0,
        Some(Err(e)) => {
            set_error_display(e);
            -1
        }
        None => -1,
    }
}

fn with_view<R>(handle: usize, f: impl FnOnce(&OrbitsView) -> R) -> Option<R> {
    if handle == 0 {
        set_error("null orbits handle");
        return None;
    }
    INSTANCES.with(|slots| {
        let guard = slots.borrow();
        match guard.get(handle - 1).and_then(Option::as_ref) {
            Some(view) => Some(f(view)),
            None => {
                set_error("invalid or freed orbits handle");
                None
            }
        }
    })
}

fn with_view_mut<R>(handle: usize, f: impl FnOnce(&mut OrbitsView) -> R) -> Option<R> {
    if handle == 0 {
        set_error("null orbits handle");
        return None;
    }
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        match guard.get_mut(handle - 1).and_then(Option::as_mut) {
            Some(view) => Some(f(view)),
            None => {
                set_error("invalid or freed orbits handle");
                None
            }
        }
    })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn orbits_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn orbits_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn orbits_last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}

/// Allocates a new 3D solar-system scene for `preset` (`0=inner`, `1=hohmann`,
/// `2=trojans`, `3=resonance`, `4=showdown`, `5=kozai`) and `seed`, returning its handle
/// (or `0` on error).
#[no_mangle]
pub extern "C" fn orbits_new(preset: u32, seed: u32) -> usize {
    clear_error();
    let Some(kind) = PresetKind::from_code(preset) else {
        set_error("unknown orbits preset code");
        return 0;
    };
    match OrbitsView::new(kind, u64::from(seed)) {
        Ok(view) => INSTANCES.with(|slots| {
            let mut guard = slots.borrow_mut();
            guard.push(Some(view));
            guard.len()
        }),
        Err(e) => {
            set_error_display(e);
            0
        }
    }
}

/// Releases a scene allocated by [`orbits_new`].
#[no_mangle]
pub extern "C" fn orbits_free(handle: usize) {
    clear_error();
    if handle == 0 {
        return;
    }
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        if let Some(slot) = guard.get_mut(handle - 1) {
            *slot = None;
        }
    });
}

/// Advances the simulation by `days` simulated days (`0` on success, `-1` on error).
#[no_mangle]
pub extern "C" fn orbits_step(handle: usize, days: f64) -> i32 {
    clear_error();
    finish_result(with_view_mut(handle, |v| v.step_days(days)))
}

/// Switches between Orrery (`0`) and True Scale (`1`) views.
#[no_mangle]
pub extern "C" fn orbits_set_scale_mode(handle: usize, mode: u32) -> i32 {
    clear_error();
    let Some(scale) = ScaleMode::from_code(mode) else {
        set_error("unknown scale mode");
        return -1;
    };
    if with_view_mut(handle, |v| v.set_scale_mode(scale)).is_some() {
        0
    } else {
        -1
    }
}

/// Sets the configured time rate in simulated days per real second.
#[no_mangle]
pub extern "C" fn orbits_set_time_rate(handle: usize, days_per_sec: f64) -> i32 {
    clear_error();
    finish_result(with_view_mut(handle, |v| v.set_time_rate(days_per_sec)))
}

/// Sets the active integrator (`0=Yoshida4`, `1=Leapfrog`, `2=WisdomHolman`, `3=Rk4`).
#[no_mangle]
pub extern "C" fn orbits_set_integrator(handle: usize, code: u32) -> i32 {
    clear_error();
    let integrator = match code {
        0 => Integrator::Yoshida4,
        1 => Integrator::Leapfrog,
        2 => Integrator::WisdomHolman,
        3 => Integrator::Rk4,
        _ => {
            set_error("unknown integrator code");
            return -1;
        }
    };
    if with_view_mut(handle, |v| v.set_integrator(integrator)).is_some() {
        0
    } else {
        -1
    }
}

/// Launches a Hohmann transfer spacecraft toward `target` (`0=Mars`, `1=Venus`, `2=Jupiter`).
#[no_mangle]
pub extern "C" fn orbits_launch_hohmann(handle: usize, target: u32) -> i32 {
    clear_error();
    finish_result(with_view_mut(handle, |v| v.launch_hohmann(target)))
}

/// Seeds `count` total Trojan & L1 test particles around Jupiter's Lagrange points.
#[no_mangle]
pub extern "C" fn orbits_add_trojans(handle: usize, count: u32) -> i32 {
    clear_error();
    finish_result(with_view_mut(handle, |v| v.add_trojans(count)))
}

/// Resets the Kozai–Lidov binary preset with initial planet inclination `inclination_deg` (degrees).
#[no_mangle]
pub extern "C" fn orbits_set_kozai_inclination(handle: usize, inclination_deg: f64) -> i32 {
    clear_error();
    finish_result(with_view_mut(handle, |v| {
        v.set_kozai_inclination(inclination_deg)
    }))
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn orbits_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    clear_error();
    if with_view_mut(handle, |v| v.camera.orbit(d_yaw, d_pitch)).is_some() {
        0
    } else {
        -1
    }
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn orbits_zoom(handle: usize, factor: f64) -> i32 {
    clear_error();
    if with_view_mut(handle, |v| v.camera.zoom(factor)).is_some() {
        0
    } else {
        -1
    }
}

/// Sets the camera yaw (rad), pitch (rad), and distance directly.
#[no_mangle]
pub extern "C" fn orbits_set_camera(handle: usize, yaw: f64, pitch: f64, dist: f64) -> i32 {
    clear_error();
    if with_view_mut(handle, |v| {
        if yaw.is_finite() {
            v.camera.yaw = yaw;
        }
        if pitch.is_finite() {
            v.camera.pitch = pitch;
        }
        if dist.is_finite() && dist > 0.0 {
            v.camera.distance = dist;
        }
        v.camera.clamp();
    })
    .is_some()
    {
        0
    } else {
        -1
    }
}

/// Returns the mesh/texture revision counter.
#[no_mangle]
pub extern "C" fn orbits_mesh_version(handle: usize) -> u32 {
    with_view(handle, OrbitsView::mesh_version).unwrap_or(0)
}

/// Returns the bit-exact 64-bit state fingerprint of the underlying n-body system.
#[no_mangle]
pub extern "C" fn orbits_fingerprint(handle: usize) -> u64 {
    clear_error();
    with_view(handle, OrbitsView::fingerprint).unwrap_or(0)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn orbits_mesh_count(handle: usize) -> i32 {
    with_view(handle, |v| v.scene.meshes.len() as i32).unwrap_or(-1)
}

/// Pointer to mesh `id` vertex buffer (`[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn orbits_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn orbits_mesh_vertices_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len())
    })
    .unwrap_or(0)
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn orbits_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn orbits_mesh_surface_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.surface.len())
    })
    .unwrap_or(0)
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn orbits_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn orbits_mesh_indices_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len())
    })
    .unwrap_or(0)
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn orbits_texture_count(handle: usize) -> i32 {
    with_view(handle, |v| v.scene.textures.len() as i32).unwrap_or(-1)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn orbits_texture_width(handle: usize, id: u32) -> u32 {
    with_view(handle, |v| {
        v.scene.textures.get(id as usize).map_or(0, |t| t.width)
    })
    .unwrap_or(0)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn orbits_texture_height(handle: usize, id: u32) -> u32 {
    with_view(handle, |v| {
        v.scene.textures.get(id as usize).map_or(0, |t| t.height)
    })
    .unwrap_or(0)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub extern "C" fn orbits_texture_srgb(handle: usize, id: u32) -> i32 {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(-1, |t| i32::from(t.srgb))
    })
    .unwrap_or(-1)
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn orbits_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn orbits_texture_pixels_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(0, |t| t.pixels.len())
    })
    .unwrap_or(0)
}

/// Encodes one WebGL2 command buffer frame via `encode_frame` and returns its word count.
#[no_mangle]
pub extern "C" fn orbits_frame(handle: usize, width: u32, height: u32) -> i32 {
    clear_error();
    with_view_mut(handle, |v| v.encode(width, height) as i32).unwrap_or(-1)
}

/// Pointer to the encoded frame command buffer words.
#[no_mangle]
pub extern "C" fn orbits_commands_ptr(handle: usize) -> *const u32 {
    with_view(handle, OrbitsView::commands_ptr).unwrap_or(core::ptr::null())
}

/// Returns the byte length of the UTF-8 JSON readouts buffer (`-1` on invalid handle).
#[no_mangle]
pub extern "C" fn orbits_readouts(handle: usize) -> i32 {
    clear_error();
    with_view(handle, |v| v.text_len() as i32).unwrap_or(-1)
}

/// Pointer to the UTF-8 JSON readouts buffer.
#[no_mangle]
pub extern "C" fn orbits_readouts_ptr(handle: usize) -> *const u8 {
    clear_error();
    with_view(handle, OrbitsView::text_ptr).unwrap_or(core::ptr::null())
}
