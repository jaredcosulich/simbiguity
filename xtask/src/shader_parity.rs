//! Emits exact `f64` Rust reference grids for headless WebGL2 shader parity tests.
//!
//! ```text
//! cargo run -q -p xtask -- shader-parity-ref shadow-filter [--size N] [--angle DEG] [--frames CSV]
//! cargo run -q -p xtask -- shader-parity-ref shadow-cascades [--atlas-size N]
//! ```
//!
//! Calling `simbiguity_render::shadow_filter` and `simbiguity_render::shadow_cascades`
//! directly from Rust eliminates any duplicated JS reference copy in the parity
//! test harness.

use std::fmt::Write as _;

use simbiguity_render::shadow::{
    filter_lit_fraction, shadow_rotation_angle, FAR, MAX_FILTER_TEXELS, MIN_FILTER_TEXELS,
};
use simbiguity_render::taa::JITTER_PERIOD;

#[cfg(test)]
use crate::shader_parity_cascades::{
    compute_shadow_cascades_ref, find_cascade_probe, format_shadow_cascades_json,
    select_cascade_for_point, DEFAULT_CASCADE_ATLAS_SIZE,
};
use crate::shader_parity_cascades::{parse_shadow_cascades_args, shadow_cascades_reference_json};
#[cfg(test)]
use simbiguity_math::Vec3;
#[cfg(test)]
use simbiguity_render::shadow::CASCADE_COUNT;

/// Default synthetic shadow-map side length (texels).
pub const DEFAULT_MAP_SIZE: usize = 64;
/// Default tilted shadow-edge angle (degrees).
pub const DEFAULT_EDGE_ANGLE_DEG: f64 = 30.0;
/// Default receiver distance along the overhead sun ray (metres).
pub const DEFAULT_RECEIVER_DISTANCE: f64 = 2.0;
/// Default soft penumbra filter radius (texels).
pub const DEFAULT_SOFT_RADIUS: f64 = 5.0;
/// Default near-hard sun angular size parameter (`tan(angular_radius)`).
pub const DEFAULT_SUN_LIGHT_SIZE: f64 = 0.00465;
/// Default TAA frames evaluated for soft-penumbra parity (includes `16 == 0` wrap).
pub const DEFAULT_FRAMES: &[u64] = &[0, 7, 16];

/// Configuration for `shader-parity-ref shadow-filter`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowFilterRefConfig {
    /// Side length of the square synthetic shadow map, texels.
    pub size: usize,
    /// Angle of the synthetic shadow edge relative to the texel grid, degrees.
    pub edge_angle_deg: f64,
    /// Receiver distance from the light plane, metres.
    pub receiver_distance: f64,
    /// Soft-penumbra filter radius, texels.
    pub soft_radius: f64,
    /// Near-hard sun light size (`lightSize` uniform; `radius = lightSize * 1.5`).
    pub sun_light_size: f64,
    /// `u_shadowFrame` values to evaluate for soft-penumbra parity.
    pub frames: Vec<u64>,
}

impl Default for ShadowFilterRefConfig {
    fn default() -> Self {
        Self {
            size: DEFAULT_MAP_SIZE,
            edge_angle_deg: DEFAULT_EDGE_ANGLE_DEG,
            receiver_distance: DEFAULT_RECEIVER_DISTANCE,
            soft_radius: DEFAULT_SOFT_RADIUS,
            sun_light_size: DEFAULT_SUN_LIGHT_SIZE,
            frames: DEFAULT_FRAMES.to_vec(),
        }
    }
}

/// Precomputed shadow-filter reference payload derived directly from
/// `simbiguity_render::shadow_filter`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowFilterRef {
    /// Configuration used to generate the grids.
    pub config: ShadowFilterRefConfig,
    /// Synthetic tilted-edge distance map (`size × size`).
    pub edge_map: Vec<f32>,
    /// Uniform blocker distance map (`size × size`, every texel `1.0`).
    pub all_dark_map: Vec<f32>,
    /// Soft-penumbra reference grids keyed by `u_shadowFrame`.
    pub soft_grids: Vec<(u64, Vec<f64>)>,
    /// Near-hard sun reference grid (`radius = sun_light_size * 1.5`, frame 0).
    pub sun_hard_grid: Vec<f64>,
    /// All-dark reference grid (frame 0).
    pub all_dark_grid: Vec<f64>,
}

/// Entry point for `cargo run -q -p xtask -- shader-parity-ref <target> [flags]`.
pub fn run(args: &[String]) -> Result<(), String> {
    let json = run_to_json(args)?;
    println!("{json}");
    Ok(())
}

/// Dispatches `shader-parity-ref` arguments and returns the serialized JSON payload.
pub fn run_to_json(args: &[String]) -> Result<String, String> {
    let Some(target) = args.first().map(String::as_str) else {
        return Err(
            "usage: shader-parity-ref <shadow-filter|shadow-cascades|pbr|composite|p1|p2|moonlit-twinkle|glass-refraction> [options]"
                .into(),
        );
    };
    match target {
        "shadow-filter" => {
            let cfg = parse_shadow_filter_args(&args[1..])?;
            Ok(shadow_filter_reference_json(&cfg))
        }
        "shadow-cascades" => {
            let atlas_size = parse_shadow_cascades_args(&args[1..])?;
            Ok(shadow_cascades_reference_json(atlas_size))
        }
        "pbr" => {
            if !args[1..].is_empty() {
                return Err(format!("unknown argument `{}`", args[1]));
            }
            Ok(crate::shader_parity_pbr::pbr_reference_json())
        }
        "composite" => {
            if !args[1..].is_empty() {
                return Err(format!("unknown argument `{}`", args[1]));
            }
            Ok(crate::shader_parity_composite::composite_reference_json())
        }
        "p1" => {
            if !args[1..].is_empty() {
                return Err(format!("unknown argument `{}`", args[1]));
            }
            Ok(crate::shader_parity_p1::p1_reference_json())
        }
        "p2" => {
            if !args[1..].is_empty() {
                return Err(format!("unknown argument `{}`", args[1]));
            }
            Ok(crate::shader_parity_p2::p2_reference_json())
        }
        "moonlit-twinkle" => {
            let (width, height, frames) = crate::realism::parse_moonlit_twinkle_args(
                &args[1..],
                (
                    crate::realism::MOONLIT_TWINKLE_WIDTH,
                    crate::realism::MOONLIT_TWINKLE_HEIGHT,
                    crate::realism::MOONLIT_TWINKLE_FRAMES,
                ),
                1,
            )?;
            Ok(crate::realism::moonlit_twinkle_payload_json(
                width, height, frames,
            ))
        }
        "glass-refraction" => {
            let (width, height, samples) =
                crate::shader_parity_refraction::parse_glass_refraction_args(&args[1..])?;
            Ok(
                crate::shader_parity_refraction::glass_refraction_payload_json(
                    width, height, samples,
                ),
            )
        }
        other => Err(format!(
            "unknown shader-parity-ref target `{other}` (expected `shadow-filter`, `shadow-cascades`, `pbr`, `composite`, `p1`, `p2`, `moonlit-twinkle`, or `glass-refraction`)"
        )),
    }
}

/// Parses CLI flags for `shader-parity-ref shadow-filter`.
pub fn parse_shadow_filter_args(args: &[String]) -> Result<ShadowFilterRefConfig, String> {
    let mut cfg = ShadowFilterRefConfig::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--size" => {
                i += 1;
                let raw = args.get(i).ok_or("--size needs a positive integer")?;
                cfg.size = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("invalid --size `{raw}`"))?;
            }
            "--angle" => {
                i += 1;
                let raw = args.get(i).ok_or("--angle needs a number in degrees")?;
                cfg.edge_angle_deg = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| format!("invalid --angle `{raw}`"))?;
            }
            "--frames" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or("--frames needs a comma-separated list of integers")?;
                cfg.frames = parse_frames_csv(raw)?;
            }
            "--soft-radius" => {
                i += 1;
                let raw = args.get(i).ok_or("--soft-radius needs a finite number")?;
                cfg.soft_radius = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .ok_or_else(|| format!("invalid --soft-radius `{raw}`"))?;
            }
            "--sun-light-size" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or("--sun-light-size needs a finite non-negative number")?;
                cfg.sun_light_size = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| format!("invalid --sun-light-size `{raw}`"))?;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    Ok(cfg)
}

/// Parses a non-empty comma-separated list of `u64` TAA frame indices.
pub fn parse_frames_csv(raw: &str) -> Result<Vec<u64>, String> {
    if raw.trim().is_empty() {
        return Err("--frames must contain at least one frame".into());
    }
    raw.split(',')
        .map(|part| {
            part.trim()
                .parse::<u64>()
                .map_err(|_| format!("invalid frame `{part}` in --frames"))
        })
        .collect()
}

/// Builds the synthetic tilted-edge shadow map matching
/// `simbiguity_render::shadow_filter::tests::tilted_edge_map`: blocker depth
/// `1.0` on one half of the angled line and [`FAR`] on the other.
pub fn tilted_edge_map(size: usize, angle_rad: f64) -> Vec<f32> {
    if size == 0 {
        return Vec::new();
    }
    let (dx, dy) = (angle_rad.cos(), angle_rad.sin());
    let half = size as f64 * 0.5;
    (0..size * size)
        .map(|i| {
            let x = (i % size) as f64 + 0.5 - half;
            let y = (i / size) as f64 + 0.5 - half;
            if x * dy - y * dx > 0.0 {
                1.0
            } else {
                FAR
            }
        })
        .collect()
}

/// Evaluates `simbiguity_render::shadow_filter::filter_lit_fraction` across
/// every pixel centre `(px + 0.5, py + 0.5)` of a `size × size` grid.
pub fn evaluate_shadow_filter_grid(
    map: &[f32],
    size: usize,
    radius_texels: f64,
    frame: u64,
    receiver_distance: f64,
) -> Vec<f64> {
    let mut grid = Vec::with_capacity(size * size);
    let inv_size = 1.0 / size as f64;
    for py in 0..size {
        for px in 0..size {
            let fx = px as f64 + 0.5;
            let fy = py as f64 + 0.5;
            let uv = [fx * inv_size, fy * inv_size];
            let angle = shadow_rotation_angle(fx, fy, frame);
            let lit =
                filter_lit_fraction(map, size, uv, radius_texels, angle, receiver_distance, true);
            grid.push(lit);
        }
    }
    grid
}

/// Computes the exact `f64` shadow-filter reference grids directly from
/// `simbiguity_render::shadow_filter`.
pub fn compute_shadow_filter_ref(cfg: &ShadowFilterRefConfig) -> ShadowFilterRef {
    let edge_map = tilted_edge_map(cfg.size, cfg.edge_angle_deg.to_radians());
    let all_dark_map = vec![1.0f32; cfg.size * cfg.size];

    let soft_grids = cfg
        .frames
        .iter()
        .map(|&frame| {
            (
                frame,
                evaluate_shadow_filter_grid(
                    &edge_map,
                    cfg.size,
                    cfg.soft_radius,
                    frame,
                    cfg.receiver_distance,
                ),
            )
        })
        .collect();
    // In `pbr.frag`, gap = dr - blocker = 2.5 - 1.0 = 1.5, so penumbra_texels = lightSize * 1.5.
    let sun_hard_grid = evaluate_shadow_filter_grid(
        &edge_map,
        cfg.size,
        cfg.sun_light_size * 1.5,
        0,
        cfg.receiver_distance,
    );
    let all_dark_grid = evaluate_shadow_filter_grid(
        &all_dark_map,
        cfg.size,
        cfg.soft_radius,
        0,
        cfg.receiver_distance,
    );

    ShadowFilterRef {
        config: cfg.clone(),
        edge_map,
        all_dark_map,
        soft_grids,
        sun_hard_grid,
        all_dark_grid,
    }
}

/// Serializes a computed [`ShadowFilterRef`] payload into compact JSON.
pub fn format_shadow_filter_json(data: &ShadowFilterRef) -> String {
    let cfg = &data.config;
    let mut out = String::with_capacity(cfg.size * cfg.size * 64);
    out.push('{');
    let _ = write!(
        out,
        "\"target\":\"shadow-filter\",\"source\":\"crates/simbiguity-render/src/shadow_filter.rs\",\"size\":{},\"edgeAngleDeg\":{},\"receiverDistance\":{},\"softRadius\":{},\"sunLightSize\":{},\"minFilterTexels\":{},\"maxFilterTexels\":{},\"jitterPeriod\":{},\"far\":{},\"frames\":[",
        cfg.size,
        cfg.edge_angle_deg,
        cfg.receiver_distance,
        cfg.soft_radius,
        cfg.sun_light_size,
        MIN_FILTER_TEXELS,
        MAX_FILTER_TEXELS,
        JITTER_PERIOD,
        f64::from(FAR)
    );
    for (i, frame) in cfg.frames.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{frame}");
    }
    out.push_str("],\"maps\":{\"edge\":");
    write_f32_array(&mut out, &data.edge_map);
    out.push_str(",\"allDark\":");
    write_f32_array(&mut out, &data.all_dark_map);
    out.push_str("},\"grids\":{\"soft\":{");
    for (i, (frame, grid)) in data.soft_grids.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "\"{frame}\":");
        write_f64_array(&mut out, grid);
    }
    out.push_str("},\"sunHard\":");
    write_f64_array(&mut out, &data.sun_hard_grid);
    out.push_str(",\"allDark\":");
    write_f64_array(&mut out, &data.all_dark_grid);
    out.push_str("}}");
    out
}

/// Computes the complete `shadow-filter` reference payload directly from
/// `simbiguity_render::shadow_filter` and serializes it as JSON.
pub fn shadow_filter_reference_json(cfg: &ShadowFilterRefConfig) -> String {
    format_shadow_filter_json(&compute_shadow_filter_ref(cfg))
}

fn write_f32_array(out: &mut String, values: &[f32]) {
    crate::shader_parity_json::write_f32_slice(out, values);
}

fn write_f64_array(out: &mut String, values: &[f64]) {
    crate::shader_parity_json::write_f64_slice(out, values);
}

#[cfg(test)]
#[path = "shader_parity_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "shader_parity_p0_tests.rs"]
mod p0_tests;

#[cfg(test)]
#[path = "shader_parity_composite_tests.rs"]
mod composite_tests;

#[cfg(test)]
#[path = "shader_parity_p1_p2_tests.rs"]
mod p1_p2_tests;
