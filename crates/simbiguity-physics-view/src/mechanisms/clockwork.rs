//! The clockwork bench on the Mechanisms page: a 21:9 gear pair, a
//! 20-tooth ratchet and pawl, a five-lever lock with right and wrong keys,
//! and a seconds-pendulum anchor escapement.
//!
//! Each mechanism runs its own tiny [`World`] built with the exact same
//! parameters as [`simbiguity_physics::mechanism_scenes`], so the numbers on
//! the page and the numbers checked by the physics tests cannot disagree.

mod meshes;
mod scene;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::Vec3;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::escapement::{seconds_pendulum_length, ClockDesign, ClockMovement};
use simbiguity_physics::joints::Joint;
use simbiguity_physics::locks::{LeverLock, LeverLockDesign};
use simbiguity_physics::mechanism_scenes::{keys, G, GATES};
use simbiguity_physics::mechanisms::Coupling;
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::{CouplingId, JointId, World};
use simbiguity_render::{MeshId, Scene};

use meshes::{add_bench_statics, ClockworkMeshes};

/// Which key is currently in the five-lever lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockKey {
    /// Neither key has been tried yet.
    None,
    /// The key cut to [`GATES`].
    Right,
    /// The key cut 1 mm high on lever 3.
    Wrong,
}

/// Snapshot of every clockwork bench readout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockworkReadouts {
    /// Driver gear turns.
    pub gear_driver_turns: f64,
    /// Follower gear turns (in the opposite direction).
    pub gear_follower_turns: f64,
    /// Follower turns per driver turn (21/9 = 2.333333 when turned).
    pub gear_ratio: f64,
    /// Teeth clicked past on the 20-tooth ratchet.
    pub ratchet_clicks: f64,
    /// Ratchet slip under 5 N·m back-torque, milliradians.
    pub ratchet_slip_mrad: f64,
    /// 1 if the ratchet pawl is engaged, 0 if lifted.
    pub ratchet_pawl_engaged: f64,
    /// Radians the ratchet wheel ran back once the pawl was lifted.
    pub ratchet_released_rad: f64,
    /// Lock bolt travel, millimetres.
    pub lock_bolt_mm: f64,
    /// 1 if the lock bolt is thrown open, 0 if locked.
    pub lock_thrown: f64,
    /// 1-based index of the lever blocking the stump (0 when none).
    pub lock_blocked_lever: f64,
    /// Distance (mm) the blocking lever stands from its gate.
    pub lock_blocked_mm: f64,
    /// Total ticks counted by the escapement.
    pub clock_ticks: f64,
    /// Measured mean seconds between ticks (0 before two ticks).
    pub clock_interval_s: f64,
    /// Seconds-pendulum length, metres (`g / π² ≈ 0.994`).
    pub clock_length_m: f64,
}

/// Physics worlds and visual state for the four bench mechanisms.
pub struct ClockworkBench {
    // 1. 21:9 gear pair
    gear_world: World,
    gear_driver: JointId,
    gear_follower: JointId,
    gear_coupling: CouplingId,
    gear_drive_steps: u32,
    gear_brake_steps: u32,
    // 2. 20-tooth ratchet
    ratchet_world: World,
    ratchet_wheel: JointId,
    ratchet_coupling: CouplingId,
    ratchet_wind_steps: u32,
    ratchet_release_steps: u32,
    ratchet_active: bool,
    ratchet_pawl_engaged: bool,
    ratchet_held_angle: f64,
    ratchet_released_slip: f64,
    // 3. Five-lever lock
    lock_world: World,
    lock: LeverLock,
    lock_key: LockKey,
    lock_steps_left: u32,
    // 4. Seconds-pendulum clock
    clock_world: World,
    clock: ClockMovement,
    clock_running: bool,
    clock_last_ticks: u64,
    clock_tick_times: Vec<f64>,
    // Uploaded meshes
    meshes: ClockworkMeshes,
}

fn empty_world() -> World {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::new(0.0, -G, 0.0);
    w.rigid.sleep = false;
    w.rigid.continuous = false;
    w.rigid.substeps = 6;
    w
}

fn add_hinge_wheel(w: &mut World, at: Vec3, r: f64, mass: f64) -> Result<JointId, PhysicsError> {
    let b = w.add_body(RigidBody::new_box(mass, Vec3::new(r, r, 0.005), at)?);
    w.add_joint(Joint::hinge(&w.bodies, None, b, at, Vec3::Z)?)
}

fn set_motor(w: &mut World, joint: JointId, speed: f64, force: f64) -> Result<(), PhysicsError> {
    let j = w
        .joints
        .get(joint.index())
        .ok_or(PhysicsError::IndexOutOfBounds)?
        .clone();
    w.joints[joint.index()] = j.with_motor(speed, force)?;
    Ok(())
}

#[inline(never)]
fn build_gear_world() -> Result<(World, JointId, JointId, CouplingId), PhysicsError> {
    let mut w = empty_world();
    let driver = add_hinge_wheel(&mut w, Vec3::ZERO, 0.021, 0.05)?;
    let follower = add_hinge_wheel(&mut w, Vec3::new(0.2, 0.0, 0.0), 0.009, 0.01)?;
    let coupling = w.add_coupling(Coupling::gear_pair(driver, follower, 21, 9)?)?;
    Ok((w, driver, follower, coupling))
}

#[inline(never)]
fn build_ratchet_world() -> Result<(World, JointId, CouplingId), PhysicsError> {
    let mut w = empty_world();
    let wheel = add_hinge_wheel(&mut w, Vec3::ZERO, 0.1, 2.0)?;
    let coupling = w.add_coupling(Coupling::ratchet(wheel, 20)?)?;
    Ok((w, wheel, coupling))
}

#[inline(never)]
fn build_lock_world(wrong: bool) -> Result<(World, LeverLock), PhysicsError> {
    let mut w = empty_world();
    let design = LeverLockDesign::five_lever(Vec3::ZERO, GATES);
    let (right_key, wrong_key) = keys();
    let key = if wrong { &wrong_key } else { &right_key };
    let lock = LeverLock::build(&mut w, &design, key)?;
    Ok((w, lock))
}

#[inline(never)]
fn build_clock_world() -> Result<(World, ClockMovement), PhysicsError> {
    let mut w = empty_world();
    let design = ClockDesign::seconds(Vec3::new(0.0, 2.0, 0.0), G);
    let clock = ClockMovement::build(&mut w, &design)?;
    Ok((w, clock))
}

impl ClockworkBench {
    /// Builds the four bench physics worlds and adds the static workbench
    /// scenery and procedural meshes to `scene`.
    #[inline(never)]
    pub fn new(scene: &mut Scene, cuboid: MeshId) -> Result<Self, PhysicsError> {
        let meshes = ClockworkMeshes::upload(scene, cuboid);
        add_bench_statics(scene, &meshes);

        let (gear_world, gear_driver, gear_follower, gear_coupling) = build_gear_world()?;
        let (ratchet_world, ratchet_wheel, ratchet_coupling) = build_ratchet_world()?;
        let (lock_world, lock) = build_lock_world(false)?;
        let (clock_world, clock) = build_clock_world()?;

        Ok(Self {
            gear_world,
            gear_driver,
            gear_follower,
            gear_coupling,
            gear_drive_steps: 0,
            gear_brake_steps: 0,
            ratchet_world,
            ratchet_wheel,
            ratchet_coupling,
            ratchet_wind_steps: 0,
            ratchet_release_steps: 0,
            ratchet_active: false,
            ratchet_pawl_engaged: true,
            ratchet_held_angle: 0.0,
            ratchet_released_slip: 0.0,
            lock_world,
            lock,
            lock_key: LockKey::None,
            lock_steps_left: 0,
            clock_world,
            clock,
            clock_running: false,
            clock_last_ticks: 0,
            clock_tick_times: Vec::new(),
            meshes,
        })
    }

    /// Drives the 21-tooth gear one full turn (1 s at 1 rev/s, then braked
    /// for 0.5 s), matching `mechanism_scenes::gear_pair_turns`.
    pub fn crank_gears(&mut self) {
        self.gear_world.joints[self.gear_driver.index()].spring = None;
        let _ = set_motor(&mut self.gear_world, self.gear_driver, TAU, 1.0);
        self.gear_drive_steps = 60;
        self.gear_brake_steps = 30;
    }

    /// Winds the 20-tooth ratchet forward one turn, then lets 5 N·m back-torque
    /// pull against the engaged pawl.
    pub fn wind_ratchet(&mut self) {
        let _ = self.ratchet_world.set_engaged(self.ratchet_coupling, true);
        let _ = set_motor(&mut self.ratchet_world, self.ratchet_wheel, TAU, 10.0);
        self.ratchet_pawl_engaged = true;
        self.ratchet_active = true;
        self.ratchet_wind_steps = 60;
        self.ratchet_release_steps = 0;
        self.ratchet_released_slip = 0.0;
    }

    /// Lifts the ratchet's pawl so the 5 N·m back-torque runs the wheel back.
    pub fn release_pawl(&mut self) {
        self.ratchet_held_angle = self.ratchet_world.couplings[self.ratchet_coupling.index()]
            .coordinate(self.ratchet_wheel)
            .unwrap_or(0.0);
        self.ratchet_pawl_engaged = false;
        self.ratchet_wind_steps = 0;
        self.ratchet_release_steps = 30;
        self.ratchet_active = true;
        let _ = self.ratchet_world.set_engaged(self.ratchet_coupling, false);
        let _ = set_motor(&mut self.ratchet_world, self.ratchet_wheel, -1.0e3, 5.0);
    }

    /// Inserts either the right key or the wrong key (1 mm high on lever 3)
    /// and turns it with 0.1 N·m for two seconds.
    pub fn try_lock_key(&mut self, wrong: bool) {
        if let Ok((mut w, lock)) = build_lock_world(wrong) {
            if lock.turn_key(&mut w, 1.5, 0.1).is_ok() {
                self.lock_world = w;
                self.lock = lock;
                self.lock_key = if wrong {
                    LockKey::Wrong
                } else {
                    LockKey::Right
                };
                self.lock_steps_left = 120;
            }
        }
    }

    /// Releases the seconds pendulum so the anchor escapement starts ticking.
    pub fn start_clock(&mut self) {
        if let Ok((w, clock)) = build_clock_world() {
            self.clock_world = w;
            self.clock = clock;
            self.clock_running = true;
            self.clock_last_ticks = 0;
            self.clock_tick_times.clear();
        }
    }

    /// Advances all active clockwork sub-worlds by one fixed 60 Hz step.
    #[inline(never)]
    pub fn step(&mut self, dt: f64) -> Result<(), PhysicsError> {
        if self.gear_drive_steps > 0 {
            self.gear_world.step(dt)?;
            self.gear_drive_steps -= 1;
            if self.gear_drive_steps == 0 {
                self.gear_world.joints[self.gear_driver.index()].motor = None;
                let j = self.gear_world.joints[self.gear_driver.index()]
                    .clone()
                    .with_spring(0.0, 0.5, 0.0)?;
                self.gear_world.joints[self.gear_driver.index()] = j;
            }
        } else if self.gear_brake_steps > 0 {
            self.gear_world.step(dt)?;
            self.gear_brake_steps -= 1;
        }

        if self.ratchet_active {
            self.ratchet_world.step(dt)?;
            if self.ratchet_wind_steps > 0 {
                self.ratchet_wind_steps -= 1;
                if self.ratchet_wind_steps == 0 {
                    set_motor(&mut self.ratchet_world, self.ratchet_wheel, -1.0e3, 5.0)?;
                }
            } else if !self.ratchet_pawl_engaged {
                let cur = self.ratchet_world.couplings[self.ratchet_coupling.index()]
                    .coordinate(self.ratchet_wheel)
                    .unwrap_or(0.0);
                self.ratchet_released_slip = (self.ratchet_held_angle - cur).max(0.0);
                if self.ratchet_release_steps > 0 {
                    self.ratchet_release_steps -= 1;
                    if self.ratchet_release_steps == 0 {
                        self.ratchet_active = false;
                    }
                }
            }
        }

        if self.lock_steps_left > 0 {
            self.lock_world.step(dt)?;
            self.lock_steps_left -= 1;
        }

        if self.clock_running {
            self.clock_world.step(dt)?;
            let ticks = self.clock.ticks(&self.clock_world);
            if ticks != self.clock_last_ticks {
                self.clock_last_ticks = ticks;
                self.clock_tick_times.push(self.clock_world.time());
                if self.clock_tick_times.len() > 28 {
                    self.clock_tick_times.remove(4);
                }
            }
        }
        Ok(())
    }

    /// Measures every clockwork readout straight from the physics worlds.
    #[inline(never)]
    pub fn readouts(&self) -> ClockworkReadouts {
        let gc = &self.gear_world.couplings[self.gear_coupling.index()];
        let driver_turns = gc.coordinate(self.gear_driver).unwrap_or(0.0) / TAU;
        let follower_turns = -gc.coordinate(self.gear_follower).unwrap_or(0.0) / TAU;
        let gear_ratio = if driver_turns.abs() > 1e-6 {
            follower_turns / driver_turns
        } else {
            0.0
        };

        let rc = &self.ratchet_world.couplings[self.ratchet_coupling.index()];
        let clicks = rc.clicks();
        let held_at = TAU * clicks as f64 / 20.0;
        let wheel_angle = rc.coordinate(self.ratchet_wheel).unwrap_or(0.0);
        let slip_mrad = if self.ratchet_pawl_engaged && clicks > 0 {
            (held_at - wheel_angle).abs() * 1e3
        } else {
            0.0
        };

        let bolt_travel = self.lock.bolt_travel(&self.lock_world);
        let thrown = self.lock.bolt_thrown(&self.lock_world);
        let (blocked_lever, blocked_mm) = self.blocking_lever(thrown);

        let clock_interval_s = self.mean_tick_interval();

        ClockworkReadouts {
            gear_driver_turns: driver_turns,
            gear_follower_turns: follower_turns,
            gear_ratio,
            ratchet_clicks: clicks as f64,
            ratchet_slip_mrad: slip_mrad,
            ratchet_pawl_engaged: if self.ratchet_pawl_engaged { 1.0 } else { 0.0 },
            ratchet_released_rad: self.ratchet_released_slip,
            lock_bolt_mm: bolt_travel * 1e3,
            lock_thrown: if thrown { 1.0 } else { 0.0 },
            lock_blocked_lever: blocked_lever as f64,
            lock_blocked_mm: blocked_mm,
            clock_ticks: self.clock.ticks(&self.clock_world) as f64,
            clock_interval_s,
            clock_length_m: seconds_pendulum_length(G),
        }
    }

    pub(super) fn blocking_lever(&self, thrown: bool) -> (usize, f64) {
        if thrown || self.lock_key == LockKey::None {
            return (0, 0.0);
        }
        let lifts = self.lock.lever_lifts(&self.lock_world);
        let mut worst_idx = 0usize;
        let mut worst_err = 0.0005; // lock gate tolerance (0.5 mm)
        for (i, (&lift, &gate)) in lifts.iter().zip(GATES.iter()).enumerate() {
            let err = (lift - gate).abs();
            if err > worst_err {
                worst_err = err;
                worst_idx = i + 1;
            }
        }
        if worst_idx > 0 {
            (worst_idx, worst_err * 1e3)
        } else {
            (0, 0.0)
        }
    }

    fn mean_tick_interval(&self) -> f64 {
        let slice = if self.clock_tick_times.len() >= 6 {
            &self.clock_tick_times[4..]
        } else if self.clock_tick_times.len() >= 2 {
            &self.clock_tick_times[..]
        } else {
            return 0.0;
        };
        let count = slice.len() - 1;
        if count == 0 {
            return 0.0;
        }
        let sum: f64 = slice.windows(2).map(|w| w[1] - w[0]).sum();
        sum / count as f64
    }
}
