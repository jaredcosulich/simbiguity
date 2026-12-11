//! The Smoothness demo: a pendulum swinging beside a staircase banister.
//!
//! It shows three ideas that make motion look smooth:
//!
//! - **Fixed steps, interpolated frames.** The physics always steps by
//!   exactly [`STEP_HZ`]⁻¹ seconds on a [`FixedClock`], whatever the
//!   display's refresh rate. A 144 Hz display shows 2.4 frames per step,
//!   so drawing the latest state would hold some frames still and jump on
//!   others (judder). Instead each frame draws the state `alpha` of the way
//!   from the previous step to the latest one ([`lerp`], and `slerp` for
//!   orientations), so the pendulum moves the same amount every frame.
//! - **Temporal anti-aliasing.** The banister's balusters are about two
//!   pixels wide; with TAA ([`simbiguity_render::taa`]) they stop shimmering.
//! - **A heavy moment.** Every lamp switches on and a shelf of books falls,
//!   all at once: the frame pacer's dynamic resolution absorbs the spike.
//!
//! Rendering settings (TAA, resolution, interpolation) only change what is
//! drawn: the simulation never sees them, which [`Smooth::state_hash`]
//! makes checkable.

mod staircase;

use alloc::vec::Vec;

use staircase::{build_staircase, line};

use simbiguity_core::{lerp, FixedClock, Seconds};
use simbiguity_math::float::sin_cos;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::World;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, LookFlags, Mesh, MeshId, OrbitCamera,
    Scene,
};

/// Physics steps per second. Deliberately *not* a display rate: 60 Hz
/// physics under a 144 Hz display is exactly the case interpolation fixes.
pub const STEP_HZ: f64 = 60.0;

/// Where the pendulum hangs from, metres.
pub const PIVOT: Vec3 = Vec3::new(-0.9, 2.4, 0.9);
/// Pendulum length, metres.
pub const LENGTH: f64 = 1.4;
/// Baluster radius, metres: thin enough to be about two pixels across.
pub const BALUSTER_RADIUS: f64 = 0.008;
/// Books on the shelf that falls during the heavy moment.
pub const BOOKS: usize = 14;
/// Lamps that switch on during the heavy moment.
pub const LAMPS: usize = 7;

/// One demo view: the world, its clock and what was last drawn.
pub struct Smooth {
    world: World,
    clock: FixedClock,
    alpha: f64,
    last_steps: u32,
    previous_particles: Vec<Vec3>,
    previous_bodies: Vec<(Vec3, Quat)>,
    /// Draw between steps (`true`) or the latest step as it is (`false`).
    pub interpolate: bool,
    /// Temporal anti-aliasing on the drawn frames.
    pub taa: bool,
    applied_taa: bool,
    /// Let the camera drift slowly from side to side (what makes thin
    /// edges shimmer without TAA). Driven by real time, not the simulation.
    pub drift: bool,
    /// Hold the simulation still: real time is not banked while paused.
    pub paused: bool,
    heavy: bool,
    /// Frames drawn since anything that changes the picture (a switch, the
    /// canvas size, a step, the drift); see [`Smooth::idle`].
    still_frames: u32,
    drawn_size: (u32, u32),
    drift_time: f64,
    scene: Scene,
    statics: usize,
    meshes: Meshes,
    camera: OrbitCamera,
    frame_buf: FrameBuf,
    commands: CommandBuffer,
}

struct Meshes {
    cuboid: MeshId,
    rod: MeshId,
    bob: MeshId,
}

impl Smooth {
    /// The staircase, the pendulum let go from 50° and the books on their
    /// shelf (they fall in [`Smooth::heavy_moment`]).
    pub fn new() -> Result<Smooth, PhysicsError> {
        let mut world = World::new();
        world.ground = Some(Ground {
            y: 0.0,
            restitution: 0.25,
            friction: 0.6,
        });
        let swing = 50f64.to_radians();
        let (s, c) = sin_cos(swing);
        world.add_particle(1.0, PIVOT, true)?;
        world.add_particle(1.0, PIVOT + Vec3::new(s * LENGTH, -c * LENGTH, 0.0), false)?;
        world.add_rod(0, 1, LENGTH)?;

        let mut scene = Scene::new();
        let meshes = Meshes {
            cuboid: scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0))),
            rod: scene.add_mesh(Mesh::cylinder(1.0, 1.0, 10)),
            bob: scene.add_mesh(Mesh::sphere(1.0, 16, 24)),
        };
        build_staircase(&mut scene, &meshes);
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.4, 1.0, 0.6).normalize().unwrap_or(Vec3::Y),
            lux: 450.0,
            color: [1.0, 0.96, 0.9],
        });
        scene.ambient_lux = 140.0;
        scene.ev100 = 8.0;
        scene.clear = [0.05, 0.055, 0.065, 1.0];
        Look::realistic().apply_to_scene(&mut scene);
        let statics = scene.nodes.len();

        let camera = OrbitCamera {
            target: Vec3::new(0.5, 1.25, 0.4),
            yaw: -0.5,
            pitch: 0.2,
            distance: 4.8,
            ..OrbitCamera::default()
        };

        let mut smooth = Smooth {
            previous_particles: positions(&world),
            previous_bodies: bodies(&world),
            world,
            clock: FixedClock::new(Seconds::from_hz(STEP_HZ)),
            alpha: 0.0,
            last_steps: 0,
            interpolate: true,
            taa: true,
            applied_taa: true,
            drift: true,
            paused: false,
            heavy: false,
            still_frames: 0,
            drawn_size: (0, 0),
            drift_time: 0.0,
            scene,
            statics,
            meshes,
            camera,
            frame_buf: FrameBuf::new(),
            commands: CommandBuffer::new(),
        };
        smooth.place_dynamic();
        Ok(smooth)
    }

    /// Banks `real_dt` seconds of wall-clock time and runs every whole
    /// fixed step it pays for. Returns the steps run.
    pub fn frame(&mut self, real_dt: f64) -> Result<u32, PhysicsError> {
        if self.paused {
            self.last_steps = 0;
            return Ok(0);
        }
        self.still_frames = 0;
        let count = self.clock.advance(Seconds(real_dt));
        let dt = self.clock.step().get();
        for _ in 0..count.steps {
            self.snapshot_previous_state();
            self.world.step(dt)?;
        }
        self.alpha = count.alpha;
        self.last_steps = count.steps;
        if self.drift && real_dt.is_finite() && real_dt > 0.0 {
            self.drift_time += real_dt.min(0.25);
        }
        Ok(count.steps)
    }

    /// Every lamp on and the shelf of books falling, in one step's time.
    /// Only the first call does anything.
    pub fn heavy_moment(&mut self) -> Result<(), PhysicsError> {
        if self.heavy {
            return Ok(());
        }
        self.heavy = true;
        for i in 0..BOOKS {
            let x = -2.2 + 0.16 * i as f64;
            let mut b = RigidBody::new_box(
                0.6,
                Vec3::new(0.11, 0.015 + 0.004 * (i % 3) as f64, 0.075),
                Vec3::new(x, 1.7 + 0.05 * (i % 4) as f64, 1.5),
            )?;
            b.orientation = Quat::from_axis_angle(
                Vec3::new(0.3, 0.2, 1.0).normalize().unwrap_or(Vec3::Z),
                0.2 * i as f64,
            );
            b.restitution = 0.2;
            b.friction = 0.6;
            self.world.bodies.push(b);
        }
        let palette = [[1.0, 0.8, 0.58], [1.0, 0.7, 0.45], [0.95, 0.85, 0.7]];
        for i in 0..LAMPS {
            let t = i as f64 / (LAMPS - 1) as f64;
            self.scene.lights.push(LightSource::Point {
                position: Vec3::new(-2.0 + 4.6 * t, 2.2 + 0.4 * t, -0.6 + 1.8 * (i % 2) as f64),
                lumens: 900.0,
                range: 6.0,
                color: palette[i % palette.len()],
            });
        }
        Ok(())
    }

    /// The fraction of a step the last frame was drawn at, `[0, 1)`.
    pub fn alpha(&self) -> f64 {
        self.alpha
    }

    /// Steps run by the last [`Smooth::frame`].
    pub fn last_steps(&self) -> u32 {
        self.last_steps
    }

    /// Total fixed steps so far.
    pub fn total_steps(&self) -> u64 {
        self.clock.total_steps()
    }

    /// Simulated time, seconds.
    pub fn time(&self) -> f64 {
        self.world.time()
    }

    /// The world, for reading.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Where the bob is drawn at interpolation fraction `alpha`: between
    /// the state before the last step and the latest one.
    pub fn bob_at(&self, alpha: f64) -> Vec3 {
        let prev = self.previous_particles.get(1).copied();
        let curr = self.world.particles[1].position;
        match prev {
            Some(p) => mix(p, curr, alpha),
            None => curr,
        }
    }

    /// Where the bob is drawn this frame.
    pub fn bob_drawn(&self) -> Vec3 {
        self.bob_at(self.shown_alpha())
    }

    fn shown_alpha(&self) -> f64 {
        if self.interpolate {
            self.alpha
        } else {
            1.0
        }
    }

    /// A fingerprint of the simulation state (every position, velocity and
    /// orientation, bit for bit, FNV-1a). Equal hashes mean identical states.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |v: f64| {
            for byte in v.to_bits().to_le_bytes() {
                h ^= u64::from(byte);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for p in &self.world.particles {
            for v in [p.position, p.velocity] {
                eat(v.x);
                eat(v.y);
                eat(v.z);
            }
        }
        for b in &self.world.bodies {
            for v in [b.position, b.linear_velocity, b.angular_velocity] {
                eat(v.x);
                eat(v.y);
                eat(v.z);
            }
            let q = b.orientation;
            for v in [q.w, q.x, q.y, q.z] {
                eat(v);
            }
        }
        eat(self.world.time());
        h
    }

    /// The scene as drawn, for reading.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The last frame [`Smooth::encode`] built.
    pub fn commands(&self) -> &[u32] {
        self.commands.words()
    }

    /// `true` when drawing another frame at `width × height` would show
    /// the same picture: the simulation is paused, the camera still, and
    /// (with TAA) two full jitter cycles have been blended since the last
    /// change. The page then skips the frame: no work for a still image.
    pub fn idle(&self, width: u32, height: u32) -> bool {
        let settle = if self.taa {
            2 * simbiguity_render::taa::JITTER_PERIOD as u32
        } else {
            1
        };
        self.paused
            && !self.drift
            && self.drawn_size == (width, height)
            && self.still_frames >= settle
    }

    /// Notes a change to what is drawn, so the next frames are drawn again.
    pub fn touch(&mut self) {
        self.still_frames = 0;
    }

    /// Builds this frame's commands at `width × height` pixels.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        if self.drawn_size != (width, height) {
            self.drawn_size = (width, height);
            self.still_frames = 0;
        }
        self.still_frames = self.still_frames.saturating_add(1);
        self.place_dynamic();
        // Realistic look by default; the TAA button switches TAA off as a
        // teaching opt-out so learners can see the banister shimmer without it.
        self.sync_taa_look();
        let mut camera = self.camera;
        camera.yaw += 0.12 * sin_cos(self.drift_time * 0.35).0;
        encode_frame(
            &self.scene,
            &camera,
            width,
            height,
            &mut self.frame_buf,
            &mut self.commands,
        );
        self.commands.words()
    }

    /// Copies the current particle positions and rigid-body poses into the
    /// interpolation scratch buffers without reallocating steady-state Vecs.
    fn snapshot_previous_state(&mut self) {
        self.previous_particles.clear();
        self.previous_particles
            .extend(self.world.particles.iter().map(|p| p.position));
        self.previous_bodies.clear();
        self.previous_bodies.extend(
            self.world
                .bodies
                .iter()
                .map(|b| (b.position, b.orientation)),
        );
    }

    /// Re-applies the teaching look only when `self.taa` has toggled, avoiding
    /// redundant per-frame scene setup.
    fn sync_taa_look(&mut self) {
        if self.taa != self.applied_taa {
            Look::teaching(LookFlags::ALL.with_taa(self.taa)).apply_to_scene(&mut self.scene);
            self.applied_taa = self.taa;
        }
    }

    /// Replaces the moving nodes (rod, bob, books) with where they are
    /// drawn this frame.
    fn place_dynamic(&mut self) {
        let alpha = self.shown_alpha();
        self.scene.nodes.truncate(self.statics);
        let pivot = self.world.particles[0].position;
        let bob = self.bob_at(alpha);
        let brass = simbiguity_render::catalog_material(
            "brass",
            simbiguity_render::Finish::Polished,
            0.0,
            1,
        )
        .with_roughness(0.25);
        let rod = line(pivot, bob, 0.012);
        self.scene.add_node(
            self.meshes.rod,
            rod,
            simbiguity_render::catalog_material(
                "cast-iron",
                simbiguity_render::Finish::Raw,
                0.0,
                2,
            )
            .with_roughness(0.4),
        );
        self.scene.add_node(
            self.meshes.bob,
            Mat4::translation(bob) * Mat4::scale(Vec3::new(0.12, 0.12, 0.12)),
            brass,
        );
        let covers = [
            [0.55, 0.12, 0.1],
            [0.1, 0.25, 0.45],
            [0.2, 0.4, 0.2],
            [0.6, 0.5, 0.3],
        ];
        let same = self.previous_bodies.len() == self.world.bodies.len();
        for (i, b) in self.world.bodies.iter().enumerate() {
            let (pos, rot) = match (same, self.previous_bodies.get(i)) {
                (true, Some(&(p, q))) => (mix(p, b.position, alpha), q.slerp(b.orientation, alpha)),
                _ => (b.position, b.orientation),
            };
            let size = b.shape.half_extents() * 2.0;
            self.scene.add_node(
                self.meshes.cuboid,
                Mat4::translation(pos) * Mat4::rotation(rot) * Mat4::scale(size),
                simbiguity_render::catalog_material(
                    if i % 2 == 0 { "linen" } else { "leather" },
                    simbiguity_render::Finish::Raw,
                    0.0,
                    i as u64 + 1,
                )
                .with_tint(covers[i % covers.len()])
                .with_roughness(0.7),
            );
        }
    }
}

fn mix(a: Vec3, b: Vec3, alpha: f64) -> Vec3 {
    Vec3::new(
        lerp(a.x, b.x, alpha),
        lerp(a.y, b.y, alpha),
        lerp(a.z, b.z, alpha),
    )
}

fn positions(world: &World) -> Vec<Vec3> {
    world.particles.iter().map(|p| p.position).collect()
}

fn bodies(world: &World) -> Vec<(Vec3, Quat)> {
    world
        .bodies
        .iter()
        .map(|b| (b.position, b.orientation))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 144 Hz display's frame interval: 2.4 frames per 60 Hz step.
    const FRAME_144: f64 = 1.0 / 144.0;

    /// Interpolation removes the jump at a physics step. The last frame
    /// drawn before a step shows the bob at alpha = 1 (the latest state);
    /// the first frame after the step shows it at alpha = 0, from the state
    /// the step started from, which is that same latest state. So the two
    /// drawn places agree to within 1e-9 m: the pendulum glides across the
    /// step boundary instead of jumping.
    #[test]
    fn interpolated_position_is_continuous() {
        let mut s = Smooth::new().unwrap();
        s.frame(1.0 / STEP_HZ).unwrap();
        for _ in 0..30 {
            let before = s.bob_at(1.0);
            // Bank exactly one more step.
            assert_eq!(s.frame(1.0 / STEP_HZ).unwrap(), 1);
            let after = s.bob_at(0.0);
            assert!(
                (after - before).length() <= 1e-9,
                "jump of {} m",
                (after - before).length()
            );
        }
    }

    /// On a 144 Hz display the drawn bob moves a similar distance every
    /// frame, whereas drawing only the latest step holds it still for some
    /// frames (a step of 0 m) and jumps on others: judder. Over 2 s the
    /// interpolated frames never stand still while the bob is swinging.
    #[test]
    fn interpolation_removes_judder_at_144_hz() {
        let mut smooth = Smooth::new().unwrap();
        let mut steppy = Smooth::new().unwrap();
        steppy.interpolate = false;
        let (mut still_smooth, mut still_steppy) = (0, 0);
        let (mut a, mut b) = (smooth.bob_drawn(), steppy.bob_drawn());
        for _ in 0..288 {
            smooth.frame(FRAME_144).unwrap();
            steppy.frame(FRAME_144).unwrap();
            let (na, nb) = (smooth.bob_drawn(), steppy.bob_drawn());
            if (na - a).length() < 1e-12 {
                still_smooth += 1;
            }
            if (nb - b).length() < 1e-12 {
                still_steppy += 1;
            }
            (a, b) = (na, nb);
        }
        assert!(
            still_smooth <= 2,
            "interpolated bob stood still {still_smooth} times"
        );
        assert!(
            still_steppy > 100,
            "latest-step bob stood still only {still_steppy} times"
        );
    }

    /// The fixed clock decides how many steps a frame runs, whatever the
    /// frame rate: 2.4 frames of a 144 Hz display bank one 60 Hz step, so
    /// no frame runs more than one step and alpha stays inside [0, 1).
    /// One second of 144 Hz frames runs 60 steps, less the one step that
    /// the clock's whole-nanosecond rounding can hold back (1/144 s rounds
    /// down to 6 944 444 ns, so 144 of them fall 64 ns short of a second);
    /// the 145th frame pays for it. Sixty steps are one simulated second,
    /// to within the 20 ns the 1/60 s step gains by the same rounding.
    #[test]
    fn steps_follow_the_fixed_clock_not_the_frame_rate() {
        let mut s = Smooth::new().unwrap();
        let mut steps = 0;
        for _ in 0..144 {
            steps += s.frame(FRAME_144).unwrap();
            assert!((0.0..1.0).contains(&s.alpha()));
            assert!(s.last_steps() <= 1);
        }
        assert_eq!(steps, 59);
        steps += s.frame(FRAME_144).unwrap();
        assert_eq!(steps, 60);
        assert_eq!(s.total_steps(), 60);
        assert!((s.time() - 1.0).abs() < 1e-7);
    }

    /// Rendering settings only change pixels, never the simulation: the
    /// same frames run with TAA on and off, interpolation on and off, and
    /// at a small and a 1440p canvas give the same state hash, bit for bit,
    /// including through the heavy moment. 1 = identical.
    #[test]
    fn simulation_identical_at_any_quality() {
        let run = |taa: bool, interpolate: bool, size: (u32, u32)| {
            let mut s = Smooth::new().unwrap();
            s.taa = taa;
            s.interpolate = interpolate;
            for i in 0..90 {
                if i == 30 {
                    s.heavy_moment().unwrap();
                }
                s.frame(FRAME_144 * (1.0 + 0.3 * (i % 3) as f64)).unwrap();
                s.encode(size.0, size.1);
            }
            s.state_hash()
        };
        let high = run(true, true, (2560, 1440));
        let low = run(false, false, (320, 200));
        let mixed = run(false, true, (800, 500));
        let identical = u32::from(high == low && low == mixed);
        assert_eq!(identical, 1);
    }

    /// The state hash really fingerprints the simulation: one more step
    /// changes it, and two fresh views stepped alike agree.
    #[test]
    fn state_hash_tracks_the_simulation() {
        let mut a = Smooth::new().unwrap();
        let b = Smooth::new().unwrap();
        assert_eq!(a.state_hash(), b.state_hash());
        a.frame(1.0 / STEP_HZ).unwrap();
        assert_ne!(a.state_hash(), b.state_hash());
    }

    /// Paused, real time is not banked: frames run no steps and the state
    /// does not change, however long the pause.
    #[test]
    fn paused_view_runs_no_steps() {
        let mut s = Smooth::new().unwrap();
        s.paused = true;
        let h = s.state_hash();
        assert_eq!(s.frame(5.0).unwrap(), 0);
        assert_eq!(s.last_steps(), 0);
        assert_eq!(s.state_hash(), h);
    }

    /// The heavy moment adds the 14 books and 7 lamps once: a second
    /// press does nothing, so the page cannot stack two shelves.
    #[test]
    fn heavy_moment_happens_once() {
        let mut s = Smooth::new().unwrap();
        let lights = s.scene().lights.len();
        s.heavy_moment().unwrap();
        s.heavy_moment().unwrap();
        assert_eq!(s.world().bodies.len(), BOOKS);
        assert_eq!(s.scene().lights.len(), lights + LAMPS);
    }

    /// A still image costs nothing: paused, with no drift, a view at the
    /// same size is idle once TAA has blended two full jitter cycles
    /// (32 frames); with TAA off one frame is enough. Resizing or touching
    /// it makes it draw again.
    #[test]
    fn idle_once_a_still_image_has_settled() {
        let mut s = Smooth::new().unwrap();
        s.paused = true;
        s.drift = false;
        assert!(!s.idle(64, 40));
        for _ in 0..32 {
            assert!(!s.idle(64, 40));
            s.encode(64, 40);
        }
        assert!(s.idle(64, 40));
        assert!(!s.idle(65, 40));
        s.touch();
        assert!(!s.idle(64, 40));
        s.taa = false;
        s.encode(64, 40);
        assert!(s.idle(64, 40));
    }

    /// Each frame's commands are kept for the page to read: what
    /// `encode` returns is what `commands` hands back afterwards.
    #[test]
    fn encode_keeps_the_frame_commands() {
        let mut s = Smooth::new().unwrap();
        let n = s.encode(64, 40).len();
        assert!(n > 0);
        assert_eq!(s.commands().len(), n);
    }

    /// Steady-state stepping reuses the previous-state snapshot buffers in
    /// place without heap reallocation, keeping walk-path frame costs flat.
    #[test]
    fn snapshot_previous_state_reuses_buffers_without_reallocating() {
        let mut s = Smooth::new().unwrap();
        s.heavy_moment().unwrap();
        s.frame(1.0 / STEP_HZ).unwrap();
        let p_ptr = s.previous_particles.as_ptr();
        let p_cap = s.previous_particles.capacity();
        let b_ptr = s.previous_bodies.as_ptr();
        let b_cap = s.previous_bodies.capacity();
        for _ in 0..20 {
            let expected_bob = s.world.particles[1].position;
            let expected_body0 = (s.world.bodies[0].position, s.world.bodies[0].orientation);
            s.frame(1.0 / STEP_HZ).unwrap();
            assert_eq!(s.previous_particles[1], expected_bob);
            assert_eq!(s.previous_bodies[0], expected_body0);
            assert_eq!(s.previous_particles.as_ptr(), p_ptr);
            assert_eq!(s.previous_particles.capacity(), p_cap);
            assert_eq!(s.previous_bodies.as_ptr(), b_ptr);
            assert_eq!(s.previous_bodies.capacity(), b_cap);
        }
    }

    /// `sync_taa_look` skips re-applying `Look` when TAA is unchanged and
    /// updates `scene.post.taa` as soon as `taa` toggles off and back on.
    #[test]
    fn sync_taa_look_updates_scene_only_when_taa_toggles() {
        let mut s = Smooth::new().unwrap();
        assert!(s.scene().post.taa);
        s.encode(64, 40);
        assert!(s.scene().post.taa);
        // Flip scene.post.taa directly: unchanged `self.taa` must not re-apply Look.
        s.scene.post.taa = false;
        s.sync_taa_look();
        assert!(!s.scene().post.taa);
        // Toggling `self.taa` off and back on applies the teaching look each time.
        s.taa = false;
        s.sync_taa_look();
        assert!(!s.scene().post.taa);
        s.taa = true;
        s.sync_taa_look();
        assert!(s.scene().post.taa);
    }
}
