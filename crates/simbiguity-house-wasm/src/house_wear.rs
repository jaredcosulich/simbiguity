//! Floor wear tessellation and multi-room lived-in wear bake for the house scene.

use simbiguity_geometry::Aabb as GeoAabb;
use simbiguity_math::Vec3;
use simbiguity_render::wear::{bake_wear_geometry, WearGeometry, WearInputs};
use simbiguity_render::{LivedIn, Mesh, Scene};

use crate::house_scene::{COLUMNS, HEIGHT, ROOM, ROWS};

/// Builds a unit `1 × 1 × 1` floor slab mesh whose top face (`y = +0.5`,
/// normal `+Y`) is subdivided into a `cells × cells` grid so per-vertex wear
/// captures door-to-door walking lanes and corner dust across each house room.
pub(crate) fn build_wear_floor_mesh(cells: usize) -> Mesh {
    let n = cells.max(1);
    let cols = n + 1;
    let inv = 1.0 / (n as f32);
    let mut vertices = Vec::with_capacity(cols * cols * 6);
    let mut surface = Vec::with_capacity(cols * cols * 6);
    for j in 0..=n {
        let z = -0.5 + (j as f32) * inv;
        for i in 0..=n {
            let x = -0.5 + (i as f32) * inv;
            vertices.extend_from_slice(&[x, 0.5, z, 0.0, 1.0, 0.0]);
            surface.extend_from_slice(&[x + 0.5, z + 0.5, 1.0, 0.0, 0.0, 1.0]);
        }
    }
    let mut indices = Vec::with_capacity(n * n * 6);
    for j in 0..n {
        for i in 0..n {
            let a = (j * cols + i) as u32;
            let b = a + 1;
            let c = a + cols as u32 + 1;
            let d = a + cols as u32;
            indices.extend_from_slice(&[a, d, c, a, c, b]);
        }
    }
    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Bakes lived-in vertex wear once across all ten rooms of `scene` using the
/// corridor centre lines collected during room furnishing.
pub(crate) fn bake_house_wear(
    scene: &mut Scene,
    traffic: Vec<Vec<[f64; 2]>>,
    seed: u64,
) -> WearGeometry {
    let house_aabb = GeoAabb {
        min: Vec3::new(0.0, 0.0, -(ROWS as f64) * ROOM),
        max: Vec3::new(COLUMNS as f64 * ROOM, HEIGHT, 0.0),
    };
    bake_wear_geometry(
        scene,
        &WearInputs {
            lived_in: LivedIn::DEFAULT,
            traffic,
            windows: Vec::new(),
            room: house_aabb,
            seed,
        },
    )
    .0
}
