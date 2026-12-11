//! The outdoor landscape demo's browser bridge (`render_landscape_*`):
//! 4 km clipmap terrain, 10 000 instanced rocks with LODs and octahedral
//! billboard impostors, aerial perspective from `simbiguity-sky`, floating
//! origin, and first-person walking via `simbiguity-physics::CharacterController`.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_physics::{CharacterController, CharacterInput, CharacterSettings, MeshCollider};
use simbiguity_render::{
    encode_frame, CommandBuffer, FirstPersonCamera, FlatHeightfield, FrameBuf, Heightfield,
    ProceduralTerrain, Scene,
};

use crate::landscape_scene::{
    build_landscape_scene, build_local_collider, compute_sky_lighting, scatter_rocks,
    ActiveHeightfield, LandscapeViewMode, SkyLighting, WorldKind, ROCK_INSTANCE_COUNT,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Number of `f64` values reported by [`render_landscape_readouts`].
pub const LANDSCAPE_READOUT_COUNT: usize = 16;

/// Walkable speed in outdoor landscape mode (brisk trail pace, m/s).
const OUTDOOR_WALK_SPEED: f64 = 12.0;

/// Altitude above terrain in Fly view, metres.
const FLY_ALTITUDE_M: f64 = 340.0;

struct LandscapeView {
    scene: Scene,
    heightfield: ActiveHeightfield,
    collider: Option<MeshCollider>,
    collider_center: (f64, f64),
    character: CharacterController,
    camera: FirstPersonCamera,
    view_mode: LandscapeViewMode,
    world_kind: WorldKind,
    hour: f64,
    turbidity: f64,
    debug_rings: bool,
    lighting: SkyLighting,
    buf: FrameBuf,
    cmds: CommandBuffer,
    readouts: [f64; LANDSCAPE_READOUT_COUNT],
}

impl LandscapeView {
    fn new(
        hour: f64,
        turbidity: f64,
        view_mode: LandscapeViewMode,
        world_kind: WorldKind,
        debug_rings: bool,
    ) -> LandscapeView {
        let heightfield = match world_kind {
            WorldKind::Hills => ActiveHeightfield::Hills(ProceduralTerrain::default()),
            WorldKind::Empty => ActiveHeightfield::Empty(FlatHeightfield::default()),
        };
        let (mut scene, lighting) =
            build_landscape_scene(&heightfield, world_kind, hour, turbidity);
        if let Some(t) = scene.terrain.as_mut() {
            t.debug_rings = debug_rings;
        }
        let ground_y = heightfield.height_at(0.0, 0.0);
        let collider = build_local_collider(&heightfield, 0.0, 0.0);
        let settings = CharacterSettings {
            walk_speed: OUTDOOR_WALK_SPEED,
            ..CharacterSettings::default()
        };
        let character = CharacterController::new(Vec3::new(0.0, ground_y + 0.02, 0.0), settings)
            .unwrap_or_else(|_| CharacterController {
                position: Vec3::new(0.0, ground_y, 0.0),
                velocity: Vec3::ZERO,
                grounded: true,
                ground: None,
                settings,
            });
        let mut camera = FirstPersonCamera {
            position: character.eye(),
            yaw: 0.0,
            pitch: -0.08,
            fov_y: 62f64.to_radians(),
            near: 0.35,
            far: 9_000.0,
            ..FirstPersonCamera::default()
        };
        if view_mode == LandscapeViewMode::Fly {
            camera.position = Vec3::new(0.0, ground_y + FLY_ALTITUDE_M, 140.0);
            camera.pitch = -0.68;
            camera.yaw = 0.0;
        }

        let mut view = LandscapeView {
            scene,
            heightfield,
            collider,
            collider_center: (0.0, 0.0),
            character,
            camera,
            view_mode,
            world_kind,
            hour,
            turbidity,
            debug_rings,
            lighting,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            readouts: [0.0; LANDSCAPE_READOUT_COUNT],
        };
        view.sync_terrain_and_origin();
        view
    }

    fn set_sky(&mut self, hour: f64, turbidity: f64) {
        self.hour = hour.clamp(0.0, 23.99);
        self.turbidity = turbidity.clamp(1.7, 10.0);
        self.lighting = compute_sky_lighting(self.hour, self.turbidity);
        self.scene.set_daylight(&self.lighting.daylight);
        self.scene.ev100 = self.lighting.ev100;
        self.scene.atmosphere = Some(self.lighting.atmosphere);
    }

    fn set_view_mode(&mut self, mode: LandscapeViewMode) {
        if self.view_mode == mode {
            return;
        }
        self.view_mode = mode;
        let gx = self.character.position.x;
        let gz = self.character.position.z;
        let gy = self.heightfield.height_at(gx, gz);
        match mode {
            LandscapeViewMode::Walk => {
                self.character.position = Vec3::new(gx, gy + 0.02, gz);
                self.character.velocity = Vec3::ZERO;
                self.camera.position = self.character.eye();
                self.camera.pitch = -0.08;
            }
            LandscapeViewMode::Fly => {
                self.camera.position = Vec3::new(gx, gy + FLY_ALTITUDE_M, gz + 140.0);
                self.camera.pitch = -0.68;
            }
        }
        self.sync_terrain_and_origin();
    }

    fn set_world_kind(&mut self, kind: WorldKind) {
        if self.world_kind == kind {
            return;
        }
        self.world_kind = kind;
        self.heightfield = match kind {
            WorldKind::Hills => ActiveHeightfield::Hills(ProceduralTerrain::default()),
            WorldKind::Empty => ActiveHeightfield::Empty(FlatHeightfield::default()),
        };
        if let Some(set) = self.scene.instance_sets.first_mut() {
            set.transforms = match kind {
                WorldKind::Hills => scatter_rocks(&self.heightfield, ROCK_INSTANCE_COUNT, 2026),
                WorldKind::Empty => Vec::new(),
            };
        }
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.invalidate();
        }
        self.buf.terrain_sent = None;
        self.reset_position();
    }

    fn set_debug_rings(&mut self, on: bool) {
        self.debug_rings = on;
        if let Some(t) = self.scene.terrain.as_mut() {
            t.debug_rings = on;
        }
    }

    fn reset_position(&mut self) {
        let gy = self.heightfield.height_at(0.0, 0.0);
        self.character.position = Vec3::new(0.0, gy + 0.02, 0.0);
        self.character.velocity = Vec3::ZERO;
        self.collider = build_local_collider(&self.heightfield, 0.0, 0.0);
        self.collider_center = (0.0, 0.0);
        self.camera.yaw = 0.0;
        match self.view_mode {
            LandscapeViewMode::Walk => {
                self.camera.position = self.character.eye();
                self.camera.pitch = -0.08;
            }
            LandscapeViewMode::Fly => {
                self.camera.position = Vec3::new(0.0, gy + FLY_ALTITUDE_M, 140.0);
                self.camera.pitch = -0.68;
            }
        }
        self.sync_terrain_and_origin();
    }

    fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        self.camera.look(d_yaw, d_pitch);
    }

    fn step_move(&mut self, forward: f64, strafe: f64, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return;
        }
        match self.view_mode {
            LandscapeViewMode::Walk => {
                let (cx, cz) = self.collider_center;
                let dx = self.character.position.x - cx;
                let dz = self.character.position.z - cz;
                if dx * dx + dz * dz > 16.0 {
                    self.collider = build_local_collider(
                        &self.heightfield,
                        self.character.position.x,
                        self.character.position.z,
                    );
                    self.collider_center = (self.character.position.x, self.character.position.z);
                }
                let input = CharacterInput::from_yaw(forward, strafe, self.camera.yaw);
                if let Some(col) = self.collider.as_ref() {
                    let _ = self.character.step(&input, core::slice::from_ref(col), dt);
                }
                // Keep walker gently clamped above terrain in case of teleport/large step.
                let min_y = self
                    .heightfield
                    .height_at(self.character.position.x, self.character.position.z);
                if self.character.position.y < min_y - 0.05 {
                    self.character.position.y = min_y + 0.01;
                    self.character.velocity.y = 0.0;
                    self.character.grounded = true;
                }
                self.camera.position = self.character.eye();
            }
            LandscapeViewMode::Fly => {
                let speed = 120.0;
                let delta =
                    (self.camera.heading() * forward + self.camera.right() * strafe) * (speed * dt);
                self.camera.position += delta;
                self.character.position.x = self.camera.position.x;
                self.character.position.z = self.camera.position.z;
            }
        }
        self.sync_terrain_and_origin();
    }

    fn sync_terrain_and_origin(&mut self) {
        let eye = self.camera.eye();
        // Floating origin snapped to integer metres on XZ so the shader always
        // operates within ±1 m of (0, y, 0) even kilometres from world origin.
        self.scene.floating_origin = Vec3::new(
            simbiguity_math::float::floor(eye.x),
            0.0,
            simbiguity_math::float::floor(eye.z),
        );
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.update(eye.x, eye.z, &self.heightfield);
        }
    }

    fn encode(&mut self, width: u32, height: u32) -> usize {
        self.sync_terrain_and_origin();
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.cmds,
        );
        self.update_readouts();
        self.cmds.words().len()
    }

    fn update_readouts(&mut self) {
        let eye = self.camera.eye();
        let ground = self.heightfield.height_at(eye.x, eye.z);
        let stats = self.buf.last_instance_stats;
        let (rings, verts) = self
            .scene
            .terrain
            .as_ref()
            .map_or((0, 0), |t| (t.clipmap.levels.len(), t.drawn_vertex_count()));
        self.readouts = [
            eye.x,
            eye.y,
            eye.z,
            ground,
            self.hour,
            self.lighting.sun_elevation_deg,
            self.turbidity,
            self.lighting.transmittance_10km_g,
            self.lighting.transmittance_4km[0],
            self.lighting.transmittance_4km[1],
            self.lighting.transmittance_4km[2],
            rings as f64,
            verts as f64,
            f64::from(stats.lod0),
            f64::from(stats.lod_coarse),
            f64::from(stats.impostors),
        ];
    }
}

thread_local! {
    static VIEWS: RefCell<Vec<Option<LandscapeView>>> = const { RefCell::new(Vec::new()) };
}

#[inline(never)]
fn with_view_dyn(handle: u32, f: &mut dyn FnMut(&mut LandscapeView)) {
    let Some(idx) = handle.checked_sub(1).map(|i| i as usize) else {
        return;
    };
    VIEWS.with(|vs| {
        let mut vs = vs.borrow_mut();
        if let Some(Some(v)) = vs.get_mut(idx) {
            f(v);
        }
    });
}

fn with_view<T>(handle: u32, mut f: impl FnMut(&mut LandscapeView) -> T) -> Option<T> {
    let mut out = None;
    with_view_dyn(handle, &mut |v| {
        out = Some(f(v));
    });
    out
}

/// Creates a new landscape view and returns its handle (`≥ 1`).
#[no_mangle]
pub extern "C" fn render_landscape_new(
    hour: f64,
    turbidity: f64,
    view_mode: u32,
    world_kind: u32,
    debug_rings: u32,
) -> u32 {
    let v = LandscapeView::new(
        hour,
        turbidity,
        LandscapeViewMode::from_u32(view_mode),
        WorldKind::from_u32(world_kind),
        debug_rings != 0,
    );
    VIEWS.with(|vs| {
        let mut vs = vs.borrow_mut();
        vs.push(Some(v));
        vs.len() as u32
    })
}

fn bad_handle() -> i32 {
    fail(
        ERR_HANDLE,
        std::string::String::from("invalid landscape handle"),
    )
}

fn bad_index(msg: &str) -> i32 {
    fail(ERR_INDEX, std::string::String::from(msg))
}

/// Releases a landscape view.
#[no_mangle]
pub extern "C" fn render_landscape_free(handle: u32) -> i32 {
    let Some(idx) = handle.checked_sub(1).map(|i| i as usize) else {
        return bad_handle();
    };
    VIEWS.with(|vs| {
        let mut vs = vs.borrow_mut();
        match vs.get_mut(idx) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => bad_handle(),
        }
    })
}

/// Sets time of day (`hour` in `0..24`) and atmospheric `turbidity` (`1.7..=10`).
#[no_mangle]
pub extern "C" fn render_landscape_set_sky(handle: u32, hour: f64, turbidity: f64) -> i32 {
    match with_view(handle, |v| v.set_sky(hour, turbidity)) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Switches camera mode (`0` = Walk, `1` = Fly high).
#[no_mangle]
pub extern "C" fn render_landscape_set_view(handle: u32, view_mode: u32) -> i32 {
    match with_view(handle, |v| {
        v.set_view_mode(LandscapeViewMode::from_u32(view_mode))
    }) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Switches world preset (`0` = 4 km hills + 10k rocks, `1` = empty flat world).
#[no_mangle]
pub extern "C" fn render_landscape_set_world(handle: u32, world_kind: u32) -> i32 {
    match with_view(handle, |v| {
        v.set_world_kind(WorldKind::from_u32(world_kind))
    }) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Toggles the clipmap debug rings colour overlay (`0` = off, nonzero = on).
#[no_mangle]
pub extern "C" fn render_landscape_set_debug_rings(handle: u32, on: u32) -> i32 {
    match with_view(handle, |v| v.set_debug_rings(on != 0)) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Turns the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn render_landscape_look(handle: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    match with_view(handle, |v| v.look(d_yaw, d_pitch)) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Advances walking/flying motion by `dt` seconds with `(forward, strafe)` in `-1..=1`.
#[no_mangle]
pub extern "C" fn render_landscape_step(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    match with_view(handle, |v| v.step_move(forward, strafe, dt)) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Resets the walker/flyer back to the starting hilltop overlook.
#[no_mangle]
pub extern "C" fn render_landscape_reset(handle: u32) -> i32 {
    match with_view(handle, |v| v.reset_position()) {
        Some(()) => OK,
        None => bad_handle(),
    }
}

/// Encodes one frame into the view's command buffer and returns its word count.
#[no_mangle]
pub extern "C" fn render_landscape_encode(handle: u32, width: u32, height: u32) -> i32 {
    match with_view(handle, |v| v.encode(width, height) as i32) {
        Some(n) => n,
        None => bad_handle(),
    }
}

/// Pointer to the encoded command buffer's `u32` words.
#[no_mangle]
pub extern "C" fn render_landscape_commands_ptr(handle: u32) -> *const u32 {
    with_view(handle, |v| v.cmds.words().as_ptr()).unwrap_or(core::ptr::null())
}

/// Number of meshes registered in this landscape scene.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_count(handle: u32) -> i32 {
    match with_view(handle, |v| v.scene.meshes.len() as i32) {
        Some(n) => n,
        None => bad_handle(),
    }
}

/// Float count of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_vertices_len(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map(|m| m.vertices.len() as i32)
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("mesh index out of range"),
        None => bad_handle(),
    }
}

/// Pointer to mesh `id`'s interleaved position+normal floats.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_vertices_ptr(handle: u32, id: u32) -> *const f32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Float count of mesh `id`'s surface buffer (UV + tangent), or 0.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_surface_len(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map(|m| m.surface.len() as i32)
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("mesh index out of range"),
        None => bad_handle(),
    }
}

/// Pointer to mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_surface_ptr(handle: u32, id: u32) -> *const f32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Index count of mesh `id`.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_indices_len(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map(|m| m.indices.len() as i32)
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("mesh index out of range"),
        None => bad_handle(),
    }
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_indices_ptr(handle: u32, id: u32) -> *const u32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Number of textures registered in this landscape scene (impostor atlas).
#[no_mangle]
pub extern "C" fn render_landscape_texture_count(handle: u32) -> i32 {
    match with_view(handle, |v| v.scene.textures.len() as i32) {
        Some(n) => n,
        None => bad_handle(),
    }
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn render_landscape_texture_width(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene.textures.get(id as usize).map(|t| t.width as i32)
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("texture index out of range"),
        None => bad_handle(),
    }
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn render_landscape_texture_height(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene.textures.get(id as usize).map(|t| t.height as i32)
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("texture index out of range"),
        None => bad_handle(),
    }
}

/// Whether texture `id` is sRGB (`1`) or linear (`0`).
#[no_mangle]
pub extern "C" fn render_landscape_texture_srgb(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene.textures.get(id as usize).map(|t| i32::from(t.srgb))
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("texture index out of range"),
        None => bad_handle(),
    }
}

/// Byte count of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn render_landscape_texture_pixels_len(handle: u32, id: u32) -> i32 {
    match with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map(|t| t.pixels.len() as i32)
    }) {
        Some(Some(n)) => n,
        Some(None) => bad_index("texture index out of range"),
        None => bad_handle(),
    }
}

/// Pointer to texture `id`'s RGBA8 pixels.
#[no_mangle]
pub extern "C" fn render_landscape_texture_pixels_ptr(handle: u32, id: u32) -> *const u8 {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Refreshes and returns the number of landscape readouts.
#[no_mangle]
pub extern "C" fn render_landscape_readouts(handle: u32) -> i32 {
    match with_view(handle, |v| {
        v.update_readouts();
        v.readouts.len() as i32
    }) {
        Some(n) => n,
        None => bad_handle(),
    }
}

/// Pointer to the landscape readouts `f64` array.
#[no_mangle]
pub extern "C" fn render_landscape_readouts_ptr(handle: u32) -> *const f64 {
    with_view(handle, |v| v.readouts.as_ptr()).unwrap_or(core::ptr::null())
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::CommandBuffer;

    /// Full lifecycle test of the `render_landscape_*` WASM bridge exports:
    /// creation, mesh/texture inspection, controls, walking, encoding, readouts,
    /// freeing, and error handling on invalid handles/indices.
    #[test]
    fn landscape_wasm_bridge_lifecycle_and_errors() {
        let h = render_landscape_new(12.0, 2.0, 0, 0, 0);
        assert!(h >= 1);

        let mc = render_landscape_mesh_count(h);
        assert!(mc >= 5);
        assert!(render_landscape_mesh_vertices_len(h, 0) > 0);
        assert!(!render_landscape_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_landscape_mesh_indices_len(h, 0) > 0);
        assert!(!render_landscape_mesh_indices_ptr(h, 0).is_null());
        assert_eq!(render_landscape_mesh_vertices_len(h, 999), ERR_INDEX);
        assert_eq!(render_landscape_mesh_indices_len(h, 999), ERR_INDEX);
        assert_eq!(render_landscape_mesh_surface_len(h, 999), ERR_INDEX);

        let tc = render_landscape_texture_count(h);
        assert_eq!(tc, 1);
        assert!(render_landscape_texture_width(h, 0) > 0);
        assert!(render_landscape_texture_height(h, 0) > 0);
        assert_eq!(render_landscape_texture_srgb(h, 0), 1);
        assert!(render_landscape_texture_pixels_len(h, 0) > 0);
        assert!(!render_landscape_texture_pixels_ptr(h, 0).is_null());
        assert_eq!(render_landscape_texture_width(h, 99), ERR_INDEX);
        assert_eq!(render_landscape_texture_height(h, 99), ERR_INDEX);
        assert_eq!(render_landscape_texture_srgb(h, 99), ERR_INDEX);
        assert_eq!(render_landscape_texture_pixels_len(h, 99), ERR_INDEX);

        let words_len = render_landscape_encode(h, 320, 200);
        assert!(words_len > 2);
        let words = unsafe {
            core::slice::from_raw_parts(render_landscape_commands_ptr(h), words_len as usize)
        };
        assert!(CommandBuffer::decode(words).is_ok());

        assert_eq!(render_landscape_readouts(h), LANDSCAPE_READOUT_COUNT as i32);
        let r = unsafe {
            core::slice::from_raw_parts(render_landscape_readouts_ptr(h), LANDSCAPE_READOUT_COUNT)
        };
        assert_eq!(r[11] as usize, 7);
        assert!(r[12] > 0.0);

        // Controls, walking, flying, world switch, reset.
        assert_eq!(render_landscape_set_sky(h, 17.75, 3.0), OK);
        assert_eq!(render_landscape_set_debug_rings(h, 1), OK);
        assert_eq!(render_landscape_look(h, 0.2, -0.05), OK);
        assert_eq!(render_landscape_step(h, 1.0, 0.0, 0.05), OK);
        assert_eq!(render_landscape_set_view(h, 1), OK);
        assert_eq!(render_landscape_step(h, 1.0, 0.5, 0.05), OK);
        assert_eq!(render_landscape_set_world(h, 1), OK);
        assert_eq!(render_landscape_reset(h), OK);
        assert!(render_landscape_encode(h, 320, 200) > 2);

        // Free and verify invalid handle returns ERR_HANDLE.
        assert_eq!(render_landscape_free(h), OK);
        assert_eq!(render_landscape_free(h), ERR_HANDLE);
        assert_eq!(render_landscape_free(0), ERR_HANDLE);
        assert_eq!(render_landscape_encode(h, 320, 200), ERR_HANDLE);
        assert_eq!(render_landscape_set_sky(h, 12.0, 2.0), ERR_HANDLE);
        assert_eq!(render_landscape_readouts(h), ERR_HANDLE);
    }

    /// `render_landscape_mesh_surface_ptr` returns a non-null pointer for every
    /// valid mesh index and null for out-of-range indices or invalid handles.
    #[test]
    fn landscape_mesh_surface_ptr_valid_and_fallbacks() {
        let h = render_landscape_new(12.0, 2.0, 0, 1, 0);
        assert!(h >= 1);
        let mc = render_landscape_mesh_count(h);
        assert!(mc > 0);
        for i in 0..mc as u32 {
            assert!(render_landscape_mesh_surface_len(h, i) >= 0);
            assert!(!render_landscape_mesh_surface_ptr(h, i).is_null());
        }
        assert!(render_landscape_mesh_surface_ptr(h, mc as u32).is_null());
        assert_eq!(render_landscape_free(h), OK);
        assert!(render_landscape_mesh_surface_ptr(h, 0).is_null());
        assert!(render_landscape_mesh_surface_ptr(0, 0).is_null());
    }
}
