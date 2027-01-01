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

mod config;
mod readouts;
mod render;
mod scenes;
#[cfg(test)]
mod tests;

pub use config::{BreakageConfig, BreakagePreset, FloorKind};
pub use readouts::BreakageReadouts;

use alloc::vec::Vec;

use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::Vec3;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::World;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, MaterialCache, MeshId, OrbitCamera, Scene,
    PREVIEW_TEXTURE_SIZE,
};

use crate::room_kit::FloorBatch;
use readouts::collect_readouts;
use scenes::{build_world, showcase_steps};

/// Physics steps per second for the Breakage demo.
pub const STEP_HZ: f64 = 60.0;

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
    /// Whether the furnished kitchen has already been placed into [`Self::scene`].
    kitchen_built: bool,
    /// Number of full furnished-kitchen scene builds performed by this session.
    kitchen_builds: usize,
    /// Number of static kitchen room nodes preserved before preset scenery.
    kitchen_nodes: usize,
    /// Placed floor batch metadata used to swap floor materials in place.
    floor_batches: Vec<FloorBatch>,
    /// Floor material currently applied to the kitchen floor nodes.
    built_floor: FloorKind,
    /// Procedural texture cache shared by the kitchen room and floor swaps.
    material_cache: MaterialCache,
    /// Fingerprint of the static preset scenery nodes currently in [`Self::scene`].
    scenery_fingerprint: u64,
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
        Self::with_config(BreakageConfig::default())
    }

    /// Creates a new Breakage demo directly in the state described by `config`
    /// with a single world and furnished-kitchen scene build.
    pub fn with_config(config: BreakageConfig) -> Result<Self, PhysicsError> {
        let cfg = config.resolve();
        let mut s = Self {
            world: World::new(),
            preset: cfg.preset,
            floor: cfg.floor,
            drop_height: cfg.drop_height,
            seed: cfg.seed,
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
            kitchen_built: false,
            kitchen_builds: 0,
            kitchen_nodes: 0,
            floor_batches: Vec::new(),
            built_floor: cfg.floor,
            material_cache: MaterialCache::new(PREVIEW_TEXTURE_SIZE),
            scenery_fingerprint: 0,
            static_nodes: 0,
            scene: Scene::new(),
            camera: OrbitCamera::default(),
            frame_buf: FrameBuf::with_shadow_cache(),
            commands: CommandBuffer::new(),
            drawn_size: (0, 0),
            still_frames: 0,
        };

        s.rebuild_with_steps(cfg.initial_steps, cfg.initial_paused)?;
        Ok(s)
    }

    /// Number of full furnished-kitchen builds performed over this session's lifetime.
    pub fn kitchen_build_count(&self) -> usize {
        self.kitchen_builds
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
        self.rebuild_with_steps(steps, false)
    }

    /// Rebuilds world, scenery and shard meshes for the current preset/params.
    fn rebuild(&mut self, showcase_fast_forward: bool) -> Result<(), PhysicsError> {
        let steps = if showcase_fast_forward {
            showcase_steps(self.preset)
        } else {
            0
        };
        self.rebuild_with_steps(steps, showcase_fast_forward)
    }

    fn rebuild_with_steps(&mut self, steps: usize, paused: bool) -> Result<(), PhysicsError> {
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

        if steps > 0 {
            self.step_fixed(steps)?;
        }
        self.paused = paused;
        self.sync_scene();
        Ok(())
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
                if ev.body.index() < self.hull_cache.len() {
                    self.hull_cache[ev.body.index()] = None;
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
