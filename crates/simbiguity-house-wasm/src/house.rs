//! The house demo's browser bridge: walk through ten rooms with a
//! first-person camera while frustum and portal culling decide, every
//! frame, which rooms, objects and lights are worth drawing. The house is
//! built in [`crate::house_scene`].
//!
//! Two views of the same decision:
//! - **walk**: what the player sees;
//! - **map** (the debug view): the house from above, drawing only what the
//!   player's camera would draw, with the doorways it looked through lit
//!   up, the player as a red dot, and grey tiles where culled rooms are.
//!
//! Exports (`house_*`) follow the same rules as the other bridges: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::frame::screen_pixels;
use simbiguity_render::portals::view_frustum;
use simbiguity_render::{
    encode_frame_culled, encode_frame_with_cells, restyle_scene_wear, AutoExposure, Camera,
    CommandBuffer, Environment, FirstPersonCamera, FrameBuf, LiveGpuScene, LivedIn, Look,
    MaterialCache, MeshId, Model, NodeId, OrbitCamera, Ray, ResidencyBudget, Scene,
    TextureResidency, Visibility,
};

pub use crate::exposure_res::{
    house_render_scale, house_set_render_scale, house_set_resolution_bounds,
    house_step_exposure_rgb, house_step_resolution,
};
use crate::house_probes::default_house_cameras;
pub use crate::house_scene::{
    apply_scanned_model, house_scene, house_scene_with_seed, HouseLayout, ScannedSlot,
    DEFAULT_HOUSE_SEED,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// How close the player's eye may come to a wall, metres. More than the
/// camera's near plane, so a wall never gets sliced open.
pub const BODY_RADIUS: f64 = 0.25;

/// Values [`house_readouts`] reports, in order (see [`HouseView::readouts`]).
pub const HOUSE_READOUT_COUNT: usize = 14;

/// Which picture to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// Through the player's eyes.
    Walk,
    /// From above, showing the player's culling decisions.
    Map,
}

/// The house, the player and the last culling result.
#[derive(Debug, Clone)]
pub struct HouseView {
    /// Everything drawable.
    pub scene: Scene,
    /// Rooms, doors, map extras.
    pub layout: HouseLayout,
    /// The player.
    pub player: FirstPersonCamera,
    /// The overhead camera for the map view.
    pub map: OrbitCamera,
    /// Which view [`Self::encode`] draws.
    pub mode: ViewMode,
    /// Whether crosshair autofocus tracks what the player looks at.
    pub autofocus: bool,
    /// Deferred autofocus raycast flag set when pose or doors change.
    autofocus_dirty: bool,
    /// Tracks whether map-only overlay nodes are currently shown so walk-mode
    /// encodes skip redundant visibility loops and heap allocations.
    map_extras_shown: bool,
    /// What the player could see at the last [`Self::encode`].
    pub visible: Visibility,
    /// Size of the last encoded frame, for LOD counts.
    pub(crate) size: (u32, u32),
    pub(crate) look: Look,
    pub(crate) buf: FrameBuf,
    pub(crate) out: CommandBuffer,
    materials: MaterialCache,
    bindings_json: Vec<u8>,
    saved_surface_detail: Vec<(f32, f32, u8)>,
    texture_residency: TextureResidency,
    texture_budget: ResidencyBudget,
    pub(crate) live_gpu: Option<LiveGpuScene>,
    pub(crate) trace_pack: Vec<u8>,
    pub(crate) trace_camera: [f32; simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS],
    pub(crate) photo_gate: simbiguity_render::trace::PhotoStillGate,
    pub(crate) scene_revision: u64,
}

impl Default for HouseView {
    fn default() -> HouseView {
        HouseView::new()
    }
}

impl HouseView {
    /// The house with the player in room 0, looking down the front row
    /// of doorways (toward +x), furnished from [`DEFAULT_HOUSE_SEED`].
    pub fn new() -> HouseView {
        HouseView::with_seed(DEFAULT_HOUSE_SEED)
    }

    /// The house furnished and dressed deterministically from `seed`.
    #[inline(never)]
    pub fn with_seed(seed: u64) -> HouseView {
        HouseView::with_seed_probes(seed, true)
    }

    #[inline(never)]
    pub(crate) fn with_seed_probes(seed: u64, prebake_probes: bool) -> HouseView {
        let (scene, layout, materials) =
            crate::house_scene::house_scene_with_cache_probes(seed, prebake_probes);
        let (player, map) = default_house_cameras();
        let bindings_json =
            simbiguity_render::format_texture_bindings_json(&scene.texture_bindings).into_bytes();
        let mut v = HouseView {
            scene,
            layout,
            player,
            map,
            mode: ViewMode::Walk,
            autofocus: true,
            autofocus_dirty: false,
            map_extras_shown: true,
            visible: Visibility::default(),
            size: (16, 10),
            look: Look::realistic()
                .with_auto_exposure(AutoExposure::from_ev100(crate::house_scene::EV100)),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            materials,
            bindings_json,
            saved_surface_detail: Vec::new(),
            texture_residency: TextureResidency::new(),
            texture_budget: ResidencyBudget::desktop(),
            live_gpu: None,
            trace_pack: Vec::new(),
            trace_camera: [0.0; simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS],
            photo_gate: simbiguity_render::trace::PhotoStillGate::new(),
            scene_revision: 0,
        };
        v.update_visibility(16.0 / 10.0);
        v.update_autofocus(0.0);
        v
    }

    /// Decodes a CC0 `.sbmesh` asset `bytes` for `id` (`"ceramic_vase"`,
    /// `"brass_vase"`, `"alarm_clock"`, `"brass_lantern"`, `"scanned_chair"`)
    /// and replaces every matching room slot with the scanned model's LOD chain,
    /// catalog material and lowest-LOD physics collider.
    #[inline(never)]
    pub fn load_scanned_model(
        &mut self,
        id: &str,
        bytes: &[u8],
    ) -> Result<usize, std::string::String> {
        let model =
            Model::decode(bytes).map_err(|_| std::string::String::from("invalid .sbmesh model"))?;
        let upgraded = apply_scanned_model(
            &mut self.scene,
            &mut self.layout,
            &mut self.materials,
            id,
            &model,
        );
        self.bindings_json =
            simbiguity_render::format_texture_bindings_json(&self.scene.texture_bindings)
                .into_bytes();
        self.saved_surface_detail.clear();
        self.autofocus_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        Ok(upgraded)
    }

    /// Restyles lived-in per-vertex wear across all ten rooms (`age_years` in
    /// `0..=100`, `use_level` in `0..=1`) without rebuilding meshes or casting rays.
    #[inline(never)]
    pub fn set_lived_in(&mut self, age_years: f64, use_level: f64) {
        let age = if age_years.is_finite() {
            simbiguity_math::clamp_f64(age_years, 0.0, 100.0)
        } else {
            LivedIn::DEFAULT.age_years
        };
        let use_l = if use_level.is_finite() {
            simbiguity_math::clamp_f64(use_level, 0.0, 1.0)
        } else {
            LivedIn::DEFAULT.use_level
        };
        if let Some(geo) = self.layout.wear_geometry.as_ref() {
            restyle_scene_wear(
                &mut self.scene,
                geo,
                LivedIn {
                    age_years: age,
                    use_level: use_l,
                    environment: Environment::DryRoom,
                },
            );
            self.buf.invalidate_segments();
            self.scene_revision = self.scene_revision.wrapping_add(1);
        }
    }

    /// Pulls the camera's focus plane toward whatever visible surface lies
    /// under the player's crosshair (`dt == 0.0` snaps immediately).
    #[inline(never)]
    pub fn update_autofocus(&mut self, dt: f64) -> f64 {
        self.autofocus_dirty = false;
        if !self.autofocus {
            return self.scene.post.camera.lens.focus_m;
        }
        self.set_map_extras(false);
        let ray = Ray {
            origin: self.player.eye(),
            dir: self.player.forward(),
        };
        if let Some(dist) = self.scene.raycast_distance(&ray) {
            self.scene.post.camera.lens.autofocus_step(dist, dt, 6.0)
        } else {
            self.scene.post.camera.lens.focus_m
        }
    }

    /// Configures crosshair autofocus and lens aperture f-number (`f_number > 0`).
    pub fn set_autofocus(&mut self, enabled: bool, f_number: f64) {
        self.autofocus = enabled;
        if f_number.is_finite() && f_number > 0.0 {
            self.scene.post.camera.lens.f_number = float::clamp_f64(f_number, 1.2, 22.0);
        }
        if enabled {
            self.update_autofocus(0.0);
        }
    }

    /// Current camera focus plane distance in metres.
    pub fn focus_m(&self) -> f64 {
        self.scene.post.camera.lens.focus_m
    }

    /// Recomputes what the player can see for a viewport of `aspect`.
    #[inline(never)]
    pub fn update_visibility(&mut self, aspect: f64) {
        let frustum = view_frustum(&self.player.view_projection(aspect));
        self.visible = self
            .layout
            .level
            .visibility(&self.scene, self.player.eye(), &frustum);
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

    /// Culls and encodes one frame of the current view; returns its words.
    #[inline(never)]
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        let (w, h) = (width.max(1), height.max(1));
        self.size = (w, h);
        self.update_visibility(f64::from(w) / f64::from(h));
        let map = self.mode == ViewMode::Map;
        self.set_map_extras(map);
        let prev_dof = self.scene.post.camera.dof;
        let (eye, fov_y) = if map {
            self.scene.post.camera.dof = false;
            let keep = map_keep(&self.visible, &self.layout);
            encode_frame_culled(
                &self.scene,
                &self.map,
                w,
                h,
                &keep,
                &mut self.buf,
                &mut self.out,
            );
            self.scene.post.camera.dof = prev_dof;
            (self.map.eye(), self.map.fov_y())
        } else {
            if self.autofocus_dirty {
                self.update_autofocus(0.0);
            }
            self.scene.post.camera.frame_index = self.scene.post.camera.frame_index.wrapping_add(1);
            encode_frame_with_cells(
                &self.scene,
                &self.player,
                w,
                h,
                &self.layout.level,
                &self.visible,
                &mut self.buf,
                &mut self.out,
            );
            (self.player.eye(), self.player.fov_y())
        };
        self.texture_residency.step(
            &self.scene,
            eye,
            fov_y,
            h,
            &self.scene.texture_bindings,
            &self.texture_budget,
        );
        self.out.words()
    }

    /// Shows the map-only nodes (tiles, player marker, lit doorways) in
    /// the map view and hides them while walking.
    #[inline(never)]
    pub(crate) fn set_map_extras(&mut self, map: bool) {
        if !map && !self.map_extras_shown {
            return;
        }
        self.map_extras_shown = map;
        for &n in &self.layout.tiles {
            self.scene.node_mut(n).visible = map;
        }
        if map {
            let traversed: Vec<usize> = self.visible.visits.iter().filter_map(|v| v.via).collect();
            for d in &self.layout.doors {
                self.scene.node_mut(d.marker).visible = traversed.contains(&d.portal);
            }
        } else {
            for d in &self.layout.doors {
                self.scene.node_mut(d.marker).visible = false;
            }
        }
        let [dot, gaze] = self.layout.player;
        self.scene.node_mut(dot).visible = map;
        self.scene.node_mut(gaze).visible = map;
        if map {
            let eye = self.player.eye();
            let ahead = self.player.heading();
            self.scene.node_mut(dot).transform = Mat4::translation(Vec3::new(eye.x, 0.3, eye.z))
                * Mat4::scale(Vec3::new(3.0, 3.0, 3.0));
            let mid = Vec3::new(eye.x, 0.3, eye.z) + ahead * 0.6;
            let yaw = float::atan2(-ahead.x, -ahead.z);
            self.scene.node_mut(gaze).transform = Mat4::translation(mid)
                * Mat4::rotation(simbiguity_math::Quat::from_axis_angle(Vec3::Y, yaw))
                * Mat4::scale(Vec3::new(0.08, 0.08, 1.2));
        }
    }

    /// Enables or disables GPU-driven per-cell static segments and frustum culling.
    pub fn set_gpu_driven(&mut self, enabled: bool) {
        self.buf.set_gpu_driven(enabled);
    }

    /// Returns `true` when GPU-driven static segments are enabled.
    pub fn is_gpu_driven(&self) -> bool {
        self.buf.is_gpu_driven()
    }

    /// Invalidates all cached static segments so the next frame re-records them.
    pub fn invalidate_segments(&mut self) {
        self.buf.invalidate_segments();
    }

    /// Advances eye auto-exposure by `dt` seconds and returns the adapted EV₁₀₀.
    pub fn step_exposure(&mut self, dt: f64) -> f64 {
        if dt.is_finite() && dt > 0.0 {
            self.look
                .step_exposure(&mut self.scene, self.player.eye(), dt)
        } else {
            self.scene.ev100
        }
    }

    /// Current eye adaptation luminance, cd/m².
    pub fn adaptation_luminance(&self) -> f64 {
        self.look.adaptation_luminance()
    }

    /// Current active camera EV₁₀₀.
    pub fn ev100(&self) -> f64 {
        self.scene.ev100
    }

    /// Walks `forward` metres ahead and `strafe` metres right, stopping at
    /// walls and closed doors and sliding along them. Returns `true` if
    /// the player moved at all.
    #[inline(never)]
    pub fn walk(&mut self, forward: f64, strafe: f64) -> bool {
        let from = self.player.position;
        let to = self.player.step_target(forward, strafe);
        // Straight there; failing that, slide along the wall in x or z.
        for target in [
            to,
            Vec3::new(to.x, from.y, from.z),
            Vec3::new(from.x, from.y, to.z),
        ] {
            if (target - from).length() > 1e-9 && self.can_stand(from, target) {
                self.player.move_to(target);
                self.look
                    .step_exposure(&mut self.scene, self.player.eye(), 1.0 / 60.0);
                self.update_autofocus(1.0 / 60.0);
                return true;
            }
        }
        false
    }

    /// Can the player go straight from `from` to `to`? The way must be
    /// clear of walls, with [`BODY_RADIUS`] to spare in the direction of
    /// travel.
    pub fn can_stand(&self, from: Vec3, to: Vec3) -> bool {
        let Some(dir) = (to - from).normalize() else {
            return true;
        };
        let level = &self.layout.level;
        level.cell_at(to).is_some() && level.segment_clear(from, to + dir * BODY_RADIUS)
    }

    /// Puts the player at `(x, z)` facing `yaw_deg` (0 = toward −z,
    /// positive turns left) and tilted `pitch_deg`.
    pub fn set_pose(&mut self, x: f64, z: f64, yaw_deg: f64, pitch_deg: f64) {
        self.player.position = Vec3::new(x, self.player.position.y, z);
        self.player.yaw = yaw_deg.to_radians();
        self.player.pitch = 0.0;
        self.player.look(0.0, pitch_deg.to_radians());
        self.autofocus_dirty = true;
    }

    /// Opens (`true`) or closes door `i`; `false` if there is no such door.
    pub fn set_door(&mut self, i: usize, open: bool) -> bool {
        let Some(&door) = self.layout.doors.get(i) else {
            return false;
        };
        self.layout.level.portals[door.portal].open = open;
        self.scene.node_mut(door.leaf).visible = !open;
        self.autofocus_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    /// The numbers the page shows:
    /// `[rooms drawn, rooms, objects drawn, objects, doorways looked
    /// through, lights in the frame, lights, the player's room (1-based, 0
    /// = none), lights reaching it, doors closed, objects at reduced
    /// detail, objects with levels of detail, exposure EV100, adaptation
    /// luminance cd/m²]`.
    #[inline(never)]
    pub fn readouts(&self) -> [f64; HOUSE_READOUT_COUNT] {
        let v = &self.visible;
        let level = &self.layout.level;
        let room = level.cell_at(self.player.eye());
        let lights_here = room.map_or(0, |c| level.lights_in_cell(&self.scene, c));
        let scale = f64::from(self.size.1) / float::tan(self.player.fov_y * 0.5);
        let reduced = reduced_detail_count(
            &self.scene,
            &self.layout.lod_nodes,
            v,
            self.player.eye(),
            scale,
        );
        let world_objects = world_object_count(&self.scene, &self.layout);
        [
            v.cell_count() as f64,
            level.cells.len() as f64,
            v.node_count() as f64,
            world_objects as f64,
            v.portals_traversed() as f64,
            v.lights.len() as f64,
            self.scene.lights.len() as f64,
            room.map_or(0.0, |c| (c.0 + 1) as f64),
            lights_here as f64,
            level.portals.iter().filter(|p| !p.open).count() as f64,
            reduced as f64,
            self.layout.lod_nodes.len() as f64,
            self.scene.ev100,
            self.look.adaptation_luminance(),
        ]
    }
}

/// What the map (debug) view draws: what the player's camera kept, minus
/// the ceilings (so you can see in from above), plus the grey floor tiles
/// (so culled rooms still show), the player marker and the doorway
/// markers. Pure: `visible` is not changed.
pub fn map_keep(visible: &Visibility, layout: &HouseLayout) -> Visibility {
    let mut keep = visible.clone();
    let mut set = |n: NodeId, on: bool| {
        if let Some(k) = keep.nodes.get_mut(n.0) {
            *k = on;
        }
    };
    for &n in &layout.ceilings {
        set(n, false);
    }
    for &n in layout.tiles.iter().chain(layout.player.iter()) {
        set(n, true);
    }
    for d in &layout.doors {
        set(d.marker, true);
    }
    keep
}

/// How many of `lod_nodes` that survived culling are drawn with a simpler
/// mesh this frame, seen from `eye` with `scale` = viewport height ÷
/// tan(half the field of view) (see [`screen_pixels`]).
pub fn reduced_detail_count(
    scene: &Scene,
    lod_nodes: &[NodeId],
    visible: &Visibility,
    eye: Vec3,
    scale: f64,
) -> usize {
    lod_nodes
        .iter()
        .filter(|&&n| visible.nodes.get(n.0).copied().unwrap_or(false))
        .filter(|&&n| {
            let node = scene.node(n);
            node.mesh_for(screen_pixels(&scene.world_bounds(n), eye, scale)) != node.mesh
        })
        .count()
}

/// The house's real objects: every node except the map-only extras (floor
/// tiles, the player marker and gaze stick, and the doorway markers).
pub fn world_object_count(scene: &Scene, layout: &HouseLayout) -> usize {
    scene
        .nodes
        .len()
        .saturating_sub(layout.tiles.len() + layout.player.len() + layout.doors.len())
}

/// A live view and the readouts buffer `house_readouts` fills for it.
type Slot = (HouseView, [f64; HOUSE_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn fmt_u32(prefix: &str, mut n: u32) -> String {
    let mut out = String::from(prefix);
    if n == 0 {
        out.push('0');
        return out;
    }
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
    out
}

#[inline(never)]
fn lookup_slot(t: &mut [Option<Slot>], h: u32) -> Result<&mut Slot, i32> {
    (h as usize)
        .checked_sub(1)
        .and_then(|i| t.get_mut(i))
        .and_then(Option::as_mut)
        .ok_or_else(|| fail(ERR_HANDLE, fmt_u32("no house view with handle ", h)))
}

#[inline(never)]
pub(crate) fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut HouseView, &mut [f64; HOUSE_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| match lookup_slot(&mut t.borrow_mut(), h) {
        Ok((v, r)) => f(v, r),
        Err(e) => e,
    })
}

#[inline(never)]
pub(crate) fn with_fn(
    h: u32,
    f: fn(&mut HouseView, &mut [f64; HOUSE_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| match lookup_slot(&mut t.borrow_mut(), h) {
        Ok((v, r)) => f(v, r),
        Err(e) => e,
    })
}

#[inline(never)]
pub(crate) fn with_ptr_fn(
    h: u32,
    f: fn(&mut HouseView, &mut [f64; HOUSE_READOUT_COUNT]) -> *const (),
) -> *const () {
    VIEWS.with(|t| match lookup_slot(&mut t.borrow_mut(), h) {
        Ok((v, r)) => f(v, r),
        Err(_) => core::ptr::null(),
    })
}

/// Builds the house with [`DEFAULT_HOUSE_SEED`]; returns a handle (never `0`).
#[no_mangle]
pub extern "C" fn house_new() -> u32 {
    house_new_with_seed(DEFAULT_HOUSE_SEED as u32)
}

#[inline(never)]
pub(crate) fn insert_view(view: HouseView) -> u32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((view, [0.0; HOUSE_READOUT_COUNT])));
        t.len() as u32
    })
}

/// Builds the house furnished and dressed deterministically from `seed`;
/// returns a handle (never `0`).
#[no_mangle]
pub extern "C" fn house_new_with_seed(seed: u32) -> u32 {
    let s = if seed == 0 {
        DEFAULT_HOUSE_SEED
    } else {
        u64::from(seed)
    };
    insert_view(HouseView::with_seed(s))
}

/// Allocates `size` bytes in linear memory for JavaScript to pass `.sbmesh`
/// assets into [`house_load_scanned_model`]; release with [`house_mem_free`].
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn house_mem_alloc(size: u32) -> *mut u8 {
    let mut vec = Vec::with_capacity(size as usize);
    let ptr = vec.as_mut_ptr();
    core::mem::forget(vec);
    ptr
}

/// Releases a buffer allocated by [`house_mem_alloc`].
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn house_mem_free(ptr: *mut u8, size: u32) {
    unsafe {
        let _ = Vec::from_raw_parts(ptr, 0, size as usize);
    }
}

/// Decodes a CC0 `.sbmesh` buffer (`ptr`, `len` bytes) for asset kind
/// (`0` = `ceramic_vase`, `1` = `brass_vase`, `2` = `alarm_clock`,
/// `3` = `brass_lantern`, `4` = `scanned_chair`) and installs it into every
/// matching room placement with its LOD chain and catalog material. Returns
/// the number of upgraded placements, or a negative error code.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn house_load_scanned_model(h: u32, kind: u32, ptr: *const u8, len: u32) -> i32 {
    let id = match kind {
        0 => "ceramic_vase",
        1 => "brass_vase",
        2 => "alarm_clock",
        3 => "brass_lantern",
        4 => "scanned_chair",
        _ => return fail(ERR_INDEX, fmt_u32("unknown scanned model kind ", kind)),
    };
    if ptr.is_null() || len == 0 || len > (16 << 20) {
        return fail(
            ERR_INDEX,
            std::string::String::from("invalid .sbmesh buffer"),
        );
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    with_dyn(h, &mut |v, _| match v.load_scanned_model(id, bytes) {
        Ok(n) => n as i32,
        Err(msg) => fail(ERR_INDEX, msg),
    })
}

/// Frees a house view.
#[no_mangle]
pub extern "C" fn house_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, fmt_u32("no house view with handle ", h)),
        }
    })
}

#[inline(never)]
fn with_u32_2(h: u32, a: u32, b: u32, f: fn(&mut HouseView, u32, u32) -> i32) -> i32 {
    VIEWS.with(|t| match lookup_slot(&mut t.borrow_mut(), h) {
        Ok((v, _)) => f(v, a, b),
        Err(e) => e,
    })
}

#[inline(never)]
pub(crate) fn with_f64_2(h: u32, a: f64, b: f64, f: fn(&mut HouseView, f64, f64) -> i32) -> i32 {
    VIEWS.with(|t| match lookup_slot(&mut t.borrow_mut(), h) {
        Ok((v, _)) => f(v, a, b),
        Err(e) => e,
    })
}

/// Culls and encodes the current frame; returns its length in words.
#[no_mangle]
pub extern "C" fn house_encode(h: u32, width: u32, height: u32) -> i32 {
    with_u32_2(h, width, height, |v, w, hh| v.encode(w, hh).len() as i32)
}

/// Address of the frame [`house_encode`] wrote.
#[no_mangle]
pub extern "C" fn house_commands_ptr(h: u32) -> *const u32 {
    with_ptr_fn(h, |v, _| v.out.words().as_ptr().cast()).cast()
}

/// Turns the player by degrees (positive yaw = left, positive pitch = up).
#[no_mangle]
pub extern "C" fn house_look(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_f64_2(h, d_yaw_deg, d_pitch_deg, |v, dy, dp| {
        v.player.look(dy.to_radians(), dp.to_radians());
        v.update_autofocus(1.0 / 30.0);
        OK
    })
}

/// Walks the player; returns `1` if they moved, `0` if a wall stopped them.
#[no_mangle]
pub extern "C" fn house_walk(h: u32, forward: f64, strafe: f64) -> i32 {
    with_f64_2(h, forward, strafe, |v, f, s| i32::from(v.walk(f, s)))
}

/// Advances eye auto-exposure by `dt` seconds.
#[no_mangle]
pub extern "C" fn house_step_exposure(h: u32, dt: f64) -> i32 {
    with_f64_2(h, dt, 0.0, |v, dt, _| {
        v.step_exposure(dt);
        OK
    })
}

/// See [`HouseView::set_pose`].
#[no_mangle]
pub extern "C" fn house_set_pose(h: u32, x: f64, z: f64, yaw_deg: f64, pitch_deg: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.set_pose(x, z, yaw_deg, pitch_deg);
        OK
    })
}

/// Opens (`open != 0`) or closes door `i`.
#[no_mangle]
pub extern "C" fn house_set_door(h: u32, i: u32, open: i32) -> i32 {
    with_u32_2(h, i, open as u32, |v, i, open| {
        if v.set_door(i as usize, open != 0) {
            OK
        } else {
            fail(ERR_INDEX, fmt_u32("no door ", i))
        }
    })
}

/// Number of doors (one per doorway).
#[no_mangle]
pub extern "C" fn house_door_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.layout.doors.len() as i32)
}

/// `0` = walk view, `1` = map (debug) view.
#[no_mangle]
pub extern "C" fn house_set_view(h: u32, mode: u32) -> i32 {
    with_u32_2(h, mode, 0, |v, mode, _| {
        let next = if mode == 1 {
            ViewMode::Map
        } else {
            ViewMode::Walk
        };
        if v.mode != next {
            v.mode = next;
            v.scene_revision = v.scene_revision.wrapping_add(1);
        }
        OK
    })
}

/// Head-bob height in metres (`0` = off, the default).
#[no_mangle]
pub extern "C" fn house_set_head_bob(h: u32, metres: f64) -> i32 {
    with_f64_2(h, metres, 0.0, |v, metres, _| {
        v.player.head_bob = if metres.is_finite() {
            float::clamp_f64(metres, 0.0, 0.1)
        } else {
            0.0
        };
        OK
    })
}

/// Configures crosshair autofocus (`enabled != 0`) and lens aperture f-number.
#[no_mangle]
pub extern "C" fn house_set_autofocus(h: u32, enabled: u32, f_number: f64) -> i32 {
    with_f64_2(h, f64::from(enabled), f_number, |v, en, fn_| {
        v.set_autofocus(en != 0.0, fn_);
        OK
    })
}

/// Returns the current camera focus distance in metres (or `NaN` on invalid handle).
#[no_mangle]
pub extern "C" fn house_focus_m(h: u32) -> f64 {
    let mut focus = f64::NAN;
    with_dyn(h, &mut |v, _| {
        if v.autofocus_dirty {
            v.update_autofocus(0.0);
        }
        focus = v.focus_m();
        OK
    });
    focus
}

/// Fills the readouts buffer; returns [`HOUSE_READOUT_COUNT`].
#[no_mangle]
pub extern "C" fn house_readouts(h: u32) -> i32 {
    with_fn(h, |v, r| {
        *r = v.readouts();
        HOUSE_READOUT_COUNT as i32
    })
}

/// Address of the readouts [`house_readouts`] filled.
#[no_mangle]
pub extern "C" fn house_readouts_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |_, r| r.as_ptr().cast()).cast()
}

/// Byte length of the JSON progressive texture-binding list for the house scene.
#[no_mangle]
pub extern "C" fn house_texture_bindings_len(h: u32) -> i32 {
    with_fn(h, |v, _| v.bindings_json.len() as i32)
}

/// Pointer to UTF-8 JSON describing progressive scanned and 1024px procedural
/// texture upgrade bindings for the house scene.
#[no_mangle]
pub extern "C" fn house_texture_bindings_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| v.bindings_json.as_ptr().cast()).cast()
}

/// Enables (`enabled != 0`) or disables (`enabled == 0`) GPU-driven per-cell
/// static geometry segments and frustum culling on this house view.
#[no_mangle]
pub extern "C" fn house_set_gpu_driven(h: u32, enabled: u32) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.set_gpu_driven(enabled != 0);
        OK
    })
}

/// Invalidates all cached static segments on this house view so the next
/// encoded frame re-emits `BeginSegment .. EndSegment`.
#[no_mangle]
pub extern "C" fn house_invalidate_segments(h: u32) -> i32 {
    with_fn(h, |v, _| {
        v.invalidate_segments();
        OK
    })
}

/// Number of per-binding requested texture tiers from the house residency planner.
#[no_mangle]
pub extern "C" fn house_texture_needs_len(h: u32) -> i32 {
    with_fn(h, |v, _| v.texture_needs().len() as i32)
}

/// Pointer to the per-binding requested texture tier (`u32`) slice in binding order.
#[no_mangle]
pub extern "C" fn house_texture_needs_ptr(h: u32) -> *const u32 {
    with_ptr_fn(h, |v, _| v.texture_needs().as_ptr().cast()).cast()
}

/// Sets the house texture residency GPU memory budget (`(bytes_hi << 32) | bytes_lo`)
/// and texel byte multiplier (`bytes_per_texel_x4`: `4` = compressed, `16` = RGBA8 fallback).
#[no_mangle]
pub extern "C" fn house_set_texture_budget(
    h: u32,
    bytes_lo: u32,
    bytes_hi: u32,
    bytes_per_texel_x4: u32,
) -> i32 {
    let bytes = (u64::from(bytes_hi) << 32) | u64::from(bytes_lo);
    with_dyn(h, &mut |v, _| {
        v.set_texture_budget(bytes, bytes_per_texel_x4);
        OK
    })
}

/// Enables (`enabled != 0`) or disables (`enabled == 0`) fine detail maps,
/// stochastic anti-tiling, and macro variation across all house scene nodes.
#[no_mangle]
pub extern "C" fn house_set_surface_detail(h: u32, enabled: u32) -> i32 {
    with_u32_2(h, enabled, 0, |v, enabled, _| {
        simbiguity_render::set_scene_surface_detail(
            &mut v.scene.nodes,
            &mut v.saved_surface_detail,
            enabled != 0,
        );
        v.scene_revision = v.scene_revision.wrapping_add(1);
        OK
    })
}

/// The player's pose `[x, z, yaw°, pitch°]` into the readouts buffer;
/// returns 4.
#[no_mangle]
pub extern "C" fn house_pose(h: u32) -> i32 {
    with_fn(h, |v, r| {
        let p = &v.player;
        r[0] = p.position.x;
        r[1] = p.position.z;
        r[2] = p.yaw.to_degrees();
        r[3] = p.pitch.to_degrees();
        4
    })
}

#[inline(never)]
fn mesh_slice(h: u32, i: u32, kind: u8) -> (*const (), i32) {
    let mut ptr = core::ptr::null();
    let len = with_dyn(h, &mut |v, _| {
        let Some(m) = v.scene.meshes.get(i as usize) else {
            return fail(ERR_INDEX, fmt_u32("no mesh ", i));
        };
        match kind {
            0 => {
                ptr = m.vertices.as_ptr().cast();
                m.vertices.len() as i32
            }
            1 => {
                ptr = m.indices.as_ptr().cast();
                m.indices.len() as i32
            }
            2 => {
                ptr = m.surface.as_ptr().cast();
                m.surface.len() as i32
            }
            _ => {
                let s = v.scene.mesh_wear(MeshId(i));
                if !s.is_empty() {
                    ptr = s.as_ptr().cast();
                }
                s.len() as i32
            }
        }
    });
    (ptr, len)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn house_mesh_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s interleaved vertices.
#[no_mangle]
pub extern "C" fn house_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    mesh_slice(h, i, 0).0.cast()
}

/// Number of `f32`s at [`house_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn house_mesh_vertices_len(h: u32, i: u32) -> i32 {
    mesh_slice(h, i, 0).1
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn house_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    mesh_slice(h, i, 1).0.cast()
}

/// Number of indices at [`house_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn house_mesh_indices_len(h: u32, i: u32) -> i32 {
    mesh_slice(h, i, 1).1
}

/// Address of mesh `i`'s interleaved UV + tangent surface floats.
#[no_mangle]
pub extern "C" fn house_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    mesh_slice(h, i, 2).0.cast()
}

/// Number of `f32`s at [`house_mesh_surface_ptr`] (`0` if the mesh has no UVs).
#[no_mangle]
pub extern "C" fn house_mesh_surface_len(h: u32, i: u32) -> i32 {
    mesh_slice(h, i, 2).1
}

/// Address of mesh `i`'s packed RGBA8 per-vertex lived-in wear bytes.
#[no_mangle]
pub extern "C" fn house_mesh_wear_ptr(h: u32, i: u32) -> *const u8 {
    mesh_slice(h, i, 3).0.cast()
}

/// Byte count at [`house_mesh_wear_ptr`] (`4 * vertex_count`, or `0` when absent).
#[no_mangle]
pub extern "C" fn house_mesh_wear_len(h: u32, i: u32) -> i32 {
    mesh_slice(h, i, 3).1
}

/// Updates house-wide lived-in wear (`age_years` in `0..=100`, `use_level` in `0..=1`).
#[no_mangle]
pub extern "C" fn house_set_lived_in(h: u32, age_years: f64, use_level: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.set_lived_in(age_years, use_level);
        OK
    })
}

#[inline(never)]
fn tex_info(h: u32, i: u32, kind: u8) -> (*const u8, i32) {
    let mut ptr = core::ptr::null();
    let val = with_dyn(h, &mut |v, _| {
        let Some(t) = v.scene.textures.get(i as usize) else {
            return fail(ERR_INDEX, fmt_u32("no texture ", i));
        };
        match kind {
            0 => t.width as i32,
            1 => t.height as i32,
            2 => i32::from(t.srgb),
            _ => {
                ptr = t.pixels.as_ptr();
                t.pixels.len() as i32
            }
        }
    });
    (ptr, val)
}

/// Number of procedural textures registered on the house scene.
#[no_mangle]
pub extern "C" fn house_texture_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.scene.textures.len() as i32)
}

/// Width of texture `i` in texels.
#[no_mangle]
pub extern "C" fn house_texture_width(h: u32, i: u32) -> i32 {
    tex_info(h, i, 0).1
}

/// Height of texture `i` in texels.
#[no_mangle]
pub extern "C" fn house_texture_height(h: u32, i: u32) -> i32 {
    tex_info(h, i, 1).1
}

/// `1` if texture `i` is sRGB-encoded colour, `0` for linear data maps.
#[no_mangle]
pub extern "C" fn house_texture_srgb(h: u32, i: u32) -> i32 {
    tex_info(h, i, 2).1
}

/// Address of texture `i`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn house_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    tex_info(h, i, 3).0
}

/// Byte length at [`house_texture_pixels_ptr`].
#[no_mangle]
pub extern "C" fn house_texture_pixels_len(h: u32, i: u32) -> i32 {
    tex_info(h, i, 3).1
}

pub use crate::house_acoustic::{house_acoustic_layout_len, house_acoustic_layout_ptr};
pub use crate::house_trace::{
    house_trace_scene_pack, house_trace_scene_pack_len, house_trace_scene_pack_ptr,
    house_trace_scene_refit,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house_scene::{room_bounds, room_centre, COLUMNS, ROOM, ROWS};
    use crate::status::last_error;
    use simbiguity_render::{Aabb, Command, Mesh, Program, Texture};

    fn with(
        h: u32,
        mut f: impl FnMut(&mut HouseView, &mut [f64; HOUSE_READOUT_COUNT]) -> i32,
    ) -> i32 {
        with_dyn(h, &mut f)
    }

    fn with_texture(h: u32, i: u32, f: fn(&Texture) -> i32) -> i32 {
        with_dyn(h, &mut |v, _| match v.scene.textures.get(i as usize) {
            Some(tex) => f(tex),
            None => fail(ERR_INDEX, fmt_u32("no texture ", i)),
        })
    }

    /// The readouts slots, by name, so tests read like the page.
    const ROOMS_DRAWN: usize = 0;
    const ROOMS: usize = 1;
    const LIGHTS_IN_FRAME: usize = 5;
    const LIGHTS: usize = 6;
    const ROOM_NUMBER: usize = 7;
    const DOORS_CLOSED: usize = 9;

    /// A tiny seeded random number generator (a 64-bit linear congruential
    /// generator with Knuth's MMIX constants): the same seed always gives
    /// the same views, so the test is repeatable.
    struct Lcg(u64);

    impl Lcg {
        /// A number in `[0, 1)`.
        fn unit(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    fn strictly_inside(b: &Aabb, p: Vec3, margin: f64) -> bool {
        p.x > b.min.x + margin
            && p.x < b.max.x - margin
            && p.y > b.min.y + margin
            && p.y < b.max.y - margin
            && p.z > b.min.z + margin
            && p.z < b.max.z - margin
    }

    fn draws(words: &[u32]) -> usize {
        CommandBuffer::decode(words)
            .unwrap_or_default()
            .iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count()
    }

    fn main_pass_draws(words: &[u32]) -> usize {
        let mut depth_pass = false;
        let mut count = 0;
        for c in CommandBuffer::decode(words).unwrap_or_default() {
            match c {
                Command::SetProgram(p) => depth_pass = p == Program::Depth,
                Command::DrawIndexed { .. } if !depth_pass => count += 1,
                _ => {}
            }
        }
        count
    }

    /// The acceptance test for portal culling. Portal culling is a shortcut:
    /// it never traces a single line of sight, it only narrows frustums
    /// through doorways. So we check it against the slow, obvious answer.
    /// From 1,000 random spots and gazes in the house, with random doors
    /// shut, every object whose centre is on screen AND joined to the eye
    /// by a straight line through open doorways (no wall in between) must
    /// be on the draw list. Culling may draw extra; it may never miss one.
    /// One view in four stands in or right beside a doorway, where the
    /// opening is nearer than the camera's near plane: the hardest case.
    #[test]
    fn portal_culling_matches_brute_force_visibility() {
        let mut v = HouseView::new();
        let mut rng = Lcg(2026);
        let aspect = 16.0 / 9.0;
        let (mut missed, mut checked) = (0, 0);
        for view in 0..1000 {
            for i in 0..v.layout.doors.len() {
                v.set_door(i, rng.unit() > 0.3);
            }
            let (x, z) = if view % 4 == 0 {
                // In a doorway: up to 20 cm either side of its plane and
                // 30 cm either side of its middle.
                let d = (rng.unit() * v.layout.doors.len() as f64) as usize % v.layout.doors.len();
                let poly = &v.layout.level.portals[v.layout.doors[d].portal].polygon;
                let mid = (poly[0] + poly[2]) * 0.5;
                let (across, along) = ((rng.unit() - 0.5) * 0.4, (rng.unit() - 0.5) * 0.6);
                if poly[0].x == poly[1].x {
                    (mid.x + across, mid.z + along)
                } else {
                    (mid.x + along, mid.z + across)
                }
            } else {
                let c = (rng.unit() * COLUMNS as f64) as usize % COLUMNS;
                let r = (rng.unit() * ROWS as f64) as usize % ROWS;
                let b = room_bounds(c, r);
                let span = ROOM - 2.0 * BODY_RADIUS;
                (
                    b.min.x + BODY_RADIUS + rng.unit() * span,
                    b.min.z + BODY_RADIUS + rng.unit() * span,
                )
            };
            v.set_pose(x, z, rng.unit() * 360.0 - 180.0, rng.unit() * 120.0 - 60.0);
            v.update_visibility(aspect);
            let eye = v.player.eye();
            let frustum = view_frustum(&v.player.view_projection(aspect));
            let level = &v.layout.level;
            for (i, node) in v.scene.nodes.iter().enumerate() {
                let bb = v.scene.world_bounds(NodeId(i));
                let centre = (bb.min + bb.max) * 0.5;
                // Objects standing in a room; walls and floors sit on a
                // room's edge and have no single room to stand in.
                let in_a_room = level
                    .cells
                    .iter()
                    .any(|cell| strictly_inside(&cell.bounds, centre, 0.01));
                if !node.visible || !in_a_room {
                    continue;
                }
                if frustum.contains_point(centre) && level.segment_clear(eye, centre) {
                    checked += 1;
                    if !v.visible.nodes[i] {
                        missed += 1;
                    }
                }
            }
        }
        assert!(checked > 1000, "only {checked} visible objects checked");
        assert_eq!(missed, 0, "missed {missed} of {checked} visible objects");
    }

    /// Advances the scripted house pacing pose: closes door 0 one-third in,
    /// re-opens it two-thirds in, and turns the camera smoothly every frame.
    fn step_house_pacing_pose(v: &mut HouseView, frame: usize, frames: usize) {
        if frame == frames / 3 {
            assert!(v.set_door(0, false));
        } else if frame == (2 * frames) / 3 {
            assert!(v.set_door(0, true));
        }
        v.player.look(0.03, 0.0);
    }

    /// Advisory budget: measures raw per-frame CPU stepping (slow look-around
    /// and doorway visibility toggles) plus 1440p (`2560 × 1440`) frame
    /// encoding for the ten-room house over 120 frames with one warm-up frame,
    /// asserting raw p99 ≤ 10.0 ms and raw max ≤ 10.0 ms (reporting median
    /// too) with no averaging across passes. GPU execution time is not
    /// measured here.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn ten_room_house_cpu_step_and_encode_pacing() {
        const BUDGET_MS: f64 = 10.0;
        const FRAMES: usize = 120;
        let mut v = HouseView::new();
        // One warm-up frame before recording raw per-frame CPU pacing.
        let _ = v.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_house_pacing_pose(&mut v, frame, FRAMES);
            let words = v.encode(2560, 1440);
            assert!(!words.is_empty());
        });
        std::println!(
            "{}",
            stats.summary("ten_room_house_cpu_step_and_encode_pacing")
        );
        if cfg!(not(coverage)) {
            stats
                .check_budget(BUDGET_MS, true, "ten_room_house_cpu_step_and_encode_pacing")
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Advisory plan acceptance value (`realistic_house_frame_time <= 16.7 ms`):
    /// measures raw per-frame CPU stepping (slow look-around, doorway toggles,
    /// and dynamic resolution governor stepping) plus 1440p frame encoding for
    /// the realistic-look ten-room house (with shadows, auto-placed portal
    /// probes, and screen-space GI) over 120 frames with one warm-up frame,
    /// asserting raw p99 ≤ 16.7 ms and raw max ≤ 16.7 ms (reporting median
    /// too) with no averaging across passes. GPU execution time is not
    /// measured here.
    /// Calibrated for the reference machine; run in the serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn realistic_house_cpu_step_and_encode_pacing() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut v = HouseView::new();
        let mut gov = simbiguity_render::RenderScaleGovernor::default();
        // One warm-up frame before recording raw per-frame CPU pacing.
        let _ = v.encode(2560, 1440);

        let mut prev_ms = 1.0;
        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_house_pacing_pose(&mut v, frame, FRAMES);
            let scale = gov.scale();
            let w = ((2560.0 * scale) as u32).max(1);
            let h = ((1440.0 * scale) as u32).max(1);
            let t0 = std::time::Instant::now();
            let words = v.encode(w, h);
            assert!(!words.is_empty());
            prev_ms = t0.elapsed().as_secs_f64() * 1000.0;
            gov.step(prev_ms, Some(prev_ms), None);
        });
        std::println!(
            "{}",
            stats.summary("realistic_house_cpu_step_and_encode_pacing")
        );
        if cfg!(not(coverage)) {
            stats
                .check_budget(
                    BUDGET_MS,
                    true,
                    "realistic_house_cpu_step_and_encode_pacing",
                )
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Advisory plan acceptance value (`house_frame_p99_with_clutter <= 16.7 ms`):
    /// measures raw per-frame CPU stepping and 1440p frame encoding for the
    /// fully furnished and dressed ten-room house (with procedural furniture,
    /// deterministic clutter, distance LOD chains, shadows, and portal culling)
    /// over 120 frames with one warm-up frame, asserting raw p99 ≤ 16.7 ms and
    /// raw max ≤ 16.7 ms. Calibrated for the reference machine; run in the
    /// serial real-time group.
    #[test]
    #[ignore = "realtime_budget"]
    fn house_frame_p99_with_clutter() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut v = HouseView::with_seed(DEFAULT_HOUSE_SEED);
        assert!(v.layout.scanned_slots.len() >= 10);
        // Verify deterministic room dressing (`simbiguity-props`) and screen-size
        // LOD selection (`simbiguity-render::cull`) are active on the house scene.
        let parlour_check =
            simbiguity_props::dress::dress_room(&simbiguity_props::dress::RoomDressingSpec {
                room_use: simbiguity_props::dress::RoomUse::Parlour,
                density: 0.70,
                seed: DEFAULT_HOUSE_SEED,
                surfaces: std::vec![simbiguity_props::dress::PlacementSurface::table_top(
                    Vec3::new(0.0, 0.75, 0.0),
                    1.2,
                    0.7,
                    0.0,
                )],
                keep_out: std::vec::Vec::new(),
                allow_scanned: true,
                lit_candles: false,
            });
        assert!(!parlour_check.items.is_empty());
        assert!(!v.layout.lod_nodes.is_empty());
        let first_lod = v.scene.node(v.layout.lod_nodes[0]);
        let thresholds: std::vec::Vec<f64> = first_lod.lod.iter().map(|l| l.below_pixels).collect();
        let lod_choice = simbiguity_render::cull::select_lod_chain(
            &thresholds,
            4.0,
            simbiguity_render::cull::DEFAULT_LOD_FADE_BAND,
        );
        assert!(lod_choice.primary > 0);
        // One warm-up frame before recording raw per-frame CPU pacing.
        let _ = v.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
            step_house_pacing_pose(&mut v, frame, FRAMES);
            let words = v.encode(2560, 1440);
            assert!(!words.is_empty());
        });
        std::println!("{}", stats.summary("house_frame_p99_with_clutter"));
        if cfg!(not(coverage)) {
            stats
                .check_budget(BUDGET_MS, true, "house_frame_p99_with_clutter")
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Seeded house bridge construction (`house_new_with_seed`), linear-memory
    /// staging (`house_mem_alloc` / `house_mem_free`), and `.sbmesh` asset
    /// upload (`house_load_scanned_model`) upgrade matching slots and reject
    /// invalid kinds or empty buffers cleanly.
    #[test]
    fn bridge_seeded_house_and_scanned_model_upload() {
        let h_default = house_new_with_seed(0);
        let h_202 = house_new_with_seed(202);
        assert_ne!(h_default, 0);
        assert_ne!(h_202, 0);

        let tri = simbiguity_geometry::TriMesh::cuboid(Vec3::new(0.2, 0.2, 0.2));
        let mesh = Mesh::from_trimesh(&tri);
        let sbmesh = Model {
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
            collider: Some(tri),
            catalog_materials: std::vec![std::string::String::from("porcelain")],
        }
        .encode();

        let len = sbmesh.len() as u32;
        let ptr = house_mem_alloc(len);
        assert!(!ptr.is_null());
        unsafe {
            core::ptr::copy_nonoverlapping(sbmesh.as_ptr(), ptr, sbmesh.len());
        }
        // Kind 4 = scanned_chair (guaranteed placed in every furnished room).
        let upgraded = house_load_scanned_model(h_202, 4, ptr, len);
        assert!(
            upgraded > 0,
            "expected >= 1 scanned_chair upgrade, got {upgraded}"
        );
        assert_eq!(house_load_scanned_model(h_202, 99, ptr, len), ERR_INDEX);
        assert_eq!(
            house_load_scanned_model(h_202, 0, core::ptr::null(), 0),
            ERR_INDEX
        );
        house_mem_free(ptr, len);

        assert_eq!(house_free(h_default), OK);
        assert_eq!(house_free(h_202), OK);
    }

    /// The player starts in room 1 looking down the front row of doorways:
    /// the page shows ten rooms, ten lamps, no doors closed, and fewer
    /// rooms drawn than exist.
    #[test]
    fn the_walk_starts_in_room_one_looking_down_the_row() {
        let v = HouseView::new();
        let r = v.readouts();
        assert_eq!(r[ROOMS], 10.0);
        assert_eq!(r[LIGHTS], 10.0);
        assert_eq!(r[ROOM_NUMBER], 1.0);
        assert_eq!(r[DOORS_CLOSED], 0.0);
        assert!(r[ROOMS_DRAWN] >= 2.0 && r[ROOMS_DRAWN] < 10.0);
        assert!(r[LIGHTS_IN_FRAME] <= 8.0);
    }

    /// Closing the door ahead (room 1 → room 2) cuts the view down to the
    /// player's own room: the side door to room 6 is outside the camera's
    /// field of view, so it opens onto nothing either.
    #[test]
    fn closing_the_door_ahead_leaves_one_room_drawn() {
        let mut v = HouseView::new();
        assert!(v.set_door(0, false));
        v.update_visibility(16.0 / 10.0);
        let r = v.readouts();
        assert_eq!(r[ROOMS_DRAWN], 1.0);
        assert_eq!(r[DOORS_CLOSED], 1.0);
    }

    /// A closed door is solid: its leaf is shown while closed, hidden while
    /// open, and a door that does not exist is refused.
    #[test]
    fn doors_show_their_leaf_only_when_closed() {
        let mut v = HouseView::new();
        let leaf = v.layout.doors[0].leaf;
        assert!(!v.scene.node(leaf).visible);
        v.set_door(0, false);
        assert!(v.scene.node(leaf).visible);
        v.set_door(0, true);
        assert!(!v.scene.node(leaf).visible);
        assert!(!v.set_door(99, false));
    }

    /// The collision rule on its own. The body reaches 0.25 m past the eye
    /// in the direction of travel. From room 1's centre (2, −2), stepping
    /// toward the doorway (which spans z = −2.45 to −1.55 in the wall at
    /// x = 4) is clear even 0.2 m from the wall, because the body pokes into
    /// the doorway, not the wall. Stepping to (3.8, −3), beside the doorway,
    /// would push the body into solid wall, so it is refused. Leaving the
    /// house is refused too, and standing still is always allowed.
    #[test]
    fn can_stand_keeps_the_body_clear_of_walls() {
        let v = HouseView::new();
        let from = Vec3::new(2.0, 1.6, -2.0);
        assert!(v.can_stand(from, Vec3::new(3.7, 1.6, -2.0)));
        assert!(v.can_stand(from, Vec3::new(3.8, 1.6, -2.0)));
        assert!(!v.can_stand(from, Vec3::new(3.8, 1.6, -3.0)));
        assert!(!v.can_stand(from, Vec3::new(2.0, 1.6, 1.0)));
        assert!(v.can_stand(from, from));
    }

    /// Walking straight at a wall goes nowhere: the step would leave the
    /// body (0.25 m around the eye) inside the wall, so it is refused.
    #[test]
    fn a_wall_stops_the_walk() {
        let mut v = HouseView::new();
        let c = room_centre(0, 0);
        v.set_pose(c.x, c.z, 180.0, 0.0); // facing +z, the outside wall
        let before = v.player.position;
        assert!(!v.walk(5.0, 0.0));
        assert_eq!(v.player.position, before);
    }

    /// An open doorway lets you through to the next room; the same step
    /// with the door closed is blocked.
    #[test]
    fn an_open_doorway_lets_you_through() {
        let mut v = HouseView::new();
        v.set_pose(3.5, -2.0, -90.0, 0.0); // facing +x, at room 1's door
        assert!(v.walk(1.0, 0.0));
        assert_eq!(v.readouts()[ROOM_NUMBER], 2.0);

        let mut shut = HouseView::new();
        shut.set_door(0, false);
        shut.set_pose(3.5, -2.0, -90.0, 0.0);
        assert!(!shut.walk(1.0, 0.0));
    }

    /// Walking diagonally into a wall slides along it: the part of the step
    /// along the wall still happens, as in most first-person games.
    #[test]
    fn walking_into_a_wall_at_an_angle_slides_along_it() {
        let mut v = HouseView::new();
        let c = room_centre(0, 0);
        // Just short of the outside wall (z = 0), facing +z, stepping
        // forward-and-right (right is −x when facing +z).
        v.set_pose(c.x, -0.4, 180.0, 0.0);
        assert!(v.walk(0.5, 0.5));
        assert_eq!(v.player.position.z, -0.4);
        assert!((v.player.position.x - (c.x - 0.5)).abs() < 1e-9);
    }

    /// The map view draws what the player's camera kept, but takes the
    /// ceilings away (to see in from above) and adds the grey floor tiles,
    /// the player marker and the doorway markers. The player's own culling
    /// result is left untouched.
    #[test]
    fn map_keep_lifts_the_ceilings_and_adds_the_map_extras() {
        let v = HouseView::new();
        let keep = map_keep(&v.visible, &v.layout);
        let ceiling = v.layout.ceilings[0];
        assert!(v.visible.nodes[ceiling.0]);
        assert!(!keep.nodes[ceiling.0]);
        for &n in v.layout.tiles.iter().chain(v.layout.player.iter()) {
            assert!(keep.nodes[n.0]);
            assert!(!v.visible.nodes[n.0]);
        }
        assert!(v.layout.doors.iter().all(|d| keep.nodes[d.marker.0]));
    }

    /// Level of detail is by size on screen. Scale the screen up hugely and
    /// every ball is drawn in full; scale it down to almost nothing and
    /// every ball still on the draw list uses a simpler mesh.
    #[test]
    fn reduced_detail_count_follows_screen_size() {
        let v = HouseView::new();
        let eye = v.player.eye();
        let lod = &v.layout.lod_nodes;
        let drawn = lod.iter().filter(|n| v.visible.nodes[n.0]).count();
        assert!(drawn > 0);
        assert_eq!(reduced_detail_count(&v.scene, lod, &v.visible, eye, 1e9), 0);
        assert_eq!(
            reduced_detail_count(&v.scene, lod, &v.visible, eye, 1e-3),
            drawn
        );
    }

    /// The page counts real objects only: ten tiles, the two player-marker
    /// pieces and the eleven doorway markers belong to the map, not the house.
    #[test]
    fn world_object_count_leaves_out_map_extras() {
        let v = HouseView::new();
        assert_eq!(
            world_object_count(&v.scene, &v.layout),
            v.scene.nodes.len() - 10 - 2 - 11
        );
    }

    /// The whole bridge, as the page drives it: build a house, draw a
    /// frame, read the pose back, free it. Every frame starts with a
    /// viewport and draws something.
    #[test]
    fn bridge_round_trip() {
        let h = house_new();
        assert_ne!(h, 0);
        assert!(house_mesh_count(h) > 0);
        assert!(house_mesh_vertices_len(h, 0) > 0);
        assert!(house_mesh_indices_len(h, 0) > 0);
        assert_eq!(house_door_count(h), 11);
        let len = house_encode(h, 640, 400);
        assert!(len > 0);
        let words = unsafe { core::slice::from_raw_parts(house_commands_ptr(h), len as usize) };
        assert!(draws(words) > 0);
        assert_eq!(house_set_pose(h, 6.0, -2.0, 45.0, 10.0), OK);
        assert_eq!(house_pose(h), 4);
        let r = unsafe { core::slice::from_raw_parts(house_readouts_ptr(h), 4) };
        assert!((r[0] - 6.0).abs() < 1e-9 && (r[1] + 2.0).abs() < 1e-9);
        assert!((r[2] - 45.0).abs() < 1e-9 && (r[3] - 10.0).abs() < 1e-9);
        assert_eq!(house_readouts(h), HOUSE_READOUT_COUNT as i32);
        assert_eq!(house_step_exposure(h, 0.1), OK);
        assert_eq!(house_free(h), OK);
        assert_eq!(house_step_exposure(h, 0.1), ERR_HANDLE);
    }

    /// The map view adds the floor tiles and markers, so it issues more
    /// main-pass draws than the walk view from the same spot (lifting the
    /// ceilings reduces shadow-depth draws, while adding the tiles, player
    /// marker, and doorway markers increases main-pass draws).
    #[test]
    fn map_view_draws_the_map_extras() {
        let h = house_new();
        assert!(house_encode(h, 640, 400) > 0);
        let walk_draws = with(h, |v, _| main_pass_draws(v.out.words()) as i32);
        assert_eq!(house_set_view(h, 1), OK);
        assert!(house_encode(h, 640, 400) > 0);
        let map_draws = with(h, |v, _| main_pass_draws(v.out.words()) as i32);
        assert!(
            map_draws > walk_draws,
            "map_draws ({map_draws}) should exceed walk_draws ({walk_draws})"
        );
        house_free(h);
    }

    /// A freed or never-issued handle is refused with ERR_HANDLE and a
    /// readable message, never a crash.
    #[test]
    fn bad_handles_are_refused() {
        assert_eq!(house_encode(0, 640, 400), ERR_HANDLE);
        assert!(last_error().contains("handle 0"));
        let h = house_new();
        assert_eq!(house_step_exposure(h, 0.1), OK);
        assert_eq!(house_free(h), OK);
        assert_eq!(house_step_exposure(h, 0.1), ERR_HANDLE);
        assert_eq!(house_free(h), ERR_HANDLE);
        assert_eq!(house_walk(h, 1.0, 0.0), ERR_HANDLE);
        assert!(house_commands_ptr(h).is_null());
    }

    /// Asking for a door or mesh that does not exist is ERR_INDEX.
    #[test]
    fn bad_indices_are_refused() {
        let h = house_new();
        assert_eq!(house_set_door(h, 99, 0), ERR_INDEX);
        assert!(last_error().contains("no door 99"));
        assert_eq!(house_mesh_indices_len(h, 9999), ERR_INDEX);
        assert!(house_mesh_vertices_ptr(h, 9999).is_null());
        house_free(h);
    }

    /// The page uploads each mesh's triangles by reading `house_mesh_indices_len`
    /// numbers starting at `house_mesh_indices_ptr`. Read that way, every
    /// mesh's indices are exactly the ones the scene holds, come in whole
    /// triangles (three corners each), and only name vertices that exist
    /// (fewer than vertex floats / 6), since an index past the end would
    /// make the GPU draw garbage. A missing mesh or a freed house gives a
    /// null pointer, so the page never reads someone else's memory.
    #[test]
    fn mesh_indices_read_through_the_pointer_match_the_scene() {
        let h = house_new();
        let expected: Vec<Vec<u32>> = VIEWS.with(|t| {
            t.borrow()[h as usize - 1]
                .as_ref()
                .map(|(v, _)| v.scene.meshes.iter().map(|m| m.indices.clone()).collect())
                .unwrap_or_default()
        });
        let count = house_mesh_count(h);
        assert_eq!(count as usize, expected.len());
        for (i, want) in expected.iter().enumerate() {
            let i = i as u32;
            let len = house_mesh_indices_len(h, i) as usize;
            assert_eq!(len % 3, 0, "three corners per triangle");
            // SAFETY: the house is alive and unchanged while we read, and
            // the pointer and length describe the same mesh.
            let got = unsafe { core::slice::from_raw_parts(house_mesh_indices_ptr(h, i), len) };
            assert_eq!(got, want.as_slice());
            let vertices = house_mesh_vertices_len(h, i) as u32 / 6;
            assert!(got.iter().all(|&k| k < vertices));
        }
        assert!(house_mesh_indices_ptr(h, count as u32).is_null());
        assert!(last_error().contains(&std::format!("no mesh {count}")));
        house_free(h);
        assert!(house_mesh_indices_ptr(h, 0).is_null());
        assert_eq!(house_mesh_indices_len(h, 0), ERR_HANDLE);
    }

    /// Through the bridge, turning is in degrees: 90° left from the start
    /// (facing +x) faces −z. A 1 m walk from room 1's centre that way
    /// heads through the cross doorway, and the bridge reports `1`, moved.
    #[test]
    fn bridge_look_and_walk() {
        let h = house_new();
        let c = room_centre(0, 0);
        house_set_pose(h, c.x, c.z, -90.0, 0.0);
        assert_eq!(house_look(h, 90.0, 0.0), OK);
        assert_eq!(
            with(h, |v, _| (v.player.yaw.to_degrees().round()) as i32),
            0
        );
        assert_eq!(house_walk(h, 1.0, 0.0), 1);
        house_pose(h);
        let r = unsafe { core::slice::from_raw_parts(house_readouts_ptr(h), 2) };
        assert!((r[1] - (c.z - 1.0)).abs() < 1e-9);
        house_free(h);
    }

    /// Head-bob is a comfort setting: it is capped at 10 cm, and nonsense
    /// (NaN) turns it off rather than flinging the camera.
    #[test]
    fn head_bob_is_clamped() {
        let h = house_new();
        house_set_head_bob(h, 5.0);
        assert_eq!(with(h, |v, _| (v.player.head_bob * 100.0) as i32), 10);
        house_set_head_bob(h, f64::NAN);
        assert_eq!(with(h, |v, _| (v.player.head_bob * 100.0) as i32), 0);
        house_free(h);
    }

    /// Crosshair autofocus updates the house camera's aperture and pulls
    /// `focus_m` onto the surface ahead of the walker; closing the doorway
    /// ahead pulls focus closer to the closed door leaf.
    #[test]
    fn autofocus_tracks_crosshair_depth_and_exposes_focus_m() {
        let mut view = HouseView::new();
        view.set_autofocus(true, 1.8);
        let direct_focus = view.update_autofocus(0.0);
        assert!(
            direct_focus.is_finite() && direct_focus > 0.5,
            "direct autofocus: {direct_focus}"
        );
        view.set_autofocus(false, 8.0);
        assert!(!view.autofocus);

        let h = house_new();
        assert_eq!(house_set_autofocus(h, 1, 1.8), OK);
        assert!(house_encode(h, 320, 200) > 0);
        let open_focus = house_focus_m(h);
        assert!(
            open_focus.is_finite() && open_focus > 0.5,
            "open: {open_focus}"
        );

        assert_eq!(house_set_door(h, 0, 0), OK);
        assert!(house_encode(h, 320, 200) > 0);
        let closed_focus = house_focus_m(h);
        assert!(
            closed_focus.is_finite() && closed_focus < open_focus,
            "closing door should pull focus closer: {closed_focus} vs {open_focus}"
        );

        assert_eq!(house_step_exposure(h, 0.1), OK);
        assert_eq!(house_free(h), OK);
        assert_eq!(house_step_exposure(h, 0.1), ERR_HANDLE);
        assert!(house_focus_m(h).is_nan());
    }

    /// House mesh surface and texture C ABI exports (plus `with_texture`)
    /// expose valid dimensions and non-null pointers for live handles, and
    /// return error codes / null pointers for out-of-range indices or freed
    /// handles.
    #[test]
    fn house_surface_and_texture_exports_and_fallbacks() {
        let h = house_new();
        assert_ne!(h, 0);

        let mc = house_mesh_count(h);
        assert!(mc > 0);
        for i in 0..mc as u32 {
            assert!(house_mesh_surface_len(h, i) >= 0);
            assert!(!house_mesh_surface_ptr(h, i).is_null());
        }
        let oob_m = mc as u32;
        assert_eq!(house_mesh_surface_len(h, oob_m), ERR_INDEX);
        assert!(house_mesh_surface_ptr(h, oob_m).is_null());

        let tc = house_texture_count(h);
        assert!(tc > 0);
        for i in 0..tc as u32 {
            let w = house_texture_width(h, i);
            let ht = house_texture_height(h, i);
            let srgb = house_texture_srgb(h, i);
            let plen = house_texture_pixels_len(h, i);
            assert!(w > 0 && ht > 0);
            assert!(srgb == 0 || srgb == 1);
            assert_eq!(plen, w * ht * 4);
            assert!(!house_texture_pixels_ptr(h, i).is_null());
        }
        assert_eq!(
            with_texture(h, 0, |t| t.width as i32),
            house_texture_width(h, 0)
        );
        let oob_t = tc as u32;
        assert_eq!(with_texture(h, oob_t, |t| t.width as i32), ERR_INDEX);
        assert_eq!(house_texture_width(h, oob_t), ERR_INDEX);
        assert_eq!(house_texture_height(h, oob_t), ERR_INDEX);
        assert_eq!(house_texture_srgb(h, oob_t), ERR_INDEX);
        assert_eq!(house_texture_pixels_len(h, oob_t), ERR_INDEX);
        assert!(house_texture_pixels_ptr(h, oob_t).is_null());

        let blen = house_texture_bindings_len(h);
        assert!(blen > 10, "expected non-empty house texture bindings JSON");
        let bptr = house_texture_bindings_ptr(h);
        assert!(!bptr.is_null());
        let bjson = unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(bptr, blen as usize))
                .expect("valid utf8 bindings JSON")
        };
        assert!(bjson.contains("\"scanned\":\"plaster\""));
        assert!(bjson.contains("\"scanned\":\"wood-floor\""));
        assert!(bjson.contains("\"maxTier\":2048"));
        assert!(house_encode(h, 1280, 900) > 2);
        let nlen = house_texture_needs_len(h);
        assert!(nlen > 0, "expected non-empty house texture needs array");
        let nptr = house_texture_needs_ptr(h);
        assert!(!nptr.is_null());
        let hneeds = unsafe { core::slice::from_raw_parts(nptr, nlen as usize) };
        assert!(hneeds.iter().any(|&t| t >= 64));
        assert_eq!(house_set_texture_budget(h, 16 * 1024 * 1024, 0, 4), OK);
        assert_eq!(house_set_surface_detail(h, 0), OK);
        assert_eq!(house_set_surface_detail(h, 1), OK);

        assert_eq!(house_step_exposure(h, 0.1), OK);
        assert_eq!(house_free(h), OK);
        assert_eq!(house_texture_needs_len(h), ERR_HANDLE);
        assert!(house_texture_needs_ptr(h).is_null());
        assert_eq!(
            house_set_texture_budget(h, 16 * 1024 * 1024, 0, 4),
            ERR_HANDLE
        );
        assert_eq!(house_set_surface_detail(h, 0), ERR_HANDLE);
        assert_eq!(house_step_exposure(h, 0.1), ERR_HANDLE);
        assert_eq!(house_mesh_surface_len(h, 0), ERR_HANDLE);
        assert!(house_mesh_surface_ptr(h, 0).is_null());
        assert_eq!(house_texture_count(h), ERR_HANDLE);
        assert_eq!(with_texture(h, 0, |t| t.width as i32), ERR_HANDLE);
        assert_eq!(house_texture_width(h, 0), ERR_HANDLE);
        assert_eq!(house_texture_height(h, 0), ERR_HANDLE);
        assert_eq!(house_texture_srgb(h, 0), ERR_HANDLE);
        assert_eq!(house_texture_pixels_len(h, 0), ERR_HANDLE);
        assert!(house_texture_pixels_ptr(h, 0).is_null());
    }

    /// `HouseView::load_scanned_model` decodes a valid `.sbmesh` asset, upgrades
    /// matching room slots directly, and rejects corrupt bytes.
    #[test]
    fn house_view_load_scanned_model_direct_api() {
        let mut view = HouseView::with_seed(202);
        let tri = simbiguity_geometry::TriMesh::cuboid(Vec3::new(0.25, 0.25, 0.25));
        let mesh = Mesh::from_trimesh(&tri);
        let bytes = Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: mesh.clone(),
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 32.0,
                error_m: 0.002,
                parts: std::vec![simbiguity_render::Part {
                    mesh,
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: Some(tri),
            catalog_materials: std::vec![std::string::String::from("porcelain")],
        }
        .encode();
        let upgraded = view
            .load_scanned_model("scanned_chair", &bytes)
            .expect("valid .sbmesh must install");
        assert!(upgraded > 0, "expected >= 1 scanned_chair upgrade");
        assert!(view
            .load_scanned_model("scanned_chair", b"not-sbmesh")
            .is_err());
    }

    /// Required acceptance test (`gpu_driven_off_stream_is_bit_identical`,
    /// tolerance 0): with `gpu_driven` disabled on `HouseView`, the encoded
    /// frame command stream matches a baseline view word-for-word (0 diff), and
    /// `house_set_gpu_driven` / `house_invalidate_segments` FFI exports work.
    #[test]
    fn gpu_driven_off_stream_is_bit_identical() {
        let mut baseline = HouseView::with_seed(DEFAULT_HOUSE_SEED);
        let mut toggled = HouseView::with_seed(DEFAULT_HOUSE_SEED);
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
        assert_eq!(
            diff_words, 0,
            "House gpu_driven=false must be bit-identical"
        );

        let h = house_new_with_seed(DEFAULT_HOUSE_SEED as u32);
        assert!(h > 0);
        assert_eq!(house_set_gpu_driven(h, 1), OK);
        let cold = house_encode(h, 640, 400);
        let warm = house_encode(h, 640, 400);
        assert!(
            warm < cold,
            "House warm replay frame must be smaller than cold record"
        );
        assert_eq!(house_invalidate_segments(h), OK);
        let rerecord = house_encode(h, 640, 400);
        assert!(
            rerecord > warm,
            "house_invalidate_segments must force re-record"
        );
        assert_eq!(house_free(h), OK);
        assert_eq!(house_set_gpu_driven(h, 1), ERR_HANDLE);
        assert_eq!(house_invalidate_segments(h), ERR_HANDLE);
    }

    /// Exercises `house_mesh_wear_ptr`, `house_mesh_wear_len`, `house_set_lived_in`,
    /// `house_acoustic_layout_len`, and `house_acoustic_layout_ptr` on a live handle
    /// and verifies handle-error behavior after free.
    #[test]
    fn house_wear_and_acoustic_layout_exports_work() {
        let h = house_new();
        assert_ne!(h, 0);
        assert_eq!(house_set_lived_in(h, 25.0, 0.7), OK);
        let mc = house_mesh_count(h);
        assert!(mc > 0);
        let mut saw_wear = false;
        for i in 0..mc as u32 {
            let len = house_mesh_wear_len(h, i);
            let ptr = house_mesh_wear_ptr(h, i);
            if len > 0 {
                assert!(!ptr.is_null());
                saw_wear = true;
            }
        }
        assert!(
            saw_wear,
            "expected at least one mesh with lived-in wear bytes"
        );
        let layout_len = crate::house_acoustic::house_acoustic_layout_len(h);
        assert!(layout_len > 0);
        assert!(!crate::house_acoustic::house_acoustic_layout_ptr(h).is_null());
        assert_eq!(house_free(h), OK);
        assert_eq!(house_set_lived_in(h, 10.0, 0.5), ERR_HANDLE);
        assert_eq!(
            crate::house_acoustic::house_acoustic_layout_len(h),
            ERR_HANDLE
        );
        assert!(crate::house_acoustic::house_acoustic_layout_ptr(h).is_null());
    }

    /// Target acceptance test (`house_one_room_walk_replay_fraction >= 0.9`):
    /// while walking and looking around inside Room 1 of the House, at least
    /// 90% of steady frames replay every visible cell segment without
    /// re-recording.
    #[test]
    fn house_one_room_walk_replay_fraction() {
        let mut v = HouseView::with_seed(DEFAULT_HOUSE_SEED);
        v.set_gpu_driven(true);
        // Close room 1's doorway so we stay cleanly inside one room while walking & turning.
        v.set_door(0, false);
        let c = room_centre(0, 0);
        v.set_pose(c.x, c.z, -90.0, 0.0);
        // Warmup frame records room 1's cell segment.
        let _ = v.encode(640, 400);

        const FRAMES: usize = 30;
        let mut full_replay_frames = 0usize;
        for f in 0..FRAMES {
            let phase = (f as f64 / FRAMES as f64) * core::f64::consts::TAU;
            let x = c.x + 0.35 * phase.sin();
            let z = c.z + 0.35 * phase.cos();
            let yaw = -90.0 + 25.0 * phase.sin();
            v.set_pose(x, z, yaw, 0.0);
            let words = v.encode(640, 400);
            let cmds = simbiguity_render::CommandBuffer::decode(words).unwrap();
            let begins = cmds
                .iter()
                .filter(|c| matches!(c, simbiguity_render::Command::BeginSegment { .. }))
                .count();
            let replays = cmds
                .iter()
                .filter(|c| matches!(c, simbiguity_render::Command::ReplaySegment { .. }))
                .count();
            if begins == 0 && replays > 0 {
                full_replay_frames += 1;
            }
        }
        let fraction = full_replay_frames as f64 / FRAMES as f64;
        std::println!(
            "house_one_room_walk_replay_fraction: {:.3} ({full_replay_frames}/{FRAMES})",
            fraction
        );
        assert!(
            fraction >= 0.9,
            "expected house one-room walk replay fraction >= 0.9, got {fraction:.3}"
        );
    }

    fn fnv1a64_words(words: &[u32]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &w in words {
            for b in w.to_le_bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
        hash
    }

    /// Required acceptance test (`house_first_frame_unchanged_from_golden`,
    /// tolerance 0): the first encoded 640x400 command buffer for seed 0 is
    /// bit-identical (0 differing words, XOR == 0) to the pre-change golden.
    #[test]
    fn house_first_frame_unchanged_from_golden() {
        const GOLDEN_HASH: u64 = 0x47cd_7b2a_83c9_029f;
        const GOLDEN_LEN: usize = 686_795;
        let mut view = HouseView::with_seed(0);
        let words = view.encode(640, 400);
        let got_hash = fnv1a64_words(words);
        assert_eq!(
            words.len(),
            GOLDEN_LEN,
            "first-frame word count changed for seed 0: got len={}, hash=0x{got_hash:016x}",
            words.len()
        );
        assert_eq!(
            got_hash ^ GOLDEN_HASH,
            0,
            "first-frame hash drifted for seed 0: got 0x{got_hash:016x}, expected 0x{GOLDEN_HASH:016x}"
        );
    }

    /// Advisory acceptance test (`house_view_build_and_first_encode_cost`,
    /// <= 50% of baseline): measures `HouseView::with_seed_lazy_probes(0)` plus
    /// first `encode(640, 400)` (WebGPU RT GI boot path) interleaved against
    /// eager `HouseView::with_seed(0)` + `encode(640, 400)` (`<= 0.50x`) and
    /// also verifies bounded ratio against `reference_work_loop`.
    #[test]
    #[ignore = "same_run_ratio"]
    fn house_view_build_and_first_encode_cost() {
        const MAX_PERCENT_OF_BASELINE: f64 = 50.0;
        const MAX_LAZY_VS_EAGER_RATIO: f64 = MAX_PERCENT_OF_BASELINE / 100.0;
        const REF_ITERS: u32 = 10_000_000;
        const MAX_REF_RATIO: f64 = 8.0;

        let lazy_vs_eager = simbiguity_core::timing::measure_interleaved_ratio(
            3,
            || {
                let mut v = HouseView::with_seed_lazy_probes(0);
                let len = v.encode(640, 400).len();
                assert!(len > 0);
                let _ = core::hint::black_box(len);
            },
            || {
                let mut v = HouseView::with_seed(0);
                let len = v.encode(640, 400).len();
                assert!(len > 0);
                let _ = core::hint::black_box(len);
            },
        );
        let percent_of_baseline = lazy_vs_eager.median_ratio * 100.0;
        std::println!(
            "house_view_build_and_first_encode_cost (lazy/eager): {:.1}% (median={:.3}x, lazy {:.3} ms vs eager {:.3} ms, range {:.3}x..{:.3}x)",
            percent_of_baseline,
            lazy_vs_eager.median_ratio,
            lazy_vs_eager.median_subject_ms,
            lazy_vs_eager.median_reference_ms,
            lazy_vs_eager.min_ratio,
            lazy_vs_eager.max_ratio,
        );
        if cfg!(not(coverage)) {
            assert!(
                percent_of_baseline <= MAX_PERCENT_OF_BASELINE,
                "house_view_build_and_first_encode_cost: {percent_of_baseline:.1}% > {MAX_PERCENT_OF_BASELINE:.1}%"
            );
        }
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &lazy_vs_eager,
            MAX_LAZY_VS_EAGER_RATIO,
            cfg!(not(coverage)),
            "house_view_build_and_first_encode_cost (lazy vs eager <= 50%)",
        ) {
            panic!("{msg}");
        }

        let vs_ref = simbiguity_core::timing::measure_interleaved_ratio(
            3,
            || {
                let mut v = HouseView::with_seed_lazy_probes(0);
                let len = v.encode(640, 400).len();
                assert!(len > 0);
                let _ = core::hint::black_box(len);
            },
            || {
                let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
            },
        );
        std::println!(
            "house_view_build_and_first_encode_cost (lazy/ref): median={:.3}x (lazy {:.3} ms vs ref {:.3} ms, range {:.3}x..{:.3}x)",
            vs_ref.median_ratio,
            vs_ref.median_subject_ms,
            vs_ref.median_reference_ms,
            vs_ref.min_ratio,
            vs_ref.max_ratio,
        );
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &vs_ref,
            MAX_REF_RATIO,
            cfg!(not(coverage)),
            "house_view_build_and_first_encode_cost (vs reference_work_loop)",
        ) {
            panic!("{msg}");
        }
    }
}
