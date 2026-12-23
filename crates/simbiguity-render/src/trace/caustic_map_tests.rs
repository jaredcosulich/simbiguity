//! Unit and acceptance tests for light-space sun caustic photon mapping
//! (`caustic_frame.rs`, `caustic_map.rs`, `shadow_pass.rs`, `frame.rs`, `integrator.rs`).

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};

use crate::camera::OrbitCamera;
use crate::commands::{Command, CommandBuffer};
use crate::frame::{encode_frame, FrameBuf};
use crate::mesh::Mesh;
use crate::scene::{LightSource, Material, Scene};
use crate::shadow_pass::casts_shadow_for;
use crate::trace::caustic_map::{
    caustic_texture_slot, find_sun_direction, format_caustics_hud, CausticConfig, CausticFrame,
    CausticMap, CausticTextureSlot, CAUSTIC_ACCUM_SCALE,
};
use crate::trace::integrator::trace_radiance;
use crate::trace::scene::TraceScene;

/// Builds a horizontal flat smooth glass pane (`ior`, optional absorption/dispersion)
/// hovering at `y = pane_y` above a wide diffuse receiver floor at `y = 0`.
fn flat_pane_scene(
    pane_half_w: f64,
    pane_y: f64,
    pane_thickness: f64,
    ior: f64,
    attenuation: Option<([f32; 3], f32)>,
    dispersion: f32,
) -> Scene {
    let mut s = Scene::new();
    s.ambient_lux = 0.0;
    s.clear = [0.0, 0.0, 0.0, 1.0];
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));

    let floor_mat = Material::pbr([0.8, 0.8, 0.8], 1.0, 0.0);
    s.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(4.0, 0.1, 4.0)),
        floor_mat,
    );

    let mut glass = Material::pbr([1.0, 1.0, 1.0], 0.0, 0.0)
        .with_transmission(1.0)
        .with_ior(ior as f32)
        .with_dispersion(dispersion);
    if let Some((color, dist)) = attenuation {
        glass = glass.with_attenuation(color, dist);
    }
    s.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, pane_y, 0.0))
            * Mat4::scale(Vec3::new(
                pane_half_w * 2.0,
                pane_thickness,
                pane_half_w * 2.0,
            )),
        glass,
    );
    s.lights.push(LightSource::Sun {
        direction: Vec3::Y,
        lux: 50_000.0,
        color: [1.0, 1.0, 1.0],
    });
    s
}

/// Builds a smooth closed horizontal cylinder along the Z axis centered at `(0, 0, 0)`
/// with smooth radial vertex normals for exact paraxial Snell refraction.
fn smooth_horizontal_cylinder(radius: f64, half_len: f64, segs: usize) -> Mesh {
    let mut vertices = Vec::with_capacity((segs + 1) * 12);
    let mut indices = Vec::with_capacity(segs * 6);
    for i in 0..segs {
        let a = core::f64::consts::TAU * (i as f64) / (segs as f64);
        let nx = a.cos();
        let ny = a.sin();
        let x = radius * nx;
        let y = radius * ny;
        vertices.extend_from_slice(&[
            x as f32,
            y as f32,
            -half_len as f32,
            nx as f32,
            ny as f32,
            0.0,
        ]);
        vertices.extend_from_slice(&[
            x as f32,
            y as f32,
            half_len as f32,
            nx as f32,
            ny as f32,
            0.0,
        ]);
    }
    for i in 0..segs {
        let j = (i + 1) % segs;
        let a0 = (i * 2) as u32;
        let a1 = a0 + 1;
        let b0 = (j * 2) as u32;
        let b1 = b0 + 1;
        // Winding so outward normal is `(cos a, sin a, 0)`.
        indices.extend_from_slice(&[a0, b0, a1, a1, b0, b1]);
    }
    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Required acceptance test (`flat_pane_transmits_fresnel_squared`: `0.9216 ± 1e-4`):
/// normal-incidence sunlight through a smooth `n = 1.5` glass pane without absorption
/// transmits `(1 − 0.04)² = 0.9216`.
#[test]
fn flat_pane_transmits_fresnel_squared() {
    let scene = flat_pane_scene(0.25, 0.20, 0.02, 1.5, None, 0.0);
    let trace = TraceScene::from_scene(&scene);
    let frame = CausticFrame::fit(&scene, Vec3::Y, 128).expect("pane fits caustic frame");
    let map = CausticMap::trace_cpu(&trace, &frame, 1, 0);

    let center = map.ratio_at(Vec3::new(0.0, 0.0, 0.0));
    let expected = 0.9216_f64;
    for (c, &val) in center.iter().enumerate() {
        let err = (f64::from(val) - expected).abs();
        assert!(
            err <= 1e-4,
            "channel {c}: expected {expected} ± 1e-4, got {val} (err {err:.3e})"
        );
    }
}

/// Required acceptance test (`uncovered_texels_read_exactly_one`: `1.0 ± 0`):
/// texels with no glass in the sun's straight path and lookups outside the
/// fitted map return exact `[1.0, 1.0, 1.0]`.
#[test]
fn uncovered_texels_read_exactly_one() {
    let scene = flat_pane_scene(0.15, 0.20, 0.02, 1.5, None, 0.0);
    let trace = TraceScene::from_scene(&scene);
    let frame = CausticFrame::fit(&scene, Vec3::Y, 64).expect("pane fits caustic frame");
    let map = CausticMap::trace_cpu(&trace, &frame, 1, 0);

    // Corner texels lie well outside the `0.30 m` pane inside the padded frame.
    let n = frame.texels as usize;
    for &(ix, iy) in &[(0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)] {
        let r = map.ratio[iy * n + ix];
        assert_eq!(
            r,
            [1.0, 1.0, 1.0],
            "uncovered texel ({ix}, {iy}) must equal 1.0"
        );
    }
    // Outside-frame query returns exact `[1.0, 1.0, 1.0]`.
    assert_eq!(map.ratio_at(Vec3::new(50.0, 0.0, 50.0)), [1.0, 1.0, 1.0]);
}

/// Required acceptance test (`caustic_power_balances_transmittance`: `1.0 ± 1e-6`):
/// integrated map power `Σ ratio · cell_area` equals `(footprint_area − reflected − absorbed)`
/// to within `1e-6` when all refracted photons land inside the map, and exact
/// pre-quantization Beer–Lambert + Fresnel accounting closes to machine precision.
#[test]
fn caustic_power_balances_transmittance() {
    // 1. Clear smooth glass pane: integrated fixed-point map power balances
    //    `(footprint_area - reflected - absorbed)` within `1e-6`.
    let clear_scene = flat_pane_scene(0.25, 0.20, 0.02, 1.5, None, 0.0);
    let clear_trace = TraceScene::from_scene(&clear_scene);
    let clear_frame = CausticFrame::fit(&clear_scene, Vec3::Y, 128).expect("pane fits frame");
    let clear_map = CausticMap::trace_cpu(&clear_trace, &clear_frame, 1, 0);

    let integrated = clear_map.integrated_power();
    for (c, &power) in integrated.iter().enumerate() {
        assert!(
            clear_map.stats.escaped[c].abs() < 1e-12,
            "channel {c} should have zero escaped photons, got {}",
            clear_map.stats.escaped[c]
        );
        let expected_power = clear_map.stats.footprint_area
            - clear_map.stats.reflected[c]
            - clear_map.stats.absorbed[c];
        let balance = power / expected_power;
        let err = (balance - 1.0).abs();
        assert!(
            err <= 1e-6,
            "channel {c}: power balance {balance:.9} differed from 1.0 by {err:.3e} (> 1e-6)"
        );
    }

    // 2. Absorbing green glass pane: Beer–Lambert + Fresnel + deposited power
    //    sum exactly to footprint_area, and quantized map stays within 1 ULP.
    let abs_scene = flat_pane_scene(0.25, 0.20, 0.02, 1.5, Some(([0.35, 0.85, 0.45], 0.04)), 0.0);
    let abs_trace = TraceScene::from_scene(&abs_scene);
    let abs_frame = CausticFrame::fit(&abs_scene, Vec3::Y, 128).expect("pane fits frame");
    let abs_map = CausticMap::trace_cpu(&abs_trace, &abs_frame, 1, 0);
    let abs_int = abs_map.integrated_power();
    for (c, &power) in abs_int.iter().enumerate() {
        let total = abs_map.stats.deposited[c]
            + abs_map.stats.reflected[c]
            + abs_map.stats.absorbed[c]
            + abs_map.stats.escaped[c];
        assert!(
            (total / abs_map.stats.footprint_area - 1.0).abs() <= 1e-12,
            "channel {c}: exact energy conservation failed"
        );
        let expected =
            abs_map.stats.footprint_area - abs_map.stats.reflected[c] - abs_map.stats.absorbed[c];
        assert!(
            (power / expected - 1.0).abs() <= 1.0 / f64::from(CAUSTIC_ACCUM_SCALE),
            "channel {c}: quantized power drift exceeded 1 ULP"
        );
    }
}

/// Required acceptance test (`water_cylinder_focuses_at_two_radii`: `2.0 ± 0.06`):
/// paraxial sunlight (`|x| ≤ 0.2 R`) through a smooth water cylinder (`n = 1.333`)
/// focuses to peak irradiance at distance `f / R = n / (2(n − 1)) = 2.0015 ± 0.06`
/// below the cylinder axis.
#[test]
fn water_cylinder_focuses_at_two_radii() {
    let radius = 0.05;
    let half_len = 0.20;
    let cyl_mesh = smooth_horizontal_cylinder(radius, half_len, 128);
    let cube_mesh = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
    let water = Material::pbr([1.0, 1.0, 1.0], 0.0, 0.0)
        .with_transmission(1.0)
        .with_ior(1.333);
    let matte = Material::pbr([0.8, 0.8, 0.8], 1.0, 0.0);

    // Sweep receiver planes from `1.70 R` to `2.30 R` below the cylinder axis,
    // using an opaque paraxial slit aperture (`|x| ≤ 0.2 R`) above the cylinder.
    let mut best_ratio_d = 0.0;
    let mut best_peak = -1.0f32;
    let slit_half = 0.2 * radius;

    for step in 0..=30 {
        let d_over_r = 1.70 + (step as f64) * 0.02;
        let plane_y = -d_over_r * radius;
        let mut s = Scene::new();
        let cyl = s.add_mesh(cyl_mesh.clone());
        let cube = s.add_mesh(cube_mesh.clone());
        s.add_node(cyl, Mat4::IDENTITY, water);
        // Opaque receiver plane at `y = plane_y`.
        s.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, plane_y - 0.005, 0.0))
                * Mat4::scale(Vec3::new(0.5, 0.01, 0.5)),
            matte,
        );
        // Opaque paraxial slit baffles at `y = +1.4 R` leaving `|x| <= 0.2 R` open.
        for sign in [-1.0, 1.0] {
            let baffle_w = 0.20;
            let cx = sign * (slit_half + 0.5 * baffle_w);
            s.add_node(
                cube,
                Mat4::translation(Vec3::new(cx, radius * 1.4, 0.0))
                    * Mat4::scale(Vec3::new(baffle_w, 0.005, 0.5)),
                matte,
            );
        }
        let trace = TraceScene::from_scene(&s);
        let frame = CausticFrame {
            sun_dir: Vec3::Y,
            u_axis: Vec3::X,
            v_axis: Vec3::Z,
            u_min: -0.06,
            v_min: -0.06,
            span_u: 0.12,
            span_v: 0.12,
            w_emit: 0.25,
            texels: 128,
            revision: 1,
        };
        let map = CausticMap::trace_cpu(&trace, &frame, 2, 7);
        let peak = map.ratio_at(Vec3::new(0.0, plane_y, 0.0))[1];
        if peak > best_peak {
            best_peak = peak;
            best_ratio_d = d_over_r;
        }
    }

    assert!(
        best_peak > 2.0,
        "paraxial water cylinder must focus light above 2.0x, got peak {best_peak:.3}"
    );
    let err = (best_ratio_d - 2.0).abs();
    assert!(
        err <= 0.06,
        "water cylinder peak focus at {best_ratio_d:.3} R, expected 2.0 ± 0.06 R (err {err:.3})"
    );
}

/// Required acceptance test (`caustic_map_bit_identical_twice`: `0 ± 0`):
/// two CPU traces with the same seed produce 0 differing `u32` accumulator words.
#[test]
fn caustic_map_bit_identical_twice() {
    let scene = flat_pane_scene(0.22, 0.20, 0.025, 1.52, Some(([0.2, 0.8, 0.2], 0.04)), 0.02);
    let trace = TraceScene::from_scene(&scene);
    let frame = CausticFrame::fit(&scene, Vec3::new(0.3, 1.0, 0.2), 64).expect("frame fits");
    let a = CausticMap::trace_cpu(&trace, &frame, 4, 1337);
    let b = CausticMap::trace_cpu(&trace, &frame, 4, 1337);

    let diffs = a
        .accum
        .iter()
        .zip(b.accum.iter())
        .filter(|(x, y)| x != y)
        .count();
    assert_eq!(
        diffs, 0,
        "expected 0 differing u32 accumulator words, got {diffs}"
    );
    assert_eq!(a.ratio, b.ratio);
}

/// Required acceptance test (`photo_sun_through_pane_matches_fresnel`: `0.9216 ± 0.002`):
/// path-traced direct sun radiance behind a smooth `n = 1.5` pane matches the
/// unobstructed floor radiance multiplied by `(1 − 0.04)² = 0.9216`.
#[test]
fn photo_sun_through_pane_matches_fresnel() {
    // Baseline: diffuse floor with no pane.
    let mut open_scene = Scene::new();
    open_scene.ambient_lux = 0.0;
    open_scene.clear = [0.0, 0.0, 0.0, 1.0];
    let cube = open_scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    open_scene.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(4.0, 0.1, 4.0)),
        Material::pbr([0.8, 0.8, 0.8], 1.0, 0.0),
    );
    open_scene.lights.push(LightSource::Sun {
        direction: Vec3::Y,
        lux: 50_000.0,
        color: [1.0, 1.0, 1.0],
    });
    let open_trace = TraceScene::from_scene(&open_scene);

    // Glass pane hovering at y = 0.30 above the floor; camera sits underneath at y = 0.12 looking down.
    let pane_scene = flat_pane_scene(0.40, 0.30, 0.02, 1.5, None, 0.0);
    let mut pane_trace = TraceScene::from_scene(&pane_scene);
    let frame = CausticFrame::fit_trace(&pane_trace, Vec3::Y, 128).expect("trace fits");
    pane_trace.caustic_map = Some(CausticMap::trace_cpu(&pane_trace, &frame, 1, 0));

    // Shoot a 1-bounce primary ray directly at the floor center beneath the pane.
    let ray = Ray::new(Vec3::new(0.0, 0.12, 0.0), -Vec3::Y);
    let mut rng_open = Rng::new(42);
    let mut rng_pane = Rng::new(42);
    let rad_open = trace_radiance(&open_trace, ray, 1, &mut rng_open);
    let rad_pane = trace_radiance(&pane_trace, ray, 1, &mut rng_pane);

    let expected = 0.9216_f64;
    for c in 0..3 {
        assert!(
            rad_open[c] > 1.0,
            "unobstructed sun floor must be brightly lit"
        );
        let ratio = rad_pane[c] / rad_open[c];
        let err = (ratio - expected).abs();
        assert!(
            err <= 0.002,
            "channel {c}: photo sun ratio {ratio:.5} vs {expected} ± 0.002 (err {err:.5})"
        );
    }
}

/// Unit test covering `caustic_texture_slot` across all four `(has_clouds, has_projector)` states.
#[test]
fn caustic_texture_slot_policy_covers_all_combinations() {
    assert_eq!(
        caustic_texture_slot(false, false),
        CausticTextureSlot::SharedProjMap
    );
    assert_eq!(
        caustic_texture_slot(true, false),
        CausticTextureSlot::Dedicated
    );
    assert_eq!(
        caustic_texture_slot(false, true),
        CausticTextureSlot::Dedicated
    );
    assert_eq!(
        caustic_texture_slot(true, true),
        CausticTextureSlot::Dedicated
    );
}

/// Unit test covering `CausticFrame::fit`, `fit_trace`, revision sensitivity,
/// `world_to_uv`, `uv_to_emit_origin`, `cell_area`, and `uniform_mat4` floating origin.
#[test]
fn caustic_frame_fit_revision_and_uniform_mat4() {
    let mut empty = Scene::new();
    assert!(CausticFrame::fit(&empty, Vec3::Y, 256).is_none());
    let cube = empty.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    empty.add_node(cube, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));
    assert!(CausticFrame::fit(&empty, Vec3::Y, 256).is_none());

    let mut scene = flat_pane_scene(0.25, 0.20, 0.02, 1.5, None, 0.0);
    assert!(CausticFrame::fit(&scene, Vec3::ZERO, 256).is_none());

    let f0 = CausticFrame::fit(&scene, Vec3::Y, 256).expect("valid frame");
    let f0_again = CausticFrame::fit(&scene, Vec3::Y, 256).expect("deterministic frame");
    assert_eq!(f0.revision, f0_again.revision);
    assert_eq!(f0.span_u, f0.span_v);
    assert!(f0.cell_area() > 0.0);

    // Changing sun direction, caster transform, or IOR changes the revision.
    let f_sun = CausticFrame::fit(&scene, Vec3::new(0.2, 1.0, 0.0), 256).unwrap();
    assert_ne!(f0.revision, f_sun.revision);

    scene.nodes[1].material.ior = 1.65;
    let f_ior = CausticFrame::fit(&scene, Vec3::Y, 256).unwrap();
    assert_ne!(f0.revision, f_ior.revision);

    scene.nodes[1].transform = Mat4::translation(Vec3::new(0.3, 0.2, 0.0));
    let f_move = CausticFrame::fit(&scene, Vec3::Y, 256).unwrap();
    assert_ne!(f_ior.revision, f_move.revision);

    // UV and emission roundtrip.
    let emit = f0.uv_to_emit_origin(0.25, 0.75);
    let (u, v) = f0.world_to_uv(emit);
    assert!((u - 0.25).abs() < 1e-12 && (v - 0.75).abs() < 1e-12);

    // Floating-origin uniform matrix shifts light-space projection cleanly.
    let origin = Vec3::new(10.0, 2.0, -5.0);
    let m = f0.uniform_mat4(origin, 1.0);
    let rel = emit - origin;
    let mu = rel.x as f32 * m[0] + rel.y as f32 * m[1] + rel.z as f32 * m[2] + m[3];
    let mv = rel.x as f32 * m[4] + rel.y as f32 * m[5] + rel.z as f32 * m[6] + m[7];
    assert!((mu - 0.25).abs() < 1e-5, "mu={mu}");
    assert!((mv - 0.75).abs() < 1e-5, "mv={mv}");
    assert_eq!(m[12], 1.0);
    assert_eq!(m[13], 256.0);
}

/// Unit test covering `find_sun_direction`, `format_caustics_hud`, `to_rgba_f32`,
/// Beer–Lambert green absorption, and Cauchy RGB dispersion.
#[test]
fn caustic_helpers_hud_absorption_and_dispersion() {
    assert_eq!(find_sun_direction(&[]), None);
    assert_eq!(
        find_sun_direction(&[LightSource::Sun {
            direction: Vec3::Y,
            lux: 0.0,
            color: [1.0; 3],
        }]),
        None
    );
    let sun = find_sun_direction(&[LightSource::Sun {
        direction: Vec3::new(0.0, 3.0, 4.0),
        lux: 40_000.0,
        color: [1.0; 3],
    }])
    .expect("finds positive-lux sun");
    assert!((sun.y - 0.6).abs() < 1e-12 && (sun.z - 0.8).abs() < 1e-12);

    assert_eq!(
        format_caustics_hud(false, true, 512, Some(2.1)),
        "Caustics: off"
    );
    assert_eq!(
        format_caustics_hud(true, true, 0, Some(2.1)),
        "Caustics: off"
    );
    assert_eq!(
        format_caustics_hud(true, true, 512, Some(2.14)),
        "Caustics: live · WebGPU 512² · rebuilt 2.1 ms"
    );
    assert_eq!(
        format_caustics_hud(true, true, 512, None),
        "Caustics: live · WebGPU 512²"
    );
    assert_eq!(
        format_caustics_hud(true, true, 512, Some(f64::NAN)),
        "Caustics: live · WebGPU 512²"
    );
    assert_eq!(
        format_caustics_hud(true, false, 256, None),
        "Caustics: CPU (WebGL2) · 256²"
    );

    // Green absorbing pane attenuates red/blue more than green and packs RGBA f32.
    let green_scene = flat_pane_scene(
        0.25,
        0.20,
        0.04,
        1.52,
        Some(([0.16, 0.72, 0.16], 0.04)),
        0.04,
    );
    let trace = TraceScene::from_scene(&green_scene);
    let frame = CausticFrame::fit(&green_scene, Vec3::new(0.3, 1.0, 0.0), 32).unwrap();
    let map = CausticMap::trace_cpu(&trace, &frame, 1, 0);
    let rgba = map.to_rgba_f32();
    assert_eq!(rgba.len(), 32 * 32 * 4);
    assert_eq!(rgba[3], 1.0);
    assert!(map.stats.absorbed[0] > map.stats.absorbed[1]);
    assert!(map.accum.contains(&CAUSTIC_ACCUM_SCALE));
}

/// Unit test covering `shadow_pass::casts_shadow` policy and live `encode_frame`
/// emission of `BuildCausticMap` only on revision changes (0 rebuilds across 120 walk frames).
#[test]
fn caustic_shadow_policy_and_zero_rebuilds_while_walking() {
    let mut scene = flat_pane_scene(0.25, 0.20, 0.02, 1.5, None, 0.0);
    let glass_node = &scene.nodes[1];
    assert!(
        casts_shadow_for(glass_node, false),
        "glass casts shadow when no caustic map is bound"
    );
    assert!(
        !casts_shadow_for(glass_node, true),
        "glass stops casting opaque sun shadow when a caustic map is bound"
    );
    assert!(
        casts_shadow_for(&scene.nodes[0], true),
        "opaque receiver still casts shadow"
    );

    let frame = CausticFrame::fit(&scene, Vec3::Y, 256).expect("frame fits");
    scene.caustics = Some(CausticConfig {
        resolution: 256,
        photons_per_texel: 1,
        seed: 0,
        frame,
    });

    let mut fb = FrameBuf::new();
    let mut cmd_buf = CommandBuffer::new();
    let mut cam = OrbitCamera {
        target: Vec3::ZERO,
        distance: 2.0,
        ..OrbitCamera::default()
    };
    encode_frame(&scene, &cam, 320, 200, &mut fb, &mut cmd_buf);
    let first_cmds = CommandBuffer::decode(cmd_buf.words()).expect("frame 0 decodes");
    let first_builds = first_cmds
        .iter()
        .filter(|c| matches!(c, Command::BuildCausticMap { .. }))
        .count();
    let first_binds = first_cmds
        .iter()
        .filter(|c| matches!(c, Command::BindCausticMap { .. }))
        .count();
    assert_eq!(first_builds, 1, "frame 0 emits exactly one BuildCausticMap");
    assert!(first_binds >= 1, "frame 0 binds the caustic map");

    // Walk camera for 120 frames with static sun & glass: 0 rebuilds!
    let mut walk_builds = 0usize;
    for step in 0..120 {
        cam.target = Vec3::new(0.01 * (step as f64), 0.1, -0.005 * (step as f64));
        encode_frame(&scene, &cam, 320, 200, &mut fb, &mut cmd_buf);
        let cmds = CommandBuffer::decode(cmd_buf.words()).expect("walk frame decodes");
        walk_builds += cmds
            .iter()
            .filter(|c| matches!(c, Command::BuildCausticMap { .. }))
            .count();
    }
    assert_eq!(
        walk_builds, 0,
        "walking must trigger 0 BuildCausticMap rebuilds"
    );
}

/// Unit test directly covering `Scene::update_caustic_frame`,
/// `TraceScene::build_caustic_map`, and `TraceScene::occluded_opaque`.
#[test]
fn scene_update_caustic_frame_trace_build_and_occluded_opaque() {
    let mut scene = flat_pane_scene(0.25, 0.20, 0.02, 1.5, None, 0.0);
    assert!(scene.update_caustic_frame(64));
    assert_eq!(scene.caustics.as_ref().unwrap().resolution, 64);

    let mut trace = TraceScene::from_scene(&scene);
    assert!(trace.build_caustic_map(32, 1, 0));
    assert!(trace.caustic_map.is_some());

    // Ray straight up from floor through the glass pane: `occluded` hits glass,
    // while `occluded_opaque` skips dielectric triangles so caustic map takes over.
    assert!(trace.occluded(Vec3::new(0.0, 0.01, 0.0), Vec3::Y, 1.0));
    assert!(!trace.occluded_opaque(Vec3::new(0.0, 0.01, 0.0), Vec3::Y, 1.0));
    // Ray straight down hits the opaque floor under both methods.
    assert!(trace.occluded_opaque(Vec3::new(0.0, 0.05, 0.0), -Vec3::Y, 1.0));

    // Removing the sun clears caustics on both Scene and TraceScene.
    scene.lights.clear();
    assert!(!scene.update_caustic_frame(64));
    assert!(scene.caustics.is_none());
    let mut no_sun_trace = TraceScene::from_scene(&scene);
    assert!(!no_sun_trace.build_caustic_map(32, 1, 0));
    assert!(no_sun_trace.caustic_map.is_none());
}
