//! What the Hands page's panel shows ([`Readouts`]), measured from the
//! physics, in the order of the browser ABI's slots ([`Readouts::slot`]).

use simbiguity_math::Vec3;
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::Hand;

use super::{
    Hands, BOOK, BOOK_AT, BOX_FLOOR, DOOR_JOINT, DRAWER_JOINT, KEYHOLE, KEYHOLE_BLOCK_HALF, MARBLE,
    PIN, PIN_HALF, PIN_RADIUS, WARDROBE, WARDROBE_AT,
};

/// Readouts, in the order of the browser ABI's slots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readouts {
    /// Simulated time, s.
    pub time: f64,
    /// The body held, or −1.
    pub held: f64,
    /// How hard the hand pulls, % of its strength.
    pub strain: f64,
    /// How far the held point hangs below the hand, mm.
    pub sag_mm: f64,
    /// Book height above the table, cm.
    pub book_cm: f64,
    /// Marble's distance from the box's middle, cm (along the box).
    pub marble_cm: f64,
    /// Wardrobe's lift off the floor, mm.
    pub wardrobe_lift_mm: f64,
    /// Wardrobe dragged along the floor, cm.
    pub wardrobe_moved_cm: f64,
    /// Door angle, degrees (0 = shut).
    pub door_deg: f64,
    /// Drawer travel, cm.
    pub drawer_cm: f64,
    /// How far the pin's tip is into the keyhole, mm (negative: short).
    pub pin_depth_mm: f64,
    /// 1 in precision mode.
    pub precision: f64,
}

impl Readouts {
    /// The value in browser ABI slot `i`: 0 time, 1 body held, 2 strain,
    /// 3 sag, 4 book, 5 marble, 6 wardrobe lift, 7 wardrobe dragged,
    /// 8 door, 9 drawer, 10 pin depth, 11 precision. `None` past the end.
    pub fn slot(&self, i: u32) -> Option<f64> {
        let slots = [
            self.time,
            self.held,
            self.strain,
            self.sag_mm,
            self.book_cm,
            self.marble_cm,
            self.wardrobe_lift_mm,
            self.wardrobe_moved_cm,
            self.door_deg,
            self.drawer_cm,
            self.pin_depth_mm,
            self.precision,
        ];
        slots.get(i as usize).copied()
    }
}

impl Hands {
    /// What the panel shows.
    pub fn readouts(&self) -> Readouts {
        let b = &self.world.bodies;
        let j = &self.world.joints;
        let hand = &self.world.hands[0];
        let (held, sag) = held_sag(hand, b);
        let marble = b[BOX_FLOOR].to_local(b[MARBLE].position);
        Readouts {
            time: self.world.time(),
            held,
            strain: hand.strain * 100.0,
            sag_mm: sag,
            book_cm: (b[BOOK].position.y - BOOK_AT.y) * 100.0,
            marble_cm: marble.x * 100.0,
            wardrobe_lift_mm: (b[WARDROBE].position.y - WARDROBE_AT.y) * 1000.0,
            wardrobe_moved_cm: (WARDROBE_AT.x - b[WARDROBE].position.x) * 100.0,
            door_deg: j[DOOR_JOINT].coordinate(b).to_degrees(),
            drawer_cm: j[DRAWER_JOINT].coordinate(b) * 100.0,
            pin_depth_mm: pin_depth_mm(&b[PIN]),
            precision: if hand.precision.is_some() { 1.0 } else { 0.0 },
        }
    }
}

/// The body `hand` holds (−1 for none) and how far, in millimetres, the
/// held point hangs from the hand: the grip's stretch.
pub(super) fn held_sag(hand: &Hand, bodies: &[RigidBody]) -> (f64, f64) {
    match hand.grip.and_then(|g| Some((g, bodies.get(g.body)?))) {
        Some((g, body)) => (
            g.body as f64,
            (hand.target - body.to_world(g.local_point)).length() * 1000.0,
        ),
        None => (-1.0, 0.0),
    }
}

/// How far the pin's tip has gone past the keyhole's mouth, millimetres
/// (negative: still short of it). The pin is a capsule whose −Y end is
/// its tip; laid along Z, it points −Z, into the keyhole.
pub(super) fn pin_depth_mm(pin: &RigidBody) -> f64 {
    let axis = pin.orientation.rotate(Vec3::Y);
    let tip = pin.position - axis * (PIN_HALF + PIN_RADIUS);
    let mouth_z = KEYHOLE.z + KEYHOLE_BLOCK_HALF.z;
    (mouth_z - tip.z) * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Quat;
    use simbiguity_physics::HandSettings;

    fn readouts() -> Readouts {
        Readouts {
            time: 0.0,
            held: 1.0,
            strain: 2.0,
            sag_mm: 3.0,
            book_cm: 4.0,
            marble_cm: 5.0,
            wardrobe_lift_mm: 6.0,
            wardrobe_moved_cm: 7.0,
            door_deg: 8.0,
            drawer_cm: 9.0,
            pin_depth_mm: 10.0,
            precision: 11.0,
        }
    }

    /// The ABI slots come out in the documented order (here each field
    /// holds its own slot number), and asking past the end gives nothing,
    /// which the bridge turns into NaN.
    #[test]
    fn slot_order_matches_the_browser_abi() {
        let r = readouts();
        for i in 0..12 {
            assert_eq!(r.slot(i), Some(f64::from(i)));
        }
        assert_eq!(r.slot(12), None);
        assert_eq!(r.slot(u32::MAX), None);
    }

    fn box_at(at: Vec3) -> RigidBody {
        RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), at).expect("valid box")
    }

    /// An empty hand holds body −1 with no sag.
    #[test]
    fn held_sag_of_an_empty_hand() {
        let hand = Hand::new(HandSettings::ONE_HAND, Vec3::ZERO).expect("valid hand");
        assert_eq!(held_sag(&hand, &[]), (-1.0, 0.0));
    }

    /// Holding body 0 at its top, with the hand 5 mm above that point,
    /// reads body 0 and a 5 mm sag.
    #[test]
    fn held_sag_measures_hand_to_held_point() {
        let mut bodies = [box_at(Vec3::ZERO)];
        let mut hand = Hand::new(HandSettings::ONE_HAND, Vec3::ZERO).expect("valid hand");
        hand.grab(&mut bodies, 0, Vec3::new(0.0, 0.1, 0.0), false)
            .expect("grabbed");
        hand.target = Vec3::new(0.0, 0.105, 0.0);
        let (held, sag) = held_sag(&hand, &bodies);
        assert_eq!(held, 0.0);
        assert!((sag - 5.0).abs() < 1e-9);
    }

    /// A grip naming a body that is not there reads as an empty hand
    /// rather than panicking.
    #[test]
    fn held_sag_of_a_missing_body_reads_empty() {
        let mut bodies = [box_at(Vec3::ZERO)];
        let mut hand = Hand::new(HandSettings::ONE_HAND, Vec3::ZERO).expect("valid hand");
        hand.grab(&mut bodies, 0, Vec3::ZERO, false)
            .expect("grabbed");
        assert_eq!(held_sag(&hand, &[]), (-1.0, 0.0));
    }

    fn pin_at(at: Vec3) -> RigidBody {
        let mut pin = RigidBody::new_capsule(0.03, PIN_HALF, PIN_RADIUS, at).expect("valid pin");
        pin.orientation = Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2);
        pin
    }

    /// With the pin's tip exactly at the keyhole's mouth the depth is 0;
    /// pushed 33 mm further in (−z) it reads 33 mm; held back 1 cm it
    /// reads −10 mm.
    #[test]
    fn pin_depth_is_measured_from_the_mouth() {
        let mouth_z = KEYHOLE.z + KEYHOLE_BLOCK_HALF.z;
        let reach = PIN_HALF + PIN_RADIUS;
        let at_mouth = Vec3::new(KEYHOLE.x, KEYHOLE.y, mouth_z + reach);
        assert!(pin_depth_mm(&pin_at(at_mouth)).abs() < 1e-9);
        let inside = at_mouth - Vec3::new(0.0, 0.0, 0.033);
        assert!((pin_depth_mm(&pin_at(inside)) - 33.0).abs() < 1e-9);
        let short = at_mouth + Vec3::new(0.0, 0.0, 0.01);
        assert!((pin_depth_mm(&pin_at(short)) + 10.0).abs() < 1e-9);
    }
}
