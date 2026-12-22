//! 3D alpine terrain + glacier heightfield mesh builder for
//! `simbiguity-glaciers-wasm`.

use std::vec::Vec;

use simbiguity_glaciers::Glacier;
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::presets::{world_to_render, CELL_SIZE_M, GRID_N};

/// Builds the PBR heightfield mesh (`bed + ice thickness`, or bare carved
/// `bed` when `hide_ice` is true) with outward normals and `[0, 1]^2` UVs.
#[allow(dead_code)]
pub(crate) fn build_glacier_mesh(glacier: &Glacier, hide_ice: bool) -> Mesh {
    let n = GRID_N;
    let bed = glacier.bed();
    let thick = glacier.thickness();

    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let idx = iz * n + ix;
        let h = if hide_ice { 0.0 } else { thick[idx] * 1.15 };
        world_to_render(Vec3::new(wx, bed[idx] + h, wz))
    };

    for iz in 0..n {
        for ix in 0..n {
            let p = sample_pos(ix, iz);
            let pl = sample_pos(ix.saturating_sub(1), iz);
            let pr = sample_pos((ix + 1).min(n - 1), iz);
            let pb = sample_pos(ix, iz.saturating_sub(1));
            let pf = sample_pos(ix, (iz + 1).min(n - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = ix as f32 / (n - 1) as f32;
            let v = iz as f32 / (n - 1) as f32;
            let tang = tx.normalize().unwrap_or(Vec3::X);
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}
