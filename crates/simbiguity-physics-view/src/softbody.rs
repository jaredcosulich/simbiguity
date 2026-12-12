//! Drawing volumetric soft bodies on [`PhysicsView`] and the
//! interactive Soft Bodies demo ([`SoftBodies`]).
//!
//! The demo demonstrates four physical phenomena with one stable neo-Hookean
//! XPBD + plasticity solver:
//! 1. **Rubber ball** — dropped onto a hard floor, visibly squashing on impact
//!    while preserving volume (`ν = 0.49`) and rebounding elastically.
//! 2. **Cushion & hand** — a soft foam cushion pressed by a hand-held rigid
//!    presser (via [`simbiguity_physics::Hand`]) and slowly recovering once
//!    released.
//! 3. **Copper wire vs steel rod** — side-by-side cantilevered rods bent down
//!    by a rigid lever and released: copper yields plastically and stays bent,
//!    while spring steel springs back straight.
//! 4. **Soft body on a shelf** — a deformable rubber block resting on a rigid
//!    shelf right beside a matching rigid box.

use alloc::vec::Vec;

use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::rigid::Shape;
use simbiguity_physics::{PhysicsInput, SoftBody, World};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, Material, Mesh, MeshId, OrbitCamera,
    Scene,
};

use crate::PhysicsView;

mod readouts;
mod scenes;

pub use readouts::SoftBodyReadouts;
use readouts::{center_top_y, tip_mean_y, y_span};
use scenes::{
    build_ball_scene, build_cushion_scene, build_shelf_scene, build_wire_scene, rigid_material_for,
};

impl PhysicsView {
    /// Draws every volumetric [`SoftBody`] in `world` as a dynamic deforming
    /// mesh, reusing one GPU mesh slot per soft body across frames.
    pub(crate) fn draw_soft_bodies(&mut self, world: &World) {
        use simbiguity_render::{catalog_material, Finish};
        let soft_mats = [
            catalog_material("rubber", Finish::Raw, 0.0, 1)
                .with_tint([1.0, 0.26, 0.24])
                .with_roughness(0.55),
            catalog_material("leather", Finish::Raw, 0.0, 2).with_roughness(0.72),
            catalog_material("steel", Finish::Raw, 0.0, 3).with_roughness(0.35),
            catalog_material("cotton", Finish::Raw, 0.0, 4)
                .with_tint([0.35, 0.70, 0.98])
                .with_roughness(0.55),
        ];
        for (k, sb) in world.soft_bodies.iter().enumerate() {
            if self.soft_body_meshes.len() <= k {
                self.soft_body_meshes.resize(k + 1, None);
            }
            let id = match self.soft_body_meshes[k] {
                Some(id) => id,
                None => {
                    let mut mesh = Mesh::default();
                    for tri in sb.render_triangles() {
                        mesh.indices.extend_from_slice(tri);
                    }
                    let id = self.scene.add_mesh(mesh);
                    self.scene.dynamic_meshes.push(id);
                    self.soft_body_meshes[k] = Some(id);
                    id
                }
            };
            sb.write_vertices(&mut self.vertex_buf);
            let m = &mut self.scene.meshes[id.0 as usize];
            m.vertices.clear();
            m.vertices.extend_from_slice(&self.vertex_buf);
            self.scene
                .add_node(id, Mat4::IDENTITY, soft_mats[k % soft_mats.len()]);
        }
    }
}

/// Physics steps per second for the Soft Bodies demo.
pub const STEP_HZ: f64 = 60.0;

/// Selectable scenes / moments in the Soft Bodies demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftBodyPreset {
    /// Rubber ball dropped onto the floor (live animation from release).
    BallBounce,
    /// Rubber ball captured at peak squash against the floor.
    BallImpact,
    /// Soft cushion pressed down by a hand-held presser.
    CushionDented,
    /// Cushion right after the hand releases, slowly recovering.
    CushionRecover,
    /// Copper wire and steel rod bent past copper's yield and released.
    WireBent,
    /// Soft rubber block resting on a rigid shelf next to a rigid box.
    Shelf,
}

impl SoftBodyPreset {
    /// Maps a numeric ABI index (`0..=5`) to a preset.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::BallBounce),
            1 => Some(Self::BallImpact),
            2 => Some(Self::CushionDented),
            3 => Some(Self::CushionRecover),
            4 => Some(Self::WireBent),
            5 => Some(Self::Shelf),
            _ => None,
        }
    }
}

/// Interactive 3D Soft Bodies demo session.
pub struct SoftBodies {
    world: World,
    preset: SoftBodyPreset,
    clock: FixedClock,
    /// Pauses simulation stepping when true.
    pub paused: bool,
    /// Whether the interactive presser (cushion) or lever (wire) is pushing down.
    pub pressing: bool,
    /// Elapsed time inside the current preset, seconds.
    elapsed: f64,
    /// Baseline height (or tip Y) used to compute squash / deflection readouts.
    baseline_height: f64,
    /// Baseline Y of the secondary soft body (steel rod tip in wire preset).
    secondary_baseline: f64,
    /// Dynamic mesh ids created for soft bodies in the current preset.
    soft_meshes: Vec<MeshId>,
    /// Materials for each soft body in the current preset.
    soft_materials: Vec<Material>,
    /// Static & rigid primitive meshes.
    cuboid_mesh: MeshId,
    sphere_mesh: MeshId,
    cylinder_mesh: MeshId,
    /// Number of static scenery nodes preserved on each frame update.
    static_nodes: usize,
    /// Camera and render buffers.
    pub scene: Scene,
    /// Orbit camera controlled by pointer drags.
    pub camera: OrbitCamera,
    frame_buf: FrameBuf,
    commands: CommandBuffer,
    vertex_buf: Vec<f32>,
    drawn_size: (u32, u32),
    still_frames: u32,
}

impl SoftBodies {
    /// Builds a new Soft Bodies demo starting on the rubber ball bounce scene.
    pub fn new() -> Result<Self, PhysicsError> {
        let mut s = Self {
            world: World::new(),
            preset: SoftBodyPreset::Shelf,
            clock: FixedClock::new(Seconds::from_hz(STEP_HZ)),
            paused: true,
            pressing: false,
            elapsed: 0.0,
            baseline_height: 0.2,
            secondary_baseline: 0.0,
            soft_meshes: Vec::new(),
            soft_materials: Vec::new(),
            cuboid_mesh: MeshId(0),
            sphere_mesh: MeshId(1),
            cylinder_mesh: MeshId(2),
            static_nodes: 0,
            scene: Scene::new(),
            camera: OrbitCamera::default(),
            frame_buf: FrameBuf::new(),
            commands: CommandBuffer::new(),
            vertex_buf: Vec::new(),
            drawn_size: (0, 0),
            still_frames: 0,
        };
        s.load_preset(SoftBodyPreset::BallBounce)?;
        Ok(s)
    }

    /// Switches to `preset`, rebuilding the world and meshes, and fast-forwards
    /// deterministic moment presets (impact, dented, bent) to their showcase frame.
    pub fn load_preset(&mut self, preset: SoftBodyPreset) -> Result<(), PhysicsError> {
        self.preset = preset;
        self.clock = FixedClock::new(Seconds::from_hz(STEP_HZ));
        self.elapsed = 0.0;
        self.still_frames = 0;
        self.drawn_size = (0, 0);
        self.soft_meshes.clear();
        self.soft_materials.clear();

        let (world, mats, camera, baseline, secondary_base) = match preset {
            SoftBodyPreset::BallBounce | SoftBodyPreset::BallImpact => build_ball_scene()?,
            SoftBodyPreset::CushionDented | SoftBodyPreset::CushionRecover => {
                build_cushion_scene()?
            }
            SoftBodyPreset::WireBent => build_wire_scene()?,
            SoftBodyPreset::Shelf => build_shelf_scene()?,
        };
        self.world = world;
        self.soft_materials = mats;
        self.camera = camera;
        self.baseline_height = baseline;
        self.secondary_baseline = secondary_base;
        self.pressing = matches!(
            preset,
            SoftBodyPreset::CushionDented | SoftBodyPreset::WireBent
        );

        // Rebuild scene meshes (static primitives + one dynamic mesh per soft body).
        let mut scene = Scene::new();
        scene.clear = [0.10, 0.11, 0.14, 1.0];
        scene.ambient_lux = 140.0;
        scene.ev100 = 7.5;
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.45, 0.95, 0.65).normalize().unwrap_or(Vec3::Y),
            lux: 320.0,
            color: [1.0, 0.96, 0.90],
        });

        self.cuboid_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        self.sphere_mesh = scene.add_mesh(Mesh::sphere(1.0, 20, 28));
        self.cylinder_mesh = scene.add_mesh(Mesh::cylinder(1.0, 1.0, 24));

        // Floor slab for visual grounding.
        let floor_mat =
            simbiguity_render::catalog_material("oak", simbiguity_render::Finish::Raw, 0.0, 1)
                .with_roughness(0.68);
        scene.add_node(
            self.cuboid_mesh,
            Mat4::translation(Vec3::new(0.0, -0.025, 0.0)) * Mat4::scale(Vec3::new(6.0, 0.05, 6.0)),
            floor_mat,
        );
        self.static_nodes = scene.nodes.len();

        for sb in &self.world.soft_bodies {
            let mut m = Mesh::default();
            for tri in sb.render_triangles() {
                m.indices.extend_from_slice(tri);
            }
            sb.write_vertices(&mut self.vertex_buf);
            m.vertices.extend_from_slice(&self.vertex_buf);
            let id = scene.add_mesh(m);
            scene.dynamic_meshes.push(id);
            self.soft_meshes.push(id);
        }
        Look::realistic().apply_to_scene(&mut scene);
        self.scene = scene;

        // Fast-forward showcase moments deterministically.
        match preset {
            SoftBodyPreset::BallBounce => {
                // Step a few frames so the ball is already visibly falling.
                self.step_fixed(10)?;
                self.paused = false;
            }
            SoftBodyPreset::BallImpact => {
                // Advance until the ball reaches peak squash on the floor.
                let mut best_squash = -1.0;
                let mut best_world = self.world.clone();
                let mut best_elapsed = 0.0;
                for _ in 0..45 {
                    self.step_fixed(1)?;
                    let sq = self.current_squash_pct();
                    if sq > best_squash {
                        best_squash = sq;
                        best_world = self.world.clone();
                        best_elapsed = self.elapsed;
                    }
                }
                self.world = best_world;
                self.elapsed = best_elapsed;
                self.paused = true;
            }
            SoftBodyPreset::CushionDented => {
                self.pressing = true;
                self.step_fixed(60)?;
                self.paused = true;
            }
            SoftBodyPreset::CushionRecover => {
                self.pressing = true;
                self.step_fixed(60)?;
                self.pressing = false;
                self.step_fixed(20)?;
                self.paused = false;
            }
            SoftBodyPreset::WireBent => {
                self.pressing = true;
                self.step_fixed(34)?;
                self.pressing = false;
                self.step_fixed(38)?;
                self.paused = true;
            }
            SoftBodyPreset::Shelf => {
                self.step_fixed(50)?;
                self.paused = true;
            }
        }

        self.sync_scene();
        Ok(())
    }

    /// Toggles the hand presser (cushion) or bending lever (wire).
    pub fn set_pressing(&mut self, on: bool) {
        self.pressing = on;
        self.still_frames = 0;
    }

    /// Pauses or resumes simulation stepping.
    pub fn set_paused(&mut self, on: bool) {
        self.paused = on;
        self.still_frames = 0;
    }

    /// Orbits the camera by `dyaw`, `dpitch` radians.
    pub fn orbit(&mut self, dyaw: f64, dpitch: f64) {
        self.camera.yaw += dyaw;
        self.camera.pitch = (self.camera.pitch + dpitch).clamp(-1.35, 1.35);
        self.still_frames = 0;
    }

    /// Zooms the camera by multiplying distance by `factor`.
    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.camera.distance = (self.camera.distance * factor).clamp(0.4, 8.0);
            self.still_frames = 0;
        }
    }

    /// Advances wall-clock time by `real_dt` seconds in fixed `1/STEP_HZ` steps.
    pub fn frame(&mut self, real_dt: f64) -> Result<u32, PhysicsError> {
        if self.paused || !real_dt.is_finite() || real_dt <= 0.0 {
            return Ok(0);
        }
        let count = self.clock.advance(Seconds(real_dt.min(0.1)));
        if count.steps > 0 {
            self.step_fixed(count.steps)?;
            self.sync_scene();
            self.still_frames = 0;
        }
        Ok(count.steps)
    }

    /// Runs `steps` fixed `1/STEP_HZ` physics steps.
    pub fn step_fixed(&mut self, steps: u32) -> Result<(), PhysicsError> {
        let dt = 1.0 / STEP_HZ;
        for _ in 0..steps {
            self.drive_actuators(dt);
            self.world.step(dt)?;
            self.elapsed += dt;
        }
        Ok(())
    }

    /// Updates scene-specific kinematic / hand actuators before each step.
    fn drive_actuators(&mut self, dt: f64) {
        match self.preset {
            SoftBodyPreset::CushionDented | SoftBodyPreset::CushionRecover => {
                // Move the hand target smoothly down into the cushion (centre stays
                // above rest top 0.902 so the sphere presses cleanly from above).
                let target_y = if self.pressing { 0.918 } else { 1.08 };
                if !self.world.hands.is_empty() {
                    let cur = self.world.hands[0].target;
                    let ny = cur.y + (target_y - cur.y) * (dt * 7.0).min(1.0);
                    self.world.apply(PhysicsInput::MoveHand {
                        hand: 0,
                        eye: Vec3::new(0.0, 1.4, 1.4),
                        wanted: Vec3::new(0.0, ny, 0.0),
                        turn: Quat::IDENTITY,
                    });
                }
            }
            SoftBodyPreset::WireBent => {
                // Smooth horizontal brass roller (capsule along Z, r = 0.035) whose
                // centre stays above rod_y so neither rod can ever pass over its top.
                if let Some(lever) = self.world.bodies.get_mut(1) {
                    let target_y = if self.pressing { 0.542 } else { 0.635 };
                    let dy = simbiguity_math::clamp_f64(
                        target_y - lever.position.y,
                        -0.10 * dt,
                        0.28 * dt,
                    );
                    lever.position.y += dy;
                    lever.linear_velocity = Vec3::new(0.0, dy / dt, 0.0);
                }
            }
            _ => {}
        }
    }

    /// Updates dynamic render meshes and rigid body scene nodes from `self.world`.
    fn sync_scene(&mut self) {
        self.scene.nodes.truncate(self.static_nodes);

        // Draw rigid bodies (tables, shelves, vices, levers, hand presser, rigid box).
        for (i, b) in self.world.bodies.iter().enumerate() {
            let mat = rigid_material_for(self.preset, i);
            let xform = Mat4::translation(b.position) * Mat4::rotation(b.orientation);
            match b.shape {
                Shape::Sphere { r } => {
                    self.scene.add_node(
                        self.sphere_mesh,
                        xform * Mat4::scale(Vec3::new(r, r, r)),
                        mat,
                    );
                }
                Shape::Capsule { half_height, r } => {
                    self.scene.add_node(
                        self.cylinder_mesh,
                        xform * Mat4::scale(Vec3::new(r, half_height * 2.0 + r * 2.0, r)),
                        mat,
                    );
                }
                _ => {
                    let size = b.shape.half_extents() * 2.0;
                    self.scene
                        .add_node(self.cuboid_mesh, xform * Mat4::scale(size), mat);
                }
            }
        }

        // Update each soft body's dynamic mesh vertices and add its scene node.
        for (k, sb) in self.world.soft_bodies.iter().enumerate() {
            if let Some(&mesh_id) = self.soft_meshes.get(k) {
                sb.write_vertices(&mut self.vertex_buf);
                let mesh = &mut self.scene.meshes[mesh_id.0 as usize];
                mesh.vertices.clear();
                mesh.vertices.extend_from_slice(&self.vertex_buf);
                let mat = self.soft_materials.get(k).copied().unwrap_or_else(|| {
                    simbiguity_render::catalog_material(
                        "rubber",
                        simbiguity_render::Finish::Raw,
                        0.0,
                        0,
                    )
                    .with_roughness(0.55)
                });
                self.scene.add_node(mesh_id, Mat4::IDENTITY, mat);
            }
        }
    }

    /// True if redrawing at `width × height` would produce the same frame.
    pub fn idle(&self, width: u32, height: u32) -> bool {
        self.paused && self.drawn_size == (width, height) && self.still_frames >= 1
    }

    /// Encodes a frame at `width × height` and returns the command words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        self.sync_scene();
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.frame_buf,
            &mut self.commands,
        );
        self.drawn_size = (width, height);
        if self.paused {
            self.still_frames = self.still_frames.saturating_add(1);
        }
        self.commands.words()
    }

    /// Computes live engineering readouts for the active scene.
    pub fn readouts(&self) -> SoftBodyReadouts {
        let mut r = SoftBodyReadouts {
            time: self.elapsed,
            pressing: if self.pressing { 1.0 } else { 0.0 },
            ..SoftBodyReadouts::default()
        };
        let mut tets = 0usize;
        let mut max_p = 0.0_f64;
        for sb in &self.world.soft_bodies {
            tets += sb.tets.len();
            max_p = max_p.max(sb.max_plastic_strain());
        }
        r.tet_count = tets as f64;
        r.plastic_strain_pct = max_p * 100.0;
        r.squash_pct = self.current_squash_pct();

        if let Some(sb) = self.world.soft_bodies.first() {
            let v0 = sb.rest_volume();
            let v = sb.current_volume();
            if v0 > 0.0 {
                r.volume_error_pct = ((v - v0).abs() / v0) * 100.0;
            }
            r.primary_deflection_mm = match self.preset {
                SoftBodyPreset::WireBent => (self.baseline_height - tip_mean_y(sb)) * 1000.0,
                SoftBodyPreset::CushionDented | SoftBodyPreset::CushionRecover => {
                    (self.baseline_height - center_top_y(sb, self.baseline_height)).max(0.0)
                        * 1000.0
                }
                _ => (self.baseline_height - y_span(sb)).max(0.0) * 1000.0,
            };
        }
        if let Some(sb2) = self.world.soft_bodies.get(1) {
            r.secondary_deflection_mm = (self.secondary_baseline - tip_mean_y(sb2)) * 1000.0;
        }
        r
    }

    /// Reference to the underlying physics world (for inspection & tests).
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Last encoded frame command words.
    pub fn commands(&self) -> &[u32] {
        self.commands.words()
    }

    /// Deterministic state hash of the primary soft body (or 0 if none).
    pub fn primary_state_hash(&self) -> u64 {
        self.world
            .soft_bodies
            .first()
            .map_or(0, SoftBody::state_hash)
    }

    fn current_squash_pct(&self) -> f64 {
        let Some(sb) = self.world.soft_bodies.first() else {
            return 0.0;
        };
        if self.baseline_height <= 0.0 {
            return 0.0;
        }
        match self.preset {
            SoftBodyPreset::CushionDented | SoftBodyPreset::CushionRecover => {
                // Cushion dent depth relative to rest thickness (0.18 m).
                let dent = (self.baseline_height - center_top_y(sb, self.baseline_height)).max(0.0);
                (dent / 0.18) * 100.0
            }
            SoftBodyPreset::WireBent => 0.0,
            _ => {
                let h = y_span(sb);
                ((self.baseline_height - h).max(0.0) / self.baseline_height) * 100.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_geometry::TetMesh;
    use simbiguity_physics::SoftBodyMaterial;

    /// Every SoftBodies preset loads cleanly, encodes non-empty commands,
    /// produces physically meaningful showcase readouts, and honors pause/idle.
    #[test]
    fn all_presets_load_encode_and_report_readouts() {
        let mut demo = SoftBodies::new().unwrap();
        assert_eq!(
            SoftBodyPreset::from_index(0),
            Some(SoftBodyPreset::BallBounce)
        );
        assert_eq!(SoftBodyPreset::from_index(5), Some(SoftBodyPreset::Shelf));
        assert_eq!(SoftBodyPreset::from_index(6), None);

        // BallImpact: visible squash with low volume drift.
        demo.load_preset(SoftBodyPreset::BallImpact).unwrap();
        let r_ball = demo.readouts();
        assert!(
            r_ball.squash_pct > 15.0,
            "ball squash {:.1}%",
            r_ball.squash_pct
        );
        assert!(
            r_ball.volume_error_pct < 5.0,
            "vol err {:.2}%",
            r_ball.volume_error_pct
        );
        assert_eq!(r_ball.slot(6), Some(1080.0));
        assert_eq!(r_ball.slot(8), None);
        assert!(!demo.encode(320, 200).is_empty());
        assert!(demo.idle(320, 200));

        // CushionDented vs CushionRecover: hand dents cushion, then dent recovers.
        demo.load_preset(SoftBodyPreset::CushionDented).unwrap();
        let dent_pressed = demo.readouts().primary_deflection_mm;
        assert!(dent_pressed > 10.0, "cushion dent {dent_pressed:.1} mm");
        demo.load_preset(SoftBodyPreset::CushionRecover).unwrap();
        let dent_recover = demo.readouts().primary_deflection_mm;
        assert!(dent_recover < dent_pressed);

        // WireBent: copper stays plastically bent while steel springs back.
        demo.load_preset(SoftBodyPreset::WireBent).unwrap();
        let r_wire = demo.readouts();
        assert!(
            r_wire.primary_deflection_mm > 30.0,
            "copper bend {:.1} mm",
            r_wire.primary_deflection_mm
        );
        assert!(
            r_wire.secondary_deflection_mm.abs() < 15.0,
            "steel should spring back, got {:.1} mm",
            r_wire.secondary_deflection_mm
        );
        assert!(r_wire.plastic_strain_pct > 0.1);

        // Shelf: soft block rests alongside rigid box without falling through.
        demo.load_preset(SoftBodyPreset::Shelf).unwrap();
        let r_shelf = demo.readouts();
        assert!(r_shelf.tet_count > 0.0);
        assert!(demo.primary_state_hash() != 0);

        // Controls (orbit, zoom, press, pause, frame, step_fixed).
        demo.orbit(0.1, -0.05);
        demo.zoom(0.9);
        demo.set_pressing(true);
        demo.set_paused(false);
        demo.step_fixed(2).unwrap();
        assert!(demo.frame(1.0 / 30.0).unwrap() >= 1);
    }

    /// PhysicsView::draw_soft_bodies allocates one dynamic mesh per soft body
    /// and emits a scene node with finite vertex data.
    #[test]
    fn physics_view_draws_world_soft_bodies() {
        let mut world = World::new();
        let mesh = TetMesh::box_grid(Vec3::new(0.1, 0.1, 0.1), 1, 1, 1).unwrap();
        let mat = SoftBodyMaterial::new(1000.0, 1e5, 0.4, 0.05, None).unwrap();
        let sb = SoftBody::new(mesh, mat).unwrap();
        world.add_soft_body(sb);

        let mut view = PhysicsView::new();
        let before = view.scene.dynamic_meshes.len();
        view.update(&world);
        assert_eq!(view.scene.dynamic_meshes.len(), before + 1);
        let id = *view.scene.dynamic_meshes.last().unwrap();
        assert!(!view.scene.meshes[id.0 as usize].vertices.is_empty());
        assert!(!view.scene.meshes[id.0 as usize].indices.is_empty());
    }
}
