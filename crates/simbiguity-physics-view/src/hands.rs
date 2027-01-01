//! The Hands demo: a table and the things a person does with their hands
//! in a house, all through one force-limited grip
//! ([`simbiguity_physics::hands`]).
//!
//! - A **book** lifts and follows the hand, sagging a few millimetres.
//! - A **puzzle box** (a floor with four welded walls) tilts with the hand,
//!   and the **marble** inside rolls through ordinary contacts.
//! - A 30 kg **wardrobe** is heavier than a two-handed lift (250 N): it
//!   will not leave the floor, but it can be dragged.
//! - A **door** and a **drawer** on their joints are pushed and pulled at
//!   their handles; the door's stop holds however hard the hand pushes.
//! - A **pin** and a **keyhole** slot 1 cm wide: precision mode slows the
//!   hand so the pin can be lined up and pushed in.
//!
//! The physics steps at a fixed [`STEP_HZ`]. The page only says where the
//! pointer is; picking, holding and every number come from here.

mod controls;
mod highlight;
mod readouts;
mod room;

use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::{BodyId, HandId, PhysicsInput, Pick, World};
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, OrbitCamera, Ray, Scene};

pub use controls::Preset;
pub use readouts::Readouts;
use room::{build_scene, build_world, Meshes};

/// Physics steps per second.
pub const STEP_HZ: f64 = 60.0;

/// How far the pointer can reach into the room, metres (the whole room
/// is in view; the demo hand is not limited to an arm's length).
const POINTER_REACH: f64 = 20.0;

/// Screen-space picking margin around movable objects, in pixels.
const PICK_TOLERANCE_PX: f64 = 7.0;

/// The table top's upper surface, metres above the floor.
pub const TABLE_TOP: f64 = 0.76;
const TABLE_HALF: Vec3 = Vec3::new(0.8, 0.02, 0.45);
/// The table top's centre (it is fixed in place).
const TABLE_AT: Vec3 = Vec3::new(0.0, TABLE_TOP - TABLE_HALF.y, 0.0);

/// The book: 1 kg, 20 × 4 × 28 cm.
pub const BOOK_MASS: f64 = 1.0;
const BOOK_HALF: Vec3 = Vec3::new(0.1, 0.02, 0.14);
const BOOK_AT: Vec3 = Vec3::new(-0.5, TABLE_TOP + 0.02, 0.1);

/// The puzzle box's floor centre and half size (its walls stand on it).
const BOX_AT: Vec3 = Vec3::new(0.0, TABLE_TOP + 0.006, 0.05);
const BOX_FLOOR_HALF: Vec3 = Vec3::new(0.16, 0.006, 0.12);
const BOX_WALL: f64 = 0.006;
const BOX_WALL_HALF_HEIGHT: f64 = 0.025;
/// The marble: 20 g, 12 mm radius.
pub const MARBLE_RADIUS: f64 = 0.012;

/// The wardrobe: 30 kg, its weight (294 N) more than a two-handed lift.
pub const WARDROBE_MASS: f64 = 30.0;
const WARDROBE_HALF: Vec3 = Vec3::new(0.35, 0.9, 0.25);
const WARDROBE_AT: Vec3 = Vec3::new(1.6, 0.9, -0.4);

/// The door: 20 kg, hinged at its left edge, with stops at 0° and 100°.
pub const DOOR_MASS: f64 = 20.0;
const DOOR_HALF: Vec3 = Vec3::new(0.45, 1.0, 0.02);
const DOOR_HINGE: Vec3 = Vec3::new(-2.1, 1.0, -0.9);
/// The door's handle, in the door's own frame (on its front face, near
/// the edge away from the hinge).
const DOOR_HANDLE: Vec3 = Vec3::new(0.35, 0.0, DOOR_HALF.z + 0.03);
/// The door's stops, degrees.
pub const DOOR_OPEN_MAX_DEG: f64 = 100.0;

/// The drawer under the table top, on a slider with a 30 cm stop.
const DRAWER_HALF: Vec3 = Vec3::new(0.2, 0.05, 0.2);
const DRAWER_AT: Vec3 = Vec3::new(0.45, 0.64, 0.25);
/// How far the drawer pulls out, metres.
pub const DRAWER_TRAVEL: f64 = 0.3;

/// The keyhole: a 1 cm slot between two fixed blocks, facing the viewer.
pub const KEYHOLE: Vec3 = Vec3::new(0.55, TABLE_TOP + 0.05, -0.3);
/// Width of the slot, metres.
pub const KEYHOLE_GAP: f64 = 0.01;
const KEYHOLE_BLOCK_HALF: Vec3 = Vec3::new(0.03, 0.05, 0.015);
/// The pin: a 6 mm rod 10 cm long (a capsule along its own Y axis, laid
/// along Z).
pub const PIN_RADIUS: f64 = 0.003;
const PIN_HALF: f64 = 0.047;
const PIN_AT: Vec3 = Vec3::new(0.55, TABLE_TOP + PIN_RADIUS, 0.0);

/// Body numbers in the world (the fixed table top is body 0).
const BOOK: usize = 1;
const BOX_FLOOR: usize = 2;
const MARBLE: usize = 7;
const WARDROBE: usize = 8;
const DOOR: usize = 9;
const DRAWER: usize = 10;
const PIN: usize = 13;
/// Joint numbers: the box's four welds come first.
const DOOR_JOINT: usize = 4;
const DRAWER_JOINT: usize = 5;

/// What the page's pointer is doing with the hand.
#[derive(Debug, Clone, Copy)]
struct Drag {
    /// Distance from the eye to the held point along the pick ray, m.
    depth: f64,
    /// The last pointer ray's direction.
    dir: Vec3,
}

/// The demo: its world, the hand, the clock and the picture.
pub struct Hands {
    world: World,
    clock: FixedClock,
    drag: Option<Drag>,
    roll: f64,
    /// Hold the simulation still.
    pub paused: bool,
    still_frames: u32,
    drawn_size: (u32, u32),
    scene: Scene,
    statics: usize,
    meshes: Meshes,
    camera: OrbitCamera,
    frame_buf: FrameBuf,
    commands: CommandBuffer,
}

impl Hands {
    /// The room at rest, the hand empty.
    pub fn new() -> Result<Hands, PhysicsError> {
        let world = build_world()?;
        let (scene, meshes, statics) = build_scene();
        // In front of the table and a little above it, so the door, the
        // wardrobe and the keyhole are all in view.
        let camera = OrbitCamera {
            target: Vec3::new(0.05, 0.8, -0.3),
            yaw: 0.12,
            pitch: 0.42,
            distance: 3.9,
            ..OrbitCamera::default()
        };
        let mut h = Hands {
            world,
            clock: FixedClock::new(Seconds::from_hz(STEP_HZ)),
            drag: None,
            roll: 0.0,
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
        h.place_dynamic();
        Ok(h)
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
            self.world.step(1.0 / STEP_HZ)?;
        }
        Ok(count.steps)
    }

    /// Runs `seconds` of simulation at once (whole fixed steps).
    pub fn run_for(&mut self, seconds: f64) -> Result<(), PhysicsError> {
        let steps = simbiguity_math::float::round(seconds * STEP_HZ).max(0.0) as u32;
        for _ in 0..steps {
            self.world.step(1.0 / STEP_HZ)?;
        }
        Ok(())
    }

    /// The pointer went down on pixel `(px, py)` of a `width × height`
    /// view: the hand takes hold of the first movable body under it.
    /// Returns that body's index, or `None` for a wall, the table or air.
    pub fn pointer_down(&mut self, px: f64, py: f64, width: f64, height: f64) -> Option<usize> {
        self.still_frames = 0;
        let ray = self.camera.ray(px, py, width, height);
        let tolerance = self.pick_tolerance(height);
        let (index, point, _) = self.pick_movable(&ray, tolerance)?;
        self.roll = 0.0;
        self.take(index, point).ok()?;
        self.drag = Some(Drag {
            depth: (point - ray.origin).length(),
            dir: ray.dir,
        });
        Some(index)
    }

    /// Angular picking tolerance (radians) corresponding to
    /// [`PICK_TOLERANCE_PX`] pixels on a viewport `height` pixels tall.
    fn pick_tolerance(&self, height: f64) -> f64 {
        pick_tolerance_radians(self.camera.fov_y, height, PICK_TOLERANCE_PX)
    }

    /// The first thing `ray` touches, if it is a body a hand can move:
    /// its index, the point hit and how far along the ray. Movable bodies
    /// accept a `tolerance` (radians of view angle) around their
    /// silhouette; a wall, the fixed table or empty air gives `None`.
    fn pick_movable(&self, ray: &Ray, tolerance: f64) -> Option<(usize, Vec3, f64)> {
        match self
            .world
            .pick_with_tolerance(ray.origin, ray.dir, POINTER_REACH, tolerance)?
        {
            Pick::Body {
                index,
                point,
                distance,
            } if !self.world.bodies[index.index()].kinematic => {
                Some((index.index(), point, distance))
            }
            _ => None,
        }
    }

    /// Takes hold of `body` at world point `at`, as a click would, with
    /// the hand unturned. The grab happens at once, so the next move
    /// starts from `at`.
    fn take(&mut self, body: usize, at: Vec3) -> Result<(), PhysicsError> {
        self.world.hands[0].turn = Quat::IDENTITY;
        self.world.grab(HandId(0), BodyId(body), at)
    }

    /// The pointer moved to `(px, py)`: the hand follows it, at the depth
    /// it took hold.
    pub fn pointer_move(&mut self, px: f64, py: f64, width: f64, height: f64) {
        let ray = self.camera.ray(px, py, width, height);
        if let Some(d) = self.drag.as_mut() {
            d.dir = ray.dir;
            self.still_frames = 0;
            self.reach();
        }
    }

    /// Moves the held point `delta` metres further from the eye (negative
    /// brings it closer): a wheel or a key pushes a pin into its hole.
    pub fn push_pull(&mut self, delta: f64) {
        if let Some(d) = self.drag.as_mut() {
            d.depth = (d.depth + delta).max(0.2);
            self.reach();
        }
    }

    /// Turns the hand `radians` about the line of sight (a firm grip
    /// tilts what it holds).
    pub fn tilt(&mut self, radians: f64) {
        self.roll += radians;
        self.reach();
    }

    /// Switches precision mode on or off.
    pub fn set_precision(&mut self, on: bool) {
        let wanted = self.wanted();
        self.world.apply(PhysicsInput::SetPrecision {
            hand: HandId(0),
            on,
            wanted,
        });
    }

    /// The pointer came up: the hand lets go.
    pub fn pointer_up(&mut self) {
        self.drag = None;
        self.world.apply(PhysicsInput::Release { hand: HandId(0) });
    }

    /// Where the pointer asks the hand to be.
    fn wanted(&self) -> Vec3 {
        match self.drag {
            Some(d) => self.camera.eye() + d.dir * d.depth,
            None => self.world.hands[0].target,
        }
    }

    /// Queues the hand's move toward the pointer, turned by the roll.
    fn reach(&mut self) {
        let turn = look_turn(&self.camera, self.roll);
        let wanted = self.wanted();
        self.world.apply(PhysicsInput::MoveHand {
            hand: HandId(0),
            eye: self.camera.eye(),
            wanted,
            turn,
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

    /// The orbit camera viewing the room.
    pub fn camera(&self) -> OrbitCamera {
        self.camera
    }

    /// The last frame [`Hands::encode`] built.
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

/// Converts a screen-space pixel picking margin into an angular tolerance
/// (radians of view angle) for a viewport of `height` pixels and vertical
/// field of view `fov_y`.
fn pick_tolerance_radians(fov_y: f64, height: f64, tolerance_px: f64) -> f64 {
    if !fov_y.is_finite()
        || fov_y <= 0.0
        || !height.is_finite()
        || height <= 0.0
        || !tolerance_px.is_finite()
        || tolerance_px <= 0.0
    {
        return 0.0;
    }
    let rad_per_px = 2.0 * simbiguity_math::float::tan(fov_y * 0.5) / height;
    tolerance_px * rad_per_px
}

/// How the hand is turned when it is rolled `roll` radians about the line
/// of sight of `camera` (Q / E on the page): rolling about the way you
/// look tilts a held box left or right, as turning your wrist would.
fn look_turn(camera: &OrbitCamera, roll: f64) -> Quat {
    let forward = (camera.target - camera.eye())
        .normalize()
        .unwrap_or(Vec3::Z);
    Quat::from_axis_angle(forward, roll)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 800.0;
    const H: f64 = 600.0;

    /// The pixel a world point is drawn at in an 800 × 600 view.
    fn pixel_of(h: &Hands, p: Vec3) -> (f64, f64) {
        h.camera.project(p, W, H).expect("in view")
    }

    /// No roll is no turn; any roll turns about the line of sight, so the
    /// line of sight itself is left where it was.
    #[test]
    fn look_turn_rolls_about_the_line_of_sight() {
        let camera = OrbitCamera::default();
        assert_eq!(look_turn(&camera, 0.0), Quat::from_axis_angle(Vec3::Z, 0.0));
        let forward = (camera.target - camera.eye())
            .normalize()
            .expect("has a direction");
        let q = look_turn(&camera, 0.4);
        assert!((q.rotate(forward) - forward).length() < 1e-12);
        let side = forward.cross(Vec3::Y).normalize().expect("not vertical");
        let turned = q.rotate(side);
        assert!((turned.dot(side) - 0.4f64.cos()).abs() < 1e-12);
    }

    /// Clicking on the book takes hold of it: the hand closes on body 1
    /// and the world reports it held.
    #[test]
    fn pointer_down_on_the_book_takes_hold() {
        let mut h = Hands::new().expect("room");
        let (px, py) = pixel_of(&h, BOOK_AT + Vec3::new(0.0, 0.02, 0.0));
        assert_eq!(h.pointer_down(px, py, W, H), Some(BOOK));
        assert_eq!(h.world().hands[0].grip.map(|g| g.body), Some(BodyId(BOOK)));
    }

    /// Clicking the fixed table top, or empty sky, holds nothing.
    #[test]
    fn pointer_down_on_the_table_or_air_holds_nothing() {
        let mut h = Hands::new().expect("room");
        let (px, py) = pixel_of(&h, Vec3::new(0.4, TABLE_TOP, 0.4));
        assert_eq!(h.pointer_down(px, py, W, H), None);
        assert_eq!(h.pointer_down(W / 2.0, 1.0, W, H), None);
        assert!(h.world().hands[0].grip.is_none());
    }

    /// `pick_movable` sees through nothing: a ray straight down onto the
    /// book from above finds it; one straight down onto the table finds
    /// the table, which cannot be moved.
    #[test]
    fn pick_movable_skips_kinematic_bodies() {
        let h = Hands::new().expect("room");
        let down = |x: f64, z: f64| Ray {
            origin: Vec3::new(x, 2.0, z),
            dir: -Vec3::Y,
        };
        let hit = h
            .pick_movable(&down(BOOK_AT.x, BOOK_AT.z), 0.0)
            .expect("the book");
        assert_eq!(hit.0, BOOK);
        assert!((hit.1.y - (TABLE_TOP + 0.04)).abs() < 1e-9, "its top face");
        assert_eq!(h.pick_movable(&down(0.6, 0.35), 0.0), None);
    }

    /// Dragging the held book up the screen lifts it, and letting go
    /// empties the hand.
    #[test]
    fn dragging_moves_the_book_and_release_lets_go() {
        let mut h = Hands::new().expect("room");
        let top = BOOK_AT + Vec3::new(0.0, 0.02, 0.0);
        let (px, py) = pixel_of(&h, top);
        h.pointer_down(px, py, W, H).expect("held");
        h.pointer_move(px, py - 60.0, W, H);
        h.run_for(1.0).expect("stepped");
        assert!(h.world().bodies[BOOK].position.y > BOOK_AT.y + 0.05);
        h.pointer_up();
        h.run_for(0.1).expect("stepped");
        assert!(h.world().hands[0].grip.is_none());
    }

    /// The wheel pushes the held point away from the eye along the look
    /// ray (here 10 cm), but never closer than 20 cm to the eye.
    #[test]
    fn push_pull_moves_along_the_look_ray() {
        let mut h = Hands::new().expect("room");
        let (px, py) = pixel_of(&h, BOOK_AT + Vec3::new(0.0, 0.02, 0.0));
        h.pointer_down(px, py, W, H).expect("held");
        let before = h.wanted();
        h.push_pull(0.1);
        assert!(
            ((h.wanted() - h.camera.eye()).length() - (before - h.camera.eye()).length() - 0.1)
                .abs()
                < 1e-9
        );
        h.push_pull(-100.0);
        assert!(((h.wanted() - h.camera.eye()).length() - 0.2).abs() < 1e-9);
    }

    /// With nothing held, the hand's wanted point is just where it is, so
    /// switching precision on does not jerk it anywhere.
    #[test]
    fn wanted_without_a_drag_is_the_hand_itself() {
        let mut h = Hands::new().expect("room");
        assert_eq!(h.wanted(), h.world().hands[0].target);
        h.set_precision(true);
        h.run_for(1.0 / STEP_HZ).expect("stepped");
        assert!(h.world().hands[0].precision.is_some());
    }

    /// Paused, a frame already drawn at this size is idle and is skipped;
    /// a resize or an unpause draws again. Paused, time does not run.
    #[test]
    fn idle_only_when_paused_and_already_drawn() {
        let mut h = Hands::new().expect("room");
        h.set_paused(true);
        assert!(!h.idle(64, 48), "not drawn yet");
        h.encode(64, 48);
        assert!(h.idle(64, 48));
        assert!(!h.idle(80, 48), "a new size draws");
        assert_eq!(h.frame(1.0).expect("frame"), 0);
        h.set_paused(false);
        assert!(!h.idle(64, 48));
        assert_eq!(
            h.frame(0.055).expect("frame"),
            3,
            "55 ms pays for 3 whole 60 Hz steps"
        );
    }

    /// `Hands::camera` exposes the active orbit camera with a finite eye
    /// position and positive field of view for realism scoring.
    #[test]
    fn camera_exposes_valid_orbit_camera() {
        let h = Hands::new().expect("room");
        let cam = h.camera();
        assert!(cam.eye().length() > 0.0);
        assert!(cam.fov_y > 0.0);
    }

    /// `pick_tolerance_radians` scales inversely with viewport height and
    /// returns zero for non-positive or non-finite inputs.
    #[test]
    fn pick_tolerance_radians_scales_with_viewport_and_guards_invalid_inputs() {
        let fov = 45f64.to_radians();
        let a = pick_tolerance_radians(fov, 600.0, 7.0);
        let b = pick_tolerance_radians(fov, 1200.0, 7.0);
        assert!(a > 0.0);
        assert!((a - 2.0 * b).abs() < 1e-12);
        assert_eq!(pick_tolerance_radians(fov, 0.0, 7.0), 0.0);
        assert_eq!(pick_tolerance_radians(fov, f64::NAN, 7.0), 0.0);
        assert_eq!(pick_tolerance_radians(0.0, 600.0, 7.0), 0.0);
        assert_eq!(pick_tolerance_radians(fov, 600.0, -1.0), 0.0);
    }
}
