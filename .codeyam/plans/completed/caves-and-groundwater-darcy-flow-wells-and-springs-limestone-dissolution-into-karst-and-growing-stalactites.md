---
title: "Caves and groundwater: Darcy flow, wells and springs, limestone dissolution into karst, and growing stalactites"
mode: ui
createdAt: "2026-12-15T13:51:34Z"
source: manual
dependsOn: ["perf--one-command-creates-a-complete-new-engine-cargo-xtask-new-engine-with-every-registry-entry-sorted-lists-and-a"]
---

## Summary

Simbiguity's water flows over the surface (`simbiguity-rivers` shallow water, `simbiguity-terrain` erosion), soaks into porous sheets (`simbiguity-moisture`) and is drawn up by roots from a soil-moisture grid (`simbiguity-plants` roots). Nothing models the water *underground*. This plan adds a new Layer-3 engine, **`simbiguity-groundwater`**, with five parts:

- **Darcy flow:** flow through a 2D aquifer, used as either a plan view or a vertical cross-section. It covers hydraulic head, heterogeneous conductivity, recharge, pumping wells with a Thiem cone of depression, the water table, and springs where the water table meets the ground surface.
- **Carbonate chemistry:** CO₂ + H₂O + CaCO₃ ⇌ Ca²⁺ + 2HCO₃⁻ equilibrium, where calcite solubility grows with the cube root of P_CO₂.
- **Dissolution kinetics:** linear dissolution with a fourth-order slowdown near saturation, after Dreybrodt and Palmer.
- **Karst conduits:** fracture conduits enlarging by the cubic law until breakthrough turns a seep into a cave stream.
- **Speleothems:** stalactite and stalagmite growth from drip water degassing into lower-CO₂ cave air, at about 0.1 mm per year.

Its showcase (`site/demos/caves/`, `simbiguity-render` + `WebGL2Executor`) is a 3D cut-away limestone hillside. Rain soaks through the soil and the water table rises until springs flow at the hill foot. A pumped well pulls down a cone of depression. Fast-forwarding ten thousand years shows one fracture winning the dissolution race and opening into a cave passage, and a lit chamber grows dripping stalactites and stalagmites over millennia.

## Key Decisions

- **One new engine for water moving through rock.** It is named `groundwater` and not `caves` because the Darcy aquifer, wells and springs are useful on their own (a farming game's well, a contamination lesson) and caves are what it produces over geological time. Modules are split by concern: `aquifer`, `carbonate`, `karst`, `speleothem`. Considered: separate `-karst` and `-groundwater` crates. Rejected because conduit enlargement needs the aquifer's head field every step, and one-concern-per-crate is still met (underground water and what it dissolves).
- **Darcy solver.** It uses a cell-centred finite-volume 5-point stencil with harmonic-mean interface conductivities, solved with `simbiguity-math` `SparseMatrix` + `SymbolicLu`/`SparseLu`. The steady solve refactors only when K changes. Transient storage is backward Euler.
- **Confined and unconfined aquifers.** Confined uses transmissivity T = K·b. Unconfined uses saturated thickness, with Dupuit, through a Picard iteration.
- **Wells** are point sinks with the Peaceman equivalent radius, so the grid answer converges to Thiem `s(r₁) − s(r₂) = Q/(2πT)·ln(r₂/r₁)`.
- **Springs.** Any cell whose head reaches the ground surface becomes a seepage-face spring, and its outflow is reported to the caller. The caller can feed it to `simbiguity-rivers` `RiverField::add_source`, so the engines are never linked.
- **Carbonate chemistry is written here, not borrowed.** `simbiguity-chemistry` has Arrhenius and first-order kinetics (`crates/simbiguity-chemistry/src/rates.rs`) but no equilibrium or speciation helpers, and engines cannot depend on engines anyway. The new `carbonate.rs` uses the Plummer & Busenberg (1982) temperature functions for K_H, K₁, K₂ and K_calcite, and has two layers:
  - **Closed form:** the textbook approximation `[Ca²⁺]³ = P_CO₂·K₁K_cK_H/(4K₂)`.
  - **Full open-system solve:** charge balance for H⁺, OH⁻, HCO₃⁻, CO₃²⁻ and Ca²⁺ by 1D Newton on log[H⁺], with optional Davies activity coefficients.

  If the caller wants temperature-dependent Arrhenius rate scaling from `simbiguity-chemistry`, it passes the multiplier in as a plain number.
- **Dissolution kinetics.** Dreybrodt (1996) / Palmer (1991) two-regime rate law: `F = k₁(1 − c/c_eq)` far from equilibrium and `F = k_n(1 − c/c_eq)^4` above c ≈ 0.9 c_eq. That slowdown near saturation is why kilometre-long conduits can form at all. Wall retreat is `F · M_CaCO₃ / ρ_calcite`.
- **Karst is a fracture network in the aquifer grid.** Selected cell faces carry an aperture `a`. Flow follows the cubic law `Q = w a³ ρ g ΔH / (12 μ L)`, and calcium is transported along each fracture with the rate law above. Apertures widen and conductivities update every step. The positive feedback produces breakthrough, a jump in flow of several orders of magnitude (Dreybrodt 1990; Palmer 1991). A seeded `Rng` sets the initial aperture lognormal spread, so each seed grows a different but reproducible cave.
- **Speleothems** use Dreybrodt's (1999) film model. Drip water arrives at the soil-P_CO₂ equilibrium Ca concentration, degasses to cave P_CO₂, and deposits at `R = α (c − c_eq,cave) · M/ρ`. The kinetic constant α is a function of temperature and film thickness, taken from Dreybrodt / Baker et al. (1998). Drip interval sets the stalactite/stalagmite split. Growth histories (length, radius profile) are exposed as plain arrays that the bridge turns into lathe meshes.
- **Usable alone or inside a game:** implements `Simulation` + `Snapshot` (fixed step, bit-exact save/restore), is seeded through `Rng`, and offers cheap queries (`head_at`, `water_table_at`, `spring_discharge()`, `conduit_aperture_at`, `speleothem(i)`). Inputs are plain numbers (recharge field, well rates, soil and cave P_CO₂). A realtime-budget test is listed in `crates/simbiguity-groundwater/timing-inventory.toml`.

## Implementation

### 1. New engine `simbiguity-groundwater`

**New file**: `crates/simbiguity-groundwater/Cargo.toml` (new). Layer-3 `#![no_std]` + `alloc`, opt-in `std`, path dependencies only on `simbiguity-math` and `simbiguity-core`.

**New file**: `crates/simbiguity-groundwater/src/lib.rs` (new). Modules:
- `aquifer.rs`: `Aquifer` grid, Darcy finite-volume assembly, steady and transient solve, confined and unconfined.
- `wells.rs`: wells, Peaceman radius, `thiem_drawdown`.
- `springs.rs`: seepage faces, water-balance accounting.
- `carbonate.rs`: equilibrium constants, closed-form and charge-balance calcite solubility.
- `dissolution.rs`: the two-regime rate law, wall retreat.
- `karst.rs`: fracture apertures, cubic law, Ca transport, enlargement, breakthrough detection.
- `speleothem.rs`: drip sites, growth histories.
- `error.rs`: `GroundwaterError`.

**New file**: `crates/simbiguity-groundwater/tests/acceptance.rs` (new). Every Acceptance Value below, each with a learner-facing `///` description.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`. Add `("simbiguity-groundwater", Layer::Engine)` to `LAYER_TABLE`.

The glaciers checklist (`git show --stat 20e4d48d`, with the per-entry split from 943a5b9d):
- `ARCHITECTURE.md` (diagram, engine and bridge rows)
- `crates/simbiguity/Cargo.toml` (`groundwater` feature, optional dependency, `std` pass-through)
- `crates/simbiguity/src/lib.rs` (re-export + prelude)
- `crates/simbiguity-groundwater/capabilities/*.toml` (new): Darcy aquifer with wells and springs; carbonate equilibrium; karst conduit breakthrough; speleothem growth
- `crates/simbiguity-groundwater/timing-inventory.toml` (new)
- `api/simbiguity-groundwater.txt` and `api/simbiguity-groundwater-wasm.txt` (new, `cargo run -p xtask -- public-api`)
- `changelog.d/caves-groundwater.md` (new)
- `repo-rules/src/realtime_budget_gate_tests.rs`
- `repo-rules/src/check_budgets_tests.rs`
- `scripts/build-site.sh`
- `site/pkg-budget/simbiguity_groundwater_wasm.txt` (new)
- `docs/wasm-size-report.md`
- `site/docs/browser-api.md`

### 3. WASM bridge `simbiguity-groundwater-wasm`

**New file**: `crates/simbiguity-groundwater-wasm/Cargo.toml` (new). Depends on `simbiguity-groundwater`, `simbiguity-core`, `simbiguity-math`, `simbiguity-geometry` (`TriMesh::lathe` for speleothems), `simbiguity-materials` (cited limestone density and colour), `simbiguity-render`, `simbiguity-texture` (bedding-plane and flowstone noise).

**New file**: `crates/simbiguity-groundwater-wasm/src/lib.rs` (new). C ABI `groundwater_*`: `groundwater_new`, `groundwater_set_rain`, `groundwater_set_well`, `groundwater_set_pco2` (soil and cave), `groundwater_advance` (years per frame, log-scaled), `groundwater_orbit`/`groundwater_zoom`, `groundwater_encode`, mesh/texture exports (glaciers pattern), `groundwater_section_ptr` (head, water table and aperture fields for the cut face), `groundwater_readouts`, `groundwater_fingerprint`.

Rendering:
- The hillside block is extruded from the 2D section, with the cut face coloured by head and the water table drawn as a translucent sheet.
- Conduits are carved voids.
- Speleothems are lathe meshes with wet calcite (`with_clearcoat` + `with_subsurface`), and drips are small instanced spheres.
- The chamber is lit by a headlamp light.

`tests.rs` holds native unit tests.

### 4. Cave showcase

**New file**: `site/demos/caves/index.html` (new), with `demo.js`, `controller.js`, `controls.js`, `state.js`, `readouts.js`, `section-chart.js` (each with a `.test.js`), `demo.toml`, `thumb.png`. Also an entry in `site/demos/manifest.json`, `site/js/engines/groundwater.js` + generated `groundwater.exports.js` (`cargo run -p xtask -- exports`) + `groundwater.test.js`, `site/js/groundwater-bridge.js` + test, and `site/integration/groundwater-wasm.test.js`.

Presets:
- **Rain on the hill: water table and springs**
- **Pump a well: Thiem cone (plan view)**
- **Ten thousand years: karst breakthrough**
- **Cave chamber: speleothems over millennia**

## Reused existing code

- `Simulation`, `Snapshot`, `Seconds` from `crates/simbiguity-core/src/simulation.rs`; `Rng` (`normal_with` for lognormal apertures) from `crates/simbiguity-core/src/rng.rs`; `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `SparseMatrix`, `SymbolicLu`, `SparseLu` from `crates/simbiguity-math/src/sparse.rs` (Darcy linear system); `ln`, `exp`, `powf`, `sqrt` from `crates/simbiguity-math/src/float.rs`; `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `TriMesh::lathe` from `crates/simbiguity-geometry/src/extrude.rs`; `Mesh::from_trimesh` from `crates/simbiguity-render/src/mesh.rs` (speleothem meshes, bridge only)
- `find("limestone")` from `crates/simbiguity-materials/src/catalog.rs` (density 2550 kg/m³ and albedo, bridge only)
- `Noise` from `crates/simbiguity-texture/src/noise.rs` (bridge only)
- `Scene`, `Material` (`with_clearcoat`, `with_subsurface`, `with_transmission`), `OrbitCamera`, `Look`, `HdrPipeline`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `RiverField::add_source` from `crates/simbiguity-rivers/src/field.rs` and `SoilGrid` from `crates/simbiguity-plants/src/roots/soil.rs`: named as caller-side coupling targets in docs and examples only, not as dependencies
- `WebGL2Executor` from `site/js/webgl2-executor.js`; `bindOrbitZoom` from `site/js/orbit-input.js`
- Pattern to copy: `crates/simbiguity-glaciers-wasm/src/` and `site/demos/glaciers/`
- Existing-implementation survey: nothing equivalent exists. `simbiguity-rivers` is surface shallow water (Manning, HLL). `simbiguity-moisture` is capillary sorptivity in porous sheets. `crates/simbiguity-plants/src/roots/soil.rs` is a plain unsaturated soil-moisture grid with retention curves and no lateral Darcy flow. `simbiguity-terrain` has `RockKind::Limestone` for erodibility only. `simbiguity-chemistry` has no equilibrium or speciation. No crate has Darcy, wells, springs, carbonate chemistry, karst or speleothems.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `darcy_flux_between_two_heads` | 1.0e-6 m/s | ±1e-12 relative | required | K = 1e-4 m/s, Δh = 10 m over L = 1000 m, homogeneous 1D column |
| `thiem_formula_drawdown` | 1.832 m | ±1e-4 m | required | `Q/(2πT)·ln(100/10)`, Q = 0.01 m³/s, T = 2e-3 m²/s |
| `grid_well_matches_thiem` | 1.832 m | ±3% | target | simulated head difference between r = 10 m and 100 m around a pumped well, 2 m cells |
| `dupuit_water_table_mound` | 18.71 m | ±1% | target | unconfined, L = 1000 m, edge heads 10 m, R = 1e-8 m/s, K = 1e-5 m/s: `√(100 + (R/K)·500²)` |
| `steady_state_water_balance` | 0 | ≤ 1e-9 relative | required | recharge − springs − wells − boundary outflow |
| `calcite_solubility_closed_form` | 0.4388 mmol/L | ±1e-3 relative | required | 25 °C, P_CO₂ = 10^-3.5 atm, Plummer & Busenberg constants |
| `calcite_solubility_cube_root_of_pco2` | 3.162 | ±3% | target | full charge-balance solve, ratio of Ca_eq at P_CO₂ 10^-2 vs 10^-3.5 atm (√10) |
| `cubic_law_doubling_aperture` | 8.0 | ±1e-12 relative | required | flow ratio when fracture aperture doubles |
| `wall_retreat_from_flux` | 1.166 mm/yr | ±1e-3 relative | required | F = 1e-6 mol m⁻² s⁻¹, M = 100.09 g/mol, ρ = 2710 kg/m³ |
| `fourth_order_kinetics_slow_near_saturation` | 1.0e-4 | ±1e-12 relative | required | rate at c = 0.9 c_eq divided by k_n (`(1 − 0.9)^4`) |
| `karst_breakthrough_flow_gain` | >= 1000 | — | target | outlet flow after breakthrough ÷ initial flow, seeded fracture network |
| `stalagmite_growth_rate` | 0.1166 mm/yr | ±1e-3 relative | required | α = 2e-5 cm/s, c − c_eq = 0.5 mmol/L (Dreybrodt, ~0.1 mm/yr) |
| `no_growth_when_cave_pco2_matches_soil` | 0 | ±1e-15 | required | drip water already at the cave equilibrium deposits nothing |
| `groundwater_deterministic_replay` | 0 | — | required | bit-exact snapshot restore and replay hash difference |
| `aquifer_256x256_steady_solve` | <= 20 ms | — | advisory | sparse-LU steady head solve, `#[ignore = "realtime_budget"]` |

## Scenarios to Demonstrate

- **Rain on the hill:** steady rain soaks into the limestone hillside cut-away. The water table rises into a mound under the ridge, and springs start to flow where it meets the slope at the hill foot.
- **Pump a well:** in plan view a pumped well pulls down a cone of depression whose head profile follows Thiem's logarithm. A nearby spring weakens and dries up as pumping increases.
- **Ten thousand years of dissolution:** in a fracture network under a head gradient, CO₂-rich soil water dissolves all the fractures slowly until one wins. Its flow jumps by over a thousand times at breakthrough and it opens into a walkable cave passage.
- **Cave chamber over millennia:** a headlamp-lit chamber where soda-straw stalactites lengthen into cones and stalagmites rise beneath them at ~0.1 mm per year. Lowering soil P_CO₂ (cooler, drier climate) visibly slows growth, and matching cave and soil P_CO₂ stops it.