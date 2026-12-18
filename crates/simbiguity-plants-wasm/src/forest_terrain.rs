//! Flat and rolling hillside forest floor and horizon surround geometry for
//! [`crate::forest_scene::ForestScene`].

use simbiguity_geometry::TriMesh;
use simbiguity_math::{float, Vec3};
use simbiguity_render::Mesh;

/// Smooth rolling hillside elevation (metres) across `[0, extent_x] × [0, extent_z]`.
/// Rises gently from the foreground valley (`z ≈ extent_z`) up toward a scenic
/// forested ridge (`z ≈ 0`) with natural shoulder undulations.
#[inline(never)]
pub(crate) fn hillside_height(x: f64, z: f64, extent: [f64; 2]) -> f64 {
    let ex = extent[0].max(1.0);
    let ez = extent[1].max(1.0);
    let u = (x / ex).clamp(-0.6, 1.6);
    let v = (z / ez).clamp(-0.6, 1.6);
    let slope = (1.0 - v).clamp(0.0, 1.5) * 10.5 + (u - 0.5) * 2.4;
    let ridge = 1.65
        * float::sin(u * core::f64::consts::PI * 1.35 + 0.4)
        * float::cos(v * core::f64::consts::PI * 0.95 - 0.3)
        + 0.75 * float::sin((u * 2.3 - v * 1.8) * core::f64::consts::PI);
    (slope + ridge).max(0.0)
}

/// Evaluates finite-difference hillside terrain normal at `(x, z)`.
fn hillside_normal(x: f64, z: f64, extent: [f64; 2]) -> Vec3 {
    let eps = 0.6;
    let hx = hillside_height(x + eps, z, extent) - hillside_height(x - eps, z, extent);
    let hz = hillside_height(x, z + eps, extent) - hillside_height(x, z - eps, extent);
    Vec3::new(-hx, 2.0 * eps, -hz)
        .normalize()
        .unwrap_or(Vec3::Y)
}

/// Shared regular XZ heightfield grid builder supporting both flat quads (`segs == 1`)
/// and contoured hillside terrains.
#[inline(never)]
fn build_xz_grid(
    x0: f64,
    x1: f64,
    z0: f64,
    z1: f64,
    n: usize,
    eval: &mut dyn FnMut(f64, f64) -> (f64, Vec3),
) -> Mesh {
    let mut m = TriMesh::default();
    for iz in 0..=n {
        let v = iz as f64 / n as f64;
        let z = z0 + (z1 - z0) * v;
        for ix in 0..=n {
            let u = ix as f64 / n as f64;
            let x = x0 + (x1 - x0) * u;
            let (y, nrm) = eval(x, z);
            m.positions.push(Vec3::new(x, y, z));
            m.normals.push(nrm);
            m.uvs.push([u, v]);
            let t = Vec3::new(1.0, -nrm.x / nrm.y.max(0.2), 0.0)
                .normalize()
                .unwrap_or(Vec3::X);
            m.tangents.push([t.x, t.y, t.z, 1.0]);
        }
    }
    let stride = (n + 1) as u32;
    for iz in 0..n as u32 {
        for ix in 0..n as u32 {
            let a = iz * stride + ix;
            let b = a + 1;
            let d = (iz + 1) * stride + ix;
            let e = d + 1;
            m.indices.extend_from_slice(&[a, d, e, a, e, b]);
        }
    }
    Mesh::from_trimesh(&m)
}

/// Builds a forest floor mesh covering `[0, extent_x] × [0, extent_z]` with
/// exact `[0, 1]²` UVs matching `Forest::floor_light_grid`, either flat (`y = 0`)
/// or contoured to [`hillside_height`].
#[inline(never)]
pub(crate) fn build_forest_floor_grid(
    extent_x: f64,
    extent_z: f64,
    segs: usize,
    hillside: bool,
) -> Mesh {
    let extent = [extent_x, extent_z];
    let n = if hillside { segs.max(4) } else { 1 };
    build_xz_grid(0.0, extent_x, 0.0, extent_z, n, &mut |x, z| {
        if hillside {
            (hillside_height(x, z, extent), hillside_normal(x, z, extent))
        } else {
            (0.0, Vec3::Y)
        }
    })
}

/// Builds a wide woodland horizon surround centred on the stand, optionally
/// contoured to blend smoothly with [`hillside_height`].
#[inline(never)]
pub(crate) fn build_surround_grid(
    extent_x: f64,
    extent_z: f64,
    margin: f64,
    hillside: bool,
) -> Mesh {
    let extent = [extent_x, extent_z];
    let n = if hillside { 20 } else { 1 };
    build_xz_grid(
        -margin,
        extent_x + margin,
        -margin,
        extent_z + margin,
        n,
        &mut |x, z| {
            if !hillside {
                return (0.0, Vec3::Y);
            }
            let dx = if x < 0.0 {
                -x
            } else if x > extent_x {
                x - extent_x
            } else {
                0.0
            };
            let dz = if z < 0.0 {
                -z
            } else if z > extent_z {
                z - extent_z
            } else {
                0.0
            };
            let dist = float::sqrt(dx * dx + dz * dz);
            let fade = float::exp(-dist / (margin * 0.45));
            let base_h =
                hillside_height(x.max(0.0).min(extent_x), z.max(0.0).min(extent_z), extent);
            (base_h * fade - 0.12, Vec3::Y)
        },
    )
}
