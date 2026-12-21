---
title: "perf -- Checked against real measurements, not only our own path tracer: measured gloss from EPFL, a second ColorChecker instrument, and honest Cornell rows"
mode: ui
createdAt: "2026-12-21T21:10:29Z"
prefix: "perf"
order: 30
source: manual
---

## Summary

The status page's "Checked against the real world" rows for rendering (Cornell box and ColorChecker) only ever test **flat, matte** surfaces. Every glossy, satin or metallic highlight in the demos is checked only against our own path tracer, so if both shared the same mistake nobody would notice. Two of the four existing rows also have problems: the `box.rgbe` row calls Cornell's image a "Radiance Photograph" and a "calibrated Cornell HDR measurement", but it is a synthetic render (the crate's own docs call it "synthetic HDR reference"), and all four rows link to tests that do not exist.

After this plan, the status page will show:
- The matte rows, correctly labelled, linking to tests that run.
- A new "Measured gloss" group. Four real materials whose reflectance was measured by a gonio-photometer at EPFL are compared with the renderer's GGX shading model, using real angles and real numbers. Each row shows how far our highlight is from the measured one.
- A second, independent measurement of the ColorChecker: X-Rite's own published L\*a\*b\* values for charts made after November 2014, under D50. The chart is then scored against two instruments, not one.

Nothing new is downloaded when the site is built or loaded, and no demo gets heavier. The measured data is pulled once by a developer tool, pinned by SHA-256, and reduced to a few hundred numbers committed as Rust constants with their licence and source.

## Key Decisions

- **Derived numbers only, never the raw datasets.** This follows `fit_material_fetch.rs` and the completed `procedural-materials-fitted-to-photographs-cc0-scans-as-calibration-not-assets`.
  - An `xtask` fetches each source into a gitignored cache and checks a pinned SHA-256 using `repo_rules::scanned_assets::sha256_hex`.
  - It writes the reduced tables into a committed `*_data.rs` file with a provenance header: URL, hash, licence and retrieval date.
  - Builds and tests never touch the network.
- **Datasets: what is in, what is out, and how sure we are.**

  | Dataset | Use | Licence | Confidence |
  |---|---|---|---|
  | **RGL Material Database**, EPFL (Dupuy & Jakob 2018, <https://rgl.epfl.ch/materials>) | Measured isotropic BRDFs, the gloss benchmark | CC0. The FAQ says "Unless otherwise noted, all material data is licensed under the Creative Commons Zero (CC0) license." | High on the licence. The fetch step must re-check each chosen material for an "otherwise noted" exception. Medium on the file layout (`.bsdf` tensor format, read through the published powitacq reader description); the first implementation step confirms it before any numbers are committed. |
  | **X-Rite ColorChecker Classic, after Nov 2014, CIELAB D50** (<https://www.xrite.com/service-support/new_color_specifications_for_colorchecker_sg_and_classic_charts>) | Second-instrument chart target | No explicit licence from X-Rite. We take the 24 × 3 numbers as redistributed in `colour-science/colour` (`DATA_COLORCHECKER24_AFTER_NOV2014`, BSD-3-Clause), the same route the Ohta spectra already use. | Medium. These are factual measurements in a BSD-3 project, but X-Rite's own terms are unstated. Mark it in the provenance header. |
  | **Cornell PCG CCD camera measurements of the real box** (Pattanaik, Ferwerda, Torrance & Greenberg 1997, doi:10.2352/CIC.1997.5.1.art00049) | The true "real photograph" test, through narrow-band filtered CCD images | Unknown. Cornell's 2005 lab page says the data is "available for researchers", but no download link or licence was found. | Low. **Follow-up only**, after emailing Cornell PCG for the data and written redistribution terms for derived region means. |
  | **MERL 100 BRDFs** (Matusik et al. 2003) | Not used | Conflicting terms. The bundled MERL notice says research/academic use only; the newer Zenodo deposit (doi:10.5281/zenodo.8101680) says CC-BY-SA-4.0, and share-alike could attach to embedded derived tables. | **Excluded** until MERL's notice is confirmed to be superseded. |
  | **Cube+ / Cube++ / Gehler-Shi** raw photographs | Not in this milestone | Cube++ on Zenodo is CC BY 4.0, but it holds a SpyderCube, not a ColorChecker. The Cube+ and Gehler-Shi licences could not be confirmed (the FER page returned 403). | Low. Named as a possible later white-balance check only. |

- **Measured 2026-12-21: `https://www.graphics.cornell.edu/online/box/*` now returns 302 to `bowers.cornell.edu/program-computer-graphics`.**
  - The current citations in `ground_truth.rs::sources_cited`, the capability TOML and `realism_ground_truth_validation.rs` all point at a dead page.
  - This plan adds the Internet Archive snapshot `20240128054929`, which `cornell_data.rs` says it was verified against, as the primary link, and keeps the original URL as the historical citation.
- **Gloss is compared in the material's own frame, not as rendered pixels.**
  - For each measured material, a fixed in-plane grid is evaluated: incidence θi ∈ {0°, 15°, 30°, 45°, 60°, 75°} × outgoing θo ∈ −80°…80° in 10° steps, at three bands integrated to linear sRGB under D65.
  - We first fit a `Material` (base colour, roughness, metallic/F0) to the measured table. The fit is a deterministic coarse-to-fine grid search, with no RNG.
  - We then report the remaining error of `simbiguity_render::brdf::brdf_in_frame` and of the path tracer's `trace/bsdf.rs` sampling. This scores the *model's ability* to reproduce real gloss, which is what every demo's shader inherits. GPU-to-Rust shader parity is already proven by `every-shader-checked-against-its-rust-model-p0-pbr-and-composite-first`.
- **Speed guard.** The new evaluation runs in the existing `budgets` CI step (`scripts/check-all.sh budgets`), not in default `cargo test`.
  - It adds 0 bytes to `site/pkg`: `simbiguity-reference` is a dependency only of `xtask` and the umbrella crate's `reference` feature, and a repo rule asserts that no `*-wasm` crate pulls it in.
  - The per-material evaluation is guarded with `measure_interleaved_ratio` and `check_ratio_budget`, never with wall-clock milliseconds.
- **Floors start at the measured value plus 10 % margin and ratchet**, as in `site/realism-floor.txt` today. They are reported as `target`, because the exact figures depend on what the fit achieves.
- **Follow-ups (not in this milestone):**
  - The Cornell CCD comparison, once data and terms are obtained.
  - Scoring the actual WebGPU/WebGL2 readback of a ColorChecker scene through `scripts/realism/capture-demo.js`, after `perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them` lands its derived capture poses.
  - Anisotropic RGL materials (brushed metal, satin), once the renderer has an anisotropic lobe to test.

## Implementation

### 1. Make the existing ground-truth rows honest and resolvable

**File**: `xtask/src/realism_ground_truth_validation.rs`

Fix `SPECS`:
- `proves`:
  - `cornell-box` and `cornell-box-rgbe` → `ground_truth::cornell::tests::cornell_box_matches_measurement` (the test at `crates/simbiguity-reference/src/ground_truth/cornell.rs` line 862)
  - `colorchecker-A` → `ground_truth::colorchecker::tests::colorchecker_under_a_delta_e`
  - `colorchecker-D65` → `ground_truth::colorchecker::tests::colorchecker_under_d65_delta_e`
- `dataset`: `src/ground_truth/cornell_data.rs` → `crates/simbiguity-reference/src/cornell_data.rs`, and the same fix for `colorchecker_data.rs`.
- Rename the `cornell-box-rgbe` row to "Cornell Box (vs Cornell's published synthetic box.rgbe render)" and remove the words "photograph" and "measurement" from its title and note.
- Switch `ref_url` to the archived snapshot URL.

Add a test, `ground_truth_rows_cite_real_tests_and_files`. For every `SPECS` row it checks two things:
- the `proves` path names a `fn` that exists under `crates/simbiguity-reference/src`;
- the `dataset` file exists.

Mirror the URL change in `crates/simbiguity-reference/capabilities/physical-ground-truth-calibration-cornell-box-colorchecker.toml` and in `ground_truth.rs::sources_cited`.

### 2. Pinned fetch and reduction tool for measured BRDFs

**New file**: `xtask/src/measured_brdf_fetch.rs`

Add `cargo xtask measured-brdf --cache <dir>`. Model it on `fit_material_fetch.rs`, which shells out to `curl`. For each entry of a pinned list (RGL material id, URL, SHA-256, licence string), the tool:
1. downloads the file into the cache;
2. refuses to continue on a hash mismatch;
3. parses the isotropic `.bsdf` tensor with a hand-written reader (no dependencies);
4. writes `crates/simbiguity-reference/src/measured_brdf_data.rs`.

Proposed first four materials, confirmed against the RGL catalogue in this step:
- a glossy paint or plastic (dielectric, low roughness);
- a matte/rough paint;
- an isotropic metal (e.g. gold or aluminium);
- a satin or semi-gloss.

Each gets 6 × 17 in-plane samples × 3 linear-sRGB channels, about 306 numbers. The tool is never run by `cargo test`. Tests cover the tensor reader on a small synthetic fixture built in the test, plus hash-mismatch rejection.

### 3. Committed measured-gloss data

**New file**: `crates/simbiguity-reference/src/measured_brdf_data.rs`

Add `pub const MEASURED_BRDFS: [MeasuredBrdf; 4]`. Each `MeasuredBrdf` holds `name`, `source_url`, `sha256`, `licence: "CC0-1.0"`, `theta_i_deg`, `theta_o_deg` and `rgb: [[[f64;3];17];6]`. The module doc teaches what a BRDF is and how a gonio-photometer measures one.

Data tests:
- every value is finite and ≥ 0;
- the matte material's in-plane values at θi = 0° stay within ±25 % of their mean, showing it is close to Lambertian;
- the glossy material's peak sits within ±10° of the mirror direction θo = −θi, because highlights point the way a mirror would.

Register the module in `crates/simbiguity-reference/src/lib.rs`.

### 4. Gloss benchmark against the shading model

**New file**: `crates/simbiguity-reference/src/ground_truth/measured_brdf.rs`

`pub fn evaluate_measured_brdf(index: usize) -> MeasuredBrdfReport`:
1. Fit `Material { base_color, roughness, metallic }` to the table with a deterministic three-level grid search, minimising log-space RMSE. Log space stops the highlight peak from swamping the diffuse tail.
2. Evaluate `simbiguity_render::brdf::brdf_in_frame` at every grid point.
3. Report three numbers:
   - `log_rmse`;
   - `peak_angle_error_deg`, how far off the highlight is;
   - `delta_e_45_0`, the CIEDE2000 colour error at the colorimetric 45°/0° geometry, reusing `ground_truth::xyz_to_lab_scaled`.

Re-export it from `ground_truth.rs`.

Tests:
- a synthetic table generated from `brdf_in_frame` itself must be fitted back with `log_rmse` < 1e-3, which shows the fitter works;
- each real material meets its floor.

Add a ratio-guard test against a reference loop of plain `ggx_d` evaluations, and list it in `crates/simbiguity-reference/timing-inventory.toml` (new file).

### 5. Second-instrument ColorChecker target (X-Rite 2014, D50)

**File**: `crates/simbiguity-reference/src/colorchecker_data.rs`

- Add `XRITE_2014_LAB_D50: [[f64;3]; 24]`, with a provenance header naming the BSD-3-Clause route through colour-science and the unstated X-Rite terms.
- Add `Spectrum::d50()` to `crates/simbiguity-colour/src/spectrum.rs`, built from the CIE daylight basis S0/S1/S2 at CCT 5003 K (CIE 15:2004, already cited).
- Add `Illuminant::D50` in `crates/simbiguity-reference/src/ground_truth/colorchecker.rs`.

Tests:
- `d50_white_point_matches_cie`: x = 0.3457, y = 0.3585 within 5e-4;
- `ohta_vs_xrite_2014_spread`: reports the agreement between the two instruments under D50. Expect a non-zero spread, because X-Rite changed colorants in Nov 2014. This is the documented gap between the two physical charts.
- `colorchecker_d50_vs_xrite_2014`: the path-traced 8-band chart against X-Rite's measured L\*a\*b\*.

### 6. Floors, citations, status rows and the zero-bytes rule

**File**: `site/realism-floor.txt`

Add these floors:
- `colorchecker-D50-xrite2014 deltaE`;
- `measured-brdf-<name> log_rmse` and `measured-brdf-<name> deltaE` for each of the four materials.

**File**: `xtask/src/realism_ground_truth.rs`

Extend `evaluate_ground_truth_target`, add the new `SPECS` rows in `realism_ground_truth_validation.rs`, and add the RGL and X-Rite URLs to `sources_cited` and a new `crates/simbiguity-reference/capabilities/measured-gloss-rgl-brdf.toml`.

Add the repo rule `reference_crate_not_in_any_wasm` in `repo-rules/src/architecture_tests.rs`. It parses every `crates/*-wasm/Cargo.toml` and fails if `simbiguity-reference` appears.

## Reused existing code

- `crates/simbiguity-reference/src/ground_truth.rs`: `xyz_to_lab_scaled`, `linear_rgb_to_lab`, `d65_surface_linear_rgb`, `sources_cited`.
- `crates/simbiguity-reference/src/ground_truth/colorchecker.rs`: `build_colorchecker_scene`, `evaluate_colorchecker`, `Illuminant`.
- `crates/simbiguity-render/src/brdf.rs`: `brdf_in_frame`, `ggx_d`, `smith_g`, `schlick_f`, `alpha`. `crates/simbiguity-render/src/trace/bsdf.rs`.
- `crates/simbiguity-colour/src/cie.rs`: `surface_xyz`, `white_point`. `Lab`/CIEDE2000 from `simbiguity-colour`.
- `crates/simbiguity-colour/src/metals.rs`: measured n,k for the metal fit's F0 sanity check.
- `xtask/src/fit_material_fetch.rs`: curl-into-cache pattern. `repo_rules::scanned_assets::{sha256_hex, is_valid_sha256_hex}` for pinning.
- `xtask/src/realism_ground_truth.rs` and `realism_ground_truth_validation.rs`: floor checks and status rows already rendered by `site/status/validation-section.js`.
- `simbiguity_core::timing::{measure_interleaved_ratio, check_ratio_budget}`.
- Completed plans built on:
  - `ground-truth-from-the-real-world-the-cornell-box-and-a-colorchecker-against-published-measurements`;
  - `true-metal-colours-and-thin-film-interference-from-measured-optical-constants`;
  - `procedural-materials-fitted-to-photographs-cc0-scans-as-calibration-not-assets`;
  - `perf--run-the-reference-convergence-renders-in-their-own-ci-step`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| ground_truth_rows_cite_real_tests_and_files | 0 unresolved proves/dataset paths | exact | required | Today 4 of 4 rows point at missing tests |
| sources_cited | 0 uncited datasets | exact | required | Now includes RGL, X-Rite 2014 and the archived Cornell URL |
| reference_crate_not_in_any_wasm | 0 wasm crates depend on simbiguity-reference | exact | required | Speed guard: 0 bytes added to site/pkg |
| measured_brdf_fit_recovers_synthetic_ggx | ≤ 0.001 log_rmse | exact | required | Proves the fitter before trusting real fits |
| glossy_peak_near_mirror_direction | ≤ 10 degrees | exact | required | Data sanity on the measured table |
| d50_white_point_matches_cie | 0.3457, 0.3585 | ±0.0005 | required | CIE 15:2004 D50 chromaticity |
| measured_brdf_log_rmse | ≤ 0.35 per material | ±10% | target | Isotropic GGX vs real gloss; set from first run |
| measured_brdf_delta_e_45_0 | ≤ 3.0 | ±10% | target | 45°/0° colour of each measured material |
| colorchecker_d50_vs_xrite_2014 | ≤ 4.0 mean ΔE00 | ±10% | target | Includes the real Ohta-vs-2014 colorant shift |
| ohta_vs_xrite_2014_spread | ≥ 0.5 mean ΔE00 | ±0.5 | advisory | Documents the inter-instrument gap; not a defect |
| measured_brdf_eval_ratio | ≤ 3.0 × ggx_d reference loop | ±0.3 | target | Interleaved ratio guard, no wall-clock ms |

## Scenarios to Demonstrate

- **Status page, "Checked against the real world": rendering group.**
  - The Cornell `box.rgbe` row is labelled as Cornell's synthetic render, not a photograph.
  - Each of the four existing rows opens a test that exists.
  - The Cornell link goes to the archived page.
- **Status page, new "Measured gloss" rows.**
  - Four EPFL-measured materials, each with its log-RMSE and ΔE against its floor and a CC0 source link.
  - One failing state where a deliberately loosened GGX roughness pushes the glossy material over its floor.
- **Status page, ColorChecker under D50.**
  - Our chart against X-Rite's 2014 measurement, with the Ohta-vs-X-Rite instrument spread shown alongside as context.