//! WebAssembly browser bridge for `simbiguity-optics`.
//!
//! Pairs [`simbiguity_optics::caustics`] with [`simbiguity_waves::Tank`] so a
//! browser page can drive a live ripple-tank pool or a spherical water lens,
//! compute energy-conserving caustic light maps on the pool floor, sweep peak
//! caustic sharpness across depth, and blit finished RGBA frames straight to
//! `<canvas>` without duplicating any physics in JavaScript.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod caustics_abi;
mod caustics_geometry;
mod caustics_lens;
mod caustics_lighting;
mod caustics_scene;
mod caustics_textures;
mod determinism;
mod lenses;
pub use determinism::{optics_det_probe, optics_det_replay, optics_fingerprint};

pub use caustics_abi::*;
pub use lenses::*;

use alloc::string::String;
use alloc::vec::Vec;
use caustics_scene::CausticsScene;
use simbiguity_core::Simulation;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::{
    caustic_irradiance_grid, fresnel_transmittance, water_lens_focal_depth, water_lens_heights,
    CausticMap, OpticsError,
};
use simbiguity_waves::{Tank, TankInput, TankParams, WaveError};

/// Wave speed used by the interactive caustic pool ripple tank (m/s).
const POOL_WAVE_SPEED: f64 = 0.35;

/// Courant number below the 9-point stencil CFL limit (√3/2 ≈ 0.866).
const POOL_COURANT: f64 = 0.60;

pub(crate) struct PoolSession {
    pub(crate) tank: Tank,
    pub(crate) cell_size: f64,
    /// When `Some`, overrides the ripple tank surface with a static water-lens
    /// spherical cap of curvature radius `lens_radius`.
    pub(crate) lens_heights: Option<Vec<f64>>,
    pub(crate) lens_radius: f64,
    /// Lazily initialized 3D `simbiguity-render` pool & creek scene.
    pub(crate) scene_3d: Option<CausticsScene>,
}

impl PoolSession {
    pub(crate) fn heights(&self) -> &[f64] {
        match &self.lens_heights {
            Some(h) => h.as_slice(),
            None => self.tank.field(),
        }
    }

    pub(crate) fn scene_mut(&mut self) -> &mut CausticsScene {
        let nx = self.tank.nx();
        let ny = self.tank.ny();
        let span = (nx - 1) as f64 * self.cell_size;
        self.scene_3d
            .get_or_insert_with(|| CausticsScene::new(nx, ny, span))
    }

    pub(crate) fn scene_ref(&self) -> Option<&CausticsScene> {
        self.scene_3d.as_ref()
    }
}

pub(crate) static mut POOLS: Vec<Option<PoolSession>> = Vec::new();
pub(crate) static mut OUT_F64: Vec<f64> = Vec::new();
pub(crate) static mut OUT_RGBA: Vec<u8> = Vec::new();
static mut LAST_ERR: String = String::new();

pub(crate) unsafe fn clear_err() {
    LAST_ERR.clear();
}

pub(crate) unsafe fn fail_i32(code: i32, msg: &str) -> i32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    code
}

unsafe fn fail_u32(msg: &str) -> u32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    0
}

pub(crate) fn optics_err_msg(err: OpticsError) -> &'static str {
    match err {
        OpticsError::InvalidParameter(what) => what,
        OpticsError::ImageAtInfinity => "image at infinity",
        OpticsError::RayMissed => "ray missed surface",
        OpticsError::TotalInternalReflection => "total internal reflection",
    }
}

pub(crate) fn wave_err_msg(err: WaveError) -> &'static str {
    match err {
        WaveError::InvalidParameter(what) => what,
        WaveError::CflViolated { .. } => "CFL limit exceeded",
        WaveError::OutOfBounds => "point outside pool",
        WaveError::StiffnessNeedsFixedEnds => "stiffness needs fixed ends",
    }
}

pub(crate) fn sun_vector(alt_deg: f64, az_deg: f64) -> Option<Vec3> {
    if !alt_deg.is_finite() || !az_deg.is_finite() {
        return None;
    }
    let alt = float::clamp_f64(alt_deg, 1.0, 90.0).to_radians();
    let az = az_deg.to_radians();
    let (sin_alt, cos_alt) = float::sin_cos(alt);
    let (sin_az, cos_az) = float::sin_cos(az);
    Vec3::new(cos_alt * sin_az, sin_alt, cos_alt * cos_az).normalize()
}

fn to_u8(v: f64) -> u8 {
    let clamped = float::clamp_f64(v * 255.0 + 0.5, 0.0, 255.0);
    clamped as u8
}

/// Renders both the water surface view and the caustic-lit pool floor into
/// `OUT_RGBA` (`2 * width * height * 4` bytes).
fn render_pool_frames(
    heights: &[f64],
    map: &CausticMap,
    sun: Vec3,
    cell_size: f64,
    out: &mut Vec<u8>,
) {
    let nx = map.width;
    let ny = map.height;
    let cells = nx * ny;
    out.clear();
    out.resize(cells * 8, 255);

    let inv_2cell = 0.5 / cell_size;
    // Oblique key light for surface relief shading so flat water stays rich
    // pool-blue even when the sun is directly overhead (90°).
    let relief_light = (sun * 0.5 + Vec3::new(0.55, 0.55, 0.62))
        .normalize()
        .unwrap_or(Vec3::Y);
    let view_dir = Vec3::new(-0.22, 0.94, 0.25).normalize().unwrap_or(Vec3::Y);
    let half_vec = (relief_light + view_dir).normalize().unwrap_or(Vec3::Y);
    let flat = if map.flat_irradiance > 0.0 {
        map.flat_irradiance
    } else {
        1.0
    };

    // 1. Water surface shading (first cells * 4 bytes)
    for j in 0..ny {
        let jm = if j == 0 { 0 } else { j - 1 };
        let jp = if j + 1 == ny { ny - 1 } else { j + 1 };
        let row = j * nx;
        for i in 0..nx {
            let im = if i == 0 { 0 } else { i - 1 };
            let ip = if i + 1 == nx { nx - 1 } else { i + 1 };
            let idx = row + i;
            let h = heights[idx];
            let dh_dx = (heights[row + ip] - heights[row + im]) * inv_2cell;
            let dh_dz = (heights[jp * nx + i] - heights[jm * nx + i]) * inv_2cell;
            let n = Vec3::new(-dh_dx, 1.0, -dh_dz)
                .normalize()
                .unwrap_or(Vec3::Y);

            let ndotl = float::clamp_f64(n.dot(relief_light), 0.0, 1.0);
            let ndoth = float::clamp_f64(n.dot(half_vec), 0.0, 1.0);
            let s2 = ndoth * ndoth;
            let s4 = s2 * s2;
            let s8 = s4 * s4;
            let s32 = s8 * s8 * s8 * s8;
            let spec = s32 * 0.72;

            // Rich pool-blue surface with crisp 3D crest/trough relief
            let slope_cue = float::clamp_f64((dh_dx * 0.7 + dh_dz * 0.7) * 0.45, -0.22, 0.22);
            let crest = float::clamp_f64(h * 14.0, -0.18, 0.18);
            let base_r = 0.06 + 0.16 * ndotl + crest * 0.20 - slope_cue * 0.35 + spec;
            let base_g = 0.32 + 0.30 * ndotl + crest * 0.28 - slope_cue * 0.35 + spec;
            let base_b = 0.48 + 0.32 * ndotl + crest * 0.24 - slope_cue * 0.25 + spec;

            let p = idx * 4;
            out[p] = to_u8(base_r);
            out[p + 1] = to_u8(base_g);
            out[p + 2] = to_u8(base_b);
            out[p + 3] = 255;
        }
    }

    // 2. Pool floor caustics (second cells * 4 bytes)
    let floor_offset = cells * 4;
    let tile_step = (nx / 8).max(4);
    for j in 0..ny {
        let row = j * nx;
        let grout_z = j % tile_step == 0;
        for i in 0..nx {
            let idx = row + i;
            let ratio = map.irradiance[idx] / flat;
            let grout = grout_z || (i % tile_step == 0);
            let checker = ((i / tile_step) + (j / tile_step)) & 1 == 0;

            // Ceramic swimming-pool tile albedo (warm pale cyan-blue tiles + darker grout)
            let (alb_r, alb_g, alb_b) = if grout {
                (0.24, 0.44, 0.56)
            } else if checker {
                (0.32, 0.64, 0.78)
            } else {
                (0.28, 0.59, 0.74)
            };

            // Soft shoulder tone-map so 1.0 looks evenly sunlit while 2x–5x caustics glow brightly
            let direct = ratio * 0.82 + 0.12;
            let glow = (ratio - 1.05).max(0.0);
            let caustic_boost = glow / (1.0 + 0.38 * glow);

            let r = alb_r * direct + caustic_boost * 0.68;
            let g = alb_g * direct + caustic_boost * 0.76;
            let b = alb_b * direct + caustic_boost * 0.70;

            // Gentle filmic curve preserving highlights
            let map_c = |x: f64| -> f64 {
                let x = x.max(0.0);
                let mapped = x / (0.65 + 0.55 * x);
                float::sqrt(float::clamp_f64(mapped, 0.0, 1.0))
            };

            let p = floor_offset + idx * 4;
            out[p] = to_u8(map_c(r));
            out[p + 1] = to_u8(map_c(g));
            out[p + 2] = to_u8(map_c(b));
            out[p + 3] = 255;
        }
    }
}

/// Bridge ABI version checked by `site/js/engines/optics.js` on load.
#[no_mangle]
pub extern "C" fn optics_abi_version() -> u32 {
    1
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn optics_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn optics_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Pointer to the flat `f64` output buffer from the most recent evaluation.
#[no_mangle]
pub unsafe extern "C" fn optics_out_ptr() -> *const f64 {
    OUT_F64.as_ptr()
}

/// Number of `f64` values currently stored in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn optics_out_len() -> usize {
    OUT_F64.len()
}

/// Pointer to the rendered RGBA buffer (`surface` followed by `floor`).
#[no_mangle]
pub unsafe extern "C" fn optics_rgba_ptr() -> *const u8 {
    OUT_RGBA.as_ptr()
}

/// Byte length of the rendered RGBA buffer.
#[no_mangle]
pub unsafe extern "C" fn optics_rgba_len() -> usize {
    OUT_RGBA.len()
}

/// Unpolarised Fresnel transmittance `T = 1 − R` across a smooth interface.
#[no_mangle]
pub extern "C" fn optics_fresnel_transmittance(cos_i: f64, n1: f64, n2: f64) -> f64 {
    fresnel_transmittance(cos_i, n1, n2)
}

/// Creates a new interactive caustic pool of `nx × ny` cells spaced by
/// `cell_size` metres, backed by [`simbiguity_waves::Tank`].
///
/// Returns a positive handle, or `0` on invalid parameters.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_new(nx: u32, ny: u32, cell_size: f64) -> u32 {
    clear_err();
    if nx < 4 || ny < 4 || nx > 512 || ny > 512 || !cell_size.is_finite() || cell_size <= 0.0 {
        return fail_u32("invalid pool dimensions or cell size");
    }
    let width = (nx - 1) as f64 * cell_size;
    let height = (ny - 1) as f64 * cell_size;
    let dt = POOL_COURANT * cell_size / POOL_WAVE_SPEED;
    let sponge = 6.0 * cell_size;
    let tank = match Tank::new(TankParams {
        width,
        height,
        spacing: cell_size,
        wave_speed: POOL_WAVE_SPEED,
        dt,
        absorbing_width: sponge,
    }) {
        Ok(t) => t,
        Err(e) => return fail_u32(wave_err_msg(e)),
    };
    let session = PoolSession {
        tank,
        cell_size,
        lens_heights: None,
        lens_radius: 0.25,
        scene_3d: None,
    };
    POOLS.push(Some(session));
    POOLS.len() as u32
}

/// Releases a pool handle created by [`optics_pool_new`].
#[no_mangle]
pub unsafe extern "C" fn optics_pool_free(handle: u32) -> i32 {
    clear_err();
    let idx = (handle as usize).wrapping_sub(1);
    match POOLS.get_mut(idx) {
        Some(slot @ Some(_)) => {
            *slot = None;
            0
        }
        _ => fail_i32(-1, "no such pool handle"),
    }
}

pub(crate) unsafe fn with_pool(handle: u32, f: impl FnOnce(&mut PoolSession) -> i32) -> i32 {
    let idx = (handle as usize).wrapping_sub(1);
    match POOLS.get_mut(idx) {
        Some(Some(pool)) => f(pool),
        _ => fail_i32(-1, "no such pool handle"),
    }
}

/// Stills the pool water, clears all sources, and returns to ripple-tank mode.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_calm(handle: u32) -> i32 {
    clear_err();
    with_pool(handle, |pool| {
        pool.lens_heights = None;
        pool.tank.apply(TankInput::Calm);
        0
    })
}

/// Adds a continuous harmonic point dipper at `(x, y)` metres in the pool.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_add_source(
    handle: u32,
    x: f64,
    y: f64,
    frequency: f64,
    amplitude: f64,
) -> i32 {
    clear_err();
    with_pool(handle, |pool| {
        pool.lens_heights = None;
        match pool.tank.add_point_source(x, y, frequency, amplitude) {
            Ok(()) => 0,
            Err(e) => fail_i32(-2, wave_err_msg(e)),
        }
    })
}

/// Drops a smooth circular ripple impulse centred at `(x, y)` metres.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_drop(
    handle: u32,
    x: f64,
    y: f64,
    radius: f64,
    amplitude: f64,
) -> i32 {
    clear_err();
    with_pool(handle, |pool| {
        pool.lens_heights = None;
        match pool.tank.drop_impulse(x, y, radius, amplitude) {
            Ok(()) => 0,
            Err(e) => fail_i32(-2, wave_err_msg(e)),
        }
    })
}

/// Advances the ripple tank by `steps` fixed time steps.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_step(handle: u32, steps: u32) -> i32 {
    clear_err();
    with_pool(handle, |pool| {
        if pool.lens_heights.is_none() {
            let count = steps.min(2000);
            for _ in 0..count {
                pool.tank.advance();
            }
        }
        0
    })
}

/// Switches the pool surface to a static spherical-cap "water lens" bump of
/// curvature radius `radius` metres and aperture `aperture` metres.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_set_lens(handle: u32, radius: f64, aperture: f64) -> i32 {
    clear_err();
    with_pool(handle, |pool| {
        let nx = pool.tank.nx();
        let ny = pool.tank.ny();
        match water_lens_heights(nx, ny, pool.cell_size, radius, aperture) {
            Ok(h) => {
                pool.lens_heights = Some(h);
                pool.lens_radius = radius;
                0
            }
            Err(e) => fail_i32(-2, optics_err_msg(e)),
        }
    })
}

/// Evaluates pool-floor caustics for the pool's current surface and writes
/// metrics to `OUT_F64` plus rendered RGBA surface/floor images to `OUT_RGBA`.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_eval(
    handle: u32,
    sun_alt_deg: f64,
    sun_az_deg: f64,
    depth: f64,
    n_water: f64,
) -> i32 {
    clear_err();
    let Some(sun) = sun_vector(sun_alt_deg, sun_az_deg) else {
        return fail_i32(-2, "invalid sun direction");
    };
    with_pool(handle, |pool| {
        let nx = pool.tank.nx();
        let ny = pool.tank.ny();
        let heights = pool.heights();
        let map =
            match caustic_irradiance_grid(heights, nx, ny, pool.cell_size, sun, depth, n_water) {
                Ok(m) => m,
                Err(e) => return fail_i32(-2, optics_err_msg(e)),
            };

        let t_flat = fresnel_transmittance(sun.y, 1.0, n_water);
        let lens_focus = if pool.lens_heights.is_some() {
            water_lens_focal_depth(pool.lens_radius, n_water).unwrap_or(0.0)
        } else {
            0.0
        };
        let mut max_h = 0.0_f64;
        for &h in heights {
            let a = float::abs(h);
            if a > max_h {
                max_h = a;
            }
        }

        OUT_F64.clear();
        OUT_F64.reserve(12);
        OUT_F64.push(nx as f64);
        OUT_F64.push(ny as f64);
        OUT_F64.push(map.flat_irradiance);
        OUT_F64.push(t_flat);
        OUT_F64.push(map.mean_ratio());
        OUT_F64.push(map.peak_ratio());
        OUT_F64.push(map.incident_power);
        OUT_F64.push(map.transmitted_power);
        OUT_F64.push(map.total_floor_power());
        OUT_F64.push(pool.tank.time());
        OUT_F64.push(lens_focus);
        OUT_F64.push(max_h);

        render_pool_frames(heights, &map, sun, pool.cell_size, &mut OUT_RGBA);
        0
    })
}

/// Sweeps pool depth from `min_depth` to `max_depth` in `samples` steps and
/// records `(depth, peak_ratio)` pairs in `OUT_F64` (`2 * samples` floats) so
/// the demo can plot how caustic sharpness peaks at the focal depth and blurs
/// beyond it.
#[no_mangle]
pub unsafe extern "C" fn optics_pool_depth_profile(
    handle: u32,
    sun_alt_deg: f64,
    sun_az_deg: f64,
    n_water: f64,
    min_depth: f64,
    max_depth: f64,
    samples: u32,
) -> i32 {
    clear_err();
    let Some(sun) = sun_vector(sun_alt_deg, sun_az_deg) else {
        return fail_i32(-2, "invalid sun direction");
    };
    if !(2..=128).contains(&samples)
        || !min_depth.is_finite()
        || !max_depth.is_finite()
        || min_depth <= 0.0
        || max_depth <= min_depth
    {
        return fail_i32(-2, "invalid depth sweep range");
    }
    with_pool(handle, |pool| {
        let nx = pool.tank.nx();
        let ny = pool.tank.ny();
        let heights = pool.heights();
        OUT_F64.clear();
        OUT_F64.reserve(samples as usize * 2);
        let denom = (samples - 1) as f64;
        for s in 0..samples {
            let d = min_depth + (max_depth - min_depth) * (s as f64 / denom);
            match caustic_irradiance_grid(heights, nx, ny, pool.cell_size, sun, d, n_water) {
                Ok(map) => {
                    OUT_F64.push(d);
                    OUT_F64.push(map.peak_ratio());
                }
                Err(e) => return fail_i32(-2, optics_err_msg(e)),
            }
        }
        0
    })
}

#[cfg(test)]
pub(crate) static ABI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn last_err_str() -> String {
        let slice = core::slice::from_raw_parts(optics_last_error_ptr(), optics_last_error_len());
        String::from_utf8_lossy(slice).into_owned()
    }

    unsafe fn out_f64_slice() -> Vec<f64> {
        core::slice::from_raw_parts(optics_out_ptr(), optics_out_len()).to_vec()
    }

    /// Exercises the full `simbiguity-optics-wasm` C ABI surface: version and
    /// Fresnel helpers, pool creation/calm/add_source/drop/step/set_lens,
    /// `optics_pool_eval` metrics + RGBA frames, `optics_pool_depth_profile`,
    /// and clean error handling on invalid handles and arguments.
    #[test]
    fn optics_wasm_bridge_round_trips_pool_eval_and_depth_profile() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(optics_abi_version(), 1);
        let t0 = optics_fresnel_transmittance(1.0, 1.0, 1.333);
        assert!((t0 - 0.9796).abs() <= 1e-3);

        unsafe {
            // Invalid pool creation sets last error
            assert_eq!(optics_pool_new(2, 2, 0.01), 0);
            assert!(!last_err_str().is_empty());
            assert_eq!(optics_pool_free(9999), -1);

            let handle = optics_pool_new(32, 32, 0.015);
            assert!(handle > 0);

            // Still pool gives uniform 1.0x irradiance and 2*32*32*4 RGBA bytes
            assert_eq!(optics_pool_eval(handle, 75.0, 25.0, 1.0, 1.333), 0);
            let still = out_f64_slice();
            assert_eq!(still.len(), 12);
            assert_eq!(still[0], 32.0);
            assert_eq!(still[1], 32.0);
            assert!((still[4] - 1.0).abs() < 1e-12);
            assert!((still[5] - 1.0).abs() < 1e-12);
            assert_eq!(optics_rgba_len(), 2 * 32 * 32 * 4);
            assert!(!optics_rgba_ptr().is_null());

            // Ripples + drop + step produce focused caustics conserving energy
            assert_eq!(optics_pool_add_source(handle, 0.1, 0.1, 1.2, 0.01), 0);
            assert_eq!(optics_pool_drop(handle, 0.24, 0.24, 0.08, 0.02), 0);
            assert_eq!(optics_pool_step(handle, 12), 0);
            assert_eq!(optics_pool_eval(handle, 75.0, 25.0, 1.0, 1.333), 0);
            let wavy = out_f64_slice();
            assert!(
                wavy[5] > 1.05,
                "expected caustic peak > 1.05, got {}",
                wavy[5]
            );
            let rel_err = (wavy[8] - wavy[7]).abs() / wavy[7];
            assert!(rel_err < 1e-9, "energy error {rel_err}");

            // Water lens mode sets focal depth and sweeps depth profile cleanly
            assert_eq!(optics_pool_set_lens(handle, 0.25, 0.08), 0);
            assert_eq!(optics_pool_eval(handle, 90.0, 0.0, 1.0, 1.333), 0);
            let lens = out_f64_slice();
            assert!((lens[10] - 0.99925).abs() < 1e-2);

            assert_eq!(
                optics_pool_depth_profile(handle, 90.0, 0.0, 1.333, 0.4, 2.0, 9),
                0
            );
            let prof = out_f64_slice();
            assert_eq!(prof.len(), 18);
            assert!((prof[0] - 0.4).abs() < 1e-12);
            assert!((prof[16] - 2.0).abs() < 1e-12);

            // Invalid depth profile range and calm/free
            assert_eq!(
                optics_pool_depth_profile(handle, 90.0, 0.0, 1.333, 2.0, 0.5, 9),
                -2
            );
            assert_eq!(optics_pool_calm(handle), 0);
            assert_eq!(optics_pool_free(handle), 0);
            assert_eq!(optics_pool_free(handle), -1);
        }
    }
}
