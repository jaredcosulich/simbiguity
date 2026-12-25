//! C-ABI (`extern "C"`) bridge exports, [`WorldPlace`], luminance estimation
//! and handle table for [`crate::world::WorldView`].

use simbiguity_render::Scene;

use crate::landscape_scene::SkyLighting;
use crate::status::{fail, fail_str, BridgeSlot, ViewTable, ERR_HANDLE, ERR_INDEX, OK};
use crate::world::WorldView;

/// Named bookmark places selectable via [`render_world_set_place`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WorldPlace {
    /// Inside the cottage facing the open front door (`#inside`).
    Inside = 0,
    /// Standing on the front doorway threshold looking out (`#doorway`).
    Doorway = 1,
    /// Out on the sunlit hillside looking down the valley (`#hillside`).
    Hillside = 2,
    /// Out on the hillside looking back at the cottage (`#look-back`).
    LookBack = 3,
}

impl WorldPlace {
    /// Converts a bridge integer (`0..=3`) into a [`WorldPlace`].
    pub fn from_u32(v: u32) -> WorldPlace {
        match v {
            1 => WorldPlace::Doorway,
            2 => WorldPlace::Hillside,
            3 => WorldPlace::LookBack,
            _ => WorldPlace::Inside,
        }
    }
}

/// Estimates physical average scene luminance (cd/m²) seen by the eye indoors
/// vs outdoors so `AutoExposure` adapts naturally (~6+ EV jump stepping out
/// into noon sunlight, warm low-EV glow indoors and at dusk).
pub(crate) fn estimate_scene_luminance(
    inside: bool,
    lighting: &SkyLighting,
    door_open: bool,
) -> f64 {
    let sin_e = simbiguity_math::float::sin(lighting.sun_elevation_deg.to_radians()).max(0.0);
    let outdoor_lux = (lighting.daylight.sun_lux * sin_e + lighting.daylight.ambient_lux).max(15.0);
    let outdoor_lum = (outdoor_lux * 0.18 / core::f64::consts::PI).max(0.5);
    if !inside {
        return outdoor_lum;
    }
    let daylight_factor = if door_open { 0.032 } else { 0.015 };
    let indoor_lux = 85.0 + outdoor_lux * daylight_factor;
    (indoor_lux * 0.18 / core::f64::consts::PI).max(1.5)
}

impl BridgeSlot for WorldView {
    fn scene(&self) -> &Scene {
        &self.scene
    }
    fn encode_len(&mut self, width: u32, height: u32) -> i32 {
        self.encode(width, height) as i32
    }
    fn commands_ptr(&self) -> *const u32 {
        self.command_words().as_ptr()
    }
    fn fill_readouts(&mut self) -> i32 {
        self.update_readouts();
        self.readouts_slice().len() as i32
    }
    fn readouts_ptr(&self) -> *const f64 {
        self.readouts_slice().as_ptr()
    }
    fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
        self
    }
}

thread_local! {
    static VIEWS: ViewTable = const { ViewTable::new("world") };
}

#[inline(never)]
fn with_view_dyn(handle: u32, f: &mut dyn FnMut(&mut WorldView) -> i32) -> i32 {
    VIEWS.with(|t| match t.borrow_slot(handle) {
        Some(mut slot) => match slot.as_any_mut().downcast_mut::<WorldView>() {
            Some(v) => f(v),
            None => ERR_HANDLE,
        },
        None => ERR_HANDLE,
    })
}

#[inline(never)]
fn with_view_u32(handle: u32, arg: u32, f: fn(&mut WorldView, u32)) -> i32 {
    with_view_dyn(handle, &mut |v| {
        f(v, arg);
        OK
    })
}

#[inline(never)]
fn with_view_f64s(handle: u32, args: [f64; 4], f: fn(&mut WorldView, [f64; 4])) -> i32 {
    with_view_dyn(handle, &mut |v| {
        f(v, args);
        OK
    })
}

/// Applies `f` to the live [`WorldView`] behind `handle`, returning `0` if invalid.
pub(crate) fn fingerprint_with(handle: u32, f: fn(&WorldView) -> u64) -> u64 {
    let mut out = 0u64;
    let _ = with_view_dyn(handle, &mut |v| {
        out = f(v);
        OK
    });
    out
}

/// Builds the walkable world at `Core` stage (cottage + inner clipmap + sky)
/// and returns its handle (`>= 1`).
#[no_mangle]
pub extern "C" fn render_world_new(seed: u32, hour: f64) -> u32 {
    let v = WorldView::new(seed, hour);
    VIEWS.with(|t| t.push(std::boxed::Box::new(v)) as u32)
}

/// Releases a walkable world view.
#[no_mangle]
pub extern "C" fn render_world_free(handle: u32) -> i32 {
    VIEWS.with(|t| t.free(handle))
}

/// Advances staged streaming load up to `budget_ms` and returns the active
/// stage (`0=Core, 1=Rings, 2=Rocks, 3=Fields, 4=Colliders, 5=Done`).
#[no_mangle]
pub extern "C" fn render_world_stream_step(handle: u32, budget_ms: f64) -> i32 {
    with_view_dyn(handle, &mut |v| v.stream_step(budget_ms) as i32)
}

/// Advances walking motion and eye adaptation using fixed `1/60 s` substeps.
#[no_mangle]
pub extern "C" fn render_world_step(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    with_view_f64s(handle, [forward, strafe, dt, 0.0], |v, a| {
        v.step(a[0], a[1], a[2]);
    })
}

/// Turns the first-person camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn render_world_look(handle: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view_f64s(handle, [d_yaw, d_pitch, 0.0, 0.0], |v, a| {
        v.look(a[0], a[1]);
    })
}

/// Moves the single live sun to `hour` (`0..24`), updating both cottage and hills.
#[no_mangle]
pub extern "C" fn render_world_set_hour(handle: u32, hour: f64) -> i32 {
    with_view_f64s(handle, [hour, 0.0, 0.0, 0.0], |v, a| {
        v.set_hour(a[0]);
    })
}

/// Opens (`open != 0`) or shuts (`open == 0`) the cottage front door.
#[no_mangle]
pub extern "C" fn render_world_set_door(handle: u32, open: u32) -> i32 {
    with_view_u32(handle, open, |v, o| {
        v.set_door(o != 0);
    })
}

/// Jumps to a named place (`0=inside, 1=doorway, 2=hillside, 3=look-back`).
#[no_mangle]
pub extern "C" fn render_world_set_place(handle: u32, place: u32) -> i32 {
    with_view_u32(handle, place, |v, p| {
        v.set_place(WorldPlace::from_u32(p));
    })
}

/// Positions the walker at `(x, z)` metres facing `(yaw_deg, pitch_deg)`.
#[no_mangle]
pub extern "C" fn render_world_set_pose(
    handle: u32,
    x: f64,
    z: f64,
    yaw_deg: f64,
    pitch_deg: f64,
) -> i32 {
    with_view_f64s(handle, [x, z, yaw_deg, pitch_deg], |v, a| {
        v.set_pose(a[0], a[1], a[2], a[3]);
    })
}

/// Replaces rock species `slot` (`0` = granite, `1` = slate) with a decoded
/// CC0 `.sbmesh` model from linear memory.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_world_load_rock(handle: u32, slot: u32, ptr: *const u8, len: u32) -> i32 {
    if ptr.is_null() || len == 0 || len > (16 << 20) {
        return fail_str(ERR_INDEX, "invalid .sbmesh buffer");
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    with_view_dyn(handle, &mut |v| match v.load_rock(slot as usize, bytes) {
        Ok(()) => OK,
        Err(msg) => fail(ERR_INDEX, msg),
    })
}

/// Culls through exterior portals and encodes one frame; returns word count.
#[no_mangle]
pub extern "C" fn render_world_encode(handle: u32, width: u32, height: u32) -> i32 {
    VIEWS.with(|t| t.encode(handle, width, height))
}

/// Pointer to the encoded command buffer's `u32` words.
#[no_mangle]
pub extern "C" fn render_world_commands_ptr(handle: u32) -> *const u32 {
    VIEWS.with(|t| t.commands_ptr(handle))
}

/// Refreshes and returns the number of world readouts.
#[no_mangle]
pub extern "C" fn render_world_readouts(handle: u32) -> i32 {
    VIEWS.with(|t| t.readouts(handle))
}

/// Pointer to the world readouts `f64` array.
#[no_mangle]
pub extern "C" fn render_world_readouts_ptr(handle: u32) -> *const f64 {
    VIEWS.with(|t| t.readouts_ptr(handle))
}

/// Number of meshes registered in this world scene.
#[no_mangle]
pub extern "C" fn render_world_mesh_count(handle: u32) -> i32 {
    VIEWS.with(|t| t.mesh_count(handle))
}

/// Float count of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn render_world_mesh_vertices_len(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, id, 0))
}

/// Pointer to mesh `id`'s interleaved position+normal floats.
#[no_mangle]
pub extern "C" fn render_world_mesh_vertices_ptr(handle: u32, id: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(handle, id, 0)).cast()
}

/// Float count of mesh `id`'s surface buffer (UV + tangent), or 0.
#[no_mangle]
pub extern "C" fn render_world_mesh_surface_len(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, id, 1))
}

/// Pointer to mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn render_world_mesh_surface_ptr(handle: u32, id: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(handle, id, 1)).cast()
}

/// Index count of mesh `id`.
#[no_mangle]
pub extern "C" fn render_world_mesh_indices_len(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, id, 2))
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn render_world_mesh_indices_ptr(handle: u32, id: u32) -> *const u32 {
    VIEWS.with(|t| t.mesh_ptr(handle, id, 2)).cast()
}

/// Number of textures registered in this world scene.
#[no_mangle]
pub extern "C" fn render_world_texture_count(handle: u32) -> i32 {
    VIEWS.with(|t| t.tex_count(handle))
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn render_world_texture_width(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, id, 0))
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn render_world_texture_height(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, id, 1))
}

/// Whether texture `id` is sRGB (`1`) or linear (`0`).
#[no_mangle]
pub extern "C" fn render_world_texture_srgb(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, id, 2))
}

/// Byte count of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn render_world_texture_pixels_len(handle: u32, id: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, id, 3))
}

/// Pointer to texture `id`'s RGBA8 pixels.
#[no_mangle]
pub extern "C" fn render_world_texture_pixels_ptr(handle: u32, id: u32) -> *const u8 {
    VIEWS.with(|t| t.tex_ptr(handle, id))
}
