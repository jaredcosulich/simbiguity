//! The Mechanisms demo: a door, a drawer, a lever and a hanging lamp, each
//! held by a joint ([`simbiguity_physics::joints`]) rather than animated.
//!
//! - The **door** hangs on a hinge with a stop at 0° and 100° and a
//!   critically damped closer: push it and it swings open, then closes
//!   without slamming or bouncing. Locking it closes the hinge's limit to
//!   0°; solving its puzzle opens the limit again.
//! - The **drawer** runs on a slider with a stop at 38 cm and a little
//!   runner friction (a damper).
//! - The **lever** is a hinge with stops at ±40°, thrown by a motor.
//! - The **lamp** hangs from a ball joint; its light swings with it.
//!
//! The physics steps at a fixed [`STEP_HZ`]; the page only says what to
//! push and draws what it is given.

mod clockwork;
mod controls;
mod room;

use alloc::vec::Vec;

use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::Vec3;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::joints::JointLimit;
use simbiguity_physics::{PhysicsInput, World};
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Look, OrbitCamera, Scene};

use clockwork::ClockworkBench;
pub use controls::{Action, Preset, Readouts};
use room::{build_scene, build_world, Meshes};

/// Physics steps per second.
pub const STEP_HZ: f64 = 60.0;

/// The door: 20 kg, 0.9 m wide, 2 m tall, 4 cm thick.
pub const DOOR_MASS: f64 = 20.0;
const DOOR_HALF: Vec3 = Vec3::new(0.45, 1.0, 0.02);
/// The door's hinge pin (its axis is vertical).
pub const DOOR_HINGE: Vec3 = Vec3::new(-2.6, 1.02, 0.0);
/// Where a hand pushes the door: its handle.
pub const DOOR_HANDLE: Vec3 = Vec3::new(-1.8, 1.0, 0.02);
/// The door's stops, degrees.
pub const DOOR_OPEN_MAX_DEG: f64 = 100.0;
/// Door-closer stiffness, N·m/rad. Its damping is set to critical.
pub const CLOSER_STIFFNESS: f64 = 20.0;
/// The push a hand gives the door, newtons, and for how long, seconds.
pub const DOOR_PUSH: f64 = 60.0;
const DOOR_PUSH_TIME: f64 = 0.35;

const DRAWER_HALF: Vec3 = Vec3::new(0.25, 0.08, 0.25);
/// The drawer's centre when shut.
pub const DRAWER_AT: Vec3 = Vec3::new(-0.1, 0.62, -0.25);
/// How far the drawer pulls out before its stop, metres.
pub const DRAWER_TRAVEL: f64 = 0.38;
/// Runner friction, as a damper, N·s/m.
const DRAWER_DAMPING: f64 = 6.0;
const DRAWER_PULL: f64 = 40.0;
const DRAWER_PULL_TIME: f64 = 0.4;

/// The lever's pivot (its axis points out of the wall, +Z).
pub const LEVER_PIVOT: Vec3 = Vec3::new(1.05, 0.95, 0.0);
const LEVER_HALF: Vec3 = Vec3::new(0.025, 0.3, 0.025);
/// The lever's stops, degrees either side of upright.
pub const LEVER_THROW_DEG: f64 = 40.0;
const LEVER_SPEED: f64 = 2.5;
const LEVER_TORQUE: f64 = 30.0;

/// Where the lamp's cord is fixed to the ceiling.
pub const LAMP_ANCHOR: Vec3 = Vec3::new(2.3, 2.75, 0.0);
/// Cord length to the shade's centre, metres.
pub const LAMP_CORD: f64 = 1.0;
const LAMP_RADIUS: f64 = 0.16;
/// The knock a bump gives the lamp, N·s.
pub const LAMP_BUMP: Vec3 = Vec3::new(1.6, 0.0, 0.8);

/// Body and joint numbers in the world.
const DOOR: usize = 0;
const DRAWER: usize = 1;
const LEVER: usize = 2;
const LAMP: usize = 3;
const ATWOOD_HEAVY: usize = 4;
const ATWOOD_LIGHT: usize = 5;
const SASH: usize = 6;
const SASH_WEIGHT_L: usize = 7;
const SASH_WEIGHT_R: usize = 8;
const TACKLE_CRATE: usize = 9;
const TACKLE_HAUL: usize = 10;

/// Rope indices in [`World::ropes`].
const ATWOOD_ROPE: usize = 0;
const SASH_ROPE_L: usize = 1;
const SASH_ROPE_R: usize = 2;
const TACKLE_ROPE: usize = 3;

/// Atwood machine masses (2 kg and 1 kg) and travel (m).
pub const ATWOOD_HEAVY_MASS: f64 = 2.0;
/// Lighter Atwood weight mass, kg.
pub const ATWOOD_LIGHT_MASS: f64 = 1.0;
const ATWOOD_TRAVEL: f64 = 0.55;

/// Sash window (6 kg) balanced by two 3 kg counterweights.
pub const SASH_MASS: f64 = 6.0;
/// Each sash counterweight's mass, kg.
pub const SASH_WEIGHT_MASS: f64 = 3.0;
/// Maximum sash travel above the sill, metres.
pub const SASH_TRAVEL: f64 = 0.42;
const SASH_PUSH: f64 = 48.0;
const SASH_PUSH_TIME: f64 = 0.4;

/// Four-fall block and tackle: 40 kg crate balanced by a 10 kg hauling weight.
pub const TACKLE_CRATE_MASS: f64 = 40.0;
/// Hauling counterweight mass, kg (a quarter of [`TACKLE_CRATE_MASS`]).
pub const TACKLE_HAUL_MASS: f64 = 10.0;
const TACKLE_PULL: f64 = 85.0;
const TACKLE_PULL_TIME: f64 = 0.6;

/// A push being held on a body for a while.
#[derive(Debug, Clone, Copy)]
struct Hold {
    body: usize,
    force: Vec3,
    /// Where on the body, in its own frame (so it moves with the body).
    local: Vec3,
    left: f64,
}

/// The demo: its world, clock and picture.
pub struct Mechanisms {
    world: World,
    clockwork: ClockworkBench,
    clock: FixedClock,
    holds: Vec<Hold>,
    door_limit: JointLimit,
    atwood_accel: f64,
    /// Hold the simulation still.
    pub paused: bool,
    /// Frames drawn since anything that changes the picture; see
    /// [`Mechanisms::idle`].
    still_frames: u32,
    drawn_size: (u32, u32),
    scene: Scene,
    statics: usize,
    meshes: Meshes,
    camera: OrbitCamera,
    frame_buf: FrameBuf,
    commands: CommandBuffer,
}

/// The door's moment of inertia about its hinge, kg·m²: a slab about its
/// centre (`m(w² + t²)/12`) moved out to its edge (`+ m(w/2)²`, the
/// parallel-axis theorem).
pub fn door_inertia() -> f64 {
    let (w, t) = (2.0 * DOOR_HALF.x, 2.0 * DOOR_HALF.z);
    DOOR_MASS * (w * w + t * t) / 12.0 + DOOR_MASS * (w / 2.0) * (w / 2.0)
}

/// Critical damping for the closer, `2·√(k·I)`: the fastest close that
/// never overshoots.
pub fn closer_damping() -> f64 {
    2.0 * simbiguity_math::float::sqrt(CLOSER_STIFFNESS * door_inertia())
}

impl Mechanisms {
    /// The room, at rest: door shut and unlocked, drawer in, lever thrown
    /// left, lamp hanging still.
    pub fn new() -> Result<Mechanisms, PhysicsError> {
        let (world, door_limit) = build_world()?;
        let (mut scene, meshes, _room_statics) = build_scene();
        let clockwork = ClockworkBench::new(&mut scene, meshes.cuboid)?;
        let statics = scene.nodes.len();

        // A little from the right and above, so the door's swing into the
        // doorway, the drawer's travel out of the cabinet and the clockwork
        // bench in front all show clearly.
        let camera = OrbitCamera {
            target: Vec3::new(-0.2, 1.1, -0.3),
            yaw: -0.38,
            pitch: 0.26,
            distance: 6.0,
            ..OrbitCamera::default()
        };

        let mut m = Mechanisms {
            world,
            clockwork,
            clock: FixedClock::new(Seconds::from_hz(STEP_HZ)),
            holds: Vec::new(),
            door_limit,
            atwood_accel: 0.0,
            paused: false,
            still_frames: 0,
            drawn_size: (0, 0),
            scene,
            statics,
            meshes,
            camera,
            frame_buf: FrameBuf::with_shadow_cache(),
            commands: CommandBuffer::new(),
        };
        m.place_dynamic();
        m.clockwork.place(&mut m.scene);
        Ok(m)
    }

    /// The world, for reading.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Banks `real_dt` seconds of wall-clock time and runs every whole
    /// fixed step it pays for. Returns the steps run.
    pub fn frame(&mut self, real_dt: f64) -> Result<u32, PhysicsError> {
        if self.paused {
            return Ok(0);
        }
        self.still_frames = 0;
        let count = self.clock.advance(Seconds(real_dt));
        for _ in 0..count.steps {
            self.step()?;
        }
        Ok(count.steps)
    }

    /// Runs `seconds` of simulation at once (whole fixed steps).
    pub fn run_for(&mut self, seconds: f64) -> Result<(), PhysicsError> {
        let steps = simbiguity_math::float::round(seconds * STEP_HZ).max(0.0) as u32;
        for _ in 0..steps {
            self.step()?;
        }
        Ok(())
    }

    /// One fixed step, with any pushes still being held.
    fn step(&mut self) -> Result<(), PhysicsError> {
        let dt = 1.0 / STEP_HZ;
        for h in &mut self.holds {
            let body = &self.world.bodies[h.body];
            let at = body.to_world(h.local);
            let force = h.force;
            self.world.apply(PhysicsInput::PushBody {
                index: simbiguity_physics::BodyId(h.body),
                force,
                at,
            });
            h.left -= dt;
        }
        self.holds.retain(|h| h.left > 1e-9);
        let v_before = (
            self.world.bodies[ATWOOD_HEAVY].linear_velocity.y,
            self.world.bodies[ATWOOD_LIGHT].linear_velocity.y,
        );
        self.world.step(dt)?;
        self.clockwork.step(dt)?;
        let v_after = (
            self.world.bodies[ATWOOD_HEAVY].linear_velocity.y,
            self.world.bodies[ATWOOD_LIGHT].linear_velocity.y,
        );
        self.atwood_accel = ((v_after.1 - v_before.1) - (v_after.0 - v_before.0)) / (2.0 * dt);
        Ok(())
    }

    fn hold(&mut self, body: usize, force: Vec3, at: Vec3, seconds: f64) {
        let local = self.world.bodies[body].to_local(at);
        self.world.bodies[body].wake();
        self.holds.push(Hold {
            body,
            force,
            local,
            left: seconds,
        });
    }

    /// `true` when drawing another frame at `width × height` would show
    /// the same picture: paused, already drawn at this size, and nothing
    /// done since. The page then skips the frame.
    pub fn idle(&self, width: u32, height: u32) -> bool {
        self.paused && self.drawn_size == (width, height) && self.still_frames >= 1
    }

    /// Pauses or resumes the simulation.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.still_frames = 0;
    }

    /// The scene as drawn, for reading.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The orbit camera viewing the mechanism room.
    pub fn camera(&self) -> OrbitCamera {
        self.camera
    }

    /// The last frame [`Mechanisms::encode`] built.
    pub fn commands(&self) -> &[u32] {
        self.commands.words()
    }

    /// Builds this frame's commands at `width × height` pixels.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        if self.drawn_size != (width, height) {
            self.drawn_size = (width, height);
            self.still_frames = 0;
        }
        self.still_frames = self.still_frames.saturating_add(1);
        self.place_dynamic();
        self.clockwork.place(&mut self.scene);
        Look::realistic().apply_to_scene(&mut self.scene);
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.frame_buf,
            &mut self.commands,
        );
        self.commands.words()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The door's moment of inertia about its hinge is the slab's own
    /// (m(w² + t²)/12 = 1.3527 kg·m²) plus m(w/2)² = 4.05 kg·m² for being
    /// turned about its edge rather than its middle: 5.4027 kg·m².
    #[test]
    fn door_inertia_uses_the_parallel_axis_theorem() {
        assert!((door_inertia() - 5.4027).abs() < 1e-4, "{}", door_inertia());
    }

    /// A pushed door swings open, then its critically damped closer brings
    /// it back shut without swinging through: by 6 s it is within a degree
    /// of shut and never went below the stop.
    #[test]
    fn pushed_door_swings_open_and_closes_again() {
        let mut m = Mechanisms::new().unwrap();
        m.act(Action::PushDoor);
        let mut widest: f64 = 0.0;
        for _ in 0..360 {
            m.run_for(1.0 / STEP_HZ).unwrap();
            widest = widest.max(m.readouts().door_deg);
        }
        assert!(widest > 30.0, "opened to {widest}°");
        assert!(
            m.readouts().door_deg.abs() < 1.0,
            "{}",
            m.readouts().door_deg
        );
    }

    /// A locked door does not budge when pushed; the same push opens it
    /// once its puzzle is solved (the lock toggled off).
    #[test]
    fn locked_door_holds_until_unlocked() {
        let mut m = Mechanisms::new().unwrap();
        m.preset(Preset::LockedPushed).unwrap();
        assert!(m.readouts().locked == 1.0);
        assert!(
            m.readouts().door_deg.abs() < 0.5,
            "{}",
            m.readouts().door_deg
        );
        m.preset(Preset::Unlocked).unwrap();
        assert!(m.readouts().locked == 0.0);
        assert!(m.readouts().door_deg > 10.0, "{}", m.readouts().door_deg);
    }

    /// Pulled, the drawer slides out to its 38 cm stop and stays there.
    #[test]
    fn drawer_pulls_out_to_its_stop() {
        let mut m = Mechanisms::new().unwrap();
        m.preset(Preset::DrawerOut).unwrap();
        assert!(
            (m.readouts().drawer_cm - 38.0).abs() < 0.5,
            "{}",
            m.readouts().drawer_cm
        );
    }

    /// Thrown, the lever's motor carries it from one stop (+40°) to the
    /// other (−40°).
    #[test]
    fn lever_motor_throws_it_to_the_other_stop() {
        let mut m = Mechanisms::new().unwrap();
        m.run_for(0.5).unwrap();
        assert!(
            (m.readouts().lever_deg - 40.0).abs() < 0.5,
            "{}",
            m.readouts().lever_deg
        );
        m.act(Action::Lever);
        m.run_for(1.5).unwrap();
        assert!(
            (m.readouts().lever_deg + 40.0).abs() < 0.5,
            "{}",
            m.readouts().lever_deg
        );
    }

    /// Bumped, the lamp swings on its ball joint, and its cord keeps its
    /// length (the shade stays 1 m from the anchor).
    #[test]
    fn bumped_lamp_swings_on_its_cord() {
        let mut m = Mechanisms::new().unwrap();
        m.preset(Preset::LampSwinging).unwrap();
        assert!(m.readouts().lamp_deg > 5.0, "{}", m.readouts().lamp_deg);
        let d = (m.world().bodies[LAMP].position - LAMP_ANCHOR).length();
        assert!((d - LAMP_CORD).abs() < 1e-3, "{d}");
    }

    /// Presets are exact: jumping to the same moment twice gives the same
    /// bit-for-bit state.
    #[test]
    fn presets_are_deterministic() {
        let mut a = Mechanisms::new().unwrap();
        let mut b = Mechanisms::new().unwrap();
        a.preset(Preset::DoorClosing).unwrap();
        b.preset(Preset::DoorClosing).unwrap();
        let (pa, pb) = (&a.world().bodies[DOOR], &b.world().bodies[DOOR]);
        assert_eq!(pa.position.x.to_bits(), pb.position.x.to_bits());
        assert_eq!(pa.orientation.y.to_bits(), pb.orientation.y.to_bits());
    }

    /// Pausing holds time still: a paused room runs no steps however much
    /// real time passes. The page may then skip drawing, but only once the
    /// paused picture has been drawn at that size; resuming lets time run
    /// and the page draw again.
    #[test]
    fn set_paused_stops_time_and_lets_the_page_idle() {
        let mut m = Mechanisms::new().unwrap();
        m.set_paused(true);
        assert_eq!(m.frame(1.0).unwrap(), 0);
        assert_eq!(m.readouts().time, 0.0);
        assert!(!m.idle(640, 480), "the paused picture is not drawn yet");
        m.encode(640, 480);
        assert!(m.idle(640, 480));
        assert!(!m.idle(800, 600), "a new size must be drawn");
        m.set_paused(false);
        assert!(!m.idle(640, 480));
        // 0.11 s of real time pays for 6 whole 1/60 s steps.
        assert_eq!(m.frame(0.11).unwrap(), 6);
    }

    /// `Mechanisms::camera` exposes the active orbit camera with a finite eye
    /// position and positive field of view for realism scoring.
    #[test]
    fn camera_exposes_valid_orbit_camera() {
        let m = Mechanisms::new().unwrap();
        let cam = m.camera();
        assert!(cam.eye().length() > 0.0);
        assert!(cam.fov_y > 0.0);
    }
}
