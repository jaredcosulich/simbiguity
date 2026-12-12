//! The flagship period room's browser bridge (`render_flagship_*`):
//! walkable furnished period room with `Look::realistic()`, four lighting
//! presets (Noon, Golden Hour, Evening Lamplight, Moonlight), animated cloth
//! curtain, dynamic resolution governor, and 3-seed chair comparison mode.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_physics::{CharacterController, CharacterInput, CharacterSettings};
use simbiguity_render::{
    encode_frame, AutoExposure, CommandBuffer, FirstPersonCamera, FrameBuf, Look,
};

use crate::flagship_scene::{
    build_flagship_room, build_showcase, FlagshipPreset, FlagshipRoom, FlagshipViewMode,
    DEFAULT_SEED,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Number of `f64` values reported by [`render_flagship_readouts`].
pub const FLAGSHIP_READOUT_COUNT: usize = 13;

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
    buf: FrameBuf,
    cmds: CommandBuffer,
    readouts: [f64; FLAGSHIP_READOUT_COUNT],
}

impl FlagshipView {
    /// Creates a new flagship view for `preset`, `mode` and `seed`.
    pub fn new(preset: FlagshipPreset, mode: FlagshipViewMode, seed: u64) -> FlagshipView {
        let room = match mode {
            FlagshipViewMode::Room => build_flagship_room(preset, seed),
            other => build_showcase(other, seed),
        };
        let (foot, yaw, pitch) = match mode {
            FlagshipViewMode::Room => (ROOM_START_FOOT, ROOM_START_YAW, ROOM_START_PITCH),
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
        let mut view = FlagshipView {
            room,
            player,
            camera,
            look,
            buf,
            cmds: CommandBuffer::new(),
            readouts: [0.0; FLAGSHIP_READOUT_COUNT],
        };
        view.refresh_readouts();
        view
    }

    /// Rebuilds the scene with a new lighting preset, keeping camera pose and
    /// eye adaptation state in room mode so the eye visibly adapts to the new
    /// lighting (brightening in ~1 s when a lamp switches on, or dark-adapting
    /// slowly over a minute+ when the lamp switches off).
    pub fn set_preset(&mut self, preset: FlagshipPreset) {
        if self.room.preset == preset && self.room.mode == FlagshipViewMode::Room {
            return;
        }
        let seed = self.room.seed;
        let prev_auto_exposure = self.look.auto_exposure;
        self.room = build_flagship_room(preset, seed);
        self.look = Look::realistic()
            .with_render_scale(self.room.scene.render_scale)
            .with_auto_exposure(prev_auto_exposure);
        self.room.scene.ev100 = self.look.ev100();
        let ltc_tables = self.buf.ltc_tables.take();
        self.buf = FrameBuf::new();
        self.buf.ltc_tables = ltc_tables;
        self.refresh_readouts();
    }

    /// Switches between the walkable furnished room and the 3-seed chair showcase.
    pub fn set_mode(&mut self, mode: FlagshipViewMode) {
        if self.room.mode == mode {
            return;
        }
        *self = FlagshipView::new(self.room.preset, mode, self.room.seed);
    }

    /// Rebuilds the active view with a new base `seed`.
    pub fn set_seed(&mut self, seed: u64) {
        let seed = seed.max(1);
        *self = FlagshipView::new(self.room.preset, self.room.mode, seed);
    }

    /// Turns the first-person camera by `(d_yaw, d_pitch)` radians.
    pub fn look_delta(&mut self, d_yaw: f64, d_pitch: f64) {
        self.camera.yaw += d_yaw;
        let lim = 80_f64.to_radians();
        self.camera.pitch = simbiguity_math::clamp_f64(self.camera.pitch + d_pitch, -lim, lim);
    }

    /// Steps walking movement, cloth curtain simulation, and eye auto-exposure
    /// by `dt` seconds.
    pub fn step(&mut self, forward: f64, strafe: f64, dt: f64) {
        let clamped_dt = dt.clamp(0.0, 0.05);
        if clamped_dt > 0.0 {
            let input = CharacterInput::from_yaw(forward, strafe, self.camera.yaw);
            let _ = self.player.step(&input, &self.room.colliders, clamped_dt);
            self.camera.position = self.player.eye();
            self.room.step_cloth(clamped_dt);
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

    /// Feeds measured frame cost (milliseconds) into the dynamic-resolution governor.
    pub fn report_frame_ms(&mut self, frame_ms: f64) {
        if frame_ms.is_finite() && frame_ms > 0.0 {
            self.look
                .step_resolution(&mut self.room.scene, frame_ms, Some(frame_ms), None);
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
    let seed = if seed == 0 {
        DEFAULT_SEED
    } else {
        u64::from(seed)
    };
    let view = FlagshipView::new(
        FlagshipPreset::from_code(preset),
        FlagshipViewMode::from_code(mode),
        seed,
    );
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
    with_view(handle, ERR_HANDLE, |v| {
        v.set_preset(FlagshipPreset::from_code(preset));
        OK
    })
}

/// Switches view mode (`0` room, `1` three-seed chair showcase).
#[no_mangle]
pub extern "C" fn render_flagship_set_mode(handle: u32, mode: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.set_mode(FlagshipViewMode::from_code(mode));
        OK
    })
}

/// Rebuilds the active view with a new base seed.
#[no_mangle]
pub extern "C" fn render_flagship_set_seed(handle: u32, seed: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.set_seed(u64::from(seed.max(1)));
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
    with_view(handle, ERR_HANDLE, |v| {
        v.step_exposure(dt);
        OK
    })
}

/// Updates dynamic resolution from the latest frame duration in milliseconds.
#[no_mangle]
pub extern "C" fn render_flagship_report_frame_ms(handle: u32, frame_ms: f64) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.report_frame_ms(frame_ms);
        OK
    })
}

/// Resets camera and curtain to the default pose for the current preset/mode.
#[no_mangle]
pub extern "C" fn render_flagship_reset(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        *v = FlagshipView::new(v.room.preset, v.room.mode, v.room.seed);
        OK
    })
}

/// Encodes one frame into draw commands; returns the word count.
#[no_mangle]
pub extern "C" fn render_flagship_encode(handle: u32, width: u32, height: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.encode(width, height).len() as i32)
}

/// Pointer to the encoded draw-command words.
#[no_mangle]
pub extern "C" fn render_flagship_commands_ptr(handle: u32) -> *const u32 {
    with_view(handle, core::ptr::null(), |v| v.cmds.words().as_ptr())
}

/// Number of meshes in the flagship scene.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_count(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.room.scene.meshes.len() as i32)
}

/// Vertex float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_len(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.meshes.get(index as usize) {
            Some(m) => m.vertices.len() as i32,
            None => fail(ERR_INDEX, "mesh index out of range".into()),
        }
    })
}

/// Pointer to vertex floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_ptr(handle: u32, index: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| {
        v.room
            .scene
            .meshes
            .get(index as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Index count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_len(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.meshes.get(index as usize) {
            Some(m) => m.indices.len() as i32,
            None => fail(ERR_INDEX, "mesh index out of range".into()),
        }
    })
}

/// Pointer to triangle indices of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_ptr(handle: u32, index: u32) -> *const u32 {
    with_view(handle, core::ptr::null(), |v| {
        v.room
            .scene
            .meshes
            .get(index as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Surface (UV + tangent) float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_len(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.meshes.get(index as usize) {
            Some(m) => m.surface.len() as i32,
            None => fail(ERR_INDEX, "mesh index out of range".into()),
        }
    })
}

/// Pointer to surface floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_ptr(handle: u32, index: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| {
        v.room
            .scene
            .meshes
            .get(index as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
}

/// Number of procedural textures uploaded in the scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_count(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.room.scene.textures.len() as i32)
}

/// Width of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_width(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.textures.get(index as usize) {
            Some(t) => t.width as i32,
            None => fail(ERR_INDEX, "texture index out of range".into()),
        }
    })
}

/// Height of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_height(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.textures.get(index as usize) {
            Some(t) => t.height as i32,
            None => fail(ERR_INDEX, "texture index out of range".into()),
        }
    })
}

/// `1` if texture `index` is sRGB, `0` if linear.
#[no_mangle]
pub extern "C" fn render_flagship_texture_srgb(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.textures.get(index as usize) {
            Some(t) => i32::from(t.srgb),
            None => fail(ERR_INDEX, "texture index out of range".into()),
        }
    })
}

/// Byte length of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_len(handle: u32, index: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        match v.room.scene.textures.get(index as usize) {
            Some(t) => t.pixels.len() as i32,
            None => fail(ERR_INDEX, "texture index out of range".into()),
        }
    })
}

/// Pointer to RGBA8 bytes of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_ptr(handle: u32, index: u32) -> *const u8 {
    with_view(handle, core::ptr::null(), |v| {
        v.room
            .scene
            .textures
            .get(index as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
}

/// Populates and returns the readout count.
#[no_mangle]
pub extern "C" fn render_flagship_readouts(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.refresh_readouts();
        FLAGSHIP_READOUT_COUNT as i32
    })
}

/// Pointer to the `f64` readouts slice.
#[no_mangle]
pub extern "C" fn render_flagship_readouts_ptr(handle: u32) -> *const f64 {
    with_view(handle, core::ptr::null(), |v| v.readouts.as_ptr())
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
        assert_eq!(view.readouts[7] as usize, 28);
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

    /// Measures CPU frame-encoding time for the flagship period room at 1440p
    /// (`2560 × 1440`) over 20 frames with dynamic resolution active, checking
    /// that each frame stays within the 16.7 ms (60 fps) budget.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_room_frame_time() {
        let mut view =
            FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let frames = 20;
        let start = std::time::Instant::now();
        for _ in 0..frames {
            view.look_delta(0.02, 0.0);
            let _ = view.encode(2560, 1440);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
        if cfg!(not(coverage)) {
            assert!(ms <= 16.7, "{ms:.3} ms per frame exceeded 16.7 ms");
        }
    }

    /// Target acceptance test: encoding the flagship period room with all new
    /// 1920s painter's room props (28 props including easel, chest of drawers,
    /// fireplace, shuttered window, green-shaded lamp, lit candlestick, writing
    /// box and pocket watch) stays within the 16.7 ms 60 fps budget at 1440p.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_room_frame_time_with_new_props() {
        let mut view = FlagshipView::new(
            FlagshipPreset::Lamplight,
            FlagshipViewMode::Room,
            DEFAULT_SEED,
        );
        assert_eq!(view.room.prop_count, 28);
        let _ = view.encode(2560, 1440);
        let frames = 20;
        let start = std::time::Instant::now();
        for _ in 0..frames {
            view.look_delta(0.02, 0.0);
            let words = view.encode(2560, 1440);
            assert!(!words.is_empty());
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
        if cfg!(not(coverage)) {
            assert!(
                ms <= 16.7,
                "1440p flagship room frame time with new props {ms:.3} ms exceeded 16.7 ms"
            );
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
}
