---
title: "perf -- Spectral photo mode: hero-wavelength path tracing through the CIE observer, with prism dispersion measured against Snell's law"
mode: ui
createdAt: "2026-12-21T21:22:39Z"
prefix: "perf"
order: 35
source: manual
dependsOn: ["perf--photo-mode-in-every-3d-demo-a-still-camera-refines-into-a-webgpu-path-traced-photo-with-a-measured-noise-readout"]
---

## Summary

Open the materials demo, pick the **Prism** scene and let photo mode refine. Today the picture shows a glass wedge on a table, and on the GPU there is no rainbow at all: `pathtrace.wgsl` packs each material's dispersion (`crates/simbiguity-render/src/trace/gpu_pack_shading.rs`, word 19 = `mat.v4.w`) but never reads it. On the CPU, the rainbow comes from a 6× exaggerated dispersion (`with_dispersion(0.065)`, about Abbe number 5) coloured by three hand-made triangle weights (`wavelength_rgb`, 420–680 nm). Those weights are not the eye's response.

After this plan, photo mode renders light as wavelengths, the way a spectrometer sees it. Each path carries three wavelengths (one "hero" and two evenly spread partners), and the result is converted to screen colour through the CIE 1931 standard observer that the colour demo already uses. The prism becomes real dense flint glass (SF11, Abbe number 25.7). It fans white light into a spectrum whose red-to-blue spread matches the textbook: 3.94° between the hydrogen C and F lines at minimum deviation. A new **Spectroscope** scene puts the learner's eye behind a 60° prism looking at a lit slit. A "Light" control switches between white and the Fraunhofer F (486 nm), d (589 nm) and C (656 nm) lines, and the HUD prints the measured bend angle next to the one Snell's law predicts ("Bent 66.34° · predicted 66.34°").

Ordinary scenes keep their look. A white wall under a white lamp stays the same white, but coloured light bouncing between coloured walls now mixes as spectra rather than as RGB triples, which is how the real Cornell box behaves.

## Key Decisions

- **Hero wavelength in the existing three-channel throughput (Wilkie et al. 2014).** The CPU integrator (`[f64; 3]` weight) and the WGSL (`vec3<f32>` weight) both already carry three numbers per path. In spectral mode those three numbers are radiance at three wavelengths: λ₀ = 380 + 400·u, with λ₁ and λ₂ offset by 400/3 nm and wrapped around the visible range. Nothing else in the integrator changes shape, so every BSDF, NEE and MIS code path is reused. At a smooth dispersive interface (`dispersion > 0`, roughness ≤ `SMOOTH_DIELECTRIC`) the hero wavelength picks the IOR, the two partners are terminated, and the hero is weighted ×3, the standard single-wavelength fallback. The existing `wave_u` draw (`PhotoRenderer::trace_pixel_sample`, stratified by `pass % 4`) becomes u, and the GPU's discarded `_wave_u` becomes the same draw, so the CPU and GPU stay in RNG lock-step.
- **RGB materials are lifted to spectra by a reflectance-safe basis fitted in Rust.** Scenes are authored in linear sRGB. A three-function basis b_r(λ), b_g(λ), b_b(λ) at the colour crate's 81 samples (380–780 nm, 5 nm) is fitted under D65 against `tables::CMF_1931`, in the style of Mallett & Yuksel 2019. Each function stays in [0, 1], and they sum to 1 at every λ, so an albedo ≤ 1 lifts to a reflectance ≤ 1 and white stays white. Reflectance at λ is `rgb · basis(λ)`. Emission and sky are lifted as `rgb · basis(λ) · D65(λ) / k`, with k chosen so that RGB (1, 1, 1) light on a white surface returns linear sRGB (1, 1, 1). Per-channel `sigma_a` is lifted the same way, and the spectral-Fresnel LUT (Bsdf kind 7) is lifted from its RGB entries in this milestone. The fitter is a deterministic projected-gradient routine written in the crate. The committed table must equal its output bit-for-bit (no external tools, no `libm`).
- **Accumulation stays linear sRGB, unclamped.** Each path's three radiances are converted at the end by `cmf(λᵢ) · M_XYZ→sRGB / (pdf · normalisation)` and added to the existing accum buffer. Tone mapping, readback, FLIP, the photo-mode noise estimator and every presenter stay untouched. Values are not clamped before accumulation, so a monochrome stripe's chromaticity can be read back exactly; out-of-gamut spectral colours are clipped only by the existing tonemap.
- **The mode is a scene property chosen in Rust, never in JS.** `TraceScene` gains `spectral: SpectralMode::{Rgb, Hero}` (default `Rgb`) and `fixed_wavelength_nm: Option<f64>` (for teaching and tests: every channel uses that λ, with no hero sampling). The WGPT header carries both. `Rgb` mode is bit-identical to today, including the existing tent-weighted CPU dispersion, so the live renderer, the bakes and every existing parity test are unaffected. Photo-mode scene packs (`render_materials_trace_scene_pack`, flagship, indirect, house) switch to the new `Hero` variant.
- **Physical glass, cited.** New catalog entries `bk7` (n_d 1.5168, Cauchy B 0.00422 µm²) and `sf11` (n_d 1.78472, B 0.01600 µm²) come from a two-point Cauchy fit through Schott's Sellmeier coefficients at the F and C lines. The prism scene drops the 0.065 exaggeration and uses `sf11`. The two-term Cauchy model's error against Sellmeier is pinned as a model-validity test: ≤ 0.01° of deviation across 450–700 nm for BK7, and 0.18° at 450 nm for SF11, recorded in the model card. Sellmeier itself in the BSDF is a follow-up.
- **Realism measure = Snell's law at minimum deviation.** For a prism of apex A = 60°, D_min(λ) = 2·asin(n(λ)·sin 30°) − 60°. Hand-computed with the engine's own `dispersed_ior` convention n(λ) = n_d + B(1/λ² − 1/0.5893²):

  | Glass | Line | n | D_min |
  |---|---|---|---|
  | BK7 | F (486.13 nm) | 1.52251 | 39.149° |
  | BK7 | d (589.3 nm) | 1.51680 | 38.647° |
  | BK7 | C (656.27 nm) | 1.51445 | 38.440° |
  | SF11 | F (486.13 nm) | 1.80635 | 69.157° |
  | SF11 | d (589.3 nm) | 1.78472 | 66.343° |
  | SF11 | C (656.27 nm) | 1.77580 | 65.221° |

  The Spectroscope scene is all-specular: camera → prism → emissive slit, so it converges in a few samples. The rendered fixed-λ slit image's luminance centroid column is turned into a ray angle through the camera's inverse view-projection and compared with the table above.
- **Colour realism measure = the published Cornell box.** `simbiguity-reference` already traces the measured box at 76 wavelengths (`batches_4nm`). One Hero-mode pass with the measured spectra must land on that 76-wavelength answer, and must land closer to it than RGB mode does. This is the reason spectral photo mode exists, beyond rainbows.
- **Speed guard.** Hero mode adds three table lookups per hit and one per emitted contribution. The per-pass GPU time ratio Hero/RGB is a target ≤ 1.10, measured with `timestamp-query` on the reference Mac. The CPU ratio is checked with `simbiguity_core::timing::measure_interleaved_ratio`. Colour noise means more samples are needed, so spp-to-2 %-noise is tracked as advisory. The spectral tables add 81 × 7 f32 = 2.3 KB to the existing `luts` storage buffer, so the shader stays at 8 storage buffers.
- **Builds on** `perf--photo-mode-in-every-3d-demo-a-still-camera-refines-into-a-webgpu-path-traced-photo-with-a-measured-noise-readout` (its shared photo module and materials WebGPU photo half are where Hero mode is switched on and the HUD line lives). That plan's `photo_live_mean_luma_ratio` guard also covers the spectral photo.
- **Follow-ups (not this milestone):**
  - Per-wavelength thin-film and metal Fresnel in WGSL (soap bubbles seen through bubbles, in `films`), using `simbiguity_colour::fresnel::thin_film_reflectance_nm` directly instead of the RGB LUT.
  - A 3D swatch scene that renders the colour demo's metameric pair (`metamerism::lamplight_greens`) with measured pigment spectra instead of the RGB uplift.
  - The `caustics` pool in spectral photo, after the photo-mode plan's outdoor milestone.
  - Sellmeier IOR in the BSDF.

## Implementation

### 1. Spectral tables: reflectance basis, hero wavelengths, observer weights
**New file**: `crates/simbiguity-colour/src/uplift.rs`
**File**: `crates/simbiguity-colour/src/lib.rs`
**File**: `crates/simbiguity-colour/src/tables.rs`

- `pub const SRGB_REFLECTANCE_BASIS: [[f64; 3]; SAMPLES]` (committed) and `pub fn fit_reflectance_basis() -> [[f64; 3]; SAMPLES]` (deterministic projected gradient: minimise roughness Σ(Δ²b) subject to Σᵢ bᵢ(λ) = 1, 0 ≤ bᵢ ≤ 1, and the exact sRGB round trip under D65).
- `uplift_reflectance(rgb, nm)` and `uplift_emission(rgb, nm)` (with the D65 factor and normalisation k).
- `hero_wavelengths(u) -> [f64; 3]`.
- `observer_srgb_weight(nm) -> [f64; 3]` (`cmf` interpolated from `CMF_1931`, times the XYZ→sRGB matrix, divided by ∫ȳ·D65), reusing the interpolation now private in `simbiguity-reference/src/ground_truth/cornell.rs::cmf_at`, which moves here as `cie::cmf_at`.
- Tests with `///` descriptions: basis sum-to-one and bounds, round trip over a 9³ RGB grid, fitter reproduces the committed table, white-light-on-white gives (1, 1, 1), hero wavelengths cover [380, 780) uniformly (histogram of 4096 stratified draws).

### 2. Hero mode in the CPU path tracer
**File**: `crates/simbiguity-render/src/trace/scene.rs`
**File**: `crates/simbiguity-render/src/trace/integrator.rs`
**File**: `crates/simbiguity-render/src/trace/photo.rs`
**File**: `crates/simbiguity-render/src/trace/tests.rs`

- Add `SpectralMode` and `fixed_wavelength_nm` to `TraceScene`, and an optional `measured: Option<Spectrum>` to `TraceMaterial` (reflectance, or emission for emitters). Hero mode samples it directly instead of lifting the RGB value, which is how measured data like the Cornell spectra enter.
- In `trace_radiance_inner`, when the mode is `Hero`, lift every RGB quantity (albedo, emission, sky, `sigma_a`, Fresnel LUT, light `color`) per channel wavelength at the point of use. The dispersive branch (currently `wavelength_rgb` + `dispersed_ior`) uses the hero λ and terminates the partners. The final RGB is formed with `observer_srgb_weight`.
- `PhotoRenderer::trace_pixel_sample` passes `wave_u` through unchanged.
- `Rgb` mode is untouched (a test asserts bit-identical output on the flagship Noon tile against a pre-change golden hash).
- Tests:
  - A Hero-mode white furnace matches RGB mode.
  - A fixed-λ `Dielectric` slab obeys Snell.
  - The SF11 and BK7 minimum-deviation angles above are rendered on the Spectroscope scene at 96×64 and 64 spp.
  - Monochrome stripes at 450, 520 and 600 nm read back on the CIE spectral locus.
  - An interleaved-ratio speed guard runs Hero vs RGB on the same tile.

### 3. Pack the tables and mode for the GPU
**File**: `crates/simbiguity-render/src/trace/gpu_pack.rs`
**File**: `site/js/webgpu-photo-layout.js`
**File**: `site/js/webgpu-photo-layout.test.js`

- Append a spectral block after the IES profiles: per sample `[observer_srgb_weight.rgb, basis.rgb, D65/k]`, 81 × 7 f32.
- The WGPT header (bump `WGPT_VERSION`) gains `spectral_off`, `spectral_mode` and `fixed_lambda_bits`, using the trailing `0` word plus 2 new words.
- `buildParamsUniformBuffer` copies them into a new `spectral: vec4<u32>` Params field. This is pure layout: JS makes no decision.
- `gpu_pack_is_deterministic` keeps holding, and a Rust test checks the block against `uplift.rs`.

### 4. Hero mode in the WGSL path tracer
**File**: `site/js/shaders/pathtrace.wgsl`

- Mirror step 2:
  - `spectral_sample(lambda)` reads the `luts` block with linear interpolation.
  - `lift_rgb(rgb, lambdas)` / `lift_emit(...)` are applied where `mat.v1`/`mat.v2`, `sky_pad`, light colours and `mat.v4.xyz` are read.
  - The `kind == 2u` branch reads `mat.v4.w` (dispersion), applies `dispersed_ior` (ported) for the hero λ and zeroes the partners.
  - `main` draws λ from the existing `_wave_u` and converts `rad` with the observer weights before accumulation.
- When `params.spectral.y == 0u`, every new branch is skipped, so RGB output stays bit-identical to today.

### 5. Physical glass, the Spectroscope scene and the demo controls
**File**: `crates/simbiguity-materials/src/catalog.rs`
**File**: `crates/simbiguity-render-wasm/src/glass_scenes.rs`
**File**: `crates/simbiguity-render-wasm/src/materials.rs`
**File**: `site/demos/materials/state.js`
**File**: `site/demos/materials/index.html`
**File**: `site/demos/materials/photo-controller.js`

- Catalog:
  - Add `bk7` and `sf11` entries with `cite` to Schott's datasheet and a Cauchy-vs-Sellmeier test (Sellmeier written as a test helper with the published coefficients).
  - The `prism_scene` crystal changes from `.with_dispersion(0.065)` to `sf11`.
- Add `PRESET_SPECTROSCOPE: u32 = 29` / `spectroscope_scene(glass)`:
  - a 60° prism (`triangular_prism_mesh`) at minimum deviation for 589.3 nm;
  - an unlit emissive slit (`Material::unlit`) 2 m away;
  - the camera on the exit side.
- Add exports, regenerating exports and headers with `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`:
  - `render_materials_set_probe_wavelength(h, nm)` (0 = white);
  - `render_glass_min_deviation_deg(n_d, b, nm) -> f64` (the predicted angle, computed in Rust);
  - `render_materials_measured_deviation_deg(h) -> f64`, which takes the slit centroid from the latest photo buffer: CPU buffer directly, GPU via the same readback path the photo-mode noise estimate uses.
- Photo scene packs set the new `Hero` spectral mode (added in step 2).
- UI:
  - a "Spectroscope" scene button;
  - a Light radio (White / F 486 / d 589 / C 656);
  - the HUD lines "Spectral photo: hero λ ×3 · CIE 1931" and "Bent 66.34° · predicted 66.34°".

### 6. Real-world colour check, GPU parity and measured cost
**File**: `crates/simbiguity-reference/src/ground_truth/cornell.rs`
**File**: `site/integration/webgpu-photo-parity.test.js`
**File**: `docs/webgpu-report.md`

- Cornell: add a Hero-mode pipeline. One `TraceScene` carries the measured spectra, resampled from 4 nm to the 5 nm grid, through `TraceMaterial::measured` from step 2. The report gains `walls_hero_mean_delta_e_vs_4nm` and `walls_rgb_mean_delta_e_vs_4nm`.
- Dawn tests at 64×40:
  - Hero GPU vs Hero CPU FLIP on the prism and flagship Noon scenes;
  - fixed-λ SF11 deviation from the GPU image.
- On the reference Mac (Chrome, Metal), record per-pass ms for Hero vs RGB and seconds-to-2 %-noise for the prism in `docs/webgpu-report.md`.

## Reused existing code

- `simbiguity_colour::tables::CMF_1931`, `Spectrum::d65`, `blackbody::xyz_to_linear_srgb`, `spectrum::{START_NM, STEP_NM, SAMPLES}`: the CIE observer and illuminant already exist; this plan adds no new spectral data except the fitted basis.
- `brdf::dispersed_ior`, `brdf::cauchy_ior` and `FRAUNHOFER_D_UM` (all in `crates/simbiguity-render/src/brdf.rs`): the Cauchy model from the completed `glass-and-water-you-can-see-through-refraction-frosted-glass-absorption-by-thickness-and-dispersion` plan, already anchored at the sodium d line.
- The dispersive branch and the `wave_u` stratification in `crates/simbiguity-render/src/trace/integrator.rs` / `crates/simbiguity-render/src/trace/photo.rs` become the Hero path. `Bsdf::Dielectric { dispersion }` and its GPU packing (`crates/simbiguity-render/src/trace/gpu_pack_shading.rs` word 19) are already in place.
- `glass_scenes::{triangular_prism_mesh, prism_scene, add_placed}` for the Spectroscope scene.
- `simbiguity-reference` Cornell 4 nm transport (`build_cornell_pipelines`, `evaluate_cornell_box`) from the completed `ground-truth-from-the-real-world-the-cornell-box-and-a-colorchecker-against-published-measurements` plan.
- `WebGpuPhotoExecutor`, `buildParamsUniformBuffer`, the Dawn harness in `site/integration/webgpu-photo-parity.test.js`, `simbiguity_reference::flip`.
- The photo-mode shared module and readback path from the queued `perf--photo-mode-in-every-3d-demo-a-still-camera-refines-into-a-webgpu-path-traced-photo-with-a-measured-noise-readout`.
- `simbiguity_core::timing::{measure_interleaved_ratio, check_ratio_budget}` for the CPU speed guard.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| reflectance_basis_sums_to_one_and_bounded | 1.0 | ± 1e-9 | required | Σ bᵢ(λ) at all 81 samples; every bᵢ in [0, 1] |
| reflectance_uplift_round_trip | ≤ 1e-3 | — | required | max abs linear-sRGB error over a 9³ grid of albedos, D65 |
| fitted_basis_matches_committed_table | 0 | exact | required | bit difference between `fit_reflectance_basis()` and the committed table |
| hero_white_furnace_matches_rgb | 1.0 | ± 0.01 | required | grey furnace, 4096 seeded samples, Hero ÷ RGB luminance |
| rgb_mode_output_unchanged | 0 | exact | required | bits changed in RGB-mode flagship Noon tile vs pre-change golden |
| hero_monochrome_chromaticity_on_locus | ≤ 0.005 | — | required | xy distance from the CIE 1931 locus at 450, 520 (0.0743, 0.8338) and 600 nm |
| prism_deviation_bk7_f_line | 39.149 | ± 0.02 | required | degrees, CPU fixed-λ 486.13 nm, 60° prism at minimum deviation |
| prism_deviation_bk7_d_line | 38.647 | ± 0.02 | required | degrees, 589.3 nm |
| prism_deviation_bk7_c_line | 38.440 | ± 0.02 | required | degrees, 656.27 nm |
| prism_deviation_sf11_f_line | 69.157 | ± 0.02 | required | degrees, 486.13 nm |
| prism_deviation_sf11_c_line | 65.221 | ± 0.02 | required | degrees, 656.27 nm |
| prism_spread_sf11_f_minus_c | 3.937 | ± 0.03 | required | degrees; the rainbow's angular width |
| gpu_prism_deviation_sf11_d_line | 66.343 | ± 0.05 | required | Dawn, fixed-λ 589.3 nm, centroid from GPU image |
| cauchy_vs_sellmeier_bk7_deviation | ≤ 0.01 | — | required | max deviation-angle error 450–700 nm, Cauchy fit vs Schott Sellmeier |
| cauchy_vs_sellmeier_sf11_deviation | ≤ 0.20 | — | required | measured 0.184° at 450 nm; documented model limit |
| hero_cornell_walls_delta_e_vs_4nm | ≤ 1.5 | — | required | mean ΔE00, Hero single pass vs 76-wavelength transport, 64 spp |
| hero_beats_rgb_on_cornell | 1 | exact | required | 1 = Hero ΔE00 vs 4 nm transport < RGB-mode ΔE00 on the walls |
| hero_gpu_matches_cpu_prism_flip | ≤ 0.02 | — | required | Dawn 64×40, 256 spp, prism scene |
| hero_gpu_matches_cpu_noon_flip | ≤ 0.02 | — | required | Dawn 64×40, 256 spp, flagship Noon |
| hero_flagship_mean_luma_ratio | 1.0 | ± 0.03 | target | Hero vs RGB photo mean luminance, flagship Noon (no brightness shift) |
| hero_cpu_trace_ratio | ≤ 1.15 | — | target | `measure_interleaved_ratio`, Hero vs RGB, same tile |
| hero_gpu_pass_ms_ratio | ≤ 1.10 | — | target | `timestamp-query` per-pass, 1440×900 CSS, reference Mac |
| hero_spp_to_noise_002_ratio | ≤ 1.5 | — | advisory | spp to 2 % noise, Hero ÷ RGB, flagship Noon |
| prism_photo_seconds_to_noise_002 | ≤ 10 | — | advisory | materials Prism, reference Mac, WebGPU |

## Scenarios to Demonstrate

- **Materials → Prism, photo converged (WebGPU):** an SF11 prism fans a white beam into a continuous red-to-violet band on the table. The HUD reads "Spectral photo: hero λ ×3 · CIE 1931".
- **Materials → Spectroscope, Light = d 589 nm:** a single sharp yellow slit image, with the HUD "Bent 66.34° · predicted 66.34°".
- **Spectroscope, Light = F 486 then C 656:** the slit jumps left and right. The HUD shows 69.16° and 65.22°, a 3.94° spread.
- **Spectroscope, Light = White:** the slit spreads into a spectrum, with the d-line position marked by the predicted angle.
- **Flagship room Noon, photo converged:** side by side with the RGB photo, the two look the same to the eye (mean luminance within 3 %), which shows that spectral mode does not shift ordinary scenes.
- **Glass of water (materials, Glass preset):** in the photo, faint coloured fringes appear at the caustic's edge on the table. Before this plan they were absent on the GPU.