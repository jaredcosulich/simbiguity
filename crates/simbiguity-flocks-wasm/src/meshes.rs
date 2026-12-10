//! Procedural 3D meshes for `simbiguity-flocks-wasm`: swept-wing starlings,
//! a diving falcon, streamlined sardines, a hunting shark, Vicsek directional
//! arrows, and stage scenery (dusk meadow, sky horizon bands, reef boulders).

use std::vec::Vec;

use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

fn push_tri(verts: &mut Vec<f32>, indices: &mut Vec<u32>, a: Vec3, b: Vec3, c: Vec3) {
    let n = (b - a).cross(c - a).normalize().unwrap_or(Vec3::Y);
    let base = (verts.len() / 6) as u32;
    for p in [a, b, c] {
        verts.extend_from_slice(&[
            p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
        ]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2]);
}

fn push_double_sided_tri(verts: &mut Vec<f32>, indices: &mut Vec<u32>, a: Vec3, b: Vec3, c: Vec3) {
    push_tri(verts, indices, a, b, c);
    push_tri(verts, indices, a, c, b);
}

/// Swept-wing bird silhouette pointing along `+Z` with dihedral wings along `±X`.
/// Compact (12 triangles) so 5 000 instanced starlings render smoothly in one draw call.
pub fn bird_mesh() -> Mesh {
    let mut v = Vec::with_capacity(12 * 3 * 6);
    let mut idx = Vec::with_capacity(12 * 3);

    let nose = Vec3::new(0.0, 0.04, 1.35);
    let tail = Vec3::new(0.0, 0.0, -1.25);
    let dorsal = Vec3::new(0.0, 0.28, 0.15);
    let belly = Vec3::new(0.0, -0.22, 0.10);
    let r_root = Vec3::new(0.32, 0.06, 0.15);
    let l_root = Vec3::new(-0.32, 0.06, 0.15);
    let r_tip = Vec3::new(2.15, 0.34, -0.45);
    let l_tip = Vec3::new(-2.15, 0.34, -0.45);
    let r_tail = Vec3::new(0.45, 0.02, -1.35);
    let l_tail = Vec3::new(-0.45, 0.02, -1.35);

    // Tapered fuselage prism (4 top/bottom sides).
    push_tri(&mut v, &mut idx, nose, dorsal, r_root);
    push_tri(&mut v, &mut idx, nose, l_root, dorsal);
    push_tri(&mut v, &mut idx, nose, r_root, belly);
    push_tri(&mut v, &mut idx, nose, belly, l_root);
    push_tri(&mut v, &mut idx, tail, r_root, dorsal);
    push_tri(&mut v, &mut idx, tail, dorsal, l_root);

    // Swept dihedral wings (double-sided so banking flashes catch the sunset light).
    push_double_sided_tri(&mut v, &mut idx, nose * 0.45, r_tip, tail * 0.45);
    push_double_sided_tri(&mut v, &mut idx, nose * 0.45, tail * 0.45, l_tip);

    // Forked tail fan.
    push_double_sided_tri(
        &mut v,
        &mut idx,
        Vec3::new(0.0, 0.02, -0.45),
        r_tail,
        l_tail,
    );

    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Peregrine falcon mesh: wider, sharper scythe wings along `±X` and pointed nose `+Z`.
pub fn falcon_mesh() -> Mesh {
    let mut v = Vec::with_capacity(14 * 3 * 6);
    let mut idx = Vec::with_capacity(14 * 3);

    let nose = Vec3::new(0.0, 0.05, 1.85);
    let tail = Vec3::new(0.0, 0.0, -1.65);
    let dorsal = Vec3::new(0.0, 0.38, 0.25);
    let belly = Vec3::new(0.0, -0.30, 0.20);
    let r_mid = Vec3::new(1.5, 0.20, 0.35);
    let l_mid = Vec3::new(-1.5, 0.20, 0.35);
    let r_tip = Vec3::new(3.1, -0.10, -0.85);
    let l_tip = Vec3::new(-3.1, -0.10, -0.85);
    let r_tail = Vec3::new(0.55, 0.02, -1.75);
    let l_tail = Vec3::new(-0.55, 0.02, -1.75);

    push_tri(&mut v, &mut idx, nose, dorsal, r_mid * 0.35);
    push_tri(&mut v, &mut idx, nose, l_mid * 0.35, dorsal);
    push_tri(&mut v, &mut idx, nose, r_mid * 0.35, belly);
    push_tri(&mut v, &mut idx, nose, belly, l_mid * 0.35);
    push_tri(&mut v, &mut idx, tail, r_mid * 0.35, dorsal);
    push_tri(&mut v, &mut idx, tail, dorsal, l_mid * 0.35);

    push_double_sided_tri(
        &mut v,
        &mut idx,
        Vec3::new(0.0, 0.08, 0.8),
        r_mid,
        Vec3::new(0.0, 0.02, -0.5),
    );
    push_double_sided_tri(&mut v, &mut idx, r_mid, r_tip, Vec3::new(0.0, 0.02, -0.5));
    push_double_sided_tri(
        &mut v,
        &mut idx,
        Vec3::new(0.0, 0.08, 0.8),
        Vec3::new(0.0, 0.02, -0.5),
        l_mid,
    );
    push_double_sided_tri(&mut v, &mut idx, l_mid, Vec3::new(0.0, 0.02, -0.5), l_tip);
    push_double_sided_tri(
        &mut v,
        &mut idx,
        Vec3::new(0.0, 0.02, -0.55),
        r_tail,
        l_tail,
    );

    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Streamlined fusiform fish mesh (sardine) pointing along `+Z` with forked tail fin.
pub fn fish_mesh() -> Mesh {
    let mut v = Vec::with_capacity(12 * 3 * 6);
    let mut idx = Vec::with_capacity(12 * 3);

    let nose = Vec3::new(0.0, 0.0, 1.35);
    let tail_base = Vec3::new(0.0, 0.0, -0.95);
    let top = Vec3::new(0.0, 0.36, 0.25);
    let bot = Vec3::new(0.0, -0.30, 0.25);
    let right = Vec3::new(0.24, 0.0, 0.25);
    let left = Vec3::new(-0.24, 0.0, 0.25);
    let tail_hi = Vec3::new(0.0, 0.48, -1.55);
    let tail_lo = Vec3::new(0.0, -0.44, -1.55);

    push_tri(&mut v, &mut idx, nose, top, right);
    push_tri(&mut v, &mut idx, nose, left, top);
    push_tri(&mut v, &mut idx, nose, right, bot);
    push_tri(&mut v, &mut idx, nose, bot, left);
    push_tri(&mut v, &mut idx, tail_base, right, top);
    push_tri(&mut v, &mut idx, tail_base, top, left);
    push_tri(&mut v, &mut idx, tail_base, bot, right);
    push_tri(&mut v, &mut idx, tail_base, left, bot);

    push_double_sided_tri(&mut v, &mut idx, tail_base, tail_hi, tail_lo);

    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Predatory shark/tuna silhouette with prominent dorsal and pectoral fins.
pub fn shark_mesh() -> Mesh {
    let mut m = fish_mesh();
    let dorsal_a = Vec3::new(0.0, 0.28, 0.45);
    let dorsal_b = Vec3::new(0.0, 1.05, -0.15);
    let dorsal_c = Vec3::new(0.0, 0.22, -0.40);
    push_double_sided_tri(
        &mut m.vertices,
        &mut m.indices,
        dorsal_a,
        dorsal_b,
        dorsal_c,
    );

    let r_fin_a = Vec3::new(0.22, -0.10, 0.40);
    let r_fin_b = Vec3::new(1.15, -0.35, -0.25);
    let r_fin_c = Vec3::new(0.18, -0.12, -0.20);
    push_double_sided_tri(&mut m.vertices, &mut m.indices, r_fin_a, r_fin_b, r_fin_c);

    let l_fin_a = Vec3::new(-0.22, -0.10, 0.40);
    let l_fin_b = Vec3::new(-1.15, -0.35, -0.25);
    let l_fin_c = Vec3::new(-0.18, -0.12, -0.20);
    push_double_sided_tri(&mut m.vertices, &mut m.indices, l_fin_a, l_fin_c, l_fin_b);
    m
}

/// Crisp directional chevron pointing along `+Z` in the XZ plane for Vicsek particles.
pub fn chevron_mesh() -> Mesh {
    let mut v = Vec::with_capacity(4 * 3 * 6);
    let mut idx = Vec::with_capacity(4 * 3);

    let tip = Vec3::new(0.0, 0.08, 1.25);
    let notch = Vec3::new(0.0, 0.08, -0.35);
    let r_wing = Vec3::new(0.72, 0.05, -0.95);
    let l_wing = Vec3::new(-0.72, 0.05, -0.95);

    push_double_sided_tri(&mut v, &mut idx, tip, r_wing, notch);
    push_double_sided_tri(&mut v, &mut idx, tip, notch, l_wing);

    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Flat horizontal ground or arena quad centred at `(0, y, 0)` with half-width `half`.
pub fn ground_quad_mesh(half: f64, y: f64) -> Mesh {
    let mut v = Vec::with_capacity(2 * 3 * 6);
    let mut idx = Vec::with_capacity(2 * 3);
    let a = Vec3::new(-half, y, -half);
    let b = Vec3::new(-half, y, half);
    let c = Vec3::new(half, y, half);
    let d = Vec3::new(half, y, -half);
    push_tri(&mut v, &mut idx, a, b, c);
    push_tri(&mut v, &mut idx, a, c, d);
    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Thin border frame for the Vicsek periodic square arena on `y = 0.02`.
pub fn arena_border_mesh(half: f64, thickness: f64) -> Mesh {
    let mut v = Vec::with_capacity(8 * 3 * 6);
    let mut idx = Vec::with_capacity(8 * 3);
    let y = 0.02;
    let outer = half + thickness;
    let strips = [
        ((-outer, -outer), (outer, -half)),
        ((-outer, half), (outer, outer)),
        ((-outer, -half), (-half, half)),
        ((half, -half), (outer, half)),
    ];
    for ((x0, z0), (x1, z1)) in strips {
        let a = Vec3::new(x0, y, z0);
        let b = Vec3::new(x0, y, z1);
        let c = Vec3::new(x1, y, z1);
        let d = Vec3::new(x1, y, z0);
        push_tri(&mut v, &mut idx, a, b, c);
        push_tri(&mut v, &mut idx, a, c, d);
    }
    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Faceted spherical boulder mesh of unit radius for underwater reef obstacles.
pub fn boulder_mesh() -> Mesh {
    let phi = 0.5 * (1.0 + sqrt(5.0));
    let raw = [
        Vec3::new(-1.0, phi, 0.0),
        Vec3::new(1.0, phi, 0.0),
        Vec3::new(-1.0, -phi, 0.0),
        Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi),
        Vec3::new(0.0, 1.0, phi),
        Vec3::new(0.0, -1.0, -phi),
        Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0),
        Vec3::new(phi, 0.0, 1.0),
        Vec3::new(-phi, 0.0, -1.0),
        Vec3::new(-phi, 0.0, 1.0),
    ];
    let dirs: Vec<Vec3> = raw
        .iter()
        .map(|d| d.normalize().unwrap_or(Vec3::Y))
        .collect();
    let tris = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let mut v = Vec::with_capacity(tris.len() * 3 * 6);
    let mut idx = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        push_tri(&mut v, &mut idx, dirs[a], dirs[b], dirs[c]);
    }
    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}

/// Large cylinder-band horizon backdrop rendered inward-facing for warm sunset dusk bands.
pub fn horizon_band_mesh(radius: f64, y_bot: f64, y_top: f64, segments: usize) -> Mesh {
    let segs = segments.max(12);
    let mut v = Vec::with_capacity(segs * 2 * 3 * 6);
    let mut idx = Vec::with_capacity(segs * 2 * 3);
    for i in 0..segs {
        let a0 = (i as f64 / segs as f64) * core::f64::consts::TAU;
        let a1 = ((i + 1) as f64 / segs as f64) * core::f64::consts::TAU;
        let (s0, c0) = sin_cos(a0);
        let (s1, c1) = sin_cos(a1);
        let p00 = Vec3::new(radius * c0, y_bot, radius * s0);
        let p10 = Vec3::new(radius * c1, y_bot, radius * s1);
        let p11 = Vec3::new(radius * c1, y_top, radius * s1);
        let p01 = Vec3::new(radius * c0, y_top, radius * s0);
        // Inward-facing winding so the camera inside sees the warm dusk horizon.
        push_tri(&mut v, &mut idx, p00, p11, p01);
        push_tri(&mut v, &mut idx, p00, p10, p11);
    }
    Mesh {
        vertices: v,
        indices: idx,
        surface: Vec::new(),
    }
}
