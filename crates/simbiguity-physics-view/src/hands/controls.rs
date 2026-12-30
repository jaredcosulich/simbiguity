//! The moments the Hands page can jump straight to ([`Preset`]), each
//! played out by moving the hand exactly as a visitor would.

use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
#[cfg(test)]
use simbiguity_physics::BodyId;
use simbiguity_physics::{HandId, PhysicsInput};

use super::{
    Hands, BOOK, BOOK_AT, BOX_FLOOR, DOOR, DOOR_HANDLE, DRAWER, DRAWER_AT, DRAWER_HALF, KEYHOLE,
    KEYHOLE_BLOCK_HALF, PIN, PIN_AT, PIN_HALF, STEP_HZ, WARDROBE, WARDROBE_AT, WARDROBE_HALF,
};

/// A moment the page can jump straight to (for links and screenshots).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// As built: everything at rest, the hand empty.
    Start,
    /// The book lifted 30 cm and held.
    BookLifted,
    /// The puzzle box lifted and tilted 15°: the marble has rolled.
    BoxTilted,
    /// Both hands pulling up on the wardrobe: it does not leave the floor.
    WardrobeTooHeavy,
    /// The wardrobe dragged 40 cm across the floor instead.
    WardrobeDragged,
    /// The door pulled hard against its closed stop: it stays shut.
    DoorAgainstStop,
    /// The door pushed open at its handle.
    DoorPushedOpen,
    /// The drawer pulled out to its stop.
    DrawerOut,
    /// The pin lined up in precision mode and pushed into the keyhole.
    PinInKeyhole,
}

impl Preset {
    /// The preset numbered `n` in the browser ABI.
    pub fn from_index(n: u32) -> Option<Preset> {
        [
            Preset::Start,
            Preset::BookLifted,
            Preset::BoxTilted,
            Preset::WardrobeTooHeavy,
            Preset::WardrobeDragged,
            Preset::DoorAgainstStop,
            Preset::DoorPushedOpen,
            Preset::DrawerOut,
            Preset::PinInKeyhole,
        ]
        .get(n as usize)
        .copied()
    }
}

impl Hands {
    /// Moves the hand in a straight line to `to`, turned `turn`, over
    /// `seconds`, one small move per fixed step, as a steady hand would.
    fn glide(&mut self, to: Vec3, turn: Quat, seconds: f64) -> Result<(), PhysicsError> {
        let steps = simbiguity_math::float::round(seconds * STEP_HZ).max(1.0) as u32;
        let from = self.world.hands[0].target;
        let eye = self.camera.eye();
        for k in 1..=steps {
            let f = f64::from(k) / f64::from(steps);
            // In precision mode the visitor's pointer moves further than
            // the hand; ask for the pointer position that lands here.
            let wanted = self.world.hands[0].pointer_for(from + (to - from) * f);
            self.world.apply(PhysicsInput::MoveHand {
                hand: HandId(0),
                eye,
                wanted,
                turn,
            });
            self.world.step(1.0 / STEP_HZ)?;
        }
        Ok(())
    }

    /// Jumps to `preset` from a fresh room, by moving the hand as a
    /// visitor would and running the clock (so the moment is exactly
    /// reproducible).
    pub fn preset(&mut self, preset: Preset) -> Result<(), PhysicsError> {
        let paused = self.paused;
        *self = Hands::new()?;
        self.paused = paused;
        let flat = Quat::IDENTITY;
        match preset {
            Preset::Start => {}
            Preset::BookLifted => {
                let top = BOOK_AT + Vec3::new(0.0, 0.02, 0.0);
                self.take(BOOK, top)?;
                self.glide(top + Vec3::new(0.0, 0.3, 0.0), flat, 1.0)?;
                self.run_for(0.5)?;
            }
            Preset::BoxTilted => self.tilt_box()?,
            Preset::WardrobeTooHeavy => {
                let top = WARDROBE_AT + Vec3::new(0.0, WARDROBE_HALF.y, 0.0);
                self.take(WARDROBE, top)?;
                self.glide(top + Vec3::new(0.0, 0.4, 0.0), flat, 1.0)?;
                self.run_for(0.5)?;
            }
            Preset::WardrobeDragged => {
                let side = WARDROBE_AT + Vec3::new(-WARDROBE_HALF.x, 0.0, 0.0);
                self.take(WARDROBE, side)?;
                self.glide(side + Vec3::new(-0.4, 0.0, 0.0), flat, 2.0)?;
                self.run_for(0.5)?;
            }
            Preset::DoorAgainstStop => {
                let handle = door_handle(self);
                self.take(DOOR, handle)?;
                self.glide(handle + Vec3::new(0.0, 0.0, 0.5), flat, 0.5)?;
                self.run_for(0.5)?;
            }
            Preset::DoorPushedOpen => {
                let handle = door_handle(self);
                self.take(DOOR, handle)?;
                self.glide(handle + Vec3::new(-0.2, 0.0, -0.5), flat, 1.0)?;
                self.run_for(0.3)?;
            }
            Preset::DrawerOut => {
                let knob = DRAWER_AT + Vec3::new(0.0, 0.0, DRAWER_HALF.z);
                self.take(DRAWER, knob)?;
                self.glide(knob + Vec3::new(0.0, 0.0, 0.45), flat, 1.0)?;
                self.run_for(0.4)?;
            }
            Preset::PinInKeyhole => self.insert_pin()?,
        }
        self.place_dynamic();
        Ok(())
    }

    /// Lifts the puzzle box by its floor, then turns the hand 15° about
    /// the box's long side: the marble inside rolls downhill.
    fn tilt_box(&mut self) -> Result<(), PhysicsError> {
        let grip = self.world.bodies[BOX_FLOOR].position;
        self.take(BOX_FLOOR, grip)?;
        let up = grip + Vec3::new(0.0, 0.15, 0.0);
        self.glide(up, Quat::IDENTITY, 0.8)?;
        self.run_for(0.3)?;
        let tilt = Quat::from_axis_angle(Vec3::Z, 15f64.to_radians());
        self.glide(up, tilt, 0.3)?;
        self.run_for(0.6)
    }

    /// Holds the pin by its back end and brings its tip just above the
    /// mouth of the slot, then switches to precision mode for the fine
    /// work: lowering it in line and pushing it home.
    fn insert_pin(&mut self) -> Result<(), PhysicsError> {
        let flat = Quat::IDENTITY;
        let back = PIN_AT + Vec3::new(0.0, 0.0, PIN_HALF);
        self.take(PIN, back)?;
        let tip_to_back = Vec3::new(0.0, 0.0, 2.0 * PIN_HALF);
        let mouth = KEYHOLE + Vec3::new(0.0, 0.0, KEYHOLE_BLOCK_HALF.z + 0.02);
        self.glide(mouth + tip_to_back + Vec3::new(0.0, 0.03, 0.0), flat, 1.0)?;
        let wanted = self.world.hands[0].target;
        self.world.apply(PhysicsInput::SetPrecision {
            hand: HandId(0),
            on: true,
            wanted,
        });
        self.glide(mouth + tip_to_back, flat, 0.8)?;
        self.glide(mouth + tip_to_back - Vec3::new(0.0, 0.0, 0.05), flat, 1.0)?;
        self.run_for(0.3)
    }
}

/// The door's handle, in the world, wherever the door has swung to.
fn door_handle(h: &Hands) -> Vec3 {
    h.world.bodies[DOOR].to_world(DOOR_HANDLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::Readouts;

    fn after(preset: Preset) -> Readouts {
        let mut h = Hands::new().expect("room");
        h.preset(preset).expect("played out");
        h.readouts()
    }

    /// Presets are numbered 0..=8 in the browser ABI, in the order listed;
    /// anything past the end is not a preset.
    #[test]
    fn from_index_numbers_presets_in_order() {
        assert_eq!(Preset::from_index(0), Some(Preset::Start));
        assert_eq!(Preset::from_index(2), Some(Preset::BoxTilted));
        assert_eq!(Preset::from_index(8), Some(Preset::PinInKeyhole));
        assert_eq!(Preset::from_index(9), None);
    }

    /// The starting room: nothing held, nothing moved.
    #[test]
    fn start_preset_is_the_room_at_rest() {
        let r = after(Preset::Start);
        assert_eq!(r.held, -1.0);
        assert_eq!(r.time, 0.0);
        assert!(r.door_deg.abs() < 1e-9 && r.drawer_cm.abs() < 1e-9);
    }

    /// The 1 kg book lifted 30 cm hangs 4.9 mm (m·g/k) under the hand:
    /// about 29.5 cm above where it lay.
    #[test]
    fn book_lifted_rises_thirty_centimetres_less_its_sag() {
        let r = after(Preset::BookLifted);
        assert_eq!(r.held, BOOK as f64);
        assert!((r.book_cm - 29.5).abs() < 0.3, "book at {} cm", r.book_cm);
        assert!((r.sag_mm - 4.9).abs() < 0.3, "sag {} mm", r.sag_mm);
    }

    /// Tilting the puzzle box 15° sends the marble rolling away from the
    /// middle of the box.
    #[test]
    fn box_tilted_rolls_the_marble() {
        let r = after(Preset::BoxTilted);
        assert_eq!(r.held, BOX_FLOOR as f64);
        assert!(r.marble_cm.abs() > 3.0, "marble at {} cm", r.marble_cm);
    }

    /// Both hands (250 N) cannot lift the 294 N wardrobe: it stays on
    /// the floor while the hand strains at its limit.
    #[test]
    fn wardrobe_too_heavy_stays_on_the_floor() {
        let r = after(Preset::WardrobeTooHeavy);
        assert!(
            r.wardrobe_lift_mm.abs() < 0.1,
            "lifted {} mm",
            r.wardrobe_lift_mm
        );
        assert!(r.strain > 99.0, "strain {} %", r.strain);
    }

    /// Too heavy to lift, the wardrobe can still be dragged across the
    /// floor: most of the 40 cm the hand moved.
    #[test]
    fn wardrobe_dragged_slides_along_the_floor() {
        let r = after(Preset::WardrobeDragged);
        assert!(
            r.wardrobe_moved_cm > 30.0,
            "dragged {} cm",
            r.wardrobe_moved_cm
        );
        assert!(r.wardrobe_lift_mm.abs() < 1.0);
    }

    /// Pulled hard toward its closed stop, the door stays shut.
    #[test]
    fn door_against_stop_stays_shut() {
        let r = after(Preset::DoorAgainstStop);
        assert!(r.door_deg.abs() < 0.5, "door at {}°", r.door_deg);
    }

    /// Pushed at its handle the other way, the door swings open.
    #[test]
    fn door_pushed_open_swings() {
        let r = after(Preset::DoorPushedOpen);
        assert!(r.door_deg > 10.0, "door at {}°", r.door_deg);
    }

    /// Pulled 45 cm, the drawer stops at its 30 cm stop.
    #[test]
    fn drawer_out_stops_at_its_travel() {
        let r = after(Preset::DrawerOut);
        assert!(
            (r.drawer_cm - 30.0).abs() < 0.5,
            "drawer at {} cm",
            r.drawer_cm
        );
    }

    /// Lined up in precision mode and pushed home, the pin goes into the
    /// 1 cm keyhole: its tip is past the mouth and precision is on.
    #[test]
    fn pin_in_keyhole_goes_in() {
        let r = after(Preset::PinInKeyhole);
        assert!(r.pin_depth_mm > 20.0, "pin {} mm in", r.pin_depth_mm);
        assert_eq!(r.precision, 1.0);
    }

    /// A preset starts from a fresh room but keeps the pause switch, so a
    /// paused screenshot link stays paused.
    #[test]
    fn preset_keeps_the_pause_switch() {
        let mut h = Hands::new().expect("room");
        h.set_paused(true);
        h.preset(Preset::BookLifted).expect("played out");
        assert!(h.paused);
    }

    /// Clicking directly on the grab pin's projected centre at the default
    /// camera takes hold of the pin.
    #[test]
    fn pointer_down_at_pin_centre_picks_the_pin() {
        let mut h = Hands::new().expect("room");
        let (w, ht) = (960.0, 600.0);
        let (px, py) = h.camera().project(PIN_AT, w, ht).expect("pin in view");
        assert_eq!(h.pointer_down(px, py, w, ht), Some(PIN));
        assert_eq!(h.world().hands[0].grip.map(|g| g.body), Some(BodyId(PIN)));
    }

    /// A pointer-down 3 px off the pin's projected centre still picks the
    /// pin at the default zoom.
    #[test]
    fn pointer_three_pixels_off_the_pin_still_picks_it() {
        let (w, ht) = (960.0, 600.0);
        for (dx, dy) in [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)] {
            let mut h = Hands::new().expect("room");
            h.preset(Preset::Start).expect("start");
            let (px, py) = h.camera().project(PIN_AT, w, ht).expect("pin in view");
            let picked = h.pointer_down(px + dx, py + dy, w, ht);
            let pin_picked = usize::from(picked == Some(PIN));
            assert_eq!(
                pin_picked, 1,
                "offset ({dx}, {dy}) picked {picked:?} instead of PIN ({PIN})"
            );
        }
    }

    /// A pointer-down 3 px off a clear point on the table top still hits
    /// the fixed table (body 0) and grabs no movable object.
    #[test]
    fn pointer_three_pixels_off_table_top_still_hits_table() {
        let mut h = Hands::new().expect("room");
        let (w, ht) = (960.0, 600.0);
        let table_pt = Vec3::new(0.35, crate::hands::TABLE_TOP, 0.35);
        let (px, py) = h.camera().project(table_pt, w, ht).expect("table in view");
        let ray = h.camera().ray(px + 3.0, py, w, ht);
        let tol = h.pick_tolerance(ht);
        let hit =
            h.world()
                .pick_with_tolerance(ray.origin, ray.dir, crate::hands::POINTER_REACH, tol);
        assert!(
            matches!(
                hit,
                Some(simbiguity_physics::Pick::Body {
                    index: BodyId(0),
                    ..
                })
            ),
            "expected fixed table body 0, got {hit:?}"
        );
        assert_eq!(h.pointer_down(px + 3.0, py, w, ht), None);
    }

    /// At the default camera on a 960×600 canvas, the grab pin's rest
    /// highlight halo spans at least 8 pixels across the screen.
    #[test]
    fn pin_highlight_spans_at_least_eight_pixels() {
        let mut h = Hands::new().expect("room");
        h.preset(Preset::Start).expect("start");
        let (w, ht) = (960.0, 600.0);
        let mat = crate::hands::highlight::rest_highlight_material();
        let pin_pos = h.world().bodies[PIN].position;
        let node = h
            .scene()
            .nodes
            .iter()
            .find(|n| {
                n.material == mat
                    && (n.transform.transform_point(Vec3::ZERO) - pin_pos).length() < 1e-9
            })
            .expect("pin rest highlight node present");
        let poles = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for pole in poles {
            let world_pt = node.transform.transform_point(pole);
            let (sx, sy) = h.camera().project(world_pt, w, ht).expect("pole in view");
            min_x = min_x.min(sx);
            max_x = max_x.max(sx);
            min_y = min_y.min(sy);
            max_y = max_y.max(sy);
        }
        let span_x = max_x - min_x;
        let span_y = max_y - min_y;
        assert!(
            span_x >= 8.0 && span_y >= 8.0,
            "pin highlight span ({span_x:.2} × {span_y:.2} px) must be at least 8 px"
        );
    }

    /// While the pin is held (`Preset::PinInKeyhole`), its rest highlight
    /// halo is hidden because the grip marker covers it.
    #[test]
    fn held_pin_hides_rest_highlight_and_shows_grip_marker() {
        let mut h = Hands::new().expect("room");
        h.preset(Preset::PinInKeyhole).expect("preset");
        let mat = crate::hands::highlight::rest_highlight_material();
        let pin_pos = h.world().bodies[PIN].position;
        let pin_halo = h.scene().nodes.iter().any(|n| {
            n.material == mat && (n.transform.transform_point(Vec3::ZERO) - pin_pos).length() < 0.05
        });
        assert!(!pin_halo, "held pin should not show its rest highlight");
        let hand_target = h.world().hands[0].target;
        let has_grip_marker = h.scene().nodes.iter().any(|n| {
            n.material != mat
                && (n.transform.transform_point(Vec3::ZERO) - hand_target).length() < 1e-9
        });
        assert!(has_grip_marker, "held pin should show the grip marker");
    }
}
