//! Bit-identity, slider-refresh, and interleaved frame-cost ratio tests for
//! the cached, allocation-free `simbiguity-wind-wasm` frame path.

use std::time::Instant;
use std::vec;
use std::vec::Vec;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{clamp_f64, cos, floor, powf, sin, sqrt};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_plants::{GrassConfig, GrassField};
use simbiguity_render::terrain_material::{
    TERRAIN_LAYER_COUNT, TERRAIN_LAYER_GRASS, TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROUGHNESS,
    TERRAIN_LAYER_SCREE, TERRAIN_LAYER_WET_SOIL,
};
use simbiguity_render::{
    attach_layered_ground, bake_terrain_material_atlas, eval_ground_layers, ClipmapConfig,
    GroundFieldSample, GroundLayerWeights, Heightfield, Look, LookFlags, Maps, Material, Mesh,
    Scene, Texture,
};
use simbiguity_wind::WindField;

use crate::cache::WindSampleCache;
use crate::environment::{
    apply_wind_sky, attach_forest_stand, build_grass_layer, update_wind_clipmap,
};
use crate::geometry::{build_grass_tuft_mesh, create_terrain_texture, WIND_TEX_SIZE};
use crate::presets::{
    build_preset_terrain, preset_camera, render_xz_to_world, world_to_render, SceneKind,
    CELL_SIZE_M, GRID_N, METRES_PER_UNIT, WORLD_SPAN_M,
};
use crate::scene::{WindView, SUBSTEP_S};
use crate::streamlines::{build_streamline_meshes, create_streamline_mesh};

/// Uncached baseline terrain texture baker matching the pre-optimization
/// per-frame allocation and direct `WindField` queries.
fn uncached_bake_terrain_texture(view: &mut WindView) {
    let n = WIND_TEX_SIZE;
    let mut pixels = vec![0u8; (n * n * 4) as usize];
    let mean_ref = view.wind_field.state().mean_speed_m_s.max(1.0);
    for py in 0..n {
        let v = (py as f64 + 0.5) / f64::from(n);
        let wz = v * WORLD_SPAN_M;
        let iz = ((wz / CELL_SIZE_M) as usize).min(GRID_N - 1);
        for px_i in 0..n {
            let u = (px_i as f64 + 0.5) / f64::from(n);
            let wx = u * WORLD_SPAN_M;
            let ix = ((wx / CELL_SIZE_M) as usize).min(GRID_N - 1);

            let h = view.wind_field.terrain_height_at(wx, wz);
            let forest = view.terrain.is_forest[iz * GRID_N + ix];
            let vel = view.wind_field.wind_at(Vec3::new(wx, h + 10.0, wz));
            let speed = sqrt(vel.x * vel.x + vel.z * vel.z);
            let gust = view
                .wind_field
                .gust_envelope_at(Vec3::new(wx, h + 10.0, wz));

            let (mut r, mut g, mut b) = if forest {
                (0.14, 0.26, 0.13)
            } else if h > 30.0 {
                let rock = ((h - 30.0) / 24.0).clamp(0.0, 1.0);
                (0.26 + 0.22 * rock, 0.41 + 0.06 * rock, 0.18 + 0.22 * rock)
            } else {
                let hill_tint = (h / 30.0).clamp(0.0, 1.0);
                (
                    0.22 + 0.06 * hill_tint,
                    0.46 - 0.05 * hill_tint,
                    0.16 + 0.04 * hill_tint,
                )
            };

            match view.kind {
                SceneKind::WindOverRidge => {
                    let speed_ratio = (speed / mean_ref).clamp(0.0, 2.0);
                    let boost = ((speed_ratio - 1.0) * 0.55).clamp(-0.25, 0.35);
                    if boost > 0.0 {
                        r += boost * 0.70;
                        g += boost * 0.40;
                        b -= boost * 0.12;
                    } else {
                        r += boost * 0.35;
                        g += boost * 0.15;
                        b -= boost * 0.45;
                    }
                }
                SceneKind::GustyAfternoon => {
                    let g_shift = (gust - 0.5) * 0.42;
                    r += g_shift * 0.65;
                    g += g_shift * 0.85;
                    b += g_shift * 0.35;
                }
                SceneKind::ForestEdge => {
                    let g_shift = (gust - 0.5) * 0.22;
                    r += g_shift * 0.45;
                    g += g_shift * 0.55;
                    b += g_shift * 0.20;
                }
                SceneKind::CalmMorning => {
                    let g_shift = (gust - 0.5) * 0.14;
                    r += g_shift * 0.40;
                    g += g_shift * 0.50;
                    b += g_shift * 0.25;
                }
            }

            let idx = ((py * n + px_i) * 4) as usize;
            pixels[idx] = (r.clamp(0.0, 1.0) * 255.0) as u8;
            pixels[idx + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
            pixels[idx + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
            pixels[idx + 3] = 255;
        }
    }
    if let Some(tex) = view.scene.textures.get_mut(view.terrain_tex.0 as usize) {
        tex.pixels = pixels;
    }
}

/// Uncached baseline streamline builder that allocates fresh `Mesh` and
/// polyline `Vec` buffers every frame.
fn uncached_build_streamline_meshes(view: &mut WindView) {
    let wf = &view.wind_field;
    let phase_s = wf.state().elapsed_s;
    let mut ambient = Mesh::default();
    let mut fast = Mesh::default();
    let mean_speed = wf.state().mean_speed_m_s;
    if mean_speed > 0.15 {
        let z_fracs = [0.16, 0.33, 0.50, 0.67, 0.84];
        let agl_layers = [12.0, 32.0];
        let x_starts = [0.06, 0.42];
        let steps = 20usize;
        let ds_m = 14.0;
        let dash_shift = (phase_s * mean_speed * 0.45) % 80.0;

        for &agl in &agl_layers {
            for &zf in &z_fracs {
                for &xf in &x_starts {
                    let mut p = Vec3::new(
                        xf * WORLD_SPAN_M + (dash_shift * 0.35),
                        0.0,
                        zf * WORLD_SPAN_M,
                    );
                    if p.x >= WORLD_SPAN_M - 10.0 {
                        p.x -= WORLD_SPAN_M * 0.75;
                    }
                    p.y = wf.terrain_height_at(p.x, p.z) + agl;
                    let mut pts = Vec::with_capacity(steps + 1);
                    let mut speed_sum = 0.0;
                    for _ in 0..=steps {
                        if p.x < 4.0
                            || p.x > WORLD_SPAN_M - 4.0
                            || p.z < 4.0
                            || p.z > WORLD_SPAN_M - 4.0
                        {
                            break;
                        }
                        let ground = wf.terrain_height_at(p.x, p.z);
                        if p.y < ground + 2.5 {
                            p.y = ground + 2.5;
                        }
                        let v = wf.wind_at(p);
                        let spd = v.length();
                        pts.push(world_to_render(p));
                        speed_sum += spd;
                        if spd < 0.25 {
                            break;
                        }
                        let dir1 = v * (1.0 / spd);
                        let mid = p + dir1 * (ds_m * 0.5);
                        let v2 = wf.wind_at(mid);
                        let spd2 = v2.length();
                        let dir2 = if spd2 > 0.25 { v2 * (1.0 / spd2) } else { dir1 };
                        p += dir2 * ds_m;
                    }
                    if pts.len() < 3 {
                        continue;
                    }
                    let avg_speed = speed_sum / pts.len() as f64;
                    let target = if avg_speed > mean_speed * 1.18 {
                        &mut fast
                    } else {
                        &mut ambient
                    };
                    let count = pts.len();
                    let base = (target.vertices.len() / 6) as u32;
                    for (i, &pt) in pts.iter().enumerate() {
                        let tang = if i == 0 {
                            pts[1] - pts[0]
                        } else if i + 1 == count {
                            pts[i] - pts[i - 1]
                        } else {
                            pts[i + 1] - pts[i - 1]
                        };
                        let t_dir = tang.normalize().unwrap_or(Vec3::X);
                        let side = t_dir.cross(Vec3::Y).normalize().unwrap_or(Vec3::Z);
                        let normal = side.cross(t_dir).normalize().unwrap_or(Vec3::Y);
                        let frac = i as f64 / (count - 1) as f64;
                        let width_scale = if frac > 0.84 {
                            (1.0 - frac) / 0.16 * 1.9
                        } else {
                            0.35 + 0.65 * frac
                        };
                        let hw = 0.18 * width_scale;
                        let left = pt - side * hw;
                        let right = pt + side * hw;
                        target.vertices.extend_from_slice(&[
                            left.x as f32,
                            left.y as f32,
                            left.z as f32,
                            normal.x as f32,
                            normal.y as f32,
                            normal.z as f32,
                        ]);
                        target.vertices.extend_from_slice(&[
                            right.x as f32,
                            right.y as f32,
                            right.z as f32,
                            normal.x as f32,
                            normal.y as f32,
                            normal.z as f32,
                        ]);
                        target.surface.extend_from_slice(&[
                            frac as f32,
                            0.0,
                            t_dir.x as f32,
                            t_dir.y as f32,
                            t_dir.z as f32,
                            1.0,
                        ]);
                        target.surface.extend_from_slice(&[
                            frac as f32,
                            1.0,
                            t_dir.x as f32,
                            t_dir.y as f32,
                            t_dir.z as f32,
                            1.0,
                        ]);
                    }
                    for i in 0..(count - 1) {
                        let a = base + (i * 2) as u32;
                        let b = a + 1;
                        let c = a + 2;
                        let d = a + 3;
                        target
                            .indices
                            .extend_from_slice(&[a, b, c, b, d, c, a, c, b, b, c, d]);
                    }
                }
            }
        }
    }
    if let Some(m) = view
        .scene
        .meshes
        .get_mut(view.stream_ambient_mesh.0 as usize)
    {
        *m = ambient;
    }
    if let Some(m) = view.scene.meshes.get_mut(view.stream_fast_mesh.0 as usize) {
        *m = fast;
    }
}

/// Runs one uncached baseline substep + visual rebuild on `view`, matching the
/// pre-optimization frame path.
fn uncached_advance_frame(view: &mut WindView, dt: f64) {
    view.wind_field.step(Seconds(dt));
    let wf = &view.wind_field;
    view.grass_field.step_with(dt, |render_pos| {
        let (wx, wz) = render_xz_to_world(render_pos.x, render_pos.z);
        let ground = wf.terrain_height_at(wx, wz);
        wf.wind_at(Vec3::new(wx, ground + 2.0, wz))
    });
    uncached_bake_terrain_texture(view);
    if let Some(grass) = view.scene.grass.as_mut() {
        let mut bend = Vec::new();
        view.grass_field.pack_bend_rgba8(&mut bend);
        grass.bend_texels.clone_from(&bend);
    }
    uncached_build_streamline_meshes(view);
}

/// Verifies the cached, zero-allocation frame path produces bit-identical
/// encoded command words, terrain texture bytes, grass bend texels, and
/// streamline mesh buffers to the uncached baseline across all four presets.
#[test]
fn cached_frame_is_bit_identical_to_uncached_baseline() {
    for kind in [
        SceneKind::CalmMorning,
        SceneKind::GustyAfternoon,
        SceneKind::WindOverRidge,
        SceneKind::ForestEdge,
    ] {
        let mut cached = WindView::new(kind).expect("cached view");
        let mut uncached = WindView::new(kind).expect("uncached view");

        for step in 0..4 {
            cached.advance(SUBSTEP_S);
            uncached_advance_frame(&mut uncached, SUBSTEP_S);

            let cached_words = cached.encode(800, 500).to_vec();
            let uncached_words = uncached.encode(800, 500).to_vec();
            assert_eq!(
                cached_words, uncached_words,
                "encoded command words differed on {kind:?} step {step}"
            );

            assert_eq!(
                cached.scene.textures[cached.terrain_tex.0 as usize].pixels,
                uncached.scene.textures[uncached.terrain_tex.0 as usize].pixels,
                "terrain texture bytes differed on {kind:?} step {step}"
            );

            let g_c = cached.scene.grass.as_ref().expect("cached grass");
            let g_u = uncached.scene.grass.as_ref().expect("uncached grass");
            assert_eq!(
                g_c.bend_texels, g_u.bend_texels,
                "grass bend texels differed on {kind:?} step {step}"
            );

            for mesh_id in [cached.stream_ambient_mesh, cached.stream_fast_mesh] {
                let mc = &cached.scene.meshes[mesh_id.0 as usize];
                let mu = &uncached.scene.meshes[mesh_id.0 as usize];
                assert_eq!(
                    mc.vertices, mu.vertices,
                    "mesh vertices differed on {kind:?}"
                );
                assert_eq!(mc.surface, mu.surface, "mesh surface differed on {kind:?}");
                assert_eq!(mc.indices, mu.indices, "mesh indices differed on {kind:?}");
            }
        }
    }
}

/// Verifies moving the wind speed/direction and roughness sliders refreshes
/// the sample cache so gusts recolour and grass re-bends to match a freshly
/// solved scene.
#[test]
fn wind_and_roughness_sliders_update_gusts_and_grass() {
    let mut view = WindView::new(SceneKind::WindOverRidge).expect("ridge view");
    let tex_before = view.scene.textures[view.terrain_tex.0 as usize]
        .pixels
        .clone();
    let bend_before = view
        .scene
        .grass
        .as_ref()
        .expect("grass")
        .bend_texels
        .clone();

    view.set_wind(22.0, 210.0).expect("set_wind");
    view.advance(0.4);
    let tex_after_wind = view.scene.textures[view.terrain_tex.0 as usize]
        .pixels
        .clone();
    let bend_after_wind = view
        .scene
        .grass
        .as_ref()
        .expect("grass")
        .bend_texels
        .clone();
    assert_ne!(
        tex_before, tex_after_wind,
        "wind slider must recolour gusts"
    );
    assert_ne!(
        bend_before, bend_after_wind,
        "wind slider must re-bend meadow grass"
    );

    view.set_roughness(0.85).expect("set_roughness");
    view.advance(0.4);
    let bend_after_rough = view
        .scene
        .grass
        .as_ref()
        .expect("grass")
        .bend_texels
        .clone();
    assert_ne!(
        bend_after_wind, bend_after_rough,
        "roughness slider must refresh cached friction velocity and grass bend"
    );
}

/// Plan acceptance (`wind_frame_cost_ratio <= 0.5`): prints a stage-by-stage
/// before/after cost table for one ridge-preset frame and verifies the
/// interleaved median ratio of the cached zero-allocation frame to the
/// uncached baseline stays at or below `0.5x`.
#[test]
#[ignore = "same_run_ratio"]
fn wind_frame_cost_ratio() {
    let mut fast = WindView::new(SceneKind::WindOverRidge).expect("fast ridge");
    let mut full = WindView::new(SceneKind::WindOverRidge).expect("full ridge");

    // Warm up both paths.
    fast.advance(SUBSTEP_S);
    let _ = fast.encode(800, 500);
    let _ = fast.write_readouts();
    uncached_advance_frame(&mut full, SUBSTEP_S);
    let _ = full.encode(800, 500);
    let _ = full.write_readouts();

    // Stage-by-stage breakdown averaged across 20 frames for stable readings.
    let iters = 20usize;
    let mut stage_full = WindView::new(SceneKind::WindOverRidge).expect("stage full");
    let mut stage_fast = WindView::new(SceneKind::WindOverRidge).expect("stage fast");
    stage_full.advance(SUBSTEP_S);
    let _ = stage_full.encode(800, 500);
    stage_fast.advance(SUBSTEP_S);
    let _ = stage_fast.encode(800, 500);

    let mut full_wind_ms = 0.0;
    let mut full_grass_ms = 0.0;
    let mut full_bake_ms = 0.0;
    let mut full_bend_ms = 0.0;
    let mut full_stream_ms = 0.0;
    let mut full_encode_ms = 0.0;

    let mut fast_wind_ms = 0.0;
    let mut fast_grass_ms = 0.0;
    let mut fast_bake_ms = 0.0;
    let mut fast_bend_ms = 0.0;
    let mut fast_stream_ms = 0.0;
    let mut fast_encode_ms = 0.0;

    for _ in 0..iters {
        let t0 = Instant::now();
        stage_full.wind_field.step(Seconds(SUBSTEP_S));
        full_wind_ms += t0.elapsed().as_secs_f64() * 1e3;

        let t1 = Instant::now();
        let wf = &stage_full.wind_field;
        stage_full.grass_field.step_with(SUBSTEP_S, |render_pos| {
            let (wx, wz) = render_xz_to_world(render_pos.x, render_pos.z);
            let ground = wf.terrain_height_at(wx, wz);
            wf.wind_at(Vec3::new(wx, ground + 2.0, wz))
        });
        full_grass_ms += t1.elapsed().as_secs_f64() * 1e3;

        let t2 = Instant::now();
        uncached_bake_terrain_texture(&mut stage_full);
        full_bake_ms += t2.elapsed().as_secs_f64() * 1e3;

        let t3 = Instant::now();
        if let Some(grass) = stage_full.scene.grass.as_mut() {
            let mut bend = Vec::new();
            stage_full.grass_field.pack_bend_rgba8(&mut bend);
            grass.bend_texels.clone_from(&bend);
        }
        full_bend_ms += t3.elapsed().as_secs_f64() * 1e3;

        let t4 = Instant::now();
        uncached_build_streamline_meshes(&mut stage_full);
        full_stream_ms += t4.elapsed().as_secs_f64() * 1e3;

        let t5 = Instant::now();
        let _ = core::hint::black_box(stage_full.encode(800, 500));
        full_encode_ms += t5.elapsed().as_secs_f64() * 1e3;

        let f0 = Instant::now();
        stage_fast.wind_field.step(Seconds(SUBSTEP_S));
        fast_wind_ms += f0.elapsed().as_secs_f64() * 1e3;

        let f1 = Instant::now();
        crate::scene::step_grass_cached(
            &stage_fast.wind_field,
            &mut stage_fast.sample_cache,
            &mut stage_fast.grass_field,
            SUBSTEP_S,
        );
        fast_grass_ms += f1.elapsed().as_secs_f64() * 1e3;

        let f2 = Instant::now();
        crate::cache::bake_terrain_texture_cached(
            &mut stage_fast.scene,
            stage_fast.terrain_tex,
            &stage_fast.wind_field,
            &mut stage_fast.sample_cache,
            stage_fast.kind,
        );
        fast_bake_ms += f2.elapsed().as_secs_f64() * 1e3;

        let f3 = Instant::now();
        if let Some(grass) = stage_fast.scene.grass.as_mut() {
            stage_fast
                .grass_field
                .pack_bend_rgba8(&mut grass.bend_texels);
        }
        fast_bend_ms += f3.elapsed().as_secs_f64() * 1e3;

        let f4 = Instant::now();
        if let Some((amb, fast_m)) = crate::scene::split_two_mut(
            &mut stage_fast.scene.meshes,
            stage_fast.stream_ambient_mesh.0 as usize,
            stage_fast.stream_fast_mesh.0 as usize,
        ) {
            crate::streamlines::build_streamline_meshes(
                &stage_fast.wind_field,
                stage_fast.wind_field.state().elapsed_s,
                amb,
                fast_m,
            );
        }
        fast_stream_ms += f4.elapsed().as_secs_f64() * 1e3;

        let f5 = Instant::now();
        let _ = core::hint::black_box(stage_fast.encode(800, 500));
        fast_encode_ms += f5.elapsed().as_secs_f64() * 1e3;
    }

    let n = iters as f64;
    let full_total = (full_wind_ms
        + full_grass_ms
        + full_bake_ms
        + full_bend_ms
        + full_stream_ms
        + full_encode_ms)
        / n;
    let fast_total = (fast_wind_ms
        + fast_grass_ms
        + fast_bake_ms
        + fast_bend_ms
        + fast_stream_ms
        + fast_encode_ms)
        / n;
    std::eprintln!(
        "WIND_STAGE_BREAKDOWN (ms/frame, avg of {iters}) — Ridge preset:\n  \
         wind_step:    before={:.4}  after={:.4}\n  \
         grass_step:   before={:.4}  after={:.4}\n  \
         terrain_bake: before={:.4}  after={:.4}\n  \
         bend_pack:    before={:.4}  after={:.4}\n  \
         streamlines:  before={:.4}  after={:.4}\n  \
         encode:       before={:.4}  after={:.4}\n  \
         total:        before={:.4}  after={:.4}  ratio={:.3}x",
        full_wind_ms / n,
        fast_wind_ms / n,
        full_grass_ms / n,
        fast_grass_ms / n,
        full_bake_ms / n,
        fast_bake_ms / n,
        full_bend_ms / n,
        fast_bend_ms / n,
        full_stream_ms / n,
        fast_stream_ms / n,
        full_encode_ms / n,
        fast_encode_ms / n,
        full_total,
        fast_total,
        fast_total / full_total,
    );

    let measurement = measure_interleaved_ratio(
        9,
        || {
            for _ in 0..8 {
                fast.advance(SUBSTEP_S);
                let _ = core::hint::black_box(fast.encode(800, 500));
            }
        },
        || {
            for _ in 0..8 {
                uncached_advance_frame(&mut full, SUBSTEP_S);
                let _ = core::hint::black_box(full.encode(800, 500));
            }
        },
    );
    std::eprintln!(
        "WIND_FRAME_COST_RATIO: median={:.3}x (range {:.3}x..{:.3}x; fast={:.3} ms vs full={:.3} ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    check_ratio_budget(&measurement, 0.5, true, "wind_frame_cost_ratio")
        .unwrap_or_else(|e| panic!("{e}"));
}

/// Pre-optimization `bake_terrain_material_atlas` baseline (per-texel `powf`
/// sRGB conversion, uncached per-texel `periodic_fbm`, and 9-`sqrt` `rem_euclid`
/// `periodic_worley`) matching `crates/simbiguity-render/src/terrain_atlas.rs`
/// before this branch.
fn legacy_bake_terrain_material_atlas(
    tile_size: u32,
    detail_size: u32,
    seed: u64,
) -> (Texture, Texture, Texture) {
    fn hash_u32(x: u32, y: u32, seed: u32) -> f32 {
        let mut h = x
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add(y.wrapping_mul(0x85EB_CA77))
            .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297A_2D39);
        h ^= h >> 15;
        (h & 0x00FF_FFFF) as f32 * (1.0 / 16_777_215.0)
    }
    fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
        let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    fn linear_to_srgb_u8(c: f32) -> u8 {
        let x = f64::from(c.clamp(0.0, 1.0));
        let s = if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * powf(x, 1.0 / 2.4) - 0.055
        };
        (floor(s.clamp(0.0, 1.0) * 255.0 + 0.5) as u32).min(255) as u8
    }
    fn quantize_u8(v: f32) -> u8 {
        ((f64::from(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255) as u8
    }
    fn periodic_value(u: f32, v: f32, period: u32, seed: u32) -> f32 {
        let p = period.max(2);
        let x = u * (p as f32);
        let y = v * (p as f32);
        let ix = floor(f64::from(x)) as i32;
        let iy = floor(f64::from(y)) as i32;
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        let sx = fx * fx * (3.0 - 2.0 * fx);
        let sy = fy * fy * (3.0 - 2.0 * fy);
        let x0 = ix.rem_euclid(p as i32) as u32;
        let x1 = (ix + 1).rem_euclid(p as i32) as u32;
        let y0 = iy.rem_euclid(p as i32) as u32;
        let y1 = (iy + 1).rem_euclid(p as i32) as u32;
        let a = hash_u32(x0, y0, seed);
        let b = hash_u32(x1, y0, seed);
        let c = hash_u32(x0, y1, seed);
        let d = hash_u32(x1, y1, seed);
        let top = a + (b - a) * sx;
        let bot = c + (d - c) * sx;
        top + (bot - top) * sy
    }
    fn periodic_fbm(u: f32, v: f32, base_period: u32, octaves: u32, seed: u32) -> f32 {
        let mut sum = 0.0f32;
        let mut amp = 0.5f32;
        let mut norm = 0.0f32;
        let mut p = base_period.max(2);
        for o in 0..octaves {
            sum += amp * periodic_value(u, v, p, seed.wrapping_add(o * 131));
            norm += amp;
            p = p.saturating_mul(2);
            amp *= 0.5;
        }
        if norm > 0.0 {
            sum / norm
        } else {
            0.5
        }
    }
    fn periodic_worley(u: f32, v: f32, cells: u32, seed: u32) -> (f32, f32, f32) {
        let c = cells.max(2) as i32;
        let gx = u * c as f32;
        let gy = v * c as f32;
        let ix = floor(f64::from(gx)) as i32;
        let iy = floor(f64::from(gy)) as i32;
        let mut d1 = 9.0f32;
        let mut d2 = 9.0f32;
        let mut best_id = 0.5f32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let cx = (ix + dx).rem_euclid(c) as u32;
                let cy = (iy + dy).rem_euclid(c) as u32;
                let ox = hash_u32(cx, cy, seed);
                let oy = hash_u32(cx, cy, seed.wrapping_add(57));
                let px = ((ix + dx) as f32 + 0.15 + 0.70 * ox) - gx;
                let py = ((iy + dy) as f32 + 0.15 + 0.70 * oy) - gy;
                let d = sqrt(f64::from(px * px + py * py)) as f32;
                if d < d1 {
                    d2 = d1;
                    d1 = d;
                    best_id = hash_u32(cx, cy, seed.wrapping_add(113));
                } else if d < d2 {
                    d2 = d;
                }
            }
        }
        (d1.min(1.0), (d2 - d1).clamp(0.0, 1.0), best_id)
    }
    #[allow(clippy::too_many_arguments)]
    fn bake_nra(
        ts: usize,
        dst_w: usize,
        x0: usize,
        y0: usize,
        strength: f32,
        heights: &[f32],
        roughs: &[f32],
        aos: &[f32],
        out_px: &mut [u8],
    ) {
        for ly in 0..ts {
            let ym = (ly + ts - 1) % ts;
            let yp = (ly + 1) % ts;
            for lx in 0..ts {
                let xm = (lx + ts - 1) % ts;
                let xp = (lx + 1) % ts;
                let gx = (heights[ly * ts + xp] - heights[ly * ts + xm]) * strength;
                let gy = (heights[yp * ts + lx] - heights[ym * ts + lx]) * strength;
                let inv_l = 1.0 / sqrt(f64::from(gx * gx + gy * gy + 1.0)) as f32;
                let nx = (-gx * inv_l).clamp(-1.0, 1.0);
                let ny = (-gy * inv_l).clamp(-1.0, 1.0);
                let li = ly * ts + lx;
                let dst = ((y0 + ly) * dst_w + (x0 + lx)) * 4;
                out_px[dst] = quantize_u8(nx * 0.5 + 0.5);
                out_px[dst + 1] = quantize_u8(ny * 0.5 + 0.5);
                out_px[dst + 2] = quantize_u8(roughs[li]);
                out_px[dst + 3] = quantize_u8(aos[li]);
            }
        }
    }
    #[derive(Clone, Copy)]
    struct Sp(
        u32,
        u32,
        f32,
        bool,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
    );
    const SPECS: [Sp; TERRAIN_LAYER_COUNT] = [
        Sp(
            0, 73, 0.0, false, 0.28, 0.21, 0.21, 0.0, 0.05, 0.78, 0.76, 0.48, 0.10, 0.55, 0.96,
            0.68, 2.4,
        ),
        Sp(
            8, 19, 0.0, false, 0.22, 0.38, 0.18, 0.22, 0.05, 0.84, 0.72, 0.46, -0.12, 0.65, 0.98,
            0.62, 2.4,
        ),
        Sp(
            5, 31, 6.0, true, 0.48, 0.0, 0.12, 0.40, 0.15, 0.99, 0.62, 0.46, 0.08, 0.48, 0.96,
            0.45, 3.4,
        ),
        Sp(
            9, 47, 0.0, false, 0.14, 0.0, 0.12, 0.74, 0.05, 0.99, 0.62, 0.50, -0.14, 0.50, 0.96,
            0.42, 3.4,
        ),
        Sp(
            0, 0, 8.0, false, 0.32, 0.18, 0.10, 0.26, 0.10, 0.80, 0.86, 0.24, 0.08, 0.62, 0.94,
            0.78, 1.6,
        ),
        Sp(
            0, 0, 0.0, false, 0.42, 0.23, 0.13, 0.0, 0.20, 0.88, 0.92, 0.14, -0.14, 0.32, 0.72,
            0.84, 1.6,
        ),
        Sp(
            0, 0, 0.0, false, 0.16, 0.36, 0.18, 0.0, 0.05, 0.72, 0.68, 0.42, 0.14, 0.10, 0.68,
            0.64, 2.4,
        ),
        Sp(
            6, 89, 0.0, false, 0.36, 0.18, 0.12, 0.34, 0.12, 0.95, 0.78, 0.36, -0.08, 0.68, 0.98,
            0.56, 2.4,
        ),
    ];

    let ts = tile_size.clamp(16, 256) as usize;
    let ds = detail_size.clamp(16, 256) as usize;
    let w = ts * 4;
    let h = ts * 2;
    let mut albedo_px = vec![0u8; w * h * 4];
    let mut nra_px = vec![0u8; w * h * 4];
    let mut heights = vec![0.0f32; ts * ts];
    let mut roughs = vec![0.0f32; ts * ts];
    let mut aos = vec![1.0f32; ts * ts];
    let seed32 = (seed ^ (seed >> 32)) as u32;
    let inv = 1.0 / ts as f32;

    for (layer, sp) in SPECS.iter().enumerate() {
        let base = TERRAIN_LAYER_LINEAR_COLOR[layer];
        let base_r = TERRAIN_LAYER_ROUGHNESS[layer];
        let s = seed32.wrapping_add((layer as u32).wrapping_mul(997));
        let x0 = (layer & 3) * ts;
        let y0 = (layer >> 2) * ts;
        for ly in 0..ts {
            let v = (ly as f32 + 0.5) * inv;
            for lx in 0..ts {
                let u = (lx as f32 + 0.5) * inv;
                let n_lo = periodic_fbm(u, v, 4, 3, s);
                let n_hi = periodic_fbm(u, v, 12, 3, s.wrapping_add(41));
                let (feat, cid) = if sp.0 > 0 {
                    let (w_d1, w_edge, w_cid) = periodic_worley(u, v, sp.0, s.wrapping_add(sp.1));
                    let mask = smoothstep(0.04, 0.22, w_edge);
                    let f = if layer == TERRAIN_LAYER_SCREE {
                        (1.0 - w_d1 * 0.75).clamp(0.0, 1.0) * mask
                    } else {
                        mask * (1.0 - w_d1 * 0.35)
                    };
                    (f, w_cid)
                } else {
                    (0.0, 0.5 * (n_lo + n_hi))
                };
                let wave = if sp.2 > 0.0 {
                    let coord = if sp.3 {
                        v + 0.10 * (n_lo - 0.5)
                    } else {
                        u + 0.045 * n_lo
                    };
                    0.5 + 0.5 * sin(f64::from(coord * sp.2 * core::f32::consts::TAU)) as f32
                } else {
                    0.0
                };
                let combined_feat = if sp.0 > 0 && sp.2 > 0.0 {
                    0.60 * feat + 0.40 * wave
                } else if sp.0 > 0 {
                    feat
                } else {
                    wave
                };
                let elev = (sp.4 + sp.5 * n_lo + sp.6 * n_hi + sp.7 * combined_feat)
                    .max(sp.8)
                    .min(sp.9);
                let tone_t = if sp.0 > 0 {
                    0.55 * cid + 0.45 * combined_feat
                } else if sp.2 > 0.0 {
                    wave
                } else {
                    0.60 * n_lo + 0.40 * n_hi
                };
                let mut shade = sp.10 + sp.11 * tone_t;
                let mut add = [0.0f32; 3];
                let mut rough = base_r + sp.12 * (n_hi - 0.5);
                if layer == TERRAIN_LAYER_GRASS {
                    let dry = smoothstep(0.58, 0.85, n_lo);
                    add = [0.045 * dry, 0.020 * dry, 0.0];
                    rough += 0.06 * dry;
                } else if layer == TERRAIN_LAYER_WET_SOIL {
                    let puddle = 1.0 - smoothstep(0.32, 0.56, n_lo);
                    let moss = smoothstep(0.62, 0.84, n_lo) * n_hi;
                    shade *= 1.0 - 0.28 * puddle;
                    add[1] = 0.032 * moss;
                    rough = base_r * (1.0 - 0.55 * puddle) + 0.18 * moss;
                }
                let rgb = [
                    (base[0] * shade + add[0]).min(0.95),
                    (base[1] * shade + add[1]).min(0.96),
                    (base[2] * shade + add[2]).min(0.98),
                ];
                let ao_t = if sp.0 > 0 { feat } else { elev };
                let ao = (sp.15 + (1.0 - sp.15) * ao_t).clamp(0.35, 1.0);
                let li = ly * ts + lx;
                heights[li] = elev;
                roughs[li] = rough.max(sp.13).min(sp.14);
                aos[li] = ao;
                let dst = ((y0 + ly) * w + (x0 + lx)) * 4;
                albedo_px[dst] = linear_to_srgb_u8(rgb[0]);
                albedo_px[dst + 1] = linear_to_srgb_u8(rgb[1]);
                albedo_px[dst + 2] = linear_to_srgb_u8(rgb[2]);
                albedo_px[dst + 3] = quantize_u8(elev);
            }
        }
        bake_nra(ts, w, x0, y0, sp.16, &heights, &roughs, &aos, &mut nra_px);
    }

    let count = ds * ds;
    let mut detail_h = vec![0.0f32; count];
    let mut detail_r = vec![0.5f32; count];
    let mut detail_ao = vec![1.0f32; count];
    let inv_d = 1.0 / ds as f32;
    for y in 0..ds {
        let v = (y as f32 + 0.5) * inv_d;
        for x in 0..ds {
            let u = (x as f32 + 0.5) * inv_d;
            let n1 = periodic_fbm(u, v, 8, 3, seed32.wrapping_add(7_123));
            let (_d1, edge, _) = periodic_worley(u, v, 14, seed32.wrapping_add(9_311));
            let dh = (0.55 * n1 + 0.45 * smoothstep(0.04, 0.26, edge)).clamp(0.0, 1.0);
            let li = y * ds + x;
            detail_h[li] = dh;
            detail_r[li] = (0.5 + (dh - 0.5) * 0.45).clamp(0.0, 1.0);
            detail_ao[li] = (0.76 + 0.24 * dh).clamp(0.55, 1.0);
        }
    }
    let mut detail_px = vec![0u8; count * 4];
    bake_nra(
        ds,
        ds,
        0,
        0,
        2.8,
        &detail_h,
        &detail_r,
        &detail_ao,
        &mut detail_px,
    );
    (
        Texture {
            width: w as u32,
            height: h as u32,
            pixels: albedo_px,
            srgb: true,
        },
        Texture {
            width: w as u32,
            height: h as u32,
            pixels: nra_px,
            srgb: false,
        },
        Texture {
            width: ds as u32,
            height: ds as u32,
            pixels: detail_px,
            srgb: false,
        },
    )
}

/// Uncached pre-optimization `WindGroundHeightfield` baseline.
struct LegacyWindGroundHeightfield<'a> {
    wind_field: &'a WindField,
    terrain: &'a crate::presets::PresetTerrain,
    kind: SceneKind,
}

impl LegacyWindGroundHeightfield<'_> {
    fn sample_world(&self, rx: f64, rz: f64) -> (f64, f32) {
        let (wx, wz) = render_xz_to_world(rx, rz);
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
        let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
        let h_m = self.wind_field.terrain_height_at(cx, cz);
        let base_y = (h_m * crate::presets::VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        if !inside {
            let ox = (wx - cx) / METRES_PER_UNIT;
            let oz = (wz - cz) / METRES_PER_UNIT;
            let fade = clamp_f64(sqrt(ox * ox + oz * oz) / 8.0, 0.0, 1.0);
            let hills =
                (1.8 * sin(rx * 0.032 + rz * 0.025) + 1.1 * cos(rx * 0.058 - rz * 0.044)) * fade;
            return ((base_y + hills).clamp(-3.0, 22.0), 0.44);
        }
        let ix = clamp_f64(cx / CELL_SIZE_M - 0.5, 0.0, (GRID_N - 1) as f64) as usize;
        let iz = clamp_f64(cz / CELL_SIZE_M - 0.5, 0.0, (GRID_N - 1) as f64) as usize;
        let z0 = self.terrain.base_z0[iz * GRID_N + ix];
        let forest_floor = if z0 > 0.25 { 0.62 } else { 0.46 };
        (base_y, forest_floor)
    }
}

impl Heightfield for LegacyWindGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_world(x, z).0
    }
    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.1);
        let (y, moist) = self.sample_world(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let elev_m = (y as f32) * 24.0 + 38.0;
        let ridge_dry = if self.kind == SceneKind::WindOverRidge && elev_m > 95.0 {
            0.22
        } else {
            moist
        };
        let gl = eval_ground_layers(&GroundFieldSample {
            elevation: elev_m,
            slope: (slope * 1.4).clamp(0.0, 1.0),
            moisture: ridge_dry,
            ..GroundFieldSample::default()
        });
        // Reproduces the pre-optimization `fill_slot_layered` cost of calling
        // `pack_far_rgba` (3 `powf` calls per vertex) before `SrgbThresholds`
        // was introduced in `clipmap_layered.rs`.
        let _ = core::hint::black_box(simbiguity_render::pack_far_rgba(
            gl.far_color,
            gl.far_roughness,
        ));
        Some(gl)
    }
}

/// Reproduces the pre-change multi-solve `WindView` boot sequence (still-air
/// `WindField::with_layers` + `set_mean_wind` + optional custom wind/roughness
/// re-solves + unoptimized terrain atlas + uncached clipmap + discarded `t = 0.0`
/// streamline build + 0.6 s warmup).
fn legacy_wind_view_boot(
    kind: SceneKind,
    custom_wind: Option<(f64, f64)>,
    custom_roughness: Option<f64>,
) -> WindView {
    let default_z0 = kind.default_roughness_m();
    let mut terrain = build_preset_terrain(kind, default_z0);
    let mut wind_field = WindField::with_layers(
        GRID_N,
        GRID_N,
        12,
        240.0,
        &terrain.heights,
        CELL_SIZE_M,
        &terrain.base_z0,
        None,
        kind.seed(),
    )
    .expect("legacy still-air wind field");
    wind_field
        .set_turbulence_scale(kind.default_turbulence_scale())
        .expect("turbulence scale");
    wind_field
        .set_mean_wind(kind.default_speed_m_s(), kind.default_from_deg(), 10.0)
        .expect("legacy default mean wind");

    if let Some((speed, dir)) = custom_wind {
        wind_field
            .set_mean_wind(
                speed.clamp(0.0, 30.0),
                ((dir % 360.0) + 360.0) % 360.0,
                10.0,
            )
            .expect("legacy custom wind");
    }
    let final_z0 = if let Some(z0) = custom_roughness {
        let clamped = z0.clamp(0.0002, 2.0);
        terrain = build_preset_terrain(kind, clamped);
        wind_field
            .set_roughness_map(&terrain.base_z0, None)
            .expect("legacy custom roughness");
        clamped
    } else {
        default_z0
    };

    let render_span = WORLD_SPAN_M / METRES_PER_UNIT;
    let half_r = render_span * 0.5;
    let grass_cfg = GrassConfig {
        cols: 20,
        rows: 20,
        origin_xz: Vec2::new(-half_r + 2.0, -half_r + 2.0),
        span_xz: Vec2::new(render_span - 4.0, render_span - 4.0),
        blade_frequency_hz: 2.2,
        damping_ratio: 0.36,
        drag_sensitivity: 0.016,
    };
    let grass_field = GrassField::new(grass_cfg).expect("legacy grass");
    let grass_blades = grass_field.generate_blades(2, kind.seed(), [0.22, 0.48, 0.14], &[]);

    let mut scene = Scene::new();
    Look::teaching(LookFlags {
        probes: false,
        ..LookFlags::ALL
    })
    .apply_to_scene(&mut scene);
    apply_wind_sky(&mut scene, kind);
    let clip_cfg = ClipmapConfig {
        grid_size: 32,
        levels: 5,
        base_spacing: 1.0,
        min_height: -4.0,
        max_height: 28.0,
    };
    let (alb, nra, det) = legacy_bake_terrain_material_atlas(64, 128, 705);
    let alb_id = scene.add_texture(alb);
    let nra_id = scene.add_texture(nra);
    let det_id = scene.add_texture(det);
    let maps = Maps {
        albedo: Some(alb_id),
        metal_rough: Some(nra_id),
        normal: Some(det_id),
        triplanar: true,
        triplanar_scale: 0.35,
        normal_strength: 1.20,
        parallax_scale: 0.045,
        detail_scale: 3.2,
        detail_strength: 0.65,
        macro_variation: 0.16,
        terrain_splat: true,
        ..Maps::NONE
    };
    let t_ground = scene.add_terrain(clip_cfg, Material::textured(maps, 1.0, 0.0));
    t_ground.world_size = 520.0;
    t_ground.clipmap.set_layered_splat(true);
    let legacy_hf = LegacyWindGroundHeightfield {
        wind_field: &wind_field,
        terrain: &terrain,
        kind,
    };
    if let Some(t) = scene.terrain.as_mut() {
        t.clipmap.update_layered(0.0, 0.0, &legacy_hf);
    }
    if custom_roughness.is_some() {
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap.invalidate();
            t.clipmap.update_layered(0.0, 0.0, &legacy_hf);
        }
    }

    let terrain_tex = create_terrain_texture(&mut scene);
    let grass_mesh = scene.add_mesh(build_grass_tuft_mesh());
    let mut amb_mesh = create_streamline_mesh();
    let mut fast_mesh = create_streamline_mesh();
    build_streamline_meshes(&wind_field, 0.0, &mut amb_mesh, &mut fast_mesh);
    let stream_ambient_mesh = scene.add_mesh(amb_mesh);
    let stream_fast_mesh = scene.add_mesh(fast_mesh);
    scene.dynamic_meshes.push(stream_ambient_mesh);
    scene.dynamic_meshes.push(stream_fast_mesh);
    let ambient_ribbon_mat = Material::unlit([0.48, 0.88, 1.0]).with_emissive(1.25);
    let fast_ribbon_mat = Material::unlit([1.0, 0.78, 0.24]).with_emissive(1.65);
    scene.add_node(stream_ambient_mesh, Mat4::IDENTITY, ambient_ribbon_mat);
    scene.add_node(stream_fast_mesh, Mat4::IDENTITY, fast_ribbon_mat);

    attach_forest_stand(&mut scene, &terrain);
    scene.grass = Some(build_grass_layer(
        grass_mesh,
        &grass_field,
        &grass_blades,
        &wind_field,
        &terrain,
    ));

    let sample_cache = WindSampleCache::new(&wind_field, &terrain, grass_field.config());
    let camera = preset_camera(kind);
    let mut view = WindView::from_parts_for_test(
        kind,
        wind_field,
        final_z0,
        terrain,
        grass_field,
        grass_blades,
        sample_cache,
        scene,
        camera,
        terrain_tex,
        stream_ambient_mesh,
        stream_fast_mesh,
    );
    view.advance(0.6);
    view
}

/// Plan acceptance (`wind_boot_solves_the_field_once == 1`): verifies every
/// preset and custom hash configuration executes exactly one mass-consistent
/// wind solve during boot (down from 2 to 4 solves previously).
#[test]
fn wind_boot_solves_the_field_once() {
    for kind in [
        SceneKind::CalmMorning,
        SceneKind::GustyAfternoon,
        SceneKind::WindOverRidge,
        SceneKind::ForestEdge,
    ] {
        let default_view = WindView::new(kind).expect("default view");
        assert_eq!(
            default_view.wind_field.solve_count(),
            1,
            "{kind:?} default boot must solve once"
        );

        let custom_wind = WindView::with_config(
            kind,
            kind.default_speed_m_s() + 4.5,
            (kind.default_from_deg() + 35.0) % 360.0,
            kind.default_roughness_m(),
        )
        .expect("custom wind view");
        assert_eq!(
            custom_wind.wind_field.solve_count(),
            1,
            "{kind:?} custom wind boot must solve once"
        );

        let custom_rough = WindView::with_config(
            kind,
            kind.default_speed_m_s(),
            kind.default_from_deg(),
            0.35,
        )
        .expect("custom roughness view");
        assert_eq!(
            custom_rough.wind_field.solve_count(),
            1,
            "{kind:?} custom roughness boot must solve once"
        );

        let custom_both = WindView::with_config(kind, 18.0, 215.0, 0.45).expect("custom both");
        assert_eq!(
            custom_both.wind_field.solve_count(),
            1,
            "{kind:?} custom wind+roughness boot must solve once"
        );
    }
}

/// Plan acceptance (`wind_boot_matches_legacy_boot == 0`): verifies zero
/// differing encoded frame words, texture bytes, mesh bytes, grass bend texels,
/// and JSON readouts across the 4 presets × {default, custom speed/dir, custom
/// roughness} boot matrix.
#[test]
fn wind_boot_matches_legacy_boot() {
    type BootCase = (&'static str, Option<(f64, f64)>, Option<f64>);
    let mut diffs = 0usize;
    for kind in [
        SceneKind::CalmMorning,
        SceneKind::GustyAfternoon,
        SceneKind::WindOverRidge,
        SceneKind::ForestEdge,
    ] {
        let cases: [BootCase; 3] = [
            ("default", None, None),
            (
                "custom_wind",
                Some((
                    kind.default_speed_m_s() + 4.5,
                    (kind.default_from_deg() + 35.0) % 360.0,
                )),
                None,
            ),
            ("custom_roughness", None, Some(0.35)),
        ];

        for (label, custom_wind, custom_roughness) in cases {
            let speed = custom_wind.map_or(kind.default_speed_m_s(), |(s, _)| s);
            let dir = custom_wind.map_or(kind.default_from_deg(), |(_, d)| d);
            let roughness = custom_roughness.unwrap_or(kind.default_roughness_m());

            let mut fast = if custom_wind.is_none() && custom_roughness.is_none() {
                WindView::new(kind).expect("fast default")
            } else {
                WindView::with_config(kind, speed, dir, roughness).expect("fast custom")
            };
            let mut legacy = legacy_wind_view_boot(kind, custom_wind, custom_roughness);

            assert_eq!(fast.wind_field.solve_count(), 1);
            let expected_legacy_solves =
                2 + u64::from(custom_wind.is_some()) + u64::from(custom_roughness.is_some());
            assert_eq!(legacy.wind_field.solve_count(), expected_legacy_solves);

            let fast_words = fast.encode(800, 500).to_vec();
            let legacy_words = legacy.encode(800, 500).to_vec();
            if fast_words != legacy_words {
                diffs += 1;
            }
            assert_eq!(
                fast_words, legacy_words,
                "frame words differed on {kind:?} ({label})"
            );

            assert_eq!(fast.scene.textures.len(), legacy.scene.textures.len());
            for (i, (ft, lt)) in fast
                .scene
                .textures
                .iter()
                .zip(legacy.scene.textures.iter())
                .enumerate()
            {
                if ft != lt {
                    diffs += 1;
                }
                assert_eq!(ft, lt, "texture {i} differed on {kind:?} ({label})");
            }

            assert_eq!(fast.scene.meshes.len(), legacy.scene.meshes.len());
            for (i, (fm, lm)) in fast
                .scene
                .meshes
                .iter()
                .zip(legacy.scene.meshes.iter())
                .enumerate()
            {
                if fm.vertices != lm.vertices
                    || fm.surface != lm.surface
                    || fm.indices != lm.indices
                {
                    diffs += 1;
                }
                assert_eq!(
                    fm.vertices, lm.vertices,
                    "mesh {i} vertices differed on {kind:?} ({label})"
                );
                assert_eq!(
                    fm.surface, lm.surface,
                    "mesh {i} surface differed on {kind:?} ({label})"
                );
                assert_eq!(
                    fm.indices, lm.indices,
                    "mesh {i} indices differed on {kind:?} ({label})"
                );
            }

            let fg = fast.scene.grass.as_ref().expect("fast grass");
            let lg = legacy.scene.grass.as_ref().expect("legacy grass");
            if fg.bend_texels != lg.bend_texels {
                diffs += 1;
            }
            assert_eq!(
                fg.bend_texels, lg.bend_texels,
                "grass bend differed on {kind:?} ({label})"
            );

            let fast_json = fast.write_readouts().to_string();
            let legacy_json = legacy.write_readouts().to_string();
            if fast_json != legacy_json {
                diffs += 1;
            }
            assert_eq!(
                fast_json, legacy_json,
                "readouts differed on {kind:?} ({label})"
            );
            assert_eq!(
                fast.wind_field.fingerprint(),
                legacy.wind_field.fingerprint()
            );
        }
    }
    assert_eq!(diffs, 0);
}

/// Diagnostic phase breakdown of `WindView` startup across all four presets,
/// printing per-phase milliseconds and MGPCG iteration counts.
#[test]
#[ignore]
fn wind_boot_phase_breakdown() {
    for kind in [
        SceneKind::CalmMorning,
        SceneKind::GustyAfternoon,
        SceneKind::WindOverRidge,
        SceneKind::ForestEdge,
    ] {
        let t0 = Instant::now();
        let terrain = build_preset_terrain(kind, kind.default_roughness_m());
        let terrain_ms = t0.elapsed().as_secs_f64() * 1e3;

        let t1 = Instant::now();
        let mut wf_legacy = WindField::with_layers(
            GRID_N,
            GRID_N,
            12,
            240.0,
            &terrain.heights,
            CELL_SIZE_M,
            &terrain.base_z0,
            None,
            kind.seed(),
        )
        .expect("with_layers");
        let with_layers_ms = t1.elapsed().as_secs_f64() * 1e3;
        let pcg_zero = wf_legacy.last_pcg_iterations();

        let t2 = Instant::now();
        wf_legacy
            .set_mean_wind(kind.default_speed_m_s(), kind.default_from_deg(), 10.0)
            .expect("set_mean_wind");
        let solve2_ms = t2.elapsed().as_secs_f64() * 1e3;
        let pcg_wind = wf_legacy.last_pcg_iterations();

        let t3 = Instant::now();
        let wf_single = WindField::with_layers_and_wind(
            GRID_N,
            GRID_N,
            12,
            240.0,
            &terrain.heights,
            CELL_SIZE_M,
            &terrain.base_z0,
            None,
            kind.default_speed_m_s(),
            kind.default_from_deg(),
            10.0,
            kind.seed(),
        )
        .expect("single");
        let single_field_ms = t3.elapsed().as_secs_f64() * 1e3;
        let pcg_single = wf_single.last_pcg_iterations();

        let t4 = Instant::now();
        let _ = core::hint::black_box(bake_terrain_material_atlas(64, 128, 705));
        let atlas_ms = t4.elapsed().as_secs_f64() * 1e3;

        let t5 = Instant::now();
        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);
        apply_wind_sky(&mut scene, kind);
        let clip_cfg = ClipmapConfig {
            grid_size: 32,
            levels: 5,
            base_spacing: 1.0,
            min_height: -4.0,
            max_height: 28.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 520.0, 0.35, 64, 128, 705);
        let ground_attach_ms = t5.elapsed().as_secs_f64() * 1e3;

        let t6 = Instant::now();
        update_wind_clipmap(&mut scene, &wf_single, &terrain, kind, false);
        let clipmap_ms = t6.elapsed().as_secs_f64() * 1e3;

        let t7 = Instant::now();
        let mut view = WindView::new(kind).expect("new");
        let total_new_ms = t7.elapsed().as_secs_f64() * 1e3;

        let t8 = Instant::now();
        let _ = core::hint::black_box(view.encode(800, 500));
        let _ = core::hint::black_box(view.write_readouts());
        let first_encode_ms = t8.elapsed().as_secs_f64() * 1e3;

        let t9 = Instant::now();
        let mut legacy = legacy_wind_view_boot(kind, None, None);
        let _ = core::hint::black_box(legacy.encode(800, 500));
        let _ = core::hint::black_box(legacy.write_readouts());
        let total_legacy_ms = t9.elapsed().as_secs_f64() * 1e3;

        std::eprintln!(
            "WIND_BOOT_PHASE_BREAKDOWN [{:?}]:\n  \
             terrain={terrain_ms:.3}ms  with_layers(0)={with_layers_ms:.3}ms(pcg={pcg_zero})  \
             set_mean_wind={solve2_ms:.3}ms(pcg={pcg_wind})\n  \
             single_field={single_field_ms:.3}ms(pcg={pcg_single})  \
             atlas_fast={atlas_ms:.3}ms  attach_ground={ground_attach_ms:.3}ms  \
             clipmap={clipmap_ms:.3}ms\n  \
             new_boot={total_new_ms:.3}ms  first_encode={first_encode_ms:.3}ms  \
             legacy_boot+enc={total_legacy_ms:.3}ms  ratio={:.3}x",
            kind,
            (total_new_ms + first_encode_ms) / total_legacy_ms
        );
    }
}

/// Plan acceptance (`wind_boot_cost_ratio <= 0.45`): verifies the interleaved
/// median native ratio of new boot + first encode to legacy boot + first encode
/// on the default Ridge preset stays at or below `0.45x`.
#[test]
#[ignore = "same_run_ratio"]
fn wind_boot_cost_ratio() {
    // Warm up once before timing.
    let mut w_new = WindView::new(SceneKind::WindOverRidge).expect("warmup new");
    let _ = core::hint::black_box(w_new.encode(800, 500));
    let mut w_leg = legacy_wind_view_boot(SceneKind::WindOverRidge, None, None);
    let _ = core::hint::black_box(w_leg.encode(800, 500));

    let measurement = measure_interleaved_ratio(
        9,
        || {
            let mut v = WindView::new(SceneKind::WindOverRidge).expect("new ridge");
            let _ = core::hint::black_box(v.encode(800, 500));
            let _ = core::hint::black_box(v.write_readouts());
        },
        || {
            let mut v = legacy_wind_view_boot(SceneKind::WindOverRidge, None, None);
            let _ = core::hint::black_box(v.encode(800, 500));
            let _ = core::hint::black_box(v.write_readouts());
        },
    );
    std::eprintln!(
        "WIND_BOOT_COST_RATIO: median={:.3}x (range {:.3}x..{:.3}x; new={:.3} ms vs legacy={:.3} ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    check_ratio_budget(&measurement, 0.45, true, "wind_boot_cost_ratio")
        .unwrap_or_else(|e| panic!("{e}"));
}
