//! The continuous-collision acceptance table: keys dropped on paper, a
//! sheet pulled slowly and quickly from under a key, the speed a key
//! reaches after a metre, a coin settling without buzzing, and what a
//! room of 200 bodies pays. Each scene is the one the `drop_table`
//! example prints ([`crate::ccd_scenes`]), and each check is against the
//! textbook answer.

extern crate std;

use simbiguity_core::Rng;
use simbiguity_math::Vec3;

use crate::ccd_scenes::{
    coin_drift, drop_scene, expected_slip, impact_speed, pull_force, pulled_sheet, room_scene,
    settle_steps, speed_after, tunnelled, under_sheet, DT, EDGE_INSET, G, ITEMS, KEY_MASS, MU,
    SHEET_HALF, SHEET_MASS, SHEET_Y, SURFACES,
};

/// Newspaper: 0.4 mm.
const PAPER: f64 = 0.0004;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ---- acceptance table ---------------------------------------------------------

/// The headline: a thousand 45 g keys dropped 1 m onto a 0.4 mm sheet,
/// each with its own seeded tilt, spin and offset. Arriving at 4.4 m/s
/// a key covers 7.4 cm a step, 185 times the paper's thickness, yet with
/// continuous collision none of them ends up underneath.
#[test]
fn fast_key_never_passes_a_thin_sheet() {
    let through = tunnelled(&ITEMS[0], PAPER, 1.0, 1000, 7, true).unwrap();
    assert_eq!(through, 0);
}

/// The whole drop table, briefly: keys, coins and pins onto paper, felt
/// and oak from 1 m, ten seeded drops each, and none goes through. Keys
/// and coins spin as they bounce, and pins are thinner than the paper is
/// wide; each tests a different way through.
#[test]
fn nothing_passes_any_surface_in_the_drop_table() {
    for item in &ITEMS {
        for (name, thickness) in SURFACES {
            let through = tunnelled(item, thickness, 1.0, 10, 3, true).unwrap();
            assert_eq!(through, 0, "{} through {}", item.name, name);
        }
    }
}

/// The same drop with continuous collision switched off: some keys do
/// fall straight through the paper. This is the failure the feature
/// exists to prevent, and proves the drop test can see it.
#[test]
fn keys_pass_through_paper_without_continuous_collision() {
    let through = tunnelled(&ITEMS[0], PAPER, 1.0, 40, 7, false).unwrap();
    assert!(through > 0, "no key tunnelled without CCD");
}

/// A sheet pulled at 2 m/s² is below the 2.94 m/s² that friction
/// (μ = 0.3) can give the key, so the key rides along: after half a
/// second it has slipped at most 2 mm on the paper.
#[test]
fn key_rides_a_slowly_pulled_sheet() {
    let slip_mm = pulled_sheet(2.0, 0.5).unwrap() * 1000.0;
    assert!(slip_mm.abs() <= 2.0, "slipped {slip_mm} mm");
}

/// Pulled at 4 m/s², faster than friction can follow, the key falls
/// behind by ½(a − μg)t² = ½ × 1.057 × 0.2² ≈ 21 mm in 0.2 s: at least
/// 20 mm.
#[test]
fn key_slips_on_a_quickly_pulled_sheet() {
    let slip_mm = pulled_sheet(4.0, 0.2).unwrap() * 1000.0;
    assert!(slip_mm >= 20.0, "slipped {slip_mm} mm");
}

/// A key that falls 1 m hits at √(2gh) = √(2 × 9.81 × 1) ≈ 4.43 m/s,
/// to within half a percent: continuous collision must not slow a free
/// fall.
#[test]
fn key_impact_speed_after_one_metre() {
    let v = impact_speed(1.0).unwrap();
    assert!(close(v, 4.43, 4.43 * 0.005), "{v} m/s");
}

/// A coin spun on an oak table and left to settle stays put: its centre
/// wanders no more than a hundredth of a millimetre over 10 s. A coin
/// that buzzes on its contacts would creep.
#[test]
fn resting_coin_has_no_jitter() {
    let drift_mm = coin_drift(10.0).unwrap() * 1000.0;
    assert!(drift_mm <= 0.01, "drifted {drift_mm} mm");
}

fn assert_room_invariants(w: &crate::world::World, most_swept: usize) {
    assert_eq!(w.bodies.len(), 200, "room must have 200 bodies");
    assert!(most_swept > 0 && most_swept <= 20, "swept {most_swept}");
    assert!(
        w.bodies.iter().all(|b| b.position.is_finite()),
        "all 200 bodies must remain finite",
    );
}

/// The cost of continuous collision in a room of 200 bodies is paid only
/// by the bodies that need it: in a second of 20 keys falling among 180
/// resting boxes, never more than the 20 flagged keys are swept in any
/// step and all 200 bodies stay finite.
#[test]
fn ccd_room_sweeps_only_flagged_keys() {
    let mut w = room_scene(true).unwrap();
    let mut most = 0;
    for _ in 0..60 {
        w.step(DT).unwrap();
        most = most.max(w.contacts.stats.swept);
    }
    assert_room_invariants(&w, most);
}

/// Advisory real-time budget: stepping a room of 200 bodies (180 resting boxes
/// and 20 small-and-fast keys flagged for continuous collision) stays within
/// `<= 1.0 ms` per step on native (raw per-step p99 measured via
/// `FramePacingStats::record`, isolated under `#[ignore = "realtime_budget"]`
/// for serial execution), and never sweeps more than the 20 flagged keys in any
/// step.
#[test]
#[ignore = "realtime_budget"]
fn ccd_room_step_cost() {
    const BUDGET_MS: f64 = 1.0;
    const STEPS: usize = 120;

    let mut w = room_scene(true).unwrap();
    let mut most = 0;

    // Warm up caches on the first step before sampling individual steps.
    w.step(DT).unwrap();
    most = most.max(w.contacts.stats.swept);

    let stats = simbiguity_core::timing::FramePacingStats::record(STEPS, |_| {
        w.step(DT).unwrap();
        most = most.max(w.contacts.stats.swept);
    });
    std::eprintln!("{}", stats.summary("ccd_room_step_cost"));

    assert_room_invariants(&w, most);

    stats
        .check_budget(BUDGET_MS, false, "ccd_room_step_cost")
        .unwrap_or_else(|e| panic!("{e}"));
    if cfg!(not(coverage)) {
        assert!(
            stats.p99_ms <= 1.0,
            "{} exceeded {BUDGET_MS:.3} ms p99 budget",
            stats.summary("ccd_room_step_cost"),
        );
    }
}

// ---- scene helpers ----------------------------------------------------------------

/// Below μg = 2.94 m/s² sheet and key move as one: (0.2 + 0.045) kg ×
/// 2 m/s² = 0.49 N. Above it the key slides and drags back with μmg:
/// 0.2 × 4 + 0.3 × 0.045 × 9.81 = 0.932 N.
#[test]
fn pull_force_follows_newtons_second_law() {
    assert!(close(pull_force(2.0), (SHEET_MASS + KEY_MASS) * 2.0, 1e-12));
    assert!(close(pull_force(2.0), 0.49, 1e-12));
    assert!(close(pull_force(4.0), 0.932435, 1e-9));
}

/// No slip while friction keeps up; ½(a − μg)t² once it cannot:
/// ½ × (4 − 2.943) × 0.04 = 21.14 mm.
#[test]
fn expected_slip_is_half_the_lag_times_t_squared() {
    assert_eq!(expected_slip(2.0, 0.5), 0.0);
    assert_eq!(expected_slip(MU * G, 1.0), 0.0);
    assert!(close(
        expected_slip(4.0, 0.2),
        0.5 * (4.0 - MU * G) * 0.04,
        1e-15
    ));
    assert!(close(expected_slip(4.0, 0.2), 0.02114, 1e-5));
}

/// From rest, a 1 m fall gives √(2 × 9.81) ≈ 4.429 m/s; at 3 m/s with
/// no fall left, still 3 m/s.
#[test]
fn speed_after_is_energy_conservation() {
    assert!(close(speed_after(0.0, 1.0), 4.4294469, 1e-6));
    assert!(close(speed_after(-3.0, 0.0), 3.0, 1e-12));
}

/// Under the middle of the sheet and below it counts as tunnelled; on
/// top of it does not; nor does one below it but off its edge, or just
/// inside the edge, where an item that bounced off can slide under along
/// the floor.
#[test]
fn under_sheet_needs_footprint_and_depth() {
    assert!(under_sheet(Vec3::new(0.0, 0.0015, 0.0), PAPER));
    assert!(!under_sheet(Vec3::new(0.0, SHEET_Y + 0.0015, 0.0), PAPER));
    assert!(!under_sheet(
        Vec3::new(SHEET_HALF + 0.1, 0.0015, 0.0),
        PAPER
    ));
    let in_edge = SHEET_HALF - 0.5 * EDGE_INSET;
    assert!(!under_sheet(Vec3::new(in_edge, 0.0015, 0.0), PAPER));
}

/// A body that blew up to NaN is lost, and counts as tunnelled: every
/// comparison with NaN is false, so without this check a blown-up key
/// would pass the drop test.
#[test]
fn under_sheet_counts_a_blown_up_body() {
    assert!(under_sheet(Vec3::new(f64::NAN, f64::NAN, f64::NAN), PAPER));
}

/// A 1 m drop (plus the 10 cm release allowance) falls for
/// √(2 × 1.1 / 9.81) = 0.474 s = 28 steps, then gets a second (60 steps)
/// to settle: 88 steps.
#[test]
fn settle_steps_cover_the_fall_and_a_second() {
    assert_eq!(settle_steps(1.0), 88);
}

/// Every seeded drop is reproducible: the same seed gives a
/// bit-identical key after the same steps, so a failing drop can be
/// replayed exactly.
#[test]
fn seeded_drops_are_bit_identical() {
    let run = || {
        let mut rng = Rng::new(42);
        let (mut w, k) = drop_scene(&ITEMS[0], PAPER, 1.0, &mut rng, true).unwrap();
        for _ in 0..60 {
            w.step(DT).unwrap();
        }
        (
            w.bodies[k.index()].position,
            w.bodies[k.index()].orientation,
        )
    };
    let (pos_a, ori_a) = run();
    let (pos_b, ori_b) = run();
    assert!(!under_sheet(pos_a, PAPER), "key tunnelled: {pos_a:?}");
    assert_eq!(pos_a, pos_b);
    assert_eq!(ori_a, ori_b);
}

/// Dropping a spinning 45 g key (flagged via `RigidBody::with_ccd(true)`)
/// 1 m onto 0.4 mm paper never tunnels underneath for any declared fixed
/// substep choice (`1`, `2`, `4`, or `8`), and repeated runs for each choice
/// are bit-identical.
#[test]
fn fast_key_with_ccd_builder_never_passes_paper_across_declared_substeps() {
    use crate::world::Substeps;

    let steps = settle_steps(1.0);
    for substeps in [
        Substeps::One,
        Substeps::Two,
        Substeps::Four,
        Substeps::Eight,
    ] {
        let run = || {
            let mut rng = Rng::new(19);
            let (mut w, k) = drop_scene(&ITEMS[0], PAPER, 1.0, &mut rng, false).unwrap();
            let key = w.bodies[k.index()].clone().with_ccd(true);
            w.bodies[k.index()] = key;
            w.set_substeps(substeps);
            for _ in 0..steps {
                w.step(DT).unwrap();
            }
            (
                w.bodies[k.index()].position,
                w.bodies[k.index()].orientation,
            )
        };
        let (pos1, ori1) = run();
        let (pos2, ori2) = run();
        assert!(
            !under_sheet(pos1, PAPER),
            "key tunnelled through 0.4 mm paper at substeps={substeps:?}: pos={pos1:?}"
        );
        assert_eq!(pos1.x.to_bits(), pos2.x.to_bits());
        assert_eq!(pos1.y.to_bits(), pos2.y.to_bits());
        assert_eq!(pos1.z.to_bits(), pos2.z.to_bits());
        assert_eq!(ori1.w.to_bits(), ori2.w.to_bits());
        assert_eq!(ori1.x.to_bits(), ori2.x.to_bits());
        assert_eq!(ori1.y.to_bits(), ori2.y.to_bits());
        assert_eq!(ori1.z.to_bits(), ori2.z.to_bits());
    }
}

/// `ccd_scenes::drop_scene` returns a typed `BodyId` pointing at the dropped
/// item inside `World`, distinct from the kinematic sheet at `BodyId(0)`.
#[test]
fn drop_scene_returns_typed_body_id_matching_world_body() {
    use crate::id::BodyId;

    let mut rng = Rng::new(7);
    let (w, item_id) = drop_scene(&ITEMS[0], PAPER, 1.0, &mut rng, true).unwrap();
    assert_eq!(item_id, BodyId(1));
    let item_body = w
        .body(item_id)
        .expect("returned BodyId must exist in world");
    assert!((item_body.mass - ITEMS[0].mass).abs() < 1e-12);
    assert!(item_body.ccd);
    assert!(w.body(BodyId(0)).expect("sheet body").kinematic);
    assert!(w.body(BodyId(99)).is_none());
}
