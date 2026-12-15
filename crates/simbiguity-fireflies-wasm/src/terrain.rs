//! Meadow terrain elevation, procedural ground and masonry textures, and the
//! dry-stone wall mesh matching `simbiguity_rhythms::LineOccluder`.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, powf, sin};
use simbiguity_math::Vec3;
use simbiguity_render::{Mesh, Texture};
use simbiguity_rhythms::LineOccluder;

#[inline]
pub(crate) fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Gentle rolling elevation of the Smoky Mountains meadow at `(x, z)`, metres.
///
/// Flattens smoothly to `y = 0.0` along the central wall corridor (`|x| <= 1.2`)
/// so the dry-stone wall rests flush at `y = 0.0` and matches `LineOccluder`
/// bounds exactly.
pub fn meadow_height(x: f64, z: f64) -> f64 {
    let raw = 0.22 * sin(x * 0.075 + 0.4) * cos(z * 0.068 - 0.3)
        + 0.14 * cos((x - z) * 0.045)
        + 0.08 * sin((x + z) * 0.11);
    let wall_fade = clamp_f64((x.abs() - 0.8) / 2.2, 0.0, 1.0);
    let edge_rise = clamp_f64(((x * x + z * z).sqrt() - 26.0) / 14.0, 0.0, 1.0);
    raw * wall_fade + edge_rise * edge_rise * 1.4
}

/// Returns whether `(x, z)` lies along the gently curving mown footpath.
pub fn is_on_mown_path(x: f64, z: f64) -> bool {
    let path_center_x = 5.5 + 3.2 * sin(z * 0.09);
    (x - path_center_x).abs() < 1.35
}

/// Builds the rolling meadow terrain mesh covering `[-half_span, half_span]^2`.
pub fn build_terrain_mesh(half_span: f64) -> Mesh {
    const N: usize = 44;
    let mut vertices = Vec::with_capacity(N * N * 6);
    let mut surface = Vec::with_capacity(N * N * 6);
    let mut indices = Vec::with_capacity((N - 1) * (N - 1) * 6);

    let step = (2.0 * half_span) / (N - 1) as f64;
    let sample = |ix: usize, iz: usize| -> Vec3 {
        let x = -half_span + ix as f64 * step;
        let z = -half_span + iz as f64 * step;
        Vec3::new(x, meadow_height(x, z), z)
    };

    for iz in 0..N {
        for ix in 0..N {
            let p = sample(ix, iz);
            let pl = sample(ix.saturating_sub(1), iz);
            let pr = sample((ix + 1).min(N - 1), iz);
            let pb = sample(ix, iz.saturating_sub(1));
            let pf = sample(ix, (iz + 1).min(N - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let tang = tx.normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = ix as f32 / (N - 1) as f32;
            let v = iz as f32 / (N - 1) as f32;
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(N - 1) {
        for ix in 0..(N - 1) {
            let a = (iz * N + ix) as u32;
            let b = a + 1;
            let c = a + N as u32;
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

/// Builds a procedural 64×64 sRGB meadow ground texture (dark loamy grass,
/// a paler mown footpath, and deep woodland floor at the perimeter).
pub fn build_terrain_texture(half_span: f64) -> Texture {
    const SIZE: u32 = 64;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    for iy in 0..SIZE {
        let v = iy as f64 / (SIZE - 1) as f64;
        let z = -half_span + v * 2.0 * half_span;
        for ix in 0..SIZE {
            let u = ix as f64 / (SIZE - 1) as f64;
            let x = -half_span + u * 2.0 * half_span;
            let h = (((ix.wrapping_mul(374_761_393)) ^ (iy.wrapping_mul(668_265_263)))
                .wrapping_mul(1_274_126_177)
                >> 24) as f64
                / 255.0;

            let dist = (x * x + z * z).sqrt();
            let edge_t = clamp_f64((dist - 27.0) / 8.0, 0.0, 1.0);
            let on_path = is_on_mown_path(x, z);

            let (mut r, mut g, mut b) = if on_path {
                (0.28 + 0.06 * h, 0.36 + 0.06 * h, 0.20 + 0.04 * h)
            } else {
                (0.18 + 0.05 * h, 0.34 + 0.08 * h, 0.14 + 0.04 * h)
            };
            // Darken toward the conifer treeline floor.
            r *= 1.0 - 0.52 * edge_t;
            g *= 1.0 - 0.56 * edge_t;
            b *= 1.0 - 0.45 * edge_t;

            let idx = ((iy * SIZE + ix) * 4) as usize;
            pixels[idx] = to_srgb_u8(r);
            pixels[idx + 1] = to_srgb_u8(g);
            pixels[idx + 2] = to_srgb_u8(b);
            pixels[idx + 3] = 255;
        }
    }
    Texture {
        width: SIZE,
        height: SIZE,
        pixels,
        srgb: true,
    }
}

/// Builds a procedural 64×64 weathered Appalachian dry-stone masonry texture.
pub fn build_stone_wall_texture() -> Texture {
    const SIZE: u32 = 64;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    for iy in 0..SIZE {
        let course = iy / 8;
        let mortar_y = iy % 8 == 0;
        let offset = (course % 2) * 8;
        for ix in 0..SIZE {
            let block_x = (ix + offset) / 16;
            let mortar_x = (ix + offset) % 16 == 0;
            let seed = course.wrapping_mul(73_856_093)
                ^ block_x.wrapping_mul(19_349_663)
                ^ (ix / 2).wrapping_mul(83_492_791);
            let stone_tone = ((seed >> 16) & 0xFF) as f64 / 255.0;
            let grain = (((ix * 31 + iy * 17) ^ seed) & 0xFF) as f64 / 255.0;
            let (r, g, b) = if mortar_y || mortar_x {
                (0.09, 0.10, 0.09)
            } else {
                let base = 0.22 + 0.16 * stone_tone + 0.05 * grain;
                let moss = if (course + block_x) % 5 == 0 {
                    0.05
                } else {
                    0.0
                };
                (base * 0.96, base * 0.99 + moss, base * 0.92)
            };
            let idx = ((iy * SIZE + ix) * 4) as usize;
            pixels[idx] = to_srgb_u8(r);
            pixels[idx + 1] = to_srgb_u8(g);
            pixels[idx + 2] = to_srgb_u8(b);
            pixels[idx + 3] = 255;
        }
    }
    Texture {
        width: SIZE,
        height: SIZE,
        pixels,
        srgb: true,
    }
}

/// Builds a box mesh whose local AABB equals `[occluder.min, occluder.max]`
/// when placed at `Mat4::IDENTITY`.
pub fn build_stone_wall_mesh(occluder: &LineOccluder) -> Mesh {
    let (x0, y0, z0) = (
        occluder.min.x as f32,
        occluder.min.y as f32,
        occluder.min.z as f32,
    );
    let (x1, y1, z1) = (
        occluder.max.x as f32,
        occluder.max.y as f32,
        occluder.max.z as f32,
    );
    let (sx, sy, sz) = ((x1 - x0) * 0.5, (y1 - y0) * 0.5, (z1 - z0) * 0.35);

    let mut vertices = Vec::with_capacity(24 * 6);
    let mut surface = Vec::with_capacity(24 * 6);
    let mut indices = Vec::with_capacity(36);

    type QuadFace = ([[f32; 3]; 4], [f32; 3], [f32; 3], [f32; 2]);
    let faces: [QuadFace; 6] = [
        (
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, -1.0],
            [sz, sy],
        ),
        (
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [sz, sy],
        ),
        (
            [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [sx, sz],
        ),
        (
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            [sx, sz],
        ),
        (
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [sx, sy],
        ),
        (
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [0.0, 0.0, -1.0],
            [-1.0, 0.0, 0.0],
            [sx, sy],
        ),
    ];

    for (corners, norm, tang, [us, vs]) in faces {
        let base = (vertices.len() / 6) as u32;
        let uvs = [[0.0, 0.0], [us, 0.0], [us, vs], [0.0, vs]];
        for i in 0..4 {
            let p = corners[i];
            vertices.extend_from_slice(&[p[0], p[1], p[2], norm[0], norm[1], norm[2]]);
            surface.extend_from_slice(&[uvs[i][0], uvs[i][1], tang[0], tang[1], tang[2], 1.0]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

#[inline(never)]
fn to_srgb_u8(linear: f64) -> u8 {
    let x = clamp_f64(linear, 0.0, 1.0);
    let s = if x <= 0.003_130_8 {
        12.92 * x
    } else {
        1.055 * powf(x, 1.0 / 2.4) - 0.055
    };
    clamp_f64(s * 255.0 + 0.5, 0.0, 255.0) as u8
}
