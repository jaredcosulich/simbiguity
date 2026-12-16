//! WebAssembly browser bridge for `simbiguity-lightning`.
//!
//! Exposes a flat C ABI for creating, re-striking, and inspecting the four
//! lightning presets (`storm`, `rod`, `eta`, `lichtenberg`) and reading their
//! Laplace potential grid, branch segments, rolling-sphere envelope, grounded
//! structures, and summary readouts via `Float64Array` views over WASM linear
//! memory (`site/js/engines/lightning.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod abi_render;
pub mod bolt;
mod determinism;
pub mod geometry;
pub mod lighting;
mod presets;
pub mod scene;
pub mod scenes;
mod stages;
#[cfg(test)]
mod tests;
mod textures;

pub use abi_render::*;

use alloc::string::String;

use scene::LightningRender;
use scenes::{LightningScene, SceneKind};
use simbiguity_core::Simulation;
use simbiguity_lightning::LightningError;

/// Active lightning scene instance in WASM linear memory.
pub(crate) static mut SCENE: Option<LightningScene> = None;
/// Active 3D photorealistic renderer coupled to [`SCENE`].
pub(crate) static mut RENDER: Option<LightningRender> = None;
/// Persisted 3D overlay toggle: show IEC 62305 rolling-sphere envelope.
pub(crate) static mut SHOW_SPHERE: bool = false;
/// Persisted 3D overlay toggle: show Laplace electric potential field curtain.
pub(crate) static mut SHOW_FIELD: bool = false;
/// Last UTF-8 error message read by JS via `lightning_last_error_*`.
static mut LAST_ERR: String = String::new();

pub(crate) unsafe fn clear_err() {
    LAST_ERR.clear();
}

pub(crate) fn lightning_error_str(err: &LightningError) -> &'static str {
    match err {
        LightningError::InvalidGridDimensions { .. } => "invalid grid dimensions",
        LightningError::InvalidCellSize { .. } => "invalid cell size",
        LightningError::InvalidEta { .. } => "branching exponent eta must be finite and >= 0",
        LightningError::InvalidTolerance { .. } => "invalid solver tolerance",
        LightningError::InvalidOmega { .. } => "invalid SOR relaxation omega",
        LightningError::InvalidSphereRadius { .. } => "rolling-sphere radius must be > 0",
        LightningError::InvalidSpeedOfSound { .. } => "speed of sound must be > 0",
        LightningError::InvalidTimeStep { .. } => "time step dt must be >= 0",
        LightningError::CellOutOfBounds { .. } => "cell coordinate out of bounds",
        LightningError::NoSeedCells => "discharge requires at least one seed cell",
        LightningError::NoTargetCells => "discharge requires at least one target cell",
        LightningError::TerrainLengthMismatch { .. } => "terrain slice length mismatch",
        LightningError::InvalidRodHeight { .. } => "rod height must be finite and >= 0",
        LightningError::InsufficientFractalData { .. } => "insufficient cells for fractal fit",
    }
}

pub(crate) unsafe fn fail(msg: &'static str) -> u32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    0
}

/// Bridge ABI version checked by `site/js/engines/lightning.js` on load.
#[no_mangle]
pub extern "C" fn lightning_abi_version() -> u32 {
    1
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn lightning_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn lightning_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Creates a new interactive lightning scene preset (`0=storm, 1=rod, 2=eta, 3=lichtenberg`).
///
/// Returns `1` on success, `0` on failure (read `lightning_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn lightning_new(
    scene_code: u32,
    eta: f64,
    seed: u32,
    rod_height: f64,
    sphere_radius: f64,
    listener_dist: f64,
) -> u32 {
    clear_err();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        return fail("unknown lightning scene code");
    };
    match LightningScene::build(
        kind,
        eta,
        u64::from(seed),
        rod_height,
        sphere_radius,
        listener_dist,
    ) {
        Ok(scene) => {
            SHOW_SPHERE = kind == SceneKind::Rod;
            SHOW_FIELD = kind == SceneKind::Eta;
            let res = if let Some(render) = RENDER.as_mut() {
                render.show_sphere = SHOW_SPHERE;
                render.show_field = SHOW_FIELD;
                render.rebuild_scene(&scene, true)
            } else {
                match LightningRender::build(&scene, SHOW_SPHERE, SHOW_FIELD) {
                    Ok(render) => {
                        RENDER = Some(render);
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            };
            match res {
                Ok(()) => {
                    SCENE = Some(scene);
                    1
                }
                Err(e) => fail(lightning_error_str(&e)),
            }
        }
        Err(e) => fail(lightning_error_str(&e)),
    }
}

/// Fires a fresh seeded bolt in the active scene, updating cumulative strike statistics.
#[no_mangle]
pub unsafe extern "C" fn lightning_strike(seed: u32) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active lightning scene");
    };
    match scene.strike(u64::from(seed)) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                if let Err(e) = render.rebuild_scene(scene, false) {
                    return fail(lightning_error_str(&e));
                }
            }
            1
        }
        Err(e) => fail(lightning_error_str(&e)),
    }
}

/// Runs `count` seeded strikes in sequence to accumulate strike-point statistics.
#[no_mangle]
pub unsafe extern "C" fn lightning_run_batch(count: u32) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active lightning scene");
    };
    match scene.run_batch(count) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                if let Err(e) = render.rebuild_scene(scene, false) {
                    return fail(lightning_error_str(&e));
                }
            }
            1
        }
        Err(e) => fail(lightning_error_str(&e)),
    }
}

/// Grows the active discharge by `steps` additional cells.
#[no_mangle]
pub unsafe extern "C" fn lightning_step(steps: u32) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active lightning scene");
    };
    match scene.grow_steps(steps) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                if let Err(e) = render.rebuild_scene(scene, false) {
                    return fail(lightning_error_str(&e));
                }
            }
            1
        }
        Err(e) => fail(lightning_error_str(&e)),
    }
}

/// Updates tunable parameters (`eta`, `rod_height`, `sphere_radius`, `listener_dist`).
#[no_mangle]
pub unsafe extern "C" fn lightning_set_params(
    eta: f64,
    rod_height: f64,
    sphere_radius: f64,
    listener_dist: f64,
) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active lightning scene");
    };
    match scene.update_params(eta, rod_height, sphere_radius, listener_dist) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                if let Err(e) = render.rebuild_scene(scene, false) {
                    return fail(lightning_error_str(&e));
                }
            }
            1
        }
        Err(e) => fail(lightning_error_str(&e)),
    }
}

/// Grid width (columns) of the active scene.
#[no_mangle]
pub unsafe extern "C" fn lightning_width() -> u32 {
    SCENE
        .as_ref()
        .map_or(0, |s| s.discharge.state().width as u32)
}

/// Grid height (rows) of the active scene.
#[no_mangle]
pub unsafe extern "C" fn lightning_height() -> u32 {
    SCENE
        .as_ref()
        .map_or(0, |s| s.discharge.state().height as u32)
}

/// Physical grid cell size in metres.
#[no_mangle]
pub unsafe extern "C" fn lightning_cell_size() -> f64 {
    SCENE
        .as_ref()
        .map_or(0.0, |s| s.discharge.state().cell_size)
}

/// Pointer to the row-major Laplace potential field (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn lightning_potentials_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.discharge.potentials().as_ptr())
}

/// Pointer to the packed branch segments array (`6 * lightning_segments_count()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn lightning_segments_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.segments_buf.as_ptr())
}

/// Number of branch segments in the active discharge.
#[no_mangle]
pub unsafe extern "C" fn lightning_segments_count() -> usize {
    SCENE.as_ref().map_or(0, |s| s.segments_buf.len() / 6)
}

/// Pointer to the rolling-sphere protection envelope heights (`lightning_envelope_len()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn lightning_envelope_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.envelope_buf.as_ptr())
}

/// Number of column entries in the rolling-sphere envelope array.
#[no_mangle]
pub unsafe extern "C" fn lightning_envelope_len() -> usize {
    SCENE.as_ref().map_or(0, |s| s.envelope_buf.len())
}

/// Pointer to the packed structures array (`4 * lightning_structures_count()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn lightning_structures_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.structures_buf.as_ptr())
}

/// Number of grounded structures in the active scene.
#[no_mangle]
pub unsafe extern "C" fn lightning_structures_count() -> usize {
    SCENE.as_ref().map_or(0, |s| s.structures_buf.len() / 4)
}

/// Pointer to the flat summary readouts array (`lightning_readouts_len()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn lightning_readouts_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.readouts.as_ptr())
}

/// Number of `f64` entries in the summary readouts array.
#[no_mangle]
pub unsafe extern "C" fn lightning_readouts_len() -> usize {
    SCENE.as_ref().map_or(0, |s| s.readouts.len())
}

/// Deterministic 64-bit FNV-1a fingerprint over the active discharge and 3D bolt state.
#[no_mangle]
pub unsafe extern "C" fn lightning_fingerprint() -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    if let Some(scene) = SCENE.as_ref() {
        for &v in &scene.readouts {
            eat(&v.to_bits().to_le_bytes());
        }
        eat(&(scene.segments_buf.len() as u64).to_le_bytes());
    }
    if let Some(render) = RENDER.as_ref() {
        eat(&(render.bolt_segment_count as u64).to_le_bytes());
        eat(&render.fractal_dim_3d.to_bits().to_le_bytes());
    }
    h
}

/// Runs the canonical lightning determinism scenario for `steps` fixed steps
/// and returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn lightning_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical lightning determinism scenario for `steps` steps,
/// snapshots and restores it across `k` replay steps, and returns the verified
/// 64-bit FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn lightning_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod abi_base_tests {
    use super::*;

    /// Verifies all four WASM scene presets build cleanly, populate buffers, and track rod protection.
    #[test]
    fn wasm_scenes_build_and_populate_buffers() {
        for (code, kind) in [
            (0, SceneKind::Storm),
            (1, SceneKind::Rod),
            (2, SceneKind::Eta),
            (3, SceneKind::Lichtenberg),
        ] {
            assert_eq!(SceneKind::from_code(code), Some(kind));
            let mut scene =
                LightningScene::build(kind, 1.8, 17, 26.0, 45.0, 1029.0).expect("build scene");
            assert!(!scene.segments_buf.is_empty());
            assert_eq!(scene.segments_buf.len() % 6, 0);
            assert_eq!(scene.readouts.len(), 16);
            if kind == SceneKind::Rod {
                assert_eq!(scene.readouts[11], 1.0, "26 m rod should protect house");
                scene
                    .update_params(1.8, 8.0, 45.0, 1029.0)
                    .expect("lower rod");
                assert_eq!(scene.readouts[11], 0.0, "8 m rod should expose house");
            }
            scene.strike(29).expect("re-strike");
            scene.run_batch(2).expect("batch strikes");
            scene.sync_buffers().expect("sync buffers");
            assert!(!scene.segments_buf.is_empty());
        }
        assert_eq!(SceneKind::from_code(99), None);
    }

    /// Verifies the C ABI lifecycle, error reporting on invalid scene codes, and buffer counts.
    #[test]
    fn wasm_c_abi_lifecycle_and_errors() {
        assert_eq!(lightning_abi_version(), 1);
        unsafe {
            assert_eq!(lightning_new(99, 2.0, 1, 26.0, 45.0, 1029.0), 0);
            assert!(lightning_last_error_len() > 0);
            assert_eq!(lightning_new(0, 2.0, 42, 26.0, 45.0, 1029.0), 1);
            assert_eq!(lightning_width(), 120);
            assert_eq!(lightning_height(), 84);
            assert!((lightning_cell_size() - 1.5).abs() < 1e-12);
            assert!(lightning_segments_count() > 0);
            assert_eq!(lightning_readouts_len(), 16);
            assert_eq!(lightning_envelope_len(), 120);
            assert_eq!(lightning_structures_count(), 5);
            assert_eq!(lightning_run_batch(3), 1);
            assert_eq!(lightning_set_params(1.5, 26.0, 45.0, 686.0), 1);
        }
    }
}
