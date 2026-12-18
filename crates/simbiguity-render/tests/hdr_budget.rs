//! Real-time performance budget check for `simbiguity-render` 1440p (`2560 × 1440`)
//! HDR filmic frame encoding (physical camera exposure, five-level dual-filter
//! bloom chain, and AgX filmic tone mapping).
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

use simbiguity_core::timing::FramePacingStats;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::pipeline::{down_target, up_target, SCENE_TARGET};
use simbiguity_render::tonemap::ev100;
use simbiguity_render::{
    encode_frame, Command, CommandBuffer, FrameBuf, LightSource, Material, Mesh, MeshId,
    OrbitCamera, Post, Program, Scene, TargetFormat, Uniform,
};

const WIDTH: u32 = 2560;
const HEIGHT: u32 = 1440;
const BUDGET_MS: f64 = 4.0;
const FRAMES: usize = 120;

/// Physical camera EV100 presets for the HDR room: indoor bulb lighting
/// (`f/2.8, 1/60 s, ISO 400`) and outdoor sunlit window (`f/16, 1/100 s, ISO 100`).
fn indoor_and_window_ev100() -> (f64, f64) {
    (
        ev100(2.8, 1.0 / 60.0, 400.0),
        ev100(16.0, 1.0 / 100.0, 100.0),
    )
}

/// Default orbit camera framing the table, material spheres, bulb, and window.
fn default_hdr_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 0.9, 0.0),
        yaw: 0.25,
        pitch: 14f64.to_radians(),
        distance: 3.6,
        ..OrbitCamera::default()
    }
}

/// Adds the matte-plaster walls, ceiling, and wood floor slabs of the HDR room.
fn add_room_shell(s: &mut Scene, slab: MeshId) {
    let plaster = Material::pbr([0.82, 0.8, 0.76], 0.9, 0.0);
    let floor = Material::pbr([0.45, 0.3, 0.18], 0.72, 0.0);
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(6.0, 0.1, 6.0)),
        floor,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 1.5, -2.5)) * Mat4::scale(Vec3::new(6.0, 3.0, 0.1)),
        plaster,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(-3.0, 1.5, 0.0)) * Mat4::scale(Vec3::new(0.1, 3.0, 6.0)),
        plaster,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 3.0, 0.0)) * Mat4::scale(Vec3::new(6.0, 0.1, 6.0)),
        plaster,
    );
}

/// Adds the wooden table and rough-wood / polished-brass reference spheres.
fn add_table_and_spheres(s: &mut Scene, slab: MeshId, ball: MeshId) {
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 0.4, 0.0)) * Mat4::scale(Vec3::new(1.8, 0.08, 1.0)),
        Material::pbr([0.42, 0.26, 0.14], 0.75, 0.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(-0.5, 0.72, 0.0)),
        Material::pbr([0.42, 0.26, 0.14], 0.78, 0.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(0.5, 0.72, 0.0)),
        Material::pbr([0.91, 0.78, 0.42], 0.18, 1.0),
    );
}

/// Adds the emissive 60 W (`800 lm`) incandescent bulb and `60 000 lux` sunlit
/// window pane together with their physical light sources.
fn add_bulb_and_window_lights(s: &mut Scene, slab: MeshId, bulb_mesh: MeshId) {
    let bulb_pos = Vec3::new(-0.6, 1.6, 0.0);
    s.add_node(
        bulb_mesh,
        Mat4::translation(bulb_pos),
        Material::emissive([1.0, 0.82, 0.58], 0.15, 25.0),
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(2.8, 1.4, -0.5)) * Mat4::scale(Vec3::new(0.05, 1.4, 1.2)),
        Material::emissive([1.0, 0.98, 0.94], 0.1, 400.0),
    );

    s.lights.push(LightSource::Point {
        position: bulb_pos,
        lumens: 800.0,
        range: f64::INFINITY,
        color: [1.0, 0.8, 0.56],
    });
    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.85, 0.45, -0.25).normalize().unwrap_or(Vec3::Y),
        lux: 60_000.0,
        color: [1.0, 0.97, 0.92],
    });
}

/// Builds the motivating HDR room scene: a matte-plaster room containing rough
/// wood, polished brass, a glowing 60 W (`800 lm`) incandescent bulb, and a
/// sunlit window (`60 000 lux`), spanning thousands of times in dynamic range.
fn hdr_room_scene(initial_ev100: f64) -> Scene {
    let mut s = Scene::new();
    s.ambient_lux = 18.0;
    s.ev100 = initial_ev100;
    s.post = Post::filmic();

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.28, 16, 24));
    let bulb_mesh = s.add_mesh(Mesh::sphere(0.045, 10, 16));

    add_room_shell(&mut s, slab);
    add_table_and_spheres(&mut s, slab, ball);
    add_bulb_and_window_lights(&mut s, slab, bulb_mesh);
    s
}

/// Verifies that the decoded command stream declares the full 10-target 1440p
/// HDR pyramid (`2560 × 1440` scene target, 5 down levels down to `80 × 45`,
/// and 4 up levels back to `1280 × 720`).
fn assert_1440p_target_pyramid(cmds: &[Command]) {
    let targets: Vec<(u32, u32, u32, TargetFormat)> = cmds
        .iter()
        .filter_map(|c| match *c {
            Command::CreateTarget {
                id,
                width,
                height,
                format,
            } => Some((id, width, height, format)),
            _ => None,
        })
        .collect();
    let expected_targets = [
        (SCENE_TARGET, 2560, 1440, TargetFormat::Scene),
        (down_target(1), 1280, 720, TargetFormat::Color),
        (down_target(2), 640, 360, TargetFormat::Color),
        (down_target(3), 320, 180, TargetFormat::Color),
        (down_target(4), 160, 90, TargetFormat::Color),
        (down_target(5), 80, 45, TargetFormat::Color),
        (up_target(1), 1280, 720, TargetFormat::Color),
        (up_target(2), 640, 360, TargetFormat::Color),
        (up_target(3), 320, 180, TargetFormat::Color),
        (up_target(4), 160, 90, TargetFormat::Color),
    ];
    assert_eq!(targets.as_slice(), expected_targets.as_slice());
}

/// Verifies the 5-level dual-filter bloom down/up pass sequence, final filmic
/// tone-map pass, and single full-resolution screen bind.
fn assert_bloom_and_tonemap_passes(cmds: &[Command]) {
    let passes: Vec<Program> = cmds
        .iter()
        .filter_map(|c| match *c {
            Command::FullscreenPass(p) => Some(p),
            _ => None,
        })
        .collect();
    let mut expected_passes = vec![Program::BloomDown; 5];
    expected_passes.extend([Program::BloomUp; 4]);
    expected_passes.push(Program::Tonemap);
    assert_eq!(passes, expected_passes);

    let screen_binds = cmds
        .iter()
        .filter(|c| **c == Command::BindTarget(None))
        .count();
    assert_eq!(
        screen_binds, 1,
        "only the final tone-map pass draws to screen"
    );
    assert!(cmds.windows(2).any(|w| {
        w[0] == Command::BindTarget(None) && w[1] == Command::Viewport(WIDTH, HEIGHT)
    }));
}

/// Verifies `Uniform::Exposure` matches `exposure(expected_ev100)` and the
/// `Program::Tonemap` pass carries the expected bloom weight, filmic flag, and
/// inverse 1440p texel size.
fn assert_exposure_and_tonemap_uniforms(cmds: &[Command], expected_ev100: f64, post: &Post) {
    let expected_exp = exposure(expected_ev100) as f32;
    let got_exp = cmds
        .iter()
        .find_map(|c| match *c {
            Command::SetUniformF32(Uniform::Exposure, v) => Some(v),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing Uniform::Exposure in 1440p HDR frame"));
    assert!(
        (got_exp - expected_exp).abs() <= 1e-5 * expected_exp.abs().max(1.0),
        "exposure mismatch: got {got_exp}, expected {expected_exp}"
    );

    let tonemap_idx = cmds
        .iter()
        .rposition(|c| *c == Command::FullscreenPass(Program::Tonemap))
        .unwrap_or_else(|| panic!("missing Program::Tonemap pass"));
    let tonemap_pass = cmds[..tonemap_idx]
        .iter()
        .rev()
        .find_map(|c| match *c {
            Command::SetUniformVec4(Uniform::Pass, v) => Some(v),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing Uniform::Pass for Program::Tonemap"));
    assert_eq!(tonemap_pass[0], post.bloom);
    assert_eq!(tonemap_pass[1], 1.0);
    assert!((tonemap_pass[2] - 1.0 / WIDTH as f32).abs() < 1e-7);
    assert!((tonemap_pass[3] - 1.0 / HEIGHT as f32).abs() < 1e-7);
}

/// Verifies that no fullscreen pass reads the render target currently bound as
/// its draw destination.
fn assert_no_target_feedback_loop(cmds: &[Command]) {
    let mut bound = None;
    for cmd in cmds {
        match *cmd {
            Command::BindTarget(t) => bound = t,
            Command::BindTexture { target, .. } => {
                assert_ne!(
                    Some(target),
                    bound,
                    "render-target feedback loop on target {target}"
                );
            }
            _ => {}
        }
    }
}

/// Decodes a 1440p HDR frame command buffer and checks its 10 RGBA16F render
/// targets, 5-level bloom down/up chain, filmic tone-map pass, physical camera
/// exposure uniform, and absence of render-target feedback loops.
fn assert_valid_1440p_hdr_frame(words: &[u32], expected_ev100: f64, post: &Post) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1440p HDR command buffer decode failed: {e:?}"));
    assert_1440p_target_pyramid(&cmds);
    assert_bloom_and_tonemap_passes(&cmds);
    assert_exposure_and_tonemap_uniforms(&cmds, expected_ev100, post);
    assert_no_target_feedback_loop(&cmds);
}

/// Encoding the 1440p HDR room scene across both indoor-bulb and sunny-16
/// physical camera exposures emits the full 10-target RGBA16F pyramid, 5-level
/// bloom + filmic tone-map pass graph, updated exposure uniform, and zero
/// render-target feedback loops on every regular test run.
#[test]
fn hdr_room_1440p_encodes_valid_hdr_frame_across_exposure_switch() {
    let (indoor_ev100, window_ev100) = indoor_and_window_ev100();
    assert!(
        exposure(indoor_ev100) > exposure(window_ev100) * 100.0,
        "indoor camera exposure must be >100x brighter than sunny-16"
    );

    let mut scene = hdr_room_scene(indoor_ev100);
    let mut camera = default_hdr_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_hdr_frame(out.words(), indoor_ev100, &scene.post);

    scene.ev100 = window_ev100;
    camera.orbit(0.02, 0.0);
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_hdr_frame(out.words(), window_ev100, &scene.post);
}

/// Advisory acceptance test (`hdr_frame_time_1440p <= 4 ms`): encodes a
/// `2560 × 1440` (1440p) HDR filmic room lit by a 60 W (`800 lm`) bulb and a
/// sunlit window (`60 000 lux`) across 120 frames after one warm-up frame
/// (orbiting the camera and switching physical camera exposure from indoor
/// bulb settings to sunny-16 at mid-sequence), verifying the complete 10-target
/// 5-level bloom + AgX filmic tone-map command buffer and asserting raw
/// per-frame CPU encoding p99 ≤ 4.0 ms and max ≤ 4.0 ms (reporting median
/// too). GPU execution time is not measured here; calibrated for the reference
/// machine and run in the serial `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn hdr_frame_time_1440p() {
    let (indoor_ev100, window_ev100) = indoor_and_window_ev100();
    let mut scene = hdr_room_scene(indoor_ev100);
    let mut camera = default_hdr_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    // One warm-up frame primes FrameBuf and CommandBuffer capacities and
    // verifies the full 1440p HDR target pyramid and bloom/tonemap sequence.
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_hdr_frame(out.words(), indoor_ev100, &scene.post);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            scene.ev100 = window_ev100;
        }
        camera.orbit(0.02, 0.0);
        encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_valid_1440p_hdr_frame(out.words(), window_ev100, &scene.post);
    std::println!("{}", stats.summary("hdr_frame_time_1440p"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "hdr_frame_time_1440p")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
