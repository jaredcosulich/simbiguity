//! Scene builder and frame-verification helpers for the 1440p projected-image
//! (`LightSource::Projector`) camera-obscura performance budget integration test.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::pipeline::SCENE_TARGET;
use simbiguity_render::projector::centre_candela;
use simbiguity_render::{
    Command, CommandBuffer, LightSource, Material, Mesh, MeshId, OrbitCamera, Post, Scene, Shadow,
    TargetFormat, Texture, TextureId,
};

pub const WIDTH: u32 = 2560;
pub const HEIGHT: u32 = 1440;

pub const HALF_WIDTH: f64 = 0.5;
pub const HALF_HEIGHT: f64 = 0.33;

/// Rayleigh-optimum 2.44 mm pinhole in a 3 m camera obscura viewing a
/// 1000 cd/m² sunlit garden: 5.20e-4 lx on axis and ~3.3 mm blur disc
/// normalized by the picture's width on the screen (`2 * HALF_WIDTH * throw`).
pub const INITIAL_THROW: f64 = 3.0;
pub const INITIAL_LUX: f64 = 5.20e-4;
pub const INITIAL_BLUR: f64 = 0.00055;

/// Widened 10 mm pinhole with the screen slid closer (2.4 m): brighter and
/// blurrier, forcing live projector uniform and shadow updates mid-sequence.
pub const WIDE_THROW: f64 = 2.4;
pub const WIDE_LUX: f64 = 1.36e-2;
pub const WIDE_BLUR: f64 = 0.0028;

/// Builds a compact 64 × 64 sRGB garden picture (sky, sunlit foliage, warm
/// shed wall, and lawn) thrown by the camera obscura's pinhole projector.
fn garden_picture() -> Texture {
    const SIZE: u32 = 64;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let i = ((y * SIZE + x) * 4) as usize;
            let (r, g, b) = if y < SIZE / 3 {
                (145, 195, 240)
            } else if y < (2 * SIZE) / 3 && (18..46).contains(&x) {
                (185, 128, 86)
            } else if y < (2 * SIZE) / 3 {
                (72, 138, 66)
            } else {
                (92, 146, 74)
            };
            pixels[i] = r;
            pixels[i + 1] = g;
            pixels[i + 2] = b;
            pixels[i + 3] = 255;
        }
    }
    Texture {
        width: SIZE,
        height: SIZE,
        pixels,
        srgb: true,
    }
}

/// Adds a scaled axis-aligned slab centred at `centre` with extents `size`.
fn add_block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, material: Material) {
    s.add_node(
        slab,
        Mat4::translation(centre) * Mat4::scale(size),
        material,
    );
}

/// Adds the dark room enclosure (floor, ceiling, side walls, and pinhole
/// shutter wall) to `s`.
fn add_obscura_room_shell(s: &mut Scene, slab: MeshId) {
    let floor = Material::pbr([0.36, 0.24, 0.15], 0.72, 0.0);
    let wall = Material::pbr([0.22, 0.21, 0.2], 0.9, 0.0);
    add_block(
        s,
        slab,
        Vec3::new(0.0, -0.02, -2.25),
        Vec3::new(4.0, 0.04, 4.5),
        floor,
    );
    add_block(
        s,
        slab,
        Vec3::new(0.0, 2.62, -2.25),
        Vec3::new(4.0, 0.04, 4.5),
        wall,
    );
    add_block(
        s,
        slab,
        Vec3::new(-2.02, 1.3, -2.25),
        Vec3::new(0.04, 2.6, 4.5),
        wall,
    );
    add_block(
        s,
        slab,
        Vec3::new(2.02, 1.3, -2.25),
        Vec3::new(0.04, 2.6, 4.5),
        wall,
    );
    add_block(
        s,
        slab,
        Vec3::new(0.0, 1.3, 0.04),
        Vec3::new(4.0, 2.6, 0.08),
        wall,
    );
}

/// Adds the shadow-casting foreground stool and the movable white matte
/// projection screen at distance `throw`, returning the screen's node index.
fn add_obscura_contents(s: &mut Scene, slab: MeshId, throw: f64) -> usize {
    let screen = Material::pbr([0.85, 0.85, 0.85], 0.95, 0.0);
    let stand = Material::pbr([0.48, 0.32, 0.18], 0.65, 0.0);
    add_block(
        s,
        slab,
        Vec3::new(0.45, 0.45, -1.6),
        Vec3::new(0.35, 0.9, 0.35),
        stand,
    );
    let screen_node = s.nodes.len();
    add_block(
        s,
        slab,
        Vec3::new(0.0, 1.3, -throw - 0.02),
        Vec3::new(4.0, 2.6, 0.04),
        screen,
    );
    screen_node
}

/// Attaches the shadowed `LightSource::Projector` at the pinhole shutter.
fn add_obscura_projector_light(s: &mut Scene, pic: TextureId, lux: f64, throw: f64, blur: f64) {
    s.lights.push(LightSource::Projector {
        position: Vec3::new(0.0, 1.5, -0.001),
        direction: Vec3::new(0.0, 0.0, -1.0),
        lux,
        throw,
        half_width: HALF_WIDTH,
        half_height: HALF_HEIGHT,
        image: pic,
        blur,
        range: f64::INFINITY,
        color: [1.0, 1.0, 1.0],
    });
    s.shadows.push(Shadow {
        light: 0,
        size: 0.02,
    });
}

/// Default orbit camera standing inside the dark room looking toward the
/// white projection screen.
pub fn default_obscura_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 1.3, -INITIAL_THROW),
        yaw: 0.3,
        pitch: 0.05,
        distance: 2.5,
        ..OrbitCamera::default()
    }
}

/// Builds the 4.0 × 2.6 × 4.5 m camera-obscura room with a shadowed
/// `LightSource::Projector` at the front pinhole throwing `garden_picture()`
/// onto the white matte screen and a small wooden stand inside the beam.
/// Returns `(scene, projector_texture_id, screen_node_index)`.
pub fn obscura_projector_scene(lux: f64, throw: f64, blur: f64) -> (Scene, TextureId, usize) {
    let mut s = Scene::new();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s.ev100 = -5.0;
    s.ambient_lux = 0.0;
    s.post = Post::filmic();

    let pic = s.add_texture(garden_picture());
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));

    add_obscura_room_shell(&mut s, slab);
    let screen_node = add_obscura_contents(&mut s, slab, throw);
    add_obscura_projector_light(&mut s, pic, lux, throw, blur);
    (s, pic, screen_node)
}

/// Updates the room's projector optics (hole brightness, throw, blur) and moves
/// the projection screen to match `throw`.
pub fn update_obscura_optics(
    scene: &mut Scene,
    screen_node: usize,
    lux: f64,
    throw: f64,
    blur: f64,
) {
    scene.nodes[screen_node].transform = Mat4::translation(Vec3::new(0.0, 1.3, -throw - 0.02))
        * Mat4::scale(Vec3::new(4.0, 2.6, 0.04));
    if let Some(LightSource::Projector {
        lux: l,
        throw: t,
        blur: b,
        ..
    }) = scene.lights.first_mut()
    {
        *l = lux;
        *t = throw;
        *b = blur;
    }
}

/// Verifies the 2560 × 1440 HDR `SCENE_TARGET` declaration and final full-res
/// screen viewport bind.
fn assert_1440p_targets_and_viewport(cmds: &[Command]) {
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
}

/// Verifies `Command::BindProjector` immediately follows `Command::SetLights`
/// and that the packed projector light carries kind `3.0`, physical
/// `centre_candela`, half extents, a positive shadow slot, and expected blur.
fn assert_projector_light_and_binding(
    cmds: &[Command],
    expected_tex: TextureId,
    expected_lux: f64,
    expected_throw: f64,
    expected_blur: f64,
) {
    let bind_idx = cmds
        .iter()
        .position(|c| *c == Command::BindProjector(expected_tex.0))
        .unwrap_or_else(|| panic!("missing Command::BindProjector({})", expected_tex.0));
    assert!(bind_idx > 0, "BindProjector must follow SetLights");

    let Command::SetLights(ref lights) = cmds[bind_idx - 1] else {
        panic!(
            "expected SetLights immediately before BindProjector, got {:?}",
            cmds[bind_idx - 1]
        );
    };
    assert_eq!(lights.len(), 1, "expected exactly one projector light");

    let p = &lights[0];
    assert_eq!(p[3], 3.0, "light kind must be 3.0 (LightSource::Projector)");
    let expected_candela = centre_candela(expected_lux, expected_throw) as f32;
    assert!(
        (p[7] - expected_candela).abs() <= 1e-5 * expected_candela.abs().max(1e-6),
        "projector centre candela mismatch: got {}, expected {expected_candela}",
        p[7]
    );
    assert!((p[12] - HALF_WIDTH as f32).abs() < 1e-6);
    assert!((p[13] - HALF_HEIGHT as f32).abs() < 1e-6);
    assert!(
        p[14] > 0.0,
        "projector must carry a positive shadow slot word, got {}",
        p[14]
    );
    assert!(
        (p[15] - expected_blur as f32).abs() < 1e-6,
        "projector blur mismatch: got {}, expected {expected_blur}",
        p[15]
    );
}

/// Decodes a 1440p projected-image frame command buffer and checks the 1440p
/// scene target, packed `LightSource::Projector` intensity and blur words,
/// `Command::BindProjector` texture binding right after `Command::SetLights`,
/// shadow slot assignment, final 1440p screen viewport, and absence of target
/// feedback loops.
pub fn assert_valid_1440p_projector_frame(
    words: &[u32],
    expected_tex: TextureId,
    expected_lux: f64,
    expected_throw: f64,
    expected_blur: f64,
) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1440p projector command buffer decode failed: {e:?}"));
    assert_1440p_targets_and_viewport(&cmds);
    assert_projector_light_and_binding(
        &cmds,
        expected_tex,
        expected_lux,
        expected_throw,
        expected_blur,
    );
    crate::common::assert_no_target_feedback_loop(&cmds);
}
