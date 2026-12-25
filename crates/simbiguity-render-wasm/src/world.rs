//! The unified walkable world bridge (`render_world_*`): step out of a
//! furnished prop-kit cottage onto the 4 km clipmap landscape under one live
//! `simbiguity-sky` sun, with exterior portals, single-eye auto-exposure, and
//! deterministic staged streaming load.

use std::vec::Vec;

use simbiguity_core::Fingerprint;
use simbiguity_geometry::TriMesh;
use simbiguity_math::float::{atan2, floor};
use simbiguity_math::Vec3;
use simbiguity_physics::{CharacterController, CharacterInput, CharacterSettings, MeshCollider};
use simbiguity_render::portals::view_frustum;
use simbiguity_render::{
    encode_frame_culled, AutoExposure, CommandBuffer, FirstPersonCamera, FrameBuf, Heightfield,
    MaterialCache, Model, Scene, Visibility,
};

use crate::landscape_fields::LandscapeSimFields;
use crate::landscape_rocks::{build_local_colliders_with_rocks, install_scanned_rock};
use crate::landscape_scene::{compute_sky_lighting, SkyLighting};
pub(crate) use crate::world_exports::{estimate_scene_luminance, fingerprint_with};
pub use crate::world_exports::{
    render_world_commands_ptr, render_world_encode, render_world_free, render_world_load_rock,
    render_world_look, render_world_mesh_count, render_world_mesh_indices_len,
    render_world_mesh_indices_ptr, render_world_mesh_surface_len, render_world_mesh_surface_ptr,
    render_world_mesh_vertices_len, render_world_mesh_vertices_ptr, render_world_new,
    render_world_readouts, render_world_readouts_ptr, render_world_set_door, render_world_set_hour,
    render_world_set_place, render_world_set_pose, render_world_step, render_world_stream_step,
    render_world_texture_count, render_world_texture_height, render_world_texture_pixels_len,
    render_world_texture_pixels_ptr, render_world_texture_srgb, render_world_texture_width,
    WorldPlace,
};
use crate::world_scene::{
    apply_world_lighting, build_world_core, refresh_cottage_probes, CottageHandles, SitePad,
    WorldHeightfield, COTTAGE_SIZE, WORLD_TURBIDITY,
};
use crate::world_stream::{StreamStage, WorldStream};

/// Number of `f64` slots returned by [`render_world_readouts`].
pub const WORLD_READOUT_COUNT: usize = 20;

/// Fixed simulation substep for character walking and eye adaptation (60 Hz).
const FIXED_SUBSTEP_DT: f64 = 1.0 / 60.0;

/// Natural walking speed inside the cottage and out on the hillside, m/s.
const WORLD_WALK_SPEED: f64 = 1.4;

/// Live state for one walkable world instance.
pub struct WorldView {
    /// Assembled cottage + 4 km landscape scene.
    pub scene: Scene,
    /// Portal graph with exterior portals on the cottage doorway and windows.
    pub level: simbiguity_render::Level,
    materials: MaterialCache,
    /// Flattened site pad over the procedural hills.
    pub pad: SitePad,
    fields: Option<LandscapeSimFields>,
    cottage: CottageHandles,
    rock_colliders: [Option<TriMesh>; 2],
    colliders: Vec<MeshCollider>,
    collider_center: (f64, f64),
    /// First-person walking character controller (`1.4 m/s`).
    pub character: CharacterController,
    /// First-person camera coupled to [`Self::character`].
    pub camera: FirstPersonCamera,
    /// Single eye auto-exposure shared across indoors and outdoors.
    pub exposure: AutoExposure,
    /// Active single-sun sky lighting.
    pub lighting: SkyLighting,
    /// Staged streaming state machine.
    pub stream: WorldStream,
    hour: f64,
    door_open: bool,
    ibl_version: u64,
    substep_accum: f64,
    last_vis: Visibility,
    buf: FrameBuf,
    cmds: CommandBuffer,
    readouts: [f64; WORLD_READOUT_COUNT],
}

impl WorldView {
    /// Constructs the world at `Core` stage (ready for frame 0 immediately).
    #[inline(never)]
    pub fn new(seed: u32, hour: f64) -> WorldView {
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = std::time::Instant::now();

        let clamped_hour = if hour.is_finite() {
            hour.clamp(0.0, 23.99)
        } else {
            12.0
        };
        let core = build_world_core(u64::from(seed), clamped_hour, WORLD_TURBIDITY);
        let pad_y = core.pad.pad_y;

        let rock_colliders = [None, None];
        let mut colliders =
            build_local_colliders_with_rocks(&core.pad, 0.0, 0.0, &core.scene, &rock_colliders);
        colliders.extend(core.cottage.static_colliders.iter().cloned());

        let settings = CharacterSettings {
            walk_speed: WORLD_WALK_SPEED,
            ..CharacterSettings::default()
        };
        let start_pos = Vec3::new(0.0, pad_y + 0.02, 1.55);
        let character =
            CharacterController::new(start_pos, settings).unwrap_or(CharacterController {
                position: start_pos,
                velocity: Vec3::ZERO,
                grounded: true,
                ground: None,
                settings,
            });
        let camera = FirstPersonCamera {
            position: character.eye(),
            yaw: 0.0,
            pitch: -0.10,
            fov_y: 62f64.to_radians(),
            near: 0.12,
            far: 9_000.0,
            ..FirstPersonCamera::default()
        };

        let indoor_lum = estimate_scene_luminance(true, &core.lighting, true);
        let exposure = AutoExposure::adapted_to(indoor_lum);

        #[cfg(not(target_arch = "wasm32"))]
        let core_ms = t0.elapsed().as_secs_f64() * 1000.0;
        #[cfg(target_arch = "wasm32")]
        let core_ms = 0.0;

        let mut view = WorldView {
            scene: core.scene,
            level: core.level,
            materials: core.materials,
            pad: core.pad,
            fields: None,
            cottage: core.cottage,
            rock_colliders,
            colliders,
            collider_center: (0.0, 0.0),
            character,
            camera,
            exposure,
            lighting: core.lighting,
            stream: WorldStream::new(u64::from(seed), core_ms),
            hour: clamped_hour,
            door_open: true,
            ibl_version: 1,
            substep_accum: 0.0,
            last_vis: Visibility::default(),
            buf: FrameBuf::with_shadow_cache(),
            cmds: CommandBuffer::new(),
            readouts: [0.0; WORLD_READOUT_COUNT],
        };
        view.scene.ev100 = view.exposure.ev100();
        view.sync_terrain_and_origin();
        view.update_readouts();
        view
    }

    /// Advances staged streaming up to `budget_ms` and returns the new stage.
    pub fn stream_step(&mut self, budget_ms: f64) -> StreamStage {
        let cam_xz = (self.character.position.x, self.character.position.z);
        let stage = self.stream.step(
            &mut self.scene,
            &self.pad,
            &mut self.fields,
            &mut self.colliders,
            &mut self.collider_center,
            &self.cottage.static_colliders,
            self.cottage.door_closed_collider.as_ref(),
            self.door_open,
            &self.rock_colliders,
            cam_xz,
            &mut self.buf,
            budget_ms,
        );
        self.update_readouts();
        stage
    }

    /// Steps walking motion and eye adaptation using fixed `1/60 s` substeps.
    #[inline(never)]
    pub fn step(&mut self, forward: f64, strafe: f64, dt: f64) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        if dt <= 0.0 {
            return;
        }
        let fwd = if forward.is_finite() {
            forward.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let strf = if strafe.is_finite() {
            strafe.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        self.substep_accum += dt;
        while self.substep_accum >= FIXED_SUBSTEP_DT - 1e-9 {
            self.substep_accum = (self.substep_accum - FIXED_SUBSTEP_DT).max(0.0);
            self.step_fixed(fwd, strf, FIXED_SUBSTEP_DT);
        }
        self.sync_terrain_and_origin();
    }

    #[inline(never)]
    fn step_fixed(&mut self, forward: f64, strafe: f64, dt: f64) {
        let (cx, cz) = self.collider_center;
        let dx = self.character.position.x - cx;
        let dz = self.character.position.z - cz;
        if dx * dx + dz * dz > 16.0 {
            self.rebuild_colliders_at(self.character.position.x, self.character.position.z);
        }
        let input = CharacterInput::from_yaw(forward, strafe, self.camera.yaw);
        if !self.colliders.is_empty() {
            let _ = self.character.step(&input, &self.colliders, dt);
        }
        let min_y = self
            .pad
            .height_at(self.character.position.x, self.character.position.z);
        if self.character.position.y < min_y - 0.05 {
            self.character.position.y = min_y + 0.01;
            self.character.velocity.y = 0.0;
            self.character.grounded = true;
        }
        self.camera.position = self.character.eye();

        let inside = self.level.cell_at(self.camera.eye()).is_some();
        let target_lum = estimate_scene_luminance(inside, &self.lighting, self.door_open);
        self.scene.ev100 = self.exposure.step_luminance(target_lum, dt);
    }

    /// Turns the camera by `(d_yaw, d_pitch)` radians.
    pub fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        if d_yaw.is_finite() && d_pitch.is_finite() {
            self.camera.look(d_yaw, d_pitch);
        }
    }

    /// Moves the single live sun to solar `hour` (`0..24`), updating both
    /// indoor probes and outdoor daylight/sky/atmosphere together.
    #[inline(never)]
    pub fn set_hour(&mut self, hour: f64) {
        if !hour.is_finite() {
            return;
        }
        self.hour = hour.clamp(0.0, 23.99);
        self.lighting = compute_sky_lighting(self.hour, WORLD_TURBIDITY);
        self.ibl_version = self.ibl_version.wrapping_add(1);
        apply_world_lighting(&mut self.scene, &self.pad, &self.lighting, self.ibl_version);
        refresh_cottage_probes(&mut self.scene, &mut self.cottage.gi_scene, &self.lighting);
        let inside = self.level.cell_at(self.camera.eye()).is_some();
        let lum = estimate_scene_luminance(inside, &self.lighting, self.door_open);
        self.exposure = AutoExposure::adapted_to(lum);
        self.scene.ev100 = self.exposure.ev100();
    }

    /// Opens (`open == true`) or shuts (`open == false`) the cottage front door,
    /// toggling its exterior portal, door leaf transform and doorway collider.
    #[inline(never)]
    pub fn set_door(&mut self, open: bool) {
        if self.door_open == open {
            return;
        }
        self.door_open = open;
        if let Some(p) = self.level.portals.get_mut(self.cottage.door_portal) {
            p.open = open;
        }
        let tf = if open {
            self.cottage.door_open_tf
        } else {
            self.cottage.door_closed_tf
        };
        for &nid in &self.cottage.door_leaf_nodes {
            if let Some(node) = self.scene.nodes.get_mut(nid.0) {
                node.transform = tf;
            }
        }
        self.rebuild_colliders_at(self.character.position.x, self.character.position.z);
    }

    /// Jumps to a named showcase place (`#inside`, `#doorway`, `#hillside`, `#look-back`).
    #[inline(never)]
    pub fn set_place(&mut self, place: WorldPlace) {
        let pad_y = self.pad.pad_y;
        let hz = COTTAGE_SIZE.z * 0.5;
        match place {
            WorldPlace::Inside => {
                self.place_walker(0.0, 1.55, 0.0, -0.10, true);
            }
            WorldPlace::Doorway => {
                // Start on the threshold with indoor adaptation so stepping out
                // briefly over-exposes outdoors, then adapts smoothly.
                self.place_walker(0.0, -hz - 0.08, 0.0, -0.06, true);
            }
            WorldPlace::Hillside => {
                self.place_walker(0.0, -14.0, 0.0, -0.08, false);
            }
            WorldPlace::LookBack => {
                let (x, z) = (-7.5, -15.5);
                let gy = self.pad.height_at(x, z);
                let dx = 0.0 - x;
                let dz = 0.0 - z;
                let dy = (pad_y + 1.4) - (gy + 1.6);
                let yaw = atan2(-dx, -dz);
                let horiz = simbiguity_math::float::sqrt(dx * dx + dz * dz).max(1e-6);
                let pitch = atan2(dy, horiz);
                self.place_walker(x, z, yaw, pitch, false);
            }
        }
    }

    /// Positions the walker at `(x, z)` facing `(yaw_deg, pitch_deg)`.
    #[inline(never)]
    pub fn set_pose(&mut self, x: f64, z: f64, yaw_deg: f64, pitch_deg: f64) {
        if !(x.is_finite() && z.is_finite() && yaw_deg.is_finite() && pitch_deg.is_finite()) {
            return;
        }
        let cx = x.clamp(-1900.0, 1900.0);
        let cz = z.clamp(-1900.0, 1900.0);
        let inside = self
            .level
            .cell_at(Vec3::new(cx, self.pad.height_at(cx, cz) + 1.6, cz))
            .is_some();
        self.place_walker(
            cx,
            cz,
            yaw_deg.to_radians(),
            pitch_deg.clamp(-80.0, 80.0).to_radians(),
            inside,
        );
    }

    #[inline(never)]
    fn place_walker(&mut self, x: f64, z: f64, yaw: f64, pitch: f64, adapt_indoor: bool) {
        let gy = self.pad.height_at(x, z);
        self.character.position = Vec3::new(x, gy + 0.02, z);
        self.character.velocity = Vec3::ZERO;
        self.character.grounded = true;
        self.camera.position = self.character.eye();
        self.camera.yaw = yaw;
        self.camera.pitch = pitch;
        self.substep_accum = 0.0;
        self.rebuild_colliders_at(x, z);
        let lum = estimate_scene_luminance(adapt_indoor, &self.lighting, self.door_open);
        self.exposure = AutoExposure::adapted_to(lum);
        self.scene.ev100 = self.exposure.ev100();
        self.sync_terrain_and_origin();
        self.update_readouts();
    }

    /// Upgrades rock species `slot` (`0` = granite, `1` = slate) with a decoded `.sbmesh`.
    pub fn load_rock(&mut self, slot: usize, bytes: &[u8]) -> Result<(), std::string::String> {
        if slot >= 2 {
            return Err(std::string::String::from("rock slot must be 0 or 1"));
        }
        let model = Model::decode(bytes).map_err(|e| e.message())?;
        let col = install_scanned_rock(&mut self.scene, &mut self.materials, slot, &model);
        self.rock_colliders[slot] = col;
        self.rebuild_colliders_at(self.character.position.x, self.character.position.z);
        Ok(())
    }

    #[inline(never)]
    fn rebuild_colliders_at(&mut self, x: f64, z: f64) {
        let hf = WorldHeightfield {
            pad: &self.pad,
            fields: self.fields.as_ref(),
        };
        let mut rebuilt =
            build_local_colliders_with_rocks(&hf, x, z, &self.scene, &self.rock_colliders);
        rebuilt.extend(self.cottage.static_colliders.iter().cloned());
        if !self.door_open {
            if let Some(dc) = self.cottage.door_closed_collider.as_ref() {
                rebuilt.push(dc.clone());
            }
        }
        self.colliders = rebuilt;
        self.collider_center = (x, z);
    }

    fn sync_terrain_and_origin(&mut self) {
        let eye = self.camera.eye();
        self.scene.floating_origin = Vec3::new(floor(eye.x), 0.0, floor(eye.z));
        if let Some(t) = self.scene.terrain.as_mut() {
            let hf = WorldHeightfield {
                pad: &self.pad,
                fields: self.fields.as_ref(),
            };
            t.clipmap.update_layered(eye.x, eye.z, &hf);
        }
    }

    /// Culls via exterior portals, updates `Terrain::visible`, encodes one
    /// frame into the command buffer, and refreshes readouts.
    #[inline(never)]
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        self.sync_terrain_and_origin();
        let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
        let view = view_frustum(&self.camera.view_projection(aspect));
        let vis = self.level.visibility(&self.scene, self.camera.eye(), &view);
        if let Some(t) = self.scene.terrain.as_mut() {
            t.visible = vis.outside;
        }
        self.scene.ev100 = self.exposure.ev100();
        encode_frame_culled(
            &self.scene,
            &self.camera,
            width,
            height,
            &vis,
            &mut self.buf,
            &mut self.cmds,
        );
        self.last_vis = vis;
        self.update_readouts();
        self.cmds.words().len()
    }

    /// Returns the latest encoded command words.
    pub fn command_words(&self) -> &[u32] {
        self.cmds.words()
    }

    /// Returns a canonical 64-bit FNV-1a fingerprint of deterministic world
    /// state and the last encoded frame (excluding wall-clock stage timings).
    #[inline(never)]
    pub fn fingerprint(&self) -> u64 {
        let mut fp = Fingerprint::new();
        fp.f64s(&[
            self.camera.position.x,
            self.camera.position.y,
            self.camera.position.z,
            self.camera.yaw,
            self.camera.pitch,
            self.hour,
            self.exposure.ev100(),
            self.exposure.adaptation_luminance(),
        ])
        .u32(u32::from(self.door_open) | ((self.stream.stage() as u32) << 1))
        .usize(self.scene.nodes.len())
        .usize(self.scene.lights.len())
        .usize(self.last_vis.cell_count())
        .usize(self.last_vis.node_count())
        .u32(u32::from(self.last_vis.outside));
        for set in &self.scene.instance_sets {
            fp.usize(set.transforms.len());
        }
        if let Some(t) = self.scene.terrain.as_ref() {
            fp.usize(t.clipmap.active_levels);
            for &w in t.clipmap.atlas_words().iter().step_by(64) {
                fp.u32(w);
            }
        }
        for &w in self.cmds.words() {
            fp.u32(w);
        }
        fp.finish()
    }

    /// Refreshes the cached readouts array from current world state.
    #[inline(never)]
    pub(crate) fn update_readouts(&mut self) {
        let eye = self.camera.eye();
        let inside = self.level.cell_at(eye).is_some();
        let outside_seen = self.last_vis.outside;
        let clipmap_verts = if outside_seen {
            self.scene
                .terrain
                .as_ref()
                .map_or(0, |t| t.drawn_vertex_count())
        } else {
            0
        };
        let stats = self.buf.last_instance_stats;
        let rocks_visible = stats.lod0 + stats.lod_coarse + stats.impostors;
        self.readouts = [
            eye.x,
            eye.y,
            eye.z,
            if inside { 1.0 } else { 0.0 },
            self.last_vis.cell_count() as f64,
            if outside_seen { 1.0 } else { 0.0 },
            self.last_vis.node_count() as f64,
            clipmap_verts as f64,
            self.exposure.ev100(),
            self.exposure.adaptation_luminance(),
            self.stream.stage() as u32 as f64,
            self.stream.progress_pct(),
            self.hour,
            if self.door_open { 1.0 } else { 0.0 },
            self.stream.stage_ms[0],
            self.stream.stage_ms[1],
            self.stream.stage_ms[2],
            self.stream.stage_ms[3],
            self.stream.stage_ms[4],
            f64::from(rocks_visible),
        ];
    }

    /// Current readouts slice (refreshed by [`Self::encode`] or [`Self::update_readouts`]).
    pub(crate) fn readouts_slice(&self) -> &[f64] {
        &self.readouts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::landscape_scene::ActiveHeightfield;
    use crate::status::{ERR_HANDLE, ERR_INDEX, OK};
    use crate::world_scene::{build_world_core, SITE_PAD_APRON_M, SITE_PAD_BLEND_M};
    use simbiguity_render::{LightSource, ProceduralTerrain};

    /// Verifies that `build_world_core`'s `SitePad` stays flat within 1 mm
    /// across the cottage footprint and its 2 m apron, and reports pad path
    /// weighting in samples.
    #[test]
    fn site_pad_is_flat_under_cottage_footprint() {
        let core = build_world_core(1, 12.0, WORLD_TURBIDITY);
        let pad = &core.pad;
        let half_x = pad.half_x + SITE_PAD_APRON_M;
        let half_z = pad.half_z + SITE_PAD_APRON_M;
        let mut max_dev = 0.0_f64;
        for ix in -20..=20 {
            let x = (f64::from(ix) / 20.0) * half_x;
            for iz in -20..=20 {
                let z = (f64::from(iz) / 20.0) * half_z;
                if pad.distance_from_footprint(x, z) <= SITE_PAD_APRON_M {
                    assert_eq!(pad.blend_factor(x, z), 0.0);
                    let dev = (pad.height_at(x, z) - pad.pad_y).abs();
                    max_dev = max_dev.max(dev);
                }
            }
        }
        assert!(
            max_dev <= 0.001,
            "site pad must stay flat across footprint + apron, max deviation {max_dev} m"
        );
        let hf = WorldHeightfield { pad, fields: None };
        let sample = hf.terrain_sample_at(0.0, 0.0, 1.0).expect("sample");
        assert!((f64::from(sample.elevation) - pad.pad_y).abs() < 0.01);
        assert!(sample.path > 0.8);
    }

    /// Verifies that the quintic transition band from the flat pad into the
    /// hills stays at or below 30 degrees so the character can climb it smoothly.
    #[test]
    fn site_pad_blend_slope_is_walkable() {
        let pad = SitePad::for_cottage(ActiveHeightfield::Hills(ProceduralTerrain::default()));
        let reach = pad.half_x.max(pad.half_z) + SITE_PAD_APRON_M + SITE_PAD_BLEND_M + 1.0;
        let step = 0.5;
        let eps = 0.25;
        let mut max_slope_deg = 0.0_f64;
        let mut x = -reach;
        while x <= reach {
            let mut z = -reach;
            while z <= reach {
                let d = pad.distance_from_footprint(x, z);
                if (SITE_PAD_APRON_M..=SITE_PAD_APRON_M + SITE_PAD_BLEND_M).contains(&d) {
                    let gx = (pad.height_at(x + eps, z) - pad.height_at(x - eps, z)) / (2.0 * eps);
                    let gz = (pad.height_at(x, z + eps) - pad.height_at(x, z - eps)) / (2.0 * eps);
                    let grad = simbiguity_math::float::sqrt(gx * gx + gz * gz);
                    let deg = simbiguity_math::float::atan2(grad, 1.0).to_degrees();
                    max_slope_deg = max_slope_deg.max(deg);
                }
                z += step;
            }
            x += step;
        }
        assert!(
            max_slope_deg <= 30.0,
            "site pad blend slope {max_slope_deg:.2} deg exceeds walkable 30 deg limit"
        );
    }

    /// Verifies that the world scene carries exactly one `LightSource::Sun`
    /// matching `compute_sky_lighting(hour)` bit-for-bit across time changes.
    #[test]
    fn one_sun_lights_indoors_and_outdoors() {
        let mut view = WorldView::new(1, 14.5);
        let check_sun = |view: &WorldView, hour: f64| {
            let expected = compute_sky_lighting(hour, WORLD_TURBIDITY).daylight;
            let suns: Vec<&LightSource> = view
                .scene
                .lights
                .iter()
                .filter(|l| matches!(l, LightSource::Sun { .. }))
                .collect();
            assert_eq!(
                suns.len(),
                1,
                "scene must carry exactly one LightSource::Sun"
            );
            match *suns[0] {
                LightSource::Sun {
                    direction,
                    lux,
                    color,
                } => {
                    let exp_dir = expected.sun_toward.normalize().unwrap_or(Vec3::Y);
                    assert_eq!(direction.x.to_bits(), exp_dir.x.to_bits());
                    assert_eq!(direction.y.to_bits(), exp_dir.y.to_bits());
                    assert_eq!(direction.z.to_bits(), exp_dir.z.to_bits());
                    assert_eq!(lux.to_bits(), expected.sun_lux.to_bits());
                    assert_eq!(color[0].to_bits(), expected.sun_color[0].to_bits());
                    assert_eq!(color[1].to_bits(), expected.sun_color[1].to_bits());
                    assert_eq!(color[2].to_bits(), expected.sun_color[2].to_bits());
                }
                _ => panic!("expected LightSource::Sun"),
            }
        };
        check_sun(&view, 14.5);
        view.set_hour(18.5);
        check_sun(&view, 18.5);
        let mut core = build_world_core(1, 12.0, WORLD_TURBIDITY);
        assert!(!core.cottage.interior_nodes.is_empty());
        assert!(!core.cottage.exterior_nodes.is_empty());
        let dusk = compute_sky_lighting(18.5, WORLD_TURBIDITY);
        apply_world_lighting(&mut core.scene, &core.pad, &dusk, 2);
        refresh_cottage_probes(&mut core.scene, &mut core.cottage.gi_scene, &dusk);
        assert!(core.scene.probes.is_some());
    }

    /// Walks from inside the cottage through the open front door onto the
    /// hillside 10 m out, checking foot height against `SitePad`, and verifies
    /// shutting the door blocks exit.
    #[test]
    fn walk_through_front_door_reaches_hillside() {
        let mut view = WorldView::new(1, 12.0);
        assert_eq!(view.stream_step(f64::INFINITY), StreamStage::Done);
        assert!(view.level.cell_at(view.camera.eye()).is_some());

        // Walk forward (-Z) from z = +1.55 through the doorway at z = -2.2
        // until at least 10 m beyond the door (z <= -12.2).
        for _ in 0..800 {
            view.step(1.0, 0.0, 1.0 / 60.0);
            if view.character.position.z <= -12.5 {
                break;
            }
        }
        let pos = view.character.position;
        assert!(
            pos.z <= -12.2,
            "walker should clear doorway and reach >= 10 m beyond door, ended at z = {:.2}",
            pos.z
        );
        assert!(view.level.cell_at(view.camera.eye()).is_none());
        let ground = view.pad.height_at(pos.x, pos.z);
        let err = (pos.y - ground).abs();
        assert!(
            err <= 0.05,
            "foot height {:.3} minus SitePad {:.3} = {:.4} m (> 0.05 m)",
            pos.y,
            ground,
            err
        );

        // Shutting the door keeps the walker inside when pressing forward from inside.
        view.set_place(WorldPlace::Inside);
        view.set_door(false);
        for _ in 0..300 {
            view.step(1.0, 0.0, 1.0 / 60.0);
        }
        assert!(
            view.character.position.z > -COTTAGE_SIZE.z * 0.5 - 0.1,
            "shut front door must block walking out, z = {:.2}",
            view.character.position.z
        );
    }

    /// Verifies that staged streaming under 1 ms, 4 ms and infinite budgets
    /// converges to the exact same 64-bit world fingerprint.
    #[test]
    fn streamed_world_matches_eager_build_fingerprint() {
        let run_with_budget = |budget: f64| -> (u64, StreamStage, f64) {
            let mut v = WorldView::new(7, 12.0);
            let mut guard = 0;
            while !v.stream.is_done() {
                let _ = v.stream_step(budget);
                guard += 1;
                assert!(guard < 256, "stream must terminate");
            }
            let _ = v.encode(160, 100);
            (v.fingerprint(), v.stream.stage(), v.stream.progress_pct())
        };
        let (fp_eager, st_eager, pct_eager) = run_with_budget(f64::INFINITY);
        let (fp_4ms, st_4ms, pct_4ms) = run_with_budget(4.0);
        let (fp_1ms, st_1ms, pct_1ms) = run_with_budget(1.0);
        assert_eq!(st_eager, StreamStage::Done);
        assert_eq!(st_4ms, StreamStage::Done);
        assert_eq!(st_1ms, StreamStage::Done);
        assert_eq!(pct_eager, 100.0);
        assert_eq!(pct_4ms, 100.0);
        assert_eq!(pct_1ms, 100.0);
        assert_eq!(fp_4ms, fp_eager, "4 ms streaming must match eager build");
        assert_eq!(fp_1ms, fp_eager, "1 ms streaming must match eager build");
    }

    /// Verifies that determinism probe scenario 2 replays bit-identically and
    /// exercises the full `render_world_*` C-ABI handle lifecycle.
    #[test]
    fn world_det_replay_bit_identical() {
        let a = crate::determinism::probe(2, 1, 20);
        let b = crate::determinism::probe(2, 1, 20);
        assert_ne!(a, 0);
        assert_eq!(a, b, "world determinism probe must replay bit-identically");

        let mut direct = WorldView::new(1, 12.0);
        assert!(direct.load_rock(2, &[]).is_err());
        assert!(direct.load_rock(0, &[]).is_err());
        let direct_len = direct.encode(128, 80);
        assert_eq!(direct.command_words().len(), direct_len);
        assert!(!direct.command_words().is_empty());

        // Exercise the C-ABI bridge handle lifecycle and readouts.
        let h = render_world_new(1, 12.0);
        assert!(h >= 1);
        assert_eq!(render_world_stream_step(h, f64::INFINITY), 5);
        assert_eq!(render_world_step(h, 0.5, 0.0, 1.0 / 60.0), OK);
        assert_eq!(render_world_look(h, 0.05, -0.02), OK);
        assert_eq!(render_world_set_hour(h, 18.5), OK);
        assert_eq!(render_world_set_door(h, 0), OK);
        assert_eq!(render_world_set_door(h, 1), OK);
        assert_eq!(render_world_set_place(h, 3), OK);
        assert_eq!(render_world_set_pose(h, 0.0, -10.0, 0.0, -5.0), OK);
        let words = render_world_encode(h, 128, 80);
        assert!(words > 0);
        assert!(!render_world_commands_ptr(h).is_null());
        assert_eq!(render_world_readouts(h), WORLD_READOUT_COUNT as i32);
        assert!(!render_world_readouts_ptr(h).is_null());
        assert!(render_world_mesh_count(h) > 0);
        assert!(render_world_mesh_vertices_len(h, 0) > 0);
        assert!(!render_world_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_world_mesh_surface_len(h, 0) >= 0);
        let _ = render_world_mesh_surface_ptr(h, 0);
        assert!(render_world_mesh_indices_len(h, 0) > 0);
        assert!(!render_world_mesh_indices_ptr(h, 0).is_null());
        assert!(render_world_texture_count(h) > 0);
        assert!(render_world_texture_width(h, 0) > 0);
        assert!(render_world_texture_height(h, 0) > 0);
        assert!(render_world_texture_srgb(h, 0) >= 0);
        assert!(render_world_texture_pixels_len(h, 0) > 0);
        assert!(!render_world_texture_pixels_ptr(h, 0).is_null());
        assert_eq!(
            render_world_load_rock(h, 0, core::ptr::null(), 0),
            ERR_INDEX
        );
        assert_ne!(crate::determinism::fingerprint(h), 0);
        assert_eq!(render_world_free(h), OK);
        assert_eq!(render_world_free(h), ERR_HANDLE);
    }

    /// Verifies that single-eye `AutoExposure` climbs by at least 4 EV when
    /// stepping out from the cottage interior into noon daylight.
    #[test]
    fn exposure_adapts_stepping_outside_at_noon() {
        let mut view = WorldView::new(1, 12.0);
        let indoor_ev = view.exposure.ev100();

        // Step out onto the doorway threshold (still indoor-adapted initially)
        // and then onto the noon hillside, letting AutoExposure settle.
        view.set_place(WorldPlace::Doorway);
        let threshold_start_ev = view.exposure.ev100();
        assert!((threshold_start_ev - indoor_ev).abs() < 0.05);

        view.set_place(WorldPlace::LookBack);
        assert_eq!(WorldPlace::from_u32(0), WorldPlace::Inside);
        assert_eq!(WorldPlace::from_u32(1), WorldPlace::Doorway);
        assert_eq!(WorldPlace::from_u32(2), WorldPlace::Hillside);
        assert_eq!(WorldPlace::from_u32(3), WorldPlace::LookBack);

        // Walk out from indoor-adapted state to verify continuous adaptation.
        view.set_place(WorldPlace::Doorway);
        for _ in 0..360 {
            view.step(0.0, 0.0, 1.0 / 60.0);
        }
        let outdoor_ev = view.exposure.ev100();
        let delta_ev = outdoor_ev - indoor_ev;
        assert!(
            delta_ev >= 4.0,
            "noon outside ev100 ({outdoor_ev:.2}) minus inside ({indoor_ev:.2}) = {delta_ev:.2} EV (< 4.0)"
        );
    }

    /// Target acceptance test (`world_frame_p99 <= 16.7 ms`): measures raw
    /// per-frame CPU stepping + exterior-portal culling + 1440p frame encode.
    #[test]
    #[ignore = "realtime_budget"]
    fn world_frame_p99() {
        const BUDGET_MS: f64 = 16.7;
        const FRAMES: usize = 120;
        let mut view = WorldView::new(1, 12.0);
        assert_eq!(view.stream_step(f64::INFINITY), StreamStage::Done);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_| {
            view.look(0.005, 0.0);
            view.step(1.0, 0.0, 1.0 / 60.0);
            let _ = view.encode(2560, 1440);
        });
        std::println!("{}", stats.summary("world_frame_p99"));
        if cfg!(not(coverage)) {
            assert!(
                stats.p99_ms <= BUDGET_MS,
                "world_frame_p99 exceeded {BUDGET_MS} ms: p99={:.2} ms (median={:.2} ms, max={:.2} ms)",
                stats.p99_ms,
                stats.median_ms,
                stats.max_ms
            );
        }
    }
}
