//! Acceptance and unit tests for `simbiguity-flocks`.
//!
//! Every test named in `capabilities.toml` and the feature plan acceptance
//! table lives here under `tests::*`.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::{Fingerprint, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

use crate::environment::rotate_toward_cos;
use crate::{
    evasion_response, orientation_from_velocity, Bounds, Flock, FlockError, FlockInput, Obstacle,
    PeriodicGrid2D, Predator, SpatialHash, Species, VicsekInput, VicsekSim, TRANSFORM_STRIDE,
    VICSEK_MAX_NOISE,
};

// ── Plan acceptance tests ──────────────────────────────────────────────────

/// Vicsek (1995) at zero noise (N = 400, density = 4) spontaneously orders to φ >= 0.99 within 2 000 steps.
#[test]
fn vicsek_zero_noise_orders() {
    let mut sim = VicsekSim::standard(400, 0.0, 42).expect("valid Vicsek config");
    for _ in 0..2_000 {
        sim.step_once();
    }
    let phi = sim.order_parameter();
    assert!(
        phi >= 0.99,
        "expected Vicsek zero-noise order parameter >= 0.99, got {phi:.5}"
    );
}

/// Vicsek (1995) at maximum noise η = 2π melts into isotropic disorder with φ <= 0.1.
#[test]
fn vicsek_max_noise_disordered() {
    let mut sim = VicsekSim::standard(400, VICSEK_MAX_NOISE, 42).expect("valid Vicsek config");
    let mut phi_sum = 0.0;
    let samples = 200;
    for step in 0..400 {
        sim.step_once();
        if step >= 400 - samples {
            phi_sum += sim.order_parameter();
        }
    }
    let mean_phi = phi_sum / samples as f64;
    let final_phi = sim.order_parameter();
    assert!(
        final_phi <= 0.1 && mean_phi <= 0.1,
        "expected Vicsek max-noise order parameter <= 0.1, got final={final_phi:.4}, mean={mean_phi:.4}"
    );
}

/// Separation steering + clearance projection keeps min_dist / separation_radius >= 0.9 across 500 boids.
#[test]
fn separation_keeps_minimum_distance() {
    let species = Species::starling();
    let mut flock = Flock::new(species, 500, Bounds::murmuration(), 7).expect("valid flock");
    for _ in 0..90 {
        flock.try_step(Seconds(1.0 / 30.0)).expect("step ok");
    }
    let min_dist = flock.min_pairwise_distance().expect("500 boids have pairs");
    let ratio = min_dist / species.separation_radius;
    assert!(
        ratio >= 0.9,
        "expected min_dist / sep_r >= 0.9, got {ratio:.4} (min_dist={min_dist:.4}, sep_r={})",
        species.separation_radius
    );
}

/// Every species enforces [min_speed, max_speed] with zero violations under predator, wind and obstacle loads.
#[test]
fn speeds_stay_within_species_limits() {
    for (species, bounds) in [
        (Species::starling(), Bounds::murmuration()),
        (Species::sardine(), Bounds::school()),
        (Species::midge(), Bounds::sunbeam()),
    ] {
        let mut flock = Flock::new(species, 120, bounds, 99)
            .expect("valid flock")
            .with_predator(Predator::falcon(Vec3::new(0.0, 20.0, 0.0)))
            .with_obstacle(Obstacle::Sphere {
                center: Vec3::new(2.0, 16.0, 0.0),
                radius: 2.0,
            })
            .with_wind(Vec3::new(6.0, 0.0, -3.0));
        for _ in 0..80 {
            flock.try_step(Seconds(1.0 / 30.0)).expect("step ok");
            assert_eq!(
                flock.state().speed_violations(),
                0,
                "speed violation detected for {:?}",
                species.kind
            );
        }
    }
}

/// Computes an FNV-1a 64-bit hash over the little-endian bytes of packed `f32` transforms.
fn fnv1a64_f32_le(values: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in values {
        for b in v.to_bits().to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Shared native-vs-WASM golden FNV-1a 64-bit digest of packed transforms for
/// 48 starlings (seed 42, falcon active, zero wind) after 20 steps of dt=1/30,
/// asserted identically in `site/js/flocks-bridge.test.js` over scalar and SIMD WASM.
const NATIVE_WASM_GOLDEN_HASH: u64 = 0xde72_9de9_8045_3e14;

/// Identical seeds produce bit-identical trajectories across native runs and match the compiled WASM digest (0 diff native vs WASM).
#[test]
fn flock_deterministic() {
    let build = || {
        Flock::new(Species::starling(), 48, Bounds::murmuration(), 42)
            .expect("valid flock")
            .with_predator(Predator::falcon(Vec3::new(-28.0, 32.0, -18.0)))
    };
    let mut a = build();
    let mut b = build();
    for _ in 0..20 {
        a.try_step(Seconds(1.0 / 30.0)).expect("step a");
        b.try_step(Seconds(1.0 / 30.0)).expect("step b");
    }
    assert_eq!(a.boids().len(), b.boids().len());
    for (ba, bb) in a.boids().iter().zip(b.boids().iter()) {
        assert_eq!(ba.position.x.to_bits(), bb.position.x.to_bits());
        assert_eq!(ba.position.y.to_bits(), bb.position.y.to_bits());
        assert_eq!(ba.position.z.to_bits(), bb.position.z.to_bits());
        assert_eq!(ba.velocity.x.to_bits(), bb.velocity.x.to_bits());
        assert_eq!(ba.velocity.y.to_bits(), bb.velocity.y.to_bits());
        assert_eq!(ba.velocity.z.to_bits(), bb.velocity.z.to_bits());
        assert_eq!(ba.bank_rad.to_bits(), bb.bank_rad.to_bits());
        assert_eq!(ba.agitation.to_bits(), bb.agitation.to_bits());
    }
    assert_eq!(a.order_parameter().to_bits(), b.order_parameter().to_bits());

    let mut packed = Vec::new();
    a.write_instance_transforms(&mut packed);
    assert_eq!(
        fnv1a64_f32_le(&packed),
        NATIVE_WASM_GOLDEN_HASH,
        "native packed transforms must match compiled WASM bit-for-bit"
    );
}

/// Pre-change 5,000-bird 60-step golden fingerprint (`Fingerprint` over
/// `pos.{x,y,z}`, `vel.{x,y,z}`, `bank_rad`, `agitation` for 5,000 starlings
/// with `Predator::falcon((-28, 32, -18))`, `Bounds::murmuration()`, seed 42,
/// `dt = 1/30`).
const MURMURATION_5000_GOLDEN_HASH: u64 = 0x9d7a_18e9_c9cf_02a2;

/// Hashes every boid's position, velocity, banking roll and agitation bit-for-bit.
fn fingerprint_flock(flock: &Flock) -> u64 {
    let mut fp = Fingerprint::new();
    for b in flock.boids() {
        fp.f64(b.position.x)
            .f64(b.position.y)
            .f64(b.position.z)
            .f64(b.velocity.x)
            .f64(b.velocity.y)
            .f64(b.velocity.z)
            .f64(b.bank_rad)
            .f64(b.agitation);
    }
    fp.finish()
}

/// Required acceptance test (`murmuration_flight_hash_unchanged_from_golden`):
/// 5,000 starlings with an active falcon over 60 fixed steps match the
/// pre-optimisation 64-bit state golden hash with 0 differing bits.
#[test]
fn murmuration_flight_hash_unchanged_from_golden() {
    let mut flock = Flock::new(Species::starling(), 5_000, Bounds::murmuration(), 42)
        .expect("valid 5000-bird flock")
        .with_predator(Predator::falcon(Vec3::new(-28.0, 32.0, -18.0)));
    for _ in 0..60 {
        flock.try_step(Seconds(1.0 / 30.0)).expect("step ok");
    }
    let got = fingerprint_flock(&flock);
    let diff_bits = (got ^ MURMURATION_5000_GOLDEN_HASH).count_ones();
    assert_eq!(
        diff_bits, 0,
        "5000-bird murmuration golden mismatch: got {got:#018x}, expected {MURMURATION_5000_GOLDEN_HASH:#018x} ({diff_bits} differing bits)"
    );
}

/// Diagnostic breakdown printing per-phase milliseconds for one 5,000-bird
/// murmuration step (`rebuild`, `query_boid_neighbourhood`, `full_step`).
#[test]
#[ignore = "print_only"]
fn murmuration_step_phase_breakdown() {
    let mut flock = Flock::new(Species::starling(), 5_000, Bounds::murmuration(), 42)
        .expect("valid 5000-bird flock")
        .with_predator(Predator::falcon(Vec3::new(-28.0, 32.0, -18.0)));
    for _ in 0..59 {
        flock.try_step(Seconds(1.0 / 30.0)).expect("warmup step");
    }
    let species = flock.state().species;
    let positions: Vec<Vec3> = flock.boids().iter().map(|b| b.position).collect();
    let cell_size = (species.separation_radius * 3.8)
        .max(species.perception_radius * 0.24)
        .max(0.6);

    let mut hash = SpatialHash::new();
    let t0 = std::time::Instant::now();
    hash.rebuild(&positions, cell_size);
    let rebuild_ms = t0.elapsed().as_secs_f64() * 1e3;

    let sep_r = species.separation_radius;
    let sep_reach = sep_r * 1.65;
    let mut out = [(0usize, 0.0f64); 16];
    let t1 = std::time::Instant::now();
    let mut found_sum = 0usize;
    for (i, b) in flock.boids().iter().enumerate() {
        let fwd = b.velocity.normalize().unwrap_or(Vec3::Z);
        let (cnt, _, _) = hash.query_boid_neighbourhood(
            i,
            b.position,
            fwd,
            species.fov_cos,
            species.topological_k,
            species.perception_radius,
            sep_r,
            sep_reach,
            &mut out,
        );
        found_sum += cnt;
    }
    let query_ms = t1.elapsed().as_secs_f64() * 1e3;

    let t2 = std::time::Instant::now();
    flock.try_step(Seconds(1.0 / 30.0)).expect("timed step");
    let step_ms = t2.elapsed().as_secs_f64() * 1e3;

    std::eprintln!(
        "murmuration_step_phase_breakdown: rebuild={rebuild_ms:.3} ms, query={query_ms:.3} ms (found={found_sum}), full_step={step_ms:.3} ms"
    );
}

/// Advisory performance regression check: 5 000 starlings step with zero speed
/// violations and stay within a machine-independent same-run ratio against the
/// reference work loop (1 step measures ~0.24× of `reference_work_loop(10_000_000)`,
/// i.e. ~6.8 ms / 28 ms on x86_64, capped at 0.60× for headroom under parallel load).
#[test]
#[ignore = "same_run_ratio"]
fn murmuration_5000_birds_step_cost() {
    let mut flock = Flock::new(Species::starling(), 5_000, Bounds::murmuration(), 42)
        .expect("valid 5000-bird flock")
        .with_predator(Predator::falcon(Vec3::new(-28.0, 32.0, -18.0)));
    // Warm up scratch buffers.
    flock.try_step(Seconds(1.0 / 30.0)).expect("warmup step");
    const REF_ITERS: u32 = 10_000_000;
    const MAX_RATIO: f64 = 0.60;
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        5,
        || {
            flock.try_step(Seconds(1.0 / 30.0)).expect("timed step");
        },
        || {
            let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
        },
    );
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "murmuration_5000_birds_step_cost",
    ) {
        panic!("{msg}");
    }
    assert_eq!(flock.state().speed_violations(), 0);
}

// ── Capability-proved behavioural tests ────────────────────────────────────

/// One bird with zero neighbours, no wind and no predator flies dead straight at constant velocity.
#[test]
fn single_bird_flies_straight() {
    let bounds = Bounds {
        min: Vec3::new(-120.0, 6.0, -120.0),
        max: Vec3::new(120.0, 60.0, 120.0),
        margin: 8.0,
        ground_y: 0.0,
        ground_clearance: 6.0,
    };
    let start_pos = Vec3::new(-20.0, 26.0, 0.0);
    let vel = Vec3::new(12.5, 0.0, 0.0);
    let mut flock =
        Flock::single(Species::starling(), start_pos, vel, bounds, 1).expect("valid single bird");
    let dt = 1.0 / 30.0;
    let steps = 60;
    for _ in 0..steps {
        flock.try_step(Seconds(dt)).expect("step ok");
    }
    let b = flock.boids()[0];
    let expected_pos = start_pos + vel * (dt * steps as f64);
    assert!((b.position - expected_pos).length() < 1e-9);
    assert!((b.velocity - vel).length() < 1e-12);
    assert!((flock.order_parameter() - 1.0).abs() < 1e-12);
}

/// An active predator diving into a school raises agitation and drives radial evasion away from it.
#[test]
fn predator_triggers_evasion_and_agitation() {
    let mut calm = Flock::new(Species::sardine(), 180, Bounds::school(), 11).expect("calm school");
    let mut hunted =
        Flock::new(Species::sardine(), 180, Bounds::school(), 11).expect("hunted school");
    let center = hunted.state().centroid();
    hunted = hunted.with_predator(Predator::shark(center + Vec3::new(0.5, 0.0, 0.5)));

    for _ in 0..20 {
        calm.try_step(Seconds(1.0 / 30.0)).expect("calm step");
        hunted.try_step(Seconds(1.0 / 30.0)).expect("hunted step");
    }

    assert_eq!(calm.state().mean_agitation(), 0.0);
    assert!(
        hunted.state().mean_agitation() > 0.05,
        "expected predator to raise agitation, got {}",
        hunted.state().mean_agitation()
    );
    let max_disp = calm
        .boids()
        .iter()
        .zip(hunted.boids().iter())
        .map(|(a, b)| (a.position - b.position).length())
        .fold(0.0f64, f64::max);
    assert!(
        max_disp > 0.25,
        "expected noticeable predator evasion displacement, got {max_disp}"
    );
}

/// Snapshot + restore replays bit-identically from the saved point.
#[test]
fn snapshot_restore_replays_identically() {
    let mut flock = Flock::new(Species::starling(), 48, Bounds::murmuration(), 123)
        .expect("valid flock")
        .with_predator(Predator::falcon(Vec3::new(-15.0, 28.0, -10.0)));
    for _ in 0..15 {
        flock.step(Seconds(1.0 / 30.0));
    }
    let snap = flock.snapshot();
    for _ in 0..25 {
        flock.step(Seconds(1.0 / 30.0));
    }
    let first_run = flock.boids().to_vec();

    flock.restore(&snap);
    for _ in 0..25 {
        flock.step(Seconds(1.0 / 30.0));
    }
    assert_eq!(flock.boids(), first_run.as_slice());
}

// ── Unit tests for helpers, validation, spatial hash & transforms ──────────

/// Validation rejects empty flocks, invalid bounds, negative dt and malformed species.
#[test]
fn validation_rejects_invalid_inputs() {
    assert_eq!(
        Flock::new(Species::starling(), 0, Bounds::murmuration(), 1).unwrap_err(),
        FlockError::EmptyFlock
    );
    let mut bad_bounds = Bounds::murmuration();
    bad_bounds.min.x = bad_bounds.max.x;
    assert_eq!(
        Flock::new(Species::starling(), 5, bad_bounds, 1).unwrap_err(),
        FlockError::InvalidBounds
    );
    let mut bad_species = Species::starling();
    bad_species.min_speed = bad_species.max_speed + 1.0;
    assert!(bad_species.validate().is_err());

    let mut flock = Flock::new(Species::midge(), 8, Bounds::sunbeam(), 3).expect("valid");
    assert_eq!(
        flock.try_step(Seconds(-0.1)).unwrap_err(),
        FlockError::InvalidTimeStep
    );
    assert_eq!(
        flock.try_step(Seconds(f64::NAN)).unwrap_err(),
        FlockError::InvalidTimeStep
    );
    assert!(VicsekSim::standard(0, 0.2, 1).is_err());
    assert!(VicsekSim::standard(10, -0.5, 1).is_err());
    assert!(VicsekSim::standard(10, TAU + 1.0, 1).is_err());
}

/// SpatialHash breaks exact distance ties by smaller agent index and respects FOV.
#[test]
fn spatial_hash_k_nearest_is_deterministic_and_respects_fov() {
    let positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 2.0),  // directly ahead, dist 2
        Vec3::new(0.0, 0.0, -1.0), // directly behind, dist 1
        Vec3::new(2.0, 0.0, 0.0),  // right, dist 2 (tie with idx 1)
    ];
    let mut hash = SpatialHash::new();
    hash.rebuild(&positions, 2.0);

    let mut out = [(0usize, 0.0f64); 4];
    // Forward FOV of 180 deg (fov_cos = 0.0) excludes idx 2 (behind) and keeps idx 1 before idx 3.
    let n = hash.k_nearest_visible(0, positions[0], Vec3::Z, 0.0, 2, 10.0, &mut out);
    assert_eq!(n, 2);
    assert_eq!(out[0].0, 1);
    assert_eq!(out[1].0, 3);

    // Fused neighbourhood query returns visible top-k plus full-360 separation force.
    let (fused_n, sep_force, min_d2) =
        hash.query_boid_neighbourhood(0, positions[0], Vec3::Z, 0.0, 2, 10.0, 1.5, 2.5, &mut out);
    assert_eq!(fused_n, 2);
    assert!(sep_force.z > 0.0, "agent directly behind pushes forward");
    assert!((min_d2 - 1.0).abs() < 1e-12);

    // Full-360 radius scan visits the agent behind at distance 1.
    let mut visited = Vec::new();
    hash.for_each_within_radius(0, positions[0], 1.5, |j, _, _| visited.push(j));
    assert_eq!(visited, vec![2]);
}

/// PeriodicGrid2D wraps candidates across box boundaries on a torus.
#[test]
fn periodic_grid_wraps_across_edges() {
    let positions = vec![(0.1, 0.1), (9.9, 9.9), (5.0, 5.0)];
    let mut grid = PeriodicGrid2D::new();
    grid.rebuild(&positions, 10.0, 1.0);
    let mut seen = Vec::new();
    grid.for_each_candidate(0.1, 0.1, 10.0, |i| seen.push(i));
    assert!(seen.contains(&0));
    assert!(seen.contains(&1), "expected opposite-corner periodic wrap");
    assert!(!seen.contains(&2));
}

/// Obstacles push agents outward within clearance and return zero outside reach.
#[test]
fn obstacle_avoidance_pushes_outward() {
    let sphere = Obstacle::Sphere {
        center: Vec3::ZERO,
        radius: 2.0,
    };
    let near = sphere.avoidance_force(Vec3::new(2.5, 0.0, 0.0), 1.0);
    assert!(near.x > 0.0 && near.y == 0.0 && near.z == 0.0);
    assert_eq!(
        sphere.avoidance_force(Vec3::new(5.0, 0.0, 0.0), 1.0),
        Vec3::ZERO
    );

    let bx = Obstacle::Box {
        min: Vec3::new(-1.0, -1.0, -1.0),
        max: Vec3::new(1.0, 1.0, 1.0),
    };
    let near_box = bx.avoidance_force(Vec3::new(0.0, 1.4, 0.0), 1.0);
    assert!(near_box.y > 0.0);
    assert_eq!(
        bx.avoidance_force(Vec3::new(0.0, 3.0, 0.0), 1.0),
        Vec3::ZERO
    );

    // Bounds turn_back pushes inward near walls and stays zero at the centre.
    let bounds = Bounds::murmuration();
    assert_eq!(bounds.turn_back(Vec3::new(0.0, 28.0, 0.0)), Vec3::ZERO);
    assert!(bounds.turn_back(Vec3::new(bounds.min.x + 1.0, 28.0, 0.0)).x > 0.0);
}

/// Instance transform packing writes 12 finite floats per boid with unit quaternions.
#[test]
fn instance_transforms_and_inputs_work() {
    let mut flock = Flock::new(Species::starling(), 12, Bounds::murmuration(), 5).expect("valid");
    flock.apply(FlockInput::SteerPredator(Vec3::new(10.0, 20.0, 0.0)));
    flock.apply(FlockInput::SetWind(Vec3::new(2.0, 0.0, 0.0)));
    flock.apply(FlockInput::SetWanderNoise(0.2));
    flock.step(Seconds(1.0 / 30.0));
    flock.apply(FlockInput::SetPredatorPursue);
    flock.apply(FlockInput::SetPredatorActive(false));

    let mut buf = Vec::new();
    let written = flock.write_instance_transforms(&mut buf);
    assert_eq!(written, 12 * TRANSFORM_STRIDE);
    for chunk in buf.chunks_exact(TRANSFORM_STRIDE) {
        assert!(chunk.iter().all(|v| v.is_finite()));
        let qlen =
            (chunk[4] * chunk[4] + chunk[5] * chunk[5] + chunk[6] * chunk[6] + chunk[7] * chunk[7])
                .sqrt();
        assert!((qlen - 1.0).abs() < 1e-4, "expected unit quat, got {qlen}");
    }

    let q = orientation_from_velocity(Vec3::new(0.0, 10.0, 0.0), 0.3);
    assert!((q.w * q.w + q.x * q.x + q.y * q.y + q.z * q.z - 1.0).abs() < 1e-9);

    let mut v = VicsekSim::standard(40, 0.5, 7).expect("valid");
    assert!(v.box_size() > 0.0);
    v.set_noise(0.8).expect("valid noise");
    assert!((v.noise() - 0.8).abs() < 1e-12);
    v.apply(VicsekInput::SetNoise(1.2));
    assert!((v.noise() - 1.2).abs() < 1e-12);
    let snap = v.snapshot();
    v.step(Seconds(0.1));
    v.restore(&snap);
    assert_eq!(v.state().steps, 0);

    // Species::from_kind maps every preset kind deterministically.
    assert_eq!(
        Species::from_kind(crate::SpeciesKind::Starling),
        Species::starling()
    );
    assert_eq!(
        Species::from_kind(crate::SpeciesKind::Sardine),
        Species::sardine()
    );
    assert_eq!(
        Species::from_kind(crate::SpeciesKind::Midge),
        Species::midge()
    );
}

/// Verifies `rotate_toward_cos` takes the fast Taylor exit within `max_angle`, clamps larger turns accurately on the slow `acos` path, and rotates antiparallel vectors deterministically.
#[test]
fn rotate_toward_cos_matches_fast_slow_and_antiparallel_cases() {
    let max_angle: f64 = 0.25;
    let t2 = max_angle * max_angle;
    let cos_safe = (1.0 - 0.5 * t2 + (1.0 / 24.0) * t2 * t2 + 1e-9).min(1.0);

    // Small turn (0.05 rad < 0.25 rad): fast path returns `to` directly.
    let small_to = Vec3::new(0.05_f64.sin(), 0.0, 0.05_f64.cos());
    assert_eq!(
        rotate_toward_cos(Vec3::Z, small_to, max_angle, cos_safe),
        small_to
    );

    // Large turn (90 deg > 0.25 rad): slow path rotates by exactly `max_angle`.
    let clamped = rotate_toward_cos(Vec3::Z, Vec3::X, max_angle, cos_safe);
    assert!((clamped.dot(Vec3::Z).acos() - max_angle).abs() < 1e-12);
    assert!((clamped.length() - 1.0).abs() < 1e-12);

    // Antiparallel vector: deterministic orthogonal turn by `max_angle`.
    let flipped = rotate_toward_cos(Vec3::Z, -Vec3::Z, max_angle, cos_safe);
    assert!((flipped.dot(Vec3::Z).acos() - max_angle).abs() < 1e-12);
    assert!((flipped.length() - 1.0).abs() < 1e-12);
}

/// Verifies `evasion_response` early-outs when inactive or outside `fear_radius`, and returns radial+lateral evasion inside the sphere.
#[test]
fn evasion_response_handles_inactive_outside_and_inside_fear_radius() {
    let inactive = Predator::inactive();
    assert_eq!(
        evasion_response(&inactive, inactive.position),
        (Vec3::ZERO, 0.0)
    );

    let falcon = Predator::falcon(Vec3::ZERO);
    // Outside fear_radius (15 m): zero steering and zero alarm.
    assert_eq!(
        evasion_response(&falcon, Vec3::new(20.0, 0.0, 0.0)),
        (Vec3::ZERO, 0.0)
    );
    // Inside fear_radius: steers away with positive urgency in (0, 1].
    let (steer, alarm) = evasion_response(&falcon, Vec3::new(3.0, 0.0, 0.0));
    assert!(steer.x > 0.0 && steer.length() > 0.0);
    assert!(alarm > 0.7 && alarm <= 1.0);
}
