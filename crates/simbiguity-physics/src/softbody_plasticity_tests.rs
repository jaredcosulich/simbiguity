//! Von Mises plastic yield and sub-yield elastic recovery acceptance tests for
//! [`crate::softbody::SoftBody`].

extern crate std;

use alloc::vec::Vec;

use simbiguity_geometry::TetMesh;
use simbiguity_math::vec::Vec3;

use crate::softbody::{SoftBody, SoftBodyMaterial};

const DT: f64 = 1.0 / 60.0;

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
