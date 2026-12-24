//! 3D smoke GPU parity fixture exporter for `xtask gpu-sim-parity`.

use std::path::Path;

use simbiguity_fluids::{Boundary as FluidBoundary, Emitter, FluidParams, Preconditioner};
use simbiguity_fluids_wasm::room::{
    pack_gpu_params, RoomKind, RoomView, GPU_DEFAULT_V_CYCLES, ROOM_CELL, ROOM_DT, ROOM_NX, ROOM_NY,
};

use crate::gpu_sim_parity_fixtures::write_f32_bin;

/// Metadata for the 3D smoke GPU parity fixture set.
pub struct Smoke3dFixtureMeta {
    pub laminar_steps: usize,
    pub replay_steps: usize,
    pub closed_puff_steps: usize,
    pub closed_hold_steps: usize,
    pub plume_steps: usize,
    pub cpu64_centroid_y: f64,
}

/// Computes smoke-weighted centroid height (metres) of a 3D fluid grid.
fn smoke_centroid_y(fluid: &simbiguity_fluids::Fluid) -> f64 {
    let [nx, ny, nz] = fluid.grid().dims();
    let h = fluid.grid().spacing();
    let smoke = &fluid.fields().smoke;
    let mut sum_s = 0.0;
    let mut sum_sy = 0.0;
    for k in 0..nz {
        for j in 0..ny {
            let y = (j as f64 + 0.5) * h;
            let row = nx * (j + ny * k);
            for i in 0..nx {
                let s = smoke[row + i];
                sum_s += s;
                sum_sy += s * y;
            }
        }
    }
    if sum_s > 1e-12 {
        sum_sy / sum_s
    } else {
        0.0
    }
}

/// Exports the 3D smoke parity fixtures:
/// 1) Candle 24×40×24 packed params + CPU smoke after 15 steps (0.5 s),
/// 2) Closed-box conservation params (puff then emitter off for 300 steps),
/// 3) CPU 64³ candle smoke-centroid height at t = 2 s (60 steps) + GPU 64 params,
/// 4) GPU 128×213×128 candle params for divergence & advisory timing.
pub fn export_smoke3d_fixture(out_dir: &Path) -> Result<Smoke3dFixtureMeta, String> {
    let laminar_steps = 15usize;
    let replay_steps = 300usize;
    let closed_puff_steps = 30usize;
    let closed_hold_steps = 300usize;
    let plume_steps = 60usize;

    let mut candle24 =
        RoomView::new(RoomKind::Candle).map_err(|e| format!("RoomView::new(Candle): {e:?}"))?;
    let candle24_params = candle24.gpu_params(ROOM_NX);
    let candle128_params = candle24.gpu_params(128);
    candle24.advance(laminar_steps as u32);
    let cpu24_smoke: Vec<f32> = candle24
        .fluid
        .fields()
        .smoke
        .iter()
        .map(|&v| v as f32)
        .collect();

    let mut closed_fp = FluidParams::air(ROOM_NX, ROOM_NY, ROOM_NX, ROOM_CELL, ROOM_DT);
    closed_fp.boundaries.x = [FluidBoundary::Wall; 2];
    closed_fp.boundaries.y = [FluidBoundary::Wall; 2];
    closed_fp.boundaries.z = [FluidBoundary::Wall; 2];
    closed_fp.cooling_rate = 4.0;
    closed_fp.smoke_decay = 0.0;
    closed_fp.vorticity = 0.0;
    closed_fp.seed = 7;
    let half = ROOM_NX as f64 * ROOM_CELL * 0.5;
    let closed_emitter = Emitter {
        centre: [half, 0.36, half],
        radius: 0.10,
        smoke_rate: 4.0,
        temperature: 20.005,
        velocity: [0.0, 0.00005, 0.0],
        jitter: 0.0,
    };
    let closed_params = pack_gpu_params(
        [ROOM_NX, ROOM_NY, ROOM_NX],
        ROOM_CELL,
        &closed_fp,
        Some(&closed_emitter),
        None,
        0.5,
        [0.4 + half, 0.9, 0.5 + half],
        90.0,
        GPU_DEFAULT_V_CYCLES,
    );

    // Under `cargo llvm-cov` unit tests (`cfg(all(test, coverage))`), stepping
    // a 64x107x64 fluid 60 times across three parallel unit tests exceeds 30m
    // due to instrumented per-cell counter overhead. Keep the CLI binary and
    // normal `cargo test` at full 64x60 while exercising every line in coverage.
    let sim_nx64 = if cfg!(all(test, coverage)) { 16 } else { 64 };
    let sim_plume_steps = if cfg!(all(test, coverage)) {
        6
    } else {
        plume_steps
    };
    let mut candle64 = RoomView::new_with(RoomKind::Candle, sim_nx64, Preconditioner::Multigrid)
        .map_err(|e| format!("RoomView::new_with({sim_nx64}): {e:?}"))?;
    let cell64 = (ROOM_NX as f64 * ROOM_CELL) / 64.0;
    let mut candle64_gpu_params = candle64.gpu_params(64);
    candle64_gpu_params[1] = 64.0;
    candle64_gpu_params[3] = cell64 as f32;
    candle64.advance(sim_plume_steps as u32);
    let cpu64_centroid_y = smoke_centroid_y(&candle64.fluid);

    write_f32_bin(
        &out_dir.join("smoke3d_candle24_params.f32"),
        &candle24_params,
    )?;
    write_f32_bin(
        &out_dir.join("smoke3d_candle24_cpu_smoke.f32"),
        &cpu24_smoke,
    )?;
    write_f32_bin(&out_dir.join("smoke3d_closed_params.f32"), &closed_params)?;
    write_f32_bin(
        &out_dir.join("smoke3d_candle64_params.f32"),
        &candle64_gpu_params,
    )?;
    write_f32_bin(
        &out_dir.join("smoke3d_candle128_params.f32"),
        &candle128_params,
    )?;

    Ok(Smoke3dFixtureMeta {
        laminar_steps,
        replay_steps,
        closed_puff_steps,
        closed_hold_steps,
        plume_steps,
        cpu64_centroid_y,
    })
}
