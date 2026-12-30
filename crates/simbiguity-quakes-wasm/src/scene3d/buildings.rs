//! Procedural building tower meshes and zero-allocation shear deformation.

use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

const BUILDING_TIERS: usize = 4;

fn building_face_footprint(hw: f64, hd: f64) -> [([f64; 2], [f64; 2]); 4] {
    [
        ([-hw, hd], [hw, hd]),
        ([hw, hd], [hw, -hd]),
        ([hw, -hd], [-hw, -hd]),
        ([-hw, -hd], [-hw, hd]),
    ]
}

/// Returns the render-space visual dimensions `(width, height, depth)` for a
/// building of `storeys` floors.
pub(crate) fn building_dims(storeys: u32) -> (f64, f64, f64) {
    if storeys <= 3 {
        (1.05, 0.75, 1.05)
    } else if storeys <= 10 {
        (1.18, 2.05, 1.18)
    } else {
        (1.32, 5.40, 1.32)
    }
}

/// Builds a subdivided rectangular building tower anchored at local `y = 0`
/// (top at `y = height`) with horizontal shear `(sway_x, sway_z)` linear in
/// height (first lateral mode shape).
pub(crate) fn build_building_mesh(w: f64, h: f64, d: f64, sway_x: f64, sway_z: f64) -> Mesh {
    let hw = w * 0.5;
    let hd = d * 0.5;
    let mut vertices = Vec::with_capacity((BUILDING_TIERS + 1) * 16 * 6 + 24);
    let mut surface = Vec::with_capacity((BUILDING_TIERS + 1) * 16 * 6 + 24);
    let mut indices = Vec::with_capacity(BUILDING_TIERS * 24 + 6);

    let footprint = building_face_footprint(hw, hd);
    let face_frames: [(Vec3, Vec3); 4] = [
        (Vec3::Z, Vec3::X),
        (Vec3::X, -Vec3::Z),
        (-Vec3::Z, -Vec3::X),
        (-Vec3::X, Vec3::Z),
    ];

    for (&(p0, p1), &(norm, tang)) in footprint.iter().zip(&face_frames) {
        let base = (vertices.len() / 6) as u32;
        for iy in 0..=BUILDING_TIERS {
            let frac = iy as f64 / BUILDING_TIERS as f64;
            let y = frac * h;
            let sx = sway_x * frac;
            let sz = sway_z * frac;
            for ix in 0..=1 {
                let u = ix as f32;
                let px = if ix == 0 { p0[0] } else { p1[0] } + sx;
                let pz = if ix == 0 { p0[1] } else { p1[1] } + sz;
                vertices.extend_from_slice(&[
                    px as f32,
                    y as f32,
                    pz as f32,
                    norm.x as f32,
                    norm.y as f32,
                    norm.z as f32,
                ]);
                surface.extend_from_slice(&[
                    u,
                    frac as f32,
                    tang.x as f32,
                    tang.y as f32,
                    tang.z as f32,
                    1.0,
                ]);
            }
        }
        for iy in 0..BUILDING_TIERS {
            let a = base + (iy * 2) as u32;
            let b = a + 1;
            let c = a + 2;
            let d_idx = a + 3;
            indices.extend_from_slice(&[a, b, d_idx, a, d_idx, c]);
        }
    }

    let base = (vertices.len() / 6) as u32;
    let roof_pts = [
        (-hw + sway_x, hd + sway_z, 0.0f32, 0.0f32),
        (hw + sway_x, hd + sway_z, 1.0, 0.0),
        (hw + sway_x, -hd + sway_z, 1.0, 1.0),
        (-hw + sway_x, -hd + sway_z, 0.0, 1.0),
    ];
    for &(px, pz, u, v) in &roof_pts {
        vertices.extend_from_slice(&[px as f32, h as f32, pz as f32, 0.0, 1.0, 0.0]);
        surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Updates an existing building mesh's vertex positions in place for a new
/// horizontal shear `(sway_x, sway_z)` with zero allocations, producing
/// bit-for-bit identical geometry to [`build_building_mesh`].
pub(crate) fn update_building_mesh_in_place(
    mesh: &mut Mesh,
    w: f64,
    h: f64,
    d: f64,
    sway_x: f64,
    sway_z: f64,
) {
    const EXPECTED_FLOATS: usize = (4 * (BUILDING_TIERS + 1) * 2 + 4) * 6;
    if mesh.vertices.len() != EXPECTED_FLOATS {
        *mesh = build_building_mesh(w, h, d, sway_x, sway_z);
        return;
    }

    let hw = w * 0.5;
    let hd = d * 0.5;
    let faces = building_face_footprint(hw, hd);

    let mut off = 0usize;
    for (p0, p1) in &faces {
        for iy in 0..=BUILDING_TIERS {
            let frac = iy as f64 / BUILDING_TIERS as f64;
            let sx = sway_x * frac;
            let sz = sway_z * frac;
            mesh.vertices[off] = (p0[0] + sx) as f32;
            mesh.vertices[off + 2] = (p0[1] + sz) as f32;
            off += 6;
            mesh.vertices[off] = (p1[0] + sx) as f32;
            mesh.vertices[off + 2] = (p1[1] + sz) as f32;
            off += 6;
        }
    }

    let roof_pts = [
        (-hw + sway_x, hd + sway_z),
        (hw + sway_x, hd + sway_z),
        (hw + sway_x, -hd + sway_z),
        (-hw + sway_x, -hd + sway_z),
    ];
    for &(px, pz) in &roof_pts {
        mesh.vertices[off] = px as f32;
        mesh.vertices[off + 2] = pz as f32;
        off += 6;
    }
}
