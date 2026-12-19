# Shader Parity Investigation Report

- **Commit:** `10ed9d17`
- **Rust toolchain:** `rustc 1.99.0 (b940084d7 2026-09-28)`
- **Node:** `v24.13.0`
- **Headless browser:** Google Chrome for Testing `145.0.7632.6` (Playwright `chromium-1208`)
- **WebGL2 backend:** `WebGL 2.0 (OpenGL ES 3.0 Chromium)` on `ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero) (0x0000C0DE)), SwiftShader driver)`

## Executive Summary

Headless Chromium with SwiftShader WebGL2 can compile and execute the **actual, unmodified `site/js/shaders/pbr.frag`** (paired with `site/js/shaders/mesh.vert`), render a fixed 64×64 tilted-edge shadow scene into an `RGBA32F` framebuffer (`EXT_color_buffer_float`), read back exact 32-bit floats via `gl.readPixels`, and compare the extracted shadow visibility directly against `crates/simbiguity-render/src/shadow_filter.rs::filter_lit_fraction` in **~1–3 seconds total**.

Measured agreement across all 16 TAA frames (`0..=15`) × 2,304 interior pixels (36,864 pixel evaluations) on unmodified `pbr.frag` is **`2.19 × 10⁻⁴` max error** (`0.000` on an all-shadowed interior; **`5.87 × 10⁻⁵`** on active near-hard sun penumbra pixels). Every deliberately broken shader mutation tested (nearest-texel sampling, averaging depths before comparing, lowering `MIN_FILTER_TEXELS`, flipping the rotation matrix sign, freezing `u_shadowFrame`, shifting a `POISSON_12` tap) produces **`7.09 × 10⁻²` to `3.82 × 10⁻¹`** error — **320× to 6,500× larger** than the true precision residual — giving a clean, unambiguous `1e-3` tolerance for `RGBA32F` readback.

The same Rust-vs-GLSL parity gap exists across **18 shader files mirroring 17 Rust modules** in `crates/simbiguity-render` (plus `simbiguity-plants` and `simbiguity-sky`). Currently, **zero** shaders are executed against their Rust mirrors in any test; the sole existing cross-check (`brdf.rs::tests::shader_matches_rust_brdf`) only greps `pbr.frag` for 10 function signatures and re-runs the Rust formula in `f32`.

---

## 1. Can the headless test browser run the shader?

**Yes.** Launching Playwright's headless Chromium with `--use-gl=angle --use-angle=swiftshader --enable-unsafe-swiftshader --ignore-gpu-blocklist` yields a full WebGL 2.0 context with floating-point render targets:

| Capability / Timing | Measured Value |
| --- | --- |
| `GL_VERSION` | `WebGL 2.0 (OpenGL ES 3.0 Chromium)` |
| `UNMASKED_RENDERER_WEBGL` | `ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)), SwiftShader driver)` |
| `MAX_TEXTURE_IMAGE_UNITS` | `32` (well above the 14 samplers used by `pbr.frag`) |
| `EXT_color_buffer_float` / `EXT_color_buffer_half_float` | `true` / `true` |
| `RGBA32F` / `RGBA16F` / `RGBA8` FBO completeness | All `FRAMEBUFFER_COMPLETE` |
| Browser launch (`chromium.launch`) | `104.8 ms` |
| Page + WebGL2 context creation | `95.9 ms` + `27.0 ms` |
| Compile & link `mesh.vert + pbr.frag` (1,297 lines) | `44.3 ms` (cold `69.6 ms`) |
| Compile & link `fullscreen.vert + air.frag` / `instanced.vert + motes.frag` | `13.9 ms` / `12.1 ms` |
| 19 × (64×64 `R32F` shadow upload + draw + `RGBA32F` `readPixels`) | `1,692.2 ms` (`~89 ms` / draw) |
| Browser teardown (`browser.close`) | `53.1 ms` |
| **Total wall-clock time (all 16 TAA frames + baseline + dark + sun)** | **`2.86 s`** (~`1.0 s` for a 4-draw check) |

### Fixed scene design (zero shader edits)

To compare `pbr.frag` unmodified against `shadow_filter::filter_lit_fraction`:

1. Draw a flat horizontal quad in the XZ plane at `y = -4.0` spanning `z ∈ [0, 64]`, `x ∈ [-64, 0]` with normal `n = (0, 1, 0)` and an orthographic `u_viewProj` + identical `u_shadowMat[0]` mapping `z → +u` and `-x → +v`.
2. Place one overhead directional sun light (`kind = 0`, `lp = (0, 1, 0)`, intensity `1.0` lux, shadow slot `0`), with `u_ambient = 0`, `u_emissive = 0`, `u_linearOut = 1`, `u_gi = 0`, `u_probeCounts.w = 0`, `u_skySh6.w = 0`, `u_uvScale = (1, 1, 0, 0)`.
3. With `texel = 1.0`, `pbr.frag` computes `nOff = 1.5`, `dr = -(-4.0 + 1.5) = 2.5`, `bias = 0.5`, so `refDist = dr - bias = 2.0` identically across the quad. Because `ray = (0, -1, 0)` gives tangent basis `ta = (0, 0, 1)` (`+u`) and `tb = (-1, 0, 0)` (`+v`), `offN = 0` for every tap, and pixel `(px, py)` evaluates `shadow_factor` at `uv = ((px + 0.5)/64, (py + 0.5)/64)` with `gl_FragCoord.xy = (px + 0.5, py + 0.5)`.
4. Upload the 64×64 `R32F` (`NEAREST`) shadow map from `shadow_filter.rs::tests::tilted_edge_map(64, 30°)` (blocker depth `1.0` on one side of the 30° line, `1.0e30` on the other) into layer `0` of `u_shadowMaps`. With `gap = dr - 1.0 = 1.5`, setting `lightSize = radius_texels / 1.5` drives `penumbra_width = radius_texels` exactly.
5. Render once with an all-`FAR` shadow map (`unshadowed`) and divide each shadowed pixel by `unshadowed[i]`, recovering exact `shadowVis ∈ [0, 1]` directly from `pbr.frag::main()`.

### Clarification on `air.frag` and `motes.frag`

Inspection of `dae38acd` and current `site/js/shaders/air.frag` and `site/js/shaders/motes.frag` confirms that **neither `air.frag` nor `motes.frag` implements the 12-tap bilinear PCF filter** from `shadow_filter.rs`. In `dae38acd`, both files were updated only to add 3-cascade quadrant lookup (`u_shadowCascadeMat1/2`, `u_shadowCascadeSplits`) ahead of their existing single-tap nearest comparison (`stored(s, kind, x, lp) < dr - 2.0 * texel ? 0.0 : 1.0`). Both compile cleanly in SwiftShader (`13.9 ms` and `12.1 ms`) and can be parity-checked against `shadow_cascades.rs`, `media.rs`, and `motes.rs` with the same harness.

---

## 2. Measured tolerances and broken-shader sensitivity

### Baseline agreement: unmodified `pbr.frag` vs `shadow_filter.rs` (`f64`)

Measured over the 48×48 interior (`margin = 8` texels from the 64×64 shadow-map border, `2,304` pixels per frame):

| Case | Target format | Pixels checked | Max abs error | Mean abs error |
| --- | --- | ---: | ---: | ---: |
| `soft (radius = 5.0, frame = 0)` | `RGBA32F` | 2,304 | `1.50 × 10⁻⁴` | `7.36 × 10⁻⁶` |
| `soft (radius = 5.0, frame = 7)` | `RGBA32F` | 2,304 | `1.68 × 10⁻⁴` | `4.42 × 10⁻⁶` |
| **Worst across all 16 TAA frames (`frame = 0..=15`)** | `RGBA32F` | 36,864 | **`2.19 × 10⁻⁴`** (frame 14, `(50, 46)`) | `~5 × 10⁻⁶` |
| `allDark (depth = 1.0, radius = 5.0)` | `RGBA32F` | 2,304 | **`0.00`** (`2.15 × 10⁻⁸` full grid) | `0.00` |
| `sun (lightSize = 0.00465 → floor 1.5, found > 0)` | `RGBA32F` | active penumbra | **`5.87 × 10⁻⁵`** | `< 1 × 10⁻⁵` |
| `soft (radius = 5.0, frame = 0)` | `RGBA16F` | 2,304 | `3.15 × 10⁻⁴` | `1.97 × 10⁻⁵` |
| `soft (radius = 5.0, frame = 0)` | `RGBA8` | 2,304 | `2.96 × 10⁻³` | `2.64 × 10⁻⁴` |

#### Sources of the `2.19 × 10⁻⁴` residual

Evaluating `shadow_rotation_angle` in `f32` vs `f64` accounts for the residual: at pixel `(50, 46)` on frame 14, `fract(52.9829189 * fract(dot(...)))` shifts the rotation angle by `1.83 × 10⁻⁴ rad` (`a64 = 2.993759`, `a32 = 2.993576`). Rotating a 5-texel Poisson tap by `1.83 × 10⁻⁴ rad` displaces it by `~0.0009` texel, moving its bilinear weight by `~7.5 × 10⁻⁵` per edge-straddling tap; SwiftShader's `f32` `sin`/`cos` and vertex-attribute interpolation of `v_world` account for the remaining `~1.5 × 10⁻⁴`.

#### Two genuine boundary behaviours uncovered by the probe

1. **Shadow-map UV border step (`uv ∈ [0, 1]`):** Outside the 8-texel interior margin, a tap within `10⁻⁴ rad` of `uv = 1.0` can cross the out-of-bounds early-out (`uv > 1.0 → 1.0`) in `f64` while remaining inside (`0.0`) in `f32`. On frame 3 pixel `(62, 17)`, `e_f64 = 0.0833 (1/12)` while `e_f32 = 5.4 × 10⁻⁹`. Restricting the parity grid to an interior margin (`>= ceil(radius) + 2` texels) avoids this discontinuous border step cleanly without weakening filter coverage.
2. **PCSS blocker-search early-out vs 2×2 bilinear stencil (`hard` sun case):** `pbr.frag` precedes the PCF loop with a 12-tap nearest-texel blocker search (`stored_2d`) at `search = clamp(size * 4.0, 1.5, 24.0)` and returns `1.0` early when `found == 0.0`. For a near-hard sun (`lightSize = 0.00465`), `search == minRadius == 1.5`, so along the outer 0.5-texel fringe of the edge (53 pixels in the 64×64 grid) all 12 nearest-texel search taps miss the blocker (`visGpu = 1.0`), whereas `shadow_filter::filter_lit_fraction` has no blocker-search early-out and runs `compare_bilinear` whose 2×2 stencil reaches 0.5 texel further (`visCpu = 0.87–0.99`, `maxErr = 0.129`). On pixels where `found > 0`, `pbr.frag` matches `filter_lit_fraction` to **`5.87 × 10⁻⁵`**. (For `lightSize = 0.6`, `search = 2.4 > 1.5` covers most of the stencil, reducing the all-pixel floor discrepancy to `8.41 × 10⁻³`.)

### Deliberately broken shader detection

Every mutation below was applied **in memory only** to `site/js/shaders/pbr.frag` and measured over the same 48×48 interior with `RGBA32F` readback:

| Shader variant | `soft (r=5, f=0)` max err | `soft (r=5, f=7)` max err | `sun (r→1.5, found>0)` max err | Detected at `1e-3` tol? | Signal / baseline |
| --- | ---: | ---: | ---: | --- | ---: |
| **`baseline` (unmodified `pbr.frag`)** | **`1.50 × 10⁻⁴`** | **`1.68 × 10⁻⁴`** | **`5.87 × 10⁻⁵`** | PASS (all 16 frames `<= 2.19e-4`) | `1×` |
| `broken_nearest` (nearest-texel instead of bilinear) | **`9.84 × 10⁻²`** | **`8.97 × 10⁻²`** | **`1.32 × 10⁻¹`** | **FAIL** | **450×–2,240×** |
| `broken_avg_depth` (average raw depths before `< refDist`) | **`2.30 × 10⁻¹`** | **`2.71 × 10⁻¹`** | **`3.82 × 10⁻¹`** | **FAIL** | **1,050×–6,500×** |
| `broken_floor_05` (`MIN_FILTER_TEXELS = 0.5`) | `1.50 × 10⁻⁴` | `1.68 × 10⁻⁴` | **`2.70 × 10⁻¹`** | **FAIL** | **4,600×** |
| `broken_floor_10` (`MIN_FILTER_TEXELS = 1.0`) | `1.50 × 10⁻⁴` | `1.68 × 10⁻⁴` | **`1.01 × 10⁻¹`** | **FAIL** | **1,720×** |
| `broken_rot_sign` (transposed `mat2` rotation) | **`1.58 × 10⁻¹`** | **`1.58 × 10⁻¹`** | **`7.09 × 10⁻²`** | **FAIL** | **720×–1,200×** |
| `broken_frozen_frame` (`mod(u_shadowFrame, 16.0)` → `0.0`) | `1.50 × 10⁻⁴` | **`1.60 × 10⁻¹`** | `5.87 × 10⁻⁵` | **FAIL** | **950×** |
| `broken_poisson_tap` (1 shifted tap in `POISSON_12`) | **`8.34 × 10⁻²`** | **`8.34 × 10⁻²`** | **`7.89 × 10⁻²`** | **FAIL** | **550×–1,340×** |

### Recommended tolerances

- **`RGBA32F` readback (recommended):** **`1e-3`** max absolute error on the interior (`margin = 8`). Gives `4.5×` headroom over the 16-frame SwiftShader worst case (`2.19 × 10⁻⁴`) and sits **`70×` to `380×` below** every broken-shader failure mode.
- **`RGBA8` fallback (if `EXT_color_buffer_float` were absent):** **`1e-2`** (`3.4×` headroom over `2.96 × 10⁻³`, still `7×–38×` below every broken filter).

---

## 3. Alternatives and cost comparison

| Option | How it works | Implementation cost | Runtime & CI cost | Catches real GLSL bugs? | Tradeoffs & verdict |
| --- | --- | --- | --- | --- | --- |
| **A. Headless Chromium + SwiftShader running unmodified shaders against Rust `xtask` reference (Recommended)** | `xtask` computes ground truth directly from `simbiguity_render::shadow_filter` (no third JS copy); Node + Playwright (or raw CDP against preinstalled Chrome on `ubuntu-latest`) renders unmodified `pbr.frag` into `RGBA32F` and checks error `<= 1e-3`. | **1–2 days** (shared WebGL2 runner + `xtask` reference subcommand + CI Chrome wiring). | **`~1–3 s`** per suite; zero Rust crate dependencies. On GitHub Actions `ubuntu-latest`, Chromium is already available via Playwright or `/usr/bin/google-chrome` (~150 MB if cached via Playwright). | **Yes — full end-to-end**, including GLSL syntax, sampler/uniform wiring, `gl_FragCoord`, `R32F` `texelFetch`, `u_shadowFrame`, and `main()`. | **Best choice.** Scales cleanly to `brdf.rs`, `tonemap.rs`, `vision.rs`, `taa.rs`, `probes.rs`, etc. Only caveat: CI currently has no `npm install` step, so the follow-up plan adds either a lightweight CDP driver for `ubuntu-latest`'s preinstalled Chrome or a cached Playwright install. |
| **B. Isolated GLSL function harness in SwiftShader** | Regex-extracts `compare_bilinear_2d` / `shadow_factor` from `pbr.frag` into a minimal fullscreen shader and runs it in SwiftShader. | **~1 day**. | **`~1 s`**; same browser dependency as Option A. | **Partial:** tests helper math in isolation (avoids PCSS early-out) but misses `main()` wiring, uniform layouts, and `u_shadowMat` transforms. | Useful only as a secondary escape hatch for helpers that cannot be isolated through uniforms; brittle to GLSL refactors. |
| **C. Single-source code generation (Rust → GLSL or shared spec → both)** | Generate `shadow_filter.rs` and the GLSL snippet from a shared AST/macro or `rust-gpu` + `naga`. | **High (1–2+ weeks)** for a bespoke DSL; `rust-gpu` requires nightly toolchains and breaks `simbiguity`'s zero-dependency stable-Rust invariant. | Fast build-time generation, no browser needed. | **By construction for pure math only** — still cannot verify texture sampling, `sampler2DArray` layout, `gl_FragCoord`, or WebGL2 driver quirks. | Worth considering selectively for **shared constant tables** (`POISSON_12`, `AGX_INSET`, `OFFSETS`/`WIDTHS`), not full shader logic. |
| **D. CPU-side GLSL validation / mock WebGL (`glslangValidator`, `naga`, `headless-gl`, string grep)** | Parse/type-check shaders on CPU or grep for function names (current `brdf.rs::shader_matches_rust_brdf`). | **0.5 day**. | **`< 0.5 s`**, no browser. | **No.** `headless-gl` supports only WebGL 1.0 (no `#version 300 es`, `sampler2DArray`, `texelFetch`, `R32F`); `naga`/`glslangValidator` do not execute fragment shaders; string grep misses every logic bug. | Insufficient on its own; only catches syntax/budget errors (like `site/js/shader-limits.test.js`). |
- **WebGPU WGSL Parity:** Ensure every WGSL port (like `site/js/shaders/wgsl/pbr.wgsl`) is cross-checked against the same Rust models as its GLSL twin, verifying identical outputs on WebGPU.

---

## 4. Does the same parity gap exist elsewhere?

**Resolved — all 21 mirrored GLSL shaders now have live WebGL2 runtime parity tests.** The original audit of all 34 shader files in `site/js/shaders/` identified 18 mirrored shader groups (21 distinct GLSL files) explicitly porting logic from 17 Rust modules in `crates/simbiguity-render/src/` (plus `simbiguity-sky` and `simbiguity-plants`). Every P0, P1, and P2 shader is now compiled and executed unmodified in headless Chromium SwiftShader WebGL2 against exact `f64` Rust reference payloads emitted by `xtask shader-parity-ref` (`shadow-filter`, `shadow-cascades`, `pbr`, `composite`, `p1`, `p2`), with in-memory GLSL fault-injection mutations proving every check catches real shader bugs.

| Priority | Shader file (lines) | Rust CPU mirror(s) | Mirrored functions / formulas | Current parity check |
| --- | --- | --- | --- | --- |
| **P0** | `site/js/shaders/pbr.frag` (1,297) | `shadow_filter.rs`, `shadow.rs`, `shadow_cascades.rs` | `compare_bilinear_2d`, `compare_bilinear_cube`, `POISSON_12`, `MIN_FILTER_TEXELS`, `shadow_rotation_angle`, `slope_of`, `penumbra_width`, 3-cascade split & blend | **Live WebGL2** (`site/integration/shadow-parity.test.js`, `<= 1e-3`, 6 mutations) |
| **P0** | `site/js/shaders/pbr.frag` (1,297) | `brdf.rs`, `brdf_layers.rs`, `brdf_fresnel.rs` | `ggx_d`, `visibility`, `schlick_f`, `clearcoat_lobe`, `charlie_d`, `neubelt_v`, `sheen_albedo_approx`, `aniso_alphas`, `ggx_d_aniso`, `smith_v_aniso`, `sample_ess_lut`, `multiscatter_scale`, `sphere_light_form_factor`, `sample_fresnel_lut`, `diffuse_transmission`, `brdf_in_frame` | **Live WebGL2** (`site/integration/p0-shader-parity.test.js`, 22 mutations; grep-only check removed) |
| **P0** | `site/js/shaders/pbr.frag` (1,297) | `ltc.rs`, `probes.rs`, `probes/octahedral.rs`, `probes/lookup.rs`, `ibl.rs`, `photometry.rs`, `projector.rs`, `screen_gi.rs`, `subsurface.rs`, `catalog_material.rs` | `ltc_edge`, `ltc_quad_form_factor`, `eval_ltc_quad`, `oct_encode`, `probe_covers`, `probe_irradiance`, `sky_sh_irradiance`, `sample_ies_profile`, `projected`, `env_brdf`, `env_brdf_clearcoat`, `thinT`, `triplanar_weights` | **Live WebGL2** (`site/integration/p0-shader-parity.test.js`) |
| **P0** | `site/js/shaders/composite.frag` (186) | `tonemap.rs`, `vision.rs`, `bloom.rs`, `physical_camera.rs` | `AGX_INSET`/`AGX_OUTSET`, `filmic_curve`, `tonemap`, `srgb_encode`, `pcg`, `grain_hash`, `apply_grain`, `mesopic`, `perceive`, `blur_radius`, `cos^4` vignetting, 3D LUT lookup | **Live WebGL2** (`site/integration/p0-shader-parity.test.js`, `<= 1e-3`, 9 mutations) |
| **P1** | `site/js/shaders/taa.frag` (66) | `taa.rs` | `resolve` (3×3 neighbourhood clamp & temporal blend), Karis anti-flicker, velocity & off-screen fallback | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P1** | `site/js/shaders/gtao.frag` (113) & `ssr.frag` (387) | `screen_gi.rs`, `probes.rs`, `ibl.rs` | `gtao_slice`, `contact_shadow_visibility`, Lagarde specular occlusion, SSR march, `SkyIbl::sample_prefiltered`, **second copy of `probe_irradiance`** | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P1** | `site/js/shaders/air.frag` (327) & `air_apply.frag` (89) | `media.rs`, `simbiguity-sky/src/atmosphere.rs`, `shadow_cascades.rs` | `march`, `march_atmosphere`, `henyey_greenstein`, `rayleigh_phase`, `kasten_air_mass`, `Scatter::apply`, `Atmosphere::optical_length`, cascade shadow lookup | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js` + `shadow-parity.test.js`, `<= 1e-3`) |
| **P1** | `site/js/shaders/clouds.frag` (277) & `cloud_shadow.frag` (95) | `clouds.rs`, `media.rs` | `height_gradient`, `density_at`, `phase_two_lobe`, `multiple_scatter_octaves`, `sun_shadow_at` | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P1** | `site/js/shaders/sss.frag` (104) | `subsurface.rs` | `burley_separable_kernel` (`OFFSETS`, `WIDTHS`, `CENTER_W`) | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P2** | `site/js/shaders/transmission.frag` (243) | `brdf.rs`, `trace/tests.rs` | Snell refraction, exact dielectric Fresnel, Beer-Lambert attenuation, Cauchy dispersion, back-face TIR | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P2** | `site/js/shaders/bloom_down.frag` (32) & `bloom_up.frag` (30) | `bloom.rs` | `downsample`, `upsample_mix`, `tent` | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P2** | `site/js/shaders/motes.frag` (156) | `motes.rs`, `media.rs`, `projector.rs`, `shadow_cascades.rs` | `henyey_greenstein`, `in_frame`, cascade shadow lookup | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js` + `shadow-parity.test.js`, `<= 1e-3`) |
| **P2** | `site/js/shaders/dof.frag` (138) & `motion_blur.frag` (166) | `physical_camera.rs` | CoC scaling, bokeh composite, shutter-scaled McGuire velocity gather | **Live WebGL2** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P2** | `site/js/shaders/terrain.vert` (189) & `ocean.vert` (184) | `clipmap.rs`, `ocean.rs` | `Clipmap::morphed_height`, 3-cascade FFT displacement & border morph | **Live WebGL2 Transform Feedback** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |
| **P2** | `site/js/shaders/impostor.vert` (67), `grass.vert` (68), `depth.frag` (24) | `probes/octahedral.rs`, `simbiguity-plants/src/grass.rs`, `shadow.rs` | `oct_encode` (third copy), bend texture decode, shadow depth encoding | **Live WebGL2 + Transform Feedback** (`site/integration/p1-p2-shader-parity.test.js`, `<= 1e-3`) |

Notice two immediate structural risks highlighted by this inventory:
- `Probes::irradiance` (`oct_encode` + 8-probe Chebyshev weighting) is hand-ported **twice** in GLSL (`pbr.frag` and `ssr.frag`), and `oct_encode` appears **three times** (`pbr.frag`, `ssr.frag`, `impostor.vert`).
- `composite.frag` (a pure fullscreen pass with zero geometry setup) is the cheapest next target after `pbr.frag`'s shadow filter: `tonemap.rs` + `vision.rs` can be verified pixel-for-pixel in `< 0.5 s` using the exact same SwiftShader `RGBA32F` harness.

---

## 5. Prototype & Recommended Next Step

- **Prototype harness:** `scripts/shader-parity/shadow-filter.js` and `site/integration/shadow-parity.prototype.test.js` (marked as a prototype; skips cleanly if Playwright/Chromium is unavailable on a bare runner, runs live on SwiftShader everywhere Playwright is present).
- **Follow-up plan:** `.codeyam/plans/add-headless-webgl2-shader-parity-test-for-the-shadow-filter.md` — replaces the prototype's JS CPU copy with direct reference grids emitted from `crates/simbiguity-render/src/shadow_filter.rs` via `xtask`, wires headless Chromium/WebGL2 into CI so the test cannot silently skip, and establishes the reusable SwiftShader parity harness for subsequent shader mirrors (`brdf.rs`, `tonemap.rs`, `vision.rs`, `probes.rs`, `taa.rs`).

---

## 6. WebGPU WGSL Renderer Parity (Measured in Dawn + SwiftShader)

All **35 hand-written WGSL shader files** under `site/js/shaders/wgsl/` (9 vertex + 26 fragment, covering all 30 Rust `Program` ids) compile and build all 30 `GPURenderPipeline` objects in headless Chromium Dawn (`--enable-unsafe-webgpu --use-gl=angle --use-angle=swiftshader --enable-unsafe-swiftshader --use-vulkan=swiftshader --enable-features=Vulkan`) with **0 compilation errors** and **0 validation errors**, using core WebGPU 1.0 limits only (max 14 textures per stage, zero optional features required, opportunistic `timestamp-query` telemetry).

### WGSL vs Rust P0 shader parity (`site/integration/webgpu-renderer-parity.test.js`)

| WGSL shader & stage | Rust reference | Tolerance | Measured max error |
| --- | --- | ---: | ---: |
| `pbr.wgsl` — `soft (r=5, frame=0)` | `shadow_filter.rs` | `1.00 × 10⁻³` | **`1.50 × 10⁻⁴`** |
| `pbr.wgsl` — `soft (r=5, frame=7)` | `shadow_filter.rs` | `1.00 × 10⁻³` | **`1.68 × 10⁻⁴`** |
| `pbr.wgsl` — `soft (r=5, frame=16)` | `shadow_filter.rs` | `1.00 × 10⁻³` | **`1.50 × 10⁻⁴`** (`frame16 vs frame0 = 0.0`) |
| `pbr.wgsl` — `sun (floor=1.5, active)` | `shadow_filter.rs` | `1.00 × 10⁻³` | **`5.87 × 10⁻⁵`** |
| `pbr.wgsl` — `allDark` | `shadow_filter.rs` | `1.00 × 10⁻³` | **`0.00`** |
| `composite.wgsl` — AgX `tonemap` + sRGB | `tonemap.rs` | `1.00 × 10⁻³` | **`7.90 × 10⁻⁵`** |
| `composite.wgsl` — CIE 191 `visionPerceive` | `vision.rs` | `1.00 × 10⁻³` | **`4.18 × 10⁻⁴`** |
| `composite.wgsl` — night `visionBlur` | `vision.rs` | `1.00 × 10⁻³` | **`2.05 × 10⁻⁵`** |
| `composite.wgsl` — `bloomComposite` tent | `bloom.rs` | `1.00 × 10⁻³` | **`5.04 × 10⁻⁴`** |
| `composite.wgsl` — `vignette` (cos⁴ + optical) | `physical_camera.rs` | `1.00 × 10⁻³` | **`7.81 × 10⁻⁵`** |
| `composite.wgsl` — 32³ 3D `grading` LUT | `physical_camera.rs` | `1.00 × 10⁻³` | **`9.82 × 10⁻⁵`** |
| `composite.wgsl` — deterministic PCG `grain` | `tonemap.rs` | `1.00 × 10⁻³` | **`5.56 × 10⁻⁵`** |

### WebGPU vs WebGL2 multi-demo FLIP parity (identical Rust command buffers, 160×100)

| Flagship demo | Mean FLIP (target ≤ `0.020`) | Mean abs RGB diff |
| --- | ---: | ---: |
| `flagship-room` (noon) | **`0.00583`** | `0.00056` |
| `flagship-room-lamplight` | **`0.00763`** | `0.00087` |
| `materials` | **`0.00054`** | `0.00005` |
| `shadows` | **`0.00015`** | `0.000004` |
| `indirect` | **`0.00053`** | `0.00002` |
| `camera` | **`0.00224`** | `0.00032` |
| `circuit-3d` | **`0.00091`** | `0.00008` |
| `walk` | **`0.00891`** | `0.00120` |
| `house` | **`0.00522`** | `0.00050` |

### Fallback, URL override, and performance telemetry notes

- **Fallback & overrides (`webgpu_fallback_when_unavailable` = 1):** Verified live on `/demos/flagship-room/`: `?webgpu=1` selects WebGPU (`document.body.dataset.renderer === "webgpu"`, `#r-renderer` reports WebGPU), `?webgpu=0` forces WebGL2, and removing `navigator.gpu` falls back cleanly to WebGL2 with zero page errors and a live canvas.
- **Frame-time advisory (`webgpu_house_frame_p99`):** Headless CI on this Linux VM runs Dawn on Vulkan SwiftShader (`adapter.info.isFallbackAdapter === true`, CPU software rasterizer). SwiftShader frame times verify command replay and `timestamp-query` telemetry (`lastGpuMs()`) only and must **not** be reported as hardware GPU performance; hardware p99 (target ≤ `16.7 ms`) requires running `/demos/house/?webgpu=1` on a physical GPU machine.

---

## 7. P1 & P2 GLSL Runtime Parity (Measured in SwiftShader WebGL2)

All **19 remaining P1 and P2 mirrored GLSL shaders** (`scripts/shader-parity/p1-runner.js`, `p2-runner.js`, `site/integration/p1-p2-shader-parity.test.js`) execute unmodified against exact `f64` Rust reference payloads from `xtask shader-parity-ref p1` and `p2`. Fragment shaders read back `RGBA32F` framebuffers; the four vertex shaders (`terrain.vert`, `ocean.vert`, `impostor.vert`, `grass.vert`) capture `v_world`, `v_normal`, `v_uv`, and `v_tint` directly via WebGL2 Transform Feedback.

- **Real drift caught during verification:** `crates/simbiguity-render/src/media.rs::march_atmosphere` omitted the `0.85` multiple-scatter sky-ambient scaling factor present in both `site/js/shaders/air.frag` and `site/js/shaders/wgsl/air.wgsl` (producing a `2.6%` aerial in-scatter mismatch). Aligning `media.rs` dropped `airAerial` residual from `9.26 × 10⁻³` to `1.24 × 10⁻⁶`.
- **Measured agreement (tolerance `1.00 × 10⁻³`):** every baseline P1 and P2 target achieves **`maxAbs <= 3.93 × 10⁻⁴`** (17 of 19 shaders `<= 3.81 × 10⁻⁵`), and all **26 in-memory GLSL fault-injection mutations** (`p1-mutations.js` + `p2-mutations.js`) exceed tolerance with **`maxAbs >= 8.92 × 10⁻³`** (`9×` to `237,000×` above `1e-3`).
