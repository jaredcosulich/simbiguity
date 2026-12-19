//! Coastal sandy beach / sandbar spit geometry and shoreline alignment for
//! shallow-water coastal shoaling presets.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, exp, sin};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Mesh, NodeId, Scene};

use crate::ocean_buoy::make_catalog_mat;

/// Reference slope baked into the coastal beach mesh (`y = -z_rel * BEACH_REF_SLOPE`).
const BEACH_REF_SLOPE: f64 = 0.08;

/// Natural shoreline curvature offset along world X (metres), mirrored in
/// `water.frag` / `water.wgsl` so the curved sandy beach meets the water edge seamlessly.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn shore_curve(x: f64) -> f64 {
    3.2 * sin(x * 0.042) + 1.4 * cos(x * 0.095)
}

/// Evaluates the smooth coastal beach berm and sloping seabed elevation (metres)
/// at world `x` and shoreline-relative `z_off` (`z_off > 0` slopes seaward).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn beach_height(x: f64, z_off: f64) -> f64 {
    let base = if z_off >= 0.0 {
        -z_off * BEACH_REF_SLOPE
    } else {
        let dry = -z_off;
        let rise = dry * BEACH_REF_SLOPE;
        // Gentle coastal sandbar crest around 18 m inland, softening behind.
        let berm = 1.65 * (1.0 - exp(-rise / 1.65));
        let back_fade = (1.0 - ((dry - 22.0) / 26.0).clamp(0.0, 1.0)).powi(2);
        let dune = (0.18 * sin(x * 0.075 + 0.6) + 0.10 * cos(x * 0.16 - dry * 0.11))
            * (dry / 10.0).clamp(0.0, 1.0);
        (berm + dune) * (0.25 + 0.75 * back_fade) - (1.0 - back_fade) * 0.9
    };
    // Taper the sandy spit gently beneath the waves on -X so an oblique
    // coastal view frames beach -> turquoise cove -> open sapphire horizon.
    let spit_end = ((-x - 32.0) / 50.0).clamp(0.0, 1.0);
    let spit_drop = spit_end * spit_end * (3.0 - 2.0 * spit_end) * 4.5;
    base - spit_drop
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn push_beach_vertex(vertices: &mut Vec<f32>, x: f64, y: f64, z: f64, dy_dx: f64, dy_dz: f64) {
    let n = Vec3::new(-dy_dx, 1.0, -dy_dz)
        .normalize()
        .unwrap_or(Vec3::Y);
    vertices.extend_from_slice(&[
        x as f32, y as f32, z as f32, n.x as f32, n.y as f32, n.z as f32,
    ]);
}

/// Builds a gently curved coastal sandy spit / beach berm and sloping seabed
/// node (hidden via zero scale when `shore_slope == 0.0`).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn add_shore_beach_node(scene: &mut Scene) -> NodeId {
    const NX: usize = 64;
    const NZ: usize = 32;
    let x_half = 220.0_f64;
    let z_min = -44.0_f64;
    let z_max = 76.0_f64;
    let dx = (2.0 * x_half) / (NX as f64);
    let dz = (z_max - z_min) / (NZ as f64);
    let cols = NX + 1;
    let rows = NZ + 1;

    let mut heights = vec![0.0_f64; cols * rows];
    for iz in 0..rows {
        let z_off = z_min + (iz as f64) * dz;
        for ix in 0..cols {
            let x = -x_half + (ix as f64) * dx;
            heights[iz * cols + ix] = beach_height(x, z_off);
        }
    }

    let mut vertices = Vec::with_capacity(cols * rows * 6);
    for iz in 0..rows {
        let z_off = z_min + (iz as f64) * dz;
        let iz_m = iz.saturating_sub(1);
        let iz_p = (iz + 1).min(NZ);
        let span_z = ((iz_p - iz_m) as f64) * dz;
        for ix in 0..cols {
            let x = -x_half + (ix as f64) * dx;
            let ix_m = ix.saturating_sub(1);
            let ix_p = (ix + 1).min(NX);
            let span_x = ((ix_p - ix_m) as f64) * dx;
            let y = heights[iz * cols + ix];
            let dy_dx = (heights[iz * cols + ix_p] - heights[iz * cols + ix_m]) / span_x;
            let dy_dz = (heights[iz_p * cols + ix] - heights[iz_m * cols + ix]) / span_z;
            push_beach_vertex(&mut vertices, x, y, z_off - shore_curve(x), dy_dx, dy_dz);
        }
    }

    let mut indices = Vec::with_capacity(NX * NZ * 6);
    let stride = cols as u32;
    for iz in 0..NZ {
        for ix in 0..NX {
            let a = (iz as u32) * stride + (ix as u32);
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    let mesh = scene.add_mesh(Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    });
    let sand_mat = make_catalog_mat("sandstone", Some([0.84, 0.74, 0.56]), 0.88, 7);
    scene.add_node(mesh, Mat4::scale(Vec3::ZERO), sand_mat)
}

/// Updates the coastal beach node transform so it is hidden in open-sea presets
/// and aligned to `(shore_slope, shore_z)` in coastal shore presets.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn sync_shore_beach_node(
    scene: &mut Scene,
    beach_node: NodeId,
    shore_slope: f64,
    shore_z: f64,
) {
    if let Some(node) = scene.nodes.get_mut(beach_node.0) {
        if shore_slope > 0.0 {
            let y_scale = (shore_slope / BEACH_REF_SLOPE).clamp(0.15, 4.0);
            node.transform = Mat4::translation(Vec3::new(0.0, 0.0, shore_z))
                * Mat4::scale(Vec3::new(1.0, y_scale, 1.0));
        } else {
            node.transform = Mat4::scale(Vec3::ZERO);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies coastal shoreline curvature, berm/seabed height profile, mesh
    /// topology, and show/hide transform synchronization.
    #[test]
    fn shore_beach_profile_mesh_and_sync_behave_cleanly() {
        assert!((shore_curve(0.0) - 1.4).abs() < 1e-9);
        // Seaward z_off > 0 slopes underwater; inland z_off < 0 rises onto a low sandbar berm.
        assert!(beach_height(0.0, 20.0) < -1.0);
        assert!(beach_height(0.0, -15.0) > 0.5);
        // Negative-X spit tapers cleanly underwater so the cove opens to the horizon.
        assert!(beach_height(-100.0, -10.0) < beach_height(0.0, -10.0) - 3.0);

        let mut scene = Scene::new();
        let node = add_shore_beach_node(&mut scene);
        let mesh = &scene.meshes[0];
        assert_eq!(mesh.vertices.len(), 65 * 33 * 6);
        assert_eq!(mesh.indices.len(), 64 * 32 * 6);

        // Hidden by default (zero scale), visible and translated when slope > 0.
        assert_eq!(scene.nodes[node.0].transform, Mat4::scale(Vec3::ZERO));
        sync_shore_beach_node(&mut scene, node, 0.08, -9.5);
        let t = scene.nodes[node.0].transform;
        assert_ne!(t, Mat4::scale(Vec3::ZERO));
        sync_shore_beach_node(&mut scene, node, 0.0, -9.5);
        assert_eq!(scene.nodes[node.0].transform, Mat4::scale(Vec3::ZERO));
    }
}
