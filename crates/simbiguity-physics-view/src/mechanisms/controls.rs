//! What a visitor can do to the Mechanisms room ([`Action`]), the moments
//! the page can jump straight to ([`Preset`]), and what its panel shows
//! ([`Readouts`]).

use simbiguity_math::Vec3;
use simbiguity_physics::error::PhysicsError;

use super::{
    Mechanisms, DOOR, DOOR_HALF, DOOR_HANDLE, DOOR_HINGE, DOOR_PUSH, DOOR_PUSH_TIME, DRAWER,
    DRAWER_HALF, DRAWER_PULL, DRAWER_PULL_TIME, DRAWER_TRAVEL, LAMP, LAMP_ANCHOR, LAMP_BUMP, LEVER,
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
    /// Bodies asleep (of 4).
    pub sleeping: f64,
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
        Readouts {
            time: self.world.time(),
            door_deg: j[DOOR].coordinate(b).to_degrees(),
            locked: if j[DOOR].is_locked() { 1.0 } else { 0.0 },
            drawer_cm: j[DRAWER].coordinate(b) * 100.0,
            lever_deg: j[LEVER].coordinate(b).to_degrees(),
            lamp_deg: lamp.to_degrees(),
            sleeping: b.iter().filter(|b| b.sleeping).count() as f64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The browser numbers actions 0–4 in the order the page's buttons
    /// list them; any other number is refused rather than guessed.
    #[test]
    fn actions_are_numbered_for_the_browser() {
        assert_eq!(Action::from_index(0), Some(Action::PushDoor));
        assert_eq!(Action::from_index(1), Some(Action::ToggleLock));
        assert_eq!(Action::from_index(4), Some(Action::BumpLamp));
        assert_eq!(Action::from_index(5), None);
    }

    /// Presets are numbered 0–5 to match the page's URL names; an unknown
    /// number is refused.
    #[test]
    fn presets_are_numbered_for_the_browser() {
        assert_eq!(Preset::from_index(0), Some(Preset::Start));
        assert_eq!(Preset::from_index(3), Some(Preset::Unlocked));
        assert_eq!(Preset::from_index(5), Some(Preset::LampSwinging));
        assert_eq!(Preset::from_index(6), None);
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
