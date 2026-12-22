//! 3D procedural meshes for the frozen lake & polar sea diorama:
//! shoreline basin, front cutaway temperature wall, dark water bed, dynamic
//! black-ice slab / ridged sea-ice pack, and wind-swept snow drifts.

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_ice::{IceColumn, IcePack};
use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::presets::PACK_N;

/// Half-width of the lake/sea cutaway diorama in render units (X).
pub const HALF_W: f64 = 5.2;
/// Half-depth of the lake/sea cutaway diorama in render units (Z).
pub const HALF_D: f64 = 4.4;
/// Depth of the cutaway water column in render units (`Y = -BED_Y..0`).
pub const BED_Y: f64 = -3.4;

/// Helper builder for procedural indexed PBR meshes with `[px, py, pz, nx, ny, nz]`
/// vertices and `[u, v, tx, ty, tz, sign]` surface attributes.
pub(crate) struct MeshBuilder {
    vertices: Vec<f32>,
    surface: Vec<f32>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    pub(crate) fn new() -> Self {
        Self {
            vertices: Vec::new(),
            surface: Vec::new(),
            indices: Vec::new(),
        }
    }

    #[inline(never)]
    pub(crate) fn push_vert(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], t: Vec3) -> u32 {
        let id = (self.vertices.len() / 6) as u32;
        self.vertices.extend_from_slice(&[
            p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
        ]);
        self.surface
            .extend_from_slice(&[uv[0], uv[1], t.x as f32, t.y as f32, t.z as f32, 1.0]);
        id
    }

    /// Pushes a counter-clockwise quad `(p0, p1, p2, p3)` with explicit outward normal.
    #[inline(never)]
    pub(crate) fn push_quad(&mut self, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, n: Vec3) {
        let t = (p1 - p0).normalize().unwrap_or(Vec3::X);
        let a = self.push_vert(p0, n, [0.0, 0.0], t);
        let b = self.push_vert(p1, n, [1.0, 0.0], t);
        let c = self.push_vert(p2, n, [1.0, 1.0], t);
        let d = self.push_vert(p3, n, [0.0, 1.0], t);
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }

    /// Pushes an axis-aligned box spanning `[min, max]`.
    #[inline(never)]
    pub(crate) fn push_box(&mut self, min: Vec3, max: Vec3) {
        let (x0, y0, z0) = (min.x, min.y, min.z);
        let (x1, y1, z1) = (max.x, max.y, max.z);
        self.push_quad(
            Vec3::new(x0, y1, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x1, y1, z0),
            Vec3::new(x0, y1, z0),
            Vec3::Y,
        );
        self.push_quad(
            Vec3::new(x0, y0, z0),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, y0, z1),
            Vec3::new(x0, y0, z1),
            -Vec3::Y,
        );
        self.push_quad(
            Vec3::new(x0, y0, z1),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x0, y1, z1),
            Vec3::Z,
        );
        self.push_quad(
            Vec3::new(x1, y0, z0),
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y1, z0),
            Vec3::new(x1, y1, z0),
            -Vec3::Z,
        );
        self.push_quad(
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, y1, z0),
            Vec3::new(x1, y1, z1),
            Vec3::X,
        );
        self.push_quad(
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y0, z1),
            Vec3::new(x0, y1, z1),
            Vec3::new(x0, y1, z0),
            -Vec3::X,
        );
    }

    pub(crate) fn finish(self) -> Mesh {
        Mesh {
            vertices: self.vertices,
            surface: self.surface,
            indices: self.indices,
        }
    }
}

/// Builds the front cutaway water-column face (`Z = +HALF_D`, `Y = BED_Y..0`)
/// where the live vertical temperature & brine-plume texture is mapped.
#[cold]
#[inline(never)]
pub(crate) fn build_cutaway_wall_mesh() -> Mesh {
    let mut b = MeshBuilder::new();
    b.push_quad(
        Vec3::new(-HALF_W, BED_Y, HALF_D + 0.01),
        Vec3::new(HALF_W, BED_Y, HALF_D + 0.01),
        Vec3::new(HALF_W, -0.02, HALF_D + 0.01),
        Vec3::new(-HALF_W, -0.02, HALF_D + 0.01),
        Vec3::Z,
    );
    b.finish()
}

/// Builds the solid basin enclosure (dark bed floor + side/back containment walls)
/// and snow-dusted boreal granite shoreline banks around the back and flanks.
#[cold]
#[inline(never)]
pub(crate) fn build_shore_basin_mesh() -> Mesh {
    let mut b = MeshBuilder::new();

    b.push_box(
        Vec3::new(-HALF_W - 0.15, BED_Y - 0.35, -HALF_D - 0.15),
        Vec3::new(HALF_W + 0.15, BED_Y, HALF_D + 0.02),
    );
    b.push_box(
        Vec3::new(-HALF_W - 0.25, BED_Y, -HALF_D - 0.2),
        Vec3::new(-HALF_W, 0.15, HALF_D),
    );
    b.push_box(
        Vec3::new(HALF_W, BED_Y, -HALF_D - 0.2),
        Vec3::new(HALF_W + 0.25, 0.15, HALF_D),
    );

    let nx = 28usize;
    let nz = 10usize;
    let base_idx = (b.vertices.len() / 6) as u32;
    #[inline(never)]
    fn shore_y(x: f64, z: f64) -> f64 {
        let back_t = ((-HALF_D - z) / 2.6).clamp(0.0, 1.0);
        let hill = 1.45 * back_t * back_t
            + 0.42 * back_t * sin(x * 0.65 + 0.4)
            + 0.28 * back_t * cos(x * 1.35 - 0.8);
        0.04 + hill.max(0.0)
    }
    for iz in 0..nz {
        let vz = iz as f64 / (nz - 1) as f64;
        let z = -HALF_D + 0.15 - vz * 2.75;
        for ix in 0..nx {
            let ux = ix as f64 / (nx - 1) as f64;
            let x = (-HALF_W - 0.4) + ux * (2.0 * HALF_W + 0.8);
            let y = shore_y(x, z);
            let eps = 0.12;
            let dy_dx = (shore_y(x + eps, z) - shore_y(x - eps, z)) / (2.0 * eps);
            let dy_dz = (shore_y(x, z + eps) - shore_y(x, z - eps)) / (2.0 * eps);
            let n = Vec3::new(-dy_dx, 1.0, -dy_dz)
                .normalize()
                .unwrap_or(Vec3::Y);
            b.push_vert(Vec3::new(x, y, z), n, [ux as f32, vz as f32], Vec3::X);
        }
    }
    for iz in 0..(nz - 1) {
        for ix in 0..(nx - 1) {
            let a = base_idx + (iz * nx + ix) as u32;
            let b_i = a + 1;
            let c = a + nx as u32;
            let d = c + 1;
            b.indices.extend_from_slice(&[a, b_i, c, b_i, d, c]);
        }
    }

    b.push_quad(
        Vec3::new(HALF_W + 0.4, BED_Y - 0.35, -HALF_D - 2.6),
        Vec3::new(-HALF_W - 0.4, BED_Y - 0.35, -HALF_D - 2.6),
        Vec3::new(-HALF_W - 0.4, 1.6, -HALF_D - 2.6),
        Vec3::new(HALF_W + 0.4, 1.6, -HALF_D - 2.6),
        -Vec3::Z,
    );

    b.finish()
}

/// Builds the dark deep-water surface directly beneath the black ice (and
/// exposed inside steaming open-water leads in Polar Sea mode).
#[cold]
#[inline(never)]
pub(crate) fn build_dark_water_mesh() -> Mesh {
    let mut b = MeshBuilder::new();
    let y = -0.05;
    b.push_quad(
        Vec3::new(-HALF_W, y, HALF_D),
        Vec3::new(HALF_W, y, HALF_D),
        Vec3::new(HALF_W, y, -HALF_D),
        Vec3::new(-HALF_W, y, -HALF_D),
        Vec3::Y,
    );
    b.finish()
}

/// Visual top Y coordinate of the lake ice slab (for placing snow drifts and
/// safe-load objects cleanly on the ice surface).
pub(crate) fn lake_ice_top_y(col: &IceColumn) -> f64 {
    let s = col.state();
    let h_tot = s.total_ice_m();
    if h_tot <= 0.003 {
        return -0.03;
    }
    let fb = s.freeboard_m();
    (0.03 + fb * 1.4).clamp(-0.015, 0.16)
}

/// Builds the dynamic floating ice mesh (lake slab or 2D polar pack).
#[inline(never)]
pub(crate) fn build_ice_cover_mesh(col: &IceColumn, pack: &IcePack, is_polar: bool) -> Mesh {
    if is_polar {
        build_polar_pack_mesh(pack)
    } else {
        build_lake_ice_mesh(col)
    }
}

#[inline(never)]
fn build_lake_ice_mesh(col: &IceColumn) -> Mesh {
    let mut b = MeshBuilder::new();
    let h_tot = col.state().total_ice_m();
    let y_top = lake_ice_top_y(col);
    let vis_thick = if h_tot > 0.003 {
        (0.035 + h_tot * 1.35).clamp(0.035, 0.78)
    } else {
        0.008
    };
    let y_bot = y_top - vis_thick;

    let nx = 24usize;
    let nz = 20usize;
    for iz in 0..nz {
        let v = iz as f64 / (nz - 1) as f64;
        let z = -HALF_D + v * (2.0 * HALF_D);
        for ix in 0..nx {
            let u = ix as f64 / (nx - 1) as f64;
            let x = -HALF_W + u * (2.0 * HALF_W);
            let ripple = 0.004 * sin(x * 1.7 + z * 1.3);
            b.push_vert(
                Vec3::new(x, y_top + ripple, z),
                Vec3::Y,
                [u as f32, v as f32],
                Vec3::X,
            );
        }
    }
    for iz in 0..(nz - 1) {
        for ix in 0..(nx - 1) {
            let a = (iz * nx + ix) as u32;
            let b_i = a + 1;
            let c = a + nx as u32;
            let d = c + 1;
            b.indices.extend_from_slice(&[a, c, b_i, b_i, c, d]);
        }
    }

    b.push_quad(
        Vec3::new(-HALF_W, y_bot, HALF_D + 0.015),
        Vec3::new(HALF_W, y_bot, HALF_D + 0.015),
        Vec3::new(HALF_W, y_top, HALF_D + 0.015),
        Vec3::new(-HALF_W, y_top, HALF_D + 0.015),
        Vec3::Z,
    );
    b.push_quad(
        Vec3::new(HALF_W, y_bot, HALF_D),
        Vec3::new(HALF_W, y_bot, -HALF_D),
        Vec3::new(HALF_W, y_top, -HALF_D),
        Vec3::new(HALF_W, y_top, HALF_D),
        Vec3::X,
    );
    b.push_quad(
        Vec3::new(-HALF_W, y_bot, -HALF_D),
        Vec3::new(-HALF_W, y_bot, HALF_D),
        Vec3::new(-HALF_W, y_top, HALF_D),
        Vec3::new(-HALF_W, y_top, -HALF_D),
        -Vec3::X,
    );
    b.finish()
}

#[inline(never)]
fn build_polar_pack_mesh(pack: &IcePack) -> Mesh {
    let mut b = MeshBuilder::new();
    let ps = pack.state();
    let n = PACK_N;
    let mut pts = Vec::with_capacity(n * n);
    for iz in 0..n {
        let v = iz as f64 / (n - 1) as f64;
        let z = -HALF_D + v * (2.0 * HALF_D);
        for ix in 0..n {
            let u = ix as f64 / (n - 1) as f64;
            let x = -HALF_W + u * (2.0 * HALF_W);
            let idx = iz * n + ix;
            let y = if ps.land[idx] {
                0.55 + 0.25 * sin(z * 1.4 + x * 0.9).abs()
            } else if ps.concentration[idx] < 0.45 {
                -0.14
            } else {
                let base = 0.05 + (ps.thickness[idx] * 0.18).min(0.24);
                let ridge = (ps.ridge_thickness[idx] * 1.65).min(0.92);
                let jag = if ridge > 0.04 {
                    ridge * (0.65 + 0.35 * sin(x * 4.5 + z * 3.8).abs())
                } else {
                    0.0
                };
                base + jag
            };
            pts.push(Vec3::new(x, y, z));
        }
    }

    for iz in 0..n {
        let v = iz as f32 / (n - 1) as f32;
        let iz_b = iz.saturating_sub(1);
        let iz_f = (iz + 1).min(n - 1);
        for ix in 0..n {
            let p = pts[iz * n + ix];
            let pl = pts[iz * n + ix.saturating_sub(1)];
            let pr = pts[iz * n + (ix + 1).min(n - 1)];
            let pb = pts[iz_b * n + ix];
            let pf = pts[iz_f * n + ix];
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let u = ix as f32 / (n - 1) as f32;
            let tang = tx.normalize().unwrap_or(Vec3::X);
            b.push_vert(p, norm, [u, v], tang);
        }
    }
    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b_i = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            b.indices.extend_from_slice(&[a, c, b_i, b_i, c, d]);
        }
    }
    b.finish()
}

/// Builds wind-sculpted snow drifts resting on top of the lake ice.
#[inline(never)]
pub(crate) fn build_snow_drift_mesh(col: &IceColumn, is_polar: bool) -> Mesh {
    let mut b = MeshBuilder::new();
    let snow_d = col.state().snow_depth_m;
    if is_polar || snow_d < 0.005 || col.state().total_ice_m() < 0.005 {
        b.push_box(
            Vec3::new(-0.01, BED_Y - 0.3, -0.01),
            Vec3::new(0.01, BED_Y - 0.28, 0.01),
        );
        return b.finish();
    }

    let y_base = lake_ice_top_y(col);
    let nx = 20usize;
    let nz = 16usize;
    let max_h = (snow_d * 1.65).clamp(0.02, 0.55);

    #[inline(never)]
    fn drift_h(u: f64, v: f64, max_h: f64) -> f64 {
        let wave = 0.55 + 0.28 * sin(u * 6.2 + v * 3.1) + 0.17 * cos(u * 9.4 - v * 5.2);
        let edge_bias = 0.65 + 0.35 * (1.0 - v * 0.65);
        max_h * (wave * edge_bias).clamp(0.15, 1.0)
    }

    for iz in 0..nz {
        let v = iz as f64 / (nz - 1) as f64;
        let z = -HALF_D + 0.1 + v * (2.0 * HALF_D - 0.2);
        for ix in 0..nx {
            let u = ix as f64 / (nx - 1) as f64;
            let x = -HALF_W + 0.1 + u * (2.0 * HALF_W - 0.2);
            let h = drift_h(u, v, max_h);
            let eps = 0.04;
            let dh_dx = (drift_h((u + eps).min(1.0), v, max_h)
                - drift_h((u - eps).max(0.0), v, max_h))
                / (2.0 * eps * 2.0 * HALF_W);
            let dh_dz = (drift_h(u, (v + eps).min(1.0), max_h)
                - drift_h(u, (v - eps).max(0.0), max_h))
                / (2.0 * eps * 2.0 * HALF_D);
            let n = Vec3::new(-dh_dx, 1.0, -dh_dz)
                .normalize()
                .unwrap_or(Vec3::Y);
            b.push_vert(
                Vec3::new(x, y_base + h, z),
                n,
                [u as f32, v as f32],
                Vec3::X,
            );
        }
    }
    for iz in 0..(nz - 1) {
        for ix in 0..(nx - 1) {
            let a = (iz * nx + ix) as u32;
            let b_i = a + 1;
            let c = a + nx as u32;
            let d = c + 1;
            b.indices.extend_from_slice(&[a, c, b_i, b_i, c, d]);
        }
    }
    b.finish()
}
