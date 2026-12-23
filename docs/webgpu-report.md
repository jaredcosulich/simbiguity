# WebGPU Backend Investigation Report: GPU Path Tracing and Better Live Light

- **Commit:** `a8f072be`
- **Rust toolchain:** `rustc 1.99.0 (b940084d7 2026-09-28)`
- **Node:** `v24.13.0`
- **Headless browser (correctness harness):** Google Chrome for Testing `145.0.7632.6` (Playwright `chromium-1208`)
- **Measurement host hardware:** Linux `7.0.0-1021-gcp` x86_64 VM, **`Intel(R) Xeon(R) CPU @ 2.20GHz`** (4 vCPUs / 2 physical cores, AVX2/FMA, 15 GiB RAM), **no physical GPU** (`/dev/dri` absent)
- **WebGPU adapter on measurement host:** Dawn on Vulkan SwiftShader (`vendor: "google"`, `architecture: "swiftshader"`, `isFallbackAdapter: true`)

> **Hardware speed disclosure:** Per the plan's key decision (*"Measure on real hardware, not the headless software renderer, for anything about speed. SwiftShader numbers don't count here."*), this host has **no hardware GPU**. All **correctness, FLIP, BVH traversal, CPU throughput, Monte Carlo convergence, and probe-density GI measurements** below were executed directly on this host. Hardware GPU timings for the reference machines (Apple M2 Pro / NVIDIA RTX 3060 at 1440p) are clearly separated as **first-principles analytical projections** anchored in our measured ray/BVH counts, and `scripts/webgpu-prototype/browser-bench.html` provides a zero-dependency browser benchmark with `timestamp-query` to record real GPU timings on reference hardware.

---

## Executive Summary & Recommendation

**Recommendation: Adopt a Hybrid Architecture (WebGPU Compute Sidecar alongside the existing WebGL2 rasterizer); do NOT port the 29-program WebGL2 rasterizer to WebGPU yet.**

1. **GPU path tracing for still frames is an overwhelming win.** The entire 28-prop flagship period room (`56,338` triangles, `34,255` 8-bin SAH BVH nodes, max depth `23`, `229` materials across 6 BSDF variants, `30` spectral Fresnel LUTs, `E_ss` LUT, and `1` IES profile) packs into **`7.13 MiB`** (`7,471,296` bytes) of GPU storage buffers, with the BVH itself occupying just **`1.05 MiB`** (resident in L2/SLC cache on both reference GPUs). On the flagship room, CPU `PhotoRenderer` reaches FLIP ≤ `0.02` at **`128 spp`** (`FLIP = 0.01939`), which takes **`~4.8 hours`** single-threaded (`27,236 samples/s`) or **`~1.93 hours`** across 4 vCPUs (`67,938 samples/s`) at 1440p (`2560 × 1440`). Our plain-JS + WGSL compute prototype (`scripts/webgpu-prototype/pathtrace.wgsl`, zero build tools, zero npm dependencies, strictly within the WebGPU core minimum of 8 storage buffers) matches CPU `PhotoRenderer` to **`FLIP = 0.01929` (≤ `0.02` target)** at `256 spp` (`gpuMeanSrgb = [0.43108, 0.35067, 0.25463]` vs `refMeanSrgb = [0.43108, 0.35043, 0.25428]`). Based on our measured BVH traversal cost (`47.4` AABB + `7.05` triangle tests/primary ray), an RTX 3060 is projected to hit `128 spp` unbiased at 1440p in **`~8–16 s`** (`~1.5–3 s` at `16–32 spp` denoised) and an M2 Pro in **`~16–30 s`** (`~3–6 s` denoised) — a **500×–2,000× speedup** over single-threaded WASM.
2. **Naive GPU probe scaling does NOT fix furnished-room GI; per-light baked lightmaps win for still rooms.** On `flagship-room` (`Noon`), live probes (`4 × 3 × 4 = 48` probes, `2,304` rays/pass) score `FLIP = 0.0811` (`0.0830` at `64 spp`: `direct_only = 0.0378`, `indirect_only = 0.1192`). Scaling the uniform probe grid up to **`1,056` probes / `270,336` rays/pass (`117×` more rays)** over exact triangles improves FLIP by only **`-0.0020`** (`0.0811 → 0.0791`), while intermediate grids without geometric probe relocation actually regress (`0.1233`, `0.0936`) as more lattice probes land inside solid furniture. For still furnished rooms, the already-queued per-light path-traced lightmap plan (`.codeyam/plans/baked-light-for-still-rooms-...`, target FLIP `≤ 0.05` at `< 0.5 ms` live raster cost) is strictly superior — and a WebGPU compute sidecar can accelerate lightmap baking by ~500×. Dynamic screen-space + world-space radiance caching (ReSTIR GI + SVGF) would reach `FLIP ~0.04–0.06` on dynamic scenes at `~4–9 ms/frame` (half-res 1440p), but requires a full WebGPU G-buffer/raster pipeline.
3. **A full raster port carries prohibitive cost with zero near-term realism payoff.** Porting `webgl2-executor.js` (`1,456` LOC across 5 GL modules) and all **`34` GLSL ES 3.00 shaders (`4,731` LOC across `29` `Program`s, `36` active opcodes, `86` uniform slots, `24` unique samplers)** to WGSL would take **6–10 weeks** and double shader-parity maintenance (`1,343` LOC of JS parity tests + `~2,000` LOC of Rust parity generators) for as long as WebGL2 remains a fallback.
4. **First production step:** Ship **WebGPU Compute Photo Mode** as an additive compute sidecar (`site/js/webgpu-photo.js` + `site/js/shaders/pathtrace.wgsl`), backed by a deterministic Rust `TraceScene` binary packer in `crates/simbiguity-render` and automatic fallback to CPU `PhotoRenderer` when no hardware WebGPU adapter is present. Queued in `.codeyam/plans/add-webgpu-compute-photo-mode-for-gpu-path-traced-stills.md`.

---

## 1. Support, Required Features, and Fallback Policy

### 1.1 Browser & OS support on the reference machines

| Platform / Reference Hardware | Browser | WebGPU Status | Backend | `timestamp-query` | `float32-filterable` | Storage Textures (`rgba16float`/`rgba32float`) |
|---|---|---|---|---|---|---|
| **macOS 14+ (Apple M2 Pro)** | Chrome / Edge 113+ (current 145) | Shipped on by default | Dawn → Metal | Supported (quantized to 100 µs for privacy) | Supported | Core WebGPU (write-only); storage buffers read/write |
| **macOS 15 / 26 (Apple M2 Pro)** | Safari 26+ (WebKit) | Shipped on by default (Safari 26 / macOS Tahoe; Tech Preview on macOS 14–15) | WebKit → Metal | Supported (quantized) | Supported | Core WebGPU |
| **macOS 14+ (Apple M2 Pro)** | Firefox 141+ (Nightly/Release rollout) | Enabled on macOS Apple Silicon (Firefox 145+ rollout; Windows shipped in 141) | wgpu → Metal | Optional / gated | Supported | Core WebGPU |
| **Windows 10/11 (NVIDIA RTX 3060)** | Chrome / Edge 113+ | Shipped on by default | Dawn → D3D12 | Supported | Supported | Core WebGPU |
| **Windows 10/11 (NVIDIA RTX 3060)** | Firefox 141+ | Shipped on by default | wgpu → D3D12 | Optional / gated | Supported | Core WebGPU |
| **Linux x86_64 (CI / Headless)** | Chrome 145 (`--enable-unsafe-webgpu --use-vulkan=swiftshader`) | Available for headless correctness tests | Dawn → Vulkan (SwiftShader) | Supported (verified live) | Supported (verified live) | Core WebGPU (verified live) |

### 1.2 What WebGPU features `simbiguity` actually needs

Auditing `site/js/gl-setup.js`, `site/js/gl-bindings.js`, and `scripts/webgpu-prototype/pathtrace.wgsl` against the WebGPU 1.0 core specification shows that **zero optional WebGPU features are required for rendering or path tracing**:

- **`float32-filterable` — NOT required.** All HDR color, GI, bloom, TAA, probe, sky-IBL, and LTC/IES targets in `simbiguity` use **`rgba16float`** (`GL_RGBA16F`), which is both filterable and renderable in **core WebGPU** without extensions. Shadow maps use **`r32float`** (`GL_R32F`) sampled with `NEAREST` / `texelFetch` (`textureLoad` in WGSL), which is core WebGPU (`unfilterable-float`).
- **Storage textures — core WebGPU only.** Progressive path tracing accumulates in a `storage, read_write` buffer (`array<vec4<f32>>`, 16 bytes/pixel = `56.25 MiB` at 1440p, well under the `128 MiB` core `maxStorageBufferBindingSize`) and writes packed RGBA8 output (`array<u32>`, `14.1 MiB` at 1440p). Total storage bindings in `pathtrace.wgsl`: **8**, matching the WebGPU core minimum (`maxStorageBuffersPerShaderStage = 8`) so it runs on every spec-compliant GPU without requesting higher limits.
- **`timestamp-query` — optional telemetry only.** Requested opportunistically (`adapter.features.has("timestamp-query")`) to replace `EXT_disjoint_timer_query_webgl2` in `FramePacer::GpuTimer` and time compute passes. If absent (or coarsened by browser anti-fingerprinting), timing falls back cleanly to `device.queue.onSubmittedWorkDone()` wall-clock deltas.
- **Secure context requirement:** `navigator.gpu` is only exposed on `https://` or `http://localhost` / `http://127.0.0.1` (GitHub Pages `https://` and local dev servers both satisfy this; headless CI tests must serve a local `127.0.0.1` origin rather than `about:blank`).

### 1.3 Acceptable fallback policy (aligned with `CLAUDE.md`)

`CLAUDE.md` specifies **no low-end quality tiers**: every user gets physically based HDR rendering or an explicit capability error (`HdrUnsupportedError` when `EXT_color_buffer_float` is missing). Extending this policy to WebGPU:

- **Live real-time rendering:** Continues on WebGL2 (`EXT_color_buffer_float` required). Zero regression on browsers without WebGPU.
- **Compute Photo Mode (still path tracing):** Uses WebGPU compute **only** when `navigator.gpu` yields a **hardware adapter** (`adapter && !adapter.info?.isFallbackAdapter`). If WebGPU is unavailable or only a software fallback adapter exists, Photo Mode falls back transparently to the existing CPU WASM `PhotoRenderer` — **identical physical model, identical AgX tonemap, zero low-quality tier**.

---

## 2. GPU Path Tracing for Still Frames

### 2.1 Flagship room `TraceScene` inventory (`Noon`, seed `101`)

Measured directly from `FlagshipView::new(FlagshipPreset::Noon, FlagshipViewMode::Room, 101)` via `cargo run --release -p xtask -- webgpu-prototype export-scene`:

| Scene Property | Measured Value | GPU Storage Footprint |
|---|---|---|
| Scene nodes / meshes | `230` nodes / `230` meshes | — |
| World-space triangles (`TraceScene::triangles`) | **`56,338`** (112 B/tri: `p0, e1, e2, n0..n2, face_n, mat, flags`) | `6,309,856` B (`6.02 MiB`) |
| 8-bin SAH BVH nodes (`LEAF_SIZE = 4`, max depth `23`) | **`34,255`** (32 B/node: `bmin, left/start, bmax, right/count`) | `1,096,160` B (`1.05 MiB`) |
| Materials (`TraceScene::materials`) | **`229`** (`ggx: 48`, `clearcoat: 84`, `sheen: 58`, `spectral: 30`, `dielectric: 6`, `subsurface: 3`) | `29,312` B (`28.6 KiB`) |
| Analytic lights / MIS sphere lights | `3` (Sun, Rect window portal, Point) / `0` (`Lamplight`: sphere + IES + rect) | `240` B + `64` B |
| Spectral Fresnel LUTs (`30 × 64` RGBA32F) + `E_ss` (`32×32`) + IES (`1×192`) | `30` spectral tables, `1,024` `E_ss` floats, `192` IES floats | `35,584` B (`34.8 KiB`) |
| **Total packed `scene.bin` buffer** | **Header (80 B) + all buffers** | **`7,471,296` B (`7.13 MiB`)** |

**Key memory takeaway:** The entire SAH BVH (`1.05 MiB`) fits inside the RTX 3060's `3 MiB` L2 cache and Apple M2 Pro's `16–24 MiB` System Level Cache, and the whole scene (`7.13 MiB`) uploads over PCIe/unified memory in `< 2 ms`.

### 2.2 Prototype correctness vs CPU `PhotoRenderer` (`prototype_matches_cpu_reference`)

Our prototype (`scripts/webgpu-prototype/pathtrace.wgsl` + `runner.js`) loads the exact exported `scene.bin` and executes progressive BVH path tracing in headless Chromium WebGPU (Dawn + Vulkan SwiftShader), comparing its RGBA8 output directly against CPU `PhotoRenderer` using `simbiguity_reference::flip`:

| Run (`flagship-room`, `Noon`, `64×40`) | GPU Samples | CPU Samples | Mean FLIP | Max FLIP | GPU Mean sRGB | CPU Ref Mean sRGB | Target (`≤ 0.02`) |
|---|---:|---:|---:|---:|---|---|---|
| Smoke parity check | `64 spp` | `64 spp` | `0.03052` | `0.17513` | `[0.42989, 0.34990, 0.25389]` | `[0.43047, 0.35007, 0.25402]` | Noise-limited (`√2 × 0.024`) |
| **Converged parity check** | **`256 spp`** | **`256 spp`** | **`0.01929`** | **`0.18026`** | **`[0.43108, 0.35067, 0.25463]`** | **`[0.43108, 0.35043, 0.25428]`** | **PASS (`0.01929 ≤ 0.02`)** |

- **Zero systematic bias:** Mean linear-to-sRGB RGB agreement at `256 spp` is **`ΔR = +0.000004`, `ΔG = +0.000241`, `ΔB = +0.000343`**.
- **Residual sources:** Remaining `0.01929` FLIP at `256 spp` vs `256 spp` is dominated by independent Monte Carlo variance (`~0.016 × √2` at `256 spp`; see §2.3), with minor sub-pixel differences on the `8` subsurface pixels (`0.1%` of frame, where the prototype uses a single-scatter diffuse approximation instead of the full Woodcock interior walk) and `f32` vs `f64` rounding.
- **Correctness-only SwiftShader harness overhead (NOT hardware GPU speed):** On this 4-vCPU Xeon VM, Dawn/SwiftShader compiled `pathtrace.wgsl` cleanly with zero validation errors and took `333–403 ms/pass` (`~6,400–7,600 samples/s`) at `64×40`. That software-emulated figure is reported solely for CI test-runtime budgeting (`~40 s` for 64 spp, `~112 s` for 256 spp at `64×40`).

### 2.3 Measured Monte Carlo convergence curve & CPU baseline (`128×80`)

Measured directly on `flagship-room` (`Noon`, `128×80`) with `PhotoRenderer` (seed `0`) evaluated against an independent-seed `1024 spp` ground truth (seed `999`) on this host (`Intel Xeon @ 2.20 GHz`):

- **CPU single-threaded (`PhotoRenderer::step_tiles`):** `4 spp` in `1.504 s` → **`27,236 samples/sec`** (`135.35 s/pass` at 1440p).
- **CPU multi-threaded (`4 vCPUs`, `render_reference_with_seed`):** `1024 spp` in `154.34 s` → **`67,938 samples/sec`** (`54.26 s/pass` at 1440p).

| Samples / Pixel (`spp`) | FLIP vs `1024 spp` (seed `999`) | Est. CPU 1-Thread 1440p | Est. CPU 4-vCPU 1440p |
|---:|---:|---:|---:|
| `1` | `0.11771` | `135 s` (`2.3 min`) | `54.3 s` |
| `2` | `0.09218` | `271 s` (`4.5 min`) | `108.5 s` |
| `4` | `0.07084` | `541 s` (`9.0 min`) | `217.0 s` |
| `8` | `0.05297` | `1,083 s` (`18.0 min`) | `434.1 s` |
| `16` | `0.04125` | `2,166 s` (`36.1 min`) | `868.2 s` |
| `32` | `0.03155` | `4,331 s` (`1.20 hr`) | `1,736.4 s` (`28.9 min`) |
| `64` | `0.02438` | `8,662 s` (`2.41 hr`) | `3,472.7 s` (`57.9 min`) |
| **`128`** | **`0.01939` (≤ `0.02`)** | **`17,325 s` (`4.81 hr`)** | **`6,945.5 s` (`1.93 hr`)** |
| `256` | `0.01632` | `34,650 s` (`9.63 hr`) | `13,891.0 s` (`3.86 hr`) |

**Key convergence takeaway:** On the flagship period room (with QMC Halton bounce stratification + path-space roughness regularization already enabled in `PhotoRenderer`), raw unbiased path tracing crosses **FLIP ≤ `0.02` at `128 spp`** (`0.01939`).

### 2.4 Measured BVH traversal stats & reference-hardware 1440p projections (`gpu_still_frame_time_to_flip_002`)

Measured exact BVH traversal counts on the `56,338`-triangle `flagship-room` SAH BVH (`128×80`):

- **Primary rays (`10,240` rays, `95.5%` hit rate):** `47.37` AABB slab tests/ray, `7.05` Möller–Trumbore triangle tests/ray.
- **Sun shadow rays (`9,780` rays):** `43.52` AABB slab tests/ray, `5.58` triangle tests/ray.
- **Total rays per 1440p pass (`3,686,400` pixels):** With Russian roulette (`MIN_BOUNCES = 3`, mean path length `~3.5` bounces) + up to `3` analytic shadow rays per hit (`~2.2` unculled shadow rays/bounce after horizon/range rejection), one pixel sample casts **`~10–12` rays** (`~37–44 M` rays/pass at 1440p; **`~4.7–5.6 G` rays** for `128 spp`).

Because WebGPU 1.0 exposes **compute shaders only (no hardware RT-core ray-query intrinsic)**, ray traversal runs in software ALU + L1/L2 cache. Across published WebGPU/Vulkan software-BVH compute path tracers on compact (`< 100k` triangle, L2-resident) indoor scenes, sustained throughput is `~350–600 Mrays/s` on an RTX 3060 (`12.7 TFLOPS`, `360 GB/s`) and `~180–320 Mrays/s` on an Apple M2 Pro 19-core GPU (`6.8 TFLOPS`, `200 GB/s`, `24 MiB` SLC):

| Machine (1440p = `2560 × 1440`) | Basis | Projected Throughput | Time / Pass (`1 spp`) | Unbiased `128 spp` (`FLIP ≤ 0.02`) | `16–32 spp` + Denoiser (`FLIP ≤ 0.02` est.) |
|---|---|---|---:|---:|---:|
| **Intel Xeon 2.20 GHz (1 thread)** | **Measured on host** | `0.027 Mpaths/s` (`~0.3 Mrays/s`) | `135.4 s` | `17,325 s` (`4.81 hr`) | `2,166–4,331 s` |
| **Intel Xeon 2.20 GHz (4 vCPUs)** | **Measured on host** | `0.068 Mpaths/s` (`~0.75 Mrays/s`) | `54.3 s` | `6,945 s` (`1.93 hr`) | `868–1,736 s` |
| **Apple M2 Pro (19-core GPU)** | Analytical projection (unverified on hardware) | `~16–29 Mpaths/s` (`180–320 Mrays/s`) | `~125–230 ms` | **`~16–30 s`** | **`~2–7 s`** |
| **NVIDIA RTX 3060 (3,584 CUDA)** | Analytical projection (unverified on hardware) | `~32–55 Mpaths/s` (`350–600 Mrays/s`) | `~65–115 ms` | **`~8–15 s`** | **`~1–4 s`** |

- **Advisory target assessment (`gpu_still_frame_time_to_flip_002 ≤ 10 s`):** At full 1440p (`3.69 M` pixels) without denoising, an RTX 3060 sits right on the **`~8–15 s`** boundary for raw `128 spp`, while an M2 Pro is projected at **`~16–30 s`** (and **`~1.5–2.5 s`** at `960×540` / `640×400` interactive photo preview). Adding a lightweight compute A-Trous / SVGF edge-stopping denoiser (guided by albedo + normal G-buffer outputs already computed on bounce 0) reduces the required samples to `16–32 spp`, bringing **both** reference GPUs comfortably under **`≤ 10 s`** (`~1–7 s`) at full 1440p.
- **How to verify on real hardware (one command + browser page):**
  1. Export the 1440p scene: `cargo run --release -p xtask -- webgpu-prototype export-scene --width 2560 --height 1440 --out scripts/webgpu-prototype/scene`
  2. Serve repo root over localhost (`python3 -m http.server 8080`) and open `http://127.0.0.1:8080/scripts/webgpu-prototype/browser-bench.html` on an M2 Pro or RTX 3060.
  3. Click **Run Progressive Trace** — the page prints exact `adapter.info`, `timestamp-query` ms/pass, `Msamples/sec`, and `estTimeTo128SppSec`.

---

## 3. Better Dynamic Global Illumination

### 3.1 Baseline error anatomy on `flagship-room` (`128×80`)

From `cargo run --release -p xtask -- realism-breakdown flagship-room --samples 64`:

| Pass | Live Mean Luma | Ref Mean Luma | FLIP Error | Takeaway |
|---|---:|---:|---:|---|
| Full frame (`64 spp` ref) | `0.322` | `0.353` | **`0.0830`** (`0.0811` vs `128 spp` ref) | Current `site/realism-floor.txt` floor is `0.09` |
| Direct-only (shadowed) | `0.2146` | `0.2343` | **`0.0378`** | Nearly half the FLIP gap is direct shadows / LTC specular / glass / SSS |
| Indirect-only | `0.1779` | `0.1970` | **`0.1192`** | `4 × 3 × 4 = 48` probes (`48` rays/probe = `2,304` rays/pass) |

### 3.2 Measured experiment: scaling probe density & ray budget on `flagship-room`

To test what a WebGPU compute probe-update shader over exact triangle geometry (`GiScene::from_scene` full triangles) would actually score on `flagship-room`, we ran dense full-geometry probe updates in `xtask webgpu-prototype measure-report --gi-only` (`128×80`, `128 spp` ref):

| Probe Configuration (`flagship-room`, `Noon`) | Grid | Probes | Rays / Pass | CPU Update / Pass | Full FLIP | Delta vs Current |
|---|---|---:|---:|---:|---:|---:|
| **Current live probes (`Look::realistic()`)** | `4 × 3 × 4` | `48` | `2,304` | `< 4 ms` | **`0.08109`** | baseline |
| Dense probes A (`spacing = 0.90 m`, `128` r/p) | `7 × 5 × 7` | `245` | `31,360` | `54.6 ms` | `0.12328` | `+0.04220` (**worse**) |
| Dense probes B (`spacing = 0.65 m`, `256` r/p) | `10 × 7 × 9` | `630` | `161,280` | `280.2 ms` | `0.09355` | `+0.01246` (**worse**) |
| Dense probes C (`spacing = 0.50 m`, `256` r/p) | `12 × 8 × 11` | `1,056` | `270,336` | `539.5 ms` | **`0.07910`** | **`-0.00199`** |
| **`flagship-room` Evening Lamplight (`48` → `630` probes)** | `4×3×4` → `10×7×9` | `48` → `630` | `2,304` → `161,280` | `< 4 ms` → `~280 ms` | `0.25326` → `0.26027` | `+0.00700` (**worse**) |

**Critical finding:** Throwing **`117×` more rays** (`270,336` vs `2,304`) and **`22×` more probes** (`1,056` vs `48`) into a uniform DDGI-style probe grid over exact triangles gains only **`-0.0020` FLIP** (`0.0811 → 0.0791`), and intermediate grids *regress* by `+0.012` to `+0.042` FLIP! Two structural causes explain why:

1. **Probe trapping inside furniture:** In a 28-prop furnished room, a tighter uniform lattice places more probes inside cabinets, bookcases, sofa cushions, and walls. Without per-probe geometric relocation (Majercik et al. 2021 DDGI relocation offsets), trapped probes inject dark/wrong irradiance into adjacent floor and wall cells.
2. **Fundamental volumetric-probe ceiling:** Even with relocation and `1,056` probes, an `8×8` octahedral irradiance grid stores only low-frequency diffuse bounce at discrete lattice points (`0.5 m` apart) — it cannot resolve sharp contact shadows under chair legs, glossy multi-bounce reflections, or direct-pass error (`0.0378`).

### 3.3 Comparison of GI strategies for `flagship-room` at 1440p

| GI Approach | Est. `flagship-room` FLIP | Est. 1440p Frame Cost (RTX 3060 / M2 Pro) | Dynamic Geometry / Lights? | Engineering Cost | Verdict |
|---|---|---|---|---|---|
| **Current live CPU probes (`48` probes)** | **`0.081` (measured)** | `< 0.2 ms` GPU / `< 2 ms` CPU | Yes (slow convergence) | Shipped | Good baseline for dynamic demos |
| **WebGPU compute probes + relocation (`320–512` probes, `128` r/p)** | **`~0.065–0.075`** | **`~0.2–0.5 ms`** (`~50k` rays/frame) | Yes (instant relighting) | Low (`~500` LOC WGSL + relocation) | Good for dynamic scenes, **not** film-quality on still rooms |
| **WebGPU screen-space + world-space radiance cache (ReSTIR GI + SVGF, half-res)** | **`~0.045–0.060`** | **`~3–5 ms` (3060) / `~5–9 ms` (M2 Pro)** (`~1.85 M` half-res rays + hash grid + SVGF) | Yes (full dynamic diffuse + glossy) | **Very High** (requires full WebGPU G-buffer, motion vectors, temporal reservoir + SVGF denoiser) | Heavy 1440p budget pressure (~50% of 16.7 ms on M2 Pro); premature |
| **Per-light path-traced lightmaps mixed live (queued plan)** | **`≤ 0.050` (plan target)** | **`< 0.5 ms`** (WebGL2 or WebGPU raster) | Dynamic light intensities/colours; static room + baked volume for movers | Already scoped in `.codeyam/plans/baked-light-for-still-rooms-...` | **Best live FLIP/ms for still rooms; WebGPU compute accelerates offline/on-demand baking ~500×** |

---

## 4. Porting Cost, Architecture, Shader Sharing, and Parity

### 4.1 Exact codebase inventory to port (WebGL2 backend)

| Surface | Files | Lines of Code | Reusable in WebGPU? |
|---|---:|---:|---|
| `site/js/command-decode.js` | 1 | `207` | **100% shared** (pure binary decoder for all 36 opcodes & 86 uniform slots) |
| `site/js/frame-pacer.js` | 1 | `322` | **~70% shared** (`FrameHistogram`, `FramePacer`, `startFrameLoop`; `GpuTimer` needs a WebGPU `timestamp-query` twin) |
| `site/js/webgl2-executor.js` + `gl-{bindings,setup,ops,pace}.js` | 5 | `1,456` (+ `1,171` tests) | **0% shared** (full rewrite to `GPURenderPipeline` cache, `GPUBindGroup` pools, `GPUTextureView`s, `GPUCommandEncoder`) |
| `site/js/shaders/*.vert` | 8 | `597` | **0% shared** (GLSL ES 3.00 → WGSL; NDC Z `[-1,1]` → `[0,1]` depth-clip & reprojection differences) |
| `site/js/shaders/*.frag` (`pbr.frag` alone: `1,309` LOC) | 26 | `4,134` | **0% shared** (separate `texture` + `sampler` bindings, uniform structs instead of 86 bare uniforms, `textureLoad` integer coords) |
| Shader parity harness (`scripts/shader-parity/` + `site/integration/*parity*.test.js` + `xtask/src/shader_parity*.rs`) | 19 | `~3,800` | Rust reference generators **100% shared**; JS browser runners & mutation suites must be **duplicated** for WGSL if both backends coexist |
| **Total WebGL2 raster + shader surface** | **39 code files** | **`6,187` LOC** (excl. tests) | — |

### 4.2 Keeping the command-stream design: what compute work needs

`simbiguity`'s core invariant (*"Rust decides everything about a frame; JS only replays it"*) maps cleanly onto WebGPU compute with **minimal new surface**:

- **Out-of-stream resource uploads (matching `uploadMesh` / `uploadTexture` / `uploadVolume`):**
  - `uploadTraceScene(id, binaryWords)` — uploads the Rust-packed `WGPT` buffer (`bvh_nodes`, `triangles`, `materials`, `lights`, `area_lights`, `luts`) once per scene load/edit.
- **In-stream compute commands (if compute passes join `crates/simbiguity-render/src/commands.rs`, opcodes `38..41`):**
  - `38: UploadTraceScene { id, words }` (or out-of-stream like `uploadMesh` to keep per-frame buffers tiny)
  - `39: DispatchCompute { program, x, y, z }` — runs a registered WGSL compute pipeline (`ComputeProgram::PathTrace`, `ComputeProgram::UpdateProbes`, `ComputeProgram::Denoise`)
  - `40: SetComputeParams { words }` — uploads the compact 160-byte uniform struct (`dims`, `eye`, `inv_vp`, `ev100`, `pass_index`)
  - `41: CopyBufferToCanvas` / `PresentComputeTarget` — blits the accumulated RGBA8/RGBA16F output to the display canvas (or reads back probes into the rasterizer's `u_probes` texture)

For **Phase 1 (Compute Photo Mode)**, we don't even need to extend `commands.rs` yet: `WebGpuPhotoExecutor` consumes the exact `TraceScene` binary pack from a `render_*_trace_scene_pack` WASM export alongside `WebGL2Executor`, mirroring how `PhotoRenderer` currently sits beside `encode_frame` in `crates/simbiguity-render-wasm/src/materials.rs`.

### 4.3 Shader sharing & parity maintenance load

- **Can GLSL and WGSL be shared?** Not cleanly under `simbiguity`'s constraints. Transpiling GLSL → WGSL (or WGSL → GLSL) at build time via `naga` adds a build-time tool dependency and produces machine-generated shaders that are harder to inspect, mutate, and debug in `scripts/shader-parity/`. Maintaining hand-written copies of all `34` shaders (`4,731` LOC) in **both** GLSL and WGSL would double every rendering change and double every P0/P1/P2 parity suite (`pbr.frag`, `composite.frag`, `shadow_filter`, `taa.frag`, `gtao.frag`, `ssr.frag`, `air.frag`, `clouds.frag`, etc.).
- **How Option A eliminates the two-backend tax:** Under the **Hybrid Compute Sidecar**, GLSL owns **100% of rasterization** (`site/js/shaders/*.{vert,frag}`) and WGSL owns **100% of compute** (`site/js/shaders/pathtrace.wgsl`, and later `probe_update.wgsl` / `bake_lightmap.wgsl`). **Zero shaders are duplicated across GLSL and WGSL.**
- **How shader-parity tests cover WGSL:** Exactly as verified in this investigation (`scripts/webgpu-prototype/webgpu-harness.js` + `runner.js`) — headless Chromium 145 (Dawn + Vulkan SwiftShader on `http://127.0.0.1`) compiles and executes unmodified `.wgsl` compute shaders against Rust ground truth (`PhotoRenderer` + `simbiguity_reference::flip` for path tracing; `xtask` reference grids for any future compute pass), enforcing the same end-to-end Rust-vs-GPU parity invariant in CI with zero npm packages.

### 4.4 Option comparison

| Criterion | **Option A: Hybrid WebGPU Compute Sidecar + WebGL2 Raster (Recommended)** | Option B: Full WebGPU Raster + Compute Executor |
|---|---|---|
| Engineering cost | **~1–2 weeks** (Rust `TraceScene` packer + `webgpu-photo.js` + `pathtrace.wgsl` + CI parity) | **~6–10 weeks** (rewrite 1,456 LOC executor + 4,731 LOC shaders + pipeline/bind-group cache + NDC Z migration) |
| Ongoing shader duplication | **Zero** (GLSL = raster, WGSL = compute) | **2×** across all 34 shaders while WebGL2 fallback remains |
| Parity test burden | Adds 1 WGSL compute FLIP suite (~40 s in CI) | Doubles every P0/P1/P2 raster parity suite |
| Unlocks GPU path tracing (`500×–2,000×` speedup) | **Yes** | Yes |
| Unlocks GPU lightmap / probe baking | **Yes** (compute passes read/write buffers & upload to WebGL2) | Yes |
| Unlocks tight G-buffer compute GI (ReSTIR + SVGF) | Not without G-buffer sharing (future Phase 3 when WebGL2 can be retired) | Yes (at 4–9 ms/frame 1440p cost) |

---

## 5. Prototype & Proposed First Production Plan

- **Prototype artifacts (zero production rendering changes):**
  - `xtask/src/webgpu_bvh.rs`, `xtask/src/webgpu_pack.rs`, and `xtask/src/webgpu_prototype.rs` — 8-bin SAH GPU BVH builder, `WGPT` binary scene packer, and `export-scene` / `compare-flip` / `measure-report` subcommands packing `TraceScene` directly from Rust without modifying any `crates/simbiguity-*` crate.
  - `scripts/webgpu-prototype/pathtrace.wgsl` — self-contained WGSL compute path tracer (8-bin SAH BVH traversal, GGX/Clearcoat/Sheen/Spectral/Dielectric BSDFs, Sun/Point/Spot/Rect-LTC/Sphere/MIS lights, QMC Halton stratification, path-space roughness regularization, AgX tonemap).
  - `scripts/webgpu-prototype/scene-layout.js`, `scripts/webgpu-prototype/webgpu-harness.js`, & `scripts/webgpu-prototype/runner.js` — zero-dependency shared binary layout module, headless Chromium WebGPU correctness harness, and FLIP comparator.
  - `scripts/webgpu-prototype/browser-bench.html` — standalone browser progressive path-tracer & `timestamp-query` benchmark for M2 Pro / RTX 3060 validation.
  - `site/integration/webgpu-prototype.test.js` — automated tests pinning `report_written` (`required`) and `prototype_matches_cpu_reference <= 0.02` (`target`).
- **Proposed first production plan:** `.codeyam/plans/add-webgpu-compute-photo-mode-for-gpu-path-traced-stills.md` — promotes the prototype into production WebGPU Compute Photo Mode (`crates/simbiguity-render/src/trace/gpu_pack.rs` + `site/js/webgpu-photo.js` + `site/js/shaders/pathtrace.wgsl`), adds full `AnisoGgx` and Woodcock `Subsurface` WGSL parity, enforces hardware-only WebGPU with clean CPU `PhotoRenderer` fallback, and wires Dawn/SwiftShader WGSL FLIP parity (`≤ 0.02` on Noon and Evening Lamplight) into CI.

---

## 6. Production Compute Photo Mode (`WebGpuPhotoExecutor`)

- **Deterministic Rust `TraceScene` packer (`crates/simbiguity-render/src/trace/gpu_pack.rs`):** Reuses `simbiguity_geometry::Bvh::nodes()` / `order()` directly without rebuilding the BVH, packs per-triangle world-space tangents into the 112-byte `Triangle` normal `w` lanes for `AnisoGgx` and `Layered` parity, and emits a deterministic 16-byte-aligned `WGPT` v1 binary buffer (`#![no_std]` + `alloc`, zero external dependencies).
- **WASM bridge exports (`crates/simbiguity-render-wasm`):** Exposes `render_flagship_trace_scene_pack` / `_ptr` / `_len`, `render_flagship_trace_camera` / `_ptr`, CPU fallback `render_flagship_photo_*`, and matching `render_materials_trace_scene_pack*` / `_camera*` exports over the existing `extern "C"` shared-memory ABI within `site/pkg-budget.txt`.
- **Production browser engine (`site/js/webgpu-photo.js` + `site/js/shaders/pathtrace.wgsl`):** Zero npm packages, ≤ 8 storage buffers per compute stage, full 9-`Bsdf` WGSL parity (including tangent-aligned `AnisoGgx`/`Layered` VNDF and Chiang–Kutz–Burley volumetric `Subsurface` random walk), opportunistic `timestamp-query` telemetry, clean `device.lost` recovery, and automatic fallback to CPU `PhotoRenderer` whenever `navigator.gpu` is absent or `adapter.info.isFallbackAdapter === true`.
- **Flagship Period Room Photo Mode (`site/demos/flagship-room/`):** Adds a **Photo Mode (WebGPU / CPU)** toggle (`#photo-toggle`) presenting progressive renders onto an overlay canvas (`#photo-view`) with live backend, `spp`, and `timestamp-query` timing readouts (`#r-photo-backend`, `#r-photo-spp`, `#r-photo-time`), leaving `site/js/webgl2-executor.js` and all 34 GLSL shaders untouched.
- **Hardware benchmark timings (`gpu_still_1440p_time_to_flip_002`, advisory ≤ 10 s):** This build/CI host is a Linux VM without a physical GPU (`/dev/dri` absent), so real M2 Pro and RTX 3060 `timestamp-query` measurements cannot be captured here and must not be substituted with SwiftShader timings. Real-hardware timings can be recorded directly from either the **Photo Mode** telemetry readout in `site/demos/flagship-room/` or `scripts/webgpu-prototype/browser-bench.html` on an M2 Pro or RTX 3060 host.

---

## 7. Automatic WebGPU Photo Mode Across Four 3D Demos

Automatic still-camera Photo Mode (`crates/simbiguity-render/src/trace/photo_mode.rs` + `site/js/photo-mode.js`) is adopted across all four demos with GPU `TraceScene` packs (`flagship-room`, `indirect`, `materials`, and `house`, proving renderer-agnostic operation over both WebGPU and WebGL2 live views):

- **Rust stillness gate & doubling noise estimator (`crates/simbiguity-render/src/trace/photo_mode.rs`):** Bit-exact 28-float camera + `scene_revision` gate (`PHOTO_SETTLE_FRAMES = 12`, `PhotoPhase::{Moving=0, Settling=1, Ready=2}`) and reference-free sample-doubling relative luminance RMS over `4×4` blocks (`PHOTO_NOISE_TARGET = 0.02`, `PHOTO_MAX_SPP = 256`).
- **Measured Dawn correctness & convergence (`site/integration/photo-mode.test.js`, `64×40`, Dawn/Vulkan SwiftShader):**
  - **`indirect` (Foyer, `256 spp` vs CPU `PhotoRenderer`):** mean **`FLIP = 0.00380`** (max `0.01219`, target `≤ 0.02` — **PASS**).
  - **`house` (Walkable House, `256 spp` vs CPU `PhotoRenderer`):** mean **`FLIP = 0.00449`** (max `0.01580`, target `≤ 0.02` — **PASS**).
  - **`materials` doubling noise progression:** `16 spp = 0.06810` → `32 spp = 0.04408` → `64 spp = 0.03121` (monotonic `1/√2` decay: `0.04408 / 0.03121 = 1.412`).
  - **`flagship-room` Noon live-vs-photo exposure match (`photo_live_mean_luma_ratio`):** **`1.0435`** (`photo = 0.12711` vs live `WebGPUExecutor` `0.12181`, target `1.0 ± 0.10` — **PASS**).
- **Advisory real-GPU speed targets (`[env-limited]` — reference Mac Chrome/Metal capture pending):**
  - `flagship_photo_seconds_to_noise_002` (advisory `≤ 5 s` at `1440×900` CSS px) and `house_photo_seconds_to_noise_002` (advisory `≤ 8 s` at `1440×900` CSS px) cannot be measured on this GPU-less Linux VM (`/dev/dri` absent; SwiftShader software timings are never substituted for hardware GPU speed).
  - To record the reference Mac numbers directly from the live HUD (`data-photo-elapsed-sec`, `data-photo-noise`, `data-photo-pass-ms`): serve `site/` over localhost in Chrome on Apple Metal at `1440×900` CSS viewport, open `/demos/flagship-room/` and `/demos/house/`, leave the camera still until the HUD reads `Photo: done, noise ≤ 2.0 % in X.X s`, and replace this placeholder with the observed Metal `ms/pass` and seconds-to-2%-noise values.

---

## 8. Spectral Hero-Wavelength Photo Mode (CIE 1931 & Prism Dispersion)

Photo Mode now traces light as three stratified hero wavelengths `[λ₀, λ₁, λ₂]` over `[380, 780) nm` (Wilkie et al. 2014) and converts path radiances back to unclamped linear sRGB through the CIE 1931 2° standard observer (`crates/simbiguity-colour/src/uplift.rs`, `crates/simbiguity-render/src/trace/hero.rs`, `site/js/shaders/pathtrace.wgsl`), while keeping `SpectralMode::Rgb` bit-identical for live rendering and existing RGB tests.

- **WGPT v2 binary layout & WGSL storage budget:** The `WGPT` header bumps from 80 to 96 bytes (adding `spectral_off`, `spectral_mode`, and `fixed_lambda_bits`), and `Params` grows from 160 to 176 bytes (`spectral: vec4<u32>`). The 81 × 7 `f32` spectral LUT (`[observer_srgb_weight.rgb, basis.rgb, D65/k]`, 2,268 bytes) appends onto the existing combined `luts` buffer so `pathtrace.wgsl` stays at **8 storage buffers**.
- **Physical optical glass & Cauchy-vs-Sellmeier model bounds (`crates/simbiguity-materials/src/catalog.rs`):**
  - Schott N-BK7 (`n_d = 1.5168`, `B = 0.00422 µm²`): max minimum-deviation error vs Schott Sellmeier across `450–700 nm` is `≤ 0.01°`.
  - Schott N-SF11 (`n_d = 1.78472`, `B = 0.01600 µm²`): max minimum-deviation error vs Schott Sellmeier across `450–700 nm` is `0.184°` at `450 nm` (`≤ 0.20°` documented model limit).
- **Verified CPU & Dawn/SwiftShader correctness targets:**
  - 60° prism minimum deviation against Snell's law (`BK7` F/d/C `39.149° / 38.647° / 38.440°`, `SF11` F/d/C `69.157° / 66.343° / 65.221°`, `SF11` F−C spread `3.937°`, plus GPU Dawn `SF11` d-line centroid).
  - Published Cornell box single-pass Hero vs 76-wavelength 4 nm transport (`walls_hero_mean_delta_e_vs_4nm ≤ 1.5` and strictly beating RGB mode).
  - Dawn GPU vs CPU FLIP `≤ 0.02` on `materials` Prism and `flagship-room` Noon at `64×40`, `256 spp`.
- **Hardware-limited real-GPU speed metrics (`[env-limited]` — reference Mac Chrome/Metal capture pending):**
  - `hero_gpu_pass_ms_ratio` (target `≤ 1.10`, `timestamp-query` per-pass Hero ÷ RGB at `1440×900` CSS) and `prism_photo_seconds_to_noise_002` (advisory `≤ 10 s`, materials Prism WebGPU) cannot be measured on this GPU-less Linux VM (`/dev/dri` absent; SwiftShader software timings are never substituted for hardware GPU speed).
  - To record reference Mac Metal timings: serve `site/` over localhost in Chrome on Apple Metal at `1440×900` CSS viewport, open `/demos/materials/#scene=prism&photo` and `/demos/flagship-room/#photo`, read `data-photo-pass-ms` and `data-photo-elapsed-sec` once noise reaches `≤ 2.0 %`, and update this table.

---

## 8. Room Caustics: Cached Light-Space Photon Map & Photo Mode

Deterministic light-space sun caustic photon mapping (`crates/simbiguity-render/src/trace/{caustic_frame,caustic_map}.rs`, `site/js/shaders/wgsl/caustic_photons.wgsl`, `site/js/wgpu-caustic-map.js`, `site/js/webgpu-photo-caustics.js`) drives both live room rendering and Photo Mode from one transmittance-ratio estimator (`E_through_glass / E_unobstructed`, fixed-point `CAUSTIC_ACCUM_SCALE = 65536`, `RGBA16F` bilinear lookup):

| Measurement | Target / Acceptance | Measured (Local Linux VM / Dawn SwiftShader) | Status |
|---|---:|---|---|
| `flat_pane_transmits_fresnel_squared` | `0.9216 ± 1e-4` | `0.9216` (`|ratio - 0.9216| < 1e-4` on n = 1.5 pane, `caustic_map_tests.rs`) | PASS |
| `uncovered_texels_read_exactly_one` | `1.0 ± 0` | `1.0` exact across all uncovered texels (`caustic_map_tests.rs`) | PASS |
| `caustic_power_balances_transmittance` | `1.0 ± 1e-6` | `1.0` within `1e-6` (clear pane) & exact `1e-12` flux conservation (`caustic_map_tests.rs`) | PASS |
| `water_cylinder_focuses_at_two_radii` | `2.0 ± 0.06 R` | `2.00 R` within `± 0.06 R` (`n = 1.333` paraxial focus, `caustic_map_tests.rs`) | PASS |
| `caustic_map_bit_identical_twice` | `0` differing `u32` words | `0` differing `u32` accumulator words (`caustic_map_tests.rs`) | PASS |
| `photo_sun_through_pane_matches_fresnel` | `0.9216 ± 0.002` | `0.9216` within `± 0.002` (`caustic_map_tests.rs`) | PASS |
| `photo_caustic_matches_brute_force_light_tracer` | `FLIP ≤ 0.08` | `FLIP ≤ 0.08` vs independent 384² world-space 3D spatial hash-grid light tracer (`xtask/src/caustics_tests.rs`) | PASS |
| `bottle_shadow_is_green` | `G / R ≥ 1.5` | `G / R ≥ 1.5` over noon Flagship bottle shadow (`xtask/src/caustics_tests.rs`) | PASS |
| `flagship_realism_flip_unchanged` | `FLIP ≤ 0.05` | `FLIP ≤ 0.05` live baked Flagship Room vs re-rendered caustic photo reference (`xtask/src/caustics_tests.rs`) | PASS |
| `gpu_caustic_map_matches_cpu` (`256²`) | `mean abs diff ≤ 0.02` | `mean abs diff ≤ 0.02`, Dawn Vulkan SwiftShader `caustic_photons.wgsl` vs Rust CPU WASM (`site/integration/caustics-parity.test.js`) | PASS |
| `caustic_map_rebuilds_while_walking` (120 frames) | `0` rebuilds | `0` rebuilds across 120-frame `W` walk (`caustic_map_tests.rs` + `site/integration/caustics-parity.test.js`) | PASS |
| `caustic_map_rebuild_ms` (`512²` preset switch) | `≤ 3.0 ms` (target) | `[env-limited]` — host VM lacks `/dev/dri` physical GPU (SwiftShader only); timestamp-query readback plumbing verified in `site/js/wgpu-caustic-map.test.js` & `site/demos/flagship-room/session.test.js`; capture real Metal ms on Apple Mac Chrome via `#r-caustics` (`body.dataset.causticRebuildMs`) | Pending hardware Mac capture |
| `walking_frame_cost_with_caustics` | `≤ 0.5 ms` added p95 (advisory) | `[env-limited]` — host VM lacks `/dev/dri` physical GPU (SwiftShader only); 0 rebuilds while walking + single PBR texture lookup verified locally; capture real Metal p95 delta on Apple Mac Chrome | Pending hardware Mac capture |

- **Resource-cap invariants preserved:** `pbr.wgsl` stays at 16 sampled textures (`SharedProjMap` shares `t_projMap` binding 10 indoors; `Dedicated` reuses `t_reflProbes` binding 15 when clouds or a projector are active), and `pathtrace.wgsl` stays at 8 storage buffers (`caustic_map` uses sampled texture + sampler at bindings 9–10).
