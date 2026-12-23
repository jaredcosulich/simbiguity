//! Shared geometric primitives (orb, cylinder, cone, torch stake) and re-exports
//! of [`crate::terrain`] and [`crate::foliage`] for the 3D firefly meadow.

use std::vec::Vec;

use simbiguity_math::float::sin_cos;
use simbiguity_render::Mesh;

pub use crate::foliage::{
    build_conifer_canopy_hi, build_conifer_canopy_lo, build_conifer_trunk, build_grass_instances,
    build_treeline_instances, pack_breeze_texels, BREEZE_GRID_H, BREEZE_GRID_W,
    FIREFLY_BLADES_PER_CLUMP, MEADOW_GRASS_TUFTS,
};
pub use crate::terrain::{
    build_stone_wall_mesh, build_stone_wall_texture, build_terrain_mesh, build_terrain_texture,
    is_on_mown_path, meadow_height,
};

#[inline(never)]
pub(crate) fn push_f32s(buf: &mut Vec<f32>, vals: &[f32]) {
    buf.extend_from_slice(vals);
}

#[inline(never)]
pub(crate) fn push_u32s(buf: &mut Vec<u32>, vals: &[u32]) {
    buf.extend_from_slice(vals);
}

/// Builds a compact unit sphere mesh (radius `1.0`) for fireflies, stars, moon, and torch flame.
pub fn build_orb_mesh(rings: usize, segments: usize) -> Mesh {
    let mut vertices = Vec::with_capacity((rings + 1) * (segments + 1) * 6);
    let mut indices = Vec::with_capacity(rings * segments * 6);
    for r in 0..=rings {
        let phi = core::f64::consts::PI * (r as f64) / (rings as f64);
        let (sp, cp) = sin_cos(phi);
        for s in 0..=segments {
            let theta = core::f64::consts::TAU * (s as f64) / (segments as f64);
            let (st, ct) = sin_cos(theta);
            let x = (sp * ct) as f32;
            let y = cp as f32;
            let z = (sp * st) as f32;
            push_f32s(&mut vertices, &[x, y, z, x, y, z]);
        }
    }
    let stride = (segments + 1) as u32;
    for r in 0..rings as u32 {
        for s in 0..segments as u32 {
            let a = r * stride + s;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            push_u32s(&mut indices, &[a, c, b, b, c, d]);
        }
    }
    Mesh {
        vertices,
        surface: Vec::new(),
        indices,
    }
}

/// Builds a compact vertical cylinder mesh grounded at `y = 0` with `height` and `radius`.
pub(crate) fn build_cylinder_mesh(radius: f64, height: f64, segments: usize) -> Mesh {
    let mut vertices = Vec::with_capacity((segments + 1) * 2 * 6);
    let mut surface = Vec::with_capacity((segments + 1) * 2 * 6);
    let mut indices = Vec::with_capacity(segments * 6);
    for s in 0..=segments {
        let a = core::f64::consts::TAU * (s as f64) / (segments as f64);
        let (sa, ca) = sin_cos(a);
        let x = (radius * ca) as f32;
        let z = (radius * sa) as f32;
        let nx = ca as f32;
        let nz = sa as f32;
        let u = s as f32 / segments as f32;
        push_f32s(&mut vertices, &[x, 0.0, z, nx, 0.0, nz]);
        push_f32s(&mut surface, &[u, 0.0, (-sa) as f32, 0.0, ca as f32, 1.0]);
        push_f32s(&mut vertices, &[x, height as f32, z, nx, 0.0, nz]);
        push_f32s(&mut surface, &[u, 1.0, (-sa) as f32, 0.0, ca as f32, 1.0]);
    }
    for s in 0..segments as u32 {
        let b0 = s * 2;
        let t0 = b0 + 1;
        let b1 = b0 + 2;
        let t1 = b0 + 3;
        push_u32s(&mut indices, &[b0, t0, b1, b1, t0, t1]);
    }
    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds a tapered cone mesh along +Y from `base_y` to `base_y + height`.
pub(crate) fn build_cone_mesh(radius: f64, height: f64, base_y: f64, segments: usize) -> Mesh {
    let mut vertices = Vec::with_capacity((segments + 2) * 6);
    let mut surface = Vec::with_capacity((segments + 2) * 6);
    let mut indices = Vec::with_capacity(segments * 3);

    let apex_id = 0u32;
    push_f32s(
        &mut vertices,
        &[0.0, (base_y + height) as f32, 0.0, 0.0, 1.0, 0.0],
    );
    push_f32s(&mut surface, &[0.5, 1.0, 1.0, 0.0, 0.0, 1.0]);

    let slope_len = (radius * radius + height * height).sqrt().max(1e-6);
    let ny = (radius / slope_len) as f32;
    let nr = (height / slope_len) as f32;

    for s in 0..=segments {
        let a = core::f64::consts::TAU * (s as f64) / (segments as f64);
        let (sa, ca) = sin_cos(a);
        let x = (radius * ca) as f32;
        let z = (radius * sa) as f32;
        push_f32s(
            &mut vertices,
            &[x, base_y as f32, z, (ca as f32) * nr, ny, (sa as f32) * nr],
        );
        push_f32s(
            &mut surface,
            &[
                s as f32 / segments as f32,
                0.0,
                (-sa) as f32,
                0.0,
                ca as f32,
                1.0,
            ],
        );
    }

    for s in 0..segments as u32 {
        let b0 = 1 + s;
        let b1 = 2 + s;
        push_u32s(&mut indices, &[apex_id, b1, b0]);
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds a wooden torch stake mesh grounded at `y = 0` rising to `1.25 m`.
pub fn build_torch_stake_mesh() -> Mesh {
    build_cylinder_mesh(0.045, 1.25, 6)
}
