//! Cave chamber enclosure, lathe-revolved speleothems, and glistening drip spheres
//! for `PresetKind::Chamber`.

use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_groundwater::SpeleothemSite;
use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::mesh_ops::{append_trimesh, push_quad, push_tri, push_v};

/// Spatial `(x, z, ceiling_y)` layout for the 5 speleothem drip sites in the
/// cave chamber, anchored right into the vaulted cavern ceiling arch.
pub(crate) const CHAMBER_SITES: [(f64, f64, f64); 5] = [
    (-2.15, -0.85, 4.08),
    (-0.95, 0.25, 4.60),
    (0.15, -0.45, 4.70),
    (1.25, 0.30, 4.50),
    (2.25, -0.95, 4.00),
];

/// Builds the arched subterranean limestone cave chamber enclosure (open at `+Z`
/// so the viewer peers into the cathedral illuminated by the headlamp).
pub(crate) fn build_chamber_cavern() -> Mesh {
    let mut m = TriMesh::default();
    let nx = 24usize;
    let nz = 12usize;
    let half_w = 4.2;
    let z_back = -3.4;
    let z_front = 2.8;

    // 1. Vaulted arched ceiling (inward-facing normals pointing down/inward).
    let base = m.vertex_count() as u32;
    for iz in 0..=nz {
        let vz = iz as f64 / nz as f64;
        let z = z_back + (z_front - z_back) * vz;
        for ix in 0..=nx {
            let ux = ix as f64 / nx as f64;
            let theta = core::f64::consts::PI * (1.0 - ux); // π (left floor) -> 0 (right floor)
            let bump = 0.16 * sin(theta * 5.0 + vz * 4.0) * sin(theta);
            let x = (half_w + bump) * cos(theta);
            let y = ((4.65 + bump) * sin(theta)).max(0.0);
            let n = Vec3::new(-cos(theta), -sin(theta), 0.0)
                .normalize()
                .unwrap_or(Vec3::new(0.0, -1.0, 0.0));
            push_v(
                &mut m,
                Vec3::new(x, y, z),
                n,
                [ux * 2.0, vz * 2.0],
                Vec3::X,
                1.0,
            );
        }
    }
    let cols = (nx + 1) as u32;
    for iz in 0..nz {
        for ix in 0..nx {
            let a = base + (iz as u32) * cols + ix as u32;
            let b = a + 1;
            let c = a + cols;
            let d = c + 1;
            push_quad(&mut m, a, b, d, c);
        }
    }

    // 2. Back rock wall closing the arch at `z = z_back` (normal `+Z`).
    let center_idx = m.vertex_count() as u32;
    push_v(
        &mut m,
        Vec3::new(0.0, 0.0, z_back),
        Vec3::Z,
        [0.5, 0.0],
        Vec3::X,
        1.0,
    );
    for ix in 0..=nx {
        let ux = ix as f64 / nx as f64;
        let theta = core::f64::consts::PI * (1.0 - ux);
        let x = half_w * cos(theta);
        let y = (4.65 * sin(theta)).max(0.0);
        push_v(
            &mut m,
            Vec3::new(x, y, z_back),
            Vec3::Z,
            [ux, y / 4.65],
            Vec3::X,
            1.0,
        );
    }
    for ix in 0..nx {
        let a = center_idx + 1 + ix as u32;
        let b = a + 1;
        push_tri(&mut m, center_idx, b, a);
    }

    // 3. Textured travertine floor (`y = 0`, normal `+Y`).
    let fb = m.vertex_count() as u32;
    push_v(
        &mut m,
        Vec3::new(-half_w, 0.0, z_back),
        Vec3::Y,
        [0.0, 0.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut m,
        Vec3::new(half_w, 0.0, z_back),
        Vec3::Y,
        [2.0, 0.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut m,
        Vec3::new(half_w, 0.0, z_front),
        Vec3::Y,
        [2.0, 2.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut m,
        Vec3::new(-half_w, 0.0, z_front),
        Vec3::Y,
        [0.0, 2.0],
        Vec3::X,
        1.0,
    );
    push_quad(&mut m, fb, fb + 3, fb + 2, fb + 1);

    Mesh::from_trimesh(&m)
}

/// Builds the wet calcite stalactites and stalagmites for all chamber sites
/// directly from `SpeleothemSite` profiles using [`TriMesh::lathe`].
pub(crate) fn build_chamber_speleothems(sites: &[SpeleothemSite]) -> Mesh {
    let mut combined = TriMesh::default();
    for (site, &(x, z, ceil_y)) in sites.iter().zip(CHAMBER_SITES.iter()) {
        // Exaggerate radii modestly so slender soda-straws remain crisp at chamber camera distance.
        let mut st_prof: Vec<[f64; 2]> = site
            .stalactite_profile()
            .iter()
            .map(|&[r, y]| [if r > 0.0 { (r * 1.45).max(0.014) } else { 0.0 }, y])
            .collect();
        if st_prof.len() >= 2 {
            let lathe = TriMesh::lathe(&st_prof, 18);
            append_trimesh(&mut combined, &lathe, Vec3::new(x, ceil_y, z));
        }
        st_prof.clear();

        let sg_prof: Vec<[f64; 2]> = site
            .stalagmite_profile()
            .iter()
            .map(|&[r, y]| [if r > 0.0 { (r * 1.35).max(0.025) } else { 0.0 }, y])
            .collect();
        if sg_prof.len() >= 2 {
            let lathe = TriMesh::lathe(&sg_prof, 18);
            append_trimesh(&mut combined, &lathe, Vec3::new(x, 0.0, z));
        }
    }

    if combined.vertex_count() == 0 {
        let fallback = TriMesh::lathe(&[[0.0, 0.0], [0.05, 0.0], [0.0, 0.05]], 8);
        append_trimesh(&mut combined, &fallback, Vec3::ZERO);
    }
    Mesh::from_trimesh(&combined)
}

/// Builds glistening falling water drop spheres beneath active stalactites
/// (plus a shallow rimstone pool on the chamber floor).
pub(crate) fn build_chamber_drips_and_pool(sites: &[SpeleothemSite], drip_phase: f64) -> Mesh {
    let mut combined = TriMesh::default();

    // Shallow rimstone pool mirror on the chamber floor.
    let pb = combined.vertex_count() as u32;
    let y_pool = 0.03;
    push_v(
        &mut combined,
        Vec3::new(-3.2, y_pool, -2.2),
        Vec3::Y,
        [0.0, 0.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut combined,
        Vec3::new(3.2, y_pool, -2.2),
        Vec3::Y,
        [1.0, 0.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut combined,
        Vec3::new(3.2, y_pool, 2.2),
        Vec3::Y,
        [1.0, 1.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut combined,
        Vec3::new(-3.2, y_pool, 2.2),
        Vec3::Y,
        [0.0, 1.0],
        Vec3::X,
        1.0,
    );
    push_quad(&mut combined, pb, pb + 3, pb + 2, pb + 1);

    // Teardrop sphere lathe profile (prominent enough to glisten in headlamp light).
    let drop_r = 0.052;
    let drop_prof = [
        [0.0, -drop_r * 1.2],
        [drop_r * 0.72, -drop_r * 0.75],
        [drop_r, 0.0],
        [drop_r * 0.65, drop_r * 0.85],
        [0.0, drop_r * 1.45],
    ];
    let drop_mesh = TriMesh::lathe(&drop_prof, 10);

    for (idx, (site, &(x, z, ceil_y))) in sites.iter().zip(CHAMBER_SITES.iter()).enumerate() {
        let tip_y = ceil_y - site.stalactite_length_m();
        let floor_y = site.stalagmite_height_m();
        let gap = tip_y - floor_y;
        if gap < 0.12 {
            continue;
        }
        // Two staggered drops along the fall path so drips read immediately in still captures.
        for k in 0..2 {
            let phase = (drip_phase + (idx as f64) * 0.23 + (k as f64) * 0.5).fract();
            let y = tip_y - gap * (phase * phase);
            if y > floor_y + 0.04 && y < tip_y - 0.02 {
                append_trimesh(&mut combined, &drop_mesh, Vec3::new(x, y, z));
            }
        }
    }

    Mesh::from_trimesh(&combined)
}
