# Walkable House Demo (`house`) — Realism Error Breakdown & Physical Fixes

This document attributes the starting live-vs-reference FLIP perceptual error of the walkable 10-room house demo (`simbiguity-house-wasm`, `site/demos/house/`), records the physical fixes applied in order of error contributed, and verifies the ratcheted floor in `site/realism-floor.txt`.

## Summary

| Metric | Starting Baseline (`house-before`) | After Fixes (`house-after`) | Target / Floor |
|---|---|---|---|
| `site/realism-floor.txt` `house flip` | `0.56` | **`0.15`** | ≤ `0.15` |
| Measured FLIP (`128×80`, `16 spp`, `xtask realism`) | `0.2937` | **`0.1442`** | ≤ `0.15` |
| Measured FLIP (`128×80`, `32 spp`, `xtask realism-breakdown`) | `0.2792` | **`0.1388`** | ≤ `0.15` |
| Direct-only FLIP (`128×80`, `32 spp`) | `0.0000` (both black: `0.0000` luma) | **`0.0000`** (`0.2803` vs `0.2803` luma) | `0.0000` |
| Indirect-only FLIP (`128×80`, `32 spp`) | `0.4315` (`0.1886` vs `0.0000` luma) | **`0.1877`** (`0.4385` vs `0.4216` luma) | — |
| Without-emissive FLIP (`128×80`, `32 spp`) | `0.4315` (`0.1886` vs `0.0000` luma) | **`0.1473`** (`0.5504` vs `0.5362` luma) | — |
| Material-index mismatch (`render_live` vs `TraceScene`) | `10.0%` | **`0.0%`** | `0.0%` |
| Mean linear RGB (`live` vs `ref`) | `[0.0771, 0.0347, 0.0104]` vs `[0.0919, 0.0719, 0.0533]` | **`[0.4620, 0.2980, 0.1359]`** vs **`[0.4617, 0.2960, 0.1353]`** | match |
| White balance ratio (`live/ref`, norm `G = 1`) | `R=1.739, G=1.000, B=0.405` | **`R=0.994, G=1.000, B=0.998`** | `1.000` |
| Best scalar exposure scale `k` | `1.202` (FLIP worsens to `0.3027`) | **`0.998`** (FLIP `0.1392`) | `1.000` |
| Reference two-seed convergence | `0.08097` @ `256 spp` (`64×40`, not converged) | **`0.00980`** @ `10240 spp` (`32×20`, seed 0 vs 1) | ≤ `0.01` |

Reproduce the full breakdown at any time with:

```sh
cargo run --release -p xtask -- realism-breakdown house --out-dir docs/realism/images --prefix house-after --samples 32
```

---

## 1. Starting Error Breakdown (`house-before`, Unmodified Baseline)

Rendered at `128×80`, `32 spp` before any fixes.

| Live (`house-before-live.png`) | Path-Traced Reference (`house-before-ref.png`) | FLIP Heatmap (`house-before-flip.png`) |
|---|---|---|
| ![Baseline live](images/house-before-live.png) | ![Baseline reference](images/house-before-ref.png) | ![Baseline FLIP heatmap](images/house-before-flip.png) |

### 1.1 Attribution by Image Region (Top 10 Regions, 8×5 Grid of 16×16 px Tiles)

The top 10 tiles account for **41.4%** of total frame FLIP error (`mean = 0.2792` at `32 spp`, `0.2937` at `16 spp`):

| Rank | Tile `[x0..x1, y0..y1]` | Mean FLIP | Share of Total | Live Luma (`Y`) | Ref Luma (`Y`) | What the Region Shows |
|---:|---|---:|---:|---:|---:|---|
| 1 | `[64..80, 0..16]` | `0.8192` | `7.3%` | `0.325` | `0.823` | room 0 pendant drum shade (69%), room 0 ceiling (27%) |
| 2 | `[48..64, 0..16]` | `0.8190` | `7.3%` | `0.325` | `0.823` | room 0 pendant drum shade (69%), room 0 ceiling (27%) |
| 3 | `[96..112, 64..80]` | `0.5512` | `4.9%` | `0.370` | `0.108` | room 0 brass sphere (tabletop) (84%), room 0 north/south wall (9%) |
| 4 | `[80..96, 64..80]` | `0.3744` | `3.4%` | `0.241` | `0.087` | room 0 table (63%), room 0 brass sphere (tabletop) (21%) |
| 5 | `[64..80, 16..32]` | `0.3720` | `3.3%` | `0.187` | `0.169` | room 1 doorway lintel (35%), room 1 east/west wall (30%) |
| 6 | `[48..64, 16..32]` | `0.3673` | `3.3%` | `0.185` | `0.175` | room 1 doorway lintel (35%), room 1 east/west wall (30%) |
| 7 | `[64..80, 48..64]` | `0.3569` | `3.2%` | `0.281` | `0.105` | room 1 east/west wall (44%), room 1 floorboards (19%) |
| 8 | `[48..64, 48..64]` | `0.3239` | `2.9%` | `0.311` | `0.150` | room 1 east/west wall (50%), room 1 floorboards (34%) |
| 9 | `[80..96, 48..64]` | `0.3232` | `2.9%` | `0.235` | `0.091` | room 1 east/west wall (51%), room 0 brass sphere (tabletop) (29%) |
| 10 | `[0..16, 16..32]` | `0.3209` | `2.9%` | `0.088` | `0.133` | room 0 north/south wall (100%) |

### 1.2 Attribution by Light Path (Baseline)

Isolating direct light, indirect bounce, and emissive surfaces exposes the structural failure immediately:

| Isolated Pass | Live Mean Luma | Ref Mean Luma | FLIP Error | Diagnosis |
|---|---:|---:|---:|---|
| Full frame | `0.242` | `0.298` | `0.2792` | Severe material mismatch, 100% direct-light blockage, wall-trapped probes |
| Direct-only (shadowed) | **`0.0000`** | **`0.0000`** | `0.0000` | **100% of direct light from all 10 IES lamps was occluded** (`live unshadowed luma = 0.3335`) |
| Indirect-only | `0.1886` | **`0.0000`** | `0.4315` | Reference had zero indirect light because direct lamps were blocked at every bounce; live probes were half-blackened by wall-embedded probes |
| Without emissive | `0.1886` | **`0.0000`** | `0.4315` | Reference was 100% black without emissive surfaces (all visible light came solely from the 4.5-emissive drum shade mesh!) |
| Material-index parity | — | — | `10.0%` mismatched | `build_material_to_node_map` promoted IES sphere lights that `TraceScene::from_scene` did not promote, shifting `mat_to_node` by 1 per room |

| Pass | Live | Reference |
|---|---|---|
| Direct-only | ![Baseline direct live](images/house-before-direct-live.png) | ![Baseline direct ref](images/house-before-direct-ref.png) |
| Indirect-only | ![Baseline indirect live](images/house-before-indirect-live.png) | ![Baseline indirect ref](images/house-before-indirect-ref.png) |
| Without emissive | ![Baseline no-emissive live](images/house-before-no-emissive-live.png) | ![Baseline no-emissive ref](images/house-before-no-emissive-ref.png) |

### 1.3 Attribution by Setting (Exposure, White Balance, Tone Curve)

| Setting | Live | Reference | Difference |
|---|---|---|---|
| Camera `EV100` | `3.000` (`exposure = 0.104167`) | `3.000` (`exposure = 0.104167`) | `0.000` (identical) |
| Tone curve & encoding | AgX filmic + sRGB | AgX filmic + sRGB | Identical |
| Mean linear RGB | `[0.0771, 0.0347, 0.0104]` | `[0.0919, 0.0719, 0.0533]` | Live heavily brown-shifted (`B` 5× too low) |
| White balance ratio (`live/ref`, norm `G=1`) | `R=1.739, G=1.000, B=0.405` | `1.000, 1.000, 1.000` | Caused by Room 0–9 material index shift + unlit shade occlusion, not WB settings |
| Best scalar exposure fit | `k = 1.202` → FLIP `0.3027` | — | **Worse** than unscaled `0.2792`, proving the error is structural, not exposure |

---

## 2. Root Causes & Physical Fixes (Ordered by Error Contributed)

Every fix below is strictly physical (zero fill lights, zero hand-tuned exposure, zero changes moving the reference toward the live renderer):

1. **Material-index misalignment in `simbiguity-reference` (`14.6%` of baseline FLIP on the drum shade + scrambled Rooms 1–9):**
   - *Cause:* `build_material_to_node_map` in `crates/simbiguity-reference/src/render.rs` marked bulb nodes as promoted for *any* `LightSource::Area`, whereas `TraceScene::from_scene` only promotes `LightSource::Area { shape: LightShape::Sphere { .. }, ies: None, .. }`. Because all 10 `house` pendant lamps carry `ies: Some(shade_ies)`, `mat_to_node` drifted by one node per room: Room 0's drum shade received the dark grey lamp-cord material (`live_Y = 0.325` vs `ref_Y = 0.823`, FLIP `0.819`), and Rooms 1–9 rendered with wrong materials through the doorway vista.
   - *Fix:* Matched `build_material_to_node_map` to `TraceScene::from_scene`'s exact promotion rules (`shape: Sphere`, `ies: None`). Material mismatch dropped from `10.0%` to `0.0%`.

2. **100% direct-light self-occlusion of IES luminaires in `TraceScene` (blocked all 10 lamps in both `PhotoRenderer` and `render_live`, preventing reference convergence):**
   - *Cause:* When `LightSource::Area { shape: Sphere, ies: Some(_), .. }` is kept as an analytic IES light in `TraceScene::from_scene`, the coincident `Shading::Unlit` + `emissive > 0` bulb and drum-shade shells remained in the triangle BVH as shadow casters. Every shadow ray originating outside the pendant hit the bulb/shade shell immediately (`direct_only` luma = `0.0000` vs `0.3335` unshadowed), blocking 100% of direct lighting and forcing the path tracer to rely exclusively on indirect emissive-mesh hits (causing `0.08097` two-seed noise even at `256 spp`).
   - *Fix:* Added per-material `casts_shadow` tracking to `TraceScene` (`crates/simbiguity-render/src/trace/scene.rs`), mirroring `shadow_pass::casts_shadow` and `indirect_scene.rs::lamp_glass`: meshes with `Shading::Unlit` and `emissive > 0.0` remain visible to camera and reflection rays without occluding direct light shadow rays. Direct-only luma rose from `0.0000` to `0.2803` with `direct_only_flip = 0.0000`.

3. **Double-counted PBR emissive drum shade in `simbiguity-house-wasm` (450-nit inner-shade fireflies & 2× probe over-brightening):**
   - *Cause:* `furnishing.rs` gave the drum shade `Material::emissive([0.96, 0.86, 0.68], 0.92, 4.5)` — a 96%-albedo PBR cylinder placed 21 cm from an 800 lm IES lamp whose `IesProfile::drum_shade()` already accounts for internal shade bounce and linen transmission. Once direct rays were unblocked, the 800 lm lamp struck the inner face of the cylinder (`~450 nits`), double-counting bounce energy in both `PhotoRenderer` and `GiScene`.
   - *Fix:* Changed `shade_mat` in `crates/simbiguity-house-wasm/src/furnishing.rs` to `Material::unlit([0.96, 0.86, 0.68]).with_emissive(1.0)` (matching `indirect_scene.rs::lamp_glass`), letting the IES profile carry the physical luminaire output while the shade glows cleanly at its display luminance.

4. **Wall-trapped & asymmetric multi-room irradiance probes in `Probes::auto_for_level` (`crates/simbiguity-render/src/probes.rs`):**
   - *Cause:* `Probes::auto_for_level` previously delegated multi-room levels directly to `Probes::auto_for_bounds` (`ProbeGrid::spanning` on the outer union box `20 × 2.6 × 8 m`). That placed a `7 × 2 × 3 = 42` probe grid whose middle `z = -4.000` plane landed dead-center inside the solid `0.10 m` interior dividing wall `z ∈ [-4.05, -3.95]`, turning 14/42 probes pitch-black and creating dark blotches on the walls in both the live WebGL2 preview and `render_live`. Furthermore, non-cell-aligned grids placed probes asymmetrically behind wall-hugging furniture on one side while leaking neighbouring rooms' cooler paint across dividing walls on the other.
   - *Fix:* Updated `Probes::auto_for_level` for multi-room levels (`level.cells.len() > 1`) to detect interior dividing wall planes and place a cell-aligned, wall-clearing probe grid (`10 × 3 × 4` for the 5×2 house: 2 symmetric probes per room along `x` and `z`, 3 vertical layers at floor/mid/ceiling), keeping every probe cleanly inside open room air.

5. **Specular environment & screen-space mirror reflections in `simbiguity-reference` (`4.9%` of baseline FLIP on polished brass spheres):**
   - *Cause:* `shade_indirect_ambient` in `crates/simbiguity-reference/src/render.rs` evaluated probe irradiance only along the surface normal `n`, omitting `site/js/shaders/ssr.frag`'s mirror-direction probe lookup `r = reflect(-v, n)` and 1-bounce specular reflection when `scene.screen_gi.reflections` is active. Polished brass spheres (`roughness = 0.22`) appeared matte yellow-brown instead of reflecting the warm room and lamp.
   - *Fix:* Added mirror-direction probe irradiance lookup and smooth-surface (`roughness < 0.35`) 1-bounce reflection blending in `shade_indirect_ambient`, matching `ssr.frag`.

---

## 3. After Fixes (`house-after`)

Rendered at `128×80`, `32 spp` after all five fixes:

| Live (`house-after-live.png`) | Path-Traced Reference (`house-after-ref.png`) | FLIP Heatmap (`house-after-flip.png`) |
|---|---|---|
| ![After live](images/house-after-live.png) | ![After reference](images/house-after-ref.png) | ![After FLIP heatmap](images/house-after-flip.png) |

| Pass | Live | Reference |
|---|---|---|
| Direct-only (`FLIP = 0.0000`) | ![After direct live](images/house-after-direct-live.png) | ![After direct ref](images/house-after-direct-ref.png) |
| Indirect-only (`FLIP = 0.1877`) | ![After indirect live](images/house-after-indirect-live.png) | ![After indirect ref](images/house-after-indirect-ref.png) |
| Without emissive (`FLIP = 0.1473`) | ![After no-emissive live](images/house-after-no-emissive-live.png) | ![After no-emissive ref](images/house-after-no-emissive-ref.png) |

### 3.1 Remaining Top 10 Regions (`house-after`, `32 spp`, `mean = 0.1388`)

| Rank | Tile `[x0..x1, y0..y1]` | Mean FLIP | Share | Live `Y` | Ref `Y` | Region |
|---:|---|---:|---:|---:|---:|---|
| 1 | `[16..32, 16..32]` | `0.2528` | `4.6%` | `0.556` | `0.483` | room 0 north/south wall (55%), room 1 east/west wall (26%) |
| 2 | `[32..48, 16..32]` | `0.2469` | `4.4%` | `0.577` | `0.526` | room 1 east/west wall (69%), room 0 ceiling (31%) |
| 3 | `[96..112, 16..32]` | `0.2269` | `4.1%` | `0.530` | `0.466` | room 0 north/south wall (55%), room 1 east/west wall (26%) |
| 4 | `[112..128, 64..80]` | `0.2232` | `4.0%` | `0.555` | `0.550` | room 0 north/south wall (78%), room 0 table (22%) |
| 5 | `[96..112, 48..64]` | `0.1988` | `3.6%` | `0.560` | `0.501` | room 0 north/south wall (61%), room 1 east/west wall (22%) |
| 6 | `[96..112, 32..48]` | `0.1958` | `3.5%` | `0.560` | `0.494` | room 0 north/south wall (62%), room 1 east/west wall (38%) |
| 7 | `[112..128, 0..16]` | `0.1923` | `3.5%` | `0.531` | `0.548` | room 0 ceiling (71%), room 0 north/south wall (29%) |
| 8 | `[0..16, 0..16]` | `0.1792` | `3.2%` | `0.544` | `0.558` | room 0 ceiling (71%), room 0 north/south wall (29%) |
| 9 | `[80..96, 16..32]` | `0.1742` | `3.1%` | `0.544` | `0.519` | room 1 east/west wall (69%), room 0 ceiling (31%) |
| 10 | `[96..112, 0..16]` | `0.1606` | `2.9%` | `0.552` | `0.593` | room 0 ceiling (100%) |

### 3.2 All Nine Demos — Floor Verification (`site/realism-floor.txt`)

No other demo's floor was raised; three demos improved alongside `house`:

| Demo | Committed Floor | Baseline (`16 spp`) | After Fixes (`16 spp`) | Status |
|---|---:|---:|---:|---|
| `flagship-room` | `0.10` | `0.0913` | `0.0966` | pass |
| `walk` | `0.15` | `0.0680` | `0.0645` | pass (improved) |
| **`house`** | `0.56` → **`0.15`** | `0.2937` | **`0.1442`** | **pass (ratcheted)** |
| `materials` | `0.18` | `0.0554` | `0.0532` | pass (improved) |
| `shadows` | `0.10` | `0.0562` | `0.0574` | pass |
| `indirect` | `0.18` | `0.1249` | `0.1280` | pass |
| `camera` | `0.15` | `0.1155` | `0.1158` | pass |
| `circuit-3d` | `0.08` | `0.0545` | `0.0559` | pass |
| `physics` | `0.10` | `0.0511` | `0.0483` | pass (improved) |
