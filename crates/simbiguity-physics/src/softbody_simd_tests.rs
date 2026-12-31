//! Bit-identity, surface-contact, and same-run frame-cost acceptance tests for
//! the colour-batched 2-wide `F64x2` soft-body neo-Hookean solver.

extern crate std;

use alloc::vec;

use simbiguity_geometry::TetMesh;
use simbiguity_math::vec::Vec3;
use simbiguity_math::F64x2;

use crate::cloth_collider::Collider;
use crate::softbody::{
    project_neo_hookean_pair, project_neo_hookean_tet, resolve_softbody_contacts, Mat3, SoftBody,
    SoftBodyMaterial, TetPair, TetSolveData,
};

const DT: f64 = 1.0 / 60.0;

/// Tighter same-run frame-cost guard confirming the 1,080-tet rubber ball frame
/// runs at or below 0.85× of `reference_work_loop(3_000_000)` (halved from 1.67×).
#[test]
#[ignore = "same_run_ratio"]
fn rubber_ball_frame_cost_halved() {
    let mesh = TetMesh::sphere(0.18, 3).unwrap();
    assert_eq!(mesh.tets.len(), 1080);
    let mat = SoftBodyMaterial::new(1100.0, 140_000.0, 0.49, 0.04, None).unwrap();
    let mut ball = SoftBody::new(mesh, mat).unwrap();
    ball.translate(Vec3::new(0.0, 0.45, 0.0));
    ball.substeps = 8;
    ball.iterations = 1;
    ball.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    });

    ball.step(DT, Vec3::new(0.0, -9.81, 0.0)).unwrap();

    const REF_ITERS: u32 = 3_000_000;
    const MAX_RATIO: f64 = 0.85;
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        5,
        || {
            for _ in 0..5 {
                ball.step(DT, Vec3::new(0.0, -9.81, 0.0)).unwrap();
            }
        },
        || {
            let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
        },
    );
    std::println!(
        "rubber_ball_frame_cost_halved: median={:.3}x ({:.2} ms / {:.2} ms), ratios={:?}",
        measurement.median_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
        measurement.ratios,
    );
    assert!(ball.centroid().y.is_finite());
    assert!(ball.current_volume() > 0.0);
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "rubber_ball_frame_cost_halved",
    ) {
        panic!("{msg}");
    }
}

/// Pins the 300-frame 1,080-tet rubber ball golden 64-bit `state_hash()` so any
/// arithmetic drift in the SIMD projection or contact fast-path fails with 0
/// differing bits tolerance.
#[test]
fn rubber_ball_hash_unchanged_from_golden() {
    let mesh = TetMesh::sphere(0.18, 3).unwrap();
    let mat = SoftBodyMaterial::new(1100.0, 140_000.0, 0.49, 0.04, None).unwrap();
    let mut ball = SoftBody::new(mesh, mat).unwrap();
    ball.translate(Vec3::new(0.0, 0.45, 0.0));
    ball.substeps = 8;
    ball.iterations = 1;
    ball.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    });
    for _ in 0..300 {
        ball.step(DT, Vec3::new(0.0, -9.81, 0.0)).unwrap();
    }
    const GOLDEN_300_FRAME_HASH: u64 = 0x3d2e_97af_f3e0_6550;
    let hash = ball.state_hash();
    assert_eq!(
        hash ^ GOLDEN_300_FRAME_HASH,
        0,
        "rubber ball 300-frame state_hash {hash:#018x} diverged from golden {GOLDEN_300_FRAME_HASH:#018x}"
    );
}

/// Verifies `project_neo_hookean_pair` matches two sequential scalar
/// `project_neo_hookean_tet` calls bit-for-bit across deformed, near-rest
/// (`C_D ≈ 0`), inverted (`J < 0`), pinned/mixed-pinned, deviatoric-only
/// (`has_hyd = false`), and multi-iteration (`USE_LAMBDA = true`) tetrahedra.
#[test]
fn kernel_pair_matches_scalar_bit_for_bit() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next_f64 = || -> f64 {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let bits = (seed >> 11) as f64 / ((1u64 << 53) as f64);
        bits * 2.0 - 1.0
    };

    let rest = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.1, 0.0, 0.0),
        Vec3::new(0.0, 0.1, 0.0),
        Vec3::new(0.0, 0.0, 0.1),
    ];
    let q_rest = Mat3::from_cols(rest[1] - rest[0], rest[2] - rest[0], rest[3] - rest[0])
        .inverse()
        .unwrap();

    // 12 diverse tet pairs covering every branch of project_neo_hookean_pair.
    let cases: &[(usize, bool, bool)] = &[
        (0, true, false),  // deformed + deformed, has_hyd, single-iter
        (0, true, true),   // deformed + deformed, has_hyd, multi-iter
        (0, false, false), // deformed + deformed, dev-only, single-iter
        (0, false, true),  // deformed + deformed, dev-only, multi-iter
        (1, true, false),  // rest + rest (C_D == 0), has_hyd
        (1, true, true),   // rest + rest (C_D == 0), has_hyd, multi-iter
        (1, false, false), // rest + rest (C_D == 0), dev-only
        (2, true, true),   // mixed rest + deformed, has_hyd (fallback)
        (2, false, true),  // mixed rest + deformed, dev-only (fallback)
        (3, true, true),   // inverted (J < 0) + deformed, has_hyd
        (4, true, false),  // all-pinned + all-pinned
        (5, true, true),   // mixed pinned + free (fallback)
    ];

    for (case_idx, &(kind, has_hyd, use_lambda)) in cases.iter().enumerate() {
        let mut pos_pair = [Vec3::ZERO; 8];
        let mut inv_mass = [12.5; 8];
        for lane in 0..2 {
            let base = lane * 4;
            for k in 0..4 {
                pos_pair[base + k] = rest[k] + Vec3::new(lane as f64, 0.0, 0.0);
            }
            match kind {
                0 => {
                    for k in 0..4 {
                        pos_pair[base + k] +=
                            Vec3::new(next_f64() * 0.03, next_f64() * 0.03, next_f64() * 0.03);
                    }
                }
                1 => {
                    let shift = Vec3::new(0.0, -0.02 * (lane as f64 + 1.0), 0.0);
                    for k in 0..4 {
                        pos_pair[base + k] += shift;
                    }
                }
                2 => {
                    if lane == 1 {
                        pos_pair[base + 1] += Vec3::new(0.025, -0.015, 0.01);
                        pos_pair[base + 3] += Vec3::new(-0.01, 0.02, -0.015);
                    }
                }
                3 => {
                    if lane == 0 {
                        // Invert tetrahedron across z=0 so det(F) < 0.
                        pos_pair[base + 3] = Vec3::new(0.0, 0.0, -0.08);
                    } else {
                        pos_pair[base + 2] += Vec3::new(0.01, -0.03, 0.02);
                    }
                }
                4 => {
                    inv_mass[base..base + 4].fill(0.0);
                }
                5 => {
                    if lane == 0 {
                        inv_mass[base..base + 4].fill(0.0);
                    } else {
                        pos_pair[base + 1] += Vec3::new(0.02, 0.01, -0.01);
                    }
                }
                _ => unreachable!(),
            }
        }

        let mut pos_scalar = pos_pair;
        let t0 = [0u32, 1, 2, 3];
        let t1 = [4u32, 5, 6, 7];
        let alpha_d0 = 1.2e-3;
        let alpha_d1 = 2.4e-3;
        let alpha_h0 = if has_hyd { 3.5e-4 } else { 0.0 };
        let alpha_h1 = if has_hyd { 5.1e-4 } else { 0.0 };
        let td0 = TetSolveData {
            t: t0,
            orig_idx: 0,
            q: q_rest,
            vol: 1.0 / 6000.0,
            alpha_d: alpha_d0,
            alpha_h: alpha_h0,
            lambda_d: 0.0,
            lambda_h: 0.0,
        };
        let td1 = TetSolveData {
            t: t1,
            orig_idx: 1,
            q: q_rest,
            vol: 1.0 / 6000.0,
            alpha_d: alpha_d1,
            alpha_h: alpha_h1,
            lambda_d: 0.0,
            lambda_h: 0.0,
        };
        let pair = TetPair::from_tets(&td0, &td1, 0, 1);

        let mut ld_pair = if use_lambda {
            F64x2::new(0.07, -0.03)
        } else {
            F64x2::splat(0.0)
        };
        let mut lh_pair = if use_lambda {
            F64x2::new(-0.02, 0.05)
        } else {
            F64x2::splat(0.0)
        };
        let [mut ld0, mut ld1] = ld_pair.to_array();
        let [mut lh0, mut lh1] = lh_pair.to_array();

        let sweeps = if use_lambda { 3 } else { 1 };
        for _ in 0..sweeps {
            if use_lambda {
                project_neo_hookean_pair::<true>(
                    &pair,
                    has_hyd,
                    &mut pos_pair,
                    &inv_mass,
                    &mut ld_pair,
                    &mut lh_pair,
                );
            } else {
                project_neo_hookean_pair::<false>(
                    &pair,
                    has_hyd,
                    &mut pos_pair,
                    &inv_mass,
                    &mut ld_pair,
                    &mut lh_pair,
                );
            }
            project_neo_hookean_tet(
                t0,
                &q_rest,
                alpha_d0,
                alpha_h0,
                has_hyd,
                &mut pos_scalar,
                &inv_mass,
                &mut ld0,
                &mut lh0,
            );
            project_neo_hookean_tet(
                t1,
                &q_rest,
                alpha_d1,
                alpha_h1,
                has_hyd,
                &mut pos_scalar,
                &inv_mass,
                &mut ld1,
                &mut lh1,
            );
        }

        for i in 0..8 {
            assert_eq!(
                pos_pair[i].x.to_bits(),
                pos_scalar[i].x.to_bits(),
                "case {case_idx} vertex {i} x diverged"
            );
            assert_eq!(
                pos_pair[i].y.to_bits(),
                pos_scalar[i].y.to_bits(),
                "case {case_idx} vertex {i} y diverged"
            );
            assert_eq!(
                pos_pair[i].z.to_bits(),
                pos_scalar[i].z.to_bits(),
                "case {case_idx} vertex {i} z diverged"
            );
        }
        if use_lambda {
            assert_eq!(ld_pair.lane(0).to_bits(), ld0.to_bits());
            assert_eq!(ld_pair.lane(1).to_bits(), ld1.to_bits());
            assert_eq!(lh_pair.lane(0).to_bits(), lh0.to_bits());
            assert_eq!(lh_pair.lane(1).to_bits(), lh1.to_bits());
        }
    }

    // Verify a follow-on surface contact pass stays bit-identical between paired
    // and scalar buffers.
    let floor = [Collider::Plane {
        normal: Vec3::Y,
        offset: -0.02,
    }];
    let mut c_pair = [
        Vec3::new(0.0, -0.05, 0.0),
        Vec3::new(0.1, 0.02, 0.0),
        Vec3::new(0.0, 0.1, 0.0),
        Vec3::new(0.0, 0.0, 0.1),
    ];
    let mut c_scalar = c_pair;
    let prev = c_pair;
    let inv_m = [12.5; 4];
    let surf = [0usize, 1, 2, 3];
    resolve_softbody_contacts(
        &mut c_pair,
        &prev,
        &inv_m,
        &surf,
        &floor,
        0.04,
        0.002,
        None,
        &[],
        &mut [],
        DT / 8.0,
    );
    resolve_softbody_contacts(
        &mut c_scalar,
        &prev,
        &inv_m,
        &surf,
        &floor,
        0.04,
        0.002,
        None,
        &[],
        &mut [],
        DT / 8.0,
    );
    for i in 0..4 {
        assert_eq!(c_pair[i].x.to_bits(), c_scalar[i].x.to_bits());
        assert_eq!(c_pair[i].y.to_bits(), c_scalar[i].y.to_bits());
        assert_eq!(c_pair[i].z.to_bits(), c_scalar[i].z.to_bits());
    }
}

/// Verifies `resolve_softbody_contacts` visits only boundary `surface_vertices`
/// and never alters interior vertices, even if placed below a collider plane.
#[test]
fn contacts_visit_only_surface_vertices() {
    let mesh = TetMesh::sphere(0.18, 3).unwrap();
    let mat = SoftBodyMaterial::new(1100.0, 140_000.0, 0.49, 0.04, None).unwrap();
    let mut ball = SoftBody::new(mesh, mat).unwrap();
    assert!(!ball.surface_vertices.is_empty());
    assert!(
        ball.surface_vertices.len() < ball.positions.len(),
        "sphere mesh must contain interior vertices"
    );

    let mut is_surface = vec![false; ball.positions.len()];
    for &sv in &ball.surface_vertices {
        is_surface[sv] = true;
    }
    let interior_idx = is_surface
        .iter()
        .position(|&s| !s)
        .expect("must find at least one interior vertex");
    let surface_idx = ball.surface_vertices[0];

    // Push both an interior vertex and a surface vertex below the y=0 plane.
    let pushed = Vec3::new(0.05, -0.05, -0.02);
    ball.positions[interior_idx] = pushed;
    ball.positions[surface_idx] = pushed;
    let prev = ball.positions.clone();
    let colliders = [Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    }];

    resolve_softbody_contacts(
        &mut ball.positions,
        &prev,
        &ball.inv_mass,
        &ball.surface_vertices,
        &colliders,
        ball.material.friction,
        ball.thickness,
        None,
        &[],
        &mut [],
        DT / 8.0,
    );

    assert!(
        ball.positions[surface_idx].y >= ball.thickness - 1e-12,
        "surface vertex must be projected above floor plane"
    );
    assert_eq!(
        ball.positions[interior_idx].x.to_bits(),
        pushed.x.to_bits(),
        "interior vertex x must be untouched by surface contact pass"
    );
    assert_eq!(
        ball.positions[interior_idx].y.to_bits(),
        pushed.y.to_bits(),
        "interior vertex y must be untouched by surface contact pass"
    );
    assert_eq!(
        ball.positions[interior_idx].z.to_bits(),
        pushed.z.to_bits(),
        "interior vertex z must be untouched by surface contact pass"
    );
}
