//! The outdoor landscape demo's browser bridge (`render_landscape_*`):
//! 4 km clipmap terrain, 10 000 instanced rocks with LODs and octahedral
//! billboard impostors, aerial perspective from `simbiguity-sky`, floating
//! origin, and first-person walking via `simbiguity-physics::CharacterController`.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::Vec3;
use simbiguity_physics::{CharacterController, CharacterInput, CharacterSettings, MeshCollider};
use simbiguity_render::{
    encode_frame, CommandBuffer, FirstPersonCamera, FlatHeightfield, FrameBuf, Heightfield,
    MaterialCache, Model, ProceduralTerrain, Scene,
};

use crate::landscape_fields::{LandscapeSimFields, SimulatedHeightfield, DEFAULT_RAIN_WETNESS};
use crate::landscape_presets::{
    build_landscape_sky_ibl, fly_speed_for_mode, pack_landscape_readouts, preset_camera_pose,
    FLY_ALTITUDE_M,
};
use crate::landscape_scene::{
    build_landscape_scene_with_fields, build_local_colliders_with_rocks, compute_sky_lighting,
    install_scanned_rock, scatter_rocks_species, ActiveHeightfield, LandscapeViewMode, SkyLighting,
    WorldKind, ROCK_INSTANCE_COUNT,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Number of `f64` values reported by [`render_landscape_readouts`].
pub const LANDSCAPE_READOUT_COUNT: usize = 16;

/// Walkable speed in outdoor landscape mode (brisk trail pace, m/s).
const OUTDOOR_WALK_SPEED: f64 = 12.0;

struct LandscapeView {
    scene: Scene,
    materials: MaterialCache,
    rock_colliders: [Option<TriMesh>; 2],
    heightfield: ActiveHeightfield,
    fields: LandscapeSimFields,
    rain_wetness: f64,
    colliders: Vec<MeshCollider>,
    collider_center: (f64, f64),
    character: CharacterController,
    camera: FirstPersonCamera,
    view_mode: LandscapeViewMode,
    world_kind: WorldKind,
    hour: f64,
    turbidity: f64,
    debug_rings: bool,
    lighting: SkyLighting,
    ibl_version: u64,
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
        let rain_wetness = DEFAULT_RAIN_WETNESS;
        let fields = LandscapeSimFields::build(&heightfield, rain_wetness);
        let (mut scene, lighting) =
            build_landscape_scene_with_fields(&heightfield, &fields, world_kind, hour, turbidity);
        if let Some(t) = scene.terrain.as_mut() {
            t.debug_rings = debug_rings;
        }
        let sim_hf = SimulatedHeightfield {
            base: &heightfield,
            fields: &fields,
        };
        let ground_y = sim_hf.height_at(0.0, 0.0);
        let rock_colliders = [None, None];
        let colliders =
            build_local_colliders_with_rocks(&sim_hf, 0.0, 0.0, &scene, &rock_colliders);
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
        let camera = FirstPersonCamera {
            position: character.eye(),
            yaw: 0.0,
            pitch: -0.08,
            fov_y: 62f64.to_radians(),
            near: 0.35,
            far: 9_000.0,
            ..FirstPersonCamera::default()
        };

        let mut view = LandscapeView {
            scene,
            materials: MaterialCache::new(256),
            rock_colliders,
            heightfield,
            fields,
            rain_wetness,
            colliders,
            collider_center: (0.0, 0.0),
            character,
            camera,
            view_mode,
            world_kind,
            hour,
            turbidity,
            debug_rings,
            lighting,
            ibl_version: 1,
            buf: FrameBuf::with_shadow_cache(),
            cmds: CommandBuffer::new(),
            readouts: [0.0; LANDSCAPE_READOUT_COUNT],
        };
        view.apply_camera_for_mode(false);
        view
    }

    fn sim_hf(&self) -> SimulatedHeightfield<'_> {
        SimulatedHeightfield {
            base: &self.heightfield,
            fields: &self.fields,
        }
    }

    fn load_rock(&mut self, slot: usize, bytes: &[u8]) -> Result<(), std::string::String> {
        if slot >= 2 {
            return Err(std::string::String::from("rock slot must be 0 or 1"));
        }
        let model = Model::decode(bytes).map_err(|e| e.message())?;
        let collider = install_scanned_rock(&mut self.scene, &mut self.materials, slot, &model);
        self.rock_colliders[slot] = collider;
        let sim_hf = SimulatedHeightfield {
            base: &self.heightfield,
            fields: &self.fields,
        };
        self.colliders = build_local_colliders_with_rocks(
            &sim_hf,
            self.character.position.x,
            self.character.position.z,
            &self.scene,
            &self.rock_colliders,
        );
        self.collider_center = (self.character.position.x, self.character.position.z);
        Ok(())
    }

    fn set_pose(&mut self, x: f64, z: f64, yaw_deg: f64, pitch_deg: f64) {
        if !(x.is_finite() && z.is_finite() && yaw_deg.is_finite() && pitch_deg.is_finite()) {
            return;
        }
        let cx = x.clamp(-1900.0, 1900.0);
        let cz = z.clamp(-1900.0, 1900.0);
        let sim_hf = SimulatedHeightfield {
            base: &self.heightfield,
            fields: &self.fields,
        };
        let gy = sim_hf.height_at(cx, cz);
        self.character.position = Vec3::new(cx, gy + 0.02, cz);
        self.character.velocity = Vec3::ZERO;
        self.colliders =
            build_local_colliders_with_rocks(&sim_hf, cx, cz, &self.scene, &self.rock_colliders);
        self.collider_center = (cx, cz);
        self.camera.yaw = yaw_deg.to_radians();
        self.camera.pitch = pitch_deg.clamp(-80.0, 80.0).to_radians();
        self.camera.position = match self.view_mode {
            LandscapeViewMode::Walk | LandscapeViewMode::Path => self.character.eye(),
            _ => Vec3::new(cx, gy + FLY_ALTITUDE_M, cz),
        };
        self.sync_terrain_and_origin();
    }

    fn apply_camera_for_mode(&mut self, keep_walk_pos: bool) {
        let walk_xz = (self.character.position.x, self.character.position.z);
        let pose = preset_camera_pose(self.view_mode, &self.sim_hf(), walk_xz, keep_walk_pos);
        if let Some(pos) = pose.character_pos {
            self.character.position = pos;
            self.character.velocity = Vec3::ZERO;
            if pose.rebuild_collider {
                let sim_hf = SimulatedHeightfield {
                    base: &self.heightfield,
                    fields: &self.fields,
                };
                self.colliders = build_local_colliders_with_rocks(
                    &sim_hf,
                    pos.x,
                    pos.z,
                    &self.scene,
                    &self.rock_colliders,
                );
                self.collider_center = (pos.x, pos.z);
            }
        }
        self.camera.position = pose.camera_pos.unwrap_or_else(|| self.character.eye());
        if let Some(yaw) = pose.yaw {
            self.camera.yaw = yaw;
        }
        self.camera.pitch = pose.pitch;
        self.sync_terrain_and_origin();
    }

    fn set_sky(&mut self, hour: f64, turbidity: f64) {
        self.hour = hour.clamp(0.0, 23.99);
        self.turbidity = turbidity.clamp(1.7, 10.0);
        self.lighting = compute_sky_lighting(self.hour, self.turbidity);
        self.scene.set_daylight(&self.lighting.daylight);
        self.scene.ev100 = self.lighting.ev100;
        self.scene.atmosphere = Some(self.lighting.atmosphere);
        self.ibl_version = self.ibl_version.wrapping_add(1);
        self.scene.sky_ibl = Some(build_landscape_sky_ibl(
            self.lighting.daylight.ambient_lux,
            self.ibl_version,
        ));
    }

    fn set_rain(&mut self, wetness: f64) {
        if !wetness.is_finite() {
            return;
        }
        let clamped = wetness.clamp(0.0, 1.0);
        if (clamped - self.rain_wetness).abs() < 1e-4 {
            return;
        }
        self.rain_wetness = clamped;
        self.fields = LandscapeSimFields::build(&self.heightfield, self.rain_wetness);
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.invalidate();
        }
        self.buf.terrain_sent = None;
        self.sync_terrain_and_origin();
    }

    fn set_view_mode(&mut self, mode: LandscapeViewMode) {
        if self.view_mode == mode {
            return;
        }
        let keep = matches!(mode, LandscapeViewMode::Walk | LandscapeViewMode::Fly)
            && matches!(
                self.view_mode,
                LandscapeViewMode::Walk | LandscapeViewMode::Fly
            );
        self.view_mode = mode;
        self.apply_camera_for_mode(keep);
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
        self.fields = LandscapeSimFields::build(&self.heightfield, self.rain_wetness);
        let sim_hf = SimulatedHeightfield {
            base: &self.heightfield,
            fields: &self.fields,
        };
        let half = ROCK_INSTANCE_COUNT / 2;
        for (slot, set) in self.scene.instance_sets.iter_mut().enumerate() {
            set.transforms = match kind {
                WorldKind::Hills => {
                    let count = if slot == 0 {
                        half
                    } else {
                        ROCK_INSTANCE_COUNT - half
                    };
                    let seed = if slot == 0 { 2026 } else { 4052 };
                    scatter_rocks_species(&sim_hf, count, seed, slot)
                }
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
        let gy = self.sim_hf().height_at(0.0, 0.0);
        self.character.position = Vec3::new(0.0, gy + 0.02, 0.0);
        self.character.velocity = Vec3::ZERO;
        let sim_hf = SimulatedHeightfield {
            base: &self.heightfield,
            fields: &self.fields,
        };
        self.colliders =
            build_local_colliders_with_rocks(&sim_hf, 0.0, 0.0, &self.scene, &self.rock_colliders);
        self.collider_center = (0.0, 0.0);
        self.apply_camera_for_mode(false);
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
            LandscapeViewMode::Walk | LandscapeViewMode::Path => {
                let (cx, cz) = self.collider_center;
                let dx = self.character.position.x - cx;
                let dz = self.character.position.z - cz;
                if dx * dx + dz * dz > 16.0 {
                    let sim_hf = SimulatedHeightfield {
                        base: &self.heightfield,
                        fields: &self.fields,
                    };
                    self.colliders = build_local_colliders_with_rocks(
                        &sim_hf,
                        self.character.position.x,
                        self.character.position.z,
                        &self.scene,
                        &self.rock_colliders,
                    );
                    self.collider_center = (self.character.position.x, self.character.position.z);
                }
                let input = CharacterInput::from_yaw(forward, strafe, self.camera.yaw);
                if !self.colliders.is_empty() {
                    let _ = self.character.step(&input, &self.colliders, dt);
                }
                // Keep walker gently clamped above terrain in case of teleport/large step.
                let min_y = self
                    .sim_hf()
                    .height_at(self.character.position.x, self.character.position.z);
                if self.character.position.y < min_y - 0.05 {
                    self.character.position.y = min_y + 0.01;
                    self.character.velocity.y = 0.0;
                    self.character.grounded = true;
                }
                self.camera.position = self.character.eye();
            }
            LandscapeViewMode::Fly
            | LandscapeViewMode::Cliff
            | LandscapeViewMode::WetValley
            | LandscapeViewMode::Fly2km => {
                let speed = fly_speed_for_mode(self.view_mode);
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
        let sim_hf = SimulatedHeightfield {
            base: &self.heightfield,
            fields: &self.fields,
        };
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.update_layered(eye.x, eye.z, &sim_hf);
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
        let ground = self.sim_hf().height_at(eye.x, eye.z);
        let (rings, verts) = self
            .scene
            .terrain
            .as_ref()
            .map_or((0, 0), |t| (t.clipmap.levels.len(), t.drawn_vertex_count()));
        self.readouts = pack_landscape_readouts(
            eye,
            ground,
            self.hour,
            self.turbidity,
            &self.lighting,
            rings,
            verts,
            self.buf.last_instance_stats,
        );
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

#[inline(never)]
fn with_view_i32_0(handle: u32, f: fn(&mut LandscapeView) -> i32) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| out = Some(f(v)));
    out.unwrap_or_else(bad_handle)
}

#[inline(never)]
fn with_view_i32_u32(handle: u32, a: u32, f: fn(&mut LandscapeView, u32) -> i32) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| out = Some(f(v, a)));
    out.unwrap_or_else(bad_handle)
}

#[inline(never)]
fn with_view_i32_u32_2(
    handle: u32,
    a: u32,
    b: u32,
    f: fn(&mut LandscapeView, u32, u32) -> i32,
) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| out = Some(f(v, a, b)));
    out.unwrap_or_else(bad_handle)
}

#[inline(never)]
fn with_view_i32_f64(handle: u32, a: f64, f: fn(&mut LandscapeView, f64) -> i32) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| out = Some(f(v, a)));
    out.unwrap_or_else(bad_handle)
}

#[inline(never)]
fn with_view_i32_f64_2(
    handle: u32,
    a: f64,
    b: f64,
    f: fn(&mut LandscapeView, f64, f64) -> i32,
) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| out = Some(f(v, a, b)));
    out.unwrap_or_else(bad_handle)
}

#[inline(never)]
fn with_view_ptr_0(handle: u32, f: fn(&mut LandscapeView) -> *const ()) -> *const () {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn landscape_mesh_stat(handle: u32, id: u32, kind: u32) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| {
        out = Some(crate::status::scene_mesh_stat(&v.scene, id, kind));
    });
    out.unwrap_or_else(bad_handle)
}

#[inline(never)]
fn landscape_mesh_ptr(handle: u32, id: u32, kind: u32) -> *const () {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| {
        out = crate::status::scene_mesh_ptr(&v.scene, id, kind);
    });
    out
}

#[inline(never)]
fn landscape_tex_stat(handle: u32, id: u32, kind: u32) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| {
        out = Some(crate::status::scene_tex_stat(&v.scene, id, kind));
    });
    out.unwrap_or_else(bad_handle)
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

#[inline(never)]
fn bad_handle() -> i32 {
    fail(
        ERR_HANDLE,
        std::string::String::from("invalid landscape handle"),
    )
}

#[inline(never)]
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
    with_view_i32_f64_2(handle, hour, turbidity, |v, h, t| {
        v.set_sky(h, t);
        OK
    })
}

/// Sets post-rain soil wetness (`0` = dry, `1` = saturated valley floor after rain),
/// rerunning the porous soil moisture simulation and refreshing the clipmap splat atlas.
#[no_mangle]
pub extern "C" fn render_landscape_set_rain(handle: u32, wetness: f64) -> i32 {
    with_view_i32_f64(handle, wetness, |v, w| {
        v.set_rain(w);
        OK
    })
}

/// Switches camera mode (`0` = Walk, `1` = Fly, `2` = Path, `3` = Cliff,
/// `4` = WetValley, `5` = Fly2km).
#[no_mangle]
pub extern "C" fn render_landscape_set_view(handle: u32, view_mode: u32) -> i32 {
    with_view_i32_u32(handle, view_mode, |v, m| {
        v.set_view_mode(LandscapeViewMode::from_u32(m));
        OK
    })
}

/// Switches world preset (`0` = 4 km hills + 10k rocks, `1` = empty flat world).
#[no_mangle]
pub extern "C" fn render_landscape_set_world(handle: u32, world_kind: u32) -> i32 {
    with_view_i32_u32(handle, world_kind, |v, k| {
        v.set_world_kind(WorldKind::from_u32(k));
        OK
    })
}

/// Toggles the clipmap debug rings colour overlay (`0` = off, nonzero = on).
#[no_mangle]
pub extern "C" fn render_landscape_set_debug_rings(handle: u32, on: u32) -> i32 {
    with_view_i32_u32(handle, on, |v, on| {
        v.set_debug_rings(on != 0);
        OK
    })
}

/// Turns the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn render_landscape_look(handle: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view_i32_f64_2(handle, d_yaw, d_pitch, |v, dy, dp| {
        v.look(dy, dp);
        OK
    })
}

/// Advances walking/flying motion by `dt` seconds with `(forward, strafe)` in `-1..=1`.
#[no_mangle]
pub extern "C" fn render_landscape_step(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| {
        v.step_move(forward, strafe, dt);
        out = Some(OK);
    });
    out.unwrap_or_else(bad_handle)
}

/// Replaces rock species `slot` (`0` = granite `boulder_01`, `1` = slate
/// `boulder_02`) with a decoded CC0 `.sbmesh` model (`ptr`, `len` bytes from
/// `render_mem_alloc`), upgrading its 3-level QEM LOD chain, catalog stone
/// material, octahedral impostor atlas and lowest-LOD physics collider.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_landscape_load_rock(
    handle: u32,
    slot: u32,
    ptr: *const u8,
    len: u32,
) -> i32 {
    if ptr.is_null() || len == 0 || len > (16 << 20) {
        return bad_index("invalid .sbmesh buffer");
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    let mut out = None;
    with_view_dyn(handle, &mut |v| {
        out = Some(match v.load_rock(slot as usize, bytes) {
            Ok(()) => OK,
            Err(msg) => fail(ERR_INDEX, msg),
        });
    });
    out.unwrap_or_else(bad_handle)
}

/// Positions the landscape camera at `(x, z)` metres facing `(yaw_deg, pitch_deg)`.
#[no_mangle]
pub extern "C" fn render_landscape_set_pose(
    handle: u32,
    x: f64,
    z: f64,
    yaw_deg: f64,
    pitch_deg: f64,
) -> i32 {
    let mut out = None;
    with_view_dyn(handle, &mut |v| {
        v.set_pose(x, z, yaw_deg, pitch_deg);
        out = Some(OK);
    });
    out.unwrap_or_else(bad_handle)
}

/// Resets the walker/flyer back to the starting hilltop overlook.
#[no_mangle]
pub extern "C" fn render_landscape_reset(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        v.reset_position();
        OK
    })
}

/// Encodes one frame into the view's command buffer and returns its word count.
#[no_mangle]
pub extern "C" fn render_landscape_encode(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_2(handle, width, height, |v, w, h| v.encode(w, h) as i32)
}

/// Pointer to the encoded command buffer's `u32` words.
#[no_mangle]
pub extern "C" fn render_landscape_commands_ptr(handle: u32) -> *const u32 {
    with_view_ptr_0(handle, |v| v.cmds.words().as_ptr().cast()).cast()
}

/// Number of meshes registered in this landscape scene.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_count(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.scene.meshes.len() as i32)
}

/// Float count of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_vertices_len(handle: u32, id: u32) -> i32 {
    landscape_mesh_stat(handle, id, 0)
}

/// Pointer to mesh `id`'s interleaved position+normal floats.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_vertices_ptr(handle: u32, id: u32) -> *const f32 {
    landscape_mesh_ptr(handle, id, 0).cast()
}

/// Float count of mesh `id`'s surface buffer (UV + tangent), or 0.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_surface_len(handle: u32, id: u32) -> i32 {
    landscape_mesh_stat(handle, id, 1)
}

/// Pointer to mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_surface_ptr(handle: u32, id: u32) -> *const f32 {
    landscape_mesh_ptr(handle, id, 1).cast()
}

/// Index count of mesh `id`.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_indices_len(handle: u32, id: u32) -> i32 {
    landscape_mesh_stat(handle, id, 2)
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn render_landscape_mesh_indices_ptr(handle: u32, id: u32) -> *const u32 {
    landscape_mesh_ptr(handle, id, 2).cast()
}

/// Number of textures registered in this landscape scene (impostor atlas).
#[no_mangle]
pub extern "C" fn render_landscape_texture_count(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.scene.textures.len() as i32)
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn render_landscape_texture_width(handle: u32, id: u32) -> i32 {
    landscape_tex_stat(handle, id, 0)
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn render_landscape_texture_height(handle: u32, id: u32) -> i32 {
    landscape_tex_stat(handle, id, 1)
}

/// Whether texture `id` is sRGB (`1`) or linear (`0`).
#[no_mangle]
pub extern "C" fn render_landscape_texture_srgb(handle: u32, id: u32) -> i32 {
    landscape_tex_stat(handle, id, 2)
}

/// Byte count of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn render_landscape_texture_pixels_len(handle: u32, id: u32) -> i32 {
    landscape_tex_stat(handle, id, 3)
}

/// Pointer to texture `id`'s RGBA8 pixels.
#[no_mangle]
pub extern "C" fn render_landscape_texture_pixels_ptr(handle: u32, id: u32) -> *const u8 {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| {
        if let Some(t) = v.scene.textures.get(id as usize) {
            out = t.pixels.as_ptr();
        }
    });
    out
}

/// Refreshes and returns the number of landscape readouts.
#[no_mangle]
pub extern "C" fn render_landscape_readouts(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        v.update_readouts();
        v.readouts.len() as i32
    })
}

/// Pointer to the landscape readouts `f64` array.
#[no_mangle]
pub extern "C" fn render_landscape_readouts_ptr(handle: u32) -> *const f64 {
    with_view_ptr_0(handle, |v| v.readouts.as_ptr().cast()).cast()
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
        assert_eq!(tc, 5);
        assert!(render_landscape_texture_width(h, 0) > 0);
        assert!(render_landscape_texture_height(h, 0) > 0);
        assert_eq!(render_landscape_texture_srgb(h, 0), 1);
        assert_eq!(render_landscape_texture_srgb(h, 1), 0);
        assert_eq!(render_landscape_texture_srgb(h, 2), 0);
        assert_eq!(render_landscape_texture_srgb(h, 3), 1);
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

        // Controls, rain wetness, walking, all 6 camera presets, world switch, reset.
        assert_eq!(render_landscape_set_sky(h, 17.75, 3.0), OK);
        assert_eq!(render_landscape_set_rain(h, 0.95), OK);
        assert_eq!(render_landscape_set_rain(h, f64::NAN), OK);
        assert_eq!(render_landscape_set_debug_rings(h, 1), OK);
        assert_eq!(render_landscape_look(h, 0.2, -0.05), OK);
        assert_eq!(render_landscape_step(h, 1.0, 0.0, 0.05), OK);
        for mode in 1..=5u32 {
            assert_eq!(render_landscape_set_view(h, mode), OK);
            assert_eq!(render_landscape_step(h, 1.0, 0.5, 0.05), OK);
        }
        assert_eq!(render_landscape_set_world(h, 1), OK);
        assert_eq!(render_landscape_set_pose(h, 1.5, -10.0, 15.0, -5.0), OK);
        assert_eq!(render_landscape_reset(h), OK);
        assert!(render_landscape_encode(h, 320, 200) > 2);

        // Load a scanned rock .sbmesh into slot 0 and reject bad slot/buffer.
        let hi = crate::landscape_scene::rock_mesh(true);
        let lo = crate::landscape_scene::rock_mesh(false);
        let sbmesh = simbiguity_render::Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: hi,
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 30.0,
                error_m: 0.02,
                parts: std::vec![simbiguity_render::Part {
                    mesh: lo.clone(),
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: Some(lo.to_trimesh()),
            catalog_materials: std::vec![std::string::String::from("granite")],
        }
        .encode();
        assert_eq!(
            render_landscape_load_rock(h, 0, sbmesh.as_ptr(), sbmesh.len() as u32),
            OK
        );
        assert_eq!(
            render_landscape_load_rock(h, 99, sbmesh.as_ptr(), sbmesh.len() as u32),
            ERR_INDEX
        );
        assert_eq!(
            render_landscape_load_rock(h, 0, core::ptr::null(), 0),
            ERR_INDEX
        );

        // Free and verify invalid handle returns ERR_HANDLE.
        assert_eq!(render_landscape_free(h), OK);
        assert_eq!(render_landscape_free(h), ERR_HANDLE);
        assert_eq!(render_landscape_free(0), ERR_HANDLE);
        assert_eq!(render_landscape_encode(h, 320, 200), ERR_HANDLE);
        assert_eq!(render_landscape_set_sky(h, 12.0, 2.0), ERR_HANDLE);
        assert_eq!(render_landscape_set_rain(h, 0.5), ERR_HANDLE);
        assert_eq!(render_landscape_readouts(h), ERR_HANDLE);
    }

    /// Advisory acceptance test (`landscape_frame_p99 <= 16.7 ms`): measures raw
    /// per-frame CPU stepping (camera look + terrain walking/flying + layered
    /// toroidal clipmap update) and frame encoding over 120 frames after warm-up.
    #[test]
    #[ignore = "realtime_budget"]
    fn landscape_frame_p99() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut view = LandscapeView::new(
            12.0,
            2.0,
            LandscapeViewMode::Fly2km,
            WorldKind::Hills,
            false,
        );
        let _ = view.encode(1280, 800);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_| {
            view.look(0.008, 0.0);
            view.step_move(0.5, 0.0, 1.0 / 60.0);
            let _ = view.encode(1280, 800);
        });
        std::println!("{}", stats.summary("landscape_frame_p99"));
        if cfg!(not(coverage)) {
            assert!(
                stats.p99_ms <= BUDGET_MS,
                "{} exceeded {BUDGET_MS} ms p99 budget",
                stats.summary("landscape_frame_p99")
            );
        }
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
