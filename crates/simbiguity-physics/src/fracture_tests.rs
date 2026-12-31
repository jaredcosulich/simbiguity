use alloc::vec;

use simbiguity_math::{Quat, Vec3};

use crate::constraints::Ground;
use crate::fracture::{
    default_contact_radius, fracture_body, fracture_check, sample_voronoi_seeds,
    sample_weibull_strength, total_momentum, voronoi_cells, voronoi_fragments, Breakable,
    ConvexPolyhedron, FractureAssessment,
};
use crate::id::BodyId;
use crate::rigid::{RigidBody, Shape};
use crate::solver::ImpactContact;
use crate::world::World;

/// Acceptance test: splitting a box into 12 Voronoi cells conserves total
/// enclosed volume to relative error `<= 1e-9`.
#[test]
fn fragments_conserve_volume() {
    let half = Vec3::new(0.08, 0.12, 0.06);
    let poly = ConvexPolyhedron::from_box(half);
    let (v0, c0) = poly.volume_and_centroid();
    assert!((v0 - 8.0 * half.x * half.y * half.z).abs() < 1e-15);
    assert!(c0.length() < 1e-15);

    let seeds = sample_voronoi_seeds(&poly, Vec3::new(0.0, -0.10, 0.0), 12, 12345);
    assert_eq!(seeds.len(), 12);
    let cells = voronoi_cells(&poly, &seeds, 0.0);
    assert_eq!(cells.len(), 12);

    let sum_v: f64 = cells.iter().map(|c| c.volume_and_centroid().0).sum();
    let rel_err = (sum_v - v0).abs() / v0;
    assert!(
        rel_err <= 1e-9,
        "volume conservation error {rel_err:.3e} exceeded 1e-9 (v0={v0}, sum={sum_v})"
    );

    // Every cell has positive volume and converts to a valid Shape::Hull.
    let shapes = voronoi_fragments(&Shape::Box { half_extents: half }, &seeds);
    assert_eq!(shapes.len(), 12);
    for shape in &shapes {
        assert!(matches!(shape, Shape::Hull { points } if points.len() >= 4));
    }
}

/// Acceptance test: fracturing a moving, spinning body into Voronoi fragments
/// conserves both linear momentum and angular momentum to relative error `<= 1e-9`.
#[test]
fn fragments_conserve_momentum() {
    let mut body = RigidBody::new_box(
        0.32,
        Vec3::new(0.06, 0.09, 0.05),
        Vec3::new(0.4, 0.85, -0.2),
    )
    .unwrap()
    .breakable(Breakable::new(77).with_max_fragments(12));
    body.material = Some("glass");
    body.orientation = Quat::from_axis_angle(Vec3::new(0.3, 0.8, -0.5).normalize().unwrap(), 0.7);
    body.linear_velocity = Vec3::new(1.4, -4.2, 0.65);
    body.angular_velocity = Vec3::new(2.1, -3.5, 4.8);

    let origin = body.position;
    let (p_before, l_before) = total_momentum(core::slice::from_ref(&body), origin);

    let assessment = FractureAssessment {
        body: BodyId(0),
        point: body.position + Vec3::new(0.01, -0.07, 0.02),
        normal: Vec3::Y,
        peak_stress: 180.0e6,
        strength: 50.0e6,
        impact_energy: 2.8,
        energy_ratio: 6.5,
        fragment_count: 12,
    };

    let (frags, polys) = fracture_body(&body, &assessment);
    assert!(frags.len() >= 6);
    assert_eq!(frags.len(), polys.len());

    let mass_sum: f64 = frags.iter().map(|f| f.mass).sum();
    assert!((mass_sum - body.mass).abs() / body.mass <= 1e-9);

    let (p_after, l_after) = total_momentum(&frags, origin);
    let p_rel = (p_after - p_before).length() / p_before.length();
    let l_rel = (l_after - l_before).length() / l_before.length();
    assert!(
        p_rel <= 1e-9,
        "linear momentum error {p_rel:.3e} exceeded 1e-9"
    );
    assert!(
        l_rel <= 1e-9,
        "angular momentum error {l_rel:.3e} exceeded 1e-9"
    );
}

/// Acceptance test: identical seeds produce bit-identical fragments and
/// trajectories across independent runs (`0` diff).
#[test]
fn fracture_deterministic_for_seed() {
    fn run_once(seed: u64) -> World {
        let mut world = World::new();
        world.ground = Some(Ground {
            y: 0.0,
            restitution: 0.22,
            friction: 0.65,
        });
        world.ground_material = Some("granite");
        let mut glass = RigidBody::new_box(
            0.16,
            Vec3::new(0.045, 0.075, 0.045),
            Vec3::new(0.0, 0.85, 0.0),
        )
        .unwrap()
        .breakable(Breakable::new(seed).with_contact_radius(0.032));
        glass.material = Some("glass");
        glass.angular_velocity = Vec3::new(0.5, 0.0, -2.0);
        world.bodies.push(glass);
        for _ in 0..60 {
            world.step(1.0 / 60.0).unwrap();
        }
        world
    }

    let a = run_once(42);
    let b = run_once(42);
    assert!(a.bodies.len() >= 4, "expected glass to shatter on granite");
    assert_eq!(a.bodies.len(), b.bodies.len());
    for (ba, bb) in a.bodies.iter().zip(&b.bodies) {
        assert_eq!(ba.mass.to_bits(), bb.mass.to_bits());
        assert_eq!(ba.position.x.to_bits(), bb.position.x.to_bits());
        assert_eq!(ba.position.y.to_bits(), bb.position.y.to_bits());
        assert_eq!(ba.position.z.to_bits(), bb.position.z.to_bits());
        assert_eq!(
            ba.linear_velocity.x.to_bits(),
            bb.linear_velocity.x.to_bits()
        );
        assert_eq!(
            ba.linear_velocity.y.to_bits(),
            bb.linear_velocity.y.to_bits()
        );
        assert_eq!(
            ba.linear_velocity.z.to_bits(),
            bb.linear_velocity.z.to_bits()
        );
        assert_eq!(ba.shape, bb.shape);
    }
}

/// Acceptance test: a ductile brass cup dropped from 10 m onto granite stone
/// bounces and produces 0 fracture events / 0 shards.
#[test]
fn brass_never_shatters() {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.35,
        friction: 0.5,
    });
    world.ground_material = Some("granite");

    let mut brass = RigidBody::new_box(
        0.45,
        Vec3::new(0.046, 0.055, 0.046),
        Vec3::new(0.0, 10.055, 0.0),
    )
    .unwrap()
    .breakable(Breakable::new(7).with_contact_radius(0.03));
    brass.material = Some("brass");
    brass.ccd = true;
    world.bodies.push(brass);

    let mut total_events = 0usize;
    for _ in 0..140 {
        world.step(1.0 / 60.0).unwrap();
        total_events += world.fracture_events.len();
    }
    assert_eq!(total_events, 0);
    assert_eq!(world.bodies.len(), 1);
}

/// Acceptance test (target): at least 90% of 100 seeded wine glasses dropped
/// from table height (0.75 m) onto granite stone shatter, while the same glass
/// dropped onto wool carpet survives intact.
#[test]
fn wine_glass_breaks_from_table_height_on_stone() {
    let mut broken = 0usize;
    for seed in 1..=100u64 {
        let mut world = World::new();
        world.ground = Some(Ground {
            y: 0.0,
            restitution: 0.22,
            friction: 0.65,
        });
        world.ground_material = Some("granite");
        let half = Vec3::new(0.045, 0.075, 0.045);
        let mut glass = RigidBody::new_box(0.16, half, Vec3::new(0.0, 0.75 + half.y, 0.0))
            .unwrap()
            .breakable(Breakable::new(seed).with_contact_radius(0.032));
        glass.material = Some("glass");
        world.bodies.push(glass);

        let mut broke = false;
        for _ in 0..40 {
            world.step(1.0 / 60.0).unwrap();
            if !world.fracture_events.is_empty() {
                broke = true;
                break;
            }
        }
        if broke {
            broken += 1;
        }
    }
    let fraction = broken as f64 / 100.0;
    assert!(
        fraction >= 0.9,
        "expected >= 0.9 of 100 seeds breaking at 0.75 m on stone, got {fraction:.2} ({broken}/100)"
    );

    // Same wine glass on wool carpet must survive.
    let mut carpet_world = World::new();
    carpet_world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.12,
        friction: 0.65,
    });
    carpet_world.ground_material = Some("wool-carpet");
    let half = Vec3::new(0.045, 0.075, 0.045);
    let mut glass = RigidBody::new_box(0.16, half, Vec3::new(0.0, 0.75 + half.y, 0.0))
        .unwrap()
        .breakable(Breakable::new(42).with_contact_radius(0.032));
    glass.material = Some("glass");
    carpet_world.bodies.push(glass);
    for _ in 0..50 {
        carpet_world.step(1.0 / 60.0).unwrap();
        assert!(carpet_world.fracture_events.is_empty());
    }
    assert_eq!(carpet_world.bodies.len(), 1);
}

/// Polyhedron helpers: half-space clipping, sphere/capsule shapes, convex hull
/// reconstruction, bounds, recentering, and degenerate input rejection.
#[test]
fn convex_polyhedron_clipping_and_shapes() {
    let b = ConvexPolyhedron::from_box(Vec3::new(1.0, 1.0, 1.0));
    // Clip to x <= 0 leaves exact half-box of volume 4.0 centred at (-0.5, 0, 0).
    let half = b.clip_half_space(Vec3::X, 0.0).unwrap();
    let (vol, c) = half.volume_and_centroid();
    assert!((vol - 4.0).abs() < 1e-12);
    assert!((c - Vec3::new(-0.5, 0.0, 0.0)).length() < 1e-12);

    // Recentering moves centroid to origin and preserves volume.
    let (rec, orig_c) = half.recentered();
    assert!((orig_c - c).length() < 1e-12);
    let (v2, c2) = rec.volume_and_centroid();
    assert!((v2 - 4.0).abs() < 1e-12);
    assert!(c2.length() < 1e-12);
    assert!(!rec.triangles().is_empty());
    assert!(matches!(rec.to_shape(), Shape::Hull { points } if points.len() >= 4));

    // Completely outside returns None; completely inside keeps polyhedron intact.
    assert!(b.clip_half_space(Vec3::X, -2.0).is_none());
    assert_eq!(
        b.clip_half_space(Vec3::X, 2.0)
            .unwrap()
            .volume_and_centroid()
            .0,
        8.0
    );

    // Sphere icosahedron matches sphere volume 4/3 pi r^3.
    let sph = ConvexPolyhedron::from_shape(&Shape::Sphere { r: 0.2 });
    let expected_sph_v = (4.0 / 3.0) * core::f64::consts::PI * 0.2_f64.powi(3);
    assert!((sph.volume_and_centroid().0 - expected_sph_v).abs() / expected_sph_v < 1e-9);

    // Capsule builds a valid closed hull.
    let cap = ConvexPolyhedron::from_shape(&Shape::Capsule {
        half_height: 0.15,
        r: 0.05,
    });
    assert!(cap.volume_and_centroid().0 > 0.0);

    // Coplanar or < 4 points return None.
    assert!(ConvexPolyhedron::from_points(&[Vec3::ZERO, Vec3::X, Vec3::Y]).is_none());
    assert!(ConvexPolyhedron::from_points(&[
        Vec3::ZERO,
        Vec3::X,
        Vec3::Y,
        Vec3::new(1.0, 1.0, 0.0),
    ])
    .is_none());
}

/// Pruning slivers via `min_volume_fraction` eliminates tiny cells while still
/// conserving 100% of the parent polyhedron's volume.
#[test]
fn voronoi_prunes_tiny_slivers_and_conserves_volume() {
    let poly = ConvexPolyhedron::from_box(Vec3::new(0.1, 0.1, 0.1));
    let (v0, _) = poly.volume_and_centroid();
    // Place one seed right in a corner next to another so its raw cell is tiny.
    let seeds = vec![
        Vec3::new(-0.099, -0.099, -0.099),
        Vec3::new(-0.090, -0.090, -0.090),
        Vec3::new(0.05, 0.05, 0.05),
        Vec3::new(-0.04, 0.06, 0.02),
        Vec3::new(0.06, -0.05, -0.03),
    ];
    let cells = voronoi_cells(&poly, &seeds, 0.05);
    assert!(cells.len() < seeds.len());
    let sum_v: f64 = cells.iter().map(|c| c.volume_and_centroid().0).sum();
    assert!((sum_v - v0).abs() / v0 <= 1e-9);
    for c in &cells {
        assert!(c.volume_and_centroid().0 >= 0.05 * v0 - 1e-12);
    }
}

/// Weibull strength scatter is deterministic per seed and spreads around the
/// Irwin characteristic strength.
#[test]
fn weibull_strength_scatters_deterministically() {
    let glass = simbiguity_materials::find("glass")
        .unwrap()
        .mechanics
        .strength
        .unwrap();
    let s1 = sample_weibull_strength(glass, 42);
    let s2 = sample_weibull_strength(glass, 42);
    assert_eq!(s1.to_bits(), s2.to_bits());

    let mut min_s = f64::INFINITY;
    let mut max_s = 0.0_f64;
    for seed in 1..=64 {
        let s = sample_weibull_strength(glass, seed);
        min_s = min_s.min(s);
        max_s = max_s.max(s);
    }
    assert!(min_s > 10.0e6 && max_s < 120.0e6);
    assert!(max_s > min_s * 1.4, "expected realistic Weibull spread");
}

/// `fracture_check` respects `Breakable` opt-in, generation counter,
/// `default_contact_radius`, and resting-contact threshold.
#[test]
fn fracture_check_opt_in_and_generation_guard() {
    let r_sph = default_contact_radius(&Shape::Sphere { r: 0.05 });
    assert_eq!(r_sph, 0.05);
    let r_box = default_contact_radius(&Shape::Box {
        half_extents: Vec3::new(0.03, 0.03, 0.03),
    });
    assert!((r_box - 0.03).abs() < 1e-12);

    let mut plain = RigidBody::new_box(0.2, Vec3::new(0.05, 0.05, 0.05), Vec3::ZERO).unwrap();
    plain.material = Some("glass");

    let mut exhausted = plain
        .clone()
        .breakable(Breakable::new(1).with_generation(0));

    let mut armed = plain.clone().breakable(
        Breakable::new(1)
            .with_min_fragment_fraction(0.03)
            .with_strength_override(10.0e6),
    );
    assert!((armed.breakable.unwrap().min_fragment_fraction - 0.03).abs() < 1e-12);

    let bodies = vec![plain, exhausted.clone(), armed.clone()];
    let hit = |idx: usize, approach_speed: f64| ImpactContact {
        body_a: None,
        body_b: BodyId(idx),
        static_index: None,
        point: Vec3::ZERO,
        normal: Vec3::Y,
        impulse: 1.2,
        approach_speed,
        dt: 1.0 / 60.0,
    };

    assert!(fracture_check(&hit(0, 5.0), &bodies, &[], Some("granite")).is_empty());
    assert!(fracture_check(&hit(1, 5.0), &bodies, &[], Some("granite")).is_empty());
    let hits = fracture_check(&hit(2, 5.0), &bodies, &[], Some("granite"));
    assert_eq!(hits.len(), 1);
    assert!(hits[0].peak_stress > hits[0].strength);
    assert!(hits[0].fragment_count >= 2);

    // Zero impulse produces no fracture.
    let zero_hit = ImpactContact {
        impulse: 0.0,
        ..hit(2, 5.0)
    };
    assert!(fracture_check(&zero_hit, &bodies, &[], Some("granite")).is_empty());

    // Keep unused mutable local clean.
    exhausted.breakable = None;
    armed.breakable = None;
}

/// `World::fracture_events` emits `Fractured` with typed `BodyId` handles for
/// the shattered body and every spawned fragment, and each fragment ID resolves
/// cleanly through `World::body`.
#[test]
fn fractured_event_records_typed_body_and_fragment_ids() {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.22,
        friction: 0.65,
    });
    world.ground_material = Some("granite");

    // Add a bystander body first so the breaking body gets BodyId(1).
    let bystander = world.add_body(
        RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(5.0, 0.1, 0.0)).unwrap(),
    );
    let mut glass = RigidBody::new_box(
        0.16,
        Vec3::new(0.045, 0.075, 0.045),
        Vec3::new(0.0, 0.85, 0.0),
    )
    .unwrap()
    .breakable(Breakable::new(42).with_contact_radius(0.032));
    glass.material = Some("glass");
    let glass_id = world.add_body(glass);
    assert_eq!(bystander, BodyId(0));
    assert_eq!(glass_id, BodyId(1));

    let mut captured = None;
    for _ in 0..60 {
        world.step(1.0 / 60.0).unwrap();
        if let Some(ev) = world.fracture_events.first() {
            captured = Some(ev.clone());
            break;
        }
    }
    let ev = captured.expect("glass should fracture on granite");
    assert_eq!(ev.body, glass_id);
    assert!(ev.fragments.len() >= 2);
    assert_eq!(ev.fragments[0], glass_id);
    for &frag_id in &ev.fragments {
        assert!(world.body(frag_id).is_some());
    }
    assert_eq!(world.bodies.len(), 1 + ev.fragments.len());
}
