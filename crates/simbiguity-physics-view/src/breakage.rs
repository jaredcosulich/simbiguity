//! Interactive 3D Brittle Fracture ("Things that break") demo ([`Breakage`]).
//!
//! Demonstrates Hertzian impact stress, Griffith–Irwin fracture toughness,
//! seeded Weibull strength scatter, and exact 3D Voronoi fragmentation across
//! five scenes:
//! 1. **Glass on stone** — a glass knocked off a 0.75 m oak table onto a
//!    granite floor shatters into convex Voronoi shards.
//! 2. **Glass on carpet** — the identical glass and seed knocked onto soft
//!    wool carpet bounces safely without breaking.
//! 3. **Porcelain heights** — three glazed porcelain cups dropped onto oak
//!    from low, medium and high platforms: chip → split → shatter.
//! 4. **Ball through window** — a steel ball punches through a framed glass
//!    pane, radiating Voronoi shards outward from the impact site.
//! 5. **Drop bench** — glass, porcelain and brass cups dropped together from
//!    an adjustable drop height onto selectable stone, oak or carpet floors.

mod readouts;
mod scenes;

pub use readouts::BreakageReadouts;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::fracture::ConvexPolyhedron;
use simbiguity_physics::rigid::Shape;
use simbiguity_physics::World;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, Material, Mesh, MeshId, OrbitCamera,
    Scene,
};

use readouts::collect_readouts;
use scenes::{add_preset_scenery, body_render_material, build_world, showcase_steps};

/// Physics steps per second for the Breakage demo.
pub const STEP_HZ: f64 = 60.0;

/// Fixed triangle capacity per dynamic shard mesh (unused slots stay zeroed
/// degenerate triangles so `UpdateMesh` keeps an invariant vertex buffer size).
const MAX_SHARD_TRIS: usize = 1200;

/// Selectable floor materials for the Breakage demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorKind {
    /// Granite stone floor (`E = 52 GPa`): hard impact, high Hertz stress.
    Stone,
    /// Oak hardwood floor (`E = 12.3 GPa`): moderate compliance.
    Oak,
    /// Plush wool carpet (`E = 200 kPa`): cushions impacts, glass survives.
    Carpet,
}

impl FloorKind {
    /// Maps a numeric ABI index (`0..=2`) to a floor material.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::Stone),
            1 => Some(Self::Oak),
            2 => Some(Self::Carpet),
            _ => None,
        }
    }

    /// Numeric ABI index of this floor material.
    pub fn index(self) -> u32 {
        match self {
            Self::Stone => 0,
            Self::Oak => 1,
            Self::Carpet => 2,
        }
    }

    /// Catalog material id used by `simbiguity-physics`.
    pub fn material_id(self) -> &'static str {
        match self {
            Self::Stone => "granite",
            Self::Oak => "oak",
            Self::Carpet => "wool-carpet",
        }
    }

    /// Floor restitution for rigid-body bounces.
    pub(crate) fn restitution(self) -> f64 {
        match self {
            Self::Stone => 0.22,
            Self::Oak => 0.30,
            Self::Carpet => 0.12,
        }
    }

    /// Floor PBR look.
    fn render_material(self) -> Material {
        use simbiguity_render::{catalog_material, Finish};
        match self {
            Self::Stone => catalog_material("granite", Finish::Raw, 0.0, 1).with_roughness(0.45),
            Self::Oak => catalog_material("oak", Finish::Raw, 0.0, 2).with_roughness(0.55),
            Self::Carpet => {
                catalog_material("wool-carpet", Finish::Raw, 0.0, 3).with_roughness(0.96)
            }
        }
    }
}

/// Selectable showcase scenes in the Breakage demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakagePreset {
    /// Glass knocked off a 0.75 m table onto granite stone (shatters).
    GlassOnStone,
    /// Same glass knocked off the 0.75 m table onto wool carpet (survives).
    GlassOnCarpet,
    /// Porcelain cups dropped from three heights: chip → split → shatter.
    PorcelainHeights,
    /// Steel ball launched through a framed glass window pane.
    WindowPane,
    /// Interactive drop bench: glass, porcelain and brass cups from a slider height.
    DropBench,
}

impl BreakagePreset {
    /// Maps a numeric ABI index (`0..=4`) to a preset.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::GlassOnStone),
            1 => Some(Self::GlassOnCarpet),
            2 => Some(Self::PorcelainHeights),
            3 => Some(Self::WindowPane),
            4 => Some(Self::DropBench),
            _ => None,
        }
    }

    /// Default floor for this preset.
    pub fn default_floor(self) -> FloorKind {
        match self {
            Self::GlassOnStone | Self::WindowPane | Self::DropBench => FloorKind::Stone,
            Self::GlassOnCarpet => FloorKind::Carpet,
            Self::PorcelainHeights => FloorKind::Oak,
        }
    }
}

/// Interactive 3D Brittle Fracture demo session.
pub struct Breakage {
    world: World,
    preset: BreakagePreset,
    floor: FloorKind,
    drop_height: f64,
    seed: u64,
    clock: FixedClock,
    /// Pauses simulation stepping when `true`.
    pub paused: bool,
    elapsed: f64,
    fracture_count: usize,
    peak_stress_mpa: f64,
    strength_mpa: f64,
    impact_energy_j: f64,
    /// Cached convex polyhedron triangles per `world.bodies` slot (populated lazily
    /// when a body becomes a `Shape::Hull` shard).
    hull_cache: Vec<Option<Vec<[Vec3; 3]>>>,
    /// Static scenery primitive meshes.
    cuboid_mesh: MeshId,
    sphere_mesh: MeshId,
    cylinder_mesh: MeshId,
    /// Dynamic shard meshes updated each frame via `UpdateMesh`.
    glass_shards_mesh: MeshId,
    porcelain_shards_mesh: MeshId,
    /// Number of static scenery nodes preserved before dynamic bodies.
    static_nodes: usize,
    /// Renderable 3D scene.
    pub scene: Scene,
    /// Orbit camera controlled by pointer drag and scroll.
    pub camera: OrbitCamera,
    frame_buf: FrameBuf,
    commands: CommandBuffer,
    drawn_size: (u32, u32),
    still_frames: u32,
}

impl Breakage {
    /// Creates a new Breakage demo starting on the Glass-on-Stone preset.
    pub fn new() -> Result<Self, PhysicsError> {
        let mut s = Self {
            world: World::new(),
            preset: BreakagePreset::GlassOnStone,
            floor: FloorKind::Stone,
            drop_height: 0.75,
            seed: 42,
            clock: FixedClock::new(Seconds::from_hz(STEP_HZ)),
            paused: true,
            elapsed: 0.0,
            fracture_count: 0,
            peak_stress_mpa: 0.0,
            strength_mpa: 0.0,
            impact_energy_j: 0.0,
            hull_cache: Vec::new(),
            cuboid_mesh: MeshId(0),
            sphere_mesh: MeshId(1),
            cylinder_mesh: MeshId(2),
            glass_shards_mesh: MeshId(3),
            porcelain_shards_mesh: MeshId(4),
            static_nodes: 0,
            scene: Scene::new(),
            camera: OrbitCamera::default(),
            frame_buf: FrameBuf::new(),
            commands: CommandBuffer::new(),
            drawn_size: (0, 0),
            still_frames: 0,
        };
        s.load_preset(BreakagePreset::GlassOnStone)?;
        Ok(s)
    }

    /// Switches to `preset`, resetting floor to the preset's default and
    /// fast-forwarding deterministically to the showcase moment.
    pub fn load_preset(&mut self, preset: BreakagePreset) -> Result<(), PhysicsError> {
        self.preset = preset;
        self.floor = preset.default_floor();
        self.rebuild(true)
    }

    /// Updates the drop height (clamped to `0.10..=2.50` m) and restarts the
    /// active scene.
    pub fn set_drop_height(&mut self, height_m: f64) -> Result<(), PhysicsError> {
        if height_m.is_finite() {
            self.drop_height = height_m.clamp(0.10, 2.50);
        }
        self.rebuild(false)
    }

    /// Changes the floor material and restarts the active scene.
    pub fn set_floor(&mut self, floor: FloorKind) -> Result<(), PhysicsError> {
        self.floor = floor;
        self.rebuild(false)
    }

    /// Sets the deterministic Weibull & Voronoi seed and restarts the scene.
    pub fn set_seed(&mut self, seed: u64) -> Result<(), PhysicsError> {
        self.seed = seed.max(1);
        self.rebuild(false)
    }

    /// Resets and drops the active scene live from `t = 0`.
    pub fn reset_live(&mut self) -> Result<(), PhysicsError> {
        self.rebuild(false)?;
        self.paused = false;
        Ok(())
    }

    /// Fast-forwards the active scene by `steps` fixed steps from `t = 0`.
    pub fn seek_steps(&mut self, steps: usize) -> Result<(), PhysicsError> {
        self.rebuild(false)?;
        self.step_fixed(steps)?;
        self.sync_scene();
        Ok(())
    }

    /// Rebuilds world, scenery and shard meshes for the current preset/params.
    fn rebuild(&mut self, showcase_fast_forward: bool) -> Result<(), PhysicsError> {
        self.clock = FixedClock::new(Seconds::from_hz(STEP_HZ));
        self.elapsed = 0.0;
        self.fracture_count = 0;
        self.peak_stress_mpa = 0.0;
        self.strength_mpa = 0.0;
        self.impact_energy_j = 0.0;
        self.still_frames = 0;
        self.drawn_size = (0, 0);
        self.hull_cache.clear();

        let (world, camera) = build_world(self.preset, self.floor, self.drop_height, self.seed)?;
        self.world = world;
        self.camera = camera;
        self.build_scene();

        if showcase_fast_forward {
            self.step_fixed(showcase_steps(self.preset))?;
            self.paused = true;
        } else {
            self.paused = false;
        }
        self.sync_scene();
        Ok(())
    }

    fn build_scene(&mut self) {
        let mut scene = Scene::new();
        scene.clear = [0.09, 0.10, 0.13, 1.0];
        scene.ambient_lux = 155.0;
        scene.ev100 = 7.5;
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.45, 0.92, 0.60).normalize().unwrap_or(Vec3::Y),
            lux: 340.0,
            color: [1.0, 0.97, 0.92],
        });

        self.cuboid_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        self.sphere_mesh = scene.add_mesh(Mesh::sphere(1.0, 20, 28));
        self.cylinder_mesh = scene.add_mesh(Mesh::cylinder(1.0, 1.0, 24));
        self.glass_shards_mesh = scene.add_mesh(empty_shard_mesh());
        self.porcelain_shards_mesh = scene.add_mesh(empty_shard_mesh());
        scene.dynamic_meshes.push(self.glass_shards_mesh);
        scene.dynamic_meshes.push(self.porcelain_shards_mesh);

        // Floor slab.
        let floor_mat = self.floor.render_material();
        scene.add_node(
            self.cuboid_mesh,
            Mat4::translation(Vec3::new(0.0, -0.025, 0.0)) * Mat4::scale(Vec3::new(6.0, 0.05, 6.0)),
            floor_mat,
        );

        add_preset_scenery(&mut scene, self.cuboid_mesh, self.preset, self.drop_height);

        Look::realistic().apply_to_scene(&mut scene);
        self.static_nodes = scene.nodes.len();
        self.scene = scene;
    }

    fn step_fixed(&mut self, count: usize) -> Result<(), PhysicsError> {
        let dt = 1.0 / STEP_HZ;
        for _ in 0..count {
            self.world.step(dt)?;
            self.elapsed += dt;
            for ev in &self.world.fracture_events {
                self.fracture_count += 1;
                let stress_mpa = ev.peak_stress / 1.0e6;
                if stress_mpa > self.peak_stress_mpa {
                    self.peak_stress_mpa = stress_mpa;
                    self.strength_mpa = ev.strength / 1.0e6;
                }
                self.impact_energy_j += ev.energy;
                // Invalidate cached hull triangles for replaced body index.
                if ev.body < self.hull_cache.len() {
                    self.hull_cache[ev.body] = None;
                }
            }
        }
        Ok(())
    }

    /// Advances the simulation by `real_dt` wall-clock seconds using the fixed
    /// 60 Hz clock; returns the number of physics steps executed.
    pub fn frame(&mut self, real_dt: f64) -> Result<u32, PhysicsError> {
        if self.paused || !real_dt.is_finite() || real_dt <= 0.0 {
            return Ok(0);
        }
        let count = self.clock.advance(Seconds(real_dt.min(0.1)));
        if count.steps > 0 {
            self.step_fixed(count.steps as usize)?;
            self.still_frames = 0;
            self.sync_scene();
        }
        Ok(count.steps)
    }

    /// Pauses or resumes the simulation.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.still_frames = 0;
    }

    /// Orbits the camera by `(dyaw, dpitch)` radians.
    pub fn orbit(&mut self, dyaw: f64, dpitch: f64) {
        self.camera.yaw += dyaw;
        self.camera.pitch = (self.camera.pitch + dpitch).clamp(-1.35, 1.35);
        self.still_frames = 0;
    }

    /// Zooms the camera by `factor`.
    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.camera.distance = (self.camera.distance * factor).clamp(0.4, 8.0);
            self.still_frames = 0;
        }
    }

    /// Returns `true` when redrawing at `width × height` would duplicate the
    /// last rendered frame.
    pub fn idle(&self, width: u32, height: u32) -> bool {
        self.paused && self.still_frames >= 1 && self.drawn_size == (width, height)
    }

    /// Rebuilds dynamic scene nodes and packs convex Voronoi shard triangles.
    fn sync_scene(&mut self) {
        self.scene.nodes.truncate(self.static_nodes);

        if self.hull_cache.len() < self.world.bodies.len() {
            self.hull_cache.resize(self.world.bodies.len(), None);
        }

        let mut glass_verts: Vec<f32> = Vec::with_capacity(MAX_SHARD_TRIS * 18);
        let mut porcelain_verts: Vec<f32> = Vec::with_capacity(MAX_SHARD_TRIS * 18);

        for (idx, body) in self.world.bodies.iter().enumerate() {
            let mat = body_render_material(body.material);
            let xform = Mat4::translation(body.position) * Mat4::rotation(body.orientation);
            match &body.shape {
                Shape::Sphere { r } => {
                    self.scene.add_node(
                        self.sphere_mesh,
                        xform * Mat4::scale(Vec3::new(*r, *r, *r)),
                        mat,
                    );
                }
                Shape::Box { half_extents } => {
                    let size = *half_extents * 2.0;
                    // Draw intact glass/porcelain/brass cups as sleek cylinders;
                    // keep tabletop, sill and window pane as crisp boxes.
                    let is_cup = matches!(body.material, Some("glass" | "porcelain" | "brass"))
                        && !body.kinematic
                        && (half_extents.x - half_extents.z).abs() < 0.015;
                    if is_cup {
                        self.scene.add_node(
                            self.cylinder_mesh,
                            xform
                                * Mat4::scale(Vec3::new(
                                    half_extents.x,
                                    half_extents.y * 2.0,
                                    half_extents.z,
                                )),
                            mat,
                        );
                    } else {
                        self.scene
                            .add_node(self.cuboid_mesh, xform * Mat4::scale(size), mat);
                    }
                }
                Shape::Capsule { half_height, r } => {
                    self.scene.add_node(
                        self.cylinder_mesh,
                        xform * Mat4::scale(Vec3::new(*r, (half_height + r) * 2.0, *r)),
                        mat,
                    );
                }
                Shape::Hull { points } => {
                    let tris = self.hull_cache[idx].get_or_insert_with(|| {
                        ConvexPolyhedron::from_points(points)
                            .map(|p| p.triangles())
                            .unwrap_or_default()
                    });
                    let target = match body.material {
                        Some("porcelain") => &mut porcelain_verts,
                        _ => &mut glass_verts,
                    };
                    for tri in tris.iter() {
                        if target.len() + 18 > MAX_SHARD_TRIS * 18 {
                            break;
                        }
                        let a = body.to_world(tri[0]);
                        let b = body.to_world(tri[1]);
                        let c = body.to_world(tri[2]);
                        let n = (b - a).cross(c - a).normalize().unwrap_or(Vec3::Y);
                        for v in [a, b, c] {
                            target.extend_from_slice(&[
                                v.x as f32, v.y as f32, v.z as f32, n.x as f32, n.y as f32,
                                n.z as f32,
                            ]);
                        }
                    }
                }
            }
        }

        // Pad dynamic shard buffers to fixed capacity and attach draw nodes.
        let glass_used = !glass_verts.is_empty();
        glass_verts.resize(MAX_SHARD_TRIS * 18, 0.0);
        self.scene.meshes[self.glass_shards_mesh.0 as usize].vertices = glass_verts;
        if glass_used {
            self.scene.add_node(
                self.glass_shards_mesh,
                Mat4::IDENTITY,
                body_render_material(Some("glass")),
            );
        }

        let porcelain_used = !porcelain_verts.is_empty();
        porcelain_verts.resize(MAX_SHARD_TRIS * 18, 0.0);
        self.scene.meshes[self.porcelain_shards_mesh.0 as usize].vertices = porcelain_verts;
        if porcelain_used {
            self.scene.add_node(
                self.porcelain_shards_mesh,
                Mat4::IDENTITY,
                body_render_material(Some("porcelain")),
            );
        }
    }

    /// Encodes a render frame at `width × height` into the internal command buffer.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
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

    /// Last encoded draw command words.
    pub fn commands(&self) -> &[u32] {
        self.commands.words()
    }

    /// Read-only view of the underlying physics world.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Current live measurements for the UI readout panel.
    pub fn readouts(&self) -> BreakageReadouts {
        collect_readouts(
            &self.world,
            self.elapsed,
            self.drop_height,
            self.floor,
            self.fracture_count,
            self.peak_stress_mpa,
            self.strength_mpa,
            self.impact_energy_j,
        )
    }

    /// Deterministic 64-bit FNV-1a hash of every dynamic body's position and
    /// mass, verifying bit-identical native and WASM fracture runs.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in &self.world.bodies {
            for v in [b.position.x, b.position.y, b.position.z, b.mass] {
                for byte in v.to_bits().to_le_bytes() {
                    h ^= u64::from(byte);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        h
    }
}

fn empty_shard_mesh() -> Mesh {
    let vert_count = MAX_SHARD_TRIS * 3;
    Mesh {
        vertices: vec![0.0_f32; vert_count * 6],
        indices: (0..vert_count as u32).collect(),
        surface: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Glass knocked off a 0.75 m table shatters on granite stone and survives
    /// intact on wool carpet with the exact same seed.
    #[test]
    fn glass_shatters_on_stone_and_survives_on_carpet() {
        let mut demo = Breakage::new().unwrap();
        let r_stone = demo.readouts();
        assert!(
            r_stone.glass_pieces > 1.0,
            "expected glass shards on stone, got {}",
            r_stone.glass_pieces
        );
        assert!(r_stone.fracture_count >= 1.0);
        assert!(r_stone.peak_stress_mpa > r_stone.strength_mpa);
        assert!(!demo.encode(320, 200).is_empty());
        assert!(demo.idle(320, 200));

        demo.load_preset(BreakagePreset::GlassOnCarpet).unwrap();
        let r_carpet = demo.readouts();
        assert_eq!(r_carpet.glass_pieces, 1.0);
        assert_eq!(r_carpet.fracture_count, 0.0);
        assert_eq!(r_carpet.floor_id, 2.0);
    }

    /// Porcelain heights preset breaks cups cleanly, window pane shatters from
    /// the steel ball, and the drop bench breaks glass/porcelain while leaving
    /// brass intact.
    #[test]
    fn porcelain_window_and_drop_bench_presets_behave_physically() {
        let mut demo = Breakage::new().unwrap();

        demo.load_preset(BreakagePreset::PorcelainHeights).unwrap();
        let rp = demo.readouts();
        assert!(rp.porcelain_pieces > 3.0);
        assert!(rp.fracture_count >= 1.0);

        demo.load_preset(BreakagePreset::WindowPane).unwrap();
        let rw = demo.readouts();
        assert!(rw.glass_pieces > 1.0);
        assert!(rw.fracture_count >= 1.0);

        demo.load_preset(BreakagePreset::DropBench).unwrap();
        let rb = demo.readouts();
        assert!(rb.glass_pieces > 1.0);
        assert_eq!(rb.brass_pieces, 1.0);
    }

    /// Interactive controls (drop height, floor, seed, seek, drop, pause,
    /// orbit, zoom) update state cleanly and keep deterministic hashing.
    #[test]
    fn controls_and_determinism_hash() {
        let mut a = Breakage::new().unwrap();
        let mut b = Breakage::new().unwrap();
        assert_eq!(a.state_hash(), b.state_hash());

        a.load_preset(BreakagePreset::DropBench).unwrap();
        a.set_floor(FloorKind::Oak).unwrap();
        a.set_drop_height(1.5).unwrap();
        a.set_seed(99).unwrap();
        a.seek_steps(40).unwrap();
        let ra = a.readouts();
        assert_eq!(ra.floor_id, 1.0);
        assert!((ra.drop_height - 1.5).abs() < 1e-12);
        assert_eq!(ra.brass_pieces, 1.0);
        assert!(ra.slot(0).is_some());
        assert!(ra.slot(10).is_some());
        assert!(ra.slot(11).is_none());

        a.reset_live().unwrap();
        assert!(!a.paused);
        assert!(a.frame(1.0 / 30.0).unwrap() >= 1);
        a.set_paused(true);
        assert_eq!(a.frame(1.0 / 30.0).unwrap(), 0);
        let yaw0 = a.camera.yaw;
        let dist0 = a.camera.distance;
        a.orbit(0.25, 0.1);
        a.zoom(1.1);
        assert!((a.camera.yaw - (yaw0 + 0.25)).abs() < 1e-12);
        assert!((a.camera.distance - dist0 * 1.1).abs() < 1e-12);
        assert!(!a.world().bodies.is_empty());

        assert_eq!(FloorKind::from_index(0), Some(FloorKind::Stone));
        assert_eq!(FloorKind::from_index(1), Some(FloorKind::Oak));
        assert_eq!(FloorKind::from_index(2), Some(FloorKind::Carpet));
        assert_eq!(FloorKind::from_index(9), None);
        assert_eq!(
            BreakagePreset::from_index(4),
            Some(BreakagePreset::DropBench)
        );
        assert_eq!(BreakagePreset::from_index(9), None);
        assert_eq!(
            BreakagePreset::GlassOnStone.default_floor(),
            FloorKind::Stone
        );
        assert_eq!(
            BreakagePreset::GlassOnCarpet.default_floor(),
            FloorKind::Carpet
        );
        assert_eq!(
            BreakagePreset::PorcelainHeights.default_floor(),
            FloorKind::Oak
        );
        assert_eq!(BreakagePreset::WindowPane.default_floor(), FloorKind::Stone);
        assert_eq!(BreakagePreset::DropBench.default_floor(), FloorKind::Stone);
        b.encode(200, 150);
        assert!(!b.commands().is_empty());
    }
}
