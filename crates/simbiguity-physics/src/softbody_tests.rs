//! Unit and acceptance tests for volumetric soft bodies (`crate::softbody`):
//! Euler-Bernoulli cantilever deflection, uniaxial Young's modulus recovery,
//! near-incompressible rubber volume conservation, copper plastic permanent
//! strain, sub-yield elastic recovery, bit-exact determinism, frame cost,
//! graph colouring, Jacobi eigensolver, and world/rigid-body contacts.

extern crate std;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::{SurfaceEmbedding, TetMesh, TriMesh};
use simbiguity_math::vec::Vec3;

use crate::cloth_collider::Collider;
use crate::constraints::Ground;
use crate::error::PhysicsError;
use crate::mesh_collider::MeshCollider;
use crate::rigid::RigidBody;
use crate::softbody::{graph_color_tets, symmetric_eigen_3x3, Mat3, SoftBody, SoftBodyMaterial};
use crate::solver::StaticBody;
use crate::world::World;

const DT: f64 = 1.0 / 60.0;

/// Cantilever beam (`L = 0.2 m`, `10 mm × 10 mm` square cross-section,
/// `E = 1 MPa`, tip load `F = 1 mN`): Euler-Bernoulli predicts
/// `δ = F L³ / (3 E I) = 3.2 mm`. Solved with isotropic cubic cells
/// (`40 × 2 × 2`) to avoid P1 shear locking, settled tip deflection must
/// match 3.2 mm within ±5%.
#[test]
fn cantilever_tip_deflection() {
    let length = 0.2;
    let width = 0.01;
    let half = Vec3::new(length * 0.5, width * 0.5, width * 0.5);
    // Fine axial subdivision (nx=100, dx=2mm = h/5) suppresses P1 linear-tet
    // parasitic shear locking (~(dx/h)² ≈ 4%) while ny=2, nz=1 keeps 1,000 tets.
    let mesh = TetMesh::box_grid(half, 100, 2, 1).unwrap();

    // ν = 0 matches 1D Euler-Bernoulli beam theory without anticlastic stiffening.
    // Critically damped (2 ω₁ ≈ 16 s⁻¹) settles from rest to 99.7% in 1.0 s.
    let e_mod = 1.0e6;
    let mat = SoftBodyMaterial::new(1000.0, e_mod, 0.0, 0.05, None).unwrap();
    let mut beam = SoftBody::new(mesh, mat).unwrap();
    // Substep at the 2 mm acoustic CFL (dt_cfl ≈ 6.3e-5 s) so Gauss-Seidel
    // converges the full bending mode accurately.
    beam.substeps = 260;
    beam.iterations = 2;
    beam.damping = 16.0;

    let mut tip_indices = Vec::new();
    for i in 0..beam.rest_positions.len() {
        let p = beam.rest_positions[i];
        if p.x <= -half.x + 1e-9 {
            beam.pin(i).unwrap();
        } else if p.x >= half.x - 1e-9 {
            tip_indices.push(i);
        }
    }

    // Distribute F = 1 mN downward across the free-end face with exact bilinear
    // nodal tributary weights (interior Y nodes carry 2× the edge Y nodes).
    let f_total = 1.0e-3;
    let mut weights = Vec::with_capacity(tip_indices.len());
    for &i in &tip_indices {
        let p = beam.rest_positions[i];
        let on_y_edge = (p.y.abs() - half.y).abs() < 1e-9;
        let w = if on_y_edge { 1.0 } else { 2.0 };
        weights.push(w);
    }
    let w_sum: f64 = weights.iter().sum();
    for (&i, &w) in tip_indices.iter().zip(&weights) {
        beam.set_external_force(i, Vec3::new(0.0, -f_total * (w / w_sum), 0.0))
            .unwrap();
    }

    // Settle from rest for 1.0 second (ω₁ ≈ 8 rad/s, critically damped).
    for _ in 0..60 {
        beam.step(DT, Vec3::ZERO).unwrap();
    }

    let tip_mean_y: f64 = tip_indices
        .iter()
        .map(|&i| beam.positions[i].y)
        .sum::<f64>()
        / tip_indices.len() as f64;
    let deflection_mm = -tip_mean_y * 1000.0;
    let i_moment = width.powi(4) / 12.0;
    let formula_mm = (f_total * length.powi(3) / (3.0 * e_mod * i_moment)) * 1000.0;
    let expected_mm = 3.2;
    assert!((formula_mm - expected_mm).abs() < 1e-6);
    let rel_err = (deflection_mm - expected_mm).abs() / expected_mm;
    assert!(
        rel_err <= 0.05,
        "cantilever deflection = {deflection_mm:.4} mm, expected {expected_mm:.4} mm (rel_err = {:.2}%)",
        rel_err * 100.0
    );
}

/// Uniaxial tension on a slender bar recovers the input Young's modulus `E`
/// (`E_measured / E_input = 1.0 ± 3%`).
#[test]
fn uniaxial_stretch_recovers_youngs_modulus() {
    let length = 0.2;
    let side = 0.02;
    let area = side * side;
    let half = Vec3::new(length * 0.5, side * 0.5, side * 0.5);
    let mesh = TetMesh::box_grid(half, 10, 1, 1).unwrap();

    let e_input = 1.0e6;
    let mat = SoftBodyMaterial::new(1000.0, e_input, 0.30, 0.05, None).unwrap();
    let mut bar = SoftBody::new(mesh, mat).unwrap();
    bar.substeps = 64;
    bar.iterations = 4;
    bar.damping = 60.0;

    // Target small strain ε = 0.005 so linear elasticity holds to ~0.5%.
    let target_strain = 0.005;
    let total_force = e_input * target_strain * area;

    let mut end_indices = Vec::new();
    for i in 0..bar.rest_positions.len() {
        let p = bar.rest_positions[i];
        if p.x <= -half.x + 1e-9 {
            bar.pin(i).unwrap();
        } else if p.x >= half.x - 1e-9 {
            end_indices.push(i);
        }
    }
    assert_eq!(end_indices.len(), 4);
    for &i in &end_indices {
        bar.set_external_force(i, Vec3::new(total_force / 4.0, 0.0, 0.0))
            .unwrap();
    }

    for _ in 0..180 {
        bar.step(DT, Vec3::ZERO).unwrap();
    }

    // Measure axial strain over the middle gauge section (away from the clamped end).
    let x_a_rest = -half.x + 0.3 * length;
    let x_b_rest = -half.x + 0.9 * length;
    let mean_x_at = |x_target: f64| -> f64 {
        let mut sum = 0.0;
        let mut n = 0usize;
        for (p, r) in bar.positions.iter().zip(&bar.rest_positions) {
            if (r.x - x_target).abs() < 1e-6 {
                sum += p.x;
                n += 1;
            }
        }
        sum / n as f64
    };
    let gauge_rest = x_b_rest - x_a_rest;
    let gauge_now = mean_x_at(x_b_rest) - mean_x_at(x_a_rest);
    let strain = (gauge_now - gauge_rest) / gauge_rest;
    let stress = total_force / area;
    let e_measured = stress / strain;
    let ratio = e_measured / e_input;
    assert!(
        (ratio - 1.0).abs() <= 0.03,
        "E_measured / E_input = {ratio:.4} (expected 1.0 ± 0.03)"
    );
}

/// Near-incompressible rubber (`ν = 0.49`) compressed by 20% between two
/// frictionless plates must preserve its volume within ≤ 1%.
#[test]
fn rubber_volume_preserved_when_squashed() {
    let half = Vec3::new(0.05, 0.05, 0.05);
    let mesh = TetMesh::box_grid(half, 2, 2, 2).unwrap();
    let mut mat = SoftBodyMaterial::new(1100.0, 200_000.0, 0.49, 0.05, None).unwrap();
    mat.friction = 0.0;

    let mut block = SoftBody::new(mesh, mat).unwrap();
    block.substeps = 64;
    block.iterations = 8;
    block.damping = 20.0;
    block.thickness = 0.0;

    let rest_h = half.y * 2.0;
    let rest_v = block.rest_volume();
    // Ramp top platen smoothly down by 20% of rest height (from +0.05 to +0.03),
    // then hold stationary so the interior relaxes to hydrostatic equilibrium.
    let steps = 90;
    for s in 0..steps {
        let frac = ((s + 1) as f64 / 45.0).min(1.0);
        let top_y = half.y - 0.20 * rest_h * frac;
        block.colliders = vec![
            Collider::Plane {
                normal: Vec3::Y,
                offset: -half.y,
            },
            Collider::Plane {
                normal: -Vec3::Y,
                offset: -top_y,
            },
        ];
        block.step(DT, Vec3::ZERO).unwrap();
    }

    let min_y = block
        .positions
        .iter()
        .map(|p| p.y)
        .fold(f64::INFINITY, f64::min);
    let max_y = block
        .positions
        .iter()
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    let compression = (rest_h - (max_y - min_y)) / rest_h;
    assert!(
        (compression - 0.20).abs() <= 0.02,
        "expected ~20% compression, got {:.2}%",
        compression * 100.0
    );

    let vol_err = (block.current_volume() - rest_v).abs() / rest_v;
    assert!(
        vol_err <= 0.01,
        "volume drift {:.3}% exceeded 1% limit",
        vol_err * 100.0
    );
}

/// Catalog copper (`E = 117 GPa`, `σ_y = 70 MPa`, `ε_y = 5.983e-4`) stretched
/// uniaxially to `2 σ_y / E` and released must retain a permanent axial strain
/// of `σ_y / E = 5.98e-4 ± 5%`.
#[test]
fn copper_permanent_strain_after_yield() {
    let mat = SoftBodyMaterial::from_catalog("copper").unwrap();
    let e_mod = mat.youngs_modulus;
    let sigma_y = mat.yield_strength.unwrap();
    let eps_y = sigma_y / e_mod;
    assert!((eps_y - 5.9829e-4).abs() < 1e-6);

    // Single cube (5 tets) stretched uniaxially along X while lateral (Y, Z)
    // faces contract freely so the stress state is purely uniaxial (σ_y = σ_z = 0).
    let mut mat = mat;
    mat.friction = 0.0;
    let half = Vec3::new(0.05, 0.05, 0.05);
    let rest_len = half.x * 2.0;
    let mesh = TetMesh::box_grid(half, 1, 1, 1).unwrap();
    let mut bar = SoftBody::new(mesh, mat).unwrap();
    bar.substeps = 1;
    bar.iterations = 4;
    bar.damping = 0.0;

    let left: Vec<usize> = bar
        .rest_positions
        .iter()
        .enumerate()
        .filter(|(_, p)| p.x < 0.0)
        .map(|(i, _)| i)
        .collect();
    let right: Vec<usize> = bar
        .rest_positions
        .iter()
        .enumerate()
        .filter(|(_, p)| p.x > 0.0)
        .map(|(i, _)| i)
        .collect();

    // Impose axial strain ε_x = 2 ε_y while letting Y and Z relax freely to zero
    // lateral stress at copper's acoustic timescale (c ≈ 3600 m/s, dx = 0.1 m → dt ≈ 5e-6 s).
    let eps_load = 2.0 * eps_y;
    let x_right = -half.x + rest_len * (1.0 + eps_load);
    let dt_micro = 5.0e-6;
    for _ in 0..400 {
        for &i in &left {
            bar.positions[i].x = -half.x;
            bar.velocities[i].x = 0.0;
        }
        for &i in &right {
            bar.positions[i].x = x_right;
            bar.velocities[i].x = 0.0;
        }
        bar.step(dt_micro, Vec3::ZERO).unwrap();
        for v in &mut bar.velocities {
            *v = *v * 0.85;
        }
    }

    // Unload completely (no axial constraints) and let elastic strain spring back.
    for _ in 0..400 {
        bar.step(dt_micro, Vec3::ZERO).unwrap();
        for v in &mut bar.velocities {
            *v = *v * 0.85;
        }
    }

    let mean_x =
        |ids: &[usize]| ids.iter().map(|&i| bar.positions[i].x).sum::<f64>() / ids.len() as f64;
    let final_len = mean_x(&right) - mean_x(&left);
    let perm_strain = (final_len - rest_len) / rest_len;

    let expected = 5.98e-4;
    let rel_err = (perm_strain - expected).abs() / expected;
    assert!(
        rel_err <= 0.05,
        "permanent strain = {perm_strain:.6e}, expected {expected:.6e} (rel_err = {:.2}%)",
        rel_err * 100.0
    );
}

/// Loading copper to half its yield strain (`0.5 σ_y / E`) and unloading must
/// trigger zero plastic flow and return every vertex to rest within `≤ 1e-6 m`.
#[test]
fn below_yield_returns_to_rest() {
    let mat = SoftBodyMaterial::from_catalog("copper").unwrap();
    let eps_y = mat.yield_strength.unwrap() / mat.youngs_modulus;

    let half = Vec3::new(0.05, 0.02, 0.02);
    let rest_len = half.x * 2.0;
    let mesh = TetMesh::box_grid(half, 2, 1, 1).unwrap();
    let mut bar = SoftBody::new(mesh, mat).unwrap();
    bar.substeps = 12;
    bar.iterations = 4;
    bar.damping = 40.0;

    let left: Vec<usize> = bar
        .rest_positions
        .iter()
        .enumerate()
        .filter(|(_, p)| p.x <= -half.x + 1e-9)
        .map(|(i, _)| i)
        .collect();
    let right: Vec<usize> = bar
        .rest_positions
        .iter()
        .enumerate()
        .filter(|(_, p)| p.x >= half.x - 1e-9)
        .map(|(i, _)| i)
        .collect();

    // Pin left face permanently so the unloaded bar has no rigid-body drift.
    for &i in &left {
        bar.pin(i).unwrap();
    }
    // Stretch right face to 0.5 * ε_y (strictly below yield).
    for &i in &right {
        let r = bar.rest_positions[i];
        bar.pin_to(i, Vec3::new(r.x + rest_len * 0.5 * eps_y, r.y, r.z))
            .unwrap();
    }
    for _ in 0..30 {
        bar.step(DT * 0.1, Vec3::ZERO).unwrap();
    }
    assert_eq!(
        bar.max_plastic_strain(),
        0.0,
        "sub-yield loading must not cause plastic flow"
    );

    // Unpin right face and let the bar spring back to rest.
    for &i in &right {
        bar.unpin(i).unwrap();
    }
    for _ in 0..150 {
        bar.step(DT * 0.1, Vec3::ZERO).unwrap();
    }

    let max_drift = bar
        .positions
        .iter()
        .zip(&bar.rest_positions)
        .map(|(p, r)| (*p - *r).length())
        .fold(0.0_f64, f64::max);
    assert!(
        max_drift <= 1e-6,
        "max vertex drift after unloading = {max_drift:.3e} m (limit 1e-6 m)"
    );
}

/// Two independent soft-body runs with identical initial conditions produce
/// bit-for-bit identical 64-bit state hashes (0 diff). Native-vs-WASM
/// bit-identity is additionally verified against the compiled WASM module in
/// `site/demos/softbodies/softbodies.test.js`.
#[test]
fn softbody_deterministic() {
    let run_once = || -> u64 {
        let mesh = TetMesh::sphere(0.15, 2).unwrap();
        let mat = SoftBodyMaterial::new(1100.0, 140_000.0, 0.49, 0.04, None).unwrap();
        let mut ball = SoftBody::new(mesh, mat).unwrap();
        ball.translate(Vec3::new(0.0, 0.5, 0.0));
        ball.colliders.push(Collider::Plane {
            normal: Vec3::Y,
            offset: 0.0,
        });
        for _ in 0..40 {
            ball.step(DT, Vec3::new(0.0, -9.81, 0.0)).unwrap();
        }
        ball.state_hash()
    };

    let h1 = run_once();
    let h2 = run_once();
    assert_eq!(h1 ^ h2, 0, "state hashes diverged: {h1:#x} vs {h2:#x}");
}

/// Advisory frame-cost regression check: stepping a 1,080-tet rubber ball
/// verifies finite physical motion and stays within a machine-independent
/// same-run ratio against the reference work loop (replacing the previous
/// fixed 4.0 ms release budget).
#[test]
#[ignore = "same_run_ratio"]
fn rubber_ball_1000_tets_frame_cost() {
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

    // Warm up one frame, then compare 5 frames against a same-run reference loop.
    ball.step(DT, Vec3::new(0.0, -9.81, 0.0)).unwrap();
    const REF_ITERS: u32 = 3_000_000;
    const MAX_RATIO: f64 = 5.0;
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
    assert!(ball.centroid().y.is_finite());
    assert!(ball.current_volume() > 0.0);
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "rubber_ball_1000_tets_frame_cost",
    ) {
        panic!("{msg}");
    }
}

/// `SoftBodyMaterial` checks all physical bounds and loads catalog entries
/// (including ductile yield strength and non-plastic rubber).
#[test]
fn material_validation_and_catalog_loading() {
    assert_eq!(
        SoftBodyMaterial::new(0.0, 1e6, 0.3, 0.01, None),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        SoftBodyMaterial::new(1000.0, -1.0, 0.3, 0.01, None),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        SoftBodyMaterial::new(1000.0, 1e6, 0.5, 0.01, None),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        SoftBodyMaterial::new(1000.0, 1e6, 0.3, -0.1, None),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        SoftBodyMaterial::new(1000.0, 1e6, 0.3, 0.01, Some(0.0)),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        SoftBodyMaterial::from_catalog("unobtainium"),
        Err(PhysicsError::UnknownMaterial)
    );

    let copper_catalog = simbiguity_materials::find("copper").unwrap();
    let copper_direct = SoftBodyMaterial::from_material(copper_catalog).unwrap();
    let copper = SoftBodyMaterial::from_catalog("copper").unwrap();
    assert_eq!(copper_direct, copper);
    assert_eq!(copper.yield_strength, Some(70.0e6));
    assert!(copper.mu() > 0.0);
    assert!(copper.lambda() > 0.0);
    assert!((copper.lambda_stable() - (copper.lambda() + copper.mu())).abs() < 1e-6);
    assert!(copper.gamma() > 1.0);

    let rubber = SoftBodyMaterial::from_catalog("rubber").unwrap();
    assert_eq!(rubber.yield_strength, None);

    let alu = SoftBodyMaterial::from_catalog("aluminium").unwrap();
    assert_eq!(alu.yield_strength, Some(95.0e6));

    let lead = SoftBodyMaterial::from_catalog("lead").unwrap();
    assert_eq!(lead.yield_strength, Some(12.0e6));
}

/// Graph colouring assigns every tetrahedron to exactly one batch and ensures
/// no two tetrahedra inside the same colour batch share a vertex.
#[test]
fn graph_coloring_separates_adjacent_tets() {
    let mesh = TetMesh::box_grid(Vec3::new(0.1, 0.1, 0.1), 2, 2, 2).unwrap();
    let (order, offsets) = graph_color_tets(mesh.vertices.len(), &mesh.tets);
    assert_eq!(order.len(), mesh.tets.len());
    assert_eq!(*offsets.first().unwrap(), 0);
    assert_eq!(*offsets.last().unwrap(), mesh.tets.len());

    let mut seen_tets = vec![false; mesh.tets.len()];
    for w in offsets.windows(2) {
        let mut batch_verts = vec![false; mesh.vertices.len()];
        for &ti in &order[w[0]..w[1]] {
            assert!(!seen_tets[ti], "tet {ti} duplicated across batches");
            seen_tets[ti] = true;
            for &vi in &mesh.tets[ti] {
                assert!(
                    !batch_verts[vi as usize],
                    "vertex {vi} shared inside one colour batch"
                );
                batch_verts[vi as usize] = true;
            }
        }
    }
    assert!(seen_tets.into_iter().all(|b| b));
}

/// Cyclic Jacobi eigensolver reconstructs symmetric 3×3 matrices `S = V D Vᵀ`
/// with orthonormal eigenvectors.
#[test]
fn symmetric_eigen_reconstructs_matrix() {
    let s = [4.0, 3.0, 2.0, 1.2, -0.7, 0.5];
    let (eigs, v) = symmetric_eigen_3x3(s);
    // Vᵀ V = I
    let vt_v = v.transpose_self_mul();
    assert!((vt_v[0] - 1.0).abs() < 1e-12);
    assert!((vt_v[1] - 1.0).abs() < 1e-12);
    assert!((vt_v[2] - 1.0).abs() < 1e-12);
    assert!(vt_v[3].abs() < 1e-12);
    assert!(vt_v[4].abs() < 1e-12);
    assert!(vt_v[5].abs() < 1e-12);

    // Reconstruct V * diag(eigs) * Vᵀ
    let vd = Mat3::from_cols(v.c0 * eigs[0], v.c1 * eigs[1], v.c2 * eigs[2]);
    let rec = Mat3::from_cols(
        vd.c0 * v.c0.x + vd.c1 * v.c1.x + vd.c2 * v.c2.x,
        vd.c0 * v.c0.y + vd.c1 * v.c1.y + vd.c2 * v.c2.y,
        vd.c0 * v.c0.z + vd.c1 * v.c1.z + vd.c2 * v.c2.z,
    );
    assert!((rec.c0.x - s[0]).abs() < 1e-12);
    assert!((rec.c1.y - s[1]).abs() < 1e-12);
    assert!((rec.c2.z - s[2]).abs() < 1e-12);
    assert!((rec.c0.y - s[3]).abs() < 1e-12);
    assert!((rec.c0.z - s[4]).abs() < 1e-12);
    assert!((rec.c1.z - s[5]).abs() < 1e-12);
}

/// World integration: a soft body collides with ground, a static `MeshCollider`
/// ramp, and a dynamic `RigidBody`, contributes to `World::energy()`, and
/// supports embedded render meshes and plasticity reset.
#[test]
fn world_contacts_energy_and_surface_embedding() {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.2,
        friction: 0.5,
    });

    // Static triangle mesh floor patch at y = 0.05.
    let mut floor_tri = TriMesh::plane(2.0, 2.0);
    for p in &mut floor_tri.positions {
        p.y += 0.05;
    }
    world
        .statics
        .push(StaticBody::new(MeshCollider::new(floor_tri).unwrap()));

    // Dynamic rigid box resting on the floor, struck by a falling soft body.
    let rb =
        RigidBody::new_box(0.5, Vec3::new(0.08, 0.08, 0.08), Vec3::new(0.0, 0.14, 0.0)).unwrap();
    world.bodies.push(rb);

    let mesh = TetMesh::box_grid(Vec3::new(0.06, 0.06, 0.06), 2, 2, 2).unwrap();
    let render_mesh = TriMesh::cuboid(Vec3::new(0.12, 0.12, 0.12));
    let emb = SurfaceEmbedding::embed(&render_mesh, &mesh).unwrap();
    let mat = SoftBodyMaterial::new(1100.0, 120_000.0, 0.45, 0.05, None).unwrap();
    let mut sb = SoftBody::new(mesh, mat).unwrap();
    sb.attach_surface(emb);
    sb.translate(Vec3::new(0.0, 0.36, 0.0));
    sb.set_velocity(Vec3::new(0.0, -1.0, 0.0));
    assert!(sb.color_batch_count() >= 1);
    assert!(sb.mass() > 0.0);

    // Invalid step and out-of-bounds checks.
    assert_eq!(sb.step(0.0, Vec3::ZERO), Err(PhysicsError::InvalidTimeStep));
    assert_eq!(sb.pin(9999), Err(PhysicsError::IndexOutOfBounds));
    assert_eq!(sb.unpin(9999), Err(PhysicsError::IndexOutOfBounds));
    assert_eq!(
        sb.set_external_force(9999, Vec3::ZERO),
        Err(PhysicsError::IndexOutOfBounds)
    );

    let mut vbuf = Vec::new();
    sb.write_vertices(&mut vbuf);
    assert_eq!(vbuf.len(), render_mesh.positions.len() * 6);
    assert_eq!(sb.render_triangles().len(), render_mesh.triangle_count());

    // Direct step_in_world call exercises ground, static mesh, and rigid body contacts.
    sb.step_in_world(
        DT,
        Vec3::new(0.0, -9.81, 0.0),
        world.ground.as_ref(),
        &world.statics,
        &mut world.bodies,
    )
    .unwrap();

    let idx = world.add_soft_body(sb);
    assert_eq!(idx, 0);
    let e0 = world.compute_energy();
    assert!(e0.kinetic > 0.0);

    for _ in 0..30 {
        world.step(DT).unwrap();
    }
    let sb_ref = &mut world.soft_bodies[0];
    assert!(sb_ref.centroid().y > 0.0);
    sb_ref.clear_external_forces();
    sb_ref.reset_plasticity();
    assert_eq!(sb_ref.max_plastic_strain(), 0.0);
}
