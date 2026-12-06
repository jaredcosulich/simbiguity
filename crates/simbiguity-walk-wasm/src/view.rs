//! The walkable room as one value: a first-person [`CharacterController`]
//! in the room from [`crate::walk_level`], stepped at a fixed 60 Hz, with a
//! ray cast from the eye that names (and highlights) whatever is under the
//! crosshair. The same triangles are drawn by the renderer and collided
//! with by physics. The `walk_*` exports in [`crate::walk`] drive it.

use std::vec::Vec;

use simbiguity_core::clock::{lerp, FixedClock};
use simbiguity_core::Seconds;
use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;
use simbiguity_physics::mesh_collider::ray_cast;
use simbiguity_physics::{
    CharacterController, CharacterInput, CharacterSettings, MeshCollider, PhysicsError,
};
use simbiguity_render::{
    encode_frame, CommandBuffer, FirstPersonCamera, FrameBuf, Material, Mesh, NodeId, Scene,
};

use crate::walk_level::{level, START};

/// The controller's fixed step, seconds.
pub const WALK_STEP: f64 = 1.0 / 60.0;

/// How far the crosshair ray reaches, metres.
pub const REACH: f64 = 30.0;

/// Values [`crate::walk::walk_readouts`] reports, in order (see
/// [`WalkView::readouts`]).
pub const WALK_READOUT_COUNT: usize = 11;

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
    /// What the crosshair is on: collider and distance.
    pub target: Option<(usize, f64)>,
    pub(crate) scene: Scene,
    nodes: Vec<NodeId>,
    colors: Vec<[f32; 3]>,
    clock: FixedClock,
    previous_eye: Vec3,
    alpha: f64,
    buf: FrameBuf,
    pub(crate) out: CommandBuffer,
}

impl WalkView {
    /// The room with the walker at [`START`], facing −Z.
    pub fn new() -> Result<WalkView, PhysicsError> {
        let mut scene = Scene::new();
        scene.clear = [0.62, 0.70, 0.80, 1.0];
        let mut colliders = Vec::new();
        let mut labels = Vec::new();
        let mut nodes = Vec::new();
        let mut colors = Vec::new();
        for piece in level() {
            let mesh = scene.add_mesh(Mesh::from_trimesh(&piece.mesh));
            nodes.push(scene.add_node(
                mesh,
                simbiguity_math::Mat4::IDENTITY,
                Material::lit(piece.color),
            ));
            colors.push(piece.color);
            labels.push(piece.label);
            colliders.push(MeshCollider::new(piece.mesh)?);
        }
        let player = CharacterController::new(START, CharacterSettings::default())?;
        let previous_eye = player.eye();
        let mut v = WalkView {
            colliders,
            labels,
            player,
            yaw: 0.0,
            pitch: 0.0,
            held: (0.0, 0.0),
            target: None,
            scene,
            nodes,
            colors,
            clock: FixedClock::new(Seconds(WALK_STEP)),
            previous_eye,
            alpha: 1.0,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        v.aim();
        Ok(v)
    }

    /// Runs as many fixed steps as `seconds` of real time owe (at most
    /// eight), and returns how many ran.
    pub fn advance(&mut self, seconds: f64) -> Result<u32, PhysicsError> {
        let due = self.clock.advance(Seconds(seconds));
        for _ in 0..due.steps {
            self.step()?;
        }
        self.alpha = due.alpha;
        self.aim();
        Ok(due.steps)
    }

    /// One fixed step of the controller with the held input.
    pub fn step(&mut self) -> Result<(), PhysicsError> {
        self.previous_eye = self.player.eye();
        let input = CharacterInput::from_yaw(self.held.0, self.held.1, self.yaw);
        self.player.step(&input, &self.colliders, WALK_STEP)
    }

    /// Turns by `d_yaw` and tilts by `d_pitch` radians (pitch is kept
    /// within ±85°).
    pub fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        self.yaw += d_yaw;
        let max = 85f64.to_radians();
        self.pitch = (self.pitch + d_pitch).clamp(-max, max);
        self.aim();
    }

    /// Puts the walker's soles at `foot`, facing `yaw` and tilted `pitch`
    /// (radians), standing still.
    pub fn set_pose(&mut self, foot: Vec3, yaw: f64, pitch: f64) {
        self.player.position = foot;
        self.player.velocity = Vec3::ZERO;
        self.player.grounded = false;
        self.player.ground = None;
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

    /// Casts the crosshair ray from the eye and highlights what it hits.
    fn aim(&mut self) {
        let cam = FirstPersonCamera {
            position: self.player.eye(),
            ..self.camera()
        };
        let ray = Ray::new(cam.position, cam.forward());
        self.target = ray_cast(&self.colliders, &ray)
            .filter(|(_, hit)| hit.distance <= REACH)
            .map(|(i, hit)| (i, hit.distance));
        let on = self.target.map(|(i, _)| i);
        for (i, (&node, &base)) in self.nodes.iter().zip(&self.colors).enumerate() {
            let color = if on == Some(i) {
                mix(base, HIGHLIGHT, HIGHLIGHT_MIX)
            } else {
                base
            };
            self.scene.node_mut(node).material = Material::lit(color);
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
            .and_then(|(i, _)| self.labels.get(i).copied())
            .unwrap_or("")
    }

    /// The numbers the page shows: `[foot x, foot y, foot z, yaw°,
    /// pitch°, on the ground (1/0), walking speed m/s, vertical speed m/s,
    /// slope underfoot °, piece under the crosshair (1-based, 0 = none),
    /// its distance m]`.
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
        ]
    }
}

/// `a` moved `t` of the way toward `b`, channel by channel.
pub fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
