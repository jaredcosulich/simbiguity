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
mod scene_growth;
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

/// Browser ABI version spoken by this bridge (`lightning_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/lightning.js` on load.
#[no_mangle]
pub extern "C" fn lightning_abi_version() -> u32 {
    ABI_VERSION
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

/// Creates a new interactive lightning scene preset at step 0 for incremental
/// per-frame leader growth (`0=storm, 1=rod, 2=eta, 3=lichtenberg`).
///
/// Drive growth across frames with [`lightning_step_growth`].
#[no_mangle]
pub unsafe extern "C" fn lightning_new_incremental(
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
    match LightningScene::build_incremental(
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

/// Starts a fresh incremental seeded strike at step 0 without blocking on full growth.
#[no_mangle]
pub unsafe extern "C" fn lightning_begin_strike(seed: u32) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active lightning scene");
    };
    match scene.begin_strike(u64::from(seed)) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                if let Err(e) = render.begin_incremental_strike(scene) {
                    return fail(lightning_error_str(&e));
                }
            }
            1
        }
        Err(e) => fail(lightning_error_str(&e)),
    }
}

/// Advances incremental warm-started breakdown growth by `steps` cells across
/// both the 2D readout discharge and the 3D bolt mesh.
///
/// Returns `1` while growth continues, `2` once both 2D and 3D discharges have
/// completed growth, or `0` on error.
#[no_mangle]
pub unsafe extern "C" fn lightning_step_growth(steps: u32) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active lightning scene");
    };
    let done_2d = match scene.step_growth(steps) {
        Ok(d) => d,
        Err(e) => return fail(lightning_error_str(&e)),
    };
    let done_3d = if let Some(render) = RENDER.as_mut() {
        match render.step_growth_render(scene, steps) {
            Ok(d) => d,
            Err(e) => return fail(lightning_error_str(&e)),
        }
    } else {
        true
    };
    if done_2d && done_3d {
        2
    } else {
        1
    }
}

/// Returns `1` if incremental strike growth has finished (both 2D and 3D), or `0` while growing.
#[no_mangle]
pub unsafe extern "C" fn lightning_growth_done() -> u32 {
    let done_2d = SCENE.as_ref().map_or(true, |s| s.growth_done);
    let done_3d = RENDER.as_ref().map_or(true, |r| r.growth_3d_done);
    u32::from(done_2d && done_3d)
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

    /// Required acceptance test `lightning_incremental_matches_full_solve`:
    /// verifies that warm-started incremental growth (`lightning_new_incremental`,
    /// `lightning_step_growth`, and `lightning_begin_strike`) produces a
    /// bit-identical strike path, 3D bolt segment count, readouts, and FNV-1a
    /// fingerprint to the full one-shot solve for every preset with the same seed.
    #[test]
    fn lightning_incremental_matches_full_solve() {
        for (code, kind) in [
            (0, SceneKind::Storm),
            (1, SceneKind::Rod),
            (2, SceneKind::Eta),
            (3, SceneKind::Lichtenberg),
        ] {
            let full =
                LightningScene::build(kind, 2.0, 42, 18.0, 45.0, 1029.0).expect("full scene");
            let full_render = LightningRender::build(&full, false, false).expect("full render");

            let mut inc = LightningScene::build_incremental(kind, 2.0, 42, 18.0, 45.0, 1029.0)
                .expect("incremental scene");
            let mut inc_render =
                LightningRender::build(&inc, false, false).expect("incremental render");
            let mut guard = 0usize;
            while !inc.growth_done || !inc_render.growth_3d_done {
                inc.step_growth(16).expect("step 2d growth");
                inc_render
                    .step_growth_render(&inc, 16)
                    .expect("step 3d growth");
                guard += 1;
                assert!(
                    guard < 400,
                    "incremental growth did not converge for {kind:?}"
                );
            }
            assert_eq!(
                inc.segments_buf, full.segments_buf,
                "2D segments diverged for {kind:?}"
            );
            assert_eq!(
                inc.readouts, full.readouts,
                "readouts diverged for {kind:?}"
            );
            assert_eq!(
                inc_render.bolt_segment_count, full_render.bolt_segment_count,
                "3D bolt segments diverged for {kind:?}"
            );
            assert_eq!(
                inc_render.fractal_dim_3d.to_bits(),
                full_render.fractal_dim_3d.to_bits(),
                "3D fractal dimension diverged for {kind:?}"
            );

            // Also verify the C ABI entry points produce an exact fingerprint match.
            unsafe {
                assert_eq!(lightning_new(code, 2.0, 77, 18.0, 45.0, 1029.0), 1);
                let fp_full = lightning_fingerprint();
                assert_eq!(
                    lightning_new_incremental(code, 2.0, 77, 18.0, 45.0, 1029.0),
                    1
                );
                assert_eq!(lightning_growth_done(), 0);
                let mut abi_steps = 0usize;
                while lightning_growth_done() == 0 {
                    let rc = lightning_step_growth(24);
                    assert!(rc == 1 || rc == 2, "unexpected rc={rc}");
                    abi_steps += 1;
                    assert!(abi_steps < 400);
                }
                assert_eq!(
                    lightning_fingerprint(),
                    fp_full,
                    "C ABI incremental fingerprint diverged for code={code}"
                );

                // Re-strike via lightning_begin_strike from the same base state matches lightning_strike.
                assert_eq!(lightning_new(code, 2.0, 77, 18.0, 45.0, 1029.0), 1);
                assert_eq!(lightning_strike(99), 1);
                let fp_restrike = lightning_fingerprint();
                assert_eq!(lightning_new(code, 2.0, 77, 18.0, 45.0, 1029.0), 1);
                assert_eq!(lightning_begin_strike(99), 1);
                while lightning_growth_done() == 0 {
                    let rc = lightning_step_growth(24);
                    assert!(rc == 1 || rc == 2);
                }
                assert_eq!(
                    lightning_fingerprint(),
                    fp_restrike,
                    "begin_strike fingerprint diverged for code={code}"
                );
            }
        }
    }
}
