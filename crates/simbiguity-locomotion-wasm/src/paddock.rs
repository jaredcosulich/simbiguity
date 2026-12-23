//! Photorealistic 3D paddock view for `simbiguity-locomotion`.
//!
//! Reads `Animal` poses (`AnimalState`, `LegAngles`, `FootContact`, `BodyPlan`, `cpg()`)
//! without modifying engine physics, placing rigid-segment bodies on the engine's exact
//! hip→knee→foot joints over a shared `ground_at(x, z)` dirt track & grassy paddock,
//! with `simbiguity-anim` chase camera springs, touchdown dust `Tween`s, and human arm
//! swing `Track`s.

use std::string::String;
use std::vec::Vec;

use simbiguity_anim::Spring;
use simbiguity_core::{Seconds, Simulation};
use simbiguity_locomotion::{Animal, BodyPlan, Gait, LocomotionError, Species};
use simbiguity_math::float::floor;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::pipeline::CameraPost;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, MeshId, NodeId, OrbitCamera, Scene,
};

use crate::body_meshes::{build_animal_rig, AnimalRig};
use crate::paddock_assets::bake_coat_texture;
use crate::paddock_dust::DustSystem;
use crate::paddock_pose::{camera_focus_point, default_camera_for, pose_animal_rig};
use crate::paddock_readouts::{compute_fingerprint, format_readouts_json, sample_history_row};
use crate::paddock_terrain::{
    build_fence_instances, build_terrain_mesh, init_grass_layer, init_terrain_and_fence,
    pack_breeze_texels, relocate_grass_instances, sample_drawn_terrain_y, setup_paddock_lighting,
    TERRAIN_BACK_M, TERRAIN_HALF_Z,
};

pub use crate::paddock_terrain::paddock_ground_at;

/// Fixed physics and presentation substep (`1/240` s).
pub const FIXED_DT: f64 = 1.0 / 240.0;
/// Default number of clumped grass instances placed across the paddock shoulders in the browser.
pub const DEFAULT_GRASS_BLADES: usize = 24_000;
/// High-density grass count used by the 2560×1440 frame-pacing benchmark.
pub const BENCH_GRASS_BLADES: usize = 30_000;
/// Critically damped chase-camera spring angular frequency (rad/s).
pub const CAM_SPRING_OMEGA: f64 = 4.0;

/// Complete 3D photorealistic paddock scene owning an `Animal` and `Scene`.
pub struct PaddockView {
    animal: Animal,
    species: Species,
    terrain_kind: u32,
    lateral_on: bool,
    /// Underlying `simbiguity-render` scene graph.
    pub scene: Scene,
    /// User-orbitable chase camera.
    pub camera: OrbitCamera,
    rig: AnimalRig,
    terrain_mesh: MeshId,
    #[allow(dead_code)]
    terrain_node: NodeId,
    terrain_center_x: f64,
    fence_set_idx: usize,
    dust: DustSystem,
    prev_in_contact: [bool; 4],
    prev_foot_y: [f64; 4],
    cam_x: Spring,
    cam_y: Spring,
    cam_z: Spring,
    follow: bool,
    camera_preset: u32,
    history: Vec<[f64; 8]>,
    history_accum: f64,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl PaddockView {
    /// Builds a new 3D paddock view for `species` (`Horse`, `Human`, `Dog`, `Cat`),
    /// `terrain_kind` (`0` = flat, `1` = bumpy), and deterministic `seed`.
    pub fn new(species: Species, terrain_kind: u32, seed: u64) -> Result<Self, LocomotionError> {
        Self::with_options(species, terrain_kind, seed, true, DEFAULT_GRASS_BLADES)
    }

    /// Builds a 3D paddock view with explicit lateral terrain modulation and
    /// grass blade count (for bit-exact 2D comparison and 30k-blade benchmarking).
    pub fn with_options(
        species: Species,
        terrain_kind: u32,
        seed: u64,
        lateral_on: bool,
        grass_count: usize,
    ) -> Result<Self, LocomotionError> {
        let plan = BodyPlan::from_species(species);
        let animal = Animal::new(plan, seed)?;

        let mut scene = Scene::new();
        setup_paddock_lighting(&mut scene);

        let terrain_center_x = 0.0;
        let (terrain_mesh, terrain_node, fence_set_idx) =
            init_terrain_and_fence(&mut scene, terrain_center_x, terrain_kind, lateral_on);
        let coat_tex = scene.add_texture(bake_coat_texture(seed ^ 0x51a7, 0.045));
        let rig = build_animal_rig(&mut scene, &animal, coat_tex);
        let dust = DustSystem::new(&mut scene, seed);
        init_grass_layer(
            &mut scene,
            grass_count,
            terrain_center_x,
            terrain_kind,
            lateral_on,
            seed,
        );

        Look::realistic().apply_to_scene(&mut scene);
        scene.post.taa = false;
        scene.post.camera = CameraPost::off();

        let st = <Animal as Simulation>::state(&animal);
        let init_target = camera_focus_point(&plan, st.position, terrain_kind, lateral_on);
        let cam_x = Spring::critical(init_target.x, CAM_SPRING_OMEGA);
        let cam_y = Spring::critical(init_target.y, CAM_SPRING_OMEGA);
        let cam_z = Spring::critical(init_target.z, CAM_SPRING_OMEGA);
        let camera = default_camera_for(species, init_target);

        let mut prev_in_contact = [true; 4];
        let mut prev_foot_y = [0.0; 4];
        for (i, fc) in animal.foot_contacts().iter().enumerate().take(4) {
            prev_in_contact[i] = fc.in_contact;
            prev_foot_y[i] = fc.position.y;
        }

        let mut view = Self {
            animal,
            species,
            terrain_kind,
            lateral_on,
            scene,
            camera,
            rig,
            terrain_mesh,
            terrain_node,
            terrain_center_x,
            fence_set_idx,
            dust,
            prev_in_contact,
            prev_foot_y,
            cam_x,
            cam_y,
            cam_z,
            follow: true,
            camera_preset: 0,
            history: Vec::with_capacity(180),
            history_accum: 0.0,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };

        view.history.push(sample_history_row(&view.animal));
        view.pose();
        Ok(view)
    }

    /// Read-only access to the underlying `Animal` engine.
    pub fn animal(&self) -> &Animal {
        &self.animal
    }

    /// Sets the target speed in m/s (clamped to the species `max_speed_m_s`).
    pub fn set_speed(&mut self, speed_m_s: f64) -> Result<(), LocomotionError> {
        if !speed_m_s.is_finite() || speed_m_s < 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "speed_m_s",
                value: speed_m_s,
            });
        }
        self.animal.set_target_speed(speed_m_s);
        Ok(())
    }

    /// Sets or clears a gait override (`None` = automatic Froude-number switching).
    pub fn set_gait_override(&mut self, gait: Option<Gait>) -> Result<(), LocomotionError> {
        self.animal.set_gait_override(gait)
    }

    /// Switches terrain kind (`0` = flat, `1` = bumpy) and rebuilds the terrain mesh + grass.
    pub fn set_terrain(&mut self, terrain_kind: u32) {
        let kind = if terrain_kind == 1 { 1 } else { 0 };
        if kind != self.terrain_kind {
            let old_kind = self.terrain_kind;
            self.terrain_kind = kind;
            let com_x = <Animal as Simulation>::state(&self.animal).position.x;
            self.rebuild_terrain_at(com_x, old_kind);
            self.pose();
        }
    }

    /// Enables or disables the critically damped chase camera follower.
    pub fn set_follow(&mut self, follow: bool) {
        self.follow = follow;
        if follow {
            let st = <Animal as Simulation>::state(&self.animal);
            let focus = camera_focus_point(
                self.animal.body_plan(),
                st.position,
                self.terrain_kind,
                self.lateral_on,
            );
            self.cam_x.target = focus.x;
            self.cam_y.target = focus.y;
            self.cam_z.target = focus.z;
        }
    }

    /// Selects a curated camera angle (`0` = side 3/4, `1` = low hoof-level, `2` = rear chase).
    pub fn set_camera_preset(&mut self, preset: u32) {
        self.camera_preset = preset;
        let l0 = self.animal.body_plan().leg_length_m;
        let base_dist = match self.species {
            Species::Horse => 4.8,
            Species::Human => 3.3,
            Species::Dog => 2.1,
            Species::Cat => 1.5,
        };
        match preset {
            1 => {
                self.camera.yaw = 0.28;
                self.camera.pitch = 0.05;
                self.camera.distance = base_dist * 1.05;
                self.cam_y.snap(
                    paddock_ground_at(self.terrain_kind, self.lateral_on, self.cam_x.value(), 0.0)
                        + 0.68 * l0,
                );
                self.camera.target.y = self.cam_y.value();
            }
            2 => {
                self.camera.yaw = -core::f64::consts::FRAC_PI_2 + 0.14;
                self.camera.pitch = 0.16;
                self.camera.distance = base_dist * 0.92;
            }
            _ => {
                let d = default_camera_for(self.species, self.camera.target);
                self.camera.yaw = d.yaw;
                self.camera.pitch = d.pitch;
                self.camera.distance = d.distance;
            }
        }
    }

    /// Orbits the camera around its tracked target.
    pub fn orbit(&mut self, d_yaw: f64, d_pitch: f64) {
        self.camera.orbit(d_yaw, d_pitch);
    }

    /// Zooms the camera by multiplying distance by `factor`.
    pub fn zoom(&mut self, factor: f64) {
        self.camera.zoom(factor);
    }

    /// Steps the simulation, dust puffs, and chase camera by one explicit `dt` second step.
    pub fn step_fixed(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let kind = self.terrain_kind;
        let lat = self.lateral_on;
        self.animal
            .step(Seconds(dt), |x, z| paddock_ground_at(kind, lat, x, z));

        let gait = self.animal.gait();
        let leg_len = self.animal.body_plan().leg_length_m;
        let contacts = self.animal.foot_contacts();
        let leg_count = contacts.len().min(4);
        for (i, fc) in contacts.iter().enumerate().take(leg_count) {
            if fc.in_contact && !self.prev_in_contact[i] {
                let down_speed = ((self.prev_foot_y[i] - fc.position.y) / dt).max(0.0);
                self.dust.spawn(fc.position, down_speed, leg_len, gait);
            }
            self.prev_in_contact[i] = fc.in_contact;
            self.prev_foot_y[i] = fc.position.y;
        }

        self.dust.step(dt);
        self.step_chase_camera(dt);

        self.history_accum += dt;
        if self.history_accum >= 1.0 / 60.0 - 1e-9 {
            self.history_accum = 0.0;
            self.history.push(sample_history_row(&self.animal));
            if self.history.len() > 180 {
                let excess = self.history.len() - 180;
                self.history.drain(0..excess);
            }
        }
    }

    /// Advances the simulation by `seconds` using fixed `1/240 s` substeps,
    /// updates terrain centering, body segment poses, dust, grass breeze, and camera.
    pub fn advance(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        let clamped = seconds.min(30.0);
        let whole = floor(clamped / FIXED_DT + 1e-9) as usize;
        let rem = clamped - (whole as f64) * FIXED_DT;
        for _ in 0..whole {
            self.step_fixed(FIXED_DT);
        }
        if rem > 1e-9 {
            self.step_fixed(rem);
        }

        let com_x = <Animal as Simulation>::state(&self.animal).position.x;
        if (com_x - self.terrain_center_x).abs() > 7.5 {
            self.rebuild_terrain_at(com_x, self.terrain_kind);
        }

        let origin_x = floor(com_x / 64.0) * 64.0;
        self.scene.floating_origin = Vec3::new(origin_x, 0.0, 0.0);

        let t = <Animal as Simulation>::state(&self.animal).time;
        if let Some(grass) = self.scene.grass.as_mut() {
            pack_breeze_texels(
                t,
                grass.grid_width,
                grass.grid_height,
                &mut grass.bend_texels,
            );
        }

        self.pose();
    }

    fn step_chase_camera(&mut self, dt: f64) {
        if !self.follow {
            return;
        }
        let st = <Animal as Simulation>::state(&self.animal);
        let mut focus = camera_focus_point(
            self.animal.body_plan(),
            st.position,
            self.terrain_kind,
            self.lateral_on,
        );
        if self.camera_preset == 1 {
            let gy = paddock_ground_at(self.terrain_kind, self.lateral_on, st.position.x, 0.0);
            focus.y = gy + 0.68 * self.animal.body_plan().leg_length_m;
        }
        let lead_x = (2.0 / CAM_SPRING_OMEGA) * st.velocity.x;
        let lead_z = (2.0 / CAM_SPRING_OMEGA) * st.velocity.z;
        self.cam_x.target = focus.x + lead_x;
        self.cam_y.target = focus.y;
        self.cam_z.target = focus.z + lead_z;
        self.cam_x.step(dt);
        self.cam_y.step(dt);
        self.cam_z.step(dt);
        self.camera.target = Vec3::new(self.cam_x.value(), self.cam_y.value(), self.cam_z.value());
    }

    fn rebuild_terrain_at(&mut self, center_x: f64, old_kind: u32) {
        let old_center_x = self.terrain_center_x;
        self.terrain_center_x = center_x;
        let mesh = build_terrain_mesh(center_x, self.terrain_kind, self.lateral_on);
        if let Some(slot) = self.scene.meshes.get_mut(self.terrain_mesh.0 as usize) {
            *slot = mesh;
        }
        if let Some(fence) = self.scene.instance_sets.get_mut(self.fence_set_idx) {
            fence.transforms = build_fence_instances(center_x, self.terrain_kind, self.lateral_on);
        }
        if let Some(grass) = self.scene.grass.as_mut() {
            grass.origin_xz = [center_x - TERRAIN_BACK_M, -TERRAIN_HALF_Z];
            relocate_grass_instances(
                &mut grass.transforms,
                old_center_x,
                old_kind,
                center_x,
                self.terrain_kind,
            );
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    /// Updates the GPU skinning bone palette from `AnimalState`, `LegAngles`,
    /// and CPG phases, and syncs instanced dust puffs + gallop `DensityVolume`.
    pub fn pose(&mut self) {
        pose_animal_rig(
            &mut self.scene,
            &mut self.rig,
            &self.animal,
            self.terrain_kind,
            self.lateral_on,
        );
        self.dust.sync_visuals(&mut self.scene, self.animal.gait());
    }

    /// Returns the world-space `(top, bottom)` endpoints of the upper-leg and
    /// lower-leg skinned bones for `leg_idx`.
    pub fn leg_segment_endpoints(&self, leg_idx: usize) -> ((Vec3, Vec3), (Vec3, Vec3)) {
        let i = leg_idx.min(self.rig.leg_count - 1);
        let com = <Animal as Simulation>::state(&self.animal).position;
        let offset = Mat4::translation(com);
        let hu = 0.5 * self.rig.upper_leg_len;
        let hl = 0.5 * self.rig.lower_leg_len;
        let ut = offset * self.rig.live_local_transforms[self.rig.leg_upper_bones[i]];
        let lt = offset * self.rig.live_local_transforms[self.rig.leg_lower_bones[i]];
        (
            (
                ut.transform_point(Vec3::new(0.0, hu, 0.0)),
                ut.transform_point(Vec3::new(0.0, -hu, 0.0)),
            ),
            (
                lt.transform_point(Vec3::new(0.0, hl, 0.0)),
                lt.transform_point(Vec3::new(0.0, -hl, 0.0)),
            ),
        )
    }

    /// Returns the `(upper_leg_length, lower_leg_length)` spanned by the
    /// bind-pose leg skeleton matching the skinned mesh joint rings.
    pub fn leg_segment_lengths(&self) -> (f64, f64) {
        let u_bone = self.rig.bind_transforms[self.rig.leg_upper_bones[0]];
        let l_bone = self.rig.bind_transforms[self.rig.leg_lower_bones[0]];
        let f_bone = self.rig.bind_transforms[self.rig.foot_bone_indices[0]];
        let hip = u_bone.transform_point(Vec3::new(0.0, 0.5 * self.rig.upper_leg_len, 0.0));
        let knee = u_bone.transform_point(Vec3::new(0.0, -0.5 * self.rig.upper_leg_len, 0.0));
        let foot = f_bone.transform_point(Vec3::ZERO);
        let _ = l_bone;
        ((hip - knee).length(), (knee - foot).length())
    }

    /// Returns the actual world-space Y coordinate of the bottom sole of `leg_idx`'s
    /// skinned foot mesh transformed by the active bone palette and root node.
    pub fn foot_sole_world_y(&self, leg_idx: usize) -> f64 {
        let i = leg_idx.min(self.rig.leg_count - 1);
        let foot_bone = self.rig.foot_bone_indices[i];
        let bind_pt = self.rig.foot_sole_bind_points[i];
        let com = <Animal as Simulation>::state(&self.animal).position;
        let live_skin =
            self.rig.live_local_transforms[foot_bone] * self.rig.inv_bind_transforms[foot_bone];
        let _ = self.rig.foot_mesh;
        (Mat4::translation(com) * live_skin)
            .transform_point(bind_pt)
            .y
    }

    /// Evaluates the exact drawn terrain triangle surface Y at `(x, z)` by
    /// barycentrically interpolating the vertex heights of `self.terrain_mesh`.
    pub fn drawn_terrain_y(&self, x: f64, z: f64) -> f64 {
        let mesh = &self.scene.meshes[self.terrain_mesh.0 as usize];
        sample_drawn_terrain_y(mesh, self.terrain_center_x, x, z)
    }

    /// Cumulative number of dust puffs spawned since creation.
    pub fn total_puffs_spawned(&self) -> u64 {
        self.dust.total_spawned()
    }

    /// Number of dust puffs currently alive.
    pub fn active_puff_count(&self) -> usize {
        self.dust.active_count()
    }

    /// Current chase camera target point.
    pub fn chase_camera_target(&self) -> Vec3 {
        self.camera.target
    }

    /// Monotonic counter bumped whenever the terrain mesh is re-centred or rebuilt.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Encodes one 3D frame for `width × height` pixels and returns the command buffer word length.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded `u32` draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Length in `u32` words of the last encoded draw-command buffer.
    pub fn commands_len(&self) -> usize {
        self.out.words().len()
    }

    /// Refreshes and returns the UTF-8 byte length of the JSON readout payload.
    pub fn refresh_readouts(&mut self) -> usize {
        format_readouts_json(
            &mut self.text,
            &self.animal,
            self.species,
            self.terrain_kind,
            self.dust.active_count(),
            self.follow,
            &self.history,
        )
    }

    /// Pointer to the UTF-8 JSON readout payload.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the paddock simulation state.
    pub fn fingerprint(&self) -> u64 {
        let cam_target = Vec3::new(self.cam_x.value(), self.cam_y.value(), self.cam_z.value());
        compute_fingerprint(&self.animal, self.dust.total_spawned(), cam_target)
    }
}
