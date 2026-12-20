//! The flagship period room's browser bridge (`render_flagship_*`):
//! walkable furnished period room with `Look::realistic()`, four lighting
//! presets (Noon, Golden Hour, Evening Lamplight, Moonlight), animated cloth
//! curtain, dynamic resolution governor, and 3-seed chair comparison mode.

mod bake;
mod dispatch;
mod governor;
mod photo;
pub use bake::{
    render_flagship_load_bake, render_flagship_mesh_lightmap_uv_len,
    render_flagship_mesh_lightmap_uv_ptr, render_flagship_set_bake_enabled,
    render_flagship_set_carried_box, render_flagship_set_ev100, render_flagship_set_light_scales,
};
pub(crate) use dispatch::{
    with_view_f64_0, with_view_i32_0, with_view_i32_f64, with_view_i32_u32, with_view_i32_u32_2,
    with_view_ptr_0, with_view_ptr_u32,
};
pub use governor::{QualityLadder, QualityRung, QualityState};
pub use photo::{
    render_flagship_photo_begin, render_flagship_photo_pixels_len,
    render_flagship_photo_pixels_ptr, render_flagship_photo_progress, render_flagship_photo_step,
    render_flagship_trace_camera, render_flagship_trace_camera_ptr,
    render_flagship_trace_scene_pack, render_flagship_trace_scene_pack_len,
    render_flagship_trace_scene_pack_ptr, render_flagship_trace_scene_refit,
};

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_physics::{CharacterController, CharacterInput, CharacterSettings};
use simbiguity_render::{
    encode_frame, AutoExposure, CommandBuffer, FirstPersonCamera, FrameBuf, Look,
};

use crate::flagship_scene::{
    build_flagship_reflections, build_flagship_room, build_flagship_room_for_bake, build_showcase,
    FlagshipPreset, FlagshipRoom, FlagshipViewMode, DEFAULT_SEED,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Number of `f64` values reported by [`render_flagship_readouts`].
pub const FLAGSHIP_READOUT_COUNT: usize = 18;

/// Default player start pose (foot position) inside the flagship room:
/// near the south-west corner looking diagonally across the rug, chair,
/// writing table, sunlit window, bookcase and door.
pub const ROOM_START_FOOT: Vec3 = Vec3::new(-1.35, 0.0, 1.55);
/// Default yaw (radians) facing north-east toward the window, table and sofa.
pub const ROOM_START_YAW: f64 = -0.68;
/// Default pitch (radians) looking slightly downward across the furnishings.
pub const ROOM_START_PITCH: f64 = -0.14;

/// Default camera pose for the 3-seed chair comparison studio.
pub const SEEDS_START_FOOT: Vec3 = Vec3::new(0.0, 0.0, 1.65);
/// Default yaw for the 3-seed chair showcase (facing -Z).
pub const SEEDS_START_YAW: f64 = 0.0;
/// Default pitch for the 3-seed chair showcase.
pub const SEEDS_START_PITCH: f64 = -0.26;

/// Interactive flagship room view owned by a WASM handle (also used directly
/// by `xtask` realism scoring).
pub struct FlagshipView {
    /// The scene, colliders and cloth curtain.
    pub room: FlagshipRoom,
    /// First-person character controller for walking the room.
    pub player: CharacterController,
    /// Active camera derived from the character controller.
    pub camera: FirstPersonCamera,
    /// Dynamic-resolution / look state.
    pub look: Look,
    /// Ordered adaptive quality-ladder governor (render scale -> GI -> shadows -> probe GI).
    pub quality: QualityLadder,
    still_mode: bool,
    buf: FrameBuf,
    cmds: CommandBuffer,
    readouts: [f64; FLAGSHIP_READOUT_COUNT],
    bindings_json: Vec<u8>,
    saved_surface_detail: Vec<(f32, f32, u8)>,
    live_gpu: Option<simbiguity_render::LiveGpuScene>,
    trace_pack: Vec<u8>,
    trace_camera: [f32; simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS],
    photo: Option<simbiguity_render::PhotoRenderer>,
}

impl FlagshipView {
    /// Creates a new flagship view for `preset`, `mode` and `seed`.
    pub fn new(preset: FlagshipPreset, mode: FlagshipViewMode, seed: u64) -> FlagshipView {
        FlagshipView::new_inner(preset, mode, seed, true)
    }

    /// Creates a new flagship view without eager live irradiance probe baking,
    /// intended for fast browser startup when a `.sbbake` asset is loaded
    /// immediately afterwards.
    pub fn new_for_bake(preset: FlagshipPreset, mode: FlagshipViewMode, seed: u64) -> FlagshipView {
        FlagshipView::new_inner(preset, mode, seed, false)
    }

    fn new_inner(
        preset: FlagshipPreset,
        mode: FlagshipViewMode,
        seed: u64,
        prebake_probes: bool,
    ) -> FlagshipView {
        let room = match mode {
            FlagshipViewMode::Room if prebake_probes => build_flagship_room(preset, seed),
            FlagshipViewMode::Room => build_flagship_room_for_bake(preset, seed),
            FlagshipViewMode::Reflections => build_flagship_reflections(preset, seed),
            other => build_showcase(other, seed),
        };
        let (foot, yaw, pitch) = match mode {
            FlagshipViewMode::Room => (ROOM_START_FOOT, ROOM_START_YAW, ROOM_START_PITCH),
            FlagshipViewMode::Reflections => (Vec3::new(0.28, 0.0, 0.42), -1.06, -0.58),
            FlagshipViewMode::OpenProps => (Vec3::new(0.05, 0.0, 1.45), 0.0, -0.22),
            FlagshipViewMode::StudioSeeds => (Vec3::new(0.0, 0.0, 2.35), 0.0, -0.20),
            FlagshipViewMode::Seeds => (SEEDS_START_FOOT, SEEDS_START_YAW, SEEDS_START_PITCH),
        };
        let settings = CharacterSettings {
            walk_speed: 2.6,
            ..CharacterSettings::default()
        };
        let player = CharacterController::new(foot, settings).unwrap_or(CharacterController {
            position: foot,
            velocity: Vec3::ZERO,
            grounded: true,
            ground: None,
            settings,
        });
        let camera = FirstPersonCamera {
            position: player.eye(),
            yaw,
            pitch,
            fov_y: 58_f64.to_radians(),
            near: 0.06,
            far: 40.0,
            ..FirstPersonCamera::default()
        };
        let look = Look::realistic()
            .with_render_scale(room.scene.render_scale)
            .with_auto_exposure(AutoExposure::from_ev100(room.scene.ev100));
        let mut buf = FrameBuf::new();
        buf.ltc_tables = Some(simbiguity_render::LtcTables::default_tables());
        let bindings_json =
            simbiguity_render::format_texture_bindings_json(&room.scene.texture_bindings)
                .into_bytes();
        let mut view = FlagshipView {
            room,
            player,
            camera,
            look,
            quality: QualityLadder::new(),
            still_mode: false,
            buf,
            cmds: CommandBuffer::new(),
            readouts: [0.0; FLAGSHIP_READOUT_COUNT],
            bindings_json,
            saved_surface_detail: Vec::new(),
            live_gpu: None,
            trace_pack: Vec::new(),
            trace_camera: [0.0; simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS],
            photo: None,
        };
        view.refresh_readouts();
        view
    }

    /// Switches lighting preset in-place in room mode (preserving camera pose,
    /// cloth state, eye adaptation, meshes, textures, and cached mesh bounds so
    /// switching presets does not hitch), or rebuilds the room when leaving a
    /// showcase mode.
    pub fn set_preset(&mut self, preset: FlagshipPreset) {
        let is_room_like = matches!(
            self.room.mode,
            FlagshipViewMode::Room | FlagshipViewMode::Reflections
        );
        if self.room.preset == preset && is_room_like {
            return;
        }
        let prev_auto_exposure = self.look.auto_exposure;
        if is_room_like {
            self.room.apply_preset(preset);
            self.buf.probes_sent = None;
            self.buf.refl_probes_sent = None;
            self.buf.sky_ibl_sent = None;
        } else {
            let seed = self.room.seed;
            self.room = build_flagship_room(preset, seed);
            self.bindings_json =
                simbiguity_render::format_texture_bindings_json(&self.room.scene.texture_bindings)
                    .into_bytes();
            self.saved_surface_detail.clear();
            let ltc_tables = self.buf.ltc_tables.take();
            self.buf = FrameBuf::new();
            self.buf.ltc_tables = ltc_tables;
        }
        self.look = Look::realistic()
            .with_render_scale(self.room.scene.render_scale)
            .with_auto_exposure(prev_auto_exposure);
        self.quality.reset();
        self.still_mode = false;
        self.room.scene.shadow_cascade_size = self.quality.rung().shadow_resolution();
        self.room.scene.ev100 = self.look.ev100();
        self.refresh_readouts();
    }

    /// Switches between the walkable furnished room and the 3-seed chair showcase.
    pub fn set_mode(&mut self, mode: FlagshipViewMode) {
        if self.room.mode == mode {
            return;
        }
        *self = FlagshipView::new(self.room.preset, mode, self.room.seed);
    }

    /// Installs a decoded CC0 `.sbmesh` asset (`"ceramic_vase"`, `"brass_vase"`,
    /// `"alarm_clock"`, `"brass_lantern"`, `"scanned_chair"`) into every matching
    /// dressed room placement with its LOD chain, catalog material and lowest-LOD collider.
    pub fn load_scanned_model(
        &mut self,
        id: &str,
        bytes: &[u8],
    ) -> Result<usize, std::string::String> {
        let upgraded = self.room.load_scanned_model(id, bytes)?;
        self.bindings_json =
            simbiguity_render::format_texture_bindings_json(&self.room.scene.texture_bindings)
                .into_bytes();
        self.saved_surface_detail.clear();
        self.refresh_readouts();
        Ok(upgraded)
    }

    /// Rebuilds the active view with a new base `seed`.
    pub fn set_seed(&mut self, seed: u64) {
        let seed = seed.max(1);
        *self = FlagshipView::new(self.room.preset, self.room.mode, seed);
    }

    /// Turns the first-person camera by `(d_yaw, d_pitch)` radians.
    pub fn look_delta(&mut self, d_yaw: f64, d_pitch: f64) {
        if d_yaw.abs() > 1e-6 || d_pitch.abs() > 1e-6 {
            self.still_mode = false;
        }
        self.camera.yaw += d_yaw;
        let lim = 80_f64.to_radians();
        self.camera.pitch = simbiguity_math::clamp_f64(self.camera.pitch + d_pitch, -lim, lim);
    }

    /// Steps walking movement, cloth curtain simulation, and eye auto-exposure
    /// by `dt` seconds.
    pub fn step(&mut self, forward: f64, strafe: f64, dt: f64) {
        let clamped_dt = simbiguity_math::clamp_f64(dt, 0.0, 0.05);
        if clamped_dt > 0.0 {
            self.still_mode = forward.abs() <= 1e-6 && strafe.abs() <= 1e-6;
            let input = CharacterInput::from_yaw(forward, strafe, self.camera.yaw);
            let _ = self.player.step(&input, &self.room.colliders, clamped_dt);
            self.camera.position = self.player.eye();
            self.room.step_cloth(clamped_dt);
            if self.room.refl_dirty_faces > 0 {
                self.room.step_reflection_probe();
            }
            self.look
                .step_exposure(&mut self.room.scene, self.camera.position, clamped_dt);
        }
        self.refresh_readouts();
    }

    /// Advances eye auto-exposure by `dt` seconds (without moving the walker or
    /// cloth) and returns the adapted EV₁₀₀.
    pub fn step_exposure(&mut self, dt: f64) -> f64 {
        let ev = if dt.is_finite() && dt > 0.0 {
            self.look
                .step_exposure(&mut self.room.scene, self.camera.position, dt)
        } else {
            self.room.scene.ev100
        };
        self.refresh_readouts();
        ev
    }

    /// Current eye adaptation luminance, cd/m².
    pub fn adaptation_luminance(&self) -> f64 {
        self.look.adaptation_luminance()
    }

    /// Current active camera EV₁₀₀.
    pub fn ev100(&self) -> f64 {
        self.room.scene.ev100
    }

    /// Snapshot of the current adaptive quality-ladder state.
    pub fn quality_state(&self) -> QualityState {
        self.quality.state(&self.look.governor)
    }

    /// Feeds measured frame cost (milliseconds) and explicit camera motion state
    /// into the ordered quality-ladder governor, updating scene render scale and
    /// shadow-cascade resolution.
    pub fn report_frame_with_motion(&mut self, frame_ms: f64, camera_moving: bool) -> QualityState {
        let state = self
            .quality
            .step(&mut self.look.governor, frame_ms, camera_moving);
        self.room.scene.render_scale = state.render_scale;
        self.room.scene.shadow_cascade_size = state.shadow_resolution;
        self.refresh_readouts();
        state
    }

    /// Feeds measured frame cost (milliseconds) into the ordered quality-ladder
    /// governor, using the latest `step`/`look_delta` motion state.
    pub fn report_frame_ms(&mut self, frame_ms: f64) {
        let moving = !self.still_mode;
        let _ = self.report_frame_with_motion(frame_ms, moving);
    }

    /// Overrides the internal dynamic render scale (`0.5..=1.0`) for temporal
    /// upscaling while keeping the output canvas at native resolution.
    pub fn set_render_scale(&mut self, scale: f64) {
        if scale.is_finite() {
            self.look.governor.set_scale(scale);
            self.room.scene.render_scale = self.look.governor.scale();
            self.quality.sync_render_scale(
                self.room.scene.render_scale,
                self.look.governor.config.max_scale,
            );
        }
        self.refresh_readouts();
    }

    /// Encodes one frame into draw commands.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.room.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words()
    }

    fn refresh_readouts(&mut self) {
        let eye = self.camera.position;
        let q = self.quality.state(&self.look.governor);
        self.readouts = [
            eye.x,
            eye.y,
            eye.z,
            self.camera.yaw.to_degrees(),
            self.camera.pitch.to_degrees(),
            self.room.scene.ev100,
            self.room.scene.render_scale,
            self.room.prop_count as f64,
            self.room.triangle_count as f64,
            self.room.preset as u32 as f64,
            self.room.mode as u32 as f64,
            self.room.seed as f64,
            self.look.adaptation_luminance(),
            f64::from(q.rung.code()),
            q.gi_scale,
            q.gi_samples,
            f64::from(q.shadow_resolution),
            if q.use_probe_gi { 1.0 } else { 0.0 },
        ];
    }
}

thread_local! {
    static VIEWS: RefCell<Vec<Option<FlagshipView>>> = const { RefCell::new(Vec::new()) };
}

#[inline(never)]
fn with_view_dyn(handle: u32, f: &mut dyn FnMut(&mut FlagshipView)) -> bool {
    VIEWS.with(|cell| {
        let mut list = cell.borrow_mut();
        let idx = handle.checked_sub(1).map(|i| i as usize);
        match idx.and_then(|i| list.get_mut(i)).and_then(Option::as_mut) {
            Some(v) => {
                f(v);
                true
            }
            None => {
                crate::status::fail_str(ERR_HANDLE, "invalid flagship handle");
                false
            }
        }
    })
}

fn with_view<T>(handle: u32, mut default: T, mut f: impl FnMut(&mut FlagshipView) -> T) -> T {
    with_view_dyn(handle, &mut |v| {
        default = f(v);
    });
    default
}

/// Allocates a new flagship period room view and returns its handle (never 0).
#[no_mangle]
pub extern "C" fn render_flagship_new(preset: u32, mode: u32, seed: u32) -> u32 {
    alloc_flagship_view(preset, mode, seed, true)
}

/// Allocates a new flagship period room view without eager live probe baking
/// for fast startup when a `.sbbake` asset will be loaded immediately.
#[no_mangle]
pub extern "C" fn render_flagship_new_baked(preset: u32, mode: u32, seed: u32) -> u32 {
    alloc_flagship_view(preset, mode, seed, false)
}

fn alloc_flagship_view(preset: u32, mode: u32, seed: u32, prebake_probes: bool) -> u32 {
    let seed = if seed == 0 {
        DEFAULT_SEED
    } else {
        u64::from(seed)
    };
    let preset = FlagshipPreset::from_code(preset);
    let mode = FlagshipViewMode::from_code(mode);
    let view = if prebake_probes {
        FlagshipView::new(preset, mode, seed)
    } else {
        FlagshipView::new_for_bake(preset, mode, seed)
    };
    VIEWS.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(slot) = list.iter().position(Option::is_none) {
            list[slot] = Some(view);
            (slot + 1) as u32
        } else {
            list.push(Some(view));
            list.len() as u32
        }
    })
}

/// Frees a flagship view handle.
#[no_mangle]
pub extern "C" fn render_flagship_free(handle: u32) -> i32 {
    VIEWS.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(slot) = handle.checked_sub(1).and_then(|i| list.get_mut(i as usize)) {
            if slot.is_some() {
                *slot = None;
                return OK;
            }
        }
        fail(ERR_HANDLE, "invalid flagship handle".into())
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
    with_view(handle, ERR_HANDLE, |v| {
        v.look_delta(d_yaw, d_pitch);
        OK
    })
}

/// Steps walking physics, cloth curtain simulation, and eye auto-exposure.
#[no_mangle]
pub extern "C" fn render_flagship_step(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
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

/// Resets camera and curtain to the default pose for the current preset/mode.
#[no_mangle]
pub extern "C" fn render_flagship_reset(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        *v = FlagshipView::new(v.room.preset, v.room.mode, v.room.seed);
        OK
    })
}

/// Encodes one frame into draw commands; returns the word count.
#[no_mangle]
pub extern "C" fn render_flagship_encode(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_2(handle, width, height, |v, w, h| v.encode(w, h).len() as i32)
}

/// Pointer to the encoded draw-command words.
#[no_mangle]
pub extern "C" fn render_flagship_commands_ptr(handle: u32) -> *const u32 {
    with_view_ptr_0(handle, |v| v.cmds.words().as_ptr().cast()).cast()
}

/// Number of meshes in the flagship scene.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_count(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.room.scene.meshes.len() as i32)
}

#[inline(never)]
fn flagship_mesh_len(handle: u32, index: u32, kind: u32) -> i32 {
    with_view_i32_u32_2(handle, index, kind, |v, idx, k| {
        match v.room.scene.meshes.get(idx as usize) {
            Some(m) => match k {
                0 => m.vertices.len() as i32,
                1 => m.indices.len() as i32,
                _ => m.surface.len() as i32,
            },
            None => crate::status::fail_str(ERR_INDEX, "mesh index out of range"),
        }
    })
}

#[inline(never)]
fn flagship_mesh_ptr(handle: u32, index: u32, kind: u32) -> *const () {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| {
        if let Some(m) = v.room.scene.meshes.get(index as usize) {
            out = match kind {
                0 => m.vertices.as_ptr().cast(),
                1 => m.indices.as_ptr().cast(),
                _ => m.surface.as_ptr().cast(),
            };
        }
    });
    out
}

#[inline(never)]
fn flagship_tex_stat(handle: u32, index: u32, kind: u32) -> i32 {
    with_view_i32_u32_2(handle, index, kind, |v, idx, k| {
        match v.room.scene.textures.get(idx as usize) {
            Some(t) => match k {
                0 => t.width as i32,
                1 => t.height as i32,
                2 => i32::from(t.srgb),
                _ => t.pixels.len() as i32,
            },
            None => crate::status::fail_str(ERR_INDEX, "texture index out of range"),
        }
    })
}

/// Vertex float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_len(handle: u32, index: u32) -> i32 {
    flagship_mesh_len(handle, index, 0)
}

/// Pointer to vertex floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_ptr(handle: u32, index: u32) -> *const f32 {
    flagship_mesh_ptr(handle, index, 0).cast()
}

/// Index count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_len(handle: u32, index: u32) -> i32 {
    flagship_mesh_len(handle, index, 1)
}

/// Pointer to triangle indices of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_ptr(handle: u32, index: u32) -> *const u32 {
    flagship_mesh_ptr(handle, index, 1).cast()
}

/// Surface (UV + tangent) float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_len(handle: u32, index: u32) -> i32 {
    flagship_mesh_len(handle, index, 2)
}

/// Pointer to surface floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_ptr(handle: u32, index: u32) -> *const f32 {
    flagship_mesh_ptr(handle, index, 2).cast()
}

/// Number of procedural textures uploaded in the scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_count(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.room.scene.textures.len() as i32)
}

/// Width of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_width(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 0)
}

/// Height of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_height(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 1)
}

/// `1` if texture `index` is sRGB, `0` if linear.
#[no_mangle]
pub extern "C" fn render_flagship_texture_srgb(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 2)
}

/// Byte length of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_len(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 3)
}

/// Pointer to RGBA8 bytes of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_ptr(handle: u32, index: u32) -> *const u8 {
    with_view_ptr_u32(handle, index, |v, idx| {
        v.room
            .scene
            .textures
            .get(idx as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr().cast())
    })
    .cast()
}

/// Byte length of the JSON progressive texture-binding list for this scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_bindings_len(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.bindings_json.len() as i32)
}

/// Pointer to UTF-8 JSON describing progressive scanned and 1024px procedural
/// texture upgrade bindings for this scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_bindings_ptr(handle: u32) -> *const u8 {
    with_view_ptr_0(handle, |v| v.bindings_json.as_ptr().cast()).cast()
}

/// Enables (`enabled != 0`) or disables (`enabled == 0`) fine detail maps,
/// stochastic anti-tiling, and macro variation across all scene nodes (for
/// before/after surface comparison).
#[no_mangle]
pub extern "C" fn render_flagship_set_surface_detail(handle: u32, enabled: u32) -> i32 {
    with_view_i32_u32(handle, enabled, |v, on| {
        simbiguity_render::set_scene_surface_detail(
            &mut v.room.scene.nodes,
            &mut v.saved_surface_detail,
            on != 0,
        );
        OK
    })
}

/// Installs a CC0 `.sbmesh` asset (`ptr`, `len` bytes from `render_mem_alloc`)
/// for asset kind (`0` = `ceramic_vase`, `1` = `brass_vase`, `2` = `alarm_clock`,
/// `3` = `brass_lantern`, `4` = `scanned_chair`) into matching dressed slots of
/// the flagship room. Returns upgraded placement count or a negative error code.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_flagship_load_model(
    handle: u32,
    kind: u32,
    ptr: *const u8,
    len: u32,
) -> i32 {
    let id = match kind {
        0 => "ceramic_vase",
        1 => "brass_vase",
        2 => "alarm_clock",
        3 => "brass_lantern",
        4 => "scanned_chair",
        _ => return crate::status::fail_str(ERR_INDEX, "unknown flagship scanned model kind"),
    };
    if ptr.is_null() || len == 0 || len > (16 << 20) {
        return crate::status::fail_str(ERR_INDEX, "invalid .sbmesh buffer");
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    with_view(handle, ERR_HANDLE, |v| {
        match v.load_scanned_model(id, bytes) {
            Ok(n) => n as i32,
            Err(msg) => fail(ERR_INDEX, msg),
        }
    })
}

/// Populates and returns the readout count.
#[no_mangle]
pub extern "C" fn render_flagship_readouts(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        v.refresh_readouts();
        FLAGSHIP_READOUT_COUNT as i32
    })
}

/// Pointer to the `f64` readouts slice.
#[no_mangle]
pub extern "C" fn render_flagship_readouts_ptr(handle: u32) -> *const f64 {
    with_view_ptr_0(handle, |v| v.readouts.as_ptr().cast()).cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FlagshipView encodes a non-empty command buffer, updates readouts across
    /// preset/mode/seed transitions, and walks without penetrating walls.
    #[test]
    fn flagship_view_encodes_switches_modes_and_walks() {
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let words = view.encode(640, 400);
        assert!(!words.is_empty());
        assert_eq!(view.readouts[7] as usize, 35);
        assert_eq!(view.readouts[9] as u32, 0);

        let before_pos = view.player.position;
        view.step(1.0, 0.0, 0.1);
        assert_ne!(view.player.position, before_pos);

        view.set_preset(FlagshipPreset::Lamplight);
        assert_eq!(view.room.preset, FlagshipPreset::Lamplight);
        assert_eq!(view.readouts[9] as u32, 2);

        view.set_mode(FlagshipViewMode::Seeds);
        assert_eq!(view.room.mode, FlagshipViewMode::Seeds);
        assert_eq!(view.readouts[7] as usize, 3);

        view.set_seed(202);
        assert_eq!(view.readouts[11] as u64, 202);
        view.report_frame_ms(12.0);
        assert!(view.readouts[6] >= 0.5 && view.readouts[6] <= 1.0);
        view.look_delta(0.2, -0.1);
        assert!((view.camera.yaw - (SEEDS_START_YAW + 0.2)).abs() < 1e-12);
    }

    /// Runs one scripted pacing frame: optional mid-sequence preset switch,
    /// slow horizontal look-around, 60 Hz CPU step, and 1440p command encode.
    fn step_flagship_pacing_frame(
        view: &mut FlagshipView,
        frame: usize,
        switch_frame: usize,
        next_preset: FlagshipPreset,
    ) {
        if frame == switch_frame {
            view.set_preset(next_preset);
        }
        view.look_delta(0.02, 0.0);
        view.step(0.0, 0.0, 1.0 / 60.0);
        let words = view.encode(2560, 1440);
        assert!(!words.is_empty());
    }

    /// Switching presets in Room mode preserves camera pose, eye adaptation,
    /// and scene geometry/texture counts while re-uploading probes/IBL on the
    /// next encode; switching from Showcase mode rebuilds the room cleanly.
    #[test]
    fn set_preset_in_room_preserves_pose_adaptation_and_buffers() {
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let _ = view.encode(320, 200);
        view.look_delta(0.35, -0.05);
        let saved_yaw = view.camera.yaw;
        let saved_ev = view.ev100();
        let saved_meshes = view.room.scene.meshes.len();
        let saved_textures = view.room.scene.textures.len();

        view.set_preset(FlagshipPreset::Lamplight);
        assert_eq!(view.room.preset, FlagshipPreset::Lamplight);
        assert_eq!(view.camera.yaw, saved_yaw);
        assert_eq!(view.ev100(), saved_ev);
        assert_eq!(view.room.scene.meshes.len(), saved_meshes);
        assert_eq!(view.room.scene.textures.len(), saved_textures);
        assert!(view.buf.probes_sent.is_none());
        assert!(!view.encode(320, 200).is_empty());

        // Switching from a showcase mode returns to Room mode with full 35 props.
        view.set_mode(FlagshipViewMode::Seeds);
        assert_eq!(view.room.prop_count, 3);
        view.set_preset(FlagshipPreset::GoldenHour);
        assert_eq!(view.room.mode, FlagshipViewMode::Room);
        assert_eq!(view.room.preset, FlagshipPreset::GoldenHour);
        assert_eq!(view.room.prop_count, 35);
        assert!(!view.encode(320, 200).is_empty());
    }

    /// Required acceptance test (`flagship_room_frame_max <= 16.7 ms`):
    /// measures raw per-frame CPU stepping (slow look-around, cloth curtain,
    /// eye auto-exposure, and a mid-sequence preset switch from Noon to
    /// Evening Lamplight) plus 1440p (`2560 × 1440`) frame encoding over 120
    /// frames after one warm-up frame, asserting raw max ≤ 16.7 ms (and
    /// reporting median and p99). GPU execution time is not measured here.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_room_frame_max() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        view.step(0.0, 0.0, 1.0 / 60.0);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_flagship_pacing_frame(&mut view, frame, FRAMES / 2, FlagshipPreset::Lamplight);
        });
        std::println!("{}", stats.summary("flagship_room_frame_max"));
        if cfg!(not(coverage)) {
            assert!(
                stats.max_ms <= BUDGET_MS,
                "{} exceeded {BUDGET_MS} ms max budget",
                stats.summary("flagship_room_frame_max")
            );
        }
    }

    /// Required acceptance test (`flagship_room_frame_p99 <= 16.7 ms`):
    /// measures raw per-frame CPU stepping (slow look-around, cloth curtain,
    /// eye auto-exposure, and a mid-sequence preset switch from Noon to
    /// Evening Lamplight) plus 1440p (`2560 × 1440`) frame encoding over 120
    /// frames after one warm-up frame, asserting raw p99 ≤ 16.7 ms (and
    /// reporting median and max). GPU execution time is not measured here.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_room_frame_p99() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        view.step(0.0, 0.0, 1.0 / 60.0);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_flagship_pacing_frame(&mut view, frame, FRAMES / 2, FlagshipPreset::Lamplight);
        });
        std::println!("{}", stats.summary("flagship_room_frame_p99"));
        if cfg!(not(coverage)) {
            assert!(
                stats.p99_ms <= BUDGET_MS,
                "{} exceeded {BUDGET_MS} ms p99 budget",
                stats.summary("flagship_room_frame_p99")
            );
        }
    }

    /// Required acceptance test (`flagship_room_frame_max <= 16.7 ms` and
    /// `flagship_room_frame_p99 <= 16.7 ms`): measures raw per-frame CPU
    /// stepping (camera look, character controller, cloth curtain, eye
    /// auto-exposure, and a mid-sequence preset switch from Noon to Evening
    /// Lamplight) plus 1440p (`2560 × 1440`) frame encoding over 120 frames
    /// with at most one warm-up frame and no averaging or per-slot minimum.
    /// GPU execution time is not measured here.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_room_cpu_step_and_encode_pacing() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        // One warm-up frame so static GPU-upload caches are primed once.
        view.step(0.0, 0.0, 1.0 / 60.0);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_flagship_pacing_frame(&mut view, frame, FRAMES / 2, FlagshipPreset::Lamplight);
        });
        std::println!(
            "{}",
            stats.summary("flagship_room_cpu_step_and_encode_pacing")
        );
        if cfg!(not(coverage)) {
            stats
                .check_budget(BUDGET_MS, true, "flagship_room_cpu_step_and_encode_pacing")
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Target acceptance test: measures raw per-frame CPU stepping (slow
    /// look-around, cloth curtain, eye auto-exposure, and a mid-sequence
    /// preset switch from Evening Lamplight to Golden Hour) plus 1440p frame
    /// encoding for the 28-prop 1920s painter's room over 120 frames with one
    /// warm-up frame, asserting raw p99 ≤ 16.7 ms and raw max ≤ 16.7 ms and
    /// reporting median. GPU execution time is not measured here.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_room_with_new_props_cpu_step_and_encode_pacing() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut view = FlagshipView::new(
            FlagshipPreset::Lamplight,
            FlagshipViewMode::Room,
            DEFAULT_SEED,
        );
        assert_eq!(view.room.prop_count, 35);
        // One warm-up frame before timing raw per-frame CPU pacing.
        view.step(0.0, 0.0, 1.0 / 60.0);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_flagship_pacing_frame(&mut view, frame, FRAMES / 2, FlagshipPreset::GoldenHour);
        });
        std::println!(
            "{}",
            stats.summary("flagship_room_with_new_props_cpu_step_and_encode_pacing")
        );
        if cfg!(not(coverage)) {
            stats
                .check_budget(
                    BUDGET_MS,
                    true,
                    "flagship_room_with_new_props_cpu_step_and_encode_pacing",
                )
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// The C ABI handle lifecycle creates, queries meshes/textures/readouts,
    /// encodes a frame, resets, and frees cleanly; invalid handles fail with ERR_HANDLE.
    #[test]
    fn flagship_ffi_handle_roundtrip() {
        let h = render_flagship_new(0, 0, DEFAULT_SEED as u32);
        assert!(h > 0);
        assert!(render_flagship_mesh_count(h) > 10);
        assert!(render_flagship_texture_count(h) > 0);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        assert!(render_flagship_encode(h, 320, 200) > 0);
        assert_eq!(render_flagship_reset(h), OK);
        assert_eq!(render_flagship_step_exposure(h, 0.1), OK);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_step_exposure(h, 0.1), ERR_HANDLE);
        assert_eq!(render_flagship_encode(h, 320, 200), ERR_HANDLE);
    }

    /// Flagship C ABI control, command-buffer, and readout exports mutate the
    /// live view, return valid non-null slices, and reject freed/zero handles.
    #[test]
    fn flagship_ffi_controls_commands_and_readouts() {
        let h = render_flagship_new(0, 0, DEFAULT_SEED as u32);
        assert!(h > 0);

        let words_len = render_flagship_encode(h, 320, 200);
        assert!(words_len > 2);
        let cmds_ptr = render_flagship_commands_ptr(h);
        assert!(!cmds_ptr.is_null());
        // SAFETY: `h` is live and `words_len` was just returned by encode.
        let words = unsafe { core::slice::from_raw_parts(cmds_ptr, words_len as usize) };
        assert!(CommandBuffer::decode(words).is_ok());

        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        let r_ptr = render_flagship_readouts_ptr(h);
        assert!(!r_ptr.is_null());
        // SAFETY: `h` is live and holds `FLAGSHIP_READOUT_COUNT` f64 entries.
        let before = unsafe { core::slice::from_raw_parts(r_ptr, FLAGSHIP_READOUT_COUNT).to_vec() };

        assert_eq!(render_flagship_look(h, 0.25, -0.1), OK);
        assert_eq!(render_flagship_step(h, 1.0, 0.0, 0.05), OK);
        assert_eq!(render_flagship_report_frame_ms(h, 14.0), OK);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        // SAFETY: `h` is live and readouts were just refreshed.
        let moved = unsafe {
            core::slice::from_raw_parts(render_flagship_readouts_ptr(h), FLAGSHIP_READOUT_COUNT)
        };
        assert_ne!(moved[0], before[0]);
        assert_ne!(moved[3], before[3]);
        assert!(moved[6] >= 0.5 && moved[6] <= 1.0);

        assert_eq!(render_flagship_set_preset(h, 2), OK);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        // SAFETY: `h` is live and readouts were just refreshed.
        let preset_readouts = unsafe {
            core::slice::from_raw_parts(render_flagship_readouts_ptr(h), FLAGSHIP_READOUT_COUNT)
        };
        assert_eq!(preset_readouts[9] as u32, 2);

        assert_eq!(render_flagship_set_mode(h, 1), OK);
        assert_eq!(render_flagship_set_seed(h, 77), OK);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        // SAFETY: `h` is live and readouts were just refreshed.
        let updated = unsafe {
            core::slice::from_raw_parts(render_flagship_readouts_ptr(h), FLAGSHIP_READOUT_COUNT)
        };
        assert_eq!(updated[10] as u32, 1);
        assert_eq!(updated[11] as u64, 77);

        assert_eq!(render_flagship_step_exposure(h, 0.1), OK);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_step_exposure(h, 0.1), ERR_HANDLE);
        assert!(render_flagship_commands_ptr(h).is_null());
        assert!(render_flagship_readouts_ptr(h).is_null());
        assert_eq!(render_flagship_look(h, 0.1, 0.0), ERR_HANDLE);
        assert_eq!(render_flagship_step(h, 1.0, 0.0, 0.05), ERR_HANDLE);
        assert_eq!(render_flagship_report_frame_ms(h, 12.0), ERR_HANDLE);
        assert_eq!(render_flagship_set_preset(h, 0), ERR_HANDLE);
        assert_eq!(render_flagship_set_mode(h, 0), ERR_HANDLE);
        assert_eq!(render_flagship_set_seed(h, 1), ERR_HANDLE);
        assert!(render_flagship_commands_ptr(0).is_null());
        assert!(render_flagship_readouts_ptr(0).is_null());
    }

    /// Flagship C ABI mesh and texture buffer exports return consistent lengths
    /// and non-null pointers for valid indices, and fail cleanly on out-of-range
    /// indices or freed handles.
    #[test]
    fn flagship_ffi_mesh_and_texture_buffers() {
        let h = render_flagship_new(0, 0, DEFAULT_SEED as u32);
        assert!(h > 0);

        let mc = render_flagship_mesh_count(h);
        assert!(mc > 0);
        for i in 0..mc as u32 {
            let vlen = render_flagship_mesh_vertices_len(h, i);
            let ilen = render_flagship_mesh_indices_len(h, i);
            let slen = render_flagship_mesh_surface_len(h, i);
            assert!(vlen > 0);
            assert!(ilen > 0);
            assert!(slen >= 0);
            assert!(!render_flagship_mesh_vertices_ptr(h, i).is_null());
            assert!(!render_flagship_mesh_indices_ptr(h, i).is_null());
            assert!(!render_flagship_mesh_surface_ptr(h, i).is_null());
        }
        let oob_m = mc as u32;
        assert_eq!(render_flagship_mesh_vertices_len(h, oob_m), ERR_INDEX);
        assert!(render_flagship_mesh_vertices_ptr(h, oob_m).is_null());
        assert_eq!(render_flagship_mesh_indices_len(h, oob_m), ERR_INDEX);
        assert!(render_flagship_mesh_indices_ptr(h, oob_m).is_null());
        assert_eq!(render_flagship_mesh_surface_len(h, oob_m), ERR_INDEX);
        assert!(render_flagship_mesh_surface_ptr(h, oob_m).is_null());

        let tc = render_flagship_texture_count(h);
        assert!(tc > 0);
        for i in 0..tc as u32 {
            let w = render_flagship_texture_width(h, i);
            let ht = render_flagship_texture_height(h, i);
            let srgb = render_flagship_texture_srgb(h, i);
            let plen = render_flagship_texture_pixels_len(h, i);
            assert!(w > 0 && ht > 0);
            assert!(srgb == 0 || srgb == 1);
            assert_eq!(plen, w * ht * 4);
            assert!(!render_flagship_texture_pixels_ptr(h, i).is_null());
        }
        let oob_t = tc as u32;
        assert_eq!(render_flagship_texture_width(h, oob_t), ERR_INDEX);
        assert_eq!(render_flagship_texture_height(h, oob_t), ERR_INDEX);
        assert_eq!(render_flagship_texture_srgb(h, oob_t), ERR_INDEX);
        assert_eq!(render_flagship_texture_pixels_len(h, oob_t), ERR_INDEX);
        assert!(render_flagship_texture_pixels_ptr(h, oob_t).is_null());

        assert_eq!(render_flagship_step_exposure(h, 0.1), OK);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_step_exposure(h, 0.1), ERR_HANDLE);
        assert_eq!(render_flagship_mesh_vertices_len(h, 0), ERR_HANDLE);
        assert!(render_flagship_mesh_vertices_ptr(h, 0).is_null());
        assert_eq!(render_flagship_mesh_indices_len(h, 0), ERR_HANDLE);
        assert!(render_flagship_mesh_indices_ptr(h, 0).is_null());
        assert_eq!(render_flagship_mesh_surface_len(h, 0), ERR_HANDLE);
        assert!(render_flagship_mesh_surface_ptr(h, 0).is_null());
        assert_eq!(render_flagship_texture_width(h, 0), ERR_HANDLE);
        assert_eq!(render_flagship_texture_height(h, 0), ERR_HANDLE);
        assert_eq!(render_flagship_texture_srgb(h, 0), ERR_HANDLE);
        assert_eq!(render_flagship_texture_pixels_len(h, 0), ERR_HANDLE);
        assert!(render_flagship_texture_pixels_ptr(h, 0).is_null());
    }

    /// Target acceptance test (`baked_frame_time_p99 <= 16.7 ms`): measures raw
    /// per-frame CPU stepping (look, curtain, live per-light dimming and carried
    /// box movement) plus 1440p (`2560 × 1440`) frame encoding with baked
    /// lightmaps attached over 120 frames after one warm-up frame.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn baked_frame_time_p99() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let bake_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../site/demos/flagship-room/ref/flagship-room-noon.sbbake");
        let bytes = std::fs::read(&bake_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", bake_path.display()));

        let mut view =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        view.room
            .load_baked_light(&bytes)
            .expect("shipped noon .sbbake must load");

        // Warm-up frame uploads the baked atlas once.
        view.step(0.0, 0.0, 1.0 / 60.0);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            let t = (frame as f64) / (FRAMES as f64);
            view.camera.look(0.004, 0.0);
            view.room
                .set_light_scales([1.0, 0.3 + 0.7 * (t as f32), 1.0, 1.0], 1.0);
            view.room.set_carried_box(t);
            view.step(0.0, 0.0, 1.0 / 60.0);
            let _ = view.encode(2560, 1440);
        });
        std::println!("{}", stats.summary("baked_frame_time_p99"));
        if cfg!(not(coverage)) {
            assert!(
                stats.p99_ms <= BUDGET_MS,
                "{} exceeded {BUDGET_MS} ms p99 budget",
                stats.summary("baked_frame_time_p99")
            );
        }
    }

    /// Flagship baked-lighting C ABI exports (`render_flagship_new_baked`,
    /// `render_flagship_load_bake`, `render_flagship_set_bake_enabled`,
    /// `render_flagship_set_light_scales`, `render_flagship_set_carried_box`,
    /// `render_flagship_set_ev100`, `render_flagship_mesh_lightmap_uv_*`)
    /// load assets, mix lights live, expose lightmap UVs, and reject invalid inputs.
    #[test]
    fn flagship_bake_ffi_exports_work_and_validate_inputs() {
        let bake_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../site/demos/flagship-room/ref/flagship-room-lamplight.sbbake");
        let bytes = std::fs::read(&bake_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", bake_path.display()));

        let h = render_flagship_new_baked(2, 0, DEFAULT_SEED as u32);
        assert!(h > 0);
        assert_eq!(
            render_flagship_load_bake(h, core::ptr::null(), 0),
            ERR_INDEX
        );
        let bad = b"NOPE";
        assert_eq!(
            render_flagship_load_bake(h, bad.as_ptr(), bad.len() as u32),
            ERR_INDEX
        );
        assert_eq!(
            render_flagship_load_bake(h, bytes.as_ptr(), bytes.len() as u32),
            OK
        );

        let mc = render_flagship_mesh_count(h) as u32;
        let mut any_lm = false;
        for i in 0..mc {
            let lm_len = render_flagship_mesh_lightmap_uv_len(h, i);
            assert!(lm_len >= 0);
            if lm_len > 0 {
                any_lm = true;
                assert!(!render_flagship_mesh_lightmap_uv_ptr(h, i).is_null());
            }
        }
        assert!(any_lm, "loaded bake must expose packed lightmap UVs");
        assert_eq!(render_flagship_mesh_lightmap_uv_len(h, mc), ERR_INDEX);
        assert!(render_flagship_mesh_lightmap_uv_ptr(h, mc).is_null());

        assert_eq!(
            render_flagship_set_light_scales(h, 0.0, 0.3, 0.0, 0.0, 0.0),
            OK
        );
        assert_eq!(render_flagship_set_carried_box(h, 0.65), OK);
        assert_eq!(render_flagship_set_ev100(h, 2.4), OK);
        assert!(render_flagship_encode(h, 320, 200) > 2);

        // Toggling baked off and back on works cleanly.
        assert_eq!(render_flagship_set_bake_enabled(h, 0), OK);
        assert_eq!(render_flagship_set_bake_enabled(h, 1), OK);
        assert!(render_flagship_encode(h, 320, 200) > 2);

        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_set_bake_enabled(h, 1), ERR_HANDLE);
        assert_eq!(
            render_flagship_set_light_scales(h, 1.0, 1.0, 1.0, 1.0, 1.0),
            ERR_HANDLE
        );
        assert_eq!(render_flagship_set_carried_box(h, 0.5), ERR_HANDLE);
        assert_eq!(render_flagship_set_ev100(h, 3.0), ERR_HANDLE);

        // Direct Rust API coverage for `build_flagship_room_for_bake` and `set_baked_enabled`.
        let mut room = crate::flagship_scene::build_flagship_room_for_bake(
            FlagshipPreset::Lamplight,
            DEFAULT_SEED,
        );
        assert!(room.scene.probes.is_none());
        room.load_baked_light(&bytes)
            .expect("lamplight sbbake must load");
        assert!(room.scene.baked_light.is_some());
        room.set_baked_enabled(false);
        assert!(room.scene.baked_light.is_none());
        room.set_baked_enabled(true);
        assert!(room.scene.baked_light.is_some());
    }

    /// `render_flagship_set_render_scale` clamps manual temporal-upscaler scale
    /// overrides into `[0.5, 1.0]`, reflects the scale in `render_flagship_readouts`,
    /// and rejects invalid handles with `ERR_HANDLE`.
    #[test]
    fn flagship_set_render_scale_clamps_and_updates_readouts() {
        let h = render_flagship_new(0, 0, DEFAULT_SEED as u32);
        assert_ne!(h, 0);
        assert_eq!(render_flagship_set_render_scale(h, 0.67), OK);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        let ptr = render_flagship_readouts_ptr(h);
        assert!(!ptr.is_null());
        // SAFETY: `ptr` points to `FLAGSHIP_READOUT_COUNT` f64s inside the live view.
        let scale67 = unsafe { *ptr.add(6) };
        assert!((scale67 - 0.67).abs() < 1e-9, "scale={scale67}");

        assert_eq!(render_flagship_set_render_scale(h, 0.1), OK);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        let scale_min = unsafe { *ptr.add(6) };
        assert!((scale_min - 0.5).abs() < 1e-9, "scale_min={scale_min}");

        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_set_render_scale(h, 0.67), ERR_HANDLE);
    }

    /// Progressive texture-binding JSON, surface-detail toggle FFI, and off-main-thread
    /// `render_bake_procedural` export return valid packed buffers and reject invalid codes.
    #[test]
    fn flagship_texture_bindings_surface_detail_and_procedural_bake_ffi() {
        let h = render_flagship_new(0, 0, DEFAULT_SEED as u32);
        let len = render_flagship_texture_bindings_len(h);
        assert!(len > 10, "expected non-empty texture bindings JSON");
        let ptr = render_flagship_texture_bindings_ptr(h);
        assert!(!ptr.is_null());
        let json = unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(ptr, len as usize))
                .expect("valid utf8 bindings JSON")
        };
        assert!(json.contains("\"scanned\":\"plaster\""));
        assert!(json.contains("\"scanned\":\"wood-floor\""));
        assert_eq!(render_flagship_set_surface_detail(h, 0), OK);
        assert_eq!(render_flagship_set_surface_detail(h, 1), OK);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_set_surface_detail(h, 0), ERR_HANDLE);

        let baked_len = crate::render_bake_procedural(0, 1, 16, 16);
        assert_eq!(baked_len, 16 * 16 * 4 * 3);
        assert!(!crate::render_bake_procedural_ptr().is_null());
        assert_eq!(crate::render_bake_procedural(999, 1, 16, 16), ERR_INDEX);
    }

    /// `render_flagship_load_model` decodes a `.sbmesh` asset with embedded LODs
    /// and collider, upgrades matching dressed slots in place, and rejects invalid
    /// asset kinds or empty buffers cleanly.
    #[test]
    fn flagship_load_scanned_model_upgrades_dressed_slots() {
        let h = render_flagship_new(0, 0, DEFAULT_SEED as u32);
        assert_ne!(h, 0);
        let mesh = simbiguity_render::Mesh::cuboid(Vec3::new(0.18, 0.18, 0.18));
        let col = mesh.to_trimesh();
        let sbmesh = simbiguity_render::Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: mesh.clone(),
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 42.0,
                error_m: 0.002,
                parts: std::vec![simbiguity_render::Part {
                    mesh,
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: Some(col),
            catalog_materials: std::vec![std::string::String::from("porcelain")],
        }
        .encode();
        let mut total_upgraded = 0i32;
        for kind in 0..4u32 {
            let n = render_flagship_load_model(h, kind, sbmesh.as_ptr(), sbmesh.len() as u32);
            assert!(
                n >= 0,
                "expected non-negative upgrade count for kind {kind}"
            );
            total_upgraded += n;
        }
        assert!(
            total_upgraded > 0,
            "expected >= 1 flagship scanned slot upgraded"
        );
        assert_eq!(
            render_flagship_load_model(h, 99, sbmesh.as_ptr(), sbmesh.len() as u32),
            ERR_INDEX
        );
        assert_eq!(
            render_flagship_load_model(h, 0, core::ptr::null(), 0),
            ERR_INDEX
        );
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(
            render_flagship_load_model(h, 0, sbmesh.as_ptr(), sbmesh.len() as u32),
            ERR_HANDLE
        );
    }

    /// `FlagshipView::load_scanned_model` decodes a `.sbmesh` asset directly,
    /// refreshes texture bindings and readouts, and rejects malformed bytes.
    #[test]
    fn flagship_view_load_scanned_model_direct_api() {
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let mesh = simbiguity_render::Mesh::cuboid(Vec3::new(0.16, 0.22, 0.16));
        let col = mesh.to_trimesh();
        let bytes = simbiguity_render::Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: mesh.clone(),
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 36.0,
                error_m: 0.002,
                parts: std::vec![simbiguity_render::Part {
                    mesh,
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: Some(col),
            catalog_materials: std::vec![std::string::String::from("porcelain")],
        }
        .encode();
        let mut total = 0usize;
        for id in ["ceramic_vase", "brass_vase", "alarm_clock", "brass_lantern"] {
            total += view
                .load_scanned_model(id, &bytes)
                .expect("valid .sbmesh must decode");
        }
        assert!(total > 0, "expected >= 1 flagship scanned slot upgraded");
        assert!(view.load_scanned_model("ceramic_vase", b"bad").is_err());
    }

    /// FlagshipView drives the quality ladder through walking overload into Probe GI,
    /// updates scene shadow resolution and all 18 WASM readout slots, restores Full
    /// quality within 2 s of standing still, and resets cleanly on preset switches.
    #[test]
    fn flagship_view_quality_ladder_updates_readouts_and_recovers_when_still() {
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        assert_eq!(view.quality_state().rung, QualityRung::Full);
        assert_eq!(
            view.room.scene.shadow_cascade_size,
            simbiguity_render::shadow::CASCADE_MAP_SIZE
        );

        // Sustained over-budget walking frames drive the ladder all the way to ProbeGi.
        for _ in 0..20 {
            view.step(1.0, 0.0, 1.0 / 60.0);
            view.report_frame_ms(65.0);
        }
        let overloaded = view.quality_state();
        assert_eq!(overloaded.rung, QualityRung::ProbeGi);
        assert!(overloaded.use_probe_gi);
        assert_eq!(view.room.scene.shadow_cascade_size, 1024);
        assert_eq!(view.readouts[13] as u8, QualityRung::ProbeGi.code());
        assert_eq!(view.readouts[14], 0.5);
        assert_eq!(view.readouts[15], 0.5);
        assert_eq!(view.readouts[16] as u32, 1024);
        assert_eq!(view.readouts[17], 1.0);

        // Standing still for < 2 s (30 frames at 60 Hz = 0.5 s) climbs back to Full.
        for _ in 0..30 {
            view.step(0.0, 0.0, 1.0 / 60.0);
            view.report_frame_ms(30.0);
        }
        let recovered = view.quality_state();
        assert_eq!(recovered.rung, QualityRung::Full);
        assert!(!recovered.use_probe_gi);
        assert_eq!(
            view.room.scene.shadow_cascade_size,
            simbiguity_render::shadow::CASCADE_MAP_SIZE
        );
        assert_eq!(view.readouts[13] as u8, QualityRung::Full.code());
        assert_eq!(view.readouts[17], 0.0);

        // Explicit motion API and preset switch reset also work cleanly.
        let s = view.report_frame_with_motion(35.0, true);
        assert_eq!(s.rung, QualityRung::RenderScale);
        view.set_preset(FlagshipPreset::GoldenHour);
        assert_eq!(view.quality_state().rung, QualityRung::Full);
        assert_eq!(
            view.room.scene.shadow_cascade_size,
            simbiguity_render::shadow::CASCADE_MAP_SIZE
        );
    }
}
