//! The flagship period room's browser bridge (`render_flagship_*`):
//! walkable furnished period room with `Look::realistic()`, four lighting
//! presets (Noon, Golden Hour, Evening Lamplight, Moonlight), animated cloth
//! curtain, dynamic resolution governor, and 3-seed chair comparison mode.

mod bake;
mod dispatch;
mod governor;
mod photo;
mod quality_rung;
pub use crate::flagship_assets::{
    render_flagship_commands_ptr, render_flagship_encode, render_flagship_load_model,
    render_flagship_mesh_count, render_flagship_mesh_indices_len, render_flagship_mesh_indices_ptr,
    render_flagship_mesh_surface_len, render_flagship_mesh_surface_ptr,
    render_flagship_mesh_vertices_len, render_flagship_mesh_vertices_ptr, render_flagship_readouts,
    render_flagship_readouts_ptr, render_flagship_set_surface_detail,
    render_flagship_set_texture_budget, render_flagship_texture_bindings_len,
    render_flagship_texture_bindings_ptr, render_flagship_texture_count,
    render_flagship_texture_height, render_flagship_texture_needs_len,
    render_flagship_texture_needs_ptr, render_flagship_texture_pixels_len,
    render_flagship_texture_pixels_ptr, render_flagship_texture_srgb,
    render_flagship_texture_width,
};
pub use crate::flagship_controls::{
    render_flagship_bake_probes, render_flagship_invalidate_segments, render_flagship_look,
    render_flagship_report_frame_ms, render_flagship_reset, render_flagship_set_air,
    render_flagship_set_gpu_driven, render_flagship_set_mode, render_flagship_set_preset,
    render_flagship_set_render_scale, render_flagship_set_seed, render_flagship_set_tier,
    render_flagship_step, render_flagship_step_exposure, render_tier_classify,
};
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
    render_flagship_photo_still, render_flagship_trace_camera, render_flagship_trace_camera_ptr,
    render_flagship_trace_scene_pack, render_flagship_trace_scene_pack_len,
    render_flagship_trace_scene_pack_ptr, render_flagship_trace_scene_refit,
};

use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_physics::{CharacterController, CharacterInput, CharacterSettings};
use simbiguity_render::{
    device_tier::settings as tier_settings, encode_frame, AutoExposure, Camera, CommandBuffer,
    DeviceTier, FirstPersonCamera, FrameBuf, Look, ResidencyBudget, TextureResidency,
};

use crate::flagship_scene::{
    build_flagship_reflections, build_flagship_room, build_flagship_room_for_bake, build_showcase,
    FlagshipPreset, FlagshipRoom, FlagshipViewMode, DEFAULT_SEED,
};
use crate::status::ERR_HANDLE;
#[cfg(test)]
use crate::status::OK;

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
    /// Active device quality tier (default [`DeviceTier::Desktop`]).
    pub tier: DeviceTier,
    still_mode: bool,
    buf: FrameBuf,
    pub(crate) cmds: CommandBuffer,
    pub(crate) readouts: [f64; FLAGSHIP_READOUT_COUNT],
    pub(crate) bindings_json: Vec<u8>,
    pub(crate) saved_surface_detail: Vec<(f32, f32, u8)>,
    pub(crate) texture_residency: TextureResidency,
    pub(crate) texture_budget: ResidencyBudget,
    live_gpu: Option<simbiguity_render::LiveGpuScene>,
    trace_pack: Vec<u8>,
    trace_camera: [f32; simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS],
    photo: Option<simbiguity_render::PhotoRenderer>,
    pub(crate) photo_gate: simbiguity_render::trace::PhotoStillGate,
    pub(crate) scene_revision: u64,
    pub(crate) last_encode_size: (u32, u32),
    pub(crate) prebake_probes: bool,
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

    pub(crate) fn new_inner(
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
        let mut buf = FrameBuf::with_shadow_cache();
        buf.ltc_tables = Some(simbiguity_render::LtcTables::default_tables());
        let mut view = FlagshipView {
            room,
            player,
            camera,
            look,
            quality: QualityLadder::new(),
            tier: DeviceTier::Desktop,
            still_mode: false,
            buf,
            cmds: CommandBuffer::new(),
            readouts: [0.0; FLAGSHIP_READOUT_COUNT],
            bindings_json: Vec::new(),
            saved_surface_detail: Vec::new(),
            texture_residency: TextureResidency::new(),
            texture_budget: ResidencyBudget::desktop(),
            live_gpu: None,
            trace_pack: Vec::new(),
            trace_camera: [0.0; simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS],
            photo: None,
            photo_gate: simbiguity_render::trace::PhotoStillGate::new(),
            scene_revision: 0,
            last_encode_size: (16, 10),
            prebake_probes,
        };
        view.refresh_bindings_json();
        view.refresh_readouts();
        view
    }

    #[inline(never)]
    fn refresh_bindings_json(&mut self) {
        self.bindings_json =
            simbiguity_render::format_texture_bindings_json(&self.room.scene.texture_bindings)
                .into_bytes();
    }

    #[inline(never)]
    fn apply_tier_governor(
        &mut self,
        tier: DeviceTier,
        render_scale: Option<f64>,
        auto_exposure: AutoExposure,
    ) {
        let air_enabled = self.look.flags.air;
        let mut look = Look::realistic();
        if let Some(rs) = render_scale {
            look = look.with_render_scale(rs);
        }
        self.look = look.with_auto_exposure(auto_exposure).for_tier(tier);
        self.set_air_enabled(air_enabled);
        let s = tier_settings(tier);
        self.quality = QualityLadder::with_ceiling(QualityRung::from_code(s.ladder_ceiling_code));
        self.room.scene.render_scale = self.look.governor.scale();
        self.room.scene.shadow_cascade_size = s
            .shadow_cascade_size
            .min(self.quality.rung().shadow_resolution());
    }

    #[inline(never)]
    fn rebuild_view(&mut self, mode: FlagshipViewMode, seed: u64) {
        let gpu_driven = self.buf.is_gpu_driven();
        let air_enabled = self.look.flags.air;
        let tier = self.tier;
        *self = FlagshipView::new_inner(self.room.preset, mode, seed, self.prebake_probes);
        self.buf.set_gpu_driven(gpu_driven);
        self.set_air_enabled(air_enabled);
        if tier != DeviceTier::Desktop {
            self.set_tier(tier);
        }
    }

    /// Lazily bakes live irradiance and reflection probes for this flagship
    /// room if they were deferred at construction; no-op when probes already
    /// exist. Returns `true` if probes were newly baked.
    pub fn bake_probes(&mut self) -> bool {
        self.prebake_probes = true;
        let baked = self.room.bake_probes();
        if baked {
            self.buf.probes_sent = None;
            self.buf.refl_probes_sent = None;
        }
        baked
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
            self.buf.invalidate_shadows();
        } else {
            let seed = self.room.seed;
            self.room = if self.prebake_probes {
                build_flagship_room(preset, seed)
            } else {
                build_flagship_room_for_bake(preset, seed)
            };
            self.refresh_bindings_json();
            self.saved_surface_detail.clear();
            self.texture_residency = TextureResidency::new();
            let ltc_tables = self.buf.ltc_tables.take();
            let gpu_driven = self.buf.is_gpu_driven();
            self.buf = FrameBuf::with_shadow_cache();
            self.buf.ltc_tables = ltc_tables;
            self.buf.set_gpu_driven(gpu_driven);
        }
        let rs = self.room.scene.render_scale;
        self.apply_tier_governor(self.tier, Some(rs), prev_auto_exposure);
        self.still_mode = false;
        self.room.scene.ev100 = self.look.ev100();
        self.bump_scene_revision();
        self.refresh_readouts();
    }

    /// Switches between the walkable furnished room and the 3-seed chair showcase.
    pub fn set_mode(&mut self, mode: FlagshipViewMode) {
        if self.room.mode != mode {
            self.rebuild_view(mode, self.room.seed);
        }
    }

    /// Applies a [`DeviceTier`] quality preset to this view's [`Look`] governor
    /// and [`QualityLadder`] ceiling, updating scene render scale, shadow
    /// cascade size, and readouts. [`DeviceTier::Desktop`] on an already-Desktop
    /// view is a no-op that preserves today's defaults bit-for-bit.
    pub fn set_tier(&mut self, tier: DeviceTier) {
        if tier == DeviceTier::Desktop
            && self.tier == DeviceTier::Desktop
            && self.quality.ceiling() == QualityRung::Full
        {
            return;
        }
        self.tier = tier;
        let auto_exp = self.look.auto_exposure;
        self.apply_tier_governor(tier, None, auto_exp);
        self.buf.invalidate_shadows();
        self.refresh_readouts();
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
        self.refresh_bindings_json();
        self.saved_surface_detail.clear();
        self.bump_scene_revision();
        self.refresh_readouts();
        Ok(upgraded)
    }

    /// Rebuilds the active view with a new base `seed`.
    pub fn set_seed(&mut self, seed: u64) {
        self.rebuild_view(self.room.mode, seed.max(1));
    }

    /// Enables or disables volumetric light in the air (froxel shafts) on this view.
    #[inline(never)]
    pub fn set_air_enabled(&mut self, enabled: bool) {
        self.look.flags.air = enabled;
        self.look.post.air = enabled;
        self.room.scene.post.air = enabled;
        self.buf.froxel_history.reset();
    }

    /// Returns `true` when volumetric light in the air is enabled on this view.
    pub fn is_air_enabled(&self) -> bool {
        self.look.flags.air
    }

    /// Enables or disables GPU-driven static segments and frustum culling.
    pub fn set_gpu_driven(&mut self, enabled: bool) {
        self.buf.set_gpu_driven(enabled);
    }

    /// Returns `true` when GPU-driven static segments are enabled on this view.
    pub fn is_gpu_driven(&self) -> bool {
        self.buf.is_gpu_driven()
    }

    /// Invalidates all cached static segments so the next frame re-records them.
    pub fn invalidate_segments(&mut self) {
        self.buf.invalidate_segments();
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
            if self.room.cloth.is_some() {
                self.bump_scene_revision();
            }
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

    /// Bumps the monotonic scene revision so automatic Photo Mode restarts.
    pub(crate) fn bump_scene_revision(&mut self) {
        self.scene_revision = self.scene_revision.wrapping_add(1);
    }

    /// Evaluates one frame of the deterministic [`simbiguity_render::trace::PhotoStillGate`]
    /// against the current 28-float GPU trace camera and `scene_revision`.
    pub fn observe_photo_still(&mut self) -> simbiguity_render::trace::PhotoPhase {
        let (w, h) = self.last_encode_size;
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        self.photo_gate.observe_scene(
            &self.room.scene,
            self.camera.eye(),
            self.camera.view_projection(aspect),
            self.scene_revision,
        )
    }

    /// Configures the GPU memory budget and format byte-density multiplier
    /// used by the per-frame texture residency planner.
    pub fn set_texture_budget(&mut self, bytes: u64, bytes_per_texel_x4: u32) {
        self.texture_budget = ResidencyBudget::new(bytes, bytes_per_texel_x4);
    }

    /// Per-binding requested texture tiers from the most recent [`Self::encode`].
    pub fn texture_needs(&self) -> &[u32] {
        self.texture_residency.requested_tiers()
    }

    /// Encodes one frame into draw commands.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        let (w, h) = (width.max(1), height.max(1));
        self.last_encode_size = (w, h);
        encode_frame(
            &self.room.scene,
            &self.camera,
            w,
            h,
            &mut self.buf,
            &mut self.cmds,
        );
        self.texture_residency.step(
            &self.room.scene,
            self.camera.eye(),
            self.camera.fov_y(),
            h,
            &self.room.scene.texture_bindings,
            &self.texture_budget,
        );
        self.cmds.words()
    }

    pub(crate) fn refresh_readouts(&mut self) {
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

impl crate::status::BridgeSlot for FlagshipView {
    fn scene(&self) -> &simbiguity_render::Scene {
        &self.room.scene
    }
    fn encode_len(&mut self, width: u32, height: u32) -> i32 {
        self.encode(width, height).len() as i32
    }
    fn commands_ptr(&self) -> *const u32 {
        self.cmds.words().as_ptr()
    }
    fn fill_readouts(&mut self) -> i32 {
        self.refresh_readouts();
        FLAGSHIP_READOUT_COUNT as i32
    }
    fn readouts_ptr(&self) -> *const f64 {
        self.readouts.as_ptr()
    }
    fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
        self
    }
}

thread_local! {
    pub(crate) static VIEWS: crate::status::ViewTable = const { crate::status::ViewTable::new("flagship") };
}

#[inline(never)]
pub(crate) fn with_view_i32_dyn(handle: u32, f: &mut dyn FnMut(&mut FlagshipView) -> i32) -> i32 {
    VIEWS.with(|t| match t.borrow_slot(handle) {
        Some(mut slot) => match slot.as_any_mut().downcast_mut::<FlagshipView>() {
            Some(v) => f(v),
            None => ERR_HANDLE,
        },
        None => ERR_HANDLE,
    })
}

/// Allocates a new flagship period room view and returns its handle (never 0).
#[no_mangle]
pub extern "C" fn render_flagship_new(preset: u32, mode: u32, seed: u32) -> u32 {
    alloc_flagship_view(preset, mode, seed, true)
}

/// Allocates a new flagship period room view without eager live probe baking
/// for fast startup when a `.sbbake` asset will be loaded immediately or when
/// WebGPU ray-traced GI replaces CPU probes.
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
    VIEWS.with(|t| t.push(std::boxed::Box::new(view)) as u32)
}

/// Frees a flagship view handle.
#[no_mangle]
pub extern "C" fn render_flagship_free(handle: u32) -> i32 {
    VIEWS.with(|t| t.free(handle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ERR_INDEX;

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
        assert!(json.contains("\"maxTier\":2048"));
        assert!(render_flagship_encode(h, 1280, 900) > 2);
        let nlen = render_flagship_texture_needs_len(h);
        assert!(nlen > 0, "expected non-empty texture needs array");
        let nptr = render_flagship_texture_needs_ptr(h);
        assert!(!nptr.is_null());
        let needs = unsafe { core::slice::from_raw_parts(nptr, nlen as usize) };
        assert!(needs.iter().any(|&t| t >= 64));
        assert_eq!(
            render_flagship_set_texture_budget(h, 16 * 1024 * 1024, 0, 4),
            OK
        );
        assert!(render_flagship_encode(h, 1280, 900) > 2);
        assert_eq!(render_flagship_set_surface_detail(h, 0), OK);
        assert_eq!(render_flagship_set_surface_detail(h, 1), OK);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_set_surface_detail(h, 0), ERR_HANDLE);
        assert_eq!(render_flagship_texture_needs_len(h), ERR_HANDLE);
        assert!(render_flagship_texture_needs_ptr(h).is_null());
        assert_eq!(
            render_flagship_set_texture_budget(h, 16 * 1024 * 1024, 0, 4),
            ERR_HANDLE
        );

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
        assert!(overloaded.render_scale >= 0.75 - 1e-6);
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

        // Explicit motion API respects still->moving grace on frame 1, then demotes to GiScale,
        // and preset switch resets cleanly back to Full.
        let s0 = view.report_frame_with_motion(165.0, true);
        assert_eq!(s0.rung, QualityRung::Full);
        let mut s = s0;
        for _ in 0..3 {
            s = view.report_frame_with_motion(35.0, true);
        }
        assert_eq!(s.rung, QualityRung::GiScale);
        view.set_preset(FlagshipPreset::GoldenHour);
        assert_eq!(view.quality_state().rung, QualityRung::Full);
        assert_eq!(
            view.room.scene.shadow_cascade_size,
            simbiguity_render::shadow::CASCADE_MAP_SIZE
        );
    }

    /// Required acceptance test (`lazy_probe_bake_matches_eager`, tolerance 0):
    /// lazily baking irradiance and reflection probes via `FlagshipView::bake_probes`
    /// and `render_flagship_bake_probes` yields bit-identical probe and reflection
    /// probe texels to eager construction across all four lighting presets, stays
    /// lazy across preset/mode/seed/reset transitions before baking, and is a no-op
    /// on repeated calls.
    #[test]
    fn lazy_probe_bake_matches_eager() {
        let mut eager =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let mut lazy =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        assert!(lazy.room.scene.probes.is_none());
        assert!(lazy.room.scene.reflection_probes.is_none());

        // Switching presets and disabling non-active baked lighting keep probes lazy.
        lazy.set_preset(FlagshipPreset::Lamplight);
        assert!(lazy.room.scene.probes.is_none());
        lazy.room.set_baked_enabled(false);
        assert!(lazy.room.scene.probes.is_none());
        lazy.set_preset(FlagshipPreset::Noon);
        assert!(lazy.room.scene.probes.is_none());

        // Lazy bake populates probes once; a repeat call is a no-op.
        assert!(lazy.bake_probes());
        assert!(!lazy.bake_probes());

        for preset in [
            FlagshipPreset::Noon,
            FlagshipPreset::GoldenHour,
            FlagshipPreset::Lamplight,
            FlagshipPreset::Moonlight,
        ] {
            eager.set_preset(preset);
            lazy.set_preset(preset);
            let ep = eager
                .room
                .scene
                .probes
                .as_ref()
                .expect("eager probes must exist");
            let lp = lazy
                .room
                .scene
                .probes
                .as_ref()
                .expect("lazy probes must exist after bake_probes");
            assert_eq!(lp.grid, ep.grid, "probe grid mismatch for {preset:?}");
            assert_eq!(
                lp.texels().len(),
                ep.texels().len(),
                "probe texel length mismatch for {preset:?}"
            );
            for (idx, (&a, &b)) in lp.texels().iter().zip(ep.texels().iter()).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    b.to_bits(),
                    "probe texel bit mismatch at {idx} for {preset:?}: lazy={a} eager={b}"
                );
            }

            let er = eager
                .room
                .scene
                .reflection_probes
                .as_ref()
                .expect("eager reflection probes must exist");
            let lr = lazy
                .room
                .scene
                .reflection_probes
                .as_ref()
                .expect("lazy reflection probes must exist after bake_probes");
            assert_eq!(
                lr.texels().len(),
                er.texels().len(),
                "reflection probe texel length mismatch for {preset:?}"
            );
            for (idx, (&a, &b)) in lr.texels().iter().zip(er.texels().iter()).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    b.to_bits(),
                    "reflection probe texel bit mismatch at {idx} for {preset:?}: lazy={a} eager={b}"
                );
            }
        }

        // C ABI lifecycle: new_baked -> bake_probes (twice) -> encode -> free -> invalid handle.
        let h = render_flagship_new_baked(0, 0, DEFAULT_SEED as u32);
        assert!(h > 0);
        assert_eq!(render_flagship_bake_probes(h), OK);
        assert_eq!(render_flagship_bake_probes(h), OK);
        assert!(render_flagship_encode(h, 320, 200) > 2);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_bake_probes(h), ERR_HANDLE);
    }

    /// Target acceptance test (`flagship_new_lazy_probes_ms_ratio <= 0.3`):
    /// constructing the flagship period room without eager CPU probe baking
    /// (`FlagshipView::new_for_bake`) takes at most 30% of eager construction
    /// (`FlagshipView::new`), measured via same-run interleaved ratios.
    #[test]
    fn flagship_new_lazy_probes_ms_ratio() {
        const MAX_RATIO: f64 = 0.3;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            5,
            || {
                let v = FlagshipView::new_for_bake(
                    FlagshipPreset::Noon,
                    FlagshipViewMode::Room,
                    DEFAULT_SEED,
                );
                assert!(v.room.scene.probes.is_none());
                let _ = core::hint::black_box(v.room.triangle_count);
            },
            || {
                let v =
                    FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
                assert!(v.room.scene.probes.is_some());
                let _ = core::hint::black_box(v.room.triangle_count);
            },
        );
        std::println!(
            "flagship_new_lazy_probes_ms_ratio: median={:.3}x (lazy {:.1} ms vs eager {:.1} ms, range {:.3}x..{:.3}x)",
            measurement.median_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
            measurement.min_ratio,
            measurement.max_ratio,
        );
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "flagship_new_lazy_probes_ms_ratio",
        ) {
            panic!("{msg}");
        }
    }

    /// Required acceptance test (`gpu_driven_off_stream_is_bit_identical`,
    /// tolerance 0): with `gpu_driven` disabled on `FlagshipView`, the encoded
    /// frame command stream matches a fresh baseline view word-for-word (0 diff)
    /// and toggling `render_flagship_set_gpu_driven` / `render_flagship_invalidate_segments`
    /// over the C FFI works and rejects stale handles.
    #[test]
    fn gpu_driven_off_stream_is_bit_identical() {
        let mut baseline =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let mut toggled =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        toggled.set_gpu_driven(true);
        toggled.set_gpu_driven(false);
        assert!(!baseline.is_gpu_driven());
        assert!(!toggled.is_gpu_driven());

        let w_base = baseline.encode(640, 400).to_vec();
        let w_off = toggled.encode(640, 400).to_vec();
        let diff_words = w_base
            .iter()
            .zip(w_off.iter())
            .filter(|(a, b)| a != b)
            .count()
            + w_base.len().abs_diff(w_off.len());
        assert_eq!(diff_words, 0, "gpu_driven=false must be bit-identical");

        // FFI exports: set_gpu_driven and invalidate_segments.
        let h = render_flagship_new_baked(0, 0, DEFAULT_SEED as u32);
        assert!(h > 0);
        assert_eq!(render_flagship_set_gpu_driven(h, 1), OK);
        let cold_len = render_flagship_encode(h, 640, 400);
        assert!(cold_len > 2);
        let warm_len = render_flagship_encode(h, 640, 400);
        assert!(
            warm_len < cold_len,
            "warm replay frame must be smaller than cold record frame"
        );
        assert_eq!(render_flagship_invalidate_segments(h), OK);
        let rerecord_len = render_flagship_encode(h, 640, 400);
        assert!(
            rerecord_len > warm_len,
            "invalidate_segments must force re-record"
        );
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_set_gpu_driven(h, 1), ERR_HANDLE);
        assert_eq!(render_flagship_invalidate_segments(h), ERR_HANDLE);
    }

    /// Target acceptance test (`flagship_steady_frame_command_words_ratio <= 0.15`):
    /// on a steady walking frame of the flagship room with `gpu_driven` enabled,
    /// the emitted command word count drops to at most 15% of the legacy
    /// (`gpu_driven=false`) frame.
    #[test]
    fn flagship_steady_frame_command_words_ratio() {
        let mut legacy =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let mut gpu =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        gpu.set_gpu_driven(true);

        // Warm up frame 1 so segments and shadow maps are recorded.
        let _ = legacy.encode(1280, 720);
        let _ = gpu.encode(1280, 720);

        // Step the camera slightly (walking + yaw) so cascades/view_proj update while static geometry replays.
        legacy.camera.walk(0.05, 0.0);
        legacy.camera.look(0.02, 0.0);
        gpu.camera.walk(0.05, 0.0);
        gpu.camera.look(0.02, 0.0);

        let before_words = legacy.encode(1280, 720).len();
        let after_buf = gpu.encode(1280, 720);
        let after_words = after_buf.len();
        let decoded = simbiguity_render::commands::CommandBuffer::decode(after_buf)
            .expect("steady walking frame command stream must decode");
        assert!(
            decoded.iter().any(|c| matches!(
                c,
                simbiguity_render::commands::Command::ReplaySegment { .. }
            )),
            "steady walking frame must emit Command::ReplaySegment"
        );
        let ratio = after_words as f64 / before_words as f64;
        std::println!(
            "flagship_steady_frame_command_words_ratio: {:.4} ({after_words} / {before_words} words)",
            ratio
        );
        assert!(
            ratio <= 0.15,
            "expected steady walking frame word ratio <= 0.15, got {ratio:.4} ({after_words} vs {before_words})"
        );
    }

    /// Calling `FlagshipView::set_tier(DeviceTier::Desktop)` on a fresh Desktop
    /// view is a bit-identical no-op, while Laptop and Phone tiers set render
    /// scale, shadow cascades, and ladder ceiling and survive preset/mode/seed/reset.
    #[test]
    fn set_tier_desktop_is_noop() {
        let mut view =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let before_readouts = view.readouts;
        let before_look = view.look;
        let before_quality = view.quality;
        let before_cascades = view.room.scene.shadow_cascade_size;

        view.set_tier(DeviceTier::Desktop);
        assert_eq!(view.readouts, before_readouts);
        assert_eq!(view.look, before_look);
        assert_eq!(view.quality, before_quality);
        assert_eq!(view.room.scene.shadow_cascade_size, before_cascades);

        // Laptop tier caps scale at 0.85 and ladder ceiling at GiScale (code 1).
        view.set_tier(DeviceTier::Laptop);
        assert_eq!(view.tier, DeviceTier::Laptop);
        assert!((view.room.scene.render_scale - 0.85).abs() < 1e-12);
        assert_eq!(view.quality.ceiling(), QualityRung::GiScale);
        assert_eq!(view.quality.rung(), QualityRung::GiScale);
        assert_eq!(view.room.scene.shadow_cascade_size, 2048);

        // Tier survives preset switch, mode switch, and seed change.
        view.set_preset(FlagshipPreset::Lamplight);
        assert_eq!(view.tier, DeviceTier::Laptop);
        assert_eq!(view.quality.ceiling(), QualityRung::GiScale);
        assert!((view.room.scene.render_scale - 0.85).abs() < 1e-12);

        // Phone tier caps scale at 0.75, cascades at 1024, and ceiling at ProbeGi (code 5).
        view.set_tier(DeviceTier::Phone);
        assert_eq!(view.tier, DeviceTier::Phone);
        assert!((view.room.scene.render_scale - 0.75).abs() < 1e-12);
        assert_eq!(view.room.scene.shadow_cascade_size, 1024);
        assert_eq!(view.quality.ceiling(), QualityRung::ProbeGi);
        assert!(view.quality_state().use_probe_gi);

        // C ABI `render_flagship_set_tier` and `render_flagship_reset` preserve tier.
        let h = render_flagship_new_baked(0, 0, DEFAULT_SEED as u32);
        assert_eq!(render_flagship_set_tier(h, DeviceTier::Phone.code()), OK);
        assert_eq!(render_flagship_reset(h), OK);
        assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
        // SAFETY: `h` is live and `readouts` holds `FLAGSHIP_READOUT_COUNT` entries.
        let r = unsafe {
            core::slice::from_raw_parts(render_flagship_readouts_ptr(h), FLAGSHIP_READOUT_COUNT)
        };
        assert!((r[6] - 0.75).abs() < 1e-12);
        assert_eq!(r[13], 5.0);
        assert_eq!(r[16], 1024.0);
        assert_eq!(r[17], 1.0);
        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_set_tier(h, 1), ERR_HANDLE);
    }

    /// The `render_tier_classify` C ABI export matches `simbiguity_render::device_tier::classify`
    /// across software, small-texture, coarse-small-screen, bad-probe, and all three tier bands.
    #[test]
    fn tier_classify_bridge_matches_rust() {
        let cases = [
            (1.5, false, 16384, false, 2560 * 1440),
            (9.0, false, 16384, false, 2560 * 1440),
            (22.0, false, 16384, false, 2560 * 1440),
            (1.0, true, 16384, false, 2560 * 1440),
            (1.0, false, 4096, false, 2560 * 1440),
            (1.0, false, 8192, true, 390 * 2 * 844 * 2),
            (f64::NAN, false, 16384, false, 2560 * 1440),
        ];
        for (probe_ms, software, max_texture_dim, coarse_pointer, physical_pixels) in cases {
            let expected =
                simbiguity_render::device_tier::classify(&simbiguity_render::TierProbe {
                    probe_ms,
                    software,
                    max_texture_dim,
                    coarse_pointer,
                    physical_pixels,
                })
                .code();
            let got = render_tier_classify(
                probe_ms,
                u32::from(software),
                max_texture_dim,
                u32::from(coarse_pointer),
                physical_pixels,
            );
            assert_eq!(got, expected);
        }
    }
}
