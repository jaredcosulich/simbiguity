---
title: "perf -- Fluids on every core: multithreaded WASM, cross-origin isolated by the service worker, bit-identical to one thread"
mode: ui
createdAt: "2026-12-21T21:21:49Z"
prefix: "perf"
order: 21
source: manual
dependsOn: ["perf--instant-repeat-visits-a-hand-written-service-worker-with-content-hashed-versioned-caches-quiet-background-updates"]
---

## Summary

The heavy simulations in the browser use one CPU core, even on the reference Mac, which has eight (4 performance and 4 efficiency). The fluids demo's candle view shows **20.2 ms** per step at its standard 24-cell resolution, which is more than a whole 16.7 ms frame. The 48 and 64 resolutions cost much more. After this plan, a demo that has been visited once runs its pressure solve on every core. Its readout says how many threads it used (for example, "8 threads · step 7.9 ms"), and the smoke is exactly the same as with one thread, bit for bit. If the browser cannot use threads, the demo runs on one thread as it does today. Adding `?mt=0` to the URL forces one thread for comparison.

Threads in WebAssembly need `SharedArrayBuffer`, and browsers only allow it on pages that are *cross-origin isolated*. That needs two response headers (`Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp`), and GitHub Pages cannot send them. The queued service-worker plan already places a worker in front of every response, and that worker can add the headers. So the first visit stays single-threaded and is never reloaded on purpose. From the second visit on, the page is isolated and fluids runs on all cores.

## Key Decisions

- **Builds on the queued service worker** (`perf--instant-repeat-visits-a-hand-written-service-worker-with-content-hashed-versioned-caches-quiet-background-updates`, a true prerequisite). Its `site/sw.js` adds three headers to every same-origin response it serves:
  - `Cross-Origin-Opener-Policy: same-origin`
  - `Cross-Origin-Embedder-Policy: require-corp` (chosen over `credentialless`, which Safari does not support)
  - `Cross-Origin-Resource-Policy: same-origin`

  The site loads no cross-origin subresources: the only `https://` URLs in `site/**/*.html` are GitHub links. The iframes in `site/status/demo-embed.js` and `site/js/home/hero.js` are same-origin, so `require-corp` breaks nothing. Nothing forces a reload on the first visit. That visit runs with one thread, and isolation starts on the next navigation.
- **Real wasm threads on the pinned stable toolchain use the `wasm32-wasip1-threads` target, not nightly `-Z build-std`.**
  - `wasm32-unknown-unknown` ships a `core`/`std` built without `atomics`. wasm-ld then refuses `--shared-memory` ("not compiled with 'atomics' or 'bulk-memory' features"), and rebuilding std needs nightly, which `rust-toolchain.toml` (1.99.0) rules out.
  - `wasm32-wasip1-threads` is a stable tier-2 target. It ships std prebuilt with `+atomics,+bulk-memory,+mutable-globals` and links with an imported shared memory.
  - Its `std::thread::spawn` calls one import, `wasi.thread-spawn`. Its std also imports a handful of `wasi_snapshot_preview1` functions (`fd_write`, `proc_exit`, `clock_time_get`, `random_get`, `environ_*`, `args_*`, `sched_yield`).
  - We write that host ourselves in about 150 lines of ES module, with no npm and no wasm-bindgen. Each spawned thread is a Web Worker that instantiates the same `WebAssembly.Module` with the same shared `WebAssembly.Memory` and calls the exported `wasi_thread_start(tid, arg)`.
  - The reactor's `_initialize` is called once, only by the instance that owns the bridge.
- **Only opted-in bridges get a third build variant, `.mt.wasm`,** next to `.wasm` and `.simd.wasm`. It uses `+simd128` and an explicit `--max-memory`. Fluids is the only bridge in this milestone. The other ~50 bridges, and their build time, do not change.
- **Bit-identical results come from a fixed partition, not from who runs what.** The new `simbiguity_core::parallel` splits a range into chunks:
  - The chunk count comes from the problem size only, never from the thread count. For example, a 64-deep grid is always split into 16 z-slabs.
  - Threads claim chunks from an atomic counter, so efficiency cores slow nothing down. Any thread can run any chunk.
  - Each chunk writes a disjoint slice, so there are no data races and no float reassociation.
  - Reductions (CG dot products) stay serial, in exactly today's order. So the parallel result equals today's single-thread result bit for bit, and `crates/simbiguity-fluids-wasm/determinism.toml` does not change.
- **Only kernels that are order-independent by construction are parallelised.** The fluids multigrid smoother is damped Jacobi: `smooth`, `smooth_from_zero` and `smooth_uniform_3d` in `crates/simbiguity-fluids/src/multigrid/smooth.rs` write `out` from `x`, never in place. The `restrict` and `prolong` transfers and `PressureSystem::apply` (`crates/simbiguity-fluids/src/poisson/apply.rs`) are pure stencils too. Gauss-Seidel style in-place sweeps are left alone.
- **Engine crates stay `no_std` and free of dependencies.**
  - Kernels take an `&dyn Executor`. The default `Serial` executor works in `no_std`.
  - With the `std` feature, `ThreadPool` (persistent `std::thread` workers, a `Mutex`/`Condvar` handoff and an `AtomicUsize` chunk counter) runs natively and in `wasm32-wasip1-threads`. So `cargo test` proves the bit-identity natively with real threads.
- **The coordinator must run off the main thread.** A wasm `memory.atomic.wait32` traps on the browser main thread. Fluids moves into the existing generic simulation worker (`site/js/engines/sim-worker.js`) through a new adapter, following the forest, quakes, fireflies, gaits and sea adapters from the completed plan `perf--simulations-off-the-main-thread-a-worker-steps-each-demo-while-the-renderer-stays-smooth`.
- **Small grids stay serial.** At the standard 24-cell candle grid, one Jacobi sweep may cost about as much as a barrier (tens of µs). `ThreadPool::run` therefore runs inline when `chunks × cells_per_chunk` is below a measured threshold. That only changes speed, never results.
  - The 48 and 64 resolutions are where threads pay off.
  - The standard view is held to "no slower than today" plus the 16.7 ms target.
- **Realism guard:** every multi-threaded step must give the same state hash as `?mt=0` in the same browser run, and the same `determinism.toml` hash natively. If the hash ever differs, the bench fails, because that is a correctness bug and not noise. **Speed guard:** the `Serial` executor path must not make today's single-thread step slower (interleaved ratio), and the first visit's `readyMs` must not get worse.
- **Honest risks:**
  - Safari's handling of COOP/COEP headers that a service worker adds is unverified. Any non-isolated context falls back to one thread with a readout that says why: Safari, Firefox private windows, or a page embedded by a non-isolated parent such as the codeyam preview.
  - The `wasi thread-spawn` proposal is legacy in WASI, although the target is still tier 2 in 1.99. If it is dropped, the host shim survives, because the same module can be driven by a hand-written `thread_start(stack_top, tls_base)` export.
  - Shared memory is reserved up to `--max-memory`, and JS views must be re-created after `memory.grow`.
  - The efficiency cores make speedups below 8× expected. The target is ≥ 2.5× at 64³ on 4 threads.
- **Follow-ups, out of scope:**
  1. Granular (`simbiguity-physics` DEM). Contact forces scatter into shared bodies, which needs graph colouring or per-chunk accumulation combined in a fixed order.
  2. Forest growth. Each stand chunk would need its own seeded RNG stream.
  3. Lightning. Gains little: each DBM growth step (`crates/simbiguity-lightning/src/dbm/growth.rs`, `relax_after_growth`) is a small red-black SOR box that depends on the previous step. Only its full-grid `multigrid_v_cycle` could use threads, and the queued heavy-simulations plan already reworks that solve.
  4. Parallel CG dot products with a fixed chunked summation order. This would change the golden hashes once, deliberately.

## Implementation

### 1. Deterministic chunked parallel-for in core

**New file**: `crates/simbiguity-core/src/parallel.rs`

**File**: `crates/simbiguity-core/src/lib.rs`

- `pub struct Chunks { len, chunks }` with `Chunks::for_len(len, target_chunk)` and `range(i) -> Range<usize>`. Boundaries are a pure function of `(len, chunks)`.
- `pub trait Executor: Sync { fn threads(&self) -> usize; fn run(&self, chunks: usize, job: &(dyn Fn(usize) + Sync)); }`.
- `pub struct Serial` runs chunks in index order.
- `#[cfg(feature = "std")] pub struct ThreadPool` has `ThreadPool::new(n)`, persistent workers, atomic chunk claiming, the inline-below-threshold rule, and a `Drop` that joins its workers.
- A safe helper, `split_disjoint_mut(slice, &Chunks)`, hands each chunk its own `&mut [T]`, so callers never need `unsafe`.

Tests with `///` descriptions:

- `chunks_partition_is_independent_of_thread_count`: hand-computed boundaries for len 64 / 16 chunks and len 10 / 3 chunks.
- `parallel_for_chunks_bit_identical_across_thread_counts`: a Jacobi sweep on a 32³ grid run with Serial and pools of 1, 2, 3 and 8 threads gives identical `f64::to_bits`.
- `pool_survives_more_chunks_than_threads`.

### 2. Fluids multigrid and matvec run on an executor

**File**: `crates/simbiguity-fluids/src/multigrid/smooth.rs`

**File**: `crates/simbiguity-fluids/src/multigrid/transfer.rs`

**File**: `crates/simbiguity-fluids/src/multigrid.rs`

**File**: `crates/simbiguity-fluids/src/poisson/apply.rs`

**File**: `crates/simbiguity-fluids/src/stable.rs`

`smooth`, `smooth_uniform_3d`, `restrict`, `prolong` and `PressureSystem::apply` get `_on(exec, …)` variants that split work into z-slabs. Each slab reads halo planes from the immutable input and writes only its own output planes. The existing functions call these with `&Serial`, so their behaviour is unchanged. `MultigridHierarchy::v_cycle` and the `Fluid::advance` pressure path take the executor from a new `Fluid::set_executor(Arc<dyn Executor>)` (`std` only; the default is Serial). Dots stay `simbiguity_math::cg::dot`, serial.

Tests:

- `fluids_room_hash_identical_serial_vs_pool`: the stirred room at nx 24 and 64, 100 steps, with Serial and pools of 1, 2, 3, 4 and 8, gives an identical state hash.
- `fluids_room_hash_unchanged_from_golden`: the hash matches the value already pinned in `determinism.toml`.
- `serial_executor_overhead_ratio`: uses `simbiguity_core::timing::measure_interleaved_ratio` against today's direct call. Listed in `crates/simbiguity-fluids/timing-inventory.toml`.
- `fluids_room_64_pool4_speedup_native`: marked `#[ignore = "realtime_budget"]`.

### 3. Cross-origin isolation from the service worker

**File**: `site/js/sw-core.js` (created by the prerequisite plan)

**File**: `site/sw.js` (created by the prerequisite plan)

**File**: `scripts/browser-bench/server.js`

- Add a pure `isolationHeaders(url, scope, mtDisabled)` to `sw-core.js`. It returns the COOP/COEP/CORP triple for same-origin GET responses inside the scope, and nothing for cross-origin requests or when `?mt=0` is set.
- `sw.js` copies each served `Response` into a new `Response(body, { headers })` with those headers added, keeping `Content-Type` so `instantiateStreaming` keeps streaming. `site/js/sw-core.test.js` (node --test) covers navigations, wasm, cross-origin pass-through and `?mt=0`.
- The bench's static server gets a `--isolate` flag that sends the same headers directly, so local preview and the bench can test threads without a deployed manifest.

### 4. A `.mt.wasm` build variant for opted-in bridges

**File**: `scripts/build-site.sh`

**File**: `rust-toolchain.toml`

**File**: `crates/simbiguity-fluids-wasm/src/lib.rs`

**File**: `crates/simbiguity-fluids-wasm/Cargo.toml`

- Add `wasm32-wasip1-threads` to `targets`.
- In `build-site.sh`, add a `MT_BRIDGES="simbiguity-fluids-wasm"` list, built after the scalar and SIMD shards with `cargo rustc --target wasm32-wasip1-threads --release` and `RUSTFLAGS="-C target-feature=+simd128 -C link-arg=--max-memory=1073741824"`. Copy the output to `site/pkg/simbiguity_fluids_wasm.mt.wasm`. Add an objdump check that the module imports a shared memory and exports `wasi_thread_start`, next to `check_hot_bridge_simd_floors`.
- In the bridge, add exports `fluids_set_threads(n: u32) -> u32` (returns the threads actually started; 1 on non-threads targets) and `fluids_threads() -> u32`, using only the C-mappable types in `repo-rules/src/bridge_headers.rs`. Regenerate with `cargo run -p xtask -- exports` and `-- headers`.

### 5. Hand-written wasm-threads host

**New file**: `site/js/engines/wasm-threads.js`

**New file**: `site/js/engines/wasm-thread-worker.js`

**New file**: `site/js/engines/wasm-threads.test.js`

**File**: `site/js/engines/bridge.js`

- `wasm-threads.js` exports `canUseThreads()` (`crossOriginIsolated`, `SharedArrayBuffer`, not the main thread, `hardwareConcurrency > 1`, no `?mt=0`) and `wasiImports(memory, spawn)`. It provides the minimal `wasi_snapshot_preview1` functions: `fd_write` goes to the console, `proc_exit` throws `WasmExit`, and the args and environ calls are empty. It also provides `instantiateThreaded(module, threads)`, which creates the shared memory, calls `_initialize`, and wires `wasi.thread-spawn` to a pool of `wasm-thread-worker.js` workers that call `wasi_thread_start`.
- `bridge.js`'s `instantiate(source, { threads })` tries the `.mt.wasm` sibling (the same pattern as `wasmUrlFor` for `.simd.wasm`) only when `canUseThreads()`, and falls back cleanly to SIMD, then to scalar.
- Node tests cover URL rewriting, the fallback chain, and an end-to-end spawn in Node `worker_threads` with a tiny hand-assembled shared-memory module.

### 6. Fluids runs in the sim worker, with a readout and a parity bench

**New file**: `site/js/engines/worker-adapter-fluids.js`

**File**: `site/js/engines/worker-adapters.js`

**File**: `site/demos/fluids/demo.js`

**File**: `site/demos/fluids/format.js`

**File**: `scripts/browser-bench-runner.js`

- The fluids demo steps through the generic sim worker, which loads `.mt.wasm` when allowed and calls `fluids_set_threads(min(hardwareConcurrency, 8))`.
- The step readout becomes "N threads · step X ms", or "1 thread (page not cross-origin isolated)".
- Add a bench mode, `--mt-parity fluids`, run with `--isolate`. It loads `?res=64` twice, with `?mt=0` and without. Each load runs 200 fixed steps, then the mode compares the bridges' state hashes and records the median step ms.

## Reused existing code

- **Worker infrastructure** from the completed `perf--simulations-off-the-main-thread-a-worker-steps-each-demo-while-the-renderer-stays-smooth`:
  - `site/js/engines/sim-worker.js` (`createSimWorkerHost`)
  - `site/js/engines/worker-client.js`
  - `site/js/engines/worker-protocol.js`
  - the adapter pattern in `site/js/engines/worker-adapter-forest.js` / `site/js/engines/worker-adapter-shared.js`
- `site/js/engines/bridge.js` `instantiate` / `wasmUrlFor`, the sibling-variant fallback the SIMD plans introduced, reused for `.mt.wasm`.
- SIMD stencil kernels from `perf--simd-stencil-kernels-for-the-grid-simulations-bit-identical-to-scalar`. The slab split wraps the existing `F64x2` inner loops instead of rewriting them.
- `scripts/build-site.sh` `build_variant_shard` / `copy_shard_artifacts` / `check_hot_bridge_simd_floors` for the variant build and its sanity check.
- `simbiguity_core::timing::measure_interleaved_ratio` / `check_ratio_budget`, and `crates/simbiguity-fluids-wasm/determinism.toml` golden hashes.
- `site/sw.js` and `site/js/sw-core.js` from the queued service-worker plan (prerequisite).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| chunks_partition_is_independent_of_thread_count | 0 differing boundaries | 0 | required | hand-computed for len 64/16 and 10/3 |
| parallel_for_chunks_bit_identical_across_thread_counts | 0 differing bits | 0 | required | 32³ Jacobi, Serial vs pools 1/2/3/8 |
| fluids_room_hash_identical_serial_vs_pool | 0 differing bits | 0 | required | nx 24 and 64, 100 steps, pools 1/2/3/4/8 |
| fluids_room_hash_unchanged_from_golden | 0 changed hashes in determinism.toml | 0 | required | realism guard: picture cannot change |
| isolation_headers_for_same_origin_responses | 3 headers | 0 | required | COOP, COEP require-corp, CORP |
| isolation_headers_skip_cross_origin_and_mt_off | 0 headers | 0 | required | sw-core node test |
| fluids_mt_state_hash_matches_single_thread_in_browser | 0 differing hashes | 0 | required | bench --mt-parity, 200 steps at res 64 |
| serial_executor_overhead_ratio | ≤ 1.03 | 0.02 | target | speed guard; interleaved ratio vs today's direct call |
| fluids_room_64_pool4_speedup_native | ≥ 2.5 | 0.3 | target | ×, serial ÷ 4-thread step, realtime_budget group |
| fluids_mt_res64_speedup_in_browser | ≥ 2.5 | 0.3 | target | × vs ?mt=0 in the same run, reference Mac |
| fluids_candle_standard_step_ms | ≤ 16.7 | 1.0 | target | today 20.2 ms; must never exceed ?mt=0 |
| fluids_first_visit_ready_ratio | ≤ 1.05 | 0.03 | target | readyMs vs today; first visit is single-threaded |
| fluids_mt_wasm_bytes | ≤ 260000 | 20000 | advisory | .simd.wasm is 195571 B today |

## Scenarios to Demonstrate

- **Fluids, second visit, reference Mac**: the candle view's readout shows "8 threads · step … ms", and the smoke looks identical to the single-thread run.
- **Fluids at `?res=64`, threads vs `?mt=0`**: two captures side by side with identical frames. The step readouts differ by at least 2.5×.
- **Fluids on a first visit, or in a non-isolated embed**: the readout says "1 thread (page not cross-origin isolated)" and the demo behaves exactly as today.
- **Fluids in the status-page iframe**: the same-origin embed still loads under `require-corp`, with no blocked-resource console errors.