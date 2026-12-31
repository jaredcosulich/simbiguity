//! Headless WebGL2 vs path-tracer parity payload for the glass-of-water
//! refraction test view (`live_refraction_matches_reference`).
//!
//! Builds the water cylinder and orbit framing of the glass-of-water view
//! (`simbiguity_render_wasm::glass_scenes` water IOR, roughness, Beer–Lambert
//! attenuation, and cylinder geometry) over a smoothly lit studio backdrop
//! under filmic tone mapping (no vignette/bloom confounders), encodes the live
//! WebGL2 draw-command buffer (`encode_frame` -> `Program::Transmission`), and
//! traces the deterministic `PhotoRenderer` reference (`render_reference_with_seed`).

use std::fmt::Write as _;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::render_reference_with_seed;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Material, Mesh, OrbitCamera, Post, Scene,
};
use simbiguity_render_wasm::glass_scenes::{
    tint_attenuation_color, DEFAULT_GLASS_IOR, DEFAULT_GLASS_ROUGHNESS, DEFAULT_GLASS_TINT,
};

use crate::shader_parity_json::{write_f32_slice, write_u32_slice, write_u8_slice};

/// Default render width (pixels) for the glass-of-water refraction parity view.
pub const GLASS_REFRACTION_WIDTH: u32 = 96;
/// Default render height (pixels) for the glass-of-water refraction parity view.
pub const GLASS_REFRACTION_HEIGHT: u32 = 72;
/// Default path-tracer sample count per pixel for the reference image.
pub const GLASS_REFRACTION_SAMPLES: u32 = 32;
/// Deterministic RNG seed for `PhotoRenderer` on the glass-of-water test view.
pub const GLASS_REFRACTION_SEED: u64 = 0x61A5_57A7;

/// Builds the glass-of-water refraction parity scene and orbit camera.
///
/// Uses the same water cylinder geometry (`r = 0.21 m`, `h = 0.44 m`, lifted
/// `0.5 mm` above the tabletop), optical parameters (`DEFAULT_GLASS_IOR`,
/// `DEFAULT_GLASS_ROUGHNESS`, `tint_attenuation_color(DEFAULT_GLASS_TINT)` at
/// `0.15 m`), and orbit framing (`yaw = 8°`, `pitch = 16°`, `distance = 1.45 m`)
/// as `simbiguity_render_wasm::glass_scenes::glass_of_water_scene`.
pub fn build_glass_of_water_test_view() -> (Scene, OrbitCamera) {
    let mut s = Scene::new();
    s.ev100 = 4.0;
    s.ambient_lux = 18.0;
    s.clear = [0.16, 0.17, 0.20, 1.0];

    let mut post = Post::filmic();
    post.bloom = 0.0;
    post.glow = 0.0;
    post.taa = false;
    s.post = post;

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let glass = s.add_mesh(Mesh::cylinder(0.21, 0.44, 48));

    // Warm studio tabletop (`y <= 0`) and gently graded backdrop (`z = -0.58`)
    // built from unlit panels so live WebGL2 and PhotoRenderer share identical
    // background radiance and sky reflections while refracted rays bend across
    // the backdrop behind the cylinder.
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, -0.01, 0.25)) * Mat4::scale(Vec3::new(4.2, 0.02, 2.8)),
        Material::unlit([0.82, 0.77, 0.68]),
    );
    const PANEL_COUNT: i32 = 9;
    let half = PANEL_COUNT / 2;
    let panel_w = 0.46;
    for i in -half..=half {
        let t = (f64::from(i + half) / f64::from(PANEL_COUNT - 1)) as f32;
        let color = [0.88 - 0.14 * t, 0.80 - 0.08 * t, 0.68 + 0.14 * t];
        s.add_node(
            slab,
            Mat4::translation(Vec3::new(f64::from(i) * panel_w, 0.70, -0.58))
                * Mat4::scale(Vec3::new(panel_w + 0.002, 1.60, 0.03)),
            Material::unlit(color),
        );
    }

    let water = Material::pbr([1.0, 1.0, 1.0], DEFAULT_GLASS_ROUGHNESS as f32, 0.0)
        .with_transmission(1.0)
        .with_ior(DEFAULT_GLASS_IOR as f32)
        .with_attenuation(tint_attenuation_color(DEFAULT_GLASS_TINT), 0.15);
    s.add_node(glass, Mat4::translation(Vec3::new(0.0, 0.2205, 0.0)), water);

    let camera = OrbitCamera {
        target: Vec3::new(0.0, 0.24, 0.0),
        yaw: 8.0_f64.to_radians(),
        pitch: 16.0_f64.to_radians(),
        distance: 1.45,
        min_distance: 0.7,
        max_distance: 5.0,
        ..OrbitCamera::default()
    };

    (s, camera)
}

fn parse_min_u32_flag(
    args: &[String],
    index: &mut usize,
    flag: &str,
    min: u32,
) -> Result<u32, String> {
    *index += 1;
    args.get(*index)
        .ok_or_else(|| format!("{flag} needs a positive integer"))?
        .parse::<u32>()
        .ok()
        .filter(|&n| n >= min)
        .ok_or_else(|| format!("invalid {flag}"))
}

/// Parses `--width`, `--height`, and `--samples` flags for
/// `shader-parity-ref glass-refraction`.
pub fn parse_glass_refraction_args(args: &[String]) -> Result<(u32, u32, u32), String> {
    let mut width = GLASS_REFRACTION_WIDTH;
    let mut height = GLASS_REFRACTION_HEIGHT;
    let mut samples = GLASS_REFRACTION_SAMPLES;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--width" => width = parse_min_u32_flag(args, &mut i, "--width", 8)?,
            "--height" => height = parse_min_u32_flag(args, &mut i, "--height", 8)?,
            "--samples" => samples = parse_min_u32_flag(args, &mut i, "--samples", 1)?,
            other => {
                return Err(format!(
                    "unknown argument `{other}` (expected --width, --height, --samples)"
                ));
            }
        }
        i += 1;
    }
    Ok((width, height, samples))
}

/// Serializes the encoded meshes, draw-command words, and reference RGBA8
/// pixels for the glass-of-water refraction parity view into compact JSON.
pub fn format_glass_refraction_json(
    width: u32,
    height: u32,
    samples: u32,
    scene: &Scene,
    words: &[u32],
    ref_rgba: &[u8],
) -> String {
    let mut out = String::with_capacity(256 * 1024);
    let _ = write!(
        out,
        "{{\"target\":\"glass-refraction\",\"width\":{width},\"height\":{height},\"samples\":{samples},\"meshes\":["
    );
    for (id, mesh) in scene.meshes.iter().enumerate() {
        if id > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"id\":{id},\"vertices\":");
        write_f32_slice(&mut out, &mesh.vertices);
        out.push_str(",\"indices\":");
        write_u32_slice(&mut out, &mesh.indices);
        out.push_str(",\"surface\":");
        write_f32_slice(&mut out, &mesh.surface);
        out.push('}');
    }
    out.push_str("],\"words\":");
    write_u32_slice(&mut out, words);
    out.push_str(",\"refRgba\":");
    write_u8_slice(&mut out, ref_rgba);
    out.push('}');
    out
}

/// Encodes the live WebGL2 draw-command buffer and traces the deterministic
/// `PhotoRenderer` reference for the glass-of-water test view, returning a
/// compact JSON payload consumed by `scripts/shader-parity/refraction-runner.js`.
pub fn glass_refraction_payload_json(width: u32, height: u32, samples: u32) -> String {
    let (scene, camera) = build_glass_of_water_test_view();
    let mut frame_buf = FrameBuf::new();
    let mut cmds = CommandBuffer::new();
    encode_frame(&scene, &camera, width, height, &mut frame_buf, &mut cmds);

    let ref_img = render_reference_with_seed(
        &scene,
        &camera,
        width,
        height,
        samples,
        GLASS_REFRACTION_SEED,
    );

    let ref_rgba = ref_img.to_rgba8();
    format_glass_refraction_json(width, height, samples, &scene, cmds.words(), &ref_rgba)
}
