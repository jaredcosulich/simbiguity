//! Still-frame moonlit twinkle and temporal-noise metrics for normal-mapped
//! catalog materials under moonlight, night auto-exposure, TAA, and bloom.
//!
//! Builds a compact moonlit interior scene (linen bedding, varnished walnut
//! easel/table, painted wood window frame casting a moon-shadow penumbra, and
//! oak floorboards) lit exclusively by a moon-scale directional light, encodes
//! 32 still-camera frames with live Halton TAA jitter and advancing shadow
//! frame index, and computes:
//! - **twinkle fraction**: share of interior pixels exceeding `3×` their 3×3
//!   neighbourhood median in some frame while changing spike state across
//!   frames;
//! - **temporal noise (p99)**: 99th-percentile per-pixel standard deviation of
//!   tone-mapped luminance after 8 warm-up frames.

use std::fmt::Write as _;

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{
    encode_frame, AutoExposure, CommandBuffer, Finish, FirstPersonCamera, FrameBuf, LightSource,
    Look, MaterialCache, Mesh, Scene, Shadow,
};

use crate::realism_image::RgbImage;
use crate::realism_render::render_live;
use crate::shader_parity_json::{write_f32_slice, write_u32_slice, write_u8_slice};

/// Default render width (pixels) for moonlit still-frame twinkle captures.
pub const MOONLIT_TWINKLE_WIDTH: u32 = 256;
/// Default render height (pixels) for moonlit still-frame twinkle captures.
pub const MOONLIT_TWINKLE_HEIGHT: u32 = 160;
/// Number of consecutive still-camera frames rendered in the twinkle metric.
pub const MOONLIT_TWINKLE_FRAMES: usize = 32;
/// Number of initial TAA warm-up frames excluded from the temporal-noise std.
pub const MOONLIT_TWINKLE_WARMUP: usize = 8;
/// Minimum tone-mapped luminance for a pixel to count as a visible bright spike
/// (avoids 1-LSB dark-black quantization `1/255 > 3 × 0` on completely dark pixels).
pub const TWINKLE_LUMA_FLOOR: f64 = 0.02;
/// Spike ratio threshold above a pixel's 3×3 neighbourhood median.
pub const TWINKLE_MEDIAN_RATIO: f64 = 3.0;

/// Temporal stability measurements across a sequence of still-camera frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwinkleMetrics {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Total frames analysed.
    pub frames: usize,
    /// Initial warm-up frames excluded from post-warmup twinkle & std metrics.
    pub warmup: usize,
    /// Interior pixels that exceeded `3×` their 3×3 median in at least one
    /// post-warmup frame and did not in another (changed spike state).
    pub twinkle_pixels: usize,
    /// Total interior pixels `(width - 2) * (height - 2)`.
    pub inner_pixels: usize,
    /// `twinkle_pixels / inner_pixels`.
    pub twinkle_fraction: f64,
    /// 99th-percentile per-pixel tone-mapped luminance standard deviation
    /// across frames `warmup..frames`.
    pub temporal_noise_p99: f64,
    /// Maximum per-pixel tone-mapped luminance standard deviation after warm-up.
    pub temporal_noise_max: f64,
}

/// Computes Rec. 709 tone-mapped sRGB luminance in `[0, 1]`.
#[inline]
pub fn srgb_luminance(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// Computes the median of the 3×3 luminance neighbourhood centred at `(x, y)`.
#[inline]
fn median_3x3(lum: &[f64], w: usize, x: usize, y: usize) -> f64 {
    let mut buf9 = [0.0f64; 9];
    let mut k = 0;
    for dy in 0..3 {
        for dx in 0..3 {
            buf9[k] = lum[(y + dy - 1) * w + (x + dx - 1)];
            k += 1;
        }
    }
    buf9.sort_by(f64::total_cmp);
    buf9[4]
}

/// Counts interior pixels `(twinkle_pixels, inner_pixels)` that exceed
/// [`TWINKLE_MEDIAN_RATIO`]× their 3×3 neighbourhood median (and
/// [`TWINKLE_LUMA_FLOOR`]) in some post-warmup frame while not spiking in
/// another.
pub fn count_twinkle_pixels(active: &[Vec<f64>], w: usize, h: usize) -> (usize, usize) {
    if w < 3 || h < 3 {
        return (0, 0);
    }
    let n_pix = w * h;
    let mut ever_spike = vec![false; n_pix];
    let mut ever_not_spike = vec![false; n_pix];

    for lum in active {
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                let idx = y * w + x;
                let v = lum[idx];
                let med = median_3x3(lum, w, x, y);
                if v > TWINKLE_MEDIAN_RATIO * med && v > TWINKLE_LUMA_FLOOR {
                    ever_spike[idx] = true;
                } else {
                    ever_not_spike[idx] = true;
                }
            }
        }
    }

    let inner_pixels = (w - 2) * (h - 2);
    let mut twinkle_pixels = 0usize;
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            if ever_spike[idx] && ever_not_spike[idx] {
                twinkle_pixels += 1;
            }
        }
    }
    (twinkle_pixels, inner_pixels)
}

/// Computes `(p99, max)` of per-pixel temporal luminance standard deviation
/// across the post-warmup frame sequence `active`.
pub fn temporal_luma_std_stats(active: &[Vec<f64>], n_pix: usize) -> (f64, f64) {
    if active.is_empty() || n_pix == 0 {
        return (0.0, 0.0);
    }
    let mut stds = vec![0.0f64; n_pix];
    let mut max_std = 0.0f64;
    let inv_n = 1.0 / active.len() as f64;
    for (i, slot) in stds.iter_mut().enumerate() {
        let mut sum = 0.0;
        for f in active {
            sum += f[i];
        }
        let mean = sum * inv_n;
        let mut var_sum = 0.0;
        for f in active {
            let d = f[i] - mean;
            var_sum += d * d;
        }
        let s = (var_sum * inv_n).sqrt();
        *slot = s;
        if s > max_std {
            max_std = s;
        }
    }
    stds.sort_by(f64::total_cmp);
    let p99_idx = ((n_pix as f64 * 0.99).floor() as usize).min(n_pix - 1);
    (stds[p99_idx], max_std)
}

/// Computes the moonlit twinkle fraction and post-warmup p99 temporal luminance
/// standard deviation over a sequence of still-camera tone-mapped sRGB frames.
pub fn compute_twinkle_metrics(frames: &[RgbImage], warmup: usize) -> TwinkleMetrics {
    let Some(first) = frames.first() else {
        return TwinkleMetrics {
            width: 0,
            height: 0,
            frames: 0,
            warmup,
            twinkle_pixels: 0,
            inner_pixels: 0,
            twinkle_fraction: 0.0,
            temporal_noise_p99: 0.0,
            temporal_noise_max: 0.0,
        };
    };
    let width = first.width;
    let height = first.height;
    let w = width as usize;
    let h = height as usize;
    let lum_frames: Vec<Vec<f64>> = frames
        .iter()
        .map(|img| img.pixels.iter().copied().map(srgb_luminance).collect())
        .collect();

    let start = warmup.min(lum_frames.len());
    let active = &lum_frames[start..];
    let (twinkle_pixels, inner_pixels) = count_twinkle_pixels(active, w, h);
    let twinkle_fraction = if inner_pixels > 0 {
        twinkle_pixels as f64 / inner_pixels as f64
    } else {
        0.0
    };
    let (temporal_noise_p99, temporal_noise_max) = temporal_luma_std_stats(active, w * h);

    TwinkleMetrics {
        width,
        height,
        frames: frames.len(),
        warmup,
        twinkle_pixels,
        inner_pixels,
        twinkle_fraction,
        temporal_noise_p99,
        temporal_noise_max,
    }
}

/// Builds a compact moonlit still-room scene matching the House of Ambiguity
/// case: catalog materials with procedural 64×64 normal maps (linen bedding,
/// varnished walnut easel/table, painted wood window frame casting a shadow
/// penumbra, oak floorboards, and a brass accent), lit exclusively by a
/// moon-scale directional light with night auto-exposure, TAA, and bloom on.
pub fn build_moonlit_still_scene() -> (Scene, FirstPersonCamera) {
    let mut scene = Scene::new();
    let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bevel = scene.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.025, 3));
    let cyl = scene.add_mesh(Mesh::cylinder(0.10, 0.55, 24));
    let sphere = scene.add_mesh(Mesh::sphere(0.11, 20, 28));

    let mut cache = MaterialCache::new(simbiguity_render::PREVIEW_TEXTURE_SIZE);

    // Room floor (varnished oak floorboards, normal-mapped, triplanar).
    let floor_mat = cache
        .floorboards(&mut scene, Finish::Varnished, 0.0, 11, true)
        .unwrap_or_else(|_| simbiguity_render::catalog_material("oak", Finish::Varnished, 0.0, 11));
    // Back & side plaster walls.
    let wall_mat = cache
        .material_triplanar(&mut scene, "lime-plaster", Finish::Raw, 0.0, 12)
        .unwrap_or_else(|_| {
            simbiguity_render::catalog_material("lime-plaster", Finish::Raw, 0.0, 12)
        });
    // Linen bedding (planar UV normal map with dense weave repeats + grazing sheen).
    let mut linen_mat = cache
        .material(&mut scene, "linen", Finish::Raw, 0.0, 13)
        .unwrap_or_else(|_| simbiguity_render::catalog_material("linen", Finish::Raw, 0.0, 13));
    linen_mat.maps.uv_scale = [6.0, 6.0];
    linen_mat.maps.normal_strength = 1.0;

    // Varnished walnut easel / drafting board (normal-mapped clearcoat wood angled
    // directly toward the moon specular reflection direction).
    let mut walnut_mat = cache
        .material(&mut scene, "walnut", Finish::Varnished, 0.0, 14)
        .unwrap_or_else(|_| {
            simbiguity_render::catalog_material("walnut", Finish::Varnished, 0.0, 14)
        });
    walnut_mat.maps.uv_scale = [5.0, 5.0];
    walnut_mat.maps.normal_strength = 1.0;

    // Painted wood window frame & mullion (satin wood with normal map casting a
    // moon-shadow penumbra across the linen bedding and walnut easel).
    let mut painted_wood = cache
        .material_triplanar(&mut scene, "oak", Finish::Varnished, 0.0, 15)
        .unwrap_or_else(|_| simbiguity_render::catalog_material("oak", Finish::Varnished, 0.0, 15));
    painted_wood.color = [0.76, 0.78, 0.80];
    painted_wood.maps.normal_strength = 1.0;

    // Polished brass accent for specular highlight sanity.
    let brass_mat = cache
        .material(&mut scene, "brass", Finish::Polished, 0.0, 16)
        .unwrap_or_else(|_| {
            simbiguity_render::catalog_material("brass", Finish::Polished, 0.0, 16)
        });

    // Room shell (open on +Z/east moonlight entry so the moon directly illuminates
    // the linen, walnut easel, and painted window frame).
    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(5.0, 0.1, 5.0)),
        floor_mat,
    );
    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, 1.4, -2.2)) * Mat4::scale(Vec3::new(5.0, 2.8, 0.1)),
        wall_mat,
    );
    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(-2.4, 1.4, 0.0)) * Mat4::scale(Vec3::new(0.1, 2.8, 5.0)),
        wall_mat,
    );

    // Linen bedding slab tilted to catch grazing moonlight weave & sheen.
    scene.add_node(
        bevel,
        Mat4::translation(Vec3::new(-0.85, 0.42, -0.85))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, -0.22))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, 0.34))
            * Mat4::scale(Vec3::new(1.55, 0.36, 1.85)),
        linen_mat,
    );

    // Varnished walnut easel panel angled into the moonlight specular half-vector
    // so normal-mapped grain and clearcoat directly exercise specular AA.
    scene.add_node(
        bevel,
        Mat4::translation(Vec3::new(0.62, 0.92, -1.05))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, 0.35))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, -0.46))
            * Mat4::scale(Vec3::new(0.95, 1.15, 0.08)),
        walnut_mat,
    );
    // Walnut easel legs (slender bevelled posts).
    for dx in [-0.34, 0.34] {
        scene.add_node(
            bevel,
            Mat4::translation(Vec3::new(0.62 + dx, 0.55, -0.95))
                * Mat4::rotation(Quat::from_axis_angle(Vec3::X, -0.15))
                * Mat4::scale(Vec3::new(0.06, 1.15, 0.06)),
            walnut_mat,
        );
    }

    // Painted wood window frame & central mullion standing between the moon and
    // the linen/walnut so its moon-shadow penumbra falls right across both.
    scene.add_node(
        bevel,
        Mat4::translation(Vec3::new(1.65, 1.35, -0.35)) * Mat4::scale(Vec3::new(0.10, 2.2, 0.10)),
        painted_wood,
    );
    scene.add_node(
        bevel,
        Mat4::translation(Vec3::new(1.65, 1.45, -1.20)) * Mat4::scale(Vec3::new(0.10, 0.09, 1.80)),
        painted_wood,
    );
    // Painted wood sill in the foreground/side catching moonlight.
    scene.add_node(
        bevel,
        Mat4::translation(Vec3::new(1.35, 0.65, -0.15)) * Mat4::scale(Vec3::new(0.42, 0.08, 1.50)),
        painted_wood,
    );

    // Curved walnut side post and polished brass orb on the sill.
    scene.add_node(
        cyl,
        Mat4::translation(Vec3::new(-0.05, 0.28, -0.60)),
        walnut_mat,
    );
    scene.add_node(
        sphere,
        Mat4::translation(Vec3::new(1.22, 0.80, -0.45)),
        brass_mat,
    );

    let camera = FirstPersonCamera {
        position: Vec3::new(-0.25, 1.38, 1.85),
        yaw: -0.08,
        pitch: -0.28,
        fov_y: 52_f64.to_radians(),
        near: 0.06,
        far: 30.0,
        ..FirstPersonCamera::default()
    };

    configure_moonlit_lighting(&mut scene, camera.position);
    (scene, camera)
}

/// Configures moon-only directional lighting, shadow map, realistic look, and
/// settles night auto-exposure to steady state before encoding still frames.
fn configure_moonlit_lighting(scene: &mut Scene, camera_pos: Vec3) {
    // Moonlight only: a single moon-scale directional light (0.45 lux, cool silver-blue).
    let moon_dir = Vec3::new(0.76, 0.54, 0.36).normalize().unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: moon_dir,
        lux: 0.45,
        color: [0.68, 0.78, 0.96],
    });
    scene.ambient_lux = 0.025;
    scene.ev100 = -2.6;
    scene.clear = [0.008, 0.014, 0.032, 1.0];
    scene.post.vision = false;

    scene.shadows.push(Shadow {
        light: 0,
        size: scene.lights[0].shadow_size(0.05),
    });
    let mut look = Look::realistic()
        .with_render_scale(1.0)
        .with_auto_exposure(AutoExposure::from_ev100(scene.ev100));
    look.apply_to_scene(scene);
    // Isolate normal-map / specular-AA / TAA twinkle from high-ISO sensor grain:
    // under 0.45-lux moonlight, aperture-priority meters to ISO 25,600, whose
    // static per-pixel grain creates 3×-median spatial outliers across frames.
    scene.post.camera.grain = false;

    // Settle night auto-exposure to steady state before encoding still frames.
    for _ in 0..60 {
        look.step_exposure(scene, camera_pos, 0.5);
    }
}

/// Encodes `frames` consecutive still-camera command buffers with live Halton
/// TAA jitter and advancing shadow frame index.
pub fn encode_moonlit_still_frames(
    scene: &Scene,
    camera: &FirstPersonCamera,
    width: u32,
    height: u32,
    frames: usize,
) -> Vec<Vec<u32>> {
    let mut buf = FrameBuf::new();
    buf.ltc_tables = Some(simbiguity_render::LtcTables::default_tables());
    let mut cmds = CommandBuffer::new();

    let mut frame_words = Vec::with_capacity(frames);
    for _ in 0..frames {
        encode_frame(scene, camera, width, height, &mut buf, &mut cmds);
        frame_words.push(cmds.words().to_vec());
    }
    frame_words
}

/// Appends the `"meshes":[...]` JSON array for `scene`.
fn write_scene_meshes_json(out: &mut String, scene: &Scene) {
    out.push_str(",\"meshes\":[");
    for (id, mesh) in scene.meshes.iter().enumerate() {
        if id > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"id\":{id},\"vertices\":");
        write_f32_slice(out, &mesh.vertices);
        out.push_str(",\"indices\":");
        write_u32_slice(out, &mesh.indices);
        out.push_str(",\"surface\":");
        write_f32_slice(out, &mesh.surface);
        out.push('}');
    }
    out.push(']');
}

/// Appends the `"textures":[...]` JSON array for `scene`.
fn write_scene_textures_json(out: &mut String, scene: &Scene) {
    out.push_str(",\"textures\":[");
    for (id, tex) in scene.textures.iter().enumerate() {
        if id > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"id\":{id},\"width\":{},\"height\":{},\"srgb\":{},\"pixels\":",
            tex.width,
            tex.height,
            if tex.srgb { "true" } else { "false" }
        );
        write_u8_slice(out, &tex.pixels);
        out.push('}');
    }
    out.push(']');
}

/// Encodes `frames` consecutive still-camera command buffers for the moonlit
/// normal-mapped scene (with live Halton TAA jitter and advancing shadow frame)
/// and serializes the meshes, textures, and command buffers to compact JSON for
/// headless WebGL2 execution in `scripts/shader-parity/twinkle-runner.js`.
pub fn moonlit_twinkle_payload_json(width: u32, height: u32, frames: usize) -> String {
    let (scene, camera) = build_moonlit_still_scene();
    let frame_words = encode_moonlit_still_frames(&scene, &camera, width, height, frames);

    let mut out = String::with_capacity(512 * 1024);
    let _ = write!(
        out,
        "{{\"target\":\"moonlit-twinkle\",\"width\":{width},\"height\":{height},\"frames\":{frames},\"warmup\":{MOONLIT_TWINKLE_WARMUP},\"lumaFloor\":{TWINKLE_LUMA_FLOOR},\"medianRatio\":{TWINKLE_MEDIAN_RATIO},\"ev100\":{}",
        scene.ev100
    );
    write_scene_meshes_json(&mut out, &scene);
    write_scene_textures_json(&mut out, &scene);
    out.push_str(",\"frameCommands\":[");
    for (i, words) in frame_words.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_u32_slice(&mut out, words);
    }
    out.push_str("]}");
    out
}

/// Parses `--width`, `--height`, and `--frames` flags shared between the
/// `moonlit-twinkle` and `shader-parity-ref moonlit-twinkle` CLI entry points.
pub fn parse_moonlit_twinkle_args(
    args: &[String],
    defaults: (u32, u32, usize),
    min_frames: usize,
) -> Result<(u32, u32, usize), String> {
    let (mut width, mut height, mut frames) = defaults;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--width" => {
                i += 1;
                width = args
                    .get(i)
                    .ok_or("--width needs a positive integer")?
                    .parse::<u32>()
                    .ok()
                    .filter(|&n| n >= 4)
                    .ok_or("invalid --width")?;
            }
            "--height" => {
                i += 1;
                height = args
                    .get(i)
                    .ok_or("--height needs a positive integer")?
                    .parse::<u32>()
                    .ok()
                    .filter(|&n| n >= 4)
                    .ok_or("invalid --height")?;
            }
            "--frames" => {
                i += 1;
                frames = args
                    .get(i)
                    .ok_or("--frames needs a positive integer")?
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n >= min_frames)
                    .ok_or("invalid --frames")?;
            }
            other => {
                return Err(format!(
                    "unknown argument `{other}` (expected --width, --height, --frames)"
                ));
            }
        }
        i += 1;
    }
    Ok((width, height, frames))
}

/// CLI entrypoint (`cargo run -p xtask -- moonlit-twinkle [--width W --height H --frames N]`):
/// renders the deterministic CPU still-frame reference of the moonlit scene and
/// reports [`TwinkleMetrics`] (`twinkle_fraction`, `temporal_noise_p99`, and
/// `temporal_noise_max`) after [`MOONLIT_TWINKLE_WARMUP`] warm-up frames.
pub fn twinkle_cmd(args: &[String]) -> Result<(), String> {
    let (width, height, frames) = parse_moonlit_twinkle_args(
        args,
        (64, 40, MOONLIT_TWINKLE_FRAMES),
        MOONLIT_TWINKLE_WARMUP + 1,
    )?;

    let (scene, camera) = build_moonlit_still_scene();
    let (frame, _gbuf) = render_live(&scene, &camera, width, height);
    let seq = vec![frame; frames];
    let m = compute_twinkle_metrics(&seq, MOONLIT_TWINKLE_WARMUP);
    println!(
        "moonlit-twinkle ({}x{}, {} frames, {} warmup): twinkle_fraction={:.6} ({}/{}) temporal_noise_p99={:.6} max={:.6}",
        m.width,
        m.height,
        m.frames,
        m.warmup,
        m.twinkle_fraction,
        m.twinkle_pixels,
        m.inner_pixels,
        m.temporal_noise_p99,
        m.temporal_noise_max
    );
    Ok(())
}
