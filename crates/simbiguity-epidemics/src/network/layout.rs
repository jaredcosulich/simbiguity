//! Deterministic 2D/3D node layout and spring-repulsion relaxation for [`super::ContactNetwork`].

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;
use simbiguity_math::{float, Vec3};

use super::PersonId;

pub(crate) fn sunflower_positions(n: usize) -> Vec<Vec3> {
    let golden_angle = TAU * (1.0 - 1.0 / 1.618_033_988_749_895);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = 0.88 * float::sqrt((i as f64 + 0.5) / n as f64);
        let theta = i as f64 * golden_angle;
        let (s, c) = float::sin_cos(theta);
        out.push(Vec3::new(r * c, r * s, 0.0));
    }
    out
}

pub(crate) fn ring_positions(n: usize) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let theta = TAU * (i as f64) / (n as f64);
        let r = 0.85;
        let (s, c) = float::sin_cos(theta);
        out.push(Vec3::new(r * c, r * s, 0.0));
    }
    out
}

pub(crate) fn hub_radial_positions(adjacency: &[Vec<PersonId>]) -> Vec<Vec3> {
    let n = adjacency.len();
    let mut order: Vec<(usize, usize)> = adjacency
        .iter()
        .enumerate()
        .map(|(i, adj)| (adj.len(), i))
        .collect();
    order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let golden_angle = TAU * (1.0 - 1.0 / 1.618_033_988_749_895);
    let mut out = vec![Vec3::ZERO; n];
    for (rank, &(_, node_idx)) in order.iter().enumerate() {
        let r = 0.88 * float::sqrt((rank as f64 + 0.35) / n as f64);
        let theta = rank as f64 * golden_angle;
        let (s, c) = float::sin_cos(theta);
        out[node_idx] = Vec3::new(r * c, r * s, 0.0);
    }
    out
}

/// Runs a small deterministic spring-repulsion relaxation pass to improve
/// 2D node spacing for village visualization.
pub(crate) fn relax_layout(adjacency: &[Vec<PersonId>], positions: &mut [Vec3], iterations: usize) {
    let n = adjacency.len();
    if n < 2 {
        return;
    }
    let k = float::sqrt(2.8 / n as f64);
    let k_sq = k * k;
    let mut disp = vec![Vec3::ZERO; n];

    for iter in 0..iterations {
        disp.fill(Vec3::ZERO);
        for i in 0..n {
            for j in (i + 1)..n {
                let dx = positions[i].x - positions[j].x;
                let dy = positions[i].y - positions[j].y;
                let dist_sq = dx * dx + dy * dy + 1e-4;
                let force = (k_sq * 0.35) / dist_sq;
                let fx = dx * force;
                let fy = dy * force;
                disp[i].x += fx;
                disp[i].y += fy;
                disp[j].x -= fx;
                disp[j].y -= fy;
            }
        }
        for (u, adj) in adjacency.iter().enumerate() {
            for &v_id in adj {
                let v = v_id.index();
                if v <= u {
                    continue;
                }
                let dx = positions[v].x - positions[u].x;
                let dy = positions[v].y - positions[u].y;
                let dist = float::sqrt(dx * dx + dy * dy + 1e-6);
                let force = (dist * dist) / (k * 2.2);
                let fx = (dx / dist) * force;
                let fy = (dy / dist) * force;
                disp[u].x += fx;
                disp[u].y += fy;
                disp[v].x -= fx;
                disp[v].y -= fy;
            }
            let hub_pull = 0.04 + 0.008 * (adj.len() as f64).min(12.0);
            disp[u].x -= positions[u].x * hub_pull;
            disp[u].y -= positions[u].y * hub_pull;
        }

        let temp = 0.12 * (1.0 - iter as f64 / (iterations as f64 + 1.0));
        for i in 0..n {
            let mag = float::sqrt(disp[i].x * disp[i].x + disp[i].y * disp[i].y);
            if mag > 1e-9 {
                let step = mag.min(temp);
                positions[i].x += (disp[i].x / mag) * step;
                positions[i].y += (disp[i].y / mag) * step;
            }
        }
    }

    let mut max_coord = 1e-6f64;
    for p in positions.iter() {
        max_coord = max_coord.max(float::abs(p.x)).max(float::abs(p.y));
    }
    let scale = 0.90 / max_coord;
    for p in positions.iter_mut() {
        p.x *= scale;
        p.y *= scale;
        p.z = 0.0;
    }
}
