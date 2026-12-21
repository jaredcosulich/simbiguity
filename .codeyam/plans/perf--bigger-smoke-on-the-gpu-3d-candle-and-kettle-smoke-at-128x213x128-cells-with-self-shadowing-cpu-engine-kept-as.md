---
title: "perf -- Bigger smoke on the GPU: 3D candle and kettle smoke at 128x213x128 cells with self-shadowing, CPU engine kept as the checked answer"
mode: ui
createdAt: "2026-12-21T21:20:28Z"
prefix: "perf"
order: 35
source: manual
dependsOn: ["perf--webgpu-for-every-3d-demo-38-more-demos-pick-their-renderer-webgl2-stays-the-fallback-with-frame-replay-parity-and"]
---

## Summary

The candle, draught and kettle scenes on the Fluids page today simulate smoke in a box of 24 × 40 × 24 cells (2 cm cells), so the plume is one soft, blurry column. Each step takes **20.2 ms** on the CPU (survey 2026-12-21). This plan runs the same smoke simulation on the graphics card at **128 × 213 × 128 cells (3.75 mm cells, about 150× as many)** and draws it straight from GPU memory. You see thin, curling smoke filaments: a candle plume that breaks into eddies, and kettle steam that rolls and shreds. The smoke shades itself, darker on the side away from the light, instead of glowing as a flat grey fog.

The CPU engine stays the checked answer. At the current small size, the GPU and CPU are run side by side from the same start and must agree within a stated tolerance. At every size the GPU smoke must pass the same physics checks the CPU passes: no air created or lost, and hot air rising at the right speed. A badge on the page says which path is running (for example "GPU 128×213×128" or "CPU 24×40×24"). `#sim=cpu` or a browser without WebGPU gets today's CPU smoke, unchanged.

This builds beyond the queued `perf--heavy-simulations-off-the-frame-path-incremental-lightning-growth-fluids-under-budget-and-circuit-3d-parallel`, which only brings the existing 24-cell step under 8 ms and keeps its state hash. This plan scales the grid up about 150×.

## Key Decisions

- **The CPU engine is canonical; the GPU is a display path.** This follows the completed `perf--big-grid-simulations-on-the-gpu-for-the-live-view-with-the-cpu-engine-kept-as-the-checked-answer` (ocean, shallow water, reaction-diffusion, wildfire, caustics). Tests, replay, `Snapshot` and native users keep `simbiguity_fluids::Fluid` (f64, bit-identical everywhere). The GPU never feeds back into CPU state.
- **Determinism story, in three tiers:**
  1. *Same device, same driver → bit-identical replay.* Every kernel is a pure gather: each thread writes only its own cell or face. There are no atomics and no float accumulation whose order depends on scheduling. The pressure solve uses a **fixed number** of multigrid V-cycles, with damped Jacobi smoothing at fixed weights and no convergence-dependent early exit. Any reduction (total smoke, max divergence for the readouts) is a fixed-shape tree reduction in workgroup order. Two runs from the same state on one machine are therefore bit-identical, and a test hashes the readback to prove it.
  2. *CPU ↔ GPU at small size → agreement within tolerance, not bits.* The GPU works in f32 and the CPU in f64. Smoke is chaotic, so pointwise agreement only holds while the flow is still laminar. The parity test therefore compares the 24 × 40 × 24 candle **over the first 15 steps (0.5 s)**, while the plume is a smooth column. It requires a relative RMS smoke difference ≤ 2 × 10⁻².
  3. *Large sizes → physics invariants plus statistical agreement.* Past the laminar window, or at sizes the CPU cannot step in real time, the GPU must still keep these to stated tolerances: the flow stays incompressible (max |∇·u| after projection), smoke is conserved in a closed box apart from what the emitters add, and the plume's smoke-weighted centroid rises at the speed the CPU gets at 64³ (the CPU's largest supported size, `fluids_room_new_scaled` caps `nx` at 64).
- **Same numerics as the CPU, ported rather than reinvented.** WGSL kernels mirror `crates/simbiguity-fluids/src/stable.rs`'s five stages (advect, forces, diffuse, project, cool) on the same MAC layout as `grid.rs`. Advection is semi-Lagrangian and trilinear as in `crates/simbiguity-fluids/src/advect.rs`. The pressure preconditioner follows `crates/simbiguity-fluids/src/multigrid.rs` (McAdams V-cycle, Chebyshev-weighted damped Jacobi, the same coarse-cell rule) but runs as a fixed-count solver, not inside CG. Keeping one scheme makes the parity tolerance meaningful.
- **Rust owns the scene and the parameters; JS stays thin.** The scene's emitters, buoyancy, cooling, boundaries, dt and solid boxes are packed into a flat parameter block by Rust in `simbiguity-fluids-wasm`. The JS driver only allocates buffers and dispatches. No physics constants live in JS.
- **Zero readback.** The density/temperature/light field is written to an `rgba16float` 3D storage texture. That format is storage-capable and filterable in core WebGPU, which `r32float` is not. The WebGPU executor samples it directly. This requires the fluids page to render through WebGPU, so the plan depends on `perf--webgpu-for-every-3d-demo-38-more-demos-pick-their-renderer-webgl2-stays-the-fallback-with-frame-replay-parity-and`, which lists `fluids/demo.js` among the demos it moves.
- **Self-shadowed smoke is the realism half.** One compute pass marches from each cell toward the scene's key light and stores transmittance in the texture's third channel. `volume.wgsl` then shades by it. This is single-scatter self-shadowing within the box only. Froxel light shafts across the room belong to the queued `perf--volumetric-light-everywhere-froxel-light-shafts-and-valley-haze-reused-across-frames-in-the-flagship-room-house` and are not duplicated here.
- **Grid size by device.** The desktop default is 128 × 213 × 128 (about 3.5 M cells, about 110 MB of state with multigrid levels). 64 × 107 × 64 is used when the adapter is a laptop/phone tier or the step exceeds budget. When the queued `perf--quality-tiers-by-device-a-one-time-gpu-probe-picks-phone-laptop-or-desktop-settings-the-governor-works-within` lands, its tier picks the size. Until then a `#res=` override and a measured-step fallback do.
- **Follow-ups, not in this milestone:**
  - (a) **Dense GPU cloth.** XPBD curtains and flags at about 10× today's vertex count, with a CPU check from `simbiguity_physics::xpbd::color_constraints` and `project_batch_scalar`. These already graph-colour constraints, so the Gauss–Seidel order maps directly to GPU batches.
  - (b) **3D fire for the flames page.** The flames page is a 2D/DOM page with no executor today. It would reuse this smoke kernel with a combustion/temperature emission term and blackbody colour.
  - (c) MacCormack/BFECC advection for sharper detail, once parity at the plain scheme is pinned.

## Implementation

### 1. GPU step parameters packed by Rust

**File**: `crates/simbiguity-fluids-wasm/src/room.rs`

Add `RoomView::gpu_params(&self, nx: usize) -> Vec<f32>` and the scene builder it relies on. The builder is an unclamped variant of `room_ny` (`0.80 / cell`, so 213 at `nx = 128`) for GPU sizes only; the CPU path keeps its 64 cap. The packed block holds:

- dims and cell size,
- `ROOM_DT`,
- Boussinesq `g·β`, cooling rate and ambient temperature from `FluidParams`,
- each `Emitter`'s centre, radius, smoke and heat rates, and the draught inflow velocity (`DRAUGHT_SPEED`),
- per-axis `Boundary` kinds,
- solid boxes,
- the V-cycle count and Jacobi weights.

Export it through `crates/simbiguity-fluids-wasm/src/lib.rs` as `fluids_room_gpu_params(h, nx) -> i32` (length) and `fluids_room_gpu_params_ptr(h) -> *const f32`, using only C-mappable types. Regenerate headers with `cargo run -p xtask -- headers` and `exports`. Unit-test natively that the block for `RoomKind::Candle` at `nx = 24` reproduces `ROOM_NX`, `ROOM_NY`, `ROOM_CELL` and the candle emitter exactly. Add `RoomView::volume_scale()` exposing the existing 0.5/0.6 smoke→byte scale, so the GPU pack stage uses the same mapping as `RoomView::volume`.

### 2. Smoke compute kernels

**New file**: `site/js/shaders/wgsl/smoke3d.wgsl`

The entry points are:

- `apply_forces`: emitters and Boussinesq lift on y-faces.
- `advect_scalars` and `advect_faces`: semi-Lagrangian, trilinear, mirroring `advect_into` and `advect_faces_into`.
- `divergence`.
- The `mg_smooth`, `mg_restrict`, `mg_prolong` and `mg_coarse` V-cycle stages, with stencils and coarse-cell classification as in `crates/simbiguity-fluids/src/multigrid.rs`.
- `subtract_gradient`.
- `cool`.
- `light_transmittance`: march toward the key light, Beer–Lambert, same extinction as `volume.frag`.
- `pack_volume`: writes `rgba16float` (smoke, temperature, transmittance, 0).
- `reduce_stats`: a fixed-shape tree reduction for total smoke, max |u| and max |∇·u|.

Workgroups are 4 × 4 × 4. Each thread writes only its own cell or face, which is the bit-replay rule from Key Decisions.

### 3. GPU smoke driver

**New file**: `site/js/gpu-smoke3d-sim.js`

`GpuSmoke3dSim.create(host, { params })` follows `gpu-shallow-water-sim.js`. It builds pipelines from `GPU_SIM_SHADERS` and ping-pongs buffers through `host.createPingPongBuffer`. It allocates the 3D `rgba16float` texture as a new `GpuSimHost.createRenderStorageVolume(w, h, d)` next to `createRenderStorageTexture` in `site/js/gpu-sim-host.js`. Its methods are:

- `step(n)`: records n full steps in one encoder, timed with the host's timestamp queries.
- `readStats()`: async, used only for readouts, at most every 30 frames.
- `readSmoke()`: used only by the parity runner.

Register it in `site/js/gpu-sim-engines.js` and add `smoke3d.wgsl` to `GPU_SIM_SHADERS` in `site/js/gpu-sim-buffers.js`.

### 4. Volume hand-off and self-shadowed march

**File**: `site/js/webgpu-executor.js`

Add `attachExternalVolume(id, texture, view, w, h, d)` beside `attachExternalTexture` and `uploadVolume`. It lets volume slot 0 bind the compute texture with no copy. In `site/js/shaders/wgsl/volume.wgsl`, replace the fixed `STEPS = 64` with a step count derived from the volume's longest axis (`clamp(1.5 × cells, 64, 320)`), passed in the existing uniform block. Shade each sample by `.b` (transmittance to light) when present, falling back to today's unshadowed look when `.b == 0` (CPU-uploaded `r8` volumes). Mirror the step-count change in `site/js/shaders/volume.frag` so the WebGL2 fallback stays at parity. `crates/simbiguity-fluids-wasm/src/room.rs` `encode` passes the volume dims into that uniform. A native test asserts that the encoded uniform equals `1.5 × 213` clamped for the 128-wide room.

### 5. Fluids page picks the GPU path

**File**: `site/demos/fluids/demo.js`

For the three 3D scenes (Candle, Draught, Kettle), the page acquires `acquireGpuSimContext` as `site/demos/rivers/demo.js` does. When `mode !== "cpu"` and the executor backend is WebGPU, it builds `GpuSmoke3dSim` from `fluids_room_gpu_params` and keeps the CPU `RoomView` for meshes, camera and encode, without stepping it. It then calls `host.handOffTexture`'s volume twin each frame instead of `exec.uploadVolume`. The page:

- keeps `stepsFor` in `site/demos/fluids/stepping.js` for whole fixed steps,
- adds a `#compare=1` split view (GPU large | CPU 24),
- shows a path badge,
- reads readouts (fastest flow, largest divergence, GPU step ms) from `readStats`.

If the measured GPU step p95 exceeds its budget for 60 consecutive frames, the page rebuilds at 64 × 107 × 64 and says so in the badge. 2D tank and liquid scenes are untouched.

### 6. CPU–GPU agreement and invariants in the parity runner

**File**: `xtask/src/gpu_sim_parity.rs`

Add `SMOKE3D_PARITY_MAX_REL_RMS = 2e-2`, `SMOKE3D_MAX_DIVERGENCE = 1e-3` and `SMOKE3D_MAX_REL_SMOKE_DRIFT = 1e-3`, plus the new fields on `GpuSimParitySummary`. In `xtask/src/gpu_sim_parity_fixtures.rs`, add `export_smoke3d_fixture`, which exports:

- the candle room at 24 × 40 × 24: packed params plus the CPU smoke field after 15 steps,
- a closed-box variant with a single 1-second puff (emitter off afterwards) for conservation,
- the CPU 64³ candle's smoke-centroid height at t = 2 s.

In `scripts/gpu-sim-parity/runner.js`, step `GpuSmoke3dSim` and compare. Run it twice and compare hashes for bit-replay. Time 128 × 213 × 128 for the advisory budget, with software-adapter runs reported but not judged, as with ocean today.

## Reused existing code

- `crates/simbiguity-fluids` (`Fluid`, `crates/simbiguity-fluids/src/advect.rs`, `crates/simbiguity-fluids/src/multigrid.rs`, `crates/simbiguity-fluids/src/poisson.rs`, `crates/simbiguity-fluids/src/params.rs`, `crates/simbiguity-fluids/src/emitters.rs`): the CPU reference the kernels mirror and the parity runner compares against.
- `crates/simbiguity-fluids-wasm/src/room.rs` (`RoomView`, `RoomKind`, `ROOM_NX`, `ROOM_NY`, `ROOM_CELL`, `ROOM_DT`, `DRAUGHT_SPEED`, `room_ny`) and `fluids_room_new_scaled`: the scenes, already resolution-parameterised.
- The completed GPU grid-sim stack: `site/js/gpu-sim.js` (`parseSimOverride`, `acquireGpuSimContext`), `site/js/gpu-sim-host.js` (`GpuSimHost`, timestamp queries, `handOffTexture`), `site/js/gpu-sim-buffers.js`, `site/js/gpu-sim-readback.js`, and `site/js/gpu-shallow-water-sim.js` as the driver template.
- `xtask/src/gpu_sim_parity.rs` (`relative_rms`, the `GpuSimParitySummary` flow) and `scripts/gpu-sim-parity/runner.js`.
- The volume renderers `site/js/shaders/wgsl/volume.wgsl` and `site/js/shaders/volume.frag`, plus `WebGPUExecutor.uploadVolume`.
- `site/demos/rivers/demo.js` and `site/demos/rivers/gpu-compute.js`: the demo-side GPU/CPU switch and badge pattern.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gpu_smoke3d_matches_cpu_laminar` | ≤ 2e-2 | — | target | relative RMS smoke, candle 24×40×24, 15 steps (0.5 s), f32 vs f64 |
| `gpu_smoke3d_replay_bit_identical` | 0 | 0 | required | differing bytes between two runs of 300 steps from the same params on one device |
| `gpu_smoke3d_divergence_after_projection` | ≤ 1e-3 | — | target | max \|∇·u\| (1/s) at 128×213×128 after 300 steps |
| `gpu_smoke3d_closed_box_conserves_smoke` | ≤ 1e-3 | — | target | relative smoke drift after the puff stops, 300 steps |
| `gpu_smoke3d_plume_rise_matches_cpu_64` | 0 | 0.10 | target | relative error in smoke-centroid height at t = 2 s vs CPU 64³ |
| `fluids_room_gpu_params_reproduce_room` | 0 | 0 | required | native: packed dims/dt/emitter equal `ROOM_*` constants |
| `volume_steps_scale_with_cells` | 320 | 0 | required | native: encoded march steps for the 213-tall room |
| `gpu_smoke3d_128_step_ms` | ≤ 6 | — | advisory | GPU timestamp per step, reference Mac (Apple Metal); CPU 24³-class step is 20.2 ms today |
| `fluids_gpu_frame_ms_p95` | ≤ 16.7 | — | target | idle-orbit frame p95 with the 128-wide smoke and self-shadowing |
| `fluids_cpu_fallback_state_hash_unchanged` | 0 | 0 | required | `#sim=cpu` CPU path hashes unchanged |

## Scenarios to Demonstrate

- Fluids → Candle with the GPU badge "GPU 128×213×128": a thin plume that breaks into curling filaments, shaded darker on the side away from the light.
- Fluids → Kettle steam at the large size: billowing, shredding steam versus today's soft column.
- Fluids → Candle with `#compare=1`: GPU 128-wide next to CPU 24-wide, same scene and time.
- Fluids → Candle with `#sim=cpu`: today's CPU smoke and readouts, unchanged.
- Fluids → Candle in a draught with `#res=64`: the smaller tier the page falls back to on weaker GPUs.