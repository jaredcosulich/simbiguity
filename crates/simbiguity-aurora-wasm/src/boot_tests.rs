//! Boot-time parity, phase breakdown, and same-run cost ratio tests comparing
//! `AuroraView::new` against the pre-optimization legacy boot path
//! (`aurora_view_new_reference`).

use std::slice;
use std::vec;
use std::vec::Vec;

use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraError, DipoleField};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::{Instances, Maps, Material, Mesh, Scene, Texture};

use crate::curtain_mesh::{build_curtain_mesh, rebuild_curtain_mesh_into};
use crate::curtain_texture::{
    CurtainBakeCache, ALT_MAX_KM, ALT_MIN_KM, CURTAIN_TEX_H, CURTAIN_TEX_W,
};
use crate::dipole_mesh::{
    build_dipole_field_lines_mesh, build_particle_trails_mesh, build_uv_sphere,
};
use crate::dipole_scene::{DipoleBottleState, RE_SCALE, TRAIL_LEN};
use crate::dipole_view::DipoleHandles;
use crate::fjord::{
    build_starfield_positions, TERRAIN_N, TERRAIN_TEX_SIZE, X_MAX, X_MIN, Z_MAX, Z_MIN,
};
use crate::fjord_noise::{hash2, smoothstep};
use crate::fjord_view::FjordHandles;
use crate::presets::{
    apply_dipole_lighting, apply_fjord_lighting, preset_camera, preset_curtain_placements,
    PresetKind,
};
use crate::scene::new_aurora_scene;
use crate::spectral::{linear_to_srgb_u8, SpectralPrimaries};
use crate::water::{
    bake_water_normal_map, build_fjord_water_mesh, fill_water_ray_flux, WaterBakeScratch,
    WATER_TEX_SIZE,
};
use crate::AuroraView;

fn value_noise_legacy(x: f64, z: f64) -> f64 {
    let fx = float::floor(x);
    let fz = float::floor(z);
    let ix = fx as i32;
    let iz = fz as i32;
    let tx = x - fx;
    let tz = z - fz;
    let ux = tx * tx * (3.0 - 2.0 * tx);
    let uz = tz * tz * (3.0 - 2.0 * tz);
    let a = hash2(ix, iz);
    let b = hash2(ix + 1, iz);
    let c = hash2(ix, iz + 1);
    let d = hash2(ix + 1, iz + 1);
    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uz
}

fn ridged_fbm_legacy(x: f64, z: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.55;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for _ in 0..4 {
        let n = value_noise_legacy(x * freq, z * freq);
        let ridge = 1.0 - float::abs(2.0 * n - 1.0);
        sum += amp * ridge * ridge;
        norm += amp;
        freq *= 2.07;
        amp *= 0.48;
    }
    sum / norm
}

fn fjord_height_legacy(x: f64, z: f64) -> f64 {
    let channel_cx = 4.2 * float::sin(z * 0.042) - 2.5 * float::cos(z * 0.019);
    let dx = float::abs(x - channel_cx);
    let half_width = 12.5 + 5.0 * smoothstep(-58.0, 26.0, z);
    let wall = smoothstep(half_width * 0.72, half_width + 26.0, dx);
    let headwall = smoothstep(-52.0, -86.0, z);
    let foreground_clear = 1.0 - 0.85 * smoothstep(22.0, 44.0, z);
    let ridge = ridged_fbm_legacy(x * 0.048 + 3.1, z * 0.048 - 1.7);
    let detail = value_noise_legacy(x * 0.14 - 5.2, z * 0.14 + 2.4);
    let flank_h = wall * (10.5 + 15.5 * ridge + 3.2 * detail) * foreground_clear;
    let back_h = headwall * (8.5 + 10.5 * ridge + 2.2 * detail);
    let mountain_h = flank_h.max(back_h);
    if mountain_h < 0.35 {
        -2.8 + 3.0 * (mountain_h / 0.35)
    } else {
        mountain_h - 0.35
    }
}

fn build_srgb_u8_thresholds_legacy() -> Vec<f64> {
    let mut t = Vec::with_capacity(256);
    t.push(0.0);
    let max_bits = 1.0_f64.to_bits();
    let mut lo_start = 0.0_f64.to_bits();
    for k in 1..256usize {
        let target = k as u8;
        let mut lo = lo_start;
        let mut hi = max_bits;
        while lo < hi {
            let mid = lo + ((hi - lo) >> 1);
            if linear_to_srgb_u8(f64::from_bits(mid)) >= target {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        t.push(f64::from_bits(lo));
        lo_start = lo;
    }
    t
}

fn build_fjord_terrain_mesh_legacy() -> Mesh {
    let n = TERRAIN_N;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);
    let pos_at = |ix: usize, iz: usize| -> Vec3 {
        let u = (ix as f64) / ((n - 1) as f64);
        let v = (iz as f64) / ((n - 1) as f64);
        let x = X_MIN + u * (X_MAX - X_MIN);
        let z = Z_MIN + v * (Z_MAX - Z_MIN);
        Vec3::new(x, fjord_height_legacy(x, z), z)
    };
    for iz in 0..n {
        for ix in 0..n {
            let p = pos_at(ix, iz);
            let pl = pos_at(ix.saturating_sub(1), iz);
            let pr = pos_at((ix + 1).min(n - 1), iz);
            let pb = pos_at(ix, iz.saturating_sub(1));
            let pf = pos_at(ix, (iz + 1).min(n - 1));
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
            let u = (ix as f32) / ((n - 1) as f32);
            let v = (iz as f32) / ((n - 1) as f32);
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }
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

fn bake_fjord_terrain_texture_legacy() -> Texture {
    let s = TERRAIN_TEX_SIZE as usize;
    let mut heights = vec![0.0_f64; s * s];
    let dx = (X_MAX - X_MIN) / (s as f64);
    let dz = (Z_MAX - Z_MIN) / (s as f64);
    for iy in 0..s {
        let z = Z_MIN + (iy as f64 + 0.5) * dz;
        for ix in 0..s {
            let x = X_MIN + (ix as f64 + 0.5) * dx;
            heights[iy * s + ix] = fjord_height_legacy(x, z);
        }
    }
    let mut pixels = vec![255u8; s * s * 4];
    let mut px_chunks = pixels.chunks_exact_mut(4);
    for iy in 0..s {
        let z = Z_MIN + (iy as f64 + 0.5) * dz;
        let iy0 = iy.saturating_sub(1);
        let iy1 = (iy + 1).min(s - 1);
        for ix in 0..s {
            let x = X_MIN + (ix as f64 + 0.5) * dx;
            let ix0 = ix.saturating_sub(1);
            let ix1 = (ix + 1).min(s - 1);
            let h = heights[iy * s + ix];
            let hx = (heights[iy * s + ix1] - heights[iy * s + ix0]) / (2.0 * dx);
            let hz = (heights[iy1 * s + ix] - heights[iy0 * s + ix]) / (2.0 * dz);
            let ny = 1.0 / float::sqrt(1.0 + hx * hx + hz * hz);
            let rock_grain = value_noise_legacy(x * 0.55, z * 0.55);
            let micro = value_noise_legacy(x * 1.4 + 9.0, z * 1.4 - 4.0);
            let granite = [
                0.042 + 0.028 * rock_grain,
                0.052 + 0.032 * rock_grain,
                0.074 + 0.038 * rock_grain,
            ];
            let snow = [
                0.56 + 0.14 * micro,
                0.65 + 0.14 * micro,
                0.78 + 0.12 * micro,
            ];
            let elev_snow = smoothstep(1.2, 6.2, h);
            let slope_snow = smoothstep(0.68, 0.88, ny + 0.10 * (rock_grain - 0.5));
            let snow_blend = float::clamp_f64(elev_snow * (0.18 + 0.82 * slope_snow), 0.0, 1.0);
            let shore_ice = (1.0 - smoothstep(0.0, 1.4, float::abs(h))) * 0.45;
            let w_snow = (snow_blend + shore_ice).min(1.0);
            let r = granite[0] * (1.0 - w_snow) + snow[0] * w_snow;
            let g = granite[1] * (1.0 - w_snow) + snow[1] * w_snow;
            let b = granite[2] * (1.0 - w_snow) + snow[2] * w_snow;
            if let Some(px) = px_chunks.next() {
                px[0] = linear_to_srgb_u8(r);
                px[1] = linear_to_srgb_u8(g);
                px[2] = linear_to_srgb_u8(b);
                px[3] = 255;
            }
        }
    }
    Texture {
        width: TERRAIN_TEX_SIZE,
        height: TERRAIN_TEX_SIZE,
        pixels,
        srgb: true,
    }
}

fn bake_earth_oval_texture_legacy(kp_index: f64) -> Texture {
    let w = 256usize;
    let h = 128usize;
    let mut pixels = vec![255u8; w * h * 4];
    let oval_lat = DipoleField::auroral_oval_latitude_deg(kp_index);
    let oval_width = 3.8 + 0.45 * float::clamp_f64(kp_index, 0.0, 9.0);
    let mut px_chunks = pixels.chunks_exact_mut(4);
    for iy in 0..h {
        let v = (iy as f64 + 0.5) / (h as f64);
        let lat_deg = (v - 0.5) * 180.0;
        let abs_lat = float::abs(lat_deg);
        for ix in 0..w {
            let u = (ix as f64 + 0.5) / (w as f64);
            let lon = u * core::f64::consts::TAU;
            let cont = float::sin(lon * 2.0 + 0.4) * float::cos(lat_deg * 0.045)
                + 0.5 * float::sin(lon * 5.0 - lat_deg * 0.07);
            let is_land = cont > 0.35 && abs_lat < 74.0;
            let is_ice = abs_lat > 72.0 + 4.0 * float::sin(lon * 3.0);
            let (mut r, mut g, mut b) = if is_ice {
                (0.32, 0.42, 0.56)
            } else if is_land {
                (0.06, 0.11, 0.10)
            } else {
                (0.025, 0.060, 0.145)
            };
            let dlat = abs_lat - oval_lat;
            let oval = float::exp(-(dlat * dlat) / (2.0 * oval_width * oval_width));
            let shimmer = 0.72 + 0.28 * float::sin(lon * 7.0 + lat_deg * 0.3);
            let glow = oval * shimmer * (0.65 + 0.12 * kp_index);
            r = (r + 0.22 * glow).min(1.0);
            g = (g + 0.98 * glow).min(1.0);
            b = (b + 0.38 * glow).min(1.0);
            if let Some(px) = px_chunks.next() {
                px[0] = linear_to_srgb_u8(r);
                px[1] = linear_to_srgb_u8(g);
                px[2] = linear_to_srgb_u8(b);
                px[3] = 255;
            }
        }
    }
    Texture {
        width: w as u32,
        height: h as u32,
        pixels,
        srgb: true,
    }
}

fn build_fjord_scene_legacy(
    scene: &mut Scene,
    kind: PresetKind,
    sim: &AuroraCurtainSim,
) -> FjordHandles {
    let terrain_tex = scene.add_texture(bake_fjord_terrain_texture_legacy());
    let terrain_mesh = scene.add_mesh(build_fjord_terrain_mesh_legacy());
    let mut terrain_mat = Material::textured(
        Maps {
            albedo: Some(terrain_tex),
            ..Maps::NONE
        },
        0.84,
        0.0,
    );
    terrain_mat.snow = [0.55, 0.85, 0.03, 0.0];
    scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

    let water_tex = scene.add_texture(Texture {
        width: WATER_TEX_SIZE,
        height: WATER_TEX_SIZE,
        pixels: vec![12u8; (WATER_TEX_SIZE * WATER_TEX_SIZE * 4) as usize],
        srgb: true,
    });
    let water_norm = scene.add_texture(bake_water_normal_map());
    let water_mesh = scene.add_mesh(build_fjord_water_mesh());
    let mut water_maps = Maps {
        albedo: Some(water_tex),
        normal: Some(water_norm),
        ..Maps::NONE
    };
    water_maps.uv_scale = [1.0, 1.0];
    water_maps.normal_strength = 0.32;
    let mut water_mat = Material::textured(water_maps, 0.045, 0.0);
    water_mat.clearcoat = 0.95;
    water_mat.clearcoat_roughness = 0.025;
    water_mat.emissive = 2.85;
    scene.add_node(water_mesh, Mat4::IDENTITY, water_mat);

    let star_mesh = scene.add_mesh(build_uv_sphere(1.0, 6, 4));
    let mut star_mat = Material::glow([0.85, 0.92, 1.0], 2.8);
    star_mat.emissive = 2.8;
    scene.instances.push(Instances {
        mesh: star_mesh,
        material: star_mat,
        scale: 0.32,
        offsets: build_starfield_positions(0x57A8_F1E1, 360, 195.0),
    });
    let mut bright_mat = Material::glow([1.0, 0.96, 0.88], 5.5);
    bright_mat.emissive = 5.5;
    scene.instances.push(Instances {
        mesh: star_mesh,
        material: bright_mat,
        scale: 0.48,
        offsets: build_starfield_positions(0x57A8_B817, 65, 190.0),
    });

    let curtain_tex = scene.add_texture(Texture {
        width: CURTAIN_TEX_W,
        height: CURTAIN_TEX_H,
        pixels: vec![0u8; (CURTAIN_TEX_W * CURTAIN_TEX_H * 4) as usize],
        srgb: true,
    });
    let mut curtain_meshes = Vec::new();
    let mut curtain_nodes = Vec::new();
    for (idx, &placement) in preset_curtain_placements(kind).iter().enumerate() {
        let mesh = scene.add_mesh(build_curtain_mesh(sim, placement));
        scene.dynamic_meshes.push(mesh);
        let mut mat = Material::textured(
            Maps {
                albedo: Some(curtain_tex),
                ..Maps::NONE
            },
            0.95,
            0.0,
        );
        mat.alpha = if idx == 0 { 0.24 } else { 0.18 };
        mat.emissive = if idx == 0 { 26.0 } else { 19.0 };
        let node = scene.add_node(mesh, Mat4::IDENTITY, mat);
        curtain_meshes.push((mesh, placement));
        curtain_nodes.push(node);
    }

    let n_rays = sim.state().rays.len();
    FjordHandles {
        curtain_meshes,
        curtain_nodes,
        curtain_tex: Some(curtain_tex),
        water_tex: Some(water_tex),
        base_pos_scratch: Vec::with_capacity(n_rays * 3),
        curtain_cache: CurtainBakeCache::default(),
        water_scratch: WaterBakeScratch::with_capacity(n_rays),
        last_water_key: None,
    }
}

fn build_dipole_scene_legacy(
    scene: &mut Scene,
    kp_index: f64,
    dipole_state: &DipoleBottleState,
) -> DipoleHandles {
    let star_mesh = scene.add_mesh(build_uv_sphere(1.0, 6, 4));
    let mut all_stars = build_starfield_positions(0xD190_1E01, 280, 95.0);
    let mut neg_stars = build_starfield_positions(0xD190_1E02, 160, 95.0);
    for p in &mut neg_stars {
        p.y = -p.y;
    }
    all_stars.extend(neg_stars);
    let mut star_mat = Material::glow([0.86, 0.92, 1.0], 2.5);
    star_mat.emissive = 2.5;
    scene.instances.push(Instances {
        mesh: star_mesh,
        material: star_mat,
        scale: 0.14,
        offsets: all_stars,
    });

    let earth_tex = scene.add_texture(bake_earth_oval_texture_legacy(kp_index));
    let earth_mesh = scene.add_mesh(build_uv_sphere(RE_SCALE, 40, 24));
    let mut earth_mat = Material::textured(
        Maps {
            albedo: Some(earth_tex),
            ..Maps::NONE
        },
        0.55,
        0.0,
    );
    earth_mat.emissive = 0.55;
    scene.add_node(earth_mesh, Mat4::IDENTITY, earth_mat);

    let field_mesh = scene.add_mesh(build_dipole_field_lines_mesh(&DipoleField::earth()));
    let mut field_mat = Material::glow([0.24, 0.72, 1.0], 2.2);
    field_mat.alpha = 0.34;
    scene.add_node(field_mesh, Mat4::IDENTITY, field_mat);

    let trapped_mesh = scene.add_mesh(build_particle_trails_mesh(dipole_state, false));
    scene.dynamic_meshes.push(trapped_mesh);
    let trapped_mat = Material::glow([0.18, 1.0, 0.58], 4.2);
    scene.add_node(trapped_mesh, Mat4::IDENTITY, trapped_mat);

    let loss_mesh = scene.add_mesh(build_particle_trails_mesh(dipole_state, true));
    scene.dynamic_meshes.push(loss_mesh);
    let loss_mat = Material::glow([1.0, 0.28, 0.85], 5.2);
    scene.add_node(loss_mesh, Mat4::IDENTITY, loss_mat);

    let head_mesh = scene.add_mesh(build_uv_sphere(1.0, 10, 8));
    let mut trapped_head_mat = Material::glow([0.35, 1.0, 0.75], 10.0);
    trapped_head_mat.emissive = 10.0;
    let trapped_inst_idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: head_mesh,
        material: trapped_head_mat,
        scale: 0.19,
        offsets: Vec::with_capacity(dipole_state.particles.len()),
    });

    let mut loss_head_mat = Material::glow([1.0, 0.40, 0.92], 12.0);
    loss_head_mat.emissive = 12.0;
    let loss_inst_idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: head_mesh,
        material: loss_head_mat,
        scale: 0.21,
        offsets: Vec::with_capacity(dipole_state.particles.len()),
    });

    apply_dipole_lighting(scene);
    DipoleHandles {
        earth_tex: Some(earth_tex),
        trapped_trail_mesh: Some(trapped_mesh),
        loss_trail_mesh: Some(loss_mesh),
        trapped_inst_idx: Some(trapped_inst_idx),
        loss_inst_idx: Some(loss_inst_idx),
        pts_scratch: Vec::with_capacity(TRAIL_LEN),
        last_earth_kp_bits: Some(kp_index.to_bits()),
    }
}

fn bake_curtain_texture_legacy(
    tex: &mut Texture,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
) -> [f32; 3] {
    let w = CURTAIN_TEX_W as usize;
    let h = CURTAIN_TEX_H as usize;
    let state = sim.state();
    let rays = &state.rays;
    let n_rays = rays.len();
    let model = state.emission_model();
    let mut alt_samples = Vec::with_capacity(h * 5);
    let mut max_chan = 0.25_f64;
    let mut tint_sum = [0.0_f64; 3];
    for iy in 0..h {
        let v = (iy as f64 + 0.5) / (h as f64);
        let alt_km = ALT_MIN_KM + v * (ALT_MAX_KM - ALT_MIN_KM);
        let sample = model.sample(alt_km, 1.0);
        let bottom_fade = float::clamp_f64((v / 0.11).min(1.0), 0.0, 1.0);
        let top_fade = float::clamp_f64(((1.0 - v) / 0.18).min(1.0), 0.0, 1.0);
        let edge_fade = bottom_fade * bottom_fade * bottom_fade * top_fade * top_fade;
        let rgb = primaries.emission_to_linear_rgb(&sample);
        alt_samples.extend_from_slice(&[rgb[0], rgb[1], rgb[2], edge_fade, v]);
        let peak_row = rgb[0].max(rgb[1]).max(rgb[2]) * edge_fade;
        if peak_row * 1.6 > max_chan {
            max_chan = peak_row * 1.6;
        }
        tint_sum[0] += rgb[0] * edge_fade;
        tint_sum[1] += rgb[1] * edge_fade;
        tint_sum[2] += rgb[2] * edge_fade;
    }
    let inv_norm = 1.0 / max_chan.max(1e-6);
    let t = state.time_s;
    let mut ray_weights = Vec::with_capacity(w * 3);
    for ix in 0..w {
        let u = (ix as f64 + 0.5) / (w as f64);
        let rf = u * ((n_rays - 1) as f64);
        let i0 = (rf as usize).min(n_rays - 1);
        let i1 = (i0 + 1).min(n_rays - 1);
        let frac = rf - (i0 as f64);
        let r0 = &rays[i0];
        let r1 = &rays[i1];
        let flux = r0.flux + (r1.flux - r0.flux) * frac;
        let curl = r0.fold_curl + (r1.fold_curl - r0.fold_curl) * frac;
        let ph = r0.alfven_phase + (r1.alfven_phase - r0.alfven_phase) * frac;
        let fine_beam = 0.55
            + 0.30 * float::sin(u * 110.0 + ph * 1.4 + t * 2.1)
            + 0.22 * float::sin(u * 235.0 - t * 3.4 + ph * 0.7);
        let end_taper = float::sin(u * core::f64::consts::PI);
        let smooth_end = end_taper * end_taper;
        let boost = (1.0 + 0.55 * curl + 0.5 * state.substorm_pulse) * fine_beam.max(0.15);
        let weight = flux * boost * smooth_end;
        ray_weights.extend_from_slice(&[weight, u, ph]);
    }
    let mut px_chunks = tex.pixels.chunks_exact_mut(4);
    for alt in alt_samples.chunks_exact(5) {
        let (r0, g0, b0, fade, v) = (alt[0], alt[1], alt[2], alt[3], alt[4]);
        for rw in ray_weights.chunks_exact(3) {
            let (weight, u, ph) = (rw[0], rw[1], rw[2]);
            let vertical_shimmer = 0.85 + 0.15 * float::sin(v * 14.0 - t * 3.2 + u * 30.0 + ph);
            let gain = weight * fade * vertical_shimmer * inv_norm;
            let rr = float::clamp_f64(r0 * gain, 0.0, 1.0);
            let gg = float::clamp_f64(g0 * gain, 0.0, 1.0);
            let bb = float::clamp_f64(b0 * gain, 0.0, 1.0);
            if let Some(px) = px_chunks.next() {
                px[0] = primaries.encode_srgb_u8(rr);
                px[1] = primaries.encode_srgb_u8(gg);
                px[2] = primaries.encode_srgb_u8(bb);
                px[3] = 255;
            }
        }
    }
    let max_t = tint_sum[0].max(tint_sum[1]).max(tint_sum[2]).max(1e-6);
    [
        (tint_sum[0] / max_t) as f32,
        (tint_sum[1] / max_t) as f32,
        (tint_sum[2] / max_t) as f32,
    ]
}

fn bake_water_reflection_texture_legacy(
    tex: &mut Texture,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
) {
    let s = WATER_TEX_SIZE as usize;
    let state = sim.state();
    let rays = &state.rays;
    let n_rays = rays.len();
    let model = state.emission_model();
    let t = state.time_s;
    let unit_strata = [
        primaries.emission_to_linear_rgb(&model.sample(102.0, 1.0)),
        primaries.emission_to_linear_rgb(&model.sample(126.0, 1.0)),
        primaries.emission_to_linear_rgb(&model.sample(235.0, 1.0)),
    ];
    let mut ray_flux = Vec::with_capacity(n_rays);
    fill_water_ray_flux(rays, state.substorm_pulse, &mut ray_flux);
    let mut px_chunks = tex.pixels.chunks_exact_mut(4);
    for iy in 0..s {
        let v = (iy as f64 + 0.5) / (s as f64);
        let wz = -78.0 + v * (46.0 - -78.0);
        for ix in 0..s {
            let u = (ix as f64 + 0.5) / (s as f64);
            let wx = -48.0 + u * (48.0 - -48.0);
            let view = Vec3::new(wx - eye.x, -eye.y, wz - eye.z);
            let vlen = view.length().max(1e-6);
            let vdir = view * (1.0 / vlen);
            let cos_theta = (-vdir.y).clamp(0.02, 1.0);
            let fresnel = 0.22 + 0.78 * float::powf(1.0 - cos_theta, 2.2);
            let ripple_x = 1.4 * float::sin(wz * 0.47 + wx * 0.18 + t * 1.3)
                + 0.7 * float::cos(wx * 0.53 - wz * 0.31 - t * 1.1);
            let ripple_z = 2.0 * float::cos(wz * 0.72 + wx * 0.23 - t * 1.6)
                + 0.9 * float::sin(wx * 0.41 + wz * 1.17 + t * 0.9);
            let refl_y = (-vdir.y).max(0.11);
            let mut accum = [0.006, 0.012, 0.028];
            for (bi, &(sky_y, w_base)) in [(17.0, 0.55), (24.0, 1.15), (34.0, 0.95)]
                .iter()
                .enumerate()
            {
                let weight = w_base * fresnel;
                let unit_c = unit_strata[bi];
                let dist = (sky_y / refl_y).min(125.0);
                let hx = wx + vdir.x * dist + ripple_x;
                let hz = wz + vdir.z * dist + ripple_z;
                let cu = float::clamp_f64((hx / (state.span * 0.65)) + 0.5, 0.0, 1.0);
                let ri = ((cu * ((n_rays - 1) as f64)) as usize).min(n_rays - 1);
                let cz = -26.0 + rays[ri].z * 0.65;
                let dz = hz - cz;
                let env = float::exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
                let ri2 = (n_rays - 1 - ri).min(n_rays - 1);
                let cz2 = -48.0 + rays[ri2].z * 0.65 * 0.85;
                let dz2 = hz - cz2;
                let env2 = 0.82 * float::exp(-(dz2 * dz2) / (2.0 * 26.0 * 26.0));
                let scale = (env + env2) * weight * ray_flux[ri];
                accum[0] += unit_c[0] * scale;
                accum[1] += unit_c[1] * scale;
                accum[2] += unit_c[2] * scale;
            }
            let shimmer = 0.72
                + 0.16 * float::sin(wz * 1.35 + wx * 0.42 - t * 1.9)
                + 0.12 * float::cos(wz * 2.45 - wx * 0.71 + t * 1.3);
            let r = float::clamp_f64(accum[0] * shimmer * 0.55, 0.0, 1.0);
            let g = float::clamp_f64(accum[1] * shimmer * 0.55, 0.0, 1.0);
            let b = float::clamp_f64(accum[2] * shimmer * 0.55, 0.0, 1.0);
            if let Some(px) = px_chunks.next() {
                px[0] = primaries.encode_srgb_u8(r);
                px[1] = primaries.encode_srgb_u8(g);
                px[2] = primaries.encode_srgb_u8(b);
                px[3] = 255;
            }
        }
    }
}

/// Pre-optimization legacy boot reference for parity and same-run speedup tests.
pub(crate) fn aurora_view_new_reference(kind: PresetKind) -> Result<AuroraView, AuroraError> {
    let (kp, e0, shear) = kind.default_params();
    let config = AuroraConfig {
        ray_count: 96,
        kp_index: kp,
        electron_energy_kev: e0,
        shear_rate: shear,
        span: 112.0,
        seed: 0xA050_5A01 ^ ((kind as u64) << 16),
    };
    let mut sim = AuroraCurtainSim::new(config)?;
    for _ in 0..35 {
        sim.step(Seconds(0.1));
    }
    let dipole_state = DipoleBottleState::new();
    let primaries = SpectralPrimaries::compute_with_thresholds(build_srgb_u8_thresholds_legacy());
    let camera = preset_camera(kind);
    let mut scene = new_aurora_scene();
    let (fjord, dipole) = if kind.is_fjord() {
        let mut h = build_fjord_scene_legacy(&mut scene, kind, &sim);
        let aurora_tint = if let Some(tex_id) = h.curtain_tex {
            bake_curtain_texture_legacy(&mut scene.textures[tex_id.0 as usize], &sim, &primaries)
        } else {
            [0.22_f32, 0.96, 0.34]
        };
        for &(mesh_id, placement) in &h.curtain_meshes {
            rebuild_curtain_mesh_into(
                &mut scene.meshes[mesh_id.0 as usize],
                &sim,
                placement,
                &mut h.base_pos_scratch,
            );
        }
        let state = sim.state();
        let base_emissive =
            (16.0 + 2.8 * state.kp_index + 9.0 * state.substorm_pulse).min(46.0) as f32;
        for (idx, &node_id) in h.curtain_nodes.iter().enumerate() {
            if let Some(node) = scene.nodes.get_mut(node_id.0) {
                node.material.emissive = if idx == 0 {
                    base_emissive
                } else {
                    base_emissive * 0.72
                };
            }
        }
        if let Some(tex_id) = h.water_tex {
            bake_water_reflection_texture_legacy(
                &mut scene.textures[tex_id.0 as usize],
                &sim,
                &primaries,
                camera.eye(),
            );
        }
        apply_fjord_lighting(
            &mut scene,
            aurora_tint,
            state.kp_index,
            state.substorm_pulse,
        );
        (h, DipoleHandles::default())
    } else {
        (
            FjordHandles::default(),
            build_dipole_scene_legacy(&mut scene, sim.state().kp_index, &dipole_state),
        )
    };
    Ok(AuroraView::from_built_parts(
        kind,
        sim,
        dipole_state,
        primaries,
        scene,
        camera,
        fjord,
        dipole,
        !kind.is_fjord(),
    ))
}

/// Plan acceptance (`aurora_boot_matches_legacy_boot == 0`):
/// verifies bit-exact equality between the new `AuroraView::new` and
/// `aurora_view_new_reference` across all four presets for fingerprint,
/// encoded frame words, every texture's bytes/metadata, every mesh buffer,
/// and JSON readouts.
#[test]
fn aurora_boot_matches_legacy_boot() {
    let mut diffs = 0usize;
    for kind in [
        PresetKind::Quiet,
        PresetKind::Substorm,
        PresetKind::Sar,
        PresetKind::Dipole,
    ] {
        let mut new_view = AuroraView::new(kind).expect("new aurora view");
        let mut ref_view = aurora_view_new_reference(kind).expect("reference aurora view");

        if new_view.fingerprint() != ref_view.fingerprint() {
            diffs += 1;
        }
        let n_words = new_view.encode(640, 480);
        let r_words = ref_view.encode(640, 480);
        // SAFETY: `commands_ptr` points to `n_words`/`r_words` encoded `u32` words.
        let new_cmd = unsafe { slice::from_raw_parts(new_view.commands_ptr(), n_words) };
        let ref_cmd = unsafe { slice::from_raw_parts(ref_view.commands_ptr(), r_words) };
        if new_cmd != ref_cmd {
            diffs += 1;
        }

        if new_view.scene.textures.len() != ref_view.scene.textures.len() {
            diffs += 1;
        }
        for (nt, rt) in new_view
            .scene
            .textures
            .iter()
            .zip(ref_view.scene.textures.iter())
        {
            if nt.width != rt.width || nt.height != rt.height || nt.srgb != rt.srgb {
                diffs += 1;
            }
            if nt.pixels != rt.pixels {
                diffs += 1;
            }
        }

        if new_view.scene.meshes.len() != ref_view.scene.meshes.len() {
            diffs += 1;
        }
        for (nm, rm) in new_view
            .scene
            .meshes
            .iter()
            .zip(ref_view.scene.meshes.iter())
        {
            let v_eq = nm.vertices.len() == rm.vertices.len()
                && nm
                    .vertices
                    .iter()
                    .zip(rm.vertices.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits());
            let s_eq = nm.surface.len() == rm.surface.len()
                && nm
                    .surface
                    .iter()
                    .zip(rm.surface.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits());
            if !v_eq || !s_eq || nm.indices != rm.indices {
                diffs += 1;
            }
        }

        // SAFETY: `text_ptr` points to `text_len` UTF-8 JSON readout bytes.
        let new_text = unsafe { slice::from_raw_parts(new_view.text_ptr(), new_view.text_len()) };
        let ref_text = unsafe { slice::from_raw_parts(ref_view.text_ptr(), ref_view.text_len()) };
        if new_text != ref_text {
            diffs += 1;
        }
    }
    assert_eq!(
        diffs, 0,
        "new boot diverged from legacy boot in {diffs} check(s)"
    );
}

/// Plan acceptance (`aurora_boot_cost_ratio <= 0.45`):
/// interleaved native same-run ratio of new `AuroraView::new(PresetKind::Quiet)`
/// divided by `aurora_view_new_reference(PresetKind::Quiet)`.
#[test]
#[ignore = "same_run_ratio"]
fn aurora_boot_cost_ratio() {
    use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};

    const ROUNDS: usize = 7;
    const ITERS_PER_ROUND: usize = 3;
    const MAX_RATIO: f64 = 0.45;

    let measurement = measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..ITERS_PER_ROUND {
                let v = AuroraView::new(PresetKind::Quiet).expect("new quiet view");
                std::hint::black_box(v.fingerprint());
            }
        },
        || {
            for _ in 0..ITERS_PER_ROUND {
                let v = aurora_view_new_reference(PresetKind::Quiet).expect("ref quiet view");
                std::hint::black_box(v.fingerprint());
            }
        },
    );

    std::eprintln!(
        "aurora_boot_cost_ratio: median_ratio={:.4}x (target <= {:.2}x) (new={:.3}ms ref={:.3}ms per {} boots)",
        measurement.median_ratio,
        MAX_RATIO,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
        ITERS_PER_ROUND,
    );

    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "aurora_boot_cost_ratio",
    ) {
        panic!("{msg}");
    }
}

/// Diagnostic per-phase wall-time breakdown of `AuroraView::new` vs
/// `aurora_view_new_reference` across every preset so optimization targets
/// the measured top boot phase.
#[test]
#[ignore = "print_only"]
fn aurora_boot_phase_breakdown() {
    use std::time::Instant;

    use crate::curtain_mesh::rebuild_curtain_mesh_into;
    use crate::curtain_texture::bake_curtain_texture;
    use crate::fjord::{bake_fjord_terrain_texture, build_fjord_terrain_mesh};
    use crate::readouts::{format_readouts, ReadoutCache};
    use crate::water::bake_water_reflection_texture;

    const RUNS: usize = 5;
    for kind in [
        PresetKind::Quiet,
        PresetKind::Substorm,
        PresetKind::Sar,
        PresetKind::Dipole,
    ] {
        let mut ref_total_ns = 0u128;
        let mut new_total_ns = 0u128;
        for _ in 0..RUNS {
            let t0 = Instant::now();
            let v_ref = aurora_view_new_reference(kind).expect("ref view");
            ref_total_ns += t0.elapsed().as_nanos();
            std::hint::black_box(v_ref.fingerprint());

            let t1 = Instant::now();
            let v_new = AuroraView::new(kind).expect("new view");
            new_total_ns += t1.elapsed().as_nanos();
            std::hint::black_box(v_new.fingerprint());
        }
        let d = RUNS as f64 * 1e6;
        std::eprintln!(
            "boot_total[{:?}]: ref={:.3}ms new={:.3}ms ratio={:.3}x",
            kind,
            ref_total_ns as f64 / d,
            new_total_ns as f64 / d,
            (new_total_ns as f64) / (ref_total_ns.max(1) as f64),
        );
    }

    // Detailed per-phase breakdown for Quiet (default fjord preset).
    let (kp, e0, shear) = PresetKind::Quiet.default_params();
    let cfg = AuroraConfig {
        ray_count: 96,
        kp_index: kp,
        electron_energy_kev: e0,
        shear_rate: shear,
        span: 112.0,
        seed: 0xA050_5A01,
    };

    let t = Instant::now();
    let mut sim = AuroraCurtainSim::new(cfg).expect("sim");
    let sim_new_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    for _ in 0..35 {
        sim.step(Seconds(0.1));
    }
    let warmup_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    let dipole = DipoleBottleState::new();
    let dipole_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    let prim_ref = SpectralPrimaries::compute_with_thresholds(build_srgb_u8_thresholds_legacy());
    let prim_ref_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&prim_ref);

    let t = Instant::now();
    let prim = SpectralPrimaries::compute();
    let prim_new_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    let scene = new_aurora_scene();
    let look_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&scene);

    let t = Instant::now();
    let tm_ref = build_fjord_terrain_mesh_legacy();
    let tm_ref_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&tm_ref);

    let t = Instant::now();
    let tm_new = build_fjord_terrain_mesh();
    let tm_new_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&tm_new);

    let t = Instant::now();
    let tt_ref = bake_fjord_terrain_texture_legacy();
    let tt_ref_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&tt_ref);

    let t = Instant::now();
    let tt_new = bake_fjord_terrain_texture(&prim);
    let tt_new_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&tt_new);

    let t = Instant::now();
    let wn = bake_water_normal_map();
    let wn_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&wn);

    let t = Instant::now();
    let wm = build_fjord_water_mesh();
    let wm_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&wm);

    let t = Instant::now();
    let stars = build_starfield_positions(0x57A8_F1E1, 360, 195.0);
    let stars_ms = t.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(&stars);

    let mut curtain_tex = Texture {
        width: CURTAIN_TEX_W,
        height: CURTAIN_TEX_H,
        pixels: vec![0u8; (CURTAIN_TEX_W * CURTAIN_TEX_H * 4) as usize],
        srgb: true,
    };
    let mut curtain_cache = CurtainBakeCache::default();
    let t = Instant::now();
    let _ = bake_curtain_texture(&mut curtain_tex, &sim, &prim, &mut curtain_cache);
    let curtain_tex_ms = t.elapsed().as_secs_f64() * 1e3;

    let mut base_pos = Vec::with_capacity(sim.state().rays.len() * 3);
    let t = Instant::now();
    for &placement in preset_curtain_placements(PresetKind::Quiet) {
        let mut m = Mesh::default();
        rebuild_curtain_mesh_into(&mut m, &sim, placement, &mut base_pos);
        std::hint::black_box(&m);
    }
    let curtain_mesh_ms = t.elapsed().as_secs_f64() * 1e3;

    let mut water_tex = Texture {
        width: WATER_TEX_SIZE,
        height: WATER_TEX_SIZE,
        pixels: vec![12u8; (WATER_TEX_SIZE * WATER_TEX_SIZE * 4) as usize],
        srgb: true,
    };
    let mut water_scratch = WaterBakeScratch::with_capacity(sim.state().rays.len());
    let eye = preset_camera(PresetKind::Quiet).eye();
    let t = Instant::now();
    bake_water_reflection_texture(&mut water_tex, &sim, &prim, eye, &mut water_scratch);
    let water_refl_ms = t.elapsed().as_secs_f64() * 1e3;

    let mut ro_cache = ReadoutCache::default();
    let mut ro_out = std::string::String::with_capacity(1024);
    let t = Instant::now();
    format_readouts(
        PresetKind::Quiet,
        &sim,
        Some(&dipole),
        &mut ro_cache,
        &mut ro_out,
    );
    let readouts_ms = t.elapsed().as_secs_f64() * 1e3;

    std::eprintln!(
        "quiet_phases_ms: sim_new={sim_new_ms:.3} warmup={warmup_ms:.3} dipole_state={dipole_ms:.3} prim(ref={prim_ref_ms:.3} new={prim_new_ms:.3}) look={look_ms:.3} terrain_mesh(ref={tm_ref_ms:.3} new={tm_new_ms:.3}) terrain_tex(ref={tt_ref_ms:.3} new={tt_new_ms:.3}) water_norm={wn_ms:.3} water_mesh={wm_ms:.3} stars={stars_ms:.3} curtain_tex={curtain_tex_ms:.3} curtain_mesh={curtain_mesh_ms:.3} water_refl={water_refl_ms:.3} readouts={readouts_ms:.3}"
    );
}
