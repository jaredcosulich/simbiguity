//! WebAssembly browser bridge for [`simbiguity_stigmergy`].
//!
//! Exports a flat C-ABI (`stigmergy_*`) over linear memory for the interactive
//! Ant Foraging & Slime-Mould Networks showcase (`site/demos/ants/`).
#![deny(missing_docs)]

mod determinism;
mod state;

use core::cell::RefCell;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_stigmergy::{
    Colony, ColonyInput, OatFlake, SlimeMould, SlimeMouldInput, TrailField, TubeNetwork,
    TubeNetworkInput,
};
use state::{ActiveScene, BridgeState};

/// Browser ABI version spoken by this bridge.
pub const ABI_VERSION: u32 = 1;

/// Canonical fixed step used for ant and slime-mould ticks (`1/30 s`).
const AGENT_DT: Seconds = Seconds(1.0 / 30.0);
/// Canonical relaxation step for Tero tube adaptation.
const TUBE_DT: Seconds = Seconds(0.18);

thread_local! {
    static STATE: RefCell<BridgeState> = RefCell::new(BridgeState::new());
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn stigmergy_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn stigmergy_last_error_ptr() -> *const u8 {
    STATE.with(|s| s.borrow().last_error.as_ptr())
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn stigmergy_last_error_len() -> usize {
    STATE.with(|s| s.borrow().last_error.len())
}

fn build_scene(
    scene_code: u32,
    ratio: f64,
    evap: f64,
    seed: u64,
) -> Result<ActiveScene, &'static str> {
    match scene_code {
        0 => {
            let r = if ratio.is_finite() && (1.0..=3.0).contains(&ratio) {
                ratio
            } else {
                2.0
            };
            let mut colony = Colony::double_bridge(r, 320, seed)
                .map_err(|_| "failed to construct double-bridge colony")?;
            if evap.is_finite() && (0.001..=0.25).contains(&evap) {
                colony.apply(ColonyInput::SetEvaporation(evap));
            }
            Ok(ActiveScene::DoubleBridge { colony, ratio: r })
        }
        1 => {
            let mut colony = Colony::foraging_arena(360, seed)
                .map_err(|_| "failed to construct foraging colony")?;
            if evap.is_finite() && (0.001..=0.25).contains(&evap) {
                colony.apply(ColonyInput::SetEvaporation(evap));
            }
            Ok(ActiveScene::Foraging { colony })
        }
        2 => {
            let mut mould = SlimeMould::oat_flake_network(2400, seed)
                .map_err(|_| "failed to construct slime-mould network")?;
            if evap.is_finite() && (0.005..=0.5).contains(&evap) {
                mould.apply(SlimeMouldInput::SetEvaporation(evap));
            }
            Ok(ActiveScene::SlimeMould { mould })
        }
        3 => {
            let mut network = TubeNetwork::nakagaki_maze()
                .map_err(|_| "failed to construct maze tube network")?;
            let trail = TrailField::new(96, 64, 1.0, 1)
                .map_err(|_| "failed to construct maze trail field")?;
            if ratio.is_finite() && (0.4..=2.0).contains(&ratio) {
                network.apply(TubeNetworkInput::SetMu(ratio));
            }
            Ok(ActiveScene::Maze { network, trail })
        }
        _ => Err("unknown stigmergy scene code (expected 0..=3)"),
    }
}

/// Creates a new stigmergy scene (`0 = double-bridge`, `1 = foraging`,
/// `2 = slime-mould`, `3 = maze`) and returns `0` on success or `-1` on error.
#[no_mangle]
pub extern "C" fn stigmergy_new(scene_code: u32, ratio: f64, evap: f64, seed: u32) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        match build_scene(scene_code, ratio, evap, u64::from(seed)) {
            Ok(scene) => {
                st.scene = Some(scene);
                st.sync_buffers();
                0
            }
            Err(msg) => {
                st.last_error = msg;
                -1
            }
        }
    })
}

/// Advances the active scene by `steps` deterministic steps.
#[no_mangle]
pub extern "C" fn stigmergy_step(steps: u32) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active stigmergy scene";
            return -1;
        };
        let n = steps.min(2000);
        match scene {
            ActiveScene::DoubleBridge { colony, .. } | ActiveScene::Foraging { colony } => {
                for _ in 0..n {
                    colony.step(AGENT_DT);
                }
            }
            ActiveScene::SlimeMould { mould } => {
                for _ in 0..n {
                    mould.step(AGENT_DT);
                }
            }
            ActiveScene::Maze { network, .. } => {
                for _ in 0..n {
                    network.step(TUBE_DT);
                }
            }
        }
        st.sync_buffers();
        0
    })
}

/// Moves the primary food source (foraging scene), places a new oat flake
/// (slime-mould scene), or selects the nearest sink node (maze scene) at `(x, z)`.
#[no_mangle]
pub extern "C" fn stigmergy_move_food(x: f64, z: f64) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        if !x.is_finite() || !z.is_finite() {
            st.last_error = "non-finite food coordinates";
            return -1;
        }
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active stigmergy scene";
            return -1;
        };
        match scene {
            ActiveScene::Foraging { colony } | ActiveScene::DoubleBridge { colony, .. } => {
                colony.apply(ColonyInput::MoveFood { index: 0, x, z });
            }
            ActiveScene::SlimeMould { mould } => {
                mould.apply(SlimeMouldInput::AddFood(OatFlake::new(x, z, 2.5, 6.0)));
            }
            ActiveScene::Maze { network, .. } => {
                let src = network.source();
                let mut best = network.sink();
                let mut best_d2 = f64::INFINITY;
                for (i, node) in network.nodes().iter().enumerate() {
                    let id = simbiguity_stigmergy::TubeNodeId(i);
                    if id == src {
                        continue;
                    }
                    let dx = node.x - x;
                    let dz = node.z - z;
                    let d2 = dx * dx + dz * dz;
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best = id;
                    }
                }
                network.apply(TubeNetworkInput::SetSourceSink {
                    source: src,
                    sink: best,
                });
                network.apply(TubeNetworkInput::ResetConductivities(1.0));
            }
        }
        st.sync_buffers();
        0
    })
}

/// Paints (`blocked != 0`) or erases (`blocked == 0`) a circular obstacle at
/// `(x, z)` with `radius` in the foraging scene (or clears all obstacles when
/// `radius < 0`).
#[no_mangle]
pub extern "C" fn stigmergy_paint_obstacle(x: f64, z: f64, radius: f64, blocked: u32) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active stigmergy scene";
            return -1;
        };
        if let ActiveScene::Foraging { colony } = scene {
            if radius < 0.0 {
                colony.apply(ColonyInput::ClearObstacles);
            } else {
                colony.apply(ColonyInput::PaintObstacle {
                    x,
                    z,
                    radius,
                    blocked: blocked != 0,
                });
            }
        }
        st.sync_buffers();
        0
    })
}

/// Updates scene-specific parameters:
/// - Ants: `param1 = evaporation`, `param2 = diffusion`
/// - Slime mould: `param1 = evaporation`, `param2 = sensor_distance`
/// - Maze: `param1 = mu`, `param2 = gamma`
#[no_mangle]
pub extern "C" fn stigmergy_set_params(param1: f64, param2: f64) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active stigmergy scene";
            return -1;
        };
        match scene {
            ActiveScene::DoubleBridge { colony, .. } | ActiveScene::Foraging { colony } => {
                if param1.is_finite() {
                    colony.apply(ColonyInput::SetEvaporation(param1));
                }
                if param2.is_finite() {
                    colony.apply(ColonyInput::SetDiffusion(param2));
                }
            }
            ActiveScene::SlimeMould { mould } => {
                if param1.is_finite() {
                    mould.apply(SlimeMouldInput::SetEvaporation(param1));
                }
                if param2.is_finite() {
                    mould.apply(SlimeMouldInput::SetSensorDistance(param2));
                }
            }
            ActiveScene::Maze { network, .. } => {
                if param1.is_finite() && param1 > 0.0 {
                    network.apply(TubeNetworkInput::SetMu(param1));
                }
                if param2.is_finite() && param2 > 0.0 {
                    network.apply(TubeNetworkInput::SetGamma(param2));
                }
            }
        }
        st.sync_buffers();
        0
    })
}

/// Trail grid width in cells.
#[no_mangle]
pub extern "C" fn stigmergy_width() -> u32 {
    STATE.with(|s| s.borrow().width as u32)
}

/// Trail grid height in cells.
#[no_mangle]
pub extern "C" fn stigmergy_height() -> u32 {
    STATE.with(|s| s.borrow().height as u32)
}

/// Pointer to primary trail channel (`HOME` for ants, chemoattractant for slime).
#[no_mangle]
pub extern "C" fn stigmergy_trail_a_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().trail_a.as_ptr())
}

/// Pointer to secondary trail channel (`FOOD` for ants; empty for slime/maze).
#[no_mangle]
pub extern "C" fn stigmergy_trail_b_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().trail_b.as_ptr())
}

/// Length of the secondary trail channel in `f64` elements.
#[no_mangle]
pub extern "C" fn stigmergy_trail_b_len() -> u32 {
    STATE.with(|s| s.borrow().trail_b.len() as u32)
}

/// Pointer to the flat obstacle grid (`width * height` bytes, `1` = blocked).
#[no_mangle]
pub extern "C" fn stigmergy_obstacles_ptr() -> *const u8 {
    STATE.with(|s| s.borrow().obstacles.as_ptr())
}

/// Number of active agents (ants or slime particles).
#[no_mangle]
pub extern "C" fn stigmergy_agents_count() -> u32 {
    STATE.with(|s| (s.borrow().agents.len() / 4) as u32)
}

/// Pointer to packed agent buffer (`[x, z, heading, carrying]` per agent).
#[no_mangle]
pub extern "C" fn stigmergy_agents_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().agents.as_ptr())
}

/// Number of markers (nest, food patches, oat flakes, or maze terminals).
#[no_mangle]
pub extern "C" fn stigmergy_markers_count() -> u32 {
    STATE.with(|s| (s.borrow().markers.len() / 5) as u32)
}

/// Pointer to packed marker buffer (`[x, z, radius, kind, value]` per marker).
#[no_mangle]
pub extern "C" fn stigmergy_markers_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().markers.as_ptr())
}

/// Number of adaptive tube edges (maze scene).
#[no_mangle]
pub extern "C" fn stigmergy_tubes_count() -> u32 {
    STATE.with(|s| (s.borrow().tubes.len() / 7) as u32)
}

/// Pointer to packed tube buffer (`[x0, z0, x1, z1, conductivity, flux, length]`).
#[no_mangle]
pub extern "C" fn stigmergy_tubes_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().tubes.as_ptr())
}

/// Number of `f64` entries in the summary readouts buffer (`16`).
#[no_mangle]
pub extern "C" fn stigmergy_readouts_len() -> u32 {
    STATE.with(|s| s.borrow().readouts.len() as u32)
}

/// Pointer to the 16-element summary readouts buffer.
#[no_mangle]
pub extern "C" fn stigmergy_readouts_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().readouts.as_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint of the active scene state.
#[no_mangle]
pub extern "C" fn stigmergy_fingerprint() -> u64 {
    STATE.with(|s| s.borrow().fingerprint())
}

/// Runs the canonical stigmergy determinism scenario for `steps` fixed steps
/// and returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn stigmergy_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical stigmergy determinism scenario for `steps` steps,
/// snapshots and restores it across `k` replay steps, and returns the verified
/// 64-bit FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn stigmergy_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises the full C-ABI lifecycle across all four scenes (double-bridge,
    /// foraging, slime-mould, maze), error handling, determinism, and parameter updates.
    #[test]
    fn bridge_lifecycle_all_four_scenes_and_errors() {
        assert_eq!(stigmergy_abi_version(), ABI_VERSION);
        assert_eq!(stigmergy_new(99, 2.0, 0.015, 42), -1);
        assert!(stigmergy_last_error_len() > 0);
        assert!(!stigmergy_last_error_ptr().is_null());

        // Double bridge
        assert_eq!(stigmergy_new(0, 2.0, 0.015, 42), 0);
        assert_eq!(stigmergy_width(), 96);
        assert_eq!(stigmergy_height(), 64);
        assert_eq!(stigmergy_trail_b_len(), 96 * 64);
        assert_eq!(stigmergy_agents_count(), 320);
        assert_eq!(stigmergy_markers_count(), 2);
        assert_eq!(stigmergy_readouts_len(), 16);
        assert_eq!(stigmergy_step(10), 0);
        assert_eq!(stigmergy_set_params(0.02, 0.1), 0);
        let fp1 = stigmergy_fingerprint();
        assert_ne!(fp1, 0);

        // Determinism on identical re-creation
        assert_eq!(stigmergy_new(0, 2.0, 0.015, 42), 0);
        assert_eq!(stigmergy_step(10), 0);
        assert_eq!(stigmergy_set_params(0.02, 0.1), 0);
        assert_eq!(stigmergy_fingerprint(), fp1);

        // Foraging + obstacles + food relocation
        assert_eq!(stigmergy_new(1, 2.0, 0.012, 42), 0);
        assert_eq!(stigmergy_paint_obstacle(48.0, 32.0, 3.0, 1), 0);
        assert_eq!(stigmergy_move_food(72.0, 48.0), 0);
        assert_eq!(stigmergy_paint_obstacle(0.0, 0.0, -1.0, 0), 0);
        assert_eq!(stigmergy_move_food(f64::NAN, 10.0), -1);

        // Slime mould + add oat flake + params
        assert_eq!(stigmergy_new(2, 1.0, 0.055, 101), 0);
        let initial_markers = stigmergy_markers_count();
        assert_eq!(stigmergy_move_food(40.0, 30.0), 0);
        assert_eq!(stigmergy_markers_count(), initial_markers + 1);
        assert_eq!(stigmergy_set_params(0.06, 6.5), 0);
        assert_eq!(stigmergy_step(5), 0);

        // Maze + move sink + converge
        assert_eq!(stigmergy_new(3, 1.0, 0.0, 42), 0);
        assert!(stigmergy_tubes_count() > 20);
        assert_eq!(stigmergy_set_params(1.0, 1.0), 0);
        assert_eq!(stigmergy_step(15), 0);
        assert_eq!(stigmergy_move_food(48.0, 47.0), 0);
        assert!(!stigmergy_trail_a_ptr().is_null());
        assert!(!stigmergy_trail_b_ptr().is_null());
        assert!(!stigmergy_obstacles_ptr().is_null());
        assert!(!stigmergy_agents_ptr().is_null());
        assert!(!stigmergy_markers_ptr().is_null());
        assert!(!stigmergy_tubes_ptr().is_null());
        assert!(!stigmergy_readouts_ptr().is_null());
    }
}
