# Indirect Light & Color-Bleeding Demo (`indirect`) — Realism Error Breakdown & Physical Fixes

This document attributes the starting live-vs-reference FLIP perceptual error of the two-room indirect-light demo (`simbiguity-render-wasm::indirect_scene`, `site/demos/indirect/`), records the physical fixes applied in order of error contributed, and verifies the ratcheted floor in `site/realism-floor.txt`.

## Summary

| Metric | Starting Baseline (`indirect-before`) | After Fixes (`indirect-after`) | Target / Floor |
|---|---|---|---|
| `site/realism-floor.txt` `indirect flip` | `0.15` | **`0.09`** | ≤ `0.10` |
| Measured FLIP (`128×80`, `16 spp`, `xtask realism`) | `0.1280` | **`0.0799`** (`-37.6%`) | ≤ `0.10` |
| Measured FLIP (`128×80`, `64 spp`, `Shot::Foyer`) | `0.1294` | **`0.0770`** (`-40.5%`) | ≤ `0.10` |
| Measured FLIP (`128×80`, `64 spp`, `Shot::Floor`) | `0.1348` | **`0.0903`** (`-33.0%`) | ≤ `0.10` |
| Direct-only FLIP (`128×80`, `64 spp`, `Shot::Foyer`) | `0.0000` (`0.2779` vs `0.2779` luma) | **`0.0000`** (`0.2779` vs `0.2779` luma) | `0.0000` |
| Indirect-only FLIP (`128×80`, `64 spp`, `Shot::Foyer`) | `0.2273` (`0.1172` vs `0.1687` luma) | **`0.1364`** (`0.1507` vs `0.1687` luma) | — |
| Without-emissive FLIP (`128×80`, `64 spp`, `Shot::Foyer`) | `0.1440` (`0.3391` vs `0.3650` luma) | **`0.0902`** (`0.3545` vs `0.3650` luma) | — |
| Material-index mismatch (`render_live` vs `TraceScene`) | `0.0%` | **`0.0%`** | `0.0%` |
| Mean linear RGB (`live` vs `ref`, `Shot::Foyer`) | `[0.3750, 0.1399, 0.0926]` vs `[0.4145, 0.1602, 0.1039]` | **`[0.4072, 0.1523, 0.0990]`** vs **`[0.4145, 0.1602, 0.1039]`** | match |
| White balance ratio (`live/ref`, norm `G = 1`, `Shot::Foyer`) | `R=1.036, G=1.000, B=1.021` | **`R=1.034, G=1.000, B=1.002`** | `1.000` |
| Best scalar exposure scale `k` (`Shot::Foyer`) | `1.065` (FLIP `0.1122`) | **`1.018`** (FLIP `0.0741`) | `1.000` |
| Reference two-seed convergence | `0.02240` @ `256 spp` (`128×80`) | **`0.00858`** @ `4096 spp` (`32×20`, seed 0 vs 1) | ≤ `0.01` |

Reproduce both camera shots at any time with:

```sh
cargo run --release -p xtask -- realism-breakdown indirect --out-dir docs/realism/images --prefix indirect-after --samples 64
cargo run --release -p xtask -- realism-breakdown indirect-floor --out-dir docs/realism/images --prefix indirect-floor-after --samples 64
```

---

## 1. Starting Error Breakdown (`indirect-before`, Unmodified Baseline)

Rendered at `128×80`, `64 spp` before any fixes.

### 1.1 Hero Shot (`Shot::Foyer`)

| Live (`indirect-before-live.png`) | Path-Traced Reference (`indirect-before-ref.png`) | FLIP Heatmap (`indirect-before-flip.png`) |
|---|---|---|
| ![Baseline indirect live](images/indirect-before-live.png) | ![Baseline indirect reference](images/indirect-before-ref.png) | ![Baseline indirect FLIP heatmap](images/indirect-before-flip.png) |

#### Attribution by Image Region (Top 10 Regions, 8×5 Grid of 16×16 px Tiles)

The top 10 tiles account for **48.5%** of total frame FLIP error (`mean = 0.1294` at `64 spp`, `0.1280` at `16 spp`), heavily concentrated in the doorway opening into the cream-walled hallway (`x ∈ [80..112], y ∈ [32..80]`):

| Rank | Tile `[x0..x1, y0..y1]` | Mean FLIP | Share of Total | Live Luma (`Y`) | Ref Luma (`Y`) | What the Region Shows |
|---:|---|---:|---:|---:|---:|---|
| 1 | `[80..96, 64..80]` | `0.5175` | `10.0%` | `0.284` | `0.465` | hallway cream wall (41%), foyer red wallpaper (34%) |
| 2 | `[96..112, 64..80]` | `0.4550` | `8.8%` | `0.306` | `0.446` | foyer red wallpaper (40%), hallway cream wall (33%) |
| 3 | `[80..96, 48..64]` | `0.4330` | `8.4%` | `0.533` | `0.686` | hallway cream wall (76%), foyer red wallpaper (24%) |
| 4 | `[96..112, 48..64]` | `0.3249` | `6.3%` | `0.405` | `0.482` | foyer red wallpaper (58%), hallway cream wall (42%) |
| 5 | `[80..96, 32..48]` | `0.2260` | `4.4%` | `0.338` | `0.383` | foyer red wallpaper (73%), hallway plaster ceiling (12%) |
| 6 | `[96..112, 32..48]` | `0.1574` | `3.0%` | `0.284` | `0.306` | foyer red wallpaper (90%), hallway plaster ceiling (5%) |
| 7 | `[48..64, 64..80]` | `0.1532` | `3.0%` | `0.128` | `0.147` | foyer red wallpaper (78%), foyer walnut floor (15%) |
| 8 | `[64..80, 64..80]` | `0.1445` | `2.8%` | `0.151` | `0.156` | foyer red wallpaper (77%), brass umbrella stand (19%) |
| 9 | `[0..16, 64..80]` | `0.1349` | `2.6%` | `0.147` | `0.136` | foyer red wallpaper (75%), walnut console table (19%) |
| 10 | `[64..80, 0..16]` | `0.1323` | `2.6%` | `0.488` | `0.537` | foyer plaster ceiling (92%), chandelier brass arms (5%) |

#### Attribution by Material / Surface Group (`Shot::Foyer`, Baseline)

Just **6.8%** of frame pixels (the hallway visible through the doorway) contributed **26.4%** of total frame FLIP error:

| Surface Group | Pixels | Frame % | Mean FLIP | Share of Total | Live `Y` | Ref `Y` |
|---|---:|---:|---:|---:|---:|---:|
| foyer red wallpaper | `5370` | `52.4%` | `0.1162` | `47.1%` | `0.187` | `0.194` |
| foyer plaster ceiling | `3797` | `37.1%` | `0.0811` | `23.2%` | `0.535` | `0.553` |
| hallway cream wall | `527` | `5.1%` | **`0.4875`** | **`19.4%`** | `0.569` | `0.768` |
| hallway walnut floor | `133` | `1.3%` | **`0.5685`** | **`5.7%`** | `0.273` | `0.528` |
| hallway plaster ceiling | `43` | `0.4%` | **`0.4017`** | **`1.3%`** | `0.724` | `0.866` |
| foyer walnut floor | `52` | `0.5%` | `0.1849` | `0.7%` | `0.139` | `0.173` |
| walnut console table | `102` | `1.0%` | `0.0942` | `0.7%` | `0.155` | `0.154` |
| brass umbrella stand | `48` | `0.5%` | `0.1495` | `0.5%` | `0.193` | `0.183` |
| foyer skirting board | `40` | `0.4%` | `0.1374` | `0.4%` | `0.370` | `0.397` |
| brass console spheres | `44` | `0.4%` | `0.1211` | `0.4%` | `0.252` | `0.274` |
| chandelier brass arms | `65` | `0.6%` | `0.0650` | `0.3%` | `0.745` | `0.735` |
| chandelier bulb (unlit) | `17` | `0.2%` | `0.0606` | `0.1%` | `0.841` | `0.841` |
| hall lamp shade (unlit) | `2` | `0.0%` | `0.3690` | `0.1%` | `0.840` | `0.856` |

#### Attribution by Light Path (`Shot::Foyer`, Baseline)

Direct lighting matched the reference to four decimal places (`0.0000` FLIP); **100% of the error resided in the indirect pass**:

| Isolated Pass | Live Mean Luma | Ref Mean Luma | FLIP Error | Diagnosis |
|---|---:|---:|---:|---|
| Full frame | `0.340` | `0.366` | `0.1294` | Hallway outside probe grid + grazing rough diffuse over-darkening |
| Direct-only (shadowed) | **`0.2779`** | **`0.2779`** | **`0.0000`** | Exact direct-light & shadow parity |
| Indirect-only | `0.1172` | `0.1687` | **`0.2273`** | Live indirect luma 30.5% below reference; hallway at hardcoded 4 lux ambient |
| Without emissive | `0.3391` | `0.3650` | `0.1440` | Emissive bulb/shade matches cleanly; indirect shortfall dominates |
| Material-index parity | — | — | `0.0%` | Every pixel resolves the identical material |

| Pass | Live | Reference |
|---|---|---|
| Direct-only (`FLIP = 0.0000`) | ![Baseline direct live](images/indirect-before-direct-live.png) | ![Baseline direct ref](images/indirect-before-direct-ref.png) |
| Indirect-only (`FLIP = 0.2273`) | ![Baseline indirect live](images/indirect-before-indirect-live.png) | ![Baseline indirect ref](images/indirect-before-indirect-ref.png) |
| Without emissive (`FLIP = 0.1440`) | ![Baseline no-emissive live](images/indirect-before-no-emissive-live.png) | ![Baseline no-emissive ref](images/indirect-before-no-emissive-ref.png) |

#### Attribution by Setting (Exposure, White Balance, Tone Curve)

| Setting | Live | Reference | Difference |
|---|---|---|---|
| Camera `EV100` | `4.000` (`exposure = 0.052083`) | `4.000` (`exposure = 0.052083`) | `0.000` (identical) |
| Tone curve & encoding | AgX filmic + sRGB | AgX filmic + sRGB | Identical |
| Mean linear RGB | `[0.3750, 0.1399, 0.0926]` | `[0.4145, 0.1602, 0.1039]` | Live 10–13% dark across all channels (hallway deficit + rough grazing diffuse) |
| White balance ratio (`live/ref`, norm `G=1`) | `R=1.036, G=1.000, B=1.021` | `1.000, 1.000, 1.000` | Slightly red-skewed because the unlit cream hallway lacked cool/neutral bounce |
| Best scalar exposure fit | `k = 1.065` → FLIP `0.1122` | — | Global exposure leaves 87% of FLIP intact; error is localized in the hallway & grazing rough surfaces |

### 1.2 Second Camera Shot (`Shot::Floor`, Baseline)

Looking down at the walnut floor and doorway spill (`128×80, 64 spp`) confirmed the same two culprits: hallway walls/floor (`0.46–0.54` FLIP) plus the foyer walnut floor (`0.1291` FLIP, `39.7%` of error share, missing cream spill through the doorway):

| Live (`indirect-floor-before-live.png`) | Reference (`indirect-floor-before-ref.png`) | FLIP Heatmap (`indirect-floor-before-flip.png`) |
|---|---|---|
| ![Baseline floor live](images/indirect-floor-before-live.png) | ![Baseline floor ref](images/indirect-floor-before-ref.png) | ![Baseline floor FLIP](images/indirect-floor-before-flip.png) |

---

## 2. Root Causes & Physical Fixes (Ordered by Error Contributed)

Every fix is physical and shared across all demos (no fill lights, no exposure shifts, no reference compromises):

1. **Uncovered hallway room in `indirect_scene::foyer_probes()` (`~38%` reduction in `indirect` FLIP):**
   - *Cause:* `foyer_probes()` in `crates/simbiguity-render-wasm/src/indirect_scene.rs` placed all `6 × 3 × 6 = 108` irradiance probes exclusively inside `FOYER` (`z ∈ [-6.0, 0.0]`), leaving `HALL` (`z ∈ [-10.0, -6.15]`, bright cream walls with a `1500 lm` lamp) completely outside `ProbeGrid::coverage()`. Every hallway surface fell back to hardcoded `ambient_lux = 4.0` instead of `~160 lux` of multi-bounce cream irradiance, causing `0.40–0.57` FLIP on hallway walls/floor/ceiling, starving Foyer probe rays entering the doorway of cream hall spill, and making `indirect_only` luma 30.5% dark.
   - *Fix:* Defined `pub const INTERIOR: Aabb` spanning both `FOYER` and `HALL` (`x ∈ [-2.5, 2.5], y ∈ [0.0, 3.0], z ∈ [-10.0, 0.0]`, capped at `y = 3.0` so top-layer probes sit cleanly inside both the 3.2 m foyer and 3.0 m hall while `coverage().max.y = 3.63 > 3.2` still covers the foyer ceiling) and placed the same `6 × 3 × 6 = 108` probes (`48` rays/probe = `5,184` rays/frame — zero probe or ray budget increase) across `INTERIOR`, clearing the dividing wall and every piece of furniture.

2. **Indirect diffuse over-darkening on grazing rough surfaces (`site/js/shaders/pbr.frag`, `crates/simbiguity-reference/src/render.rs`, `xtask/src/realism_breakdown_passes.rs`):**
   - *Cause:* Both `pbr.frag` and `render_live` multiplied indirect diffuse by `(1.0 - F(n·v))` instead of `(1.0 - E_spec)` where `E_spec = env_brdf(f0, roughness, n·v)`. At grazing angles on rough walls and floors (`n·v = 0.2, roughness = 0.85`), `F(n·v) = 0.354` whereas the true hemisphere-integrated specular reflectance is `~0.055`, suppressing indirect diffuse by 15–30% on the red wallpaper, walnut floor, and plaster ceiling.
   - *Fix:* Replaced `(1.0 - fv)` with `(1.0 - baseSpec)` in both `site/js/shaders/pbr.frag` and `crates/simbiguity-reference/src/render.rs` (plus `xtask/src/shader_parity_pbr_env.rs` and `realism_breakdown_passes.rs`), restoring physical energy conservation across all 9 canonical demos.

3. **Back-face `inside` detection for triangle meshes in `GiScene::cast` (`crates/simbiguity-render/src/probes/gi_scene.rs`):**
   - *Cause:* `GiScene::cast` hardcoded `inside: false` on triangle hits, so rays cast from inside closed meshes never triggered `RayHit::inside` (letting trapped probes leak bogus bounce light instead of backing off).
   - *Fix:* Detected back-face hits when `gn.dot(dir) > 0.0 && box.bounds.contains(origin)`. Alongside `indirect`, this shared fix cut `circuit-3d` FLIP by 43.1% and `physics` FLIP by 34.2%.

---

## 3. After Fixes (`indirect-after`)

Rendered at `128×80`, `64 spp` after all fixes:

### 3.1 Hero Shot (`Shot::Foyer`, `FLIP = 0.0770`)

| Live (`indirect-after-live.png`) | Path-Traced Reference (`indirect-after-ref.png`) | FLIP Heatmap (`indirect-after-flip.png`) |
|---|---|---|
| ![After indirect live](images/indirect-after-live.png) | ![After indirect reference](images/indirect-after-ref.png) | ![After indirect FLIP heatmap](images/indirect-after-flip.png) |

| Pass | Live | Reference |
|---|---|---|
| Direct-only (`FLIP = 0.0000`) | ![After direct live](images/indirect-after-direct-live.png) | ![After direct ref](images/indirect-after-direct-ref.png) |
| Indirect-only (`FLIP = 0.1364`, down from `0.2273`) | ![After indirect live](images/indirect-after-indirect-live.png) | ![After indirect ref](images/indirect-after-indirect-ref.png) |
| Without emissive (`FLIP = 0.0902`, down from `0.1440`) | ![After no-emissive live](images/indirect-after-no-emissive-live.png) | ![After no-emissive ref](images/indirect-after-no-emissive-ref.png) |

### 3.2 Second Camera Shot (`Shot::Floor`, `FLIP = 0.0903`, down from `0.1348`)

| Live (`indirect-floor-after-live.png`) | Reference (`indirect-floor-after-ref.png`) | FLIP Heatmap (`indirect-floor-after-flip.png`) |
|---|---|---|
| ![After floor live](images/indirect-floor-after-live.png) | ![After floor ref](images/indirect-floor-after-ref.png) | ![After floor FLIP](images/indirect-floor-after-flip.png) |

### 3.3 Per-Surface Improvement (`Shot::Foyer`, `64 spp`)

| Surface Group | Before FLIP | After FLIP | Change | After Live `Y` vs Ref `Y` |
|---|---:|---:|---:|---|
| hallway cream wall | `0.4875` | **`0.1670`** | `-65.7%` | `0.728` vs `0.768` |
| hallway walnut floor | `0.5685` | **`0.2808`** | `-50.6%` | `0.433` vs `0.528` |
| hallway plaster ceiling | `0.4017` | **`0.1119`** | `-72.1%` | `0.834` vs `0.866` |
| foyer red wallpaper | `0.1162` | **`0.0734`** | `-36.8%` | `0.192` vs `0.194` |
| foyer plaster ceiling | `0.0811` | **`0.0580`** | `-28.5%` | `0.539` vs `0.553` |
| brass umbrella stand | `0.1495` | **`0.1055`** | `-29.4%` | `0.212` vs `0.183` |
| brass console spheres | `0.1211` | **`0.1062`** | `-12.3%` | `0.257` vs `0.274` |

### 3.4 All Nine Demos — Floor Verification (`site/realism-floor.txt`)

Every single canonical demo improved; zero floors were raised:

| Demo | Old Floor | Ratcheted Floor | Baseline (`16 spp`) | After Fixes (`16 spp`) | Status |
|---|---:|---:|---:|---:|---|
| `flagship-room` | `0.10` | **`0.09`** | `0.0966` | **`0.0885`** | pass (ratcheted) |
| `walk` | `0.10` | **`0.07`** | `0.0645` | **`0.0627`** | pass (ratcheted) |
| `house` | `0.15` | `0.15` | `0.1442` | **`0.1421`** | pass (improved) |
| `materials` | `0.08` | **`0.05`** | `0.0532` | **`0.0380`** | pass (ratcheted) |
| `shadows` | `0.08` | **`0.06`** | `0.0574` | **`0.0555`** | pass (ratcheted) |
| **`indirect`** | `0.15` | **`0.09`** | `0.1280` | **`0.0799`** | **pass (ratcheted)** |
| `camera` | `0.14` | **`0.12`** | `0.1158` | **`0.1157`** | pass (ratcheted) |
| `circuit-3d` | `0.07` | **`0.04`** | `0.0559` | **`0.0318`** | pass (ratcheted) |
| `physics` | `0.08` | **`0.05`** | `0.0509` | **`0.0335`** | pass (ratcheted) |
