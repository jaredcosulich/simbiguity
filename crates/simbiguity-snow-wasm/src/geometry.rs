//! Procedural 3D meshes (with UVs and tangents) for the winter garden scene.

use std::vec;

use simbiguity_math::float;
use simbiguity_render::Mesh;
use simbiguity_snow::{axial_to_xy, Crystal};

/// Builds an oriented rectangular panel of size `width × depth` (metres) with
/// thickness `thick` (metres), local `+Y` outward face normal, and full
/// UV/tangent attributes so `pbr.frag` can sample per-texel snow masks.
pub(crate) fn sloped_panel_mesh(width: f64, depth: f64, thick: f64) -> Mesh {
    let hw = (width * 0.5) as f32;
    let hd = (depth * 0.5) as f32;
    let ht = (thick * 0.5) as f32;

    let mut vertices = vec![];
    let mut surface = vec![];
    let mut indices = vec![];

    let mut push_quad = |pts: [[f32; 3]; 4], n: [f32; 3], t: [f32; 4]| {
        let base = (vertices.len() / 6) as u32;
        let uvs = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (p, uv) in pts.iter().zip(uvs.iter()) {
            vertices.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
            surface.extend_from_slice(&[uv[0], uv[1], t[0], t[1], t[2], t[3]]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    // Top face (+Y) — carries the snow-coverage mask across UV [0..1]^2.
    push_quad(
        [[-hw, ht, hd], [hw, ht, hd], [hw, ht, -hd], [-hw, ht, -hd]],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0, 1.0],
    );
    // Bottom face (-Y)
    push_quad(
        [
            [-hw, -ht, -hd],
            [hw, -ht, -hd],
            [hw, -ht, hd],
            [-hw, -ht, hd],
        ],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0, 1.0],
    );
    // South edge (+Z)
    push_quad(
        [[-hw, -ht, hd], [hw, -ht, hd], [hw, ht, hd], [-hw, ht, hd]],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, 1.0],
    );
    // North edge (-Z)
    push_quad(
        [
            [hw, -ht, -hd],
            [-hw, -ht, -hd],
            [-hw, ht, -hd],
            [hw, ht, -hd],
        ],
        [0.0, 0.0, -1.0],
        [-1.0, 0.0, 0.0, 1.0],
    );
    // East edge (+X)
    push_quad(
        [[hw, -ht, hd], [hw, -ht, -hd], [hw, ht, -hd], [hw, ht, hd]],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0, 1.0],
    );
    // West edge (-X)
    push_quad(
        [
            [-hw, -ht, -hd],
            [-hw, -ht, hd],
            [-hw, ht, hd],
            [-hw, ht, -hd],
        ],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 1.0],
    );

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds a triangular gable prism spanning `width` along X, `span` along Z,
/// and `height` along Y (base at `y = 0`, ridge at `y = height, z = 0`).
pub(crate) fn gable_prism_mesh(width: f64, span: f64, height: f64) -> Mesh {
    let hw = (width * 0.5) as f32;
    let hs = (span * 0.5) as f32;
    let h = height as f32;
    let mut vertices = vec![];
    let mut surface = vec![];
    let mut indices = vec![];

    let mut push_tri = |pts: [[f32; 3]; 3], n: [f32; 3]| {
        let base = (vertices.len() / 6) as u32;
        let uvs = [[0.0f32, 0.0], [1.0, 0.0], [0.5, 1.0]];
        for (p, uv) in pts.iter().zip(uvs.iter()) {
            vertices.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
            surface.extend_from_slice(&[uv[0], uv[1], 0.0, 0.0, 1.0, 1.0]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };

    // East vertical gable wall (+X)
    push_tri(
        [[hw, 0.0, hs], [hw, 0.0, -hs], [hw, h, 0.0]],
        [1.0, 0.0, 0.0],
    );
    // West vertical gable wall (-X)
    push_tri(
        [[-hw, 0.0, -hs], [-hw, 0.0, hs], [-hw, h, 0.0]],
        [-1.0, 0.0, 0.0],
    );

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds an elliptical pond surface disc of radii `rx`, `rz` (metres) lying in
/// the `y = 0` plane with upward normal `+Y` and UVs mapped to `[0, 1]^2`.
pub(crate) fn pond_disc_mesh(rx: f64, rz: f64, segments: usize) -> Mesh {
    let segs = segments.max(12);
    let mut vertices = vec![];
    let mut surface = vec![];
    let mut indices = vec![];

    // Centre vertex (index 0)
    vertices.extend_from_slice(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);

    for i in 0..segs {
        let ang = (i as f64 / segs as f64) * core::f64::consts::TAU;
        let (s, c) = float::sin_cos(ang);
        let x = (rx * c) as f32;
        let z = (rz * s) as f32;
        vertices.extend_from_slice(&[x, 0.0, z, 0.0, 1.0, 0.0]);
        surface.extend_from_slice(&[
            (0.5 + 0.5 * c) as f32,
            (0.5 + 0.5 * s) as f32,
            1.0,
            0.0,
            0.0,
            1.0,
        ]);
    }
    for i in 0..segs {
        let a = 1 + i as u32;
        let b = 1 + ((i + 1) % segs) as u32;
        // Counter-clockwise seen from +Y (xz plane: +X to -Z is CCW)
        indices.extend_from_slice(&[0, b, a]);
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Converts a grown [`Crystal`]'s hexagonal mask into a double-sided 3D
/// snowflake mesh scaled to outer radius `outer_radius_m` (metres) lying in
/// the XY plane (`±Z` normals) so falling flakes catch light from any angle.
pub(crate) fn crystal_flake_mesh(crystal: &Crystal, outer_radius_m: f64) -> Mesh {
    let mask = crystal.mask();
    let coords = crystal.coords();
    let span = (f64::from(crystal.max_radius().max(3)) * 1.732_050_807_568_877_2).max(1.0);
    let scale = outer_radius_m / span;
    let hex_r = (scale * 1.08) as f32;

    let mut vertices = vec![];
    let mut surface = vec![];
    let mut indices = vec![];

    // Precompute the 6 corners of a pointy-top hexagon of radius `hex_r`.
    let mut corner = [[0.0f32; 2]; 6];
    for (k, c) in corner.iter_mut().enumerate() {
        let ang = (k as f64) * (core::f64::consts::TAU / 6.0) + core::f64::consts::FRAC_PI_6;
        let (s, cs) = float::sin_cos(ang);
        *c = [(hex_r as f64 * cs) as f32, (hex_r as f64 * s) as f32];
    }

    for (&m, &(q, r)) in mask.iter().zip(coords.iter()) {
        if m == 0 {
            continue;
        }
        let [cx, cy] = axial_to_xy(q, r);
        let x = (cx * scale) as f32;
        let y = (cy * scale) as f32;

        // Front (+Z) and back (-Z) faces so tumbling flakes are visible from both sides.
        for &(z, nz, flip) in &[(0.002f32, 1.0f32, false), (-0.002f32, -1.0f32, true)] {
            let base = (vertices.len() / 6) as u32;
            vertices.extend_from_slice(&[x, y, z, 0.0, 0.0, nz]);
            surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);
            for &[dx, dy] in &corner {
                vertices.extend_from_slice(&[x + dx, y + dy, z, 0.0, 0.0, nz]);
                surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);
            }
            for k in 0..6u32 {
                let a = base + 1 + k;
                let b = base + 1 + ((k + 1) % 6);
                if flip {
                    indices.extend_from_slice(&[base, b, a]);
                } else {
                    indices.extend_from_slice(&[base, a, b]);
                }
            }
        }
    }

    // Fallback: a single tiny hexagon if crystal has zero frozen cells.
    if indices.is_empty() {
        let base = 0u32;
        vertices.extend_from_slice(&[0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);
        for &[dx, dy] in &corner {
            vertices.extend_from_slice(&[dx, dy, 0.0, 0.0, 0.0, 1.0]);
            surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);
        }
        for k in 0..6u32 {
            indices.extend_from_slice(&[base, base + 1 + k, base + 1 + ((k + 1) % 6)]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}
