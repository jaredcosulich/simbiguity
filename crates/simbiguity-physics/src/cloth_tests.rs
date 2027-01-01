//! Tests for cloth and rope ([`crate::cloth`]): the acceptance values from
//! the textbook (catenary, terminal velocity), the guarantees XPBD makes
//! (stiffness independent of substeps, no energy from nowhere), and the
//! builders' error paths.

use crate::cloth::{Cloth, ClothMaterial, Collider};
use crate::cloth_scenes::ClothScene;
use crate::error::PhysicsError;
use crate::world::{PhysicsInput, World};
use simbiguity_math::vec::Vec3;

const G: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const DT: f64 = 1.0 / 60.0;

/// The demo's rope: 2.5 m long, 64 links, hung between hooks 2 m apart at
/// a height of 2 m, settled for 20 s with `substeps` substeps per step.
/// Returns how far the lowest point sags below the hooks, and the rope's
/// length.
fn settled_rope(substeps: u32) -> (f64, f64) {
    let mut c = Cloth::rope(
        Vec3::new(-1.0, 2.0, 0.0),
        Vec3::new(1.0, 2.0, 0.0),
        2.5,
        64,
        1.0,
    )
    .unwrap();
    c.substeps = substeps;
    // Strong damping only makes it settle sooner; the resting shape is set
    // by gravity and the links alone.
    c.damping = 2.0;
    for _ in 0..60 * 20 {
        c.step(DT, G).unwrap();
    }
    let lowest = c.positions.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    (2.0 - lowest, c.polyline_length())
}

/// A rope hanging under its own weight takes the shape of a catenary,
/// y = c·cosh(x/c). For ends 2 m apart and a 2.5 m rope, the length
/// condition 2c·sinh(1/c) = 2.5 gives c = 0.8455, so the middle sags
/// c·(cosh(1/c) − 1) = 0.664 m. The simulated rope must match that to 2%.
#[test]
fn hanging_rope_sags_like_a_catenary() {
    let (sag, _) = settled_rope(16);
    assert!((sag - 0.664).abs() <= 0.664 * 0.02, "sag {sag}");
}

/// The rope's links are rigid (zero compliance), so after hanging and
/// settling under its own weight the rope must still be 2.5 m long, within
/// 0.5%. A spring rope would stretch under the load; an XPBD rope does not.
#[test]
fn rope_length_is_preserved_under_load() {
    let (_, length) = settled_rope(16);
    assert!((length - 2.5).abs() <= 2.5 * 0.005, "length {length}");
}

/// The whole point of XPBD: how stiff the rope is belongs to the material,
/// not to how finely we slice time. Hanging the same rope with 4 substeps
/// and with 16 must give the same sag, to within 1%.
#[test]
fn stiffness_does_not_change_with_substeps() {
    let (coarse, _) = settled_rope(4);
    let (fine, _) = settled_rope(16);
    let ratio = coarse / fine;
    assert!((ratio - 1.0).abs() <= 0.01, "ratio {ratio}");
}

/// A 1 m² sheet of 0.2 kg falling flat speeds up until air drag balances
/// its weight: m·g = ½·ρ·C_d·A·v², so v = √(2mg / (ρ·C_d·A))
/// = √(2·0.2·9.81 / (1.2·1.28·1)) = 1.60 m/s. After 5 s of falling, the
/// sheet's average downward speed must be within 5% of that.
#[test]
fn falling_sheet_reaches_terminal_velocity() {
    let mut c = Cloth::grid(
        Vec3::new(0.0, 10.0, 0.0),
        Vec3::X,
        Vec3::Z,
        20,
        20,
        0.2,
        ClothMaterial::default(),
    )
    .unwrap();
    c.drag_coefficient = 1.28;
    for _ in 0..300 {
        c.step(DT, G).unwrap();
    }
    let vy = c.velocities.iter().map(|v| v.y).sum::<f64>() / c.velocities.len() as f64;
    let expected = (2.0 * 0.2 * 9.81 / (1.2 * 1.28 * 1.0_f64)).sqrt();
    assert!((-vy - expected).abs() <= expected * 0.05, "v {vy}");
}

/// The demo tablecloth is dropped onto a table and drapes over its edges.
/// At no step of 10 s may any particle be inside the table top: collision
/// pushes every particle out before velocities are read off the motion.
#[test]
fn tablecloth_rests_on_a_box_without_passing_through() {
    let mut world = ClothScene::Tablecloth.build().unwrap();
    let table = world.cloths[0].colliders[0];
    assert!(matches!(table, Collider::Box { .. }));
    let mut penetrations = 0;
    for _ in 0..600 {
        world.step(DT).unwrap();
        penetrations += world.cloths[0]
            .positions
            .iter()
            .filter(|p| table.distance(**p).0 < 0.0)
            .count();
    }
    assert_eq!(penetrations, 0);
    // And it really did drape: some of it hangs below the table top.
    let lowest = world.cloths[0]
        .positions
        .iter()
        .map(|p| p.y)
        .fold(f64::MAX, f64::min);
    assert!(lowest < 0.6, "lowest {lowest}");
}

/// Replays must be exact. Take a snapshot of a curtain world mid-breeze,
/// run it on, then restore the snapshot and run the same steps again with
/// the same inputs: every coordinate of every particle must have the same
/// bits both times.
#[test]
fn cloth_snapshot_restore_replay_is_bit_identical() {
    let mut world = ClothScene::Curtain.build().unwrap();
    crate::cloth_scenes::set_breeze(&mut world, 1.5);
    for _ in 0..30 {
        world.step(DT).unwrap();
    }
    let snap = world.snapshot();
    let run = |w: &mut World| {
        for k in 0..30 {
            if k == 10 {
                crate::cloth_scenes::set_breeze(w, 4.0);
            }
            w.step(DT).unwrap();
        }
        w.cloths[0]
            .positions
            .iter()
            .flat_map(|p| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()])
            .collect::<alloc::vec::Vec<u64>>()
    };
    let first = run(&mut world);
    world.restore(&snap);
    let second = run(&mut world);
    assert_eq!(first, second);
}

/// With gravity and drag off nothing does work on the cloth, so its total
/// energy (motion plus the bend links' stored energy) may stay the same or
/// fall as the rigid links soak up motion, but never rise. A sheet is given
/// random velocities from a fixed seed and checked for 10 s. This is what
/// ruled out pushing stretch links and alternating sweep directions, both
/// of which made the cloth gain energy.
#[test]
fn cloth_does_not_gain_energy_without_forces() {
    let mut c = Cloth::grid(
        Vec3::ZERO,
        Vec3::X,
        Vec3::Z,
        12,
        12,
        0.2,
        ClothMaterial::default(),
    )
    .unwrap();
    let mut seed: u64 = 12345;
    let mut r = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 11) as f64 / (1u64 << 53) as f64) - 0.5
    };
    for v in c.velocities.iter_mut() {
        *v = Vec3::new(r(), r(), r());
    }
    let mut last = c.energy(Vec3::ZERO).total();
    for step in 0..600 {
        c.step(DT, Vec3::ZERO).unwrap();
        let e = c.energy(Vec3::ZERO).total();
        assert!(e <= last, "energy rose at step {step}: {last} -> {e}");
        last = e;
    }
}

/// A rope needs at least one link, a positive length and mass, and must be
/// at least as long as the gap between its hooks — a rope too short to
/// reach cannot be hung, so the builder refuses rather than stretching it.
#[test]
fn rope_refuses_impossible_shapes() {
    let (a, b) = (Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0));
    let bad = PhysicsError::InvalidParameter;
    assert_eq!(Cloth::rope(a, b, 2.5, 0, 1.0).unwrap_err(), bad);
    assert_eq!(Cloth::rope(a, b, 1.5, 10, 1.0).unwrap_err(), bad);
    assert_eq!(Cloth::rope(a, b, 2.5, 10, 0.0).unwrap_err(), bad);
    assert_eq!(Cloth::rope(a, b, f64::NAN, 10, 1.0).unwrap_err(), bad);
}

/// A rope exactly as long as the gap hangs dead straight: the "V" it
/// starts in has zero depth, every link is its rest length, and the two
/// ends are pinned to the hooks.
#[test]
fn taut_rope_starts_straight_and_pinned() {
    let c = Cloth::rope(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), 2.0, 4, 1.0).unwrap();
    assert_eq!(c.positions.len(), 5);
    assert!(c.positions.iter().all(|p| p.y.abs() < 1e-12));
    assert!((c.polyline_length() - 2.0).abs() < 1e-12);
    assert_eq!(c.inv_mass[0], 0.0);
    assert_eq!(c.inv_mass[4], 0.0);
    // End particles carry half a link's mass, so the total is the rope's.
    assert!((c.mass() - 1.0).abs() < 1e-12);
}

/// A grid of 2 × 1 cells has 3 × 2 particles. Mass follows area: the two
/// middle particles touch three triangles each and the corners fewer, but
/// the masses still add up to the sheet's. The links are 7 stretch (along
/// the threads), 4 shear (two diagonals per cell) and 2 bend (one across
/// the middle particle of each three-particle row) — 13 in all.
#[test]
fn grid_spreads_mass_by_area_and_links_every_neighbour() {
    let c = Cloth::grid(
        Vec3::ZERO,
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        2,
        1,
        0.6,
        ClothMaterial::default(),
    )
    .unwrap();
    assert_eq!(c.positions.len(), 6);
    assert_eq!(c.triangles.len(), 4);
    assert!((c.mass() - 0.6).abs() < 1e-12);
    assert!(c.masses[1] > c.masses[0]);
    use crate::xpbd::ConstraintKind::*;
    let count = |k| c.constraints.iter().filter(|x| x.kind == k).count();
    assert_eq!((count(Stretch), count(Shear), count(Bend)), (7, 4, 2));
    assert_eq!(c.index(2, 1), 5);
}

/// A sheet needs cells, mass and an area: two parallel edges span nothing.
#[test]
fn grid_refuses_empty_or_flat_sheets() {
    let m = ClothMaterial::default();
    let bad = PhysicsError::InvalidParameter;
    assert_eq!(
        Cloth::grid(Vec3::ZERO, Vec3::X, Vec3::Z, 0, 3, 1.0, m).unwrap_err(),
        bad
    );
    assert_eq!(
        Cloth::grid(Vec3::ZERO, Vec3::X, Vec3::X, 3, 3, 1.0, m).unwrap_err(),
        bad
    );
    assert_eq!(
        Cloth::grid(Vec3::ZERO, Vec3::X, Vec3::Z, 3, 3, -1.0, m).unwrap_err(),
        bad
    );
}

/// Pinning makes a particle immovable (inverse mass 0); pinning it again
/// somewhere else moves the same pin instead of adding a second; unpinning
/// gives it back its mass. Asking for a particle that does not exist is an
/// error, not a panic.
#[test]
fn pins_hold_move_and_release() {
    let mut c = Cloth::rope(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 1.0, 2, 1.0).unwrap();
    c.pin_to(1, Vec3::new(0.5, 1.0, 0.0)).unwrap();
    c.pin_to(1, Vec3::new(0.5, 2.0, 0.0)).unwrap();
    assert_eq!(c.pins.len(), 3);
    assert_eq!(c.inv_mass[1], 0.0);
    c.step(DT, G).unwrap();
    assert_eq!(c.positions[0], Vec3::ZERO);
    c.unpin(1).unwrap();
    assert_eq!(c.pins.len(), 2);
    assert!((c.inv_mass[1] - 2.0).abs() < 1e-12);
    assert_eq!(c.pin(9), Err(PhysicsError::IndexOutOfBounds));
    assert_eq!(c.pin_to(9, Vec3::ZERO), Err(PhysicsError::IndexOutOfBounds));
    assert_eq!(c.unpin(9), Err(PhysicsError::IndexOutOfBounds));
}

/// A time step must be a positive, finite number of seconds.
#[test]
fn step_refuses_a_bad_time_step() {
    let mut c = Cloth::rope(Vec3::ZERO, Vec3::X, 1.0, 2, 1.0).unwrap();
    assert_eq!(c.step(0.0, G), Err(PhysicsError::InvalidTimeStep));
    assert_eq!(c.step(f64::NAN, G), Err(PhysicsError::InvalidTimeStep));
}

/// The render mesh gets six floats per particle: position then normal.
/// A flat sheet in the x–z plane, wound the way the grid builds it, has
/// every normal pointing straight along −y or +y, and unit length.
#[test]
fn write_vertices_interleaves_positions_and_unit_normals() {
    let c = Cloth::grid(
        Vec3::ZERO,
        Vec3::X,
        Vec3::Z,
        2,
        2,
        0.1,
        ClothMaterial::default(),
    )
    .unwrap();
    let mut out = alloc::vec::Vec::new();
    c.write_vertices(&mut out);
    assert_eq!(out.len(), 9 * 6);
    // Particle 4 is the centre, (0.5, 0, 0.5).
    assert_eq!(&out[24..27], &[0.5, 0.0, 0.5]);
    for v in out.chunks(6) {
        assert!((v[4].abs() - 1.0).abs() < 1e-6, "normal {:?}", &v[3..6]);
    }
}

/// Wind is an input: queuing `SetWind` on a world changes that cloth's
/// wind at the next step, and the cloth's energy is counted in the world's
/// total so the energy chart includes it.
#[test]
fn world_applies_wind_and_counts_cloth_energy() {
    let mut w = World::new();
    let c = Cloth::rope(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 1.2, 8, 1.0).unwrap();
    let i = w.add_cloth(c);
    assert_eq!(i, crate::id::ClothId(0));
    w.apply(PhysicsInput::SetWind {
        cloth: i,
        velocity: Vec3::new(0.0, 0.0, 3.0),
    });
    // An input for a cloth that does not exist is ignored.
    w.apply(PhysicsInput::SetWind {
        cloth: crate::id::ClothId(7),
        velocity: Vec3::X,
    });
    w.step(DT).unwrap();
    assert_eq!(w.cloths[0].wind, Vec3::new(0.0, 0.0, 3.0));
    let e = w.compute_energy();
    let ce = w.cloths[0].energy(w.gravity.acceleration);
    assert!(ce.kinetic > 0.0);
    assert!((e.kinetic - ce.kinetic).abs() < 1e-12);
    assert!((e.potential_gravity - ce.potential_gravity).abs() < 1e-12);
}

/// Vectorised SoA `Cloth::step` must match `Cloth::step_scalar` bit for bit
/// across odd and even grid particle counts, with drag, wind, pins and solid
/// colliders enabled.
#[test]
fn cloth_simd_step_is_bit_identical_to_scalar() {
    for &(cols, rows, drag, with_collider) in &[
        (4usize, 4usize, 0.0, false),
        (5, 4, 1.2, true),
        (3, 5, 0.8, true),
    ] {
        let mut base = Cloth::grid(
            Vec3::new(0.0, 1.5, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            cols,
            rows,
            0.6,
            ClothMaterial::default(),
        )
        .unwrap();
        base.pin(0).unwrap();
        base.pin(cols).unwrap();
        base.drag_coefficient = drag;
        base.wind = Vec3::new(0.7, 0.1, -0.4);
        base.damping = 0.05;
        if with_collider {
            base.colliders.push(Collider::Sphere {
                center: Vec3::new(0.5, 1.0, 0.5),
                radius: 0.35,
            });
        }
        let mut simd = base.clone();
        let mut scal = base;
        for _ in 0..10 {
            simd.step(DT, G).unwrap();
            scal.step_scalar(DT, G).unwrap();
        }
        for (a, b) in simd.positions.iter().zip(&scal.positions) {
            assert_eq!(a.x.to_bits(), b.x.to_bits());
            assert_eq!(a.y.to_bits(), b.y.to_bits());
            assert_eq!(a.z.to_bits(), b.z.to_bits());
        }
        for (a, b) in simd.velocities.iter().zip(&scal.velocities) {
            assert_eq!(a.x.to_bits(), b.x.to_bits());
            assert_eq!(a.y.to_bits(), b.y.to_bits());
            assert_eq!(a.z.to_bits(), b.z.to_bits());
        }
    }
}

/// Builds a cloth matching the weather demo's linen curtain (`16 × 24` cells,
/// pinned top row, wall and floor plane colliders, `C_d = 1.28`, damping `0.3`).
fn weather_curtain() -> Cloth {
    let (cols, rows) = (16, 24);
    let mut c = Cloth::grid(
        Vec3::new(1.84, 2.2, -1.0),
        Vec3::new(0.0, 0.0, 0.8),
        Vec3::new(0.0, -1.5, 0.0),
        cols,
        rows,
        0.9,
        ClothMaterial::default(),
    )
    .unwrap();
    for i in 0..=cols {
        let p = c.index(i, 0);
        c.pin(p).unwrap();
    }
    c.drag_coefficient = 1.28;
    c.damping = 0.3;
    c.colliders.push(Collider::Plane {
        normal: Vec3::new(-1.0, 0.0, 0.0),
        offset: -1.93,
    });
    c.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    });
    c
}

/// Required acceptance test (`soa_cloth_matches_scalar_cloth_bit_for_bit_on_the_weather_curtain`):
/// stepping the weather demo's 16 × 24 curtain for 600 steps (10 s) under wind
/// produces 0 differing position bits between `Cloth::step` (SoA path) and
/// `Cloth::step_scalar`.
#[test]
fn soa_cloth_matches_scalar_cloth_bit_for_bit_on_the_weather_curtain() {
    let mut soa = weather_curtain();
    soa.wind = Vec3::new(-3.2, 0.0, 0.6);
    let mut scalar = soa.clone();
    for step in 0..600 {
        if step == 300 {
            let gust = Vec3::new(-5.5, 0.0, -0.4);
            soa.wind = gust;
            scalar.wind = gust;
        }
        soa.step(DT, G).unwrap();
        scalar.step_scalar(DT, G).unwrap();
    }
    let mut differing_bits = 0usize;
    for (a, b) in soa.positions.iter().zip(&scalar.positions) {
        differing_bits += usize::from(a.x.to_bits() != b.x.to_bits());
        differing_bits += usize::from(a.y.to_bits() != b.y.to_bits());
        differing_bits += usize::from(a.z.to_bits() != b.z.to_bits());
    }
    assert_eq!(
        differing_bits, 0,
        "SoA and scalar weather curtain differed on {differing_bits} position coordinates after 600 steps"
    );
}

/// Advisory speed guard (`soa_cloth_tick_cost_ratio`): compares `Cloth::step`
/// (SoA path) against `Cloth::step_scalar` on the weather demo's 16 × 24
/// curtain in a same-run interleaved measurement (`<= 0.6x` target on native
/// SIMD targets).
#[test]
#[ignore = "same_run_ratio"]
fn soa_cloth_tick_cost_ratio() {
    const MAX_RATIO: f64 = 0.6;
    let mut soa = weather_curtain();
    soa.wind = Vec3::new(-3.2, 0.0, 0.6);
    let mut scalar = soa.clone();
    for _ in 0..10 {
        soa.step(DT, G).unwrap();
        scalar.step_scalar(DT, G).unwrap();
    }
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        7,
        || {
            for _ in 0..15 {
                soa.step(DT, G).unwrap();
            }
            let _ = core::hint::black_box(soa.positions[0].x);
        },
        || {
            for _ in 0..15 {
                scalar.step_scalar(DT, G).unwrap();
            }
            let _ = core::hint::black_box(scalar.positions[0].x);
        },
    );
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "soa_cloth_tick_cost_ratio",
    ) {
        panic!("{msg}");
    }
}
