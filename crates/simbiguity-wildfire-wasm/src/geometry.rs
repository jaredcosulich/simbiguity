//! 3D terrain heightfield, HDR emissive fireline ribbons, instanced conifer
//! canopy, and wind-carried ember geometry for `simbiguity-wildfire-wasm`.

use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin};
use simbiguity_math::{Quat, Vec3};
use simbiguity_render::{InstanceTransform, Mesh};
use simbiguity_wildfire::{CellBurnState, SPOTTING_FLAME_THRESHOLD_M, SPOTTING_WIND_THRESHOLD_M_S};

use crate::presets::{CELL_SIZE_M, GRID_H, GRID_W};
use crate::scenes::WildfireScene;

/// Horizontal scale from world metres (`384 × 288 m`) into render space (`~19.2 × 14.4`).
pub const HORIZ_SCALE: f64 = 1.0 / 20.0;

/// Vertical scale from world elevation metres into render space.
pub const VERT_SCALE: f64 = 1.0 / 16.0;

/// Converts world coordinates `(x_m, y_m, z_m)` into centred 3D render space.
pub fn world_to_render(p: Vec3) -> Vec3 {
    let half_x = 0.5 * (GRID_W as f64) * CELL_SIZE_M;
    let half_z = 0.5 * (GRID_H as f64) * CELL_SIZE_M;
    Vec3::new(
        (p.x - half_x) * HORIZ_SCALE,
        p.y * VERT_SCALE,
        (p.z - half_z) * HORIZ_SCALE,
    )
}

/// Converts a render-space `(rx, rz)` point back into world metres `(x_m, z_m)`.
pub fn render_to_world_xz(rx: f64, rz: f64) -> (f64, f64) {
    let half_x = 0.5 * (GRID_W as f64) * CELL_SIZE_M;
    let half_z = 0.5 * (GRID_H as f64) * CELL_SIZE_M;
    (rx / HORIZ_SCALE + half_x, rz / HORIZ_SCALE + half_z)
}

/// Bilinearly samples terrain elevation (metres) at world coordinates `(x_m, z_m)`.
pub fn sample_terrain_height(ws: &WildfireScene, x_m: f64, z_m: f64) -> f64 {
    let w = GRID_W;
    let h = GRID_H;
    let hs = ws.fire.heights();
    let fx = clamp_f64(x_m / CELL_SIZE_M - 0.5, 0.0, (w - 1) as f64);
    let fz = clamp_f64(z_m / CELL_SIZE_M - 0.5, 0.0, (h - 1) as f64);
    let ix0 = (fx as usize).min(w - 1);
    let iz0 = (fz as usize).min(h - 1);
    let ix1 = (ix0 + 1).min(w - 1);
    let iz1 = (iz0 + 1).min(h - 1);
    let tx = fx - ix0 as f64;
    let tz = fz - iz0 as f64;
    let h00 = hs[iz0 * w + ix0];
    let h10 = hs[iz0 * w + ix1];
    let h01 = hs[iz1 * w + ix0];
    let h11 = hs[iz1 * w + ix1];
    let hx0 = h00 + (h10 - h00) * tx;
    let hx1 = h01 + (h11 - h01) * tx;
    hx0 + (hx1 - hx0) * tz
}

/// Builds the PBR hillside terrain mesh with smooth outward normals and UVs.
pub fn build_terrain_mesh(ws: &WildfireScene) -> Mesh {
    let w = GRID_W;
    let h = GRID_H;
    let mut vertices = Vec::with_capacity(w * h * 6);
    let mut surface = Vec::with_capacity(w * h * 6);
    let mut indices = Vec::with_capacity((w - 1) * (h - 1) * 6);
    let hs = ws.fire.heights();

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        world_to_render(Vec3::new(wx, hs[iz * w + ix], wz))
    };

    for iz in 0..h {
        for ix in 0..w {
            let p = sample_pos(ix, iz);
            let pl = sample_pos(ix.saturating_sub(1), iz);
            let pr = sample_pos((ix + 1).min(w - 1), iz);
            let pb = sample_pos(ix, iz.saturating_sub(1));
            let pf = sample_pos(ix, (iz + 1).min(h - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = ix as f32 / (w - 1) as f32;
            let v = iz as f32 / (h - 1) as f32;
            let tang = tx.normalize().unwrap_or(Vec3::X);
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(h - 1) {
        for ix in 0..(w - 1) {
            let a = (iz * w + ix) as u32;
            let b = a + 1;
            let c = a + w as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds the emissive HDR flame-ribbon overlay mesh lifted by Byram flame length
/// over every active [`CellBurnState::Burning`] cell.
pub fn build_flame_mesh(ws: &WildfireScene) -> Mesh {
    let w = GRID_W;
    let h = GRID_H;
    let burns = ws.fire.burn_states();
    let flames = ws.fire.flame_length_map();
    let heights = ws.fire.heights();
    let wind_x = ws.fire.wind_x();
    let wind_z = ws.fire.wind_z();

    let mut vertices = Vec::new();
    let mut surface = Vec::new();
    let mut indices = Vec::new();

    for iz in 0..h {
        for ix in 0..w {
            let idx = iz * w + ix;
            if burns[idx] != CellBurnState::Burning {
                continue;
            }
            let fl_m = clamp_f64(flames[idx], 0.45, 5.5);
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
            let base = world_to_render(Vec3::new(wx, heights[idx], wz));
            let flame_h = (fl_m * 1.4 + 0.6) * VERT_SCALE;
            let half_w = CELL_SIZE_M * 0.62 * HORIZ_SCALE;
            let tilt_x = clamp_f64(wind_x[idx] * 0.04, -0.35, 0.35) * flame_h;
            let tilt_z = clamp_f64(wind_z[idx] * 0.04, -0.35, 0.35) * flame_h;
            let u = ix as f32 / (w - 1) as f32;
            let v = iz as f32 / (h - 1) as f32;

            // Crossed twin flame ribbons so the glowing front reads from every orbit angle.
            for diag in 0..2 {
                let (dx, dz) = if diag == 0 {
                    (half_w, half_w * 0.35)
                } else {
                    (-half_w * 0.35, half_w)
                };
                let b0 = base + Vec3::new(-dx, 0.02, -dz);
                let b1 = base + Vec3::new(dx, 0.02, dz);
                let tip = base + Vec3::new(tilt_x, flame_h + 0.04, tilt_z);
                let base_v = (vertices.len() / 6) as u32;
                for p in [b0, b1, tip] {
                    vertices
                        .extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, 0.0, 1.0, 0.0]);
                    surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
                }
                indices.extend_from_slice(&[base_v, base_v + 1, base_v + 2]);
                indices.extend_from_slice(&[base_v, base_v + 2, base_v + 1]);
            }
        }
    }

    if indices.is_empty() {
        return Mesh::default();
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds a lightweight 2-tier conifer mesh (trunk + tapered foliage crown)
/// centred at its base `(0, 0, 0)` with unit height `1.0`.
pub fn build_conifer_mesh() -> Mesh {
    let mut vertices = Vec::new();
    let mut surface = Vec::new();
    let mut indices = Vec::new();

    let push_cone = |verts: &mut Vec<f32>,
                     surf: &mut Vec<f32>,
                     inds: &mut Vec<u32>,
                     y0: f64,
                     y1: f64,
                     radius: f64,
                     sides: usize| {
        let apex_idx = (verts.len() / 6) as u32;
        verts.extend_from_slice(&[0.0, y1 as f32, 0.0, 0.0, 1.0, 0.0]);
        surf.extend_from_slice(&[0.5, 1.0, 1.0, 0.0, 0.0, 1.0]);

        let ring_start = (verts.len() / 6) as u32;
        for s in 0..sides {
            let ang = (s as f64) * core::f64::consts::TAU / (sides as f64);
            let ca = cos(ang);
            let sa = sin(ang);
            let x = ca * radius;
            let z = sa * radius;
            let n = Vec3::new(ca, 0.45, sa).normalize().unwrap_or(Vec3::Y);
            verts.extend_from_slice(&[
                x as f32, y0 as f32, z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
            surf.extend_from_slice(&[
                s as f32 / sides as f32,
                0.0,
                -sa as f32,
                0.0,
                ca as f32,
                1.0,
            ]);
        }

        for s in 0..sides {
            let cur = ring_start + s as u32;
            let next = ring_start + ((s + 1) % sides) as u32;
            inds.extend_from_slice(&[apex_idx, next, cur]);
        }
    };

    // Lower broader boughs + upper conifer spire.
    push_cone(
        &mut vertices,
        &mut surface,
        &mut indices,
        0.14,
        0.68,
        0.34,
        5,
    );
    push_cone(
        &mut vertices,
        &mut surface,
        &mut indices,
        0.44,
        1.0,
        0.24,
        5,
    );

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds a tiny octahedron mesh used for glowing wind-carried ember particles.
pub fn build_ember_mesh() -> Mesh {
    let pts = [
        [0.0f32, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    let mut vertices = Vec::with_capacity(pts.len() * 6);
    let mut surface = Vec::with_capacity(pts.len() * 6);
    for p in pts {
        vertices.extend_from_slice(&[p[0], p[1], p[2], p[0], p[1], p[2]]);
        surface.extend_from_slice(&[0.5, 0.5, 1.0, 0.0, 0.0, 1.0]);
    }
    let indices =
        alloc::vec![0, 4, 2, 0, 2, 5, 0, 5, 3, 0, 3, 4, 1, 2, 4, 1, 5, 2, 1, 3, 5, 1, 4, 3,];
    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Deterministic cell hash in `[0, 1]` for tree jitter and ember drift.
#[inline]
fn cell_hash01(ix: usize, iz: usize, salt: u64) -> f64 {
    let mut h = (ix as u64)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add((iz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9))
        ^ salt;
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    ((h >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64))
}

/// Generates instanced conifer transforms over timber and chaparral cells,
/// transitioning tint from lush forest green → orange-lit scorched crown →
/// blackened snag as fuel burns.
pub fn conifer_instances(ws: &WildfireScene) -> Vec<InstanceTransform> {
    let w = GRID_W;
    let h = GRID_H;
    let fuels = ws.fire.fuel_codes();
    let burns = ws.fire.burn_states();
    let heights = ws.fire.heights();
    let mut out = Vec::with_capacity(640);

    for iz in (1..h - 1).step_by(2) {
        for ix in (1..w - 1).step_by(2) {
            let idx = iz * w + ix;
            let code = fuels[idx];
            // Place conifers densely on timber (FM10) and sparse scrub pines on chaparral (FM4/SH5).
            let is_timber = code == 10 || code >= 161;
            let is_shrub = code == 4 || (121..=149).contains(&code);
            if !is_timber && !is_shrub {
                continue;
            }
            let jitter = cell_hash01(ix, iz, 0x72ee_1001);
            if is_shrub && jitter > 0.38 {
                continue;
            }

            let jx = (cell_hash01(ix, iz, 0x11) - 0.5) * CELL_SIZE_M * 1.4;
            let jz = (cell_hash01(ix, iz, 0x22) - 0.5) * CELL_SIZE_M * 1.4;
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M + jx;
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M + jz;
            let wy = heights[idx];

            let base_scale = if is_timber {
                0.56 + 0.34 * cell_hash01(ix, iz, 0x33)
            } else {
                0.30 + 0.20 * cell_hash01(ix, iz, 0x33)
            };

            let (scale, tint) = match burns[idx] {
                CellBurnState::Unburned => {
                    let shade = 0.85 + 0.30 * cell_hash01(ix, iz, 0x44) as f32;
                    let rgb = if is_timber {
                        [0.14 * shade, 0.30 * shade, 0.16 * shade, 1.0]
                    } else {
                        [0.24 * shade, 0.34 * shade, 0.17 * shade, 1.0]
                    };
                    (base_scale, rgb)
                }
                CellBurnState::Burning => (base_scale * 0.92, [0.95, 0.42, 0.10, 1.0]),
                CellBurnState::Burned => (base_scale * 0.55, [0.09, 0.08, 0.08, 1.0]),
            };

            let yaw = cell_hash01(ix, iz, 0x55) * core::f64::consts::TAU;
            out.push(InstanceTransform {
                translation: world_to_render(Vec3::new(wx, wy, wz)),
                rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                scale,
                tint,
            });
        }
    }

    out
}

/// Computes render-space positions of glowing embers lofted downwind from high-flame
/// burning cells (amplified when wind exceeds [`SPOTTING_WIND_THRESHOLD_M_S`]).
pub fn ember_offsets(ws: &WildfireScene) -> Vec<Vec3> {
    let w = GRID_W;
    let h = GRID_H;
    let burns = ws.fire.burn_states();
    let flames = ws.fire.flame_length_map();
    let heights = ws.fire.heights();
    let wind_x = ws.fire.wind_x();
    let wind_z = ws.fire.wind_z();
    let t = ws.fire.state().elapsed_s;
    let mut offsets = Vec::new();

    for iz in 0..h {
        for ix in 0..w {
            let idx = iz * w + ix;
            if burns[idx] != CellBurnState::Burning {
                continue;
            }
            let fl = flames[idx];
            let wx_v = wind_x[idx];
            let wz_v = wind_z[idx];
            let w_speed = (wx_v * wx_v + wz_v * wz_v).sqrt();
            let count =
                if fl >= SPOTTING_FLAME_THRESHOLD_M && w_speed >= SPOTTING_WIND_THRESHOLD_M_S {
                    3
                } else if fl >= 0.7 {
                    1
                } else {
                    0
                };

            let base_x = (ix as f64 + 0.5) * CELL_SIZE_M;
            let base_z = (iz as f64 + 0.5) * CELL_SIZE_M;
            let base_y = heights[idx];

            for k in 0..count {
                let phase = (t * 0.08 + cell_hash01(ix, iz, 0xE0 + k as u64)).fract();
                let drift = phase * (6.0 + w_speed * 4.5);
                let dir_x = if w_speed > 0.1 { wx_v / w_speed } else { 0.0 };
                let dir_z = if w_speed > 0.1 { wz_v / w_speed } else { 0.0 };
                let ex =
                    base_x + dir_x * drift + (cell_hash01(ix, iz, 0xF0 + k as u64) - 0.5) * 6.0;
                let ez =
                    base_z + dir_z * drift + (cell_hash01(ix, iz, 0xA0 + k as u64) - 0.5) * 6.0;
                let ey = base_y + fl * 1.4 + phase * (10.0 + fl * 4.0);
                offsets.push(world_to_render(Vec3::new(ex, ey, ez)));
                if offsets.len() >= 180 {
                    return offsets;
                }
            }
        }
    }

    offsets
}
