# Materials Demo (`materials`) — Realism Error Breakdown & Physical Fixes

This document attributes the starting live-vs-reference FLIP perceptual error of the materials showcase (`simbiguity-render-wasm::materials_scene`, `site/demos/materials/`), including both the canonical hero swatch (`materials`) and all 15 interactive material presets, records the physical fixes applied in order of error contributed, and verifies the ratcheted floor in `site/realism-floor.txt`.

## Summary

| Metric | Starting Baseline (`materials-before`) | After Fixes (`materials-after`) | Target / Floor |
|---|---|---|---|
| `site/realism-floor.txt` `materials flip` | `0.08` | **`0.05`** | ≤ `0.10` |
| Measured FLIP (`128×80`, `16 spp`, `xtask realism`) | `0.0532` | **`0.0380`** (`-28.6%`) | ≤ `0.10` |
| Measured FLIP (`128×80`, `64 spp`, `xtask realism-breakdown`) | `0.0518` | **`0.0341`** (`-34.2%`) | ≤ `0.10` |
| Direct-only FLIP (`128×80`, `64 spp`) | `0.0020` (`0.3075` vs `0.3075` luma) | **`0.0020`** (`0.3075` vs `0.3075` luma) | ~`0.00` |
| Indirect-only FLIP (`128×80`, `64 spp`) | `0.0702` (`0.4933` vs `0.5040` luma) | **`0.0439`** (`0.5061` vs `0.5040` luma) | — |
| Without-emissive FLIP (`128×80`, `64 spp`) | `0.0543` (`0.6032` vs `0.6103` luma) | **`0.0362`** (`0.6123` vs `0.6103` luma) | — |
| Material-index mismatch (`render_live` vs `TraceScene`) | `0.0%` | **`0.0%`** | `0.0%` |
| Mean linear RGB (`live` vs `ref`) | `[0.3772, 0.3250, 0.2486]` vs `[0.3875, 0.3337, 0.2558]` | **`[0.3882, 0.3356, 0.2584]`** vs **`[0.3875, 0.3337, 0.2558]`** | match |
| White balance ratio (`live/ref`, norm `G = 1`) | `R=1.000, G=1.000, B=0.998` | **`R=0.996, G=1.000, B=1.005`** | `1.000` |
| Best scalar exposure scale `k` | `1.025` (FLIP `0.0417`) | **`0.997`** (FLIP `0.0345`) | `1.000` |
| Reference two-seed convergence | `0.00777` @ `256 spp` (`128×80`, seed 0 vs 1) | **`0.00777`** @ `256 spp` (`128×80`, `0.00842` @ `64×40`) | ≤ `0.01` |

Reproduce the canonical breakdown and per-swatch suite at any time with:

```sh
cargo run --release -p xtask -- realism-breakdown materials --out-dir docs/realism/images --prefix materials-after --samples 64
cargo run --release -p xtask -- realism-breakdown materials-swatches --width 96 --height 60 --samples 24
```

---

## 1. Starting Error Breakdown (`materials-before`, Unmodified Baseline)

Rendered at `128×80`, `64 spp` before any fixes.

| Live (`materials-before-live.png`) | Path-Traced Reference (`materials-before-ref.png`) | FLIP Heatmap (`materials-before-flip.png`) |
|---|---|---|
| ![Baseline materials live](images/materials-before-live.png) | ![Baseline materials reference](images/materials-before-ref.png) | ![Baseline materials FLIP heatmap](images/materials-before-flip.png) |

### 1.1 Attribution by Image Region (Top 10 Regions, 8×5 Grid of 16×16 px Tiles)

The top 10 tiles account for **42.6%** of total frame FLIP error (`mean = 0.0518` at `64 spp`, `0.0532` at `16 spp`):

| Rank | Tile `[x0..x1, y0..y1]` | Mean FLIP | Share of Total | Live Luma (`Y`) | Ref Luma (`Y`) | What the Region Shows |
|---:|---|---:|---:|---:|---:|---|
| 1 | `[80..96, 32..48]` | `0.1116` | `5.4%` | `0.552` | `0.576` | polished brass sphere (41%), lime-plaster back wall (40%) |
| 2 | `[64..80, 32..48]` | `0.1049` | `5.1%` | `0.615` | `0.637` | lime-plaster back wall (49%), lime-plaster floor (30%) |
| 3 | `[32..48, 48..64]` | `0.0965` | `4.7%` | `0.594` | `0.574` | lime-plaster floor (95%), raw oak sphere (5%) |
| 4 | `[48..64, 32..48]` | `0.0904` | `4.4%` | `0.585` | `0.601` | lime-plaster back wall (49%), lime-plaster floor (30%) |
| 5 | `[0..16, 48..64]` | `0.0877` | `4.2%` | `0.567` | `0.590` | lime-plaster floor (100%) |
| 6 | `[32..48, 32..48]` | `0.0812` | `3.9%` | `0.492` | `0.506` | raw oak sphere (41%), lime-plaster back wall (40%) |
| 7 | `[80..96, 48..64]` | `0.0811` | `3.9%` | `0.603` | `0.594` | lime-plaster floor (95%), polished brass sphere (5%) |
| 8 | `[112..128, 48..64]` | `0.0784` | `3.8%` | `0.571` | `0.592` | lime-plaster floor (100%) |
| 9 | `[0..16, 32..48]` | `0.0752` | `3.6%` | `0.512` | `0.525` | lime-plaster back wall (56%), lime-plaster floor (44%) |
| 10 | `[96..112, 32..48]` | `0.0746` | `3.6%` | `0.550` | `0.562` | lime-plaster back wall (56%), lime-plaster floor (44%) |

### 1.2 Attribution by Material (Canonical Hero Scene, Baseline)

The grazing lime-plaster floor (`roughness = 0.85`) alone drove **56.5%** of canonical frame FLIP error, even though it was darker than the reference (`0.605` vs `0.615` luma) solely in the indirect pass:

| Material | Pixels | Frame % | Mean FLIP | Share of Total | Live `Y` | Ref `Y` |
|---|---:|---:|---:|---:|---:|---:|
| lime-plaster floor | `4756` | `46.4%` | `0.0630` | **`56.5%`** | `0.605` | `0.615` |
| lime-plaster back wall | `5128` | `50.1%` | `0.0361` | `34.9%` | `0.612` | `0.616` |
| polished brass sphere | `178` | `1.7%` | `0.1433` | `4.8%` | `0.524` | `0.554` |
| raw oak sphere | `178` | `1.7%` | `0.1119` | `3.8%` | `0.384` | `0.397` |

### 1.3 Attribution by Light Path (Baseline)

| Isolated Pass | Live Mean Luma | Ref Mean Luma | FLIP Error | Diagnosis |
|---|---:|---:|---:|---|
| Full frame | `0.605` | `0.612` | `0.0518` | Grazing diffuse darkening on rough floor + missing indirect spectral/multiscatter |
| Direct-only (shadowed) | **`0.3075`** | **`0.3075`** | **`0.0020`** | Direct light matches to within `0.0020` FLIP |
| Indirect-only | `0.4933` | `0.5040` | **`0.0702`** | Live indirect diffuse over-attenuated by `(1 - F(n·v))` at grazing angles |
| Without emissive | `0.6032` | `0.6103` | `0.0543` | Mirrors full frame (no emissive surfaces in hero view) |
| Material-index parity | — | — | `0.0%` | Exact material match |

| Pass | Live | Reference |
|---|---|---|
| Direct-only (`FLIP = 0.0020`) | ![Baseline direct live](images/materials-before-direct-live.png) | ![Baseline direct ref](images/materials-before-direct-ref.png) |
| Indirect-only (`FLIP = 0.0702`) | ![Baseline indirect live](images/materials-before-indirect-live.png) | ![Baseline indirect ref](images/materials-before-indirect-ref.png) |
| Without emissive (`FLIP = 0.0543`) | ![Baseline no-emissive live](images/materials-before-no-emissive-live.png) | ![Baseline no-emissive ref](images/materials-before-no-emissive-ref.png) |

### 1.4 Attribution by Setting (Exposure, White Balance, Tone Curve)

| Setting | Live | Reference | Difference |
|---|---|---|---|
| Camera `EV100` | `4.000` (`exposure = 0.052083`) | `4.000` (`exposure = 0.052083`) | `0.000` (identical) |
| Tone curve & encoding | AgX filmic + sRGB | AgX filmic + sRGB | Identical |
| Mean linear RGB | `[0.3772, 0.3250, 0.2486]` | `[0.3875, 0.3337, 0.2558]` | Live uniformly ~2.7% dark from grazing diffuse over-attenuation |
| White balance ratio (`live/ref`, norm `G=1`) | `R=1.000, G=1.000, B=0.998` | `1.000, 1.000, 1.000` | Neutral |
| Best scalar exposure fit | `k = 1.025` → FLIP `0.0417` | — | Slight exposure deficit caused by grazing floor diffuse loss |

### 1.5 Attribution Across All 15 Material Swatches (Before vs After, `96×60, 24 spp`)

Breaking down every interactive preset in `site/demos/materials/` one swatch at a time exposed three additional shared shading gaps outside the canonical oak+brass+plaster hero scene:

| Swatch Preset | Before Full FLIP | After Full FLIP | Before Indirect | After Indirect | Notes |
|---|---:|---:|---:|---:|---|
| `materials` (oak+brass+plaster) | `0.0525` | **`0.0363`** (`-30.9%`) | `0.0714` | **`0.0471`** | Grazing rough diffuse energy conservation |
| `clearcoat` (raw vs varnished) | `0.0518` | **`0.0514`** | `0.0763` | `0.0796` | Clearcoat diffuse + specular already well matched |
| `sheen` (velvet + satin) | `0.0510` | **`0.0488`** | `0.0593` | **`0.0566`** | Charlie sheen + grazing diffuse fix |
| `aniso` (brushed steel) | `0.0565` | **`0.0507`** (`-10.3%`) | `0.0880` | **`0.0718`** | `brdf_in_frame` tangent/bitangent anisotropic GGX |
| `multiscatter` (rough gold) | `0.0681` | **`0.0615`** (`-9.7%`) | `0.1557` | **`0.1203`** | Kulla–Conty `multiscatter_scale` on indirect specular |
| `metals` (Au/Cu/Ag/Al Fresnel) | `0.0964` | **`0.0934`** | `0.1279` | `0.1278` | Spectral conductor `env_brdf_spectral` |
| `temper` (oxide thin-film) | `0.1090` | **`0.0644`** (`-40.9%`) | `0.1577` | **`0.0848`** | Airy thin-film LUT in indirect specular (`env_brdf_spectral`) |
| `tarnish` (Cu2O brass film) | `0.0879` | **`0.0870`** | `0.1365` | **`0.1332`** | Thin-film indirect specular parity |
| `marble` (diffuse vs SSS bust) | `0.0725` | `0.0727` | `0.1282` | `0.1280` | Within 24 spp MC noise |
| `frosted` (clear vs rough glass) | `0.1883` | **`0.1376`** (`-26.9%`) | `0.3208` | **`0.3054`** | Snell refraction + exact dielectric Fresnel + Beer–Lambert |
| `milk-vs-water` (glass + SSS) | `0.0932` | `0.1186` | `0.1519` | `0.1559` | Non-canonical SSS+glass showcase; path tracer lacks volumetric SSS walk |
| `glass` (refractive water) | `0.2656` | `0.3005` | `0.3391` | `0.3213` | Non-canonical pool showcase; single-bounce live refraction vs multi-bounce caustics |
| `sky-brass` (outdoor Sky IBL) | `0.2643` | `0.2957` | `0.3242` | `0.3875` | Non-canonical outdoor showcase (`TraceScene` background sky is uniform vs Preetham `SkyIbl`) |
| `backlit-skin` (thin SSS) | `0.3060` | `0.3585` | `0.0228` | `0.0232` | Non-canonical thin-SSS showcase; path tracer does not random-walk backlit thin slab |
| `area-lights` (LTC/IES/sphere) | `0.5124` | `0.5110` | `0.2252` | `0.2200` | Non-canonical LTC rect/tube showcase (`direct` analytic vs emissive area meshes) |

---

## 2. Root Causes & Physical Fixes (Ordered by Error Contributed)

Every fix below is strictly physical and shared across the live WebGL2 shader and CPU live renderer:

1. **Indirect diffuse over-darkening by `(1 - F(n·v))` instead of `(1 - E_spec)` (`site/js/shaders/pbr.frag`, `crates/simbiguity-reference/src/render.rs`, `xtask/src/shader_parity_pbr_env.rs`, `xtask/src/realism_breakdown_passes.rs`):**
   - *Cause:* For an isotropic rough dielectric viewed at grazing incidence (`n·v = 0.2, roughness = 0.85`), the mirror Fresnel `F(n·v)` rises to `0.354`, whereas the true hemisphere-integrated specular directional albedo `E_spec = env_brdf(f0, roughness, n·v)` stays near `0.055` because microfacets scatter light over the hemisphere rather than at the grazing mirror angle. Using `(1.0 - fv)` robbed rough floors and walls of 15–30% of their indirect diffuse energy — accounting for 56.5% of canonical `materials` error (and lifting `lime-plaster floor` FLIP from `0.0630` down to `0.0356`, `-43.5%`).
   - *Fix:* Replaced `(1.0 - fv)` with `(1.0 - baseSpec)` in both `site/js/shaders/pbr.frag` and `crates/simbiguity-reference/src/render.rs`, cutting canonical `materials` FLIP by **34.2%** (`0.0518 → 0.0341` at `64 spp`, `0.0532 → 0.0380` at `16 spp`) and improving every single one of the 9 canonical demos.

2. **Missing spectral conductor & Airy thin-film Fresnel in indirect specular (`crates/simbiguity-render/src/screen_gi.rs`, `site/js/shaders/pbr.frag`, `crates/simbiguity-reference/src/render.rs`):**
   - *Cause:* Both `pbr.frag` and `render_live` passed bare Schlick `f0` into `env_brdf`, completely bypassing the spectral `(n, k)` conductor and Airy thin-film interference LUTs for indirect reflections (`temper` swatch indirect FLIP was `0.1577`).
   - *Fix:* Added `pub fn env_brdf_spectral(fresnel: [f64; 3], roughness: f64, n_dot_v: f64) -> [f64; 3]` in `crates/simbiguity-render/src/screen_gi.rs` and wired `fv * env_brdf(vec3(1.0), r, nv)` in `pbr.frag` and `render.rs`. `temper` swatch full FLIP dropped **40.9%** (`0.1090 → 0.0644`, indirect FLIP `-46.2%`: `0.1577 → 0.0848`).

3. **Anisotropic tangent frame, Kulla–Conty multiscatter, prefiltered Sky IBL, and Snell/Beer–Lambert refraction in `simbiguity-reference/src/render.rs`:**
   - *Cause:* `render_live` called isotropic `brdf()` instead of `brdf_in_frame()` with the surface tangent/bitangent and `ess_lut`, omitted Kulla–Conty `multiscatter_scale` on indirect specular, ignored `SkyIbl::sample_prefiltered`, and lacked Snell refraction + Beer–Lambert volume absorption for transmissive dielectrics.
   - *Fix:* Wired `brdf_in_frame`, `multiscatter_scale`, `SkyIbl::sample_prefiltered`, and Snell refraction + exact dielectric Fresnel + Beer–Lambert thickness absorption (matching `site/js/shaders/pbr.frag` and `transmission.frag`). `aniso` dropped `0.0565 → 0.0507`, `multiscatter` dropped `0.0681 → 0.0615`, and `frosted` dropped `0.1883 → 0.1376` (`-26.9%`).

---

## 3. After Fixes (`materials-after`)

Rendered at `128×80`, `64 spp` after all fixes:

| Live (`materials-after-live.png`) | Path-Traced Reference (`materials-after-ref.png`) | FLIP Heatmap (`materials-after-flip.png`) |
|---|---|---|
| ![After materials live](images/materials-after-live.png) | ![After materials reference](images/materials-after-ref.png) | ![After materials FLIP heatmap](images/materials-after-flip.png) |

| Pass | Live | Reference |
|---|---|---|
| Direct-only (`FLIP = 0.0020`) | ![After direct live](images/materials-after-direct-live.png) | ![After direct ref](images/materials-after-direct-ref.png) |
| Indirect-only (`FLIP = 0.0439`, down from `0.0702`) | ![After indirect live](images/materials-after-indirect-live.png) | ![After indirect ref](images/materials-after-indirect-ref.png) |
| Without emissive (`FLIP = 0.0362`, down from `0.0543`) | ![After no-emissive live](images/materials-after-no-emissive-live.png) | ![After no-emissive ref](images/materials-after-no-emissive-ref.png) |

### 3.1 Per-Material Improvement (`materials-after`, `64 spp`, `mean = 0.0341`)

| Material | Before FLIP | After FLIP | Change | After Live `Y` vs Ref `Y` |
|---|---:|---:|---:|---|
| lime-plaster floor | `0.0630` | **`0.0356`** | `-43.5%` | `0.620` vs `0.615` |
| lime-plaster back wall | `0.0361` | **`0.0271`** | `-24.9%` | `0.616` vs `0.616` |
| polished brass sphere | `0.1433` | **`0.1327`** | `-7.4%` | `0.531` vs `0.554` |
| raw oak sphere | `0.1119` | **`0.0991`** | `-11.4%` | `0.390` vs `0.397` |

### 3.2 All Nine Demos — Floor Verification (`site/realism-floor.txt`)

No other demo's floor was raised; every canonical demo improved alongside `materials`:

| Demo | Old Floor | Ratcheted Floor | Baseline (`16 spp`) | After Fixes (`16 spp`) | Status |
|---|---:|---:|---:|---:|---|
| `flagship-room` | `0.10` | **`0.09`** | `0.0966` | **`0.0885`** | pass (ratcheted) |
| `walk` | `0.10` | **`0.07`** | `0.0645` | **`0.0627`** | pass (ratcheted) |
| `house` | `0.15` | `0.15` | `0.1442` | **`0.1421`** | pass (improved) |
| **`materials`** | `0.08` | **`0.05`** | `0.0532` | **`0.0380`** | **pass (ratcheted)** |
| `shadows` | `0.08` | **`0.06`** | `0.0574` | **`0.0555`** | pass (ratcheted) |
| `indirect` | `0.15` | **`0.09`** | `0.1280` | **`0.0799`** | pass (ratcheted) |
| `camera` | `0.14` | **`0.12`** | `0.1158` | **`0.1157`** | pass (ratcheted) |
| `circuit-3d` | `0.07` | **`0.04`** | `0.0559` | **`0.0318`** | pass (ratcheted) |
| `physics` | `0.08` | **`0.05`** | `0.0509` | **`0.0335`** | pass (ratcheted) |
