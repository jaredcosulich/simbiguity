//! The walkable room as one value: a first-person [`CharacterController`]
//! in the room from [`crate::walk_level`], stepped at a fixed 60 Hz, with a
//! ray cast from the eye that names (and highlights) whatever is under the
//! crosshair. The same triangles are drawn by the renderer and collided
//! with by physics. The `walk_*` exports in [`crate::walk`] drive it.
//!
//! Loose props ([`crate::props`]) live in a rigid-body [`World`] whose
//! static geometry is the same level meshes. The walker is in that world
//! too, as a kinematic capsule, so walking into a crate pushes it.

use std::vec::Vec;

use simbiguity_core::clock::{lerp, FixedClock};
use simbiguity_core::Seconds;
use simbiguity_geometry::Ray;
use simbiguity_materials::Finish;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::mesh_collider::ray_cast;
use simbiguity_physics::solver::{pair_friction, surface_of};
use simbiguity_physics::{
    CharacterController, CharacterInput, CharacterSettings, MeshCollider, PhysicsError, RigidBody,
    Shape, StaticBody, World,
};
use simbiguity_render::{
    encode_frame, AutoExposure, CommandBuffer, FirstPersonCamera, FrameBuf, LightSource, Look,
    Material, MaterialCache, Mesh, NodeId, Scene,
};

use crate::props::{piece_material, props};
use crate::walk_level::{level, START};

/// The controller's fixed step, seconds.
pub const WALK_STEP: f64 = 1.0 / 60.0;

/// How far the crosshair ray reaches, metres.
pub const REACH: f64 = 30.0;

/// How far a push reaches, metres (an arm's length and a bit).
pub const PUSH_REACH: f64 = 2.5;

/// The speed a push gives what it hits, m/s, up to [`PUSH_MAX_IMPULSE`].
pub const PUSH_SPEED: f64 = 3.5;

/// The largest push, N·s: a firm shove.
pub const PUSH_MAX_IMPULSE: f64 = 25.0;

/// Standard gravity, m/s².
pub const GRAVITY: f64 = 9.80665;

/// Values [`crate::walk::walk_readouts`] reports, in order (see
/// [`WalkView::readouts`]).
pub const WALK_READOUT_COUNT: usize = 17;

/// The colour a piece takes on while it is under the crosshair is its own
/// colour mixed this far toward [`HIGHLIGHT`].
const HIGHLIGHT_MIX: f32 = 0.55;
/// Warm yellow.
const HIGHLIGHT: [f32; 3] = [1.0, 0.82, 0.25];

/// The room, the walker and what they are looking at.
#[derive(Debug, Clone)]
pub struct WalkView {
    /// One collider per level piece.
    pub colliders: Vec<MeshCollider>,
    /// Each piece's name, by collider.
    pub labels: Vec<&'static str>,
    /// The walker.
    pub player: CharacterController,
    /// Heading, radians (0 faces −Z, positive turns left).
    pub yaw: f64,
    /// Up/down tilt, radians.
    pub pitch: f64,
    /// Walk input held now: forward (−1..1) and strafe (−1..1, + right).
    pub held: (f64, f64),
    /// What the crosshair is on and how far: a level piece (index into
    /// `colliders`) or, from `colliders.len()` on, a prop.
    pub target: Option<(usize, f64)>,
    /// The rigid bodies: body 0 is the walker's kinematic capsule, then
    /// one per prop. Its statics are the level pieces.
    pub world: World,
    /// Each prop's name, by prop (body `i + 1`).
    pub prop_labels: Vec<&'static str>,
    /// How wet the ramp is, 0 (dry) … 1 (soaked).
    pub ramp_wetness: f64,
    ramp: usize,
    pub(crate) scene: Scene,
    materials: MaterialCache,
    nodes: Vec<NodeId>,
    colors: Vec<[f32; 3]>,
    prop_nodes: Vec<NodeId>,
    prop_colors: Vec<[f32; 3]>,
    previous_bodies: Vec<(Vec3, Quat)>,
    clock: FixedClock,
    previous_eye: Vec3,
    alpha: f64,
    look: Look,
    buf: FrameBuf,
    pub(crate) out: CommandBuffer,
}

/// Textured, world-space triplanar catalog material for a level piece.
fn piece_catalog_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    label: &str,
    wetness: f64,
    seed: u64,
) -> Material {
    let mat = if label == "Floor" {
        cache.floorboards(scene, Finish::Raw, wetness, seed, true)
    } else {
        let id = piece_material(label);
        cache.material_triplanar(scene, id, Finish::Raw, wetness, seed)
    };
    let mat = mat.unwrap_or_else(|_| {
        simbiguity_render::catalog_material("concrete", Finish::Raw, wetness, seed)
    });
    if wetness <= 0.0 {
        mat.with_clearcoat(0.0, 0.0)
    } else {
        mat
    }
}

/// Textured catalog material for a loose prop (pine/oak crates, linen/leather books).
fn prop_catalog_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    id: &str,
    tint: [f32; 3],
    seed: u64,
) -> Material {
    let base = cache
        .material(scene, id, Finish::Raw, 0.0, seed)
        .unwrap_or_else(|_| simbiguity_render::catalog_material("pine", Finish::Raw, 0.0, seed));
    base.with_tint(tint)
}

impl WalkView {
    /// The room with the walker at [`START`], facing −Z.
    pub fn new() -> Result<WalkView, PhysicsError> {
        let mut scene = Scene::new();
        scene.clear = [0.35, 0.52, 0.82, 1.0];
        scene.ev100 = 9.0;
        scene.ambient_lux = 350.0;
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.45, 0.78, 0.43).normalize().unwrap_or(Vec3::Y),
            lux: 4_500.0,
            color: [1.0, 0.96, 0.88],
        });
        scene.lights.push(LightSource::Point {
            position: Vec3::new(-2.0, 2.8, 3.0),
            lumens: 2_200.0,
            range: 14.0,
            color: [1.0, 0.88, 0.70],
        });
        let mut materials = MaterialCache::new(simbiguity_render::PREVIEW_TEXTURE_SIZE);
        let mut colliders = Vec::new();
        let mut labels = Vec::new();
        let mut nodes = Vec::new();
        let mut colors = Vec::new();
        let mut world = World::new();
        world.gravity.acceleration = Vec3::new(0.0, -GRAVITY, 0.0);
        let mut ramp = 0;
        for (idx, piece) in level().into_iter().enumerate() {
            let draw_mesh = if piece.label.starts_with("Crate (") {
                let b = piece.mesh.bounds();
                let size = b.max - b.min;
                let centre = (b.min + b.max) * 0.5;
                let rounded = simbiguity_geometry::TriMesh::rounded_cuboid(size, 0.008, 4)
                    .transformed(&simbiguity_geometry::Transform::from_position(centre));
                Mesh::from_trimesh(&rounded)
            } else {
                Mesh::from_trimesh(&piece.mesh)
            };
            let mesh = scene.add_mesh(draw_mesh);
            let mat = piece_catalog_material(
                &mut materials,
                &mut scene,
                piece.label,
                0.0,
                idx as u64 + 1,
            );
            let base_color = mat.color;
            nodes.push(scene.add_node(mesh, Mat4::IDENTITY, mat));
            colors.push(base_color);
            labels.push(piece.label);
            let collider = MeshCollider::new(piece.mesh)?;
            if piece.label.starts_with("Ramp (") {
                ramp = colliders.len();
            }
            world
                .statics
                .push(StaticBody::new(collider.clone()).made_of(
                    piece_material(piece.label),
                    Finish::Raw,
                    0.0,
                )?);
            colliders.push(collider);
        }
        let player = CharacterController::new(START, CharacterSettings::default())?;
        world.bodies.push(RigidBody::new_kinematic(
            player_shape(&player),
            player_centre(&player),
        )?);

        // Bevelled unit cube for props (collision bodies stay exact boxes):
        // 0.012 radius on a 0.4 m crate yields a crisp ~5 mm rounded edge catching light.
        let cube = scene.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.012, 4));
        let mut prop_labels = Vec::new();
        let mut prop_nodes = Vec::new();
        let mut prop_colors = Vec::new();
        for p in props()? {
            prop_labels.push(p.label);
            let mat =
                prop_catalog_material(&mut materials, &mut scene, p.material, p.color, p.seed);
            prop_colors.push(mat.color);
            prop_nodes.push(scene.add_node(
                cube,
                body_transform(&p.body, p.body.position, p.body.orientation),
                mat,
            ));
            world.bodies.push(p.body);
        }
        let look = Look::realistic().with_auto_exposure(AutoExposure::from_ev100(scene.ev100));
        look.apply_to_scene(&mut scene);
        let previous_eye = player.eye();
        let previous_bodies = poses(&world);
        let mut v = WalkView {
            colliders,
            labels,
            player,
            yaw: 0.0,
            pitch: 0.0,
            held: (0.0, 0.0),
            target: None,
            world,
            prop_labels,
            ramp_wetness: 0.0,
            ramp,
            scene,
            materials,
            nodes,
            colors,
            prop_nodes,
            prop_colors,
            previous_bodies,
            clock: FixedClock::new(Seconds(WALK_STEP)),
            previous_eye,
            alpha: 1.0,
            look,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        v.place_bodies();
        v.aim();
        Ok(v)
    }

    /// Puts every prop back where it started, at rest, and dries the ramp.
    pub fn reset_props(&mut self) -> Result<(), PhysicsError> {
        self.world.bodies.truncate(1);
        for p in props()? {
            self.world.bodies.push(p.body);
        }
        self.world.contacts = Default::default();
        self.previous_bodies = poses(&self.world);
        self.set_ramp_wetness(0.0)?;
        self.place_bodies();
        Ok(())
    }

    /// Sets how wet the ramp is (0 dry … 1 soaked), updates its visual
    /// darkening and glossiness, and wakes every prop so a crate resting there
    /// feels the change.
    pub fn set_ramp_wetness(&mut self, wetness: f64) -> Result<(), PhysicsError> {
        let w = wetness.clamp(0.0, 1.0);
        let (_, _, _, scale) = surface_of(piece_material("Ramp"), Finish::Raw, w)?;
        if let Some(s) = self.world.statics.get_mut(self.ramp) {
            s.friction_scale = scale;
        }
        self.ramp_wetness = w;
        if let Some(&ramp_node) = self.nodes.get(self.ramp) {
            let label = self.labels.get(self.ramp).copied().unwrap_or("Ramp (20°)");
            let mat = piece_catalog_material(
                &mut self.materials,
                &mut self.scene,
                label,
                w,
                self.ramp as u64 + 1,
            );
            if let Some(slot) = self.colors.get_mut(self.ramp) {
                *slot = mat.color;
            }
            self.scene.node_mut(ramp_node).material = mat;
        }
        self.aim();
        for b in &mut self.world.bodies {
            b.wake();
        }
        Ok(())
    }

    /// The friction coefficient between the ramp and the oak crate on it.
    pub fn ramp_friction(&self) -> f64 {
        let crate_body = self.world.bodies.last();
        match (self.world.statics.get(self.ramp), crate_body) {
            (Some(s), Some(b)) => {
                pair_friction(
                    (s.material, s.friction, s.friction_kinetic, s.friction_scale),
                    (b.material, b.friction, b.friction_kinetic, b.friction_scale),
                )
                .0
            }
            _ => 0.0,
        }
    }

    /// Pushes the prop under the crosshair, if one is within
    /// [`PUSH_REACH`]: an impulse along the line of sight at the point
    /// looked at. Returns whether something was pushed.
    pub fn push(&mut self) -> bool {
        let Some((i, d)) = self.target else {
            return false;
        };
        let Some(prop) = i.checked_sub(self.colliders.len()) else {
            return false;
        };
        if d > PUSH_REACH {
            return false;
        }
        let cam = FirstPersonCamera {
            position: self.player.eye(),
            ..self.camera()
        };
        let look = cam.forward();
        let point = cam.position + look * d;
        // Push level, the way the walker is facing: a downward shove would
        // only press the thing into what it stands on.
        let dir = Vec3::new(look.x, 0.0, look.z).normalize().unwrap_or(look);
        let Some(body) = self.world.bodies.get_mut(prop + 1) else {
            return false;
        };
        let j = (body.mass * PUSH_SPEED).min(PUSH_MAX_IMPULSE);
        body.apply_impulse(dir * j, point);
        true
    }

    /// Puts every prop's drawing where its body is, between the last two
    /// steps by the clock's leftover fraction.
    fn place_bodies(&mut self) {
        for (k, &node) in self.prop_nodes.iter().enumerate() {
            let Some(b) = self.world.bodies.get(k + 1) else {
                continue;
            };
            let (pos, rot) = match self.previous_bodies.get(k + 1) {
                Some(&(p, q)) => (
                    p.lerp(b.position, self.alpha),
                    q.slerp(b.orientation, self.alpha),
                ),
                None => (b.position, b.orientation),
            };
            self.scene.node_mut(node).transform = body_transform(b, pos, rot);
        }
    }

    /// Runs as many fixed steps as `seconds` of real time owe (at most
    /// eight), and returns how many ran.
    pub fn advance(&mut self, seconds: f64) -> Result<u32, PhysicsError> {
        let due = self.clock.advance(Seconds(seconds));
        for _ in 0..due.steps {
            self.step()?;
        }
        self.alpha = due.alpha;
        self.place_bodies();
        self.aim();
        Ok(due.steps)
    }

    /// One fixed step: the controller with the held input, then the rigid
    /// bodies, with the walker's capsule moving from where it was to where
    /// the controller put it.
    pub fn step(&mut self) -> Result<(), PhysicsError> {
        self.previous_eye = self.player.eye();
        self.previous_bodies = poses(&self.world);
        let before = player_centre(&self.player);
        let input = CharacterInput::from_yaw(self.held.0, self.held.1, self.yaw);
        self.player.step(&input, &self.colliders, WALK_STEP)?;
        let after = player_centre(&self.player);
        if let Some(me) = self.world.bodies.first_mut() {
            me.position = before;
            me.linear_velocity = (after - before) * (1.0 / WALK_STEP);
        }
        self.world.step(WALK_STEP)?;
        if let Some(me) = self.world.bodies.first_mut() {
            me.position = after;
        }
        self.look
            .step_exposure(&mut self.scene, self.player.eye(), WALK_STEP);
        Ok(())
    }

    /// Advances eye auto-exposure by `dt` seconds (even when standing still)
    /// and returns the adapted EV₁₀₀.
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

    /// Turns by `d_yaw` and tilts by `d_pitch` radians (pitch is kept
    /// within ±85°).
    pub fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        self.yaw += d_yaw;
        let max = 85f64.to_radians();
        self.pitch = simbiguity_math::clamp_f64(self.pitch + d_pitch, -max, max);
        self.aim();
    }

    /// Puts the walker's soles at `foot`, facing `yaw` and tilted `pitch`
    /// (radians), standing still.
    pub fn set_pose(&mut self, foot: Vec3, yaw: f64, pitch: f64) {
        self.player.position = foot;
        self.player.velocity = Vec3::ZERO;
        self.player.grounded = false;
        self.player.ground = None;
        if let Some(me) = self.world.bodies.first_mut() {
            me.position = player_centre(&self.player);
            me.linear_velocity = Vec3::ZERO;
        }
        self.previous_eye = self.player.eye();
        self.alpha = 1.0;
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.look(yaw, pitch);
    }

    /// The camera at the eye, between the last two steps by the clock's
    /// leftover fraction so motion looks smooth at any frame rate.
    pub fn camera(&self) -> FirstPersonCamera {
        let eye = self.player.eye();
        let p = self.previous_eye;
        FirstPersonCamera {
            position: Vec3::new(
                lerp(p.x, eye.x, self.alpha),
                lerp(p.y, eye.y, self.alpha),
                lerp(p.z, eye.z, self.alpha),
            ),
            yaw: self.yaw,
            pitch: self.pitch,
            near: 0.05,
            ..FirstPersonCamera::default()
        }
    }

    /// The 3D scene drawn for the walkable room.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Casts the crosshair ray from the eye and highlights what it hits.
    fn aim(&mut self) {
        let cam = FirstPersonCamera {
            position: self.player.eye(),
            ..self.camera()
        };
        let ray = Ray::new(cam.position, cam.forward());
        let mut target = ray_cast(&self.colliders, &ray)
            .filter(|(_, hit)| hit.distance <= REACH)
            .map(|(i, hit)| (i, hit.distance));
        let reach = target.map_or(REACH, |(_, d)| d);
        let mut nearest = reach;
        for (k, b) in self.world.bodies.iter().enumerate().skip(1) {
            if let Some(d) = b.ray_cast(&ray, nearest) {
                if d < nearest {
                    nearest = d;
                    target = Some((self.colliders.len() + k - 1, d));
                }
            }
        }
        self.target = target;
        let on = self.target.map(|(i, _)| i);
        let pieces = self.nodes.len();
        let all = self
            .nodes
            .iter()
            .zip(&self.colors)
            .chain(self.prop_nodes.iter().zip(&self.prop_colors));
        let mut updates = Vec::with_capacity(pieces + self.prop_nodes.len());
        for (i, (&node, &base)) in all.enumerate() {
            let color = if on == Some(i) {
                mix(base, HIGHLIGHT, HIGHLIGHT_MIX)
            } else {
                base
            };
            updates.push((node, color));
        }
        for (node, color) in updates {
            self.scene.node_mut(node).material.color = color;
        }
    }

    /// Encodes one frame; returns its command words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        let cam = self.camera();
        encode_frame(
            &self.scene,
            &cam,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The label of the piece under the crosshair, or `""`.
    pub fn target_label(&self) -> &'static str {
        self.target
            .and_then(|(i, _)| {
                self.labels
                    .get(i)
                    .or_else(|| self.prop_labels.get(i.wrapping_sub(self.labels.len())))
                    .copied()
            })
            .unwrap_or("")
    }

    /// The numbers the page shows: `[foot x, foot y, foot z, yaw°,
    /// pitch°, on the ground (1/0), walking speed m/s, vertical speed m/s,
    /// slope underfoot °, thing under the crosshair (1-based, 0 = none),
    /// its distance m, props moving, props asleep, ramp friction μ, speed
    /// of the crate on the ramp m/s, exposure EV100, adaptation luminance
    /// cd/m²]`.
    pub fn readouts(&self) -> [f64; WALK_READOUT_COUNT] {
        let p = &self.player;
        let v = p.velocity;
        let slope = p.ground.map_or(0.0, |g| {
            simbiguity_math::float::acos(g.face_normal.y.clamp(-1.0, 1.0)).to_degrees()
        });
        [
            p.position.x,
            p.position.y,
            p.position.z,
            self.yaw.to_degrees(),
            self.pitch.to_degrees(),
            if p.grounded { 1.0 } else { 0.0 },
            Vec3::new(v.x, 0.0, v.z).length(),
            v.y,
            slope,
            self.target.map_or(0.0, |(i, _)| (i + 1) as f64),
            self.target.map_or(0.0, |(_, d)| d),
            self.world.contacts.stats.awake as f64,
            self.world.contacts.stats.sleeping as f64,
            self.ramp_friction(),
            self.world
                .bodies
                .last()
                .map_or(0.0, |b| b.linear_velocity.length()),
            self.scene.ev100,
            self.look.adaptation_luminance(),
        ]
    }
}

/// The walker's capsule as a rigid-body shape.
fn player_shape(p: &CharacterController) -> Shape {
    let c = p.capsule();
    Shape::Capsule {
        half_height: (c.b - c.a).length() * 0.5,
        r: c.radius,
    }
}

/// The middle of the walker's capsule.
fn player_centre(p: &CharacterController) -> Vec3 {
    let c = p.capsule();
    (c.a + c.b) * 0.5
}

/// Every body's position and orientation.
fn poses(world: &World) -> Vec<(Vec3, Quat)> {
    world
        .bodies
        .iter()
        .map(|b| (b.position, b.orientation))
        .collect()
}

/// The unit cube's transform to draw `b` at `pos`, turned `rot`.
fn body_transform(b: &RigidBody, pos: Vec3, rot: Quat) -> Mat4 {
    Mat4::translation(pos) * Mat4::rotation(rot) * Mat4::scale(b.shape.half_extents() * 2.0)
}

/// `a` moved `t` of the way toward `b`, channel by channel.
pub fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
