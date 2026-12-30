//! Bit-identity, slider-refresh, and interleaved frame-cost ratio tests for
//! the cached, allocation-free `simbiguity-wind-wasm` frame path.

use std::time::Instant;
use std::vec;
use std::vec::Vec;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::geometry::WIND_TEX_SIZE;
use crate::presets::{
    render_xz_to_world, world_to_render, SceneKind, CELL_SIZE_M, GRID_N, WORLD_SPAN_M,
};
use crate::scene::{WindView, SUBSTEP_S};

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
