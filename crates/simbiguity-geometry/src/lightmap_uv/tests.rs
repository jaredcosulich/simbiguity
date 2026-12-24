//! Unit and acceptance tests for deterministic lightmap UV unwrapping and atlas packing.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{Quat, Vec3};

use crate::room::{Opening, RoomMaterials, Wall};
use crate::transform::Transform;
use crate::trimesh::TriMesh;

use super::{
    count_overlapping_texels, pack_scene_lightmap_uvs, texel_density_bounds, unwrap_lightmap_uvs,
    LightmapAtlasConfig,
};

fn test_room_materials() -> RoomMaterials<'static> {
    RoomMaterials {
        floor: "oak",
        walls: "plaster",
        ceiling: "plaster",
    }
}

fn furnished_room_items() -> Vec<(TriMesh, Transform)> {
    let openings = [Opening {
        wall: Wall::PlusX,
        centre: 0.0,
        bottom: 0.9,
        width: 1.1,
        height: 1.3,
    }];
    let shell = TriMesh::room_shell(Vec3::new(4.2, 2.8, 3.8), &openings, test_room_materials())
        .expect("valid room shell");
    let table_top = TriMesh::cuboid(Vec3::new(1.2, 0.05, 0.7));
    let cylinder_lamp = TriMesh::cylinder(0.14, 0.42, 16);
    let sphere_shade = TriMesh::sphere(0.18, 12, 8);
    vec![
        (shell, Transform::IDENTITY),
        (
            table_top,
            Transform::from_position(Vec3::new(0.8, 0.75, 0.0)),
        ),
        (
            cylinder_lamp,
            Transform::from_position(Vec3::new(0.9, 0.98, 0.1)),
        ),
        (
            sphere_shade,
            Transform {
                position: Vec3::new(-0.9, 0.6, -0.6),
                rotation: Quat::from_axis_angle(Vec3::Y, 0.45),
                scale: Vec3::new(1.0, 1.0, 1.0),
            },
        ),
    ]
}

/// Required acceptance test (`lightmap_charts_overlap == 0`): packed lightmap
/// charts for a room shell and multi-part geometry share zero overlapping texels.
#[test]
fn lightmap_charts_overlap() {
    let items = furnished_room_items();
    let cfg = LightmapAtlasConfig {
        resolution: 256,
        padding: 2,
        max_chart_triangles: 128,
    };
    let (packed, stats) = pack_scene_lightmap_uvs(&items, cfg);
    assert!(stats.chart_count >= 10);
    assert!(stats.texels_per_metre > 0.0);
    assert!(stats.occupancy > 0.0 && stats.occupancy <= 1.0);

    let refs: Vec<&TriMesh> = packed.iter().collect();
    for m in &refs {
        assert!(m.has_lightmap_uvs());
        assert_eq!(m.lightmap_uvs.len(), m.positions.len());
        for &[u, v] in &m.lightmap_uvs {
            assert!(
                (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v),
                "UV ({u}, {v}) out of [0, 1]"
            );
        }
    }
    let overlapping = count_overlapping_texels(&refs, cfg.resolution);
    assert_eq!(
        overlapping, 0,
        "lightmap atlas must have 0 overlapping texels"
    );
}

/// Unwrapping a single mesh and packing a multi-mesh scene produce bit-identical
/// lightmap UVs across repeated invocations.
#[test]
fn lightmap_uvs_are_deterministic() {
    let cfg = LightmapAtlasConfig {
        resolution: 128,
        padding: 2,
        max_chart_triangles: 64,
    };
    let mesh = TriMesh::sphere(0.35, 16, 10);
    let (a, sa) = unwrap_lightmap_uvs(&mesh, cfg);
    let (b, sb) = unwrap_lightmap_uvs(&mesh, cfg);
    assert_eq!(a.lightmap_uvs, b.lightmap_uvs);
    assert_eq!(a.indices, b.indices);
    assert_eq!(sa, sb);

    let items = furnished_room_items();
    let (pa, spa) = pack_scene_lightmap_uvs(&items, cfg);
    let (pb, spb) = pack_scene_lightmap_uvs(&items, cfg);
    assert_eq!(spa, spb);
    for (ma, mb) in pa.iter().zip(pb.iter()) {
        assert_eq!(ma.lightmap_uvs, mb.lightmap_uvs);
        assert_eq!(ma.positions, mb.positions);
    }
}

/// Packing a room shell and cuboid props into one shared atlas keeps texel
/// density consistent within a tight max/min ratio across surfaces.
#[test]
fn lightmap_texel_density_is_uniform_within_ratio() {
    let items = vec![
        (
            TriMesh::room_shell(Vec3::new(4.0, 2.8, 3.6), &[], test_room_materials())
                .expect("valid room shell"),
            Transform::IDENTITY,
        ),
        (
            TriMesh::cuboid(Vec3::new(1.1, 0.75, 0.6)),
            Transform::from_position(Vec3::new(0.5, 0.375, 0.0)),
        ),
        (
            TriMesh::cuboid(Vec3::new(0.6, 0.85, 0.5)),
            Transform::from_position(Vec3::new(-0.8, 0.425, 0.4)),
        ),
    ];
    let cfg = LightmapAtlasConfig {
        resolution: 256,
        padding: 2,
        max_chart_triangles: 128,
    };
    let (packed, stats) = pack_scene_lightmap_uvs(&items, cfg);
    let pairs: Vec<(&TriMesh, Transform)> =
        packed.iter().zip(items.iter().map(|(_, tf)| *tf)).collect();
    let (min_d, max_d) = texel_density_bounds(&pairs, cfg.resolution);
    assert!(min_d > 0.0 && max_d >= min_d);
    let ratio = max_d / min_d;
    assert!(
        ratio <= 2.5,
        "texel density ratio {ratio:.2} ({min_d:.2}..{max_d:.2} tex/m, target {:.2}) too wide",
        stats.texels_per_metre
    );
}

/// Empty meshes, degenerate zero-area triangles, and `room_shell` automatic
/// lightmap UVs never panic and keep all coordinates finite in `[0, 1]^2`.
#[test]
fn lightmap_handles_empty_degenerate_and_room_shell() {
    let cfg = LightmapAtlasConfig::default();
    let empty = TriMesh::default();
    let (out, stats) = unwrap_lightmap_uvs(&empty, cfg);
    assert_eq!(out.triangle_count(), 0);
    assert_eq!(stats.chart_count, 0);
    assert_eq!(count_overlapping_texels(&[&out], cfg.resolution), 0);
    assert_eq!(
        texel_density_bounds(&[(&out, Transform::IDENTITY)], cfg.resolution),
        (0.0, 0.0)
    );

    let degen = TriMesh {
        positions: vec![Vec3::ZERO, Vec3::ZERO, Vec3::ZERO],
        normals: vec![Vec3::Y, Vec3::Y, Vec3::Y],
        indices: vec![0, 1, 2],
        ..TriMesh::default()
    };
    let (degen_out, _) = unwrap_lightmap_uvs(&degen, cfg);
    assert_eq!(degen_out.lightmap_uvs.len(), 3);
    assert!(degen_out
        .lightmap_uvs
        .iter()
        .all(|[u, v]| u.is_finite() && v.is_finite()));

    let shell = TriMesh::room_shell(Vec3::new(3.0, 2.5, 3.0), &[], test_room_materials())
        .expect("valid room shell");
    assert!(shell.has_lightmap_uvs());
    assert_eq!(count_overlapping_texels(&[&shell], 256), 0);
}

/// A subdivided flat coplanar floor grid exceeding `max_chart_triangles` stays
/// packed as one seamless lightmap chart with zero overlapping texels.
#[test]
fn subdivided_coplanar_grid_stays_single_chart() {
    let (nu, nv) = (16usize, 16usize);
    let cols = nu + 1;
    let mut grid = TriMesh::default();
    for j in 0..=nv {
        for i in 0..=nu {
            grid.positions
                .push(Vec3::new((i as f64) * 0.25, 0.0, (j as f64) * 0.25));
            grid.normals.push(Vec3::Y);
        }
    }
    for j in 0..nv {
        for i in 0..nu {
            let a = (j * cols + i) as u32;
            let b = a + 1;
            let c = a + (cols as u32) + 1;
            let d = c - 1;
            grid.indices.extend_from_slice(&[a, d, c, a, c, b]);
            grid.materials.extend_from_slice(&[0, 0]);
        }
    }
    assert_eq!(grid.triangle_count(), 512);
    let cfg = LightmapAtlasConfig {
        resolution: 128,
        padding: 2,
        max_chart_triangles: 128,
    };
    let (unwrapped, stats) = unwrap_lightmap_uvs(&grid, cfg);
    assert_eq!(stats.chart_count, 1);
    assert_eq!(count_overlapping_texels(&[&unwrapped], cfg.resolution), 0);
}
