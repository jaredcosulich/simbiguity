---
title: "Checked against the real world: rivers, wildfire, quakes and glaciers validated against published measurements, shown on the status page"
mode: backend
createdAt: "2026-12-15T13:54:38Z"
source: manual
---

## Summary

Simbiguity already checks its *renderer* against the real world: `crates/simbiguity-reference` holds the published Cornell box spectra and the 24-patch ColorChecker data, `xtask/src/realism_ground_truth.rs` scores them in ΔE₀₀, and `site/realism-floor.txt` ratchets the floors (`cornell-box deltaE 2.50`, `colorchecker-A deltaE 1.50`, …). The *simulation* engines mostly check themselves against textbook formulas: the Ritter dam-break front (`dam_break_front_speed` in `crates/simbiguity-rivers/src/field.rs`), the Anderson FM1 spread rate (`fuel_model_1_spread_matches_behaveplus`), the analytic Glen slab (`slab_surface_velocity`), and a synthetic Gutenberg–Richter sample (`aki_b_value_of_gr_sample`). A formula check shows the code solves the equations it says it solves. It does not show those equations describe the world. This plan adds **validation against published real-world measurements** for four engines: a laboratory dam-break surge (rivers), the Anderson (1982) fuel-model spread table plus observed grassland fires (wildfire), real earthquake catalogues and USGS moments (quakes), and measured ice creep and borehole deformation (glaciers). Each dataset is small, committed as text with full provenance, and read by a `tests/validation.rs` in the engine's own crate, with no network at test time. The status page gets a new **"Checked against the real world"** section. It shows every check, rendering and simulation alike, as *measured vs published*, with the source and year, the error, and a pass or fail pill. The existing NOAA Boston tide test (`station_prediction_matches_published` in `crates/simbiguity-sky/src/tides.rs`) and the Cornell/ColorChecker rows appear there too.

## Key Decisions

- **Datasets live in the engine crate they validate, not in a shared crate.** `crates/simbiguity-reference` is a Layer-4 *Presentation* crate (FLIP, path tracing, Cornell/ColorChecker spectra). It depends on `simbiguity-render`, and `may_depend(Presentation, Engine)` is false in `repo-rules/src/architecture_tests.rs`, so it cannot call an engine. A new "validation" crate that depended on every engine would be an umbrella in disguise, and it would break "one concern per crate". So each engine gets:
  - `crates/<engine>/validation/<slug>.toml`: a per-entry manifest, the same pattern as `capabilities/` and `timing-inventory.toml`;
  - `crates/<engine>/validation/data/<slug>.csv`: the dataset;
  - `crates/<engine>/tests/validation.rs`: an integration test that reads the data with `include_str!`.

  *Alternative rejected:* putting datasets under `site/` or `xtask/`. The tests would then reach outside their crate, and the evidence would not ship with the crate on crates.io.
- **Measured values are pinned in the manifest and verified bit-exactly by the test.** Every engine is deterministic, so the measured number is a pure function of the code. Each manifest records `measured = <f64>`. The validation test computes the value, asserts that it matches the pin to `1e-12` relative, and asserts the published-agreement tolerance. The status page then reads the manifests directly, with no extra test run or log scraping, and a stale pin fails `cargo test`.
  - *Alternatives rejected:* printing `VALIDATION id=…` lines and parsing `--show-output` from `xtask site-report`'s `cargo test` run (`run_tests` in `xtask/src/main.rs`), which is fragile and noisy; and making xtask depend on every engine.
- **Provenance is enforced, not trusted.** Each CSV starts with `#` header lines, enforced by a repo-rules test:
  - `# source:` (authors, title, venue);
  - `# year:` (4 digits);
  - `# url:` (DOI or stable link);
  - `# table:` or `# figure:` (where in the paper);
  - `# method:` (`transcribed` or `digitised (tool, date)`);
  - `# licence:` (facts/data, fair-use excerpt, or public domain for USGS/NOAA);
  - `# units:`.

  Files are capped at 16 KiB. The rule from the ground-truth plan carries over: **never type data from memory.** Fetch the paper or report at implementation time and transcribe or digitise the cited table or figure. If a source can't be reached, stop and record what's missing; don't substitute a number.
- **Honest tolerances, two levels.** *Fidelity* checks reproduce a published model table, the same equations run by someone else, so they get tight tolerances. *Observation* checks compare against field or lab measurements, which have scatter and model-structure error (for example, shallow water has no vertical acceleration), so they get wide `target`/`advisory` bands and report the number. As in the Cornell plan, a large error is a **finding to report, not a reason to loosen**.
- **Tides and rendering are surfaced, not redone.** Boston NOAA July 2025 (RMS ≤ 0.05 m) and Cornell/ColorChecker (ΔE₀₀ floors) already exist. They get manifests pointing at their existing tests:
  - tides: `crates/simbiguity-sky/validation/noaa-boston-july-2025.toml`;
  - rendering: the ground-truth slugs from `site/realism-floor.txt`, evaluated by the existing `evaluate_ground_truth_target`.

  No new physics is added for either.
- **Choice of checks (verified against what each engine exposes):**
  - **Rivers:** `RiverField` runs a 1-cell-wide channel (`RiverField::new(nx, 1, …)` as in `dam_break_front_speed`) with Manning friction. The check compares it against **Martin & Moyce (1952)**, *Phil. Trans. R. Soc. A* 244:312–324, the collapse of a water column on a dry horizontal plane: dimensionless surge-front position vs dimensionless time for the square and 2:1 columns. Use the paper's own scaling (Z = x/a vs a T that is ∝ t·√(g/a); confirm the exact definition and the n² aspect factor from the paper before coding). Shallow water ignores vertical acceleration, so the early-time lag is not modelled; compare over the later-time window where the hydrostatic assumption is reasonable, and report the full curve.
  - **Wildfire:** `spread_rate(FuelModel::anderson(n), FuelMoisture::uniform_dead(0.08, …), 5 mi/h, 0)`. *Fidelity:* all 13 rows of **Anderson (1982) GTR-INT-122** spread rates (ch/h at 8 % dead moisture, 5 mi/h midflame, flat), extending today's FM1-only check. *Observation:* **Cheney, Gould & Catchpole (1993/1998)** Annaburroo grassland experiments (*Int. J. Wildland Fire* 3(1):31–44; 8(1):1–13). Use the head-fire ROS vs wind rows they tabulate, run through the closest standard grass model (FM1 or GR-series), and report the median prediction/observation ratio.
  - **Quakes:** `aki_b_value`, `aki_b_value_estimate` (with Shi & Bolt σ) and `moment_magnitude` (IASPEI `Mw = ⅔(log₁₀M₀ − 9.1)`). *Observation:* a real catalogue excerpt (USGS ANSS ComCat, public domain), one well-recorded region and year above its completeness magnitude (e.g. Southern California 2019 M ≥ 2.5, a few thousand magnitudes as one column). Compute its b-value, then compare the OFC model's b (`ofc_shows_power_law` setup) with it. *Fidelity:* USGS-published scalar moments vs `Mw` for a handful of named events (Tōhoku 2011, Sumatra 2004, Northridge 1994, Ridgecrest 2019).
  - **Glaciers:** `slab_surface_velocity`, `TEMPERATE_A` and the `rate_factor_a(T)` Arrhenius in `crates/simbiguity-glaciers/src/sia.rs`. *Fidelity:* rate factor `A(T)` vs **Cuffey & Paterson (2010) Table 3.4** recommended values from 0 °C to −50 °C. *Observation:* **Raymond (1971)**, "Flow in a transverse section of Athabasca Glacier", *J. Glaciol.* 10(58):55–84. Take the centre-line thickness, surface slope and the borehole-derived *deformational* part of the surface velocity (sliding removed), and compare with the slab formula at the engine's temperate `A`. SIA has no valley side drag (Nye 1965 shape factor `f`), so report the ratio with `f = 1` and with the Nye `f` for the published cross-section as a caller-side correction.

## Implementation

### 1. Validation manifest format and repo rule

**New file**: `repo-rules/src/validation_store.rs` (new) and `repo-rules/src/validation_store_tests.rs` (new)

Loads every `crates/*/validation/*.toml`, using the same TOML subset parser and conventions as `repo-rules/src/capabilities_store.rs`. Fields:
- `id`
- `title`
- `quantity` and `unit`
- `published`: a number, or `dataset = "data/<slug>.csv"` for curve comparisons
- `measured`: the pinned number
- `metric`: `ratio`, `abs_error`, `rel_error`, `rms` or `deltaE`
- `tolerance`
- `level`: `required`, `target` or `advisory`
- `kind`: `fidelity` or `observation`
- `references`: `[{ title, year, url }]`
- `proves`: a test path, e.g. `"tests/validation::martin_moyce_surge_front"`

Rules, each with a `///` learner description:
- every reference has a 4-digit year and a URL;
- every `dataset` exists and has the required `# source/year/url/table|figure/method/licence/units` header lines;
- a dataset is at most 16 KiB;
- the `proves` test exists in source;
- no CSV has a header without data rows.

Register the module in `repo-rules/src/lib.rs`.

### 2. Rivers: Martin & Moyce (1952) dam-break surge

**New file**: `crates/simbiguity-rivers/tests/validation.rs` (new); `crates/simbiguity-rivers/validation/martin-moyce-1952-surge-front.toml` (new); `crates/simbiguity-rivers/validation/data/martin-moyce-1952-surge-front.csv` (new)

- Build the column collapse as a 1-D `RiverField` channel with a dry bed, zero bed slope and the experiment's column width `a` and height `n²a`.
- Record the wet front (depth > 1 mm) against time, non-dimensionalised exactly as the paper does, and interpolate at each published T.
- Report the mean relative front-position error over the late-time window, and the full curve in the manifest comment.
- A second assertion pins that the simulated front stays within 3 % of Ritter's `2√(g h₀) t` before reflection from the back wall. This ties the measured gap to the known model limitation, not to a bug.

### 3. Wildfire: Anderson (1982) table and Cheney grassland observations

**New file**: `crates/simbiguity-wildfire/tests/validation.rs` (new); `crates/simbiguity-wildfire/validation/anderson-1982-thirteen-fuel-models.toml` (new); `crates/simbiguity-wildfire/validation/cheney-1998-grassland-ros.toml` (new); `crates/simbiguity-wildfire/validation/data/*.csv` (new)

- **Anderson table:** loop the 13 Anderson models (`ANDERSON_13`, `FuelModel::anderson`) through `spread_rate` at the table's conditions. Report the per-model ratio and the mean |ratio − 1|.
- **Cheney grassland:** feed each Cheney row's wind (converted 10 m → midflame with the Albini & Baughman (1979) reduction factor for the chosen grass model, stated in the manifest) and dead moisture. Report the median ratio and the fraction within a factor of 2.

### 4. Quakes: real catalogue b-value and USGS moments

**New file**: `crates/simbiguity-quakes/tests/validation.rs` (new); `crates/simbiguity-quakes/validation/comcat-b-value.toml` (new); `crates/simbiguity-quakes/validation/usgs-moment-magnitudes.toml` (new); `crates/simbiguity-quakes/validation/data/*.csv` (new)

- **ComCat b-value:** run `aki_b_value_estimate` on the vendored magnitude column at the stated completeness magnitude (Aki 1965 with Utsu's bin correction if the catalogue is binned at 0.1, stated in the manifest). Report b ± σ.
- **OFC comparison:** run the same estimator on a seeded OFC catalogue (α = 0.20, the `ofc.rs` default regime) and report |b_model − b_real|.
- **USGS moments:** apply `moment_magnitude` to the published M₀ (N·m) of each named event and compare with the USGS Mw.

### 5. Glaciers: Cuffey & Paterson A(T) and Athabasca borehole deformation

**New file**: `crates/simbiguity-glaciers/tests/validation.rs` (new); `crates/simbiguity-glaciers/validation/cuffey-paterson-2010-rate-factor.toml` (new); `crates/simbiguity-glaciers/validation/raymond-1971-athabasca.toml` (new); `crates/simbiguity-glaciers/validation/data/*.csv` (new)

- **Rate factor:** compare `rate_factor_a(T)` at each tabulated temperature and report the max relative error.
- **Athabasca:** compute the slab deformational surface velocity (`slab_surface_velocity`, n = 3, temperate `A`) for the published H and surface slope. Report the ratio to the measured deformational velocity, both raw and with the Nye shape factor applied by the caller.

### 6. Report and status-page section, with tide and rendering rows

**File**: `xtask/src/report.rs`, `xtask/src/main.rs`, `site/status/status.js`; **New file**: `site/status/validation-section.js` (new) and `site/status/validation-section.test.js` (new); `crates/simbiguity-sky/validation/noaa-boston-july-2025.toml` (new)

- `report.rs` gains `validation: Vec<ValidationReport>` and a `write_validation_json`, joined from `repo_rules::validation_store` plus the matching `TestResult` (passed, failed or ignored).
- `site_report` in `main.rs` also appends the four rendering ground-truth rows:
  - `measured` comes from `evaluate_ground_truth_target` in `xtask/src/realism_ground_truth.rs`;
  - `published` is 0 ΔE₀₀;
  - `tolerance` is the floor from `site/realism-floor.txt`.
- `validation-section.js` renders a table grouped by engine with columns:
  - what was measured, linking to the dataset;
  - published, with source and year;
  - simbiguity's value;
  - error;
  - level;
  - a pass/fail pill reusing `renderPill` from `site/status/pill.js`;
  - a `fidelity` or `observation` tag.

  It degrades to `[]` like `loadRealism`, and is mounted in `status.js` after `renderRealism`.
- The sky manifest points at the existing `station_prediction_matches_published` test, with the measured RMS pinned by a new tiny wrapper test in `crates/simbiguity-sky/tests/validation.rs` (new).
- Add one `changelog.d/real-world-validation.md` (new) entry, and cite every dataset in the relevant `crates/<engine>/capabilities/*.toml` `references`.

## Reused existing code

- `RiverField::new`, `depth()`, `time()` from `crates/simbiguity-rivers/src/field.rs`, and the dam-break set-up in its `dam_break_front_speed` test
- `spread_rate`, `FuelModel::anderson`, `FuelMoisture::uniform_dead`, `ANDERSON_13` from `crates/simbiguity-wildfire/src/rothermel.rs` and `crates/simbiguity-wildfire/src/fuel_models.rs`
- `aki_b_value`, `aki_b_value_estimate`, `moment_magnitude` from `crates/simbiguity-quakes/src/magnitude.rs`; OFC model in `crates/simbiguity-quakes/src/ofc.rs`
- `slab_surface_velocity`, `rate_factor_a`, `TEMPERATE_A`, `SECONDS_PER_YEAR` from `crates/simbiguity-glaciers/src/sia.rs`, re-exported by `crates/simbiguity-glaciers/src/lib.rs` (used in `crates/simbiguity-glaciers/tests/acceptance.rs`)
- `boston_station`, `predict_jd` and test `station_prediction_matches_published` in `crates/simbiguity-sky/src/tides.rs`
- `evaluate_ground_truth_target` in `xtask/src/realism_ground_truth.rs`; `site/realism-floor.txt` ground-truth rows
- Manifest-loading pattern: `repo-rules/src/capabilities_store.rs`; report join and JSON writer: `xtask/src/report.rs`
- Status page pieces: `site/status/status.js`, `site/status/realism-section.js` (`loadRealism`, `formatFixed`), `site/status/pill.js`, `site/status/section-intro.js`
- Existing-implementation survey: rendering already has real-world ground truth (Cornell box, ColorChecker in `crates/simbiguity-reference`), and tides already match NOAA Boston predictions. No simulation engine has a vendored real-world dataset, no `validation/` manifests exist, and the status page has no measured-vs-published section. Analytic self-checks (Ritter, FM1, Glen slab, synthetic G-R) exist and are kept unchanged.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `validation_manifests_have_provenance` | 0 | exact | required | manifests or datasets missing source, year, URL, table/figure, method, licence or units (repo-rules) |
| `validation_measured_values_are_pinned` | 0 | ≤ 1e-12 relative | required | every validation test recomputes its pinned `measured` bit-for-bit (determinism) |
| `martin_moyce_surge_front` | <= 0.25 | — | target | mean relative front-position error vs Martin & Moyce (1952) over the late-time window; report the full curve |
| `martin_moyce_front_tracks_ritter_before_reflection` | 1.0 | ±3% | required | simulated front ÷ Ritter 2√(g h₀) t before the back-wall reflection arrives |
| `anderson_1982_thirteen_model_spread` | <= 0.05 | — | target | mean abs(ratio − 1) over 13 Anderson (1982) table spread rates |
| `cheney_grassland_ros_ratio` | >= 0.5 | — | advisory | ratio target 1.0, must stay ≤ 2.0; median Rothermel ÷ observed head-fire ROS, Cheney et al. grassland fires |
| `comcat_catalogue_b_value` | 1.0 | ±0.15 | target | Aki b of the vendored real catalogue above Mc (worldwide b ≈ 1, Gutenberg & Richter 1944) |
| `ofc_b_matches_real_catalogue` | <= 0.25 | — | advisory | abs(b_OFC − b_ComCat) |
| `usgs_moment_magnitudes` | <= 0.05 | — | required | max abs(Mw computed from USGS M₀ − USGS Mw) over the named events (USGS rounds to 0.1) |
| `cuffey_paterson_rate_factor_table` | <= 0.10 | — | target | max relative error of engine A(T) vs Table 3.4, 0 to −50 °C |
| `athabasca_deformation_velocity_ratio` | 1.0 | 0.5–2.0 | advisory | slab deformational surface velocity ÷ Raymond (1971) measured, Nye f applied |
| `noaa_boston_july_2025_rms` | <= 0.05 | — | required | metres; existing tide check surfaced with a pinned measured RMS |
| `validation_section_renders_rows` | >= 13 | — | required | status-page section renders every manifest row plus the 4 ground-truth rendering rows (JS test with fixture) |

## Scenarios to Demonstrate

- The status page's new "Checked against the real world" section. It lists Cornell box ΔE₀₀, ColorChecker A/D65, the NOAA Boston tide RMS, the Martin & Moyce surge front, the Anderson 13-model table, the ComCat b-value and the Athabasca ratio, each with its source and year and a pass/target/advisory pill.
- Expanding the Martin & Moyce row shows the published points beside the simulated front curve, with a note that shallow water skips the early vertical-acceleration phase.
- A deliberately mis-scaled rate factor (local experiment) turns the Cuffey & Paterson row red and fails `cargo test -p simbiguity-glaciers`, and the stale `measured` pin is named in the failure.
- An observation row that is honestly off, for example Cheney grass at ×1.6, shows amber "advisory" with the number rather than being hidden.