//! 3D folded HDR aurora curtain ribbon mesh builder with zero-allocation
//! in-place vertex updates.

use std::vec::Vec;

use simbiguity_aurora::{AuroraCurtainSim, CurtainRay};
use simbiguity_core::Simulation;
use simbiguity_math::{float, Vec3};
use simbiguity_render::Mesh;

/// Vertical subdivision rows along each 3D aurora curtain mesh.
const CURTAIN_ROWS: usize = 16;

/// Placement parameters for one 3D aurora curtain ribbon above the fjord.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CurtainPlacement {
    /// Horizontal world scale applied to `sim` ray `(x, z)`.
    pub xz_scale: f64,
    /// World Z centreline offset (negative = northern sky over the fjord).
    pub z_offset: f64,
    /// World X offset.
    pub x_offset: f64,
    /// World Y height of curtain bottom (`ALT_MIN_KM`).
    pub y_bottom: f64,
    /// World Y height of curtain top (`ALT_MAX_KM`).
    pub y_top: f64,
    /// Magnetic field-line inclination tilt (radians from vertical, ~11° at 68° N).
    pub dip_tilt_z: f64,
    /// When `true`, reverses ray indexing for distinct secondary fold parallax.
    pub mirror_arc: bool,
}

/// Builds the fixed double-sided triangle index buffer for a `cols × rows`
/// folded curtain ribbon.
#[inline]
pub(crate) fn fill_curtain_indices(indices: &mut Vec<u32>, cols: usize, rows: usize) {
    let side_verts = cols * rows;
    let expected_indices = (cols - 1) * (rows - 1) * 12;
    indices.clear();
    indices.reserve(expected_indices);
    for side in 0..2 {
        let offset = (side * side_verts) as u32;
        for ir in 0..(rows - 1) {
            for ic in 0..(cols - 1) {
                let a = offset + (ir * cols + ic) as u32;
                let b = a + 1;
                let c = a + cols as u32;
                let d = c + 1;
                if side == 0 {
                    indices.extend_from_slice(&[a, b, c, b, d, c]);
                } else {
                    indices.extend_from_slice(&[a, c, b, b, c, d]);
                }
            }
        }
    }
}

/// Projects live Kelvin-Helmholtz rays into flat `[x, z, arc_u]` triples in
/// `base_pos`, honoring `placement.mirror_arc`.
#[inline]
pub(crate) fn populate_curtain_base_positions(
    rays: &[CurtainRay],
    placement: CurtainPlacement,
    base_pos: &mut Vec<f64>,
) {
    let cols = rays.len();
    base_pos.clear();
    if base_pos.capacity() < cols * 3 {
        base_pos.reserve(cols * 3);
    }
    for i in 0..cols {
        let src_i = if placement.mirror_arc {
            cols - 1 - i
        } else {
            i
        };
        let r = &rays[src_i];
        let x = placement.x_offset + r.x * placement.xz_scale;
        let z = placement.z_offset + r.z * placement.xz_scale;
        base_pos.extend_from_slice(&[x, z, r.arc_u]);
    }
}

/// Overwrites `mesh.vertices` and `mesh.surface` in place for both ribbon
/// faces from pre-projected `base_pos` `[x, z, arc_u]` triples.
#[inline]
pub(crate) fn write_curtain_vertices(
    mesh: &mut Mesh,
    base_pos: &[f64],
    cols: usize,
    rows: usize,
    placement: CurtainPlacement,
) {
    let mut vert_chunks = mesh.vertices.chunks_exact_mut(6);
    let mut surf_chunks = mesh.surface.chunks_exact_mut(6);
    for side in 0..2 {
        let sign = if side == 0 { 1.0_f64 } else { -1.0_f64 };
        for ir in 0..rows {
            let v = (ir as f64) / ((rows - 1) as f64);
            let y = placement.y_bottom + v * (placement.y_top - placement.y_bottom);
            let dz_dip = v * (placement.y_top - placement.y_bottom) * placement.dip_tilt_z;
            let flare = 1.0 + 0.08 * v * v;

            for ic in 0..cols {
                let Some(cur) = base_pos.get(ic * 3..ic * 3 + 3) else {
                    break;
                };
                let li = ic.saturating_sub(1) * 3;
                let ri = (ic + 1).min(cols - 1) * 3;
                let (lx, lz) = base_pos
                    .get(li..li + 2)
                    .map_or((cur[0], cur[1]), |s| (s[0], s[1]));
                let (rx, rz) = base_pos
                    .get(ri..ri + 2)
                    .map_or((cur[0], cur[1]), |s| (s[0], s[1]));
                let (bx, bz, u) = (cur[0], cur[1], cur[2]);
                let tx = (rx - lx) * flare;
                let tz = (rz - lz) * flare;
                let tlen = float::sqrt(tx * tx + tz * tz).max(1e-6);
                let tang = Vec3::new(tx / tlen, 0.0, tz / tlen);
                let nx = (-tang.z) * sign;
                let nz = tang.x * sign;

                let px = bx * flare;
                let pz = bz + dz_dip;
                if let Some(vs) = vert_chunks.next() {
                    vs.copy_from_slice(&[
                        px as f32, y as f32, pz as f32, nx as f32, 0.0, nz as f32,
                    ]);
                }
                if let Some(ss) = surf_chunks.next() {
                    ss.copy_from_slice(&[
                        u as f32,
                        v as f32,
                        tang.x as f32,
                        0.0,
                        tang.z as f32,
                        sign as f32,
                    ]);
                }
            }
        }
    }
}

/// Overwrites `mesh`'s vertex and surface buffers in place from `sim`'s live
/// Kelvin-Helmholtz rays, keeping the fixed triangle index buffer untouched
/// when the ray count has not changed.
pub(crate) fn rebuild_curtain_mesh_into(
    mesh: &mut Mesh,
    sim: &AuroraCurtainSim,
    placement: CurtainPlacement,
    base_pos: &mut Vec<f64>,
) {
    let rays = &sim.state().rays;
    let cols = rays.len();
    let rows = CURTAIN_ROWS;
    if cols < 2 {
        mesh.vertices.clear();
        mesh.surface.clear();
        mesh.indices.clear();
        return;
    }

    let side_verts = cols * rows;
    let expected_floats = side_verts * 2 * 6;
    let expected_indices = (cols - 1) * (rows - 1) * 12;

    if mesh.vertices.len() != expected_floats {
        mesh.vertices.resize(expected_floats, 0.0);
    }
    if mesh.surface.len() != expected_floats {
        mesh.surface.resize(expected_floats, 0.0);
    }
    if mesh.indices.len() != expected_indices {
        fill_curtain_indices(&mut mesh.indices, cols, rows);
    }

    populate_curtain_base_positions(rays, placement, base_pos);
    write_curtain_vertices(mesh, base_pos.as_slice(), cols, rows, placement);
}

/// Builds a double-sided 3D folded curtain ribbon mesh from `AuroraCurtainSim`'s
/// live Kelvin-Helmholtz rays, tilted along Earth's high-latitude magnetic dip
/// angle (~79° inclination) so rays stream convincingly along field lines.
#[cfg(test)]
pub(crate) fn build_curtain_mesh(sim: &AuroraCurtainSim, placement: CurtainPlacement) -> Mesh {
    let mut mesh = Mesh::default();
    let mut base_pos = Vec::with_capacity(sim.state().rays.len() * 3);
    rebuild_curtain_mesh_into(&mut mesh, sim, placement, &mut base_pos);
    mesh
}

#[cfg(test)]
mod tests {
    use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim};
    use simbiguity_core::{Seconds, Simulation};

    use super::*;

    fn sample_placement(mirror_arc: bool) -> CurtainPlacement {
        CurtainPlacement {
            xz_scale: 0.65,
            z_offset: -26.0,
            x_offset: 2.0,
            y_bottom: 14.0,
            y_top: 38.0,
            dip_tilt_z: -0.19,
            mirror_arc,
        }
    }

    fn test_sim() -> AuroraCurtainSim {
        let mut sim = AuroraCurtainSim::new(AuroraConfig {
            ray_count: 24,
            kp_index: 3.0,
            electron_energy_kev: 2.5,
            shear_rate: 1.2,
            span: 112.0,
            seed: 7,
        })
        .expect("valid aurora config");
        sim.step(Seconds(0.2));
        sim
    }

    /// `fill_curtain_indices` emits two opposite-winding faces with every
    /// triangle index strictly inside the `2 * cols * rows` vertex range.
    #[test]
    fn fill_curtain_indices_emits_double_sided_in_bounds_triangles() {
        let mut indices = Vec::new();
        fill_curtain_indices(&mut indices, 4, 3);
        assert_eq!(indices.len(), 3 * 2 * 12);
        let max_v = (4 * 3 * 2) as u32;
        assert!(indices.iter().all(|&i| i < max_v));
        // Front face starts [0, 1, 4]; back face starts with reversed winding [12, 16, 13].
        assert_eq!(&indices[0..3], &[0, 1, 4]);
        let half = indices.len() / 2;
        assert_eq!(&indices[half..half + 3], &[12, 16, 13]);
    }

    /// `populate_curtain_base_positions` scales and offsets ray coordinates
    /// and reverses ordering cleanly when `mirror_arc` is enabled.
    #[test]
    fn populate_curtain_base_positions_respects_mirror_arc() {
        let sim = test_sim();
        let rays = &sim.state().rays;
        let mut normal = Vec::new();
        let mut mirrored = Vec::new();
        populate_curtain_base_positions(rays, sample_placement(false), &mut normal);
        populate_curtain_base_positions(rays, sample_placement(true), &mut mirrored);

        assert_eq!(normal.len(), rays.len() * 3);
        assert_eq!(mirrored.len(), rays.len() * 3);
        assert_eq!(&normal[0..3], &mirrored[mirrored.len() - 3..]);
        assert_eq!(&normal[normal.len() - 3..], &mirrored[0..3]);
    }

    /// `rebuild_curtain_mesh_into` overwrites buffers in place without
    /// reallocating and matches a fresh `build_curtain_mesh` bit-for-bit.
    #[test]
    fn rebuild_curtain_mesh_into_matches_fresh_build_bit_for_bit() {
        let mut sim = test_sim();
        let placement = sample_placement(false);
        let mut mesh = build_curtain_mesh(&sim, placement);
        let verts_ptr = mesh.vertices.as_ptr();
        let idx_ptr = mesh.indices.as_ptr();
        let mut scratch = Vec::with_capacity(sim.state().rays.len() * 3);

        sim.step(Seconds(0.16));
        rebuild_curtain_mesh_into(&mut mesh, &sim, placement, &mut scratch);
        let fresh = build_curtain_mesh(&sim, placement);

        assert_eq!(mesh.vertices.as_ptr(), verts_ptr);
        assert_eq!(mesh.indices.as_ptr(), idx_ptr);
        assert_eq!(mesh.vertices, fresh.vertices);
        assert_eq!(mesh.surface, fresh.surface);
        assert_eq!(mesh.indices, fresh.indices);
    }
}
