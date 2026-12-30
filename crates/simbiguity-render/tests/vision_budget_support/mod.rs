//! Scene builder and frame-verification helpers for the 1440p night-vision
//! (`Post::filmic().with_vision(true)` + `Eye` adaptation) performance budget
//! integration test.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::pipeline::SCENE_TARGET;
use simbiguity_render::vision::{
    mesopic, photopic_luminance, pixels_per_degree, scotopic_luminance, uniform as vision_uniform,
};
use simbiguity_render::{
    Command, CommandBuffer, LightSource, Material, Mesh, MeshId, OrbitCamera, Post, Program, Scene,
    TargetFormat, Uniform,
};

pub const WIDTH: u32 = 2560;
pub const HEIGHT: u32 = 1440;
pub const STEP_S: f64 = 1.0 / 60.0;
pub const HALL_NITS: f64 = 50.0;
pub const MOONLIGHT_LUX: f64 = 0.1;

const LAMP_LUMENS: f64 = 100.0;
const ROOM_AREA_M2: f64 = 30.0;
const AVERAGE_REFLECTANCE: f64 = 0.18;
const MOON_COLOR: [f32; 3] = [1.0, 0.93, 0.84];
const LAMP_COLOR: [f32; 3] = [1.0, 0.78, 0.52];

/// 24 Macbeth ColorChecker linear sRGB reflectances mounted on the room's back wall.
const CHART: [[f32; 3]; 24] = [
    [0.171, 0.084, 0.058],
    [0.539, 0.305, 0.223],
    [0.122, 0.195, 0.337],
    [0.095, 0.150, 0.056],
    [0.235, 0.216, 0.440],
    [0.136, 0.508, 0.402],
    [0.672, 0.209, 0.025],
    [0.080, 0.104, 0.381],
    [0.533, 0.103, 0.125],
    [0.112, 0.045, 0.150],
    [0.337, 0.503, 0.052],
    [0.745, 0.366, 0.027],
    [0.040, 0.047, 0.305],
    [0.061, 0.296, 0.067],
    [0.429, 0.037, 0.045],
    [0.799, 0.571, 0.014],
    [0.497, 0.093, 0.301],
    [0.002, 0.235, 0.356],
    [0.896, 0.896, 0.888],
    [0.578, 0.578, 0.578],
    [0.352, 0.352, 0.352],
    [0.195, 0.195, 0.191],
    [0.091, 0.091, 0.091],
    [0.034, 0.034, 0.034],
];

/// Mesopic average room luminance (cd/m²) under `lux` of moonlight with the
/// bedside lamp off or on.
pub fn scene_average_luminance(lux: f64, lamp: bool) -> f64 {
    let lamp_lux = if lamp {
        LAMP_LUMENS / ROOM_AREA_M2
    } else {
        0.0
    };
    let scale = AVERAGE_REFLECTANCE / core::f64::consts::PI;
    let rgb = [0, 1, 2].map(|i| {
        f64::from(MOON_COLOR[i]) * lux * scale + f64::from(LAMP_COLOR[i]) * lamp_lux * scale
    });
    mesopic(photopic_luminance(rgb), scotopic_luminance(rgb)).luminance
}

/// Adds an axis-aligned box node centred at `centre` with extents `size`.
fn add_block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, material: Material) {
    s.add_node(
        slab,
        Mat4::translation(centre) * Mat4::scale(size),
        material,
    );
}

/// Adds the room enclosure (floor, back wall, side wall, and ceiling) to `s`.
fn add_night_room_shell(s: &mut Scene, slab: MeshId) {
    let floor = Material::pbr([0.32, 0.22, 0.14], 0.78, 0.0);
    let wall = Material::pbr([0.52, 0.50, 0.46], 0.9, 0.0);
    add_block(
        s,
        slab,
        Vec3::new(0.0, -0.04, 0.0),
        Vec3::new(4.2, 0.08, 4.2),
        floor,
    );
    add_block(
        s,
        slab,
        Vec3::new(0.0, 1.4, -2.04),
        Vec3::new(4.2, 2.8, 0.08),
        wall,
    );
    add_block(
        s,
        slab,
        Vec3::new(-2.04, 1.4, 0.0),
        Vec3::new(0.08, 2.8, 4.2),
        wall,
    );
    add_block(
        s,
        slab,
        Vec3::new(0.0, 2.84, 0.0),
        Vec3::new(4.2, 0.08, 4.2),
        wall,
    );
}

/// Mounts the matte backing board and 24 Macbeth colour-chart patches on the
/// room's back wall.
fn add_colour_chart(s: &mut Scene, slab: MeshId) {
    let board = Material::pbr([0.16, 0.16, 0.16], 0.85, 0.0);
    add_block(
        s,
        slab,
        Vec3::new(0.0, 1.35, -1.95),
        Vec3::new(1.12, 0.76, 0.02),
        board,
    );

    let patch = 0.16;
    for (i, c) in CHART.iter().enumerate() {
        let (col, row) = ((i % 6) as f64, (i / 6) as f64);
        let x = -0.45 + col * (patch + 0.02);
        let y = 1.62 - row * (patch + 0.02);
        add_block(
            s,
            slab,
            Vec3::new(x, y, -1.935),
            Vec3::new(patch, patch, 0.01),
            Material::pbr(*c, 0.85, 0.0),
        );
    }
}

/// Builds the moonlit colour-chart room with night vision enabled on the filmic
/// HDR pipeline.
pub fn night_vision_room_scene(lux: f64, ev100: f64) -> Scene {
    let mut s = Scene::new();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s.ambient_lux = 0.25 * lux;
    s.ev100 = ev100;
    s.post = Post::filmic().with_vision(true);

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    add_night_room_shell(&mut s, slab);
    add_colour_chart(&mut s, slab);

    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.35, 0.7, 1.0).normalize().unwrap_or(Vec3::Y),
        lux,
        color: MOON_COLOR,
    });
    s
}

/// Default orbit camera facing the 24-patch colour chart on the back wall.
pub fn default_night_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 1.3, -1.5),
        yaw: 0.0,
        pitch: 0.08,
        distance: 2.8,
        ..OrbitCamera::default()
    }
}

/// Switches on the warm bedside lamp beside the colour chart.
pub fn switch_on_bedside_lamp(scene: &mut Scene) {
    scene.lights.push(LightSource::Point {
        position: Vec3::new(-0.75, 1.55, -1.3),
        lumens: LAMP_LUMENS,
        range: f64::INFINITY,
        color: LAMP_COLOR,
    });
}

/// Verifies the 2560 × 1440 HDR `SCENE_TARGET` declaration, final full-res
/// screen viewport bind, and `Program::Tonemap` fullscreen pass.
fn assert_1440p_targets_and_tonemap(cmds: &[Command]) {
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: SCENE_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Scene,
        }),
        "missing 2560x1440 SCENE_TARGET declaration"
    );
    assert!(
        cmds.windows(2)
            .any(|w| w[0] == Command::BindTarget(None) && w[1] == Command::Viewport(WIDTH, HEIGHT)),
        "missing final 2560x1440 screen viewport bind"
    );
    assert!(
        cmds.contains(&Command::FullscreenPass(Program::Tonemap)),
        "missing Program::Tonemap pass"
    );
}

/// Verifies `Uniform::Exposure` matches `exposure(expected_ev100)`.
fn assert_exposure_uniform(cmds: &[Command], expected_ev100: f64) {
    let expected_exp = exposure(expected_ev100) as f32;
    let got_exp = cmds
        .iter()
        .find_map(|c| match *c {
            Command::SetUniformF32(Uniform::Exposure, v) => Some(v),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing Uniform::Exposure in 1440p vision frame"));
    assert!(
        (got_exp - expected_exp).abs() <= 1e-5 * expected_exp.abs().max(1.0),
        "exposure mismatch: got {got_exp}, expected {expected_exp}"
    );
}

/// Verifies `Uniform::Vision` matches `vision_uniform(expected_ev100, ppd)`
/// when night vision is enabled, or `[0.0; 4]` when disabled.
fn assert_vision_uniform(
    cmds: &[Command],
    expected_ev100: f64,
    camera_fov_y: f64,
    vision_enabled: bool,
) {
    let got_vision = cmds
        .iter()
        .find_map(|c| match *c {
            Command::SetUniformVec4(Uniform::Vision, v) => Some(v),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing Uniform::Vision in 1440p vision frame"));

    if vision_enabled {
        let ppd = pixels_per_degree(f64::from(HEIGHT), camera_fov_y);
        let expected_vision = vision_uniform(expected_ev100, ppd);
        assert!(
            got_vision[0] > 0.0,
            "expected positive inv-exposure, got {got_vision:?}"
        );
        assert!(
            got_vision[1] > 0.0,
            "expected positive pixels_per_degree, got {got_vision:?}"
        );
        assert!(
            (got_vision[0] - expected_vision[0]).abs() <= 1e-5 * expected_vision[0].abs().max(1.0),
            "vision inv-exposure mismatch: got {}, expected {}",
            got_vision[0],
            expected_vision[0]
        );
        assert!(
            (got_vision[1] - expected_vision[1]).abs() <= 1e-5 * expected_vision[1].abs().max(1.0),
            "vision pixels_per_degree mismatch: got {}, expected {}",
            got_vision[1],
            expected_vision[1]
        );
        assert_eq!([got_vision[2], got_vision[3]], [0.0, 0.0]);
    } else {
        assert_eq!(
            got_vision, [0.0; 4],
            "vision off must emit zero Uniform::Vision"
        );
    }
}

/// Decodes a 1440p night-vision HDR frame command buffer and checks the
/// `2560 × 1440` `SCENE_TARGET`, final screen viewport, `Program::Tonemap`
/// pass, `Uniform::Exposure`, `Uniform::Vision`, and absence of render-target
/// feedback loops.
pub fn assert_valid_1440p_vision_frame(
    words: &[u32],
    expected_ev100: f64,
    camera_fov_y: f64,
    vision_enabled: bool,
) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1440p night-vision command buffer decode failed: {e:?}"));
    assert_1440p_targets_and_tonemap(&cmds);
    assert_exposure_uniform(&cmds, expected_ev100);
    assert_vision_uniform(&cmds, expected_ev100, camera_fov_y, vision_enabled);
    crate::common::assert_no_target_feedback_loop(&cmds);
}
