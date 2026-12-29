//! What a visitor can do to the Mechanisms room ([`Action`]), the moments
//! the page can jump straight to ([`Preset`]), and what its panel shows
//! ([`Readouts`]).

use simbiguity_math::Vec3;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::RopeId;

use super::{
    Mechanisms, ATWOOD_HEAVY, ATWOOD_LIGHT, ATWOOD_ROPE, DOOR, DOOR_HALF, DOOR_HANDLE, DOOR_HINGE,
    DOOR_PUSH, DOOR_PUSH_TIME, DRAWER, DRAWER_HALF, DRAWER_PULL, DRAWER_PULL_TIME, DRAWER_TRAVEL,
    LAMP, LAMP_ANCHOR, LAMP_BUMP, LEVER, SASH, SASH_PUSH, SASH_PUSH_TIME, SASH_ROPE_L, SASH_ROPE_R,
    SASH_TRAVEL, TACKLE_CRATE, TACKLE_HAUL, TACKLE_PULL, TACKLE_PULL_TIME, TACKLE_ROPE,
};

/// Things a visitor can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Push the door at its handle.
    PushDoor,
    /// Lock the door shut, or (if locked) solve its puzzle and unlock it.
    ToggleLock,
    /// Pull the drawer out, or push it back in.
    Drawer,
    /// Throw the lever to its other side.
    Lever,
    /// Knock the lamp.
    BumpLamp,
    /// Lift and release the Atwood machine's 2 kg weight.
    ReleaseAtwood,
    /// Push the counterweighted sash window up (or down).
    LiftSash,
    /// Part the sash window's cords so the window and weights drop.
    BreakSashCord,
    /// Haul the four-fall block and tackle to lift the 40 kg crate.
    HaulTackle,
    /// Turn the 21:9 gear pair's crank one full revolution.
    CrankGears,
    /// Wind the 20-tooth ratchet forward one turn against its 5 N·m load.
    WindRatchet,
    /// Lift the ratchet's pawl so the 5 N·m back-torque runs it back.
    ReleasePawl,
    /// Try the right key in the five-lever lock.
    TryRightKey,
    /// Try the wrong key (1 mm high on lever 3) in the five-lever lock.
    TryWrongKey,
    /// Start the seconds-pendulum anchor escapement clock ticking.
    StartClock,
}

impl Action {
    /// The action numbered `n` in the browser ABI.
    pub fn from_index(n: u32) -> Option<Action> {
        [
            Action::PushDoor,
            Action::ToggleLock,
            Action::Drawer,
            Action::Lever,
            Action::BumpLamp,
            Action::ReleaseAtwood,
            Action::LiftSash,
            Action::BreakSashCord,
            Action::HaulTackle,
            Action::CrankGears,
            Action::WindRatchet,
            Action::ReleasePawl,
            Action::TryRightKey,
            Action::TryWrongKey,
            Action::StartClock,
        ]
        .get(n as usize)
        .copied()
    }
}

/// A moment the page can jump straight to (for links and screenshots).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// As built: everything at rest.
    Start,
    /// The door pushed open and swinging back shut on its closer.
    DoorClosing,
    /// The door locked, and pushed: it does not move.
    LockedPushed,
    /// The same door after its puzzle is solved, pushed open.
    Unlocked,
    /// The drawer pulled out to its stop.
    DrawerOut,
    /// The lamp swinging after a bump.
    LampSwinging,
    /// The Atwood machine mid-fall: 2 kg descending and 1 kg rising at 3.27 m/s² with 13.08 N tension.
    Atwood,
    /// The sash window pushed up and left there, held balanced by its two 3 kg counterweights.
    SashRaised,
    /// The sash window after its cord parts: the sash drops to the sill and the weights fall.
    SashBroken,
    /// The four-fall block and tackle lifting the 40 kg crate with a quarter of the weight (98.1 N).
    BlockAndTackle,
    /// The 21:9 gear pair after one crank turn (follower at 2.333 turns).
    GearsTurning,
    /// The 20-tooth ratchet wound one turn and held against 5 N·m back-torque.
    RatchetHeld,
    /// The five-lever lock tried with the wrong key: bolt stopped by lever 3.
    WrongKeyStopped,
    /// The seconds-pendulum clock ticking steadily every 1.000 s.
    ClockTicking,
    /// The 20-tooth ratchet after its pawl is lifted and the 5 N·m load runs it back.
    RatchetReleased,
    /// The five-lever lock opened by the right key with all 5 gates aligned.
    RightKeyOpen,
}

impl Preset {
    /// The preset numbered `n` in the browser ABI.
    pub fn from_index(n: u32) -> Option<Preset> {
        [
            Preset::Start,
            Preset::DoorClosing,
            Preset::LockedPushed,
            Preset::Unlocked,
            Preset::DrawerOut,
            Preset::LampSwinging,
            Preset::Atwood,
            Preset::SashRaised,
            Preset::SashBroken,
            Preset::BlockAndTackle,
            Preset::GearsTurning,
            Preset::RatchetHeld,
            Preset::WrongKeyStopped,
            Preset::ClockTicking,
            Preset::RatchetReleased,
            Preset::RightKeyOpen,
        ]
        .get(n as usize)
        .copied()
    }
}

/// Readouts, in the order of the browser ABI's slots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readouts {
    /// Simulated time, s.
    pub time: f64,
    /// Door angle, degrees (0 = shut).
    pub door_deg: f64,
    /// 1 if the door is locked.
    pub locked: f64,
    /// Drawer travel, cm.
    pub drawer_cm: f64,
    /// Lever angle, degrees from upright.
    pub lever_deg: f64,
    /// Lamp's swing from hanging straight down, degrees.
    pub lamp_deg: f64,
    /// Bodies asleep.
    pub sleeping: f64,
    /// Atwood machine acceleration, m/s².
    pub atwood_accel: f64,
    /// Atwood machine rope tension, N.
    pub atwood_tension: f64,
    /// Sash window height above the sill, cm.
    pub sash_cm: f64,
    /// Tension in each sash cord, N.
    pub sash_tension: f64,
    /// 1 if the sash cord has parted, 0 if intact.
    pub sash_parted: f64,
    /// Four-fall block and tackle rope tension, N.
    pub tackle_tension: f64,
    /// Height the 40 kg crate has been lifted, cm.
    pub tackle_cm: f64,
    /// Driver gear turns.
    pub gear_driver_turns: f64,
    /// Follower gear turns.
    pub gear_follower_turns: f64,
    /// Follower turns per driver turn (textbook 21/9 = 2.333333).
    pub gear_ratio: f64,
    /// Teeth clicked past on the 20-tooth ratchet.
    pub ratchet_clicks: f64,
    /// Ratchet slip under 5 N·m back-torque, mrad.
    pub ratchet_slip_mrad: f64,
    /// 1 if the ratchet pawl is engaged, 0 if lifted.
    pub ratchet_pawl_engaged: f64,
    /// Radians the ratchet ran back after lifting the pawl.
    pub ratchet_released_rad: f64,
    /// Five-lever lock bolt travel, mm.
    pub lock_bolt_mm: f64,
    /// 1 if the five-lever lock bolt is thrown open, 0 otherwise.
    pub lock_thrown: f64,
    /// 1-based lever number blocking the lock stump (0 if none).
    pub lock_blocked_lever: f64,
    /// Millimetres the blocking lever stands out of its gate.
    pub lock_blocked_mm: f64,
    /// Escapement ticks counted.
    pub clock_ticks: f64,
    /// Mean seconds between clock ticks.
    pub clock_interval_s: f64,
    /// Seconds-pendulum length, metres.
    pub clock_length_m: f64,
}

impl Mechanisms {
    /// Does `action`.
    pub fn act(&mut self, action: Action) {
        self.still_frames = 0;
        match action {
            Action::PushDoor => {
                // Push on the handle, square to the door's face, wherever
                // the door has swung to.
                let door = &self.world.bodies[DOOR];
                let handle =
                    door.to_world(DOOR_HANDLE - DOOR_HINGE - Vec3::new(DOOR_HALF.x, 0.0, 0.0));
                let into = door.orientation.rotate(Vec3::new(0.0, 0.0, -DOOR_PUSH));
                self.hold(DOOR, into, handle, DOOR_PUSH_TIME);
            }
            Action::ToggleLock => {
                let j = &mut self.world.joints[DOOR];
                if j.is_locked() {
                    j.set_limit(Some(self.door_limit));
                } else {
                    // A bolt can only shoot home with the door shut.
                    j.lock_at(0.0);
                }
                self.world.bodies[DOOR].wake();
            }
            Action::Drawer => {
                let travel = self.world.joints[DRAWER].coordinate(&self.world.bodies);
                let out = travel < DRAWER_TRAVEL / 2.0;
                let dir = if out { 1.0 } else { -1.0 };
                let handle = self.world.bodies[DRAWER].to_world(Vec3::new(0.0, 0.0, DRAWER_HALF.z));
                self.hold(
                    DRAWER,
                    Vec3::new(0.0, 0.0, dir * DRAWER_PULL),
                    handle,
                    DRAWER_PULL_TIME,
                );
            }
            Action::Lever => {
                if let Some(m) = self.world.joints[LEVER].motor.as_mut() {
                    m.speed = -m.speed;
                }
                self.world.bodies[LEVER].wake();
            }
            Action::BumpLamp => {
                let lamp = &mut self.world.bodies[LAMP];
                let at = lamp.position;
                lamp.apply_impulse(LAMP_BUMP, at);
            }
            Action::ReleaseAtwood => {
                let heavy = &mut self.world.bodies[ATWOOD_HEAVY];
                heavy.position.y = 1.85;
                heavy.linear_velocity = Vec3::ZERO;
                heavy.wake();
                let light = &mut self.world.bodies[ATWOOD_LIGHT];
                light.position.y = 1.30;
                light.linear_velocity = Vec3::ZERO;
                light.wake();
            }
            Action::LiftSash => {
                let travel = self.world.joints[SASH].coordinate(&self.world.bodies);
                let dir = if travel < SASH_TRAVEL * 0.5 {
                    1.0
                } else {
                    -1.0
                };
                let at = self.world.bodies[SASH].position;
                self.hold(
                    SASH,
                    Vec3::new(0.0, dir * SASH_PUSH, 0.0),
                    at,
                    SASH_PUSH_TIME,
                );
            }
            Action::BreakSashCord => {
                let _ = self.world.part_rope(RopeId(SASH_ROPE_L));
                let _ = self.world.part_rope(RopeId(SASH_ROPE_R));
            }
            Action::HaulTackle => {
                let travel = self.world.joints[TACKLE_CRATE].coordinate(&self.world.bodies);
                let dir = if travel < 0.08 { -1.0 } else { 1.0 };
                let at = self.world.bodies[TACKLE_HAUL].position;
                self.hold(
                    TACKLE_HAUL,
                    Vec3::new(0.0, dir * TACKLE_PULL, 0.0),
                    at,
                    TACKLE_PULL_TIME,
                );
            }
            Action::CrankGears => self.clockwork.crank_gears(),
            Action::WindRatchet => self.clockwork.wind_ratchet(),
            Action::ReleasePawl => self.clockwork.release_pawl(),
            Action::TryRightKey => self.clockwork.try_lock_key(false),
            Action::TryWrongKey => self.clockwork.try_lock_key(true),
            Action::StartClock => self.clockwork.start_clock(),
        }
    }

    /// Jumps to `preset` from a fresh room, by doing what a visitor would
    /// and running the clock (so the moment is exactly reproducible).
    pub fn preset(&mut self, preset: Preset) -> Result<(), PhysicsError> {
        let paused = self.paused;
        *self = Mechanisms::new()?;
        self.paused = paused;
        match preset {
            Preset::Start => {}
            Preset::DoorClosing => {
                self.act(Action::PushDoor);
                self.run_for(1.0)?;
            }
            Preset::LockedPushed => {
                self.act(Action::ToggleLock);
                self.act(Action::PushDoor);
                self.run_for(0.25)?;
            }
            Preset::Unlocked => {
                self.act(Action::ToggleLock);
                self.run_for(0.5)?;
                self.act(Action::ToggleLock);
                self.act(Action::PushDoor);
                self.run_for(0.6)?;
            }
            Preset::DrawerOut => {
                self.act(Action::Drawer);
                self.act(Action::Lever);
                self.run_for(1.5)?;
            }
            Preset::LampSwinging => {
                self.act(Action::BumpLamp);
                self.run_for(0.45)?;
            }
            Preset::Atwood => {
                self.act(Action::ReleaseAtwood);
                self.run_for(0.25)?;
            }
            Preset::SashRaised => {
                self.act(Action::LiftSash);
                self.run_for(1.2)?;
            }
            Preset::SashBroken => {
                self.act(Action::LiftSash);
                self.run_for(0.8)?;
                self.act(Action::BreakSashCord);
                self.run_for(0.7)?;
            }
            Preset::BlockAndTackle => {
                self.act(Action::HaulTackle);
                self.run_for(1.0)?;
            }
            Preset::GearsTurning => {
                self.act(Action::CrankGears);
                self.run_for(1.5)?;
            }
            Preset::RatchetHeld => {
                self.act(Action::WindRatchet);
                self.run_for(3.0)?;
            }
            Preset::WrongKeyStopped => {
                self.act(Action::TryWrongKey);
                self.run_for(2.0)?;
            }
            Preset::ClockTicking => {
                self.act(Action::StartClock);
                self.run_for(16.0)?;
            }
            Preset::RatchetReleased => {
                self.act(Action::WindRatchet);
                self.run_for(3.0)?;
                self.act(Action::ReleasePawl);
                self.run_for(0.5)?;
            }
            Preset::RightKeyOpen => {
                self.act(Action::TryRightKey);
                self.run_for(2.0)?;
            }
        }
        Ok(())
    }

    /// What the panel shows.
    pub fn readouts(&self) -> Readouts {
        let b = &self.world.bodies;
        let j = &self.world.joints;
        let lamp_down = (LAMP_ANCHOR - b[LAMP].position)
            .normalize()
            .unwrap_or(Vec3::Y);
        let lamp = simbiguity_math::float::acos(lamp_down.dot(Vec3::Y).clamp(-1.0, 1.0));
        let cw = self.clockwork.readouts();
        Readouts {
            time: self.world.time(),
            door_deg: j[DOOR].coordinate(b).to_degrees(),
            locked: if j[DOOR].is_locked() { 1.0 } else { 0.0 },
            drawer_cm: j[DRAWER].coordinate(b) * 100.0,
            lever_deg: j[LEVER].coordinate(b).to_degrees(),
            lamp_deg: lamp.to_degrees(),
            sleeping: b.iter().filter(|b| b.sleeping).count() as f64,
            atwood_accel: self.atwood_accel,
            atwood_tension: self.world.rope_tension(RopeId(ATWOOD_ROPE)),
            sash_cm: j[SASH].coordinate(b).max(0.0) * 100.0,
            sash_tension: self.world.rope_tension(RopeId(SASH_ROPE_L)),
            sash_parted: if self.world.rope_parted(RopeId(SASH_ROPE_L)) {
                1.0
            } else {
                0.0
            },
            tackle_tension: self.world.rope_tension(RopeId(TACKLE_ROPE)),
            tackle_cm: j[TACKLE_CRATE].coordinate(b) * 100.0,
            gear_driver_turns: cw.gear_driver_turns,
            gear_follower_turns: cw.gear_follower_turns,
            gear_ratio: cw.gear_ratio,
            ratchet_clicks: cw.ratchet_clicks,
            ratchet_slip_mrad: cw.ratchet_slip_mrad,
            ratchet_pawl_engaged: cw.ratchet_pawl_engaged,
            ratchet_released_rad: cw.ratchet_released_rad,
            lock_bolt_mm: cw.lock_bolt_mm,
            lock_thrown: cw.lock_thrown,
            lock_blocked_lever: cw.lock_blocked_lever,
            lock_blocked_mm: cw.lock_blocked_mm,
            clock_ticks: cw.clock_ticks,
            clock_interval_s: cw.clock_interval_s,
            clock_length_m: cw.clock_length_m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The browser numbers actions 0–14 in the order the page's buttons
    /// list them; any other number is refused rather than guessed.
    #[test]
    fn actions_are_numbered_for_the_browser() {
        assert_eq!(Action::from_index(0), Some(Action::PushDoor));
        assert_eq!(Action::from_index(1), Some(Action::ToggleLock));
        assert_eq!(Action::from_index(4), Some(Action::BumpLamp));
        assert_eq!(Action::from_index(8), Some(Action::HaulTackle));
        assert_eq!(Action::from_index(9), Some(Action::CrankGears));
        assert_eq!(Action::from_index(10), Some(Action::WindRatchet));
        assert_eq!(Action::from_index(11), Some(Action::ReleasePawl));
        assert_eq!(Action::from_index(12), Some(Action::TryRightKey));
        assert_eq!(Action::from_index(13), Some(Action::TryWrongKey));
        assert_eq!(Action::from_index(14), Some(Action::StartClock));
        assert_eq!(Action::from_index(15), None);
    }

    /// Presets are numbered 0–15 to match the page's URL names; an unknown
    /// number is refused.
    #[test]
    fn presets_are_numbered_for_the_browser() {
        assert_eq!(Preset::from_index(0), Some(Preset::Start));
        assert_eq!(Preset::from_index(3), Some(Preset::Unlocked));
        assert_eq!(Preset::from_index(5), Some(Preset::LampSwinging));
        assert_eq!(Preset::from_index(9), Some(Preset::BlockAndTackle));
        assert_eq!(Preset::from_index(10), Some(Preset::GearsTurning));
        assert_eq!(Preset::from_index(11), Some(Preset::RatchetHeld));
        assert_eq!(Preset::from_index(12), Some(Preset::WrongKeyStopped));
        assert_eq!(Preset::from_index(13), Some(Preset::ClockTicking));
        assert_eq!(Preset::from_index(14), Some(Preset::RatchetReleased));
        assert_eq!(Preset::from_index(15), Some(Preset::RightKeyOpen));
        assert_eq!(Preset::from_index(16), None);
    }

    /// The room as built reads: time 0, door shut and free, drawer in,
    /// lever on its +40° stop, lamp hanging straight down.
    #[test]
    fn a_fresh_room_reads_at_rest() {
        let m = Mechanisms::new().unwrap();
        let r = m.readouts();
        assert_eq!(r.time, 0.0);
        assert!(r.door_deg.abs() < 1e-9 && r.locked == 0.0);
        assert!(r.drawer_cm.abs() < 1e-9);
        assert!((r.lever_deg - 40.0).abs() < 1e-9, "{}", r.lever_deg);
        assert!(r.lamp_deg.abs() < 1e-6, "{}", r.lamp_deg);
    }

    /// Toggling the lock twice is a puzzle locked and then solved: the
    /// door's original stops (0° to 100°) come back, not a free hinge.
    #[test]
    fn toggling_the_lock_twice_restores_the_door_stops() {
        let mut m = Mechanisms::new().unwrap();
        m.act(Action::ToggleLock);
        assert_eq!(m.readouts().locked, 1.0);
        m.act(Action::ToggleLock);
        assert_eq!(m.readouts().locked, 0.0);
        assert_eq!(m.world().joints[DOOR].limit, Some(m.door_limit));
    }

    /// Throwing the lever just reverses its motor: two throws put the
    /// motor back the way it started.
    #[test]
    fn throwing_the_lever_reverses_its_motor() {
        let mut m = Mechanisms::new().unwrap();
        let speed = |m: &Mechanisms| m.world().joints[LEVER].motor.map(|mo| mo.speed);
        let start = speed(&m);
        m.act(Action::Lever);
        assert_eq!(speed(&m), start.map(|s| -s));
        m.act(Action::Lever);
        assert_eq!(speed(&m), start);
    }
}
