//! Procedural terrain, crust block, and fault cutaway meshes for the earthquake scene.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{FnHeightfield, Heightfield, Mesh};

/// World-space domain minimum X bound (km mapped 1:1 to render metres).
pub const DOMAIN_MIN_X: f64 = -20.0;
/// Maximum X extent of the 40 km valley block.
pub const DOMAIN_MAX_X: f64 = 20.0;
/// Back Z edge of the valley block.
pub const DOMAIN_MIN_Z: f64 = -24.0;
/// Front cutaway face Z plane revealing subsurface strata and fault slip.
pub const CUT_Z: f64 = 16.0;
/// Bottom of the cutaway crust block (14 km depth).
pub const CRUST_BOTTOM_Y: f64 = -14.0;

/// Evaluates the sunlit alluvial valley + surrounding foothills heightfield
/// (metres in render space) at `(x, z)`.
pub fn valley_elevation(x: f64, z: f64) -> f64 {
    let vx = ((x - 3.0) / 14.0).abs();
    let vz = (z / 10.5).abs();
    let basin = (vx.max(vz) - 0.72).clamp(0.0, 1.5);
    let hill_base = basin * basin * 2.25;
    let ridge = 0.55 * sin(x * 0.21 + 0.4) * cos(z * 0.19 - 0.2)
        + 0.28 * sin(x * 0.47 - z * 0.38)
        + 0.14 * cos(x * 0.85 + z * 0.72);
    let valley_ripple = 0.08 * sin(x * 0.25) * cos(z * 0.30);
    let h = hill_base * (0.72 + 0.38 * ridge) + valley_ripple * (1.0 - (basin * 0.7).min(1.0));
    h.max(0.0)
}

/// Returns the procedural [`FnHeightfield`] for the valley landscape.
pub fn valley_heightfield() -> FnHeightfield<fn(f64, f64) -> f64> {
    FnHeightfield(valley_elevation)
}

/// Recomputes unit vertex normals for the `n × n` terrain grid from the
/// current vertex heights using central finite differences.
pub(crate) fn recompute_terrain_normals(vertices: &mut [f32], n: usize, dx: f64, dz: f64) {
    let inv_2dx = 1.0 / (2.0 * dx);
    let inv_2dz = 1.0 / (2.0 * dz);
    for iz in 0..n {
        let izb = iz.saturating_sub(1);
        let izf = (iz + 1).min(n - 1);
        for ix in 0..n {
            let ixl = ix.saturating_sub(1);
            let ixr = (ix + 1).min(n - 1);
            let hl = f64::from(vertices[(iz * n + ixl) * 6 + 1]);
            let hr = f64::from(vertices[(iz * n + ixr) * 6 + 1]);
            let hb = f64::from(vertices[(izb * n + ix) * 6 + 1]);
            let hf_y = f64::from(vertices[(izf * n + ix) * 6 + 1]);
            let nx = -(hr - hl) * inv_2dx;
            let nz = -(hf_y - hb) * inv_2dz;
            let inv_l = 1.0 / sqrt(nx * nx + 1.0 + nz * nz);
            let off = (iz * n + ix) * 6;
            vertices[off + 3] = (nx * inv_l) as f32;
            vertices[off + 4] = inv_l as f32;
            vertices[off + 5] = (nz * inv_l) as f32;
        }
    }
}

/// Builds the valley terrain mesh from `hf` at `grid × grid` vertices.
pub(crate) fn build_terrain_mesh(hf: &impl Heightfield, grid: usize) -> Mesh {
    let n = grid.max(4);
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let dx = (DOMAIN_MAX_X - DOMAIN_MIN_X) / (n - 1) as f64;
    let dz = (CUT_Z - DOMAIN_MIN_Z) / (n - 1) as f64;

    for iz in 0..n {
        let z = DOMAIN_MIN_Z + iz as f64 * dz;
        let v = iz as f32 / (n - 1) as f32;
        for ix in 0..n {
            let x = DOMAIN_MIN_X + ix as f64 * dx;
            let u = ix as f32 / (n - 1) as f32;
            let y = hf.height_at(x, z);

            vertices.extend_from_slice(&[x as f32, y as f32, z as f32, 0.0, 1.0, 0.0]);
            surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
        }
    }
    recompute_terrain_normals(&mut vertices, n, dx, dz);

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
        indices,
        surface,
    }
}

/// Builds the 4 vertical geological cutaway side walls and bottom cap sealing
/// the crust block beneath the terrain down to `CRUST_BOTTOM_Y`.
pub(crate) fn build_crust_block_mesh(hf: &impl Heightfield, segs: usize) -> Mesh {
    let n = segs.max(8);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut surface = Vec::new();

    let mut push_wall = |p0: (f64, f64), p1: (f64, f64), normal: Vec3, tang: Vec3| {
        let base = (vertices.len() / 6) as u32;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let x = p0.0 + (p1.0 - p0.0) * t;
            let z = p0.1 + (p1.1 - p0.1) * t;
            let top_y = hf.height_at(x, z) + 0.02;
            let u = t as f32;
            vertices.extend_from_slice(&[
                x as f32,
                CRUST_BOTTOM_Y as f32,
                z as f32,
                normal.x as f32,
                normal.y as f32,
                normal.z as f32,
            ]);
            surface.extend_from_slice(&[u, 0.0, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
            vertices.extend_from_slice(&[
                x as f32,
                top_y as f32,
                z as f32,
                normal.x as f32,
                normal.y as f32,
                normal.z as f32,
            ]);
            surface.extend_from_slice(&[u, 1.0, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
        for i in 0..n {
            let a = base + (i * 2) as u32;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    };

    push_wall(
        (DOMAIN_MIN_X, CUT_Z),
        (DOMAIN_MAX_X, CUT_Z),
        Vec3::Z,
        Vec3::X,
    );
    push_wall(
        (DOMAIN_MAX_X, CUT_Z),
        (DOMAIN_MAX_X, DOMAIN_MIN_Z),
        Vec3::X,
        -Vec3::Z,
    );
    push_wall(
        (DOMAIN_MAX_X, DOMAIN_MIN_Z),
        (DOMAIN_MIN_X, DOMAIN_MIN_Z),
        -Vec3::Z,
        -Vec3::X,
    );
    push_wall(
        (DOMAIN_MIN_X, DOMAIN_MIN_Z),
        (DOMAIN_MIN_X, CUT_Z),
        -Vec3::X,
        Vec3::Z,
    );

    let base = (vertices.len() / 6) as u32;
    let corners = [
        (DOMAIN_MIN_X, DOMAIN_MIN_Z, 0.0f32, 0.0f32),
        (DOMAIN_MAX_X, DOMAIN_MIN_Z, 1.0, 0.0),
        (DOMAIN_MAX_X, CUT_Z, 1.0, 1.0),
        (DOMAIN_MIN_X, CUT_Z, 0.0, 1.0),
    ];
    for &(x, z, u, v) in &corners {
        vertices.extend_from_slice(&[x as f32, CRUST_BOTTOM_Y as f32, z as f32, 0.0, -1.0, 0.0]);
        surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds the vertical cutaway quad displaying the OFC fault stress field and
/// slipping rupture patches.
pub(crate) fn build_fault_cutaway_quad(
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    z: f64,
) -> Mesh {
    let vertices = vec![
        x_min as f32,
        y_min as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
        x_max as f32,
        y_min as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
        x_max as f32,
        y_max as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
        x_min as f32,
        y_max as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
    ];
    let surface = vec![
        0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    Mesh {
        vertices,
        indices,
        surface,
    }
}
