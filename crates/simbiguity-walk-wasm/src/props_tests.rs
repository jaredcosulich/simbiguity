//! Tests for the walk room's loose props: books on the shelf, the crate
//! pyramid and the crate on the ramp, all rigid bodies made of catalog
//! materials. Each replays what a demo link does, natively.

use simbiguity_math::float::tan;
use simbiguity_math::Vec3;

use crate::props::{piece_material, props, CRATE_HALF, PYRAMID};
use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
use crate::view::{WalkView, WALK_STEP};
use crate::walk::*;
use crate::walk_level::{RAMP_DEGREES, SHELF};

/// Steps in one simulated second.
fn seconds(s: f64) -> usize {
    (s / WALK_STEP).round() as usize
}

/// A view posed at `at = [x, y, z, yaw°, pitch°]`, left standing still.
fn posed(at: [f64; 5]) -> WalkView {
    let mut v = WalkView::new().unwrap();
    v.set_pose(
        Vec3::new(at[0], at[1], at[2]),
        at[3].to_radians(),
        at[4].to_radians(),
    );
    v.step().unwrap();
    v
}

fn run(v: &mut WalkView, steps: usize) {
    for _ in 0..steps {
        v.step().unwrap();
    }
}

/// The room holds 25 props in a fixed order: 18 paper books, a pyramid of
/// six pine crates, and the oak crate on the ramp last. Every one gets its
/// mass from its material, so none is the placeholder 1 kg.
#[test]
fn props_are_made_of_catalog_materials() {
    let all = props().unwrap();
    assert_eq!(all.len(), 25);
    let count = |label: &str| all.iter().filter(|p| p.label == label).count();
    assert_eq!(count("Book (paper)"), 18);
    assert_eq!(count("Crate (pine)"), 6);
    let last = all.last().unwrap();
    assert_eq!(last.label, "Crate on the ramp (oak)");
    assert_eq!(last.body.material, Some("oak"));
    for p in &all {
        assert!(
            p.body.mass > 0.0 && p.body.mass != 1.0,
            "{} weighs {}",
            p.label,
            p.body.mass
        );
    }
}

/// The hollow pine crates weigh what their boards weigh: a 0.4 m crate of
/// 1.5 cm pine (500 kg/m³) has 0.4³ − 0.37³ = 0.01335 m³ of wood, 6.68 kg,
/// light enough for a shove to topple.
#[test]
fn crates_are_hollow() {
    let crate_body = props()
        .unwrap()
        .into_iter()
        .find(|p| p.label == "Crate (pine)")
        .unwrap()
        .body;
    let wood = 0.4f64.powi(3) - 0.37f64.powi(3);
    assert!(
        (crate_body.mass - 500.0 * wood).abs() < 1e-9,
        "{}",
        crate_body.mass
    );
}

/// Level pieces are surfaced by the first word of their label: floors and
/// stairs are oak, walls lime plaster, the ramp and shelf pine, the steep
/// slope slate, and anything else concrete.
#[test]
fn pieces_take_materials_by_name() {
    assert_eq!(piece_material("Floor"), "oak");
    assert_eq!(piece_material("Stairs (10 × 0.2 m)"), "oak");
    assert_eq!(piece_material("Wall"), "lime-plaster");
    assert_eq!(piece_material("Ramp (20°)"), "pine");
    assert_eq!(piece_material("Bookshelf (pine)"), "pine");
    assert_eq!(piece_material("Steep slope (50°)"), "slate");
    assert_eq!(piece_material("Platform"), "concrete");
}

/// Left alone, every prop settles where it was placed and falls asleep
/// within three seconds: the readouts say 0 moving and 25 asleep. A demo
/// room that keeps simulating resting objects would waste the frame.
#[test]
fn props_settle_and_sleep() {
    let mut v = WalkView::new().unwrap();
    run(&mut v, seconds(3.0));
    let r = v.readouts();
    assert_eq!((r[11], r[12]), (0.0, 25.0));
}

/// Looking at a book on the upper shelf from the front and pressing E
/// pushes it level, away from the walker; it tips off the open back of the
/// shelf and lands on the floor (its centre below 0.2 m), behind the shelf.
#[test]
fn pushed_book_falls_off_the_back_of_the_shelf() {
    let mut v = posed([-2.3, 0.0, 5.0, 90.0, -17.0]);
    // Books (bodies 1..=18) fallen to the floor behind the shelf.
    let fallen = |v: &WalkView| {
        v.world.bodies[1..=18]
            .iter()
            .filter(|b| b.position.y < 0.2 && b.position.x < SHELF.x)
            .count()
    };
    assert_eq!(fallen(&v), 0);
    assert!(v.push(), "a book should be in reach under the crosshair");
    run(&mut v, seconds(2.0));
    assert!(fallen(&v) >= 1, "no book reached the floor");
}

/// E does nothing when no prop is under the crosshair (here, the walker
/// looks at the floor at the start) or when it is out of reach.
#[test]
fn push_needs_a_prop_in_reach() {
    let mut v = WalkView::new().unwrap();
    v.step().unwrap();
    assert!(!v.push());
    let mut far = posed([4.2, 0.0, 2.0, 180.0, -5.0]);
    assert!(!far.push(), "the pyramid is over 4 m away");
}

/// Shoving a middle-row crate topples the pyramid: the top crate, no longer
/// supported, ends up lower than it started (resting on the floor or a
/// fallen crate).
#[test]
fn pushed_crate_topples_the_pyramid() {
    let top_index = 1 + 18 + 5;
    let mut v = posed([3.99, 0.0, 4.4, 180.0, -29.0]);
    let top_y = v.world.bodies[top_index].position.y;
    assert!((top_y - (PYRAMID.y + 5.0 * CRATE_HALF)).abs() < 0.01);
    assert!(v.push());
    run(&mut v, seconds(3.0));
    assert!(v.world.bodies[top_index].position.y < top_y - CRATE_HALF);
}

/// Dry, the ramp grips the oak crate with μ ≈ 0.50 > tan 20° ≈ 0.36, so it
/// stays. Soaked, μ falls to 0.60 × 0.50 ≈ 0.30 < 0.36 and it slides down,
/// faster than 0.5 m/s within a second (the slope's net pull is
/// g(sin 20° − 0.30 cos 20°) ≈ 0.59 m/s²).
#[test]
fn wet_ramp_lets_the_crate_slide() {
    let tan_ramp = tan(RAMP_DEGREES.to_radians());
    let mut v = WalkView::new().unwrap();
    run(&mut v, seconds(1.0));
    assert!(v.ramp_friction() > tan_ramp);
    assert!(v.readouts()[14] < 1e-3, "dry crate should rest");

    v.set_ramp_wetness(1.0).unwrap();
    let mu = v.ramp_friction();
    assert!((mu - 0.6 * 0.248f64.sqrt()).abs() < 1e-9, "μ = {mu}");
    assert!(mu < tan_ramp);
    run(&mut v, seconds(1.0));
    assert!(v.readouts()[14] > 0.5, "speed {}", v.readouts()[14]);
}

/// Reset puts every prop back where it started, at rest, and dries the
/// ramp, so a demo link always starts from the same room.
#[test]
fn reset_puts_props_back_and_dries_the_ramp() {
    let mut v = WalkView::new().unwrap();
    let start: Vec<Vec3> = v.world.bodies.iter().map(|b| b.position).collect();
    v.set_ramp_wetness(1.0).unwrap();
    run(&mut v, seconds(2.0));
    v.reset_props().unwrap();
    assert_eq!(v.ramp_wetness, 0.0);
    for (b, s) in v.world.bodies.iter().zip(&start).skip(1) {
        assert_eq!(b.position, *s);
        assert_eq!(b.linear_velocity, Vec3::ZERO);
    }
}

/// The three prop exports work through a handle like the rest: push
/// reports whether anything was pushed (0 here, looking at the floor),
/// reset and wetness answer OK, wetness refuses NaN, and a freed handle is
/// refused.
#[test]
fn prop_exports_round_trip() {
    let h = walk_new();
    assert_eq!(walk_push(h), 0);
    assert_eq!(walk_set_ramp_wetness(h, 0.5), OK);
    assert_eq!(walk_set_ramp_wetness(h, f64::NAN), ERR_PARAM);
    assert_eq!(walk_reset_props(h), OK);
    assert_eq!(walk_free(h), OK);
    assert_eq!(walk_push(h), ERR_HANDLE);
    assert_eq!(walk_reset_props(h), ERR_HANDLE);
}

/// Procedural room furnishings emit skirting, rug, table, turned-leg chairs
/// and radiator with valid meshes and catalog materials, and `courtyard_preset`
/// keeps all walk-course keep-out bounds clear deterministically.
#[test]
fn walk_room_furnishings_use_procedural_props() {
    let preset = crate::props::courtyard_preset(301);
    let built_a = preset.build().expect("courtyard preset");
    let built_b = preset.build().expect("courtyard preset repeat");
    assert_eq!(built_a.mesh_hash() ^ built_b.mesh_hash(), 0);
    assert_eq!(built_a.intrusions(&preset.keep_out), 0);

    let items = crate::props::room_furnishings();
    assert!(items.len() >= 5);
    assert!(items.iter().all(|(_, mesh, _)| mesh.triangle_count() > 0));
}
