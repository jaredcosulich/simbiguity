//! Procedural coat/terrain/wood textures, outdoor sky radiance, and environment
//! prop meshes (paddock fence, grass tuft, dust puff) for the 3D paddock view.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{clamp_f64, cos, powf, sin};
use simbiguity_math::Vec3;
use simbiguity_render::{Mesh, Texture};

/// Procedural coat/wood texture edge length in texels.
pub(crate) const COAT_TEX_SIZE: u32 = 64;
/// Terrain albedo texture edge length in texels.
pub(crate) const TERRAIN_TEX_SIZE: u32 = 128;

/// Translates every vertex of `mesh` by `offset` in place.
pub(crate) fn shift_mesh(mesh: &mut Mesh, offset: Vec3) {
    let ox = offset.x as f32;
    let oy = offset.y as f32;
    let oz = offset.z as f32;
    for v in mesh.vertices.chunks_exact_mut(6) {
        v[0] += ox;
        v[1] += oy;
        v[2] += oz;
    }
}

/// Deterministic scalar value noise in `[-1, 1]`.
#[inline]
pub(crate) fn hash_noise(ix: usize, iz: usize, seed: u64) -> f64 {
    let mut h = (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
        ^ seed.wrapping_mul(0x94d0_49bb_1331_11eb);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    let u = ((h >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64));
    u * 2.0 - 1.0
}

/// Converts linear RGB `[0, 1]` to sRGB `u8`.
#[inline]
pub(crate) fn lin_to_srgb_u8(v: f64) -> u8 {
    let c = clamp_f64(v, 0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * powf(c, 1.0 / 2.4) - 0.055
    };
    (clamp_f64(s, 0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Bakes a subtle directional coat/fabric grain texture around neutral white so
/// material tints and microfibre sheen shape the final colour.
pub(crate) fn bake_coat_texture(seed: u64, directional_grain: f64) -> Texture {
    let s = COAT_TEX_SIZE as usize;
    let mut pixels = vec![0u8; s * s * 4];
    for iy in 0..s {
        for ix in 0..s {
            let fine = hash_noise(ix, iy, seed);
            let streak = hash_noise(ix / 3, iy, seed ^ 0x55aa_1234);
            let coarse = hash_noise(ix / 4, iy / 4, seed ^ 0xa55a_9876);
            let delta = 0.035 * fine + directional_grain * streak + 0.045 * coarse;
            let r = clamp_f64(0.92 + delta, 0.72, 1.0);
            let g = clamp_f64(0.91 + delta * 0.95, 0.70, 1.0);
            let b = clamp_f64(0.89 + delta * 0.90, 0.68, 1.0);
            let idx = (iy * s + ix) * 4;
            pixels[idx] = lin_to_srgb_u8(r);
            pixels[idx + 1] = lin_to_srgb_u8(g);
            pixels[idx + 2] = lin_to_srgb_u8(b);
            pixels[idx + 3] = 255;
        }
    }
    Texture {
        width: COAT_TEX_SIZE,
        height: COAT_TEX_SIZE,
        pixels,
        srgb: true,
    }
}

/// Bakes the sunlit paddock terrain texture: packed dirt track down the centre
/// (`v ≈ 0.5`, corresponding to `|z| <= 1.35 m` across `z ∈ [-18, 18]`) blending
/// into lush meadow turf on both shoulders.
pub(crate) fn bake_paddock_terrain_texture() -> Texture {
    let s = TERRAIN_TEX_SIZE as usize;
    let mut pixels = vec![0u8; s * s * 4];
    for iz in 0..s {
        let vz = (iz as f64 + 0.5) / (s as f64);
        let z_world = (vz - 0.5) * 36.0;
        let abs_z = if z_world < 0.0 { -z_world } else { z_world };
        // Smooth transition from packed dirt track (|z| <= 1.25 m) to grassy verge (|z| >= 2.05 m).
        let t_raw = clamp_f64((abs_z - 1.20) / 0.85, 0.0, 1.0);
        let grass_t = t_raw * t_raw * (3.0 - 2.0 * t_raw);
        for ix in 0..s {
            let g1 = hash_noise(ix, iz, 0x101);
            let g2 = hash_noise(ix / 2, iz / 2, 0x202);
            let g3 = hash_noise(ix / 4, iz / 4, 0x303);
            let grain = 0.016 * g1 + 0.020 * g2 + 0.018 * g3;
            let rut = 0.018 * sin(abs_z * 6.5) * (1.0 - grass_t);

            // Warm sun-baked packed dirt track (linear RGB).
            let dirt_r = 0.24 + grain * 1.1 - rut;
            let dirt_g = 0.155 + grain * 0.9 - rut * 0.8;
            let dirt_b = 0.082 + grain * 0.65 - rut * 0.5;

            // Sunlit pasture turf (linear RGB).
            let turf_r = 0.085 + grain * 0.7 + 0.020 * g3;
            let turf_g = 0.175 + grain * 0.9 + 0.028 * g2;
            let turf_b = 0.042 + grain * 0.4;

            let r = dirt_r + (turf_r - dirt_r) * grass_t;
            let g = dirt_g + (turf_g - dirt_g) * grass_t;
            let b = dirt_b + (turf_b - dirt_b) * grass_t;

            let idx = (iz * s + ix) * 4;
            pixels[idx] = lin_to_srgb_u8(r);
            pixels[idx + 1] = lin_to_srgb_u8(g);
            pixels[idx + 2] = lin_to_srgb_u8(b);
            pixels[idx + 3] = 255;
        }
    }
    Texture {
        width: TERRAIN_TEX_SIZE,
        height: TERRAIN_TEX_SIZE,
        pixels,
        srgb: true,
    }
}

/// Bakes a weathered wooden paddock fence texture.
pub(crate) fn bake_wood_texture() -> Texture {
    let s = COAT_TEX_SIZE as usize;
    let mut pixels = vec![0u8; s * s * 4];
    for iy in 0..s {
        for ix in 0..s {
            let grain = 0.03 * hash_noise(ix / 4, iy, 0x77aa) + 0.015 * hash_noise(ix, iy, 0x33cc);
            let idx = (iy * s + ix) * 4;
            pixels[idx] = lin_to_srgb_u8(0.24 + grain);
            pixels[idx + 1] = lin_to_srgb_u8(0.165 + grain * 0.85);
            pixels[idx + 2] = lin_to_srgb_u8(0.105 + grain * 0.65);
            pixels[idx + 3] = 255;
        }
    }
    Texture {
        width: COAT_TEX_SIZE,
        height: COAT_TEX_SIZE,
        pixels,
        srgb: true,
    }
}

/// Builds a wooden paddock fence post-and-rail section (post at origin extending
/// `[0, 1.25 m]` in Y plus two horizontal rails spanning `[0, 3.0 m]` in X).
pub(crate) fn build_fence_section_mesh() -> Mesh {
    let mut post = Mesh::rounded_cuboid(Vec3::new(0.12, 1.30, 0.12), 0.015, 2);
    shift_mesh(&mut post, Vec3::new(0.0, 0.60, 0.0));

    let mut rail_top = Mesh::rounded_cuboid(Vec3::new(3.02, 0.10, 0.05), 0.012, 2);
    shift_mesh(&mut rail_top, Vec3::new(1.5, 1.05, 0.04));

    let mut rail_mid = Mesh::rounded_cuboid(Vec3::new(3.02, 0.10, 0.05), 0.012, 2);
    shift_mesh(&mut rail_mid, Vec3::new(1.5, 0.62, 0.04));

    post.append(&rail_top);
    post.append(&rail_mid);
    post
}

/// Evaluates sunlit outdoor sky radiance (linear RGB) for `SkyIbl`.
pub(crate) fn sky_radiance(dir: Vec3, sun_dir: Vec3) -> [f64; 3] {
    let up = clamp_f64(dir.y, -1.0, 1.0);
    if up < 0.0 {
        let t = clamp_f64(-up, 0.0, 1.0);
        return [
            1.7 * (1.0 - 0.42 * t),
            1.55 * (1.0 - 0.44 * t),
            1.15 * (1.0 - 0.50 * t),
        ];
    }
    let horizon = powf(1.0 - up, 2.5);
    let sun_dot = dir.dot(sun_dir).max(0.0);
    let sun_halo = powf(sun_dot, 18.0) * 4.2;
    let r = 1.9 + 3.4 * horizon + sun_halo * 1.15;
    let g = 3.3 + 2.9 * horizon + sun_halo * 0.96;
    let b = 6.1 + 2.1 * horizon + sun_halo * 0.72;
    [r, g, b]
}

/// Builds a 3-blade grass tuft mesh (`y ∈ [0, 1]`) for `GrassLayer`.
pub(crate) fn build_grass_tuft_mesh() -> Mesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let blades: [(f64, f64, f64, f64); 3] = [
        (0.0, 0.0, 0.0, 1.0),
        (0.032, 0.020, 2.094, 0.86),
        (-0.026, 0.024, 4.188, 0.78),
    ];
    let hw = 0.028;
    for &(ox, oz, yaw, h) in &blades {
        let base = (vertices.len() / 6) as u32;
        let cy = cos(yaw);
        let sy = sin(yaw);
        let right = Vec3::new(cy, 0.0, sy);
        let lean = Vec3::new(-sy, 0.0, cy) * 0.08;
        let normal = Vec3::new(-sy, 0.35, cy).normalize().unwrap_or(Vec3::Y);
        let pts = [
            Vec3::new(ox, 0.0, oz) - right * hw,
            Vec3::new(ox, 0.0, oz) + right * hw,
            Vec3::new(ox, 0.52 * h, oz) - right * (hw * 0.55) + lean * 0.35,
            Vec3::new(ox, 0.52 * h, oz) + right * (hw * 0.55) + lean * 0.35,
            Vec3::new(ox, h, oz) + lean,
        ];
        for p in pts {
            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                normal.x as f32,
                normal.y as f32,
                normal.z as f32,
            ]);
        }
        indices.extend_from_slice(&[
            base,
            base + 1,
            base + 3,
            base,
            base + 3,
            base + 2,
            base + 2,
            base + 3,
            base + 4,
            // Back faces so grass reads solid from every orbit angle.
            base,
            base + 3,
            base + 1,
            base,
            base + 2,
            base + 3,
            base + 2,
            base + 4,
            base + 3,
        ]);
    }
    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Builds a low-poly soft dust puff sphere for instanced touchdown puffs.
pub(crate) fn build_dust_puff_mesh() -> Mesh {
    Mesh::sphere(1.0, 6, 10)
}
