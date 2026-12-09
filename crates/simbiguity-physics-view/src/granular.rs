//! Interactive 3D Granular Materials demo ([`GranularDemo`]):
//!
//! 1. **Hourglass** — Dry sand flowing at a steady Beverloo rate through a
//!    narrow glass neck into a growing lower cone.
//! 2. **Sand pile** — Dry sand, wet sand, crushed gravel, granulated sugar or
//!    garden soil poured through a brass funnel into a cone at its cited angle
//!    of repose.
//! 3. **Dry vs damp sand** — Identical sand cylinders released side by side:
//!    dry sand slumps to ~34° while damp sand holds a steep cohesive wall until
//!    dried out with the moisture slider.
//! 4. **Beach footprints** — A wide deformable sandy beach ([`GroundField`])
//!    where a walking character ([`CharacterController`]) leaves volume-conserving
//!    left and right footprints with raised rims.
//! 5. **Ball crater** — A heavy steel sphere dropped into a sand bed with
//!    two-way BVH-accelerated rigid-body coupling, carving a circular crater.

mod readouts;
mod scenes;

pub use readouts::GranularReadouts;

use core::f64::consts::PI;

use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::float::sin;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::character::{CharacterController, CharacterInput};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::granular::granular_material_info;
use simbiguity_physics::ground_field::GroundField;
use simbiguity_physics::World;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Instances, Light, LightSource, Look, Material, Mesh,
    MeshId, OrbitCamera, Scene,
};

use readouts::collect_readouts;
use scenes::{add_preset_scenery, build_world, showcase_steps};

/// Physics steps per second for the Granular demo.
pub const STEP_HZ: f64 = 60.0;

/// Selectable granular catalog material in the demo UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GranularMaterialKind {
    /// Dry quartz sand (`"dry-sand"`, 34° repose).
    DrySand,
    /// Damp/wet beach sand (`"wet-sand"`, 45° repose, cohesive).
    WetSand,
    /// Crushed angular gravel (`"gravel"`, 40° repose).
    Gravel,
    /// Granulated sugar (`"sugar"`, 32° repose).
    Sugar,
    /// Garden soil (`"soil"`, 38° repose, lightly damp).
    Soil,
}

impl GranularMaterialKind {
    /// Maps a numeric ABI index (`0..=4`) to a granular material.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::DrySand),
            1 => Some(Self::WetSand),
            2 => Some(Self::Gravel),
            3 => Some(Self::Sugar),
            4 => Some(Self::Soil),
            _ => None,
        }
    }

    /// Numeric ABI index (`0..=4`).
    pub fn index(self) -> u32 {
        match self {
            Self::DrySand => 0,
            Self::WetSand => 1,
            Self::Gravel => 2,
            Self::Sugar => 3,
            Self::Soil => 4,
        }
    }

    /// Catalog material id in `simbiguity-materials`.
    pub fn id(self) -> &'static str {
        match self {
            Self::DrySand => "dry-sand",
            Self::WetSand => "wet-sand",
            Self::Gravel => "gravel",
            Self::Sugar => "sugar",
            Self::Soil => "soil",
        }
    }

    /// Default moisture for this material.
    pub fn default_moisture(self) -> f64 {
        granular_material_info(self.id()).map_or(0.0, |(_, m, _)| m)
    }

    /// Cited static angle of repose in degrees.
    pub fn catalog_repose_deg(self) -> f64 {
        granular_material_info(self.id()).map_or(34.0, |(a, _, _)| a * 180.0 / PI)
    }
}

/// Selectable showcase scenes in the Granular Materials demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GranularPreset {
    /// Glass-and-brass hourglass running at a steady Beverloo flow rate.
    Hourglass,
    /// Sand, gravel, sugar or soil poured into a cone at its angle of repose.
    SandPile,
    /// Dry 34° cone beside a damp sandcastle holding a steeper wall.
    DampSand,
    /// Walking character leaving volume-conserving footprints on a beach patch.
    BeachWalk,
    /// Heavy steel ball dropped into a sand bed, carving a circular crater.
    BallCrater,
}

impl GranularPreset {
    /// Maps a numeric ABI index (`0..=4`) to a preset.
    pub fn from_index(i: u32) -> Option<Self> {
        match i {
            0 => Some(Self::Hourglass),
            1 => Some(Self::SandPile),
            2 => Some(Self::DampSand),
            3 => Some(Self::BeachWalk),
            4 => Some(Self::BallCrater),
            _ => None,
        }
    }

    /// Numeric ABI index (`0..=4`).
    pub fn index(self) -> u32 {
        match self {
            Self::Hourglass => 0,
            Self::SandPile => 1,
            Self::DampSand => 2,
            Self::BeachWalk => 3,
            Self::BallCrater => 4,
        }
    }
}

/// Interactive 3D Granular Materials demo session.
pub struct GranularDemo {
    world: World,
    preset: GranularPreset,
    material: GranularMaterialKind,
    moisture: f64,
    clock: FixedClock,
    /// Pauses simulation stepping when `true`.
    pub paused: bool,
    elapsed: f64,
    /// Walking character for the Beach Walk preset.
    walker: Option<CharacterController>,
    /// User walk wish direction `(fx, fz)` for Beach Walk (`None` = auto-walk).
    walk_wish: Option<(f64, f64)>,
    /// Cumulative footprint volume displaced on the beach, m³.
    footprint_displaced_m3: f64,
    /// Initial beach volume for conservation readout, m³.
    initial_field_volume: f64,
    /// Static & dynamic mesh handles in `scene`.
    cuboid_mesh: MeshId,
    sphere_mesh: MeshId,
    grain_mesh: MeshId,
    cylinder_mesh: MeshId,
    glass_mesh: Option<MeshId>,
    funnel_mesh: Option<MeshId>,
    ground_field_mesh: Option<MeshId>,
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

impl GranularDemo {
    /// Creates a new Granular Materials demo starting on the Hourglass preset.
    pub fn new() -> Result<Self, PhysicsError> {
        let mut s = Self {
            world: World::new(),
            preset: GranularPreset::Hourglass,
            material: GranularMaterialKind::DrySand,
            moisture: 0.0,
            clock: FixedClock::new(Seconds::from_hz(STEP_HZ)),
            paused: true,
            elapsed: 0.0,
            walker: None,
            walk_wish: None,
            footprint_displaced_m3: 0.0,
            initial_field_volume: 0.0,
            cuboid_mesh: MeshId(0),
            sphere_mesh: MeshId(1),
            grain_mesh: MeshId(2),
            cylinder_mesh: MeshId(3),
            glass_mesh: None,
            funnel_mesh: None,
            ground_field_mesh: None,
            static_nodes: 0,
            scene: Scene::new(),
            camera: OrbitCamera::default(),
            frame_buf: FrameBuf::new(),
            commands: CommandBuffer::new(),
            drawn_size: (0, 0),
            still_frames: 0,
        };
        s.load_preset(GranularPreset::Hourglass)?;
        Ok(s)
    }

    /// Switches to `preset`, fast-forwarding deterministically to its showcase frame.
    pub fn load_preset(&mut self, preset: GranularPreset) -> Result<(), PhysicsError> {
        self.preset = preset;
        self.moisture = match preset {
            GranularPreset::DampSand => 0.25,
            _ => self.material.default_moisture(),
        };
        self.walk_wish = None;
        self.rebuild(true)
    }

    /// Switches the granular catalog material and restarts the active scene.
    pub fn set_material(&mut self, mat: GranularMaterialKind) -> Result<(), PhysicsError> {
        self.material = mat;
        self.moisture = if self.preset == GranularPreset::DampSand {
            mat.default_moisture().max(0.38)
        } else {
            mat.default_moisture()
        };
        self.rebuild(false)
    }

    /// Updates live moisture (`0..=1`) on active granular sets and height fields
    /// without resetting the scene (so drying a damp sandcastle lets it slump live!).
    pub fn set_moisture(&mut self, moisture: f64) -> Result<(), PhysicsError> {
        if !moisture.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        let m = moisture.clamp(0.0, 1.0);
        self.moisture = m;
        match self.preset {
            GranularPreset::DampSand => {
                // Keep left reference pile dry; update right damp sandcastle live.
                if let Some(gs) = self.world.grain_sets.get_mut(1) {
                    gs.set_moisture(m)?;
                }
            }
            _ => {
                for gs in &mut self.world.grain_sets {
                    gs.set_moisture(m)?;
                }
                for gf in &mut self.world.ground_fields {
                    gf.moisture = m;
                }
            }
        }
        self.still_frames = 0;
        self.sync_scene();
        Ok(())
    }

    /// Sets interactive walk direction `(fx, fz)` in Beach Walk mode (or clears
    /// manual steering back to auto-walk when both are zero).
    pub fn set_walk(&mut self, fx: f64, fz: f64) {
        if fx.is_finite() && fz.is_finite() && (fx * fx + fz * fz) > 1e-4 {
            self.walk_wish = Some((fx, fz));
        } else {
            self.walk_wish = None;
        }
        self.still_frames = 0;
    }

    /// Restarts the current preset live from `t = 0`.
    pub fn reset_live(&mut self) -> Result<(), PhysicsError> {
        self.rebuild(false)?;
        self.paused = false;
        Ok(())
    }

    /// Deterministically seeks `steps` fixed steps from `t = 0`.
    pub fn seek_steps(&mut self, steps: usize) -> Result<(), PhysicsError> {
        self.rebuild(false)?;
        self.step_fixed(steps)?;
        self.sync_scene();
        Ok(())
    }

    /// Pauses or resumes live simulation stepping.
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
            self.camera.distance = (self.camera.distance * factor).clamp(0.35, 9.0);
            self.still_frames = 0;
        }
    }

    /// Advances by `real_dt` wall-clock seconds via the fixed clock.
    pub fn frame(&mut self, real_dt: f64) -> Result<usize, PhysicsError> {
        if self.paused || !real_dt.is_finite() || real_dt <= 0.0 {
            return Ok(0);
        }
        let count = self.clock.advance(Seconds(real_dt.min(0.05)));
        let steps = count.steps as usize;
        if steps > 0 {
            self.step_fixed(steps)?;
            self.sync_scene();
            self.still_frames = 0;
        }
        Ok(steps)
    }

    /// `true` when redrawing at `width × height` would repeat the last frame.
    pub fn is_idle(&self, width: u32, height: u32) -> bool {
        self.paused && self.drawn_size == (width, height) && self.still_frames >= 2
    }

    /// Encodes one draw-command frame for a `width × height` canvas.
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
        } else {
            self.still_frames = 0;
        }
        self.commands.words()
    }

    /// Last encoded command buffer words.
    pub fn commands(&self) -> &[u32] {
        self.commands.words()
    }

    /// Current live measurements for the demo UI panel.
    pub fn readouts(&self) -> GranularReadouts {
        collect_readouts(
            &self.world,
            self.preset,
            self.material,
            self.moisture,
            self.elapsed,
            self.footprint_displaced_m3,
            self.initial_field_volume,
        )
    }

    /// Deterministic 64-bit hash of the active granular state.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for gs in &self.world.grain_sets {
            h ^= gs.state_hash();
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        for gf in &self.world.ground_fields {
            h ^= gf.state_hash();
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    fn rebuild(&mut self, showcase_fast_forward: bool) -> Result<(), PhysicsError> {
        self.clock = FixedClock::new(Seconds::from_hz(STEP_HZ));
        self.elapsed = 0.0;
        self.footprint_displaced_m3 = 0.0;
        self.still_frames = 0;
        self.drawn_size = (0, 0);

        let built = build_world(self.preset, self.material, self.moisture)?;
        self.world = built.world;
        self.camera = built.camera;
        self.walker = built.walker;
        self.initial_field_volume = built.initial_field_volume;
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
        scene.clear = match self.preset {
            GranularPreset::BeachWalk => [0.58, 0.76, 0.92, 1.0],
            _ => [0.09, 0.10, 0.13, 1.0],
        };
        scene.light = Light {
            direction: Vec3::new(0.55, 0.90, 0.45).normalize().unwrap_or(Vec3::Y),
            color: [1.0, 0.97, 0.90],
            ambient: 0.32,
        };
        scene.ambient_lux = 175.0;
        scene.ev100 = 7.4;
        scene.lights.push(LightSource::Sun {
            direction: scene.light.direction,
            lux: 360.0,
            color: [1.0, 0.97, 0.90],
        });

        self.cuboid_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        self.sphere_mesh = scene.add_mesh(Mesh::sphere(1.0, 16, 24));
        self.grain_mesh = scene.add_mesh(Mesh::sphere(1.0, 6, 8));
        self.cylinder_mesh = scene.add_mesh(Mesh::cylinder(1.0, 1.0, 24));

        let (glass_mesh, funnel_mesh, ground_field_mesh) = add_preset_scenery(
            &mut scene,
            &self.world,
            self.preset,
            self.material,
            self.moisture,
            self.cuboid_mesh,
            self.cylinder_mesh,
        );
        self.glass_mesh = glass_mesh;
        self.funnel_mesh = funnel_mesh;
        self.ground_field_mesh = ground_field_mesh;

        Look::realistic().apply_to_scene(&mut scene);
        self.static_nodes = scene.nodes.len();
        self.scene = scene;
    }

    fn step_fixed(&mut self, count: usize) -> Result<(), PhysicsError> {
        let dt = 1.0 / STEP_HZ;
        for _ in 0..count {
            self.world.step(dt)?;
            if let (Some(walker), Some(gf)) =
                (self.walker.as_mut(), self.world.ground_fields.first_mut())
            {
                let wish = match self.walk_wish {
                    Some((fx, fz)) => Vec3::new(fx, 0.0, fz),
                    None => {
                        // Gentle figure-S stroll across the sunlit beach patch.
                        let t = self.elapsed;
                        if t < 2.9 {
                            Vec3::new(0.76, 0.0, -0.62)
                        } else if t < 5.6 {
                            Vec3::new(-0.18, 0.0, 0.78)
                        } else {
                            Vec3::ZERO
                        }
                    }
                };
                let input = CharacterInput { wish };
                let d = walker.step_on_ground_field(&input, &[], gf, dt)?;
                self.footprint_displaced_m3 += d;
            }
            self.elapsed += dt;
        }
        Ok(())
    }

    fn sync_scene(&mut self) {
        self.scene.nodes.truncate(self.static_nodes);
        self.scene.instances.clear();

        // Instanced opaque lit grains for every GrainSet in the world.
        for gs in &self.world.grain_sets {
            if gs.is_empty() {
                continue;
            }
            let r = gs.radii[0];
            let mat = granular_catalog_material(gs.material, gs.moisture, 0).with_roughness(0.86);
            self.scene.instances.push(Instances {
                mesh: self.grain_mesh,
                material: mat,
                scale: r * 1.08,
                offsets: gs.positions.clone(),
            });
        }

        // Dynamic rigid bodies (e.g., brushed steel ball in BallCrater).
        let steel = simbiguity_render::catalog_material(
            "brushed-steel",
            simbiguity_render::Finish::Polished,
            0.0,
            1,
        )
        .with_roughness(0.24);
        for b in &self.world.bodies {
            let t = Mat4::translation(b.position) * Mat4::rotation(b.orientation);
            match b.shape {
                simbiguity_physics::rigid::Shape::Sphere { r } => {
                    self.scene.add_node(
                        self.sphere_mesh,
                        t * Mat4::scale(Vec3::new(r, r, r)),
                        steel,
                    );
                }
                _ => {
                    let s = b.shape.half_extents() * 2.0;
                    self.scene
                        .add_node(self.cuboid_mesh, t * Mat4::scale(s), steel);
                }
            }
        }

        // Update dynamic beach height-field mesh and draw walking figure.
        if let (Some(gf_id), Some(gf)) = (self.ground_field_mesh, self.world.ground_fields.first())
        {
            write_ground_field_mesh(gf, &mut self.scene.meshes[gf_id.0 as usize]);
            // Update beach albedo for live moisture changes.
            if let Some(node) = self.scene.nodes.get_mut(1) {
                node.material =
                    granular_catalog_material(Some(self.material.id()), self.moisture, 1)
                        .with_roughness(0.90 - 0.25 * (self.moisture as f32));
            }
        }
        if let Some(w) = &self.walker {
            use simbiguity_render::{catalog_material, Finish};
            let foot = w.position;
            let coat = catalog_material("cotton", Finish::Raw, 0.0, 2)
                .with_tint([0.22, 0.42, 0.70])
                .with_roughness(0.68);
            let trousers = catalog_material("cotton", Finish::Raw, 0.0, 3)
                .with_tint([0.28, 0.31, 0.38])
                .with_roughness(0.78);
            let skin = catalog_material("skin", Finish::Raw, 0.0, 4).with_roughness(0.55);
            let boot = catalog_material("leather", Finish::Raw, 0.0, 5).with_roughness(0.72);
            // Legs & boots
            let stride = sin(self.elapsed * 6.5) * 0.14;
            let heading = Vec3::new(w.velocity.x, 0.0, w.velocity.z)
                .normalize()
                .unwrap_or(Vec3::new(0.76, 0.0, -0.65).normalize().unwrap_or(Vec3::X));
            let right = Vec3::new(-heading.z, 0.0, heading.x);
            let left_foot = foot - right * 0.13 + heading * stride + Vec3::new(0.0, 0.06, 0.0);
            let right_foot = foot + right * 0.13 - heading * stride + Vec3::new(0.0, 0.06, 0.0);
            self.scene.add_node(
                self.cuboid_mesh,
                Mat4::translation(left_foot) * Mat4::scale(Vec3::new(0.11, 0.11, 0.20)),
                boot,
            );
            self.scene.add_node(
                self.cuboid_mesh,
                Mat4::translation(right_foot) * Mat4::scale(Vec3::new(0.11, 0.11, 0.20)),
                boot,
            );
            let left_leg =
                foot - right * 0.12 + heading * (stride * 0.5) + Vec3::new(0.0, 0.34, 0.0);
            let right_leg =
                foot + right * 0.12 - heading * (stride * 0.5) + Vec3::new(0.0, 0.34, 0.0);
            self.scene.add_node(
                self.cylinder_mesh,
                Mat4::translation(left_leg) * Mat4::scale(Vec3::new(0.075, 0.50, 0.075)),
                trousers,
            );
            self.scene.add_node(
                self.cylinder_mesh,
                Mat4::translation(right_leg) * Mat4::scale(Vec3::new(0.075, 0.50, 0.075)),
                trousers,
            );
            // Torso & head
            self.scene.add_node(
                self.cylinder_mesh,
                Mat4::translation(foot + Vec3::new(0.0, 0.90, 0.0))
                    * Mat4::scale(Vec3::new(0.19, 0.66, 0.19)),
                coat,
            );
            self.scene.add_node(
                self.sphere_mesh,
                Mat4::translation(foot + Vec3::new(0.0, 1.40, 0.0))
                    * Mat4::scale(Vec3::new(0.14, 0.15, 0.14)),
                skin,
            );
        }
    }
}

/// Writes (or updates in-place) a smooth triangle mesh representing `field`.
pub(crate) fn write_ground_field_mesh(field: &GroundField, mesh: &mut Mesh) {
    let (nx, nz) = field.dims();
    let cs = field.cell_size();
    let (ox, oz) = field.origin();
    let heights = field.heights();

    mesh.vertices.clear();
    mesh.vertices.reserve(nx * nz * 6);
    for iz in 0..nz {
        for ix in 0..nx {
            let x = ox + (ix as f64 + 0.5) * cs;
            let z = oz + (iz as f64 + 0.5) * cs;
            let y = heights[iz * nx + ix];
            let hl = heights[iz * nx + ix.saturating_sub(1)];
            let hr = heights[iz * nx + (ix + 1).min(nx - 1)];
            let hd = heights[iz.saturating_sub(1) * nx + ix];
            let hu = heights[(iz + 1).min(nz - 1) * nx + ix];
            let dx_span = if ix == 0 || ix + 1 == nx {
                cs
            } else {
                2.0 * cs
            };
            let dz_span = if iz == 0 || iz + 1 == nz {
                cs
            } else {
                2.0 * cs
            };
            let n = Vec3::new(-(hr - hl) / dx_span, 1.0, -(hu - hd) / dz_span)
                .normalize()
                .unwrap_or(Vec3::Y);
            mesh.vertices.extend_from_slice(&[
                x as f32, y as f32, z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
    }

    let expected_indices = (nx - 1) * (nz - 1) * 6;
    if mesh.indices.len() != expected_indices {
        mesh.indices.clear();
        mesh.indices.reserve(expected_indices);
        for iz in 0..(nz - 1) {
            for ix in 0..(nx - 1) {
                let a = (iz * nx + ix) as u32;
                let b = a + 1;
                let c = a + (nx as u32);
                let d = c + 1;
                // Counter-clockwise when viewed from +Y.
                mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }
}

/// Builds a catalog-backed PBR material for a granular bed/grain set,
/// darkening naturally with `moisture` (`0..=1`).
pub(crate) fn granular_catalog_material(
    material_id: Option<&str>,
    moisture: f64,
    seed: u64,
) -> Material {
    let id = material_id.unwrap_or("dry-sand");
    let wetness = if id == "wet-sand" {
        0.0
    } else {
        moisture.clamp(0.0, 1.0)
    };
    simbiguity_render::catalog_material(id, simbiguity_render::Finish::Raw, wetness, seed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PhysicsView;

    /// Every preset and material loads cleanly, encodes valid command buffers,
    /// produces deterministic state hashes, and exposes physical readouts.
    #[test]
    fn granular_demo_presets_and_controls_are_deterministic() {
        let mut a = GranularDemo::new().unwrap();
        let mut b = GranularDemo::new().unwrap();
        assert_eq!(a.state_hash() ^ b.state_hash(), 0);
        assert!(a.encode(320, 200).len() > 16);
        assert!(a.readouts().grain_count > 100.0);
        assert!(
            a.readouts().grains_passed > 200.0 && a.readouts().flow_rate_g_s > 10.0,
            "hourglass should pour actively, got passed={} flow={} g/s",
            a.readouts().grains_passed,
            a.readouts().flow_rate_g_s
        );

        // Switching across all 5 presets keeps valid meshes, readouts, and hashes.
        for idx in 0..=4 {
            let p = GranularPreset::from_index(idx).unwrap();
            a.load_preset(p).unwrap();
            b.load_preset(p).unwrap();
            assert_eq!(a.state_hash() ^ b.state_hash(), 0, "preset {p:?}");
            assert!(!a.encode(320, 200).is_empty(), "preset {p:?}");
            let r = a.readouts();
            assert!((r.preset_index - f64::from(idx)).abs() < 1e-9);
            if p == GranularPreset::DampSand {
                let damp_min_y = a.world.grain_sets[1]
                    .positions
                    .iter()
                    .map(|v| v.y)
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    damp_min_y < 0.025,
                    "damp sandcastle should rest on the floor, got min_y={damp_min_y}"
                );
            }
            if p == GranularPreset::BeachWalk {
                assert!(r.footprint_volume_l > 0.0);
                assert!(r.volume_error <= 1e-9);
            }
        }
        assert!(GranularPreset::from_index(99).is_none());

        // Material switching, live moisture updates, walking, orbit/zoom, reset/seek.
        assert_eq!(GranularMaterialKind::DrySand.default_moisture(), 0.0);
        assert!(GranularMaterialKind::WetSand.default_moisture() > 0.2);
        a.load_preset(GranularPreset::DampSand).unwrap();
        a.set_material(GranularMaterialKind::Gravel).unwrap();
        assert!((a.readouts().catalog_repose_deg - 40.0).abs() < 2.0);
        a.set_moisture(0.45).unwrap();
        assert!((a.readouts().moisture - 0.45).abs() < 1e-9);
        a.set_moisture(1.5).unwrap();
        assert!((a.readouts().moisture - 1.0).abs() < 1e-9);
        assert!(a.set_moisture(f64::NAN).is_err());

        a.load_preset(GranularPreset::BeachWalk).unwrap();
        a.set_walk(1.0, 0.0);
        a.set_paused(false);
        assert!(a.frame(1.0 / 30.0).unwrap() >= 1);
        a.set_walk(0.0, 0.0);
        a.orbit(0.1, 0.1);
        a.zoom(1.1);
        a.reset_live().unwrap();
        a.seek_steps(5).unwrap();
        a.set_paused(true);
        let _ = a.encode(320, 200);
        let _ = a.encode(320, 200);
        assert!(a.is_idle(320, 200));

        // PhysicsView::draw_granular renders grain sets and height fields onto a scene.
        let mut view = PhysicsView::new();
        view.draw_granular(&a.world);
        assert!(view.scene.meshes.len() >= 2);
    }
}
