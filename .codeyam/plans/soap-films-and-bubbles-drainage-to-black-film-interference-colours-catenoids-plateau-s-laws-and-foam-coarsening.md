---
title: "Soap films and bubbles: drainage to black film, interference colours, catenoids, Plateau's laws and foam coarsening"
mode: ui
createdAt: "2026-12-15T13:54:31Z"
source: manual
dependsOn: ["perf--one-command-creates-a-complete-new-engine-cargo-xtask-new-engine-with-every-registry-entry-sorted-lists-and-a"]
---

## Summary

Simbiguity can already *colour* a soap film. `simbiguity_colour::thin_film_reflectance` (`crates/simbiguity-colour/src/fresnel.rs`) computes exact Airy reflectance spectra and is tested on a free-standing 100 nm film (`soap_film_first_bright_reflection_wavelength`). The renderer bakes it into `thin_film_lut` / `ThinFilm::soap_bubble()` (`crates/simbiguity-render/src/brdf_fresnel.rs`), and `thin_film_scene` in `crates/simbiguity-render-wasm/src/metal_scenes.rs` draws a bubble whose thickness varies by a *made-up* shader wave (`u_film.w` "drain" term in `site/js/shaders/pbr.frag`). Nothing simulates the film itself. This plan adds a new engine, **`simbiguity-films`**, for the physics of soap films and bubbles:

- **film drainage**: gravity and capillary thinning on a vertical film or a bubble, ending in a black film held up by disjoining pressure, then bursting;
- **interference colour vs thickness** (Newton's colour sequence), computed through `simbiguity-colour`;
- **bubble Laplace pressure** `Δp = 4γ/r`;
- **minimal surfaces** by discrete area minimisation: the catenoid between two rings, its critical separation `h/R ≈ 1.3255` where it pinches off, and the Goldschmidt switch to two discs;
- **Plateau's laws**: three films meet at 120° and four borders meet at arccos(−1/3) ≈ 109.47°;
- **2D foam coarsening** under the von Neumann law `dA/dt = (π/3)κ(n − 6)`.

A 3D demo (`site/demos/films/`) shows an iridescent bubble whose colours are the simulated thickness field: bands slide down, the cap goes gold, then magenta, then silver, then black, and the bubble pops. It also shows a catenoid stretched between two wire rings until it snaps, a tetrahedral wire frame with its six films meeting at Plateau angles, and a 2D foam coarsening in a Hele-Shaw cell.

## Key Decisions

- **New Layer-3 engine `crates/simbiguity-films`, allowed to depend on `simbiguity-colour`.**
  - In `repo-rules/src/architecture_tests.rs`, `simbiguity-colour` is `Layer::Foundation`, and `may_depend(Engine, Foundation)` is true. Interference spectra and CIE conversion are therefore reused, not rewritten: `thin_film_reflectance`, `spectrum_to_linear_srgb`, `surface_xyz`, `Xyz`, `Lab`.
  - Dependencies: `simbiguity-math`, `simbiguity-core`, `simbiguity-colour`. `#![no_std]` + `alloc`, opt-in `std`, Cargo layout copied from `crates/simbiguity-glaciers/Cargo.toml`.
  - *Alternative rejected:* calling the render crate's `ThinFilm::linear_srgb`. An engine may not depend on presentation.
- **`simbiguity-optics` is not reused for films.** It is a geometric-optics calculator (`lens.rs`, `mirror.rs`, `ray_matrix.rs`, `caustics.rs`, `obscura.rs`) with no wave or thin-film code. The thin-film code lives in `simbiguity-colour`.
- **Drainage model:** 1-D lubrication along the film's arclength `s` (vertical film, or meridian of a bubble):
  - `∂h/∂t + ∂q/∂s = −E`, with flux `q = ρ g sinθ h³/(12μ)` for immobile (surfactant-rigid) interfaces, plus a capillary-suction term at the Plateau border and an optional evaporation `E`;
  - explicit finite-volume, fixed step, CFL substepping as in glaciers;
  - thinning stops at the common-black-film thickness, a disjoining-pressure floor, a parameter of about 30 nm (Newton black film about 5 nm);
  - rupture is a seeded `Rng` hazard once the film is black.

  The pure-gravity case has the analytic similarity solution `h(z,t) = √(4μz/(ρgt))`, which the test pins. Marginal regeneration (Mysels, Shinoda & Frankel 1959) is a documented empirical extra thinning rate, off by default.
- **Minimal surfaces:** a triangle-mesh area-gradient flow with fixed boundary wires and volume constraints for bubbles, in the spirit of Brakke's Surface Evolver.
  - Vertex area gradients use the cotangent Laplacian. Each fixed step is a stable implicit-free step with a step limit, and the mesh is re-equalised periodically.
  - Pinch-off is detected when the catenoid neck radius collapses below 2 cell sizes.
  - The neck radius has a hand-solvable value: for ring radius R = 1 and separation h = 1, the stable root of `R = a cosh(h/2a)` gives `a = 0.84834`.
  - The 3D Plateau check relaxes the six films spanning a regular-tetrahedron wire frame. They meet in a central point where four Plateau borders form the tetrahedral angle.
- **2D foam:** a vertex (network) model. Edges are circular arcs with curvature set by the pressure difference, and cell areas change by gas diffusion ∝ the summed edge curvature. That reproduces von Neumann's law, which the test checks per cell. T1 swaps and the removal of cells with n ≤ 3 handle topology. Fixed step, seeded initial Voronoi foam.
- **Usable alone or in a game:** `Simulation` + `Snapshot` on `DrainingFilm`, `SoapMesh` and `Foam2d`, seeded through `Rng`. Point queries: `thickness_at(s)`, `colour_at(s, cos_theta)` returning linear sRGB from the spectrum, `pressure_jump()` and `neck_radius()`. Everything takes and returns plain slices and `Vec3`.
- **Rendering needs one generic addition.** The PBR film path already takes a uniform thickness plus a procedural variation (`u_film`). Add an optional **film-thickness texture** (`Material::film_thickness_map: Option<TextureId>`, in nm scaled by `film_max_thickness_nm`) that replaces the procedural term when present. Raise the soap LUT range from 800 nm to 1 500 nm via the existing `max_thickness_nm` field, so higher-order pastel bands show. It defaults to off, so existing scenes, including `thin_film_scene`, are byte-identical.

## Implementation

### 1. Engine crate: interference colour and Laplace pressure

**New file**: `crates/simbiguity-films/Cargo.toml` (new), `src/lib.rs` (new), `src/error.rs` (new: `FilmsError`), `src/interference.rs` (new), `src/laplace.rs` (new)

- `interference.rs`:
  - `film_reflectance(n_film, thickness_nm, cos_theta)`: a thin wrapper of `simbiguity_colour::thin_film_reflectance` with air on both sides;
  - `film_colour_srgb(thickness_nm, cos_theta, illuminant)`;
  - `newton_sequence(max_nm, step)`, returning the colour table;
  - `first_order_peak_thickness(λ, n) = λ/(4n)`;
  - `is_black(thickness_nm)`.
- `laplace.rs`: `bubble_pressure(γ, r) = 4γ/r` for two surfaces, `drop_pressure(γ, r) = 2γ/r`, and `young_laplace(γ, k1, k2)`.

### 2. Drainage of a vertical film and a bubble cap

**New file**: `crates/simbiguity-films/src/drainage.rs` (new)

`DrainingFilm` implements `Simulation` + `Snapshot`.
- Parameters: viscosity, density, surface tension, geometry (`Vertical { height }` or `Bubble { radius }`), the black-film floor, evaporation, and the rupture hazard.
- Outputs: the `thickness()` slice, `time_to_black()`, `ruptured()` and `colour_profile()`.

### 3. Minimal surfaces: catenoid, Goldschmidt, Plateau frame

**New file**: `crates/simbiguity-films/src/minimal.rs` (new), `src/plateau.rs` (new)

- `minimal.rs`:
  - `SoapMesh::catenoid_between_rings(R, h, resolution)`, `relax(steps)`, `area()` and `neck_radius()`;
  - analytic helpers `catenoid_neck_radius(R, h)` (the stable branch) and `critical_separation_ratio()` (solves `u·tanh u = 1` and returns `2u/cosh u`);
  - `goldschmidt_ratio()`: the separation above which two discs beat the catenoid's area.
- `plateau.rs`: `SoapMesh::tetrahedral_frame(edge)` plus angle measurements at film junctions (dihedral angles between films meeting at a border, and angles between borders at the central vertex).

### 4. 2D foam coarsening

**New file**: `crates/simbiguity-films/src/foam2d.rs` (new)

`Foam2d::voronoi(n_cells, seed)`, `step`, `cells()` with sides, areas and pressures, `mean_area()`, and the `von_neumann_rate(n, κ)` helper. It implements `Simulation` + `Snapshot`.

### 5. Register the engine and add the render thickness map

**File**: `repo-rules/src/architecture_tests.rs`

- Add `("simbiguity-films", Layer::Engine)`.
- `ARCHITECTURE.md`: diagram and the Layer-3 and Layer-6 rows.
- `crates/simbiguity/Cargo.toml`: `films = ["dep:simbiguity-films", "core", "colour"]`, a `std` pass-through and the optional dependency.
- `crates/simbiguity/src/lib.rs`: re-export plus prelude.
- Per-entry files:
  - `crates/simbiguity-films/capabilities/*.toml` (new): interference and drainage; minimal surfaces and Plateau; foam coarsening;
  - `crates/simbiguity-films/timing-inventory.toml` (new);
  - `api/simbiguity-films.txt` and `api/simbiguity-films-wasm.txt` (new, via `xtask public-api`);
  - `changelog.d/films.md` (new).
- Bridge registration:
  - `scripts/build-site.sh` bridges list;
  - `.wasm` and `.simd.wasm` entries in `repo-rules/src/check_budgets_tests.rs`;
  - the crate in `repo-rules/src/realtime_budget_gate_tests.rs`;
  - `site/pkg-budget/simbiguity_films_wasm.txt` (new).

The render change:
- In `crates/simbiguity-render/src/scene.rs`, add `film_thickness_map: Option<TextureId>` and a builder `Material::with_film_thickness_map`.
- In `site/js/shaders/pbr.frag`, sample it in place of the procedural `u_film.w` term when bound.
- Keep CPU/GPU parity via the existing `xtask shader-parity-ref pbr` path.

### 6. Bridge and demo

**New file**: `crates/simbiguity-films-wasm/Cargo.toml`, `src/lib.rs`, `src/scene.rs`, `src/presets.rs`, `src/readouts.rs`, `src/tests.rs` (new); `site/demos/films/index.html`, `demo.js`, `demo.toml`, `thumb.png` (new); `site/js/engines/films.js` + generated `films.exports.js` (new); `site/integration/films-wasm.test.js` (new); entry in `site/demos/manifest.json` (or generated from `demo.toml`)

The `films_*` C-ABI covers four scenes:
- **Bubble**: a `Mesh::sphere` with transmission and Fresnel, using `ThinFilm::soap_bubble()` with `max_thickness_nm` 1 500. The per-texel thickness texture is mapped from `DrainingFilm` along the bubble meridian, plus seeded swirl noise from `simbiguity-texture` for convection cells. The bubble pops at rupture.
- **Catenoid**: two metal rings with an adjustable separation slider. The film mesh is updated from `SoapMesh` each frame and snaps to two discs past `h/R = 1.3255`.
- **Tetrahedral frame**: Plateau-angle readouts.
- **2D foam**: a top-down coarsening view with cells coloured by n − 6.

Lighting: a studio HDR environment with `Look::realistic()` and bloom. All drawing goes through `WebGL2Executor`. The page has a thickness-to-colour strip (Newton's sequence) beside the bubble, with a marker for the cap thickness.

## Reused existing code

- `thin_film_reflectance`, `thin_film_reflectance_nm`, `spectrum_to_linear_srgb`, `Spectrum::d65` (`crates/simbiguity-colour/src/fresnel.rs`, `crates/simbiguity-colour/src/spectrum.rs`); `surface_xyz`, `Xyz` (`crates/simbiguity-colour/src/cie.rs`); `Lab`, `delta_e_2000` (`crates/simbiguity-colour/src/difference.rs`)
- `ThinFilm::soap_bubble`, `thin_film_lut`, `THIN_FILM_LUT_HEIGHT` (`crates/simbiguity-render/src/brdf_fresnel.rs`); `Material::with_thin_film` and `film_variation_nm` (`crates/simbiguity-render/src/scene.rs`); `u_film` in `site/js/shaders/pbr.frag`; the existing `thin_film_scene` in `crates/simbiguity-render-wasm/src/metal_scenes.rs` as the starting point for the bubble lighting
- `Mesh::sphere`, `Mesh::tube` (rings), `HdrPipeline`, `Look::realistic`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`; `fbm` from `crates/simbiguity-texture/src/noise.rs`
- `Simulation`, `Snapshot` (`crates/simbiguity-core/src/simulation.rs`), `Rng` (`crates/simbiguity-core/src/rng.rs`), `measure_interleaved_ratio` (`crates/simbiguity-core/src/timing.rs`); `Vec3` (`crates/simbiguity-math/src/vec.rs`); `cosh`, `tanh`, `acos` (`crates/simbiguity-math/src/float.rs`)
- `WebGL2Executor` (`site/js/webgl2-executor.js`), `bindOrbitZoom` (`site/js/orbit-input.js`)
- Existing-implementation survey:
  - Thin-film *optics* exists (Airy reflectance in `simbiguity-colour`, LUT and procedural-thickness bubble in `simbiguity-render` / `simbiguity-render-wasm`) and is reused, not duplicated.
  - Nothing simulates film drainage, minimal surfaces, Plateau junctions, Laplace pressure of bubbles or foam coarsening. A grep for `plateau|catenoid|minimal surface|von neumann|laplace pressure` finds no engine code.
  - `simbiguity-optics` has no thin-film code.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `first_order_peak_thickness_550nm` | 103.38 nm | ±0.01 | required | λ/(4n), λ = 550 nm, n = 1.33 |
| `peak_reflectance_free_film` | 0.07711 | ±1e-5 | required | 4r²/(1+r²)², r = (n−1)/(n+1) = 0.14163 |
| `black_film_reflects_almost_nothing` | 0.00191 | ±1e-5 | required | R at d = 10 nm, λ = 550 nm, normal incidence (π phase flip makes thin films black) |
| `newton_colour_sequence_order` | 0 | exact | required | first-order hue order black → silver-white → yellow → red/magenta → blue as d rises 0 → 350 nm under D65 (inversion count) |
| `bubble_laplace_pressure` | 5.0 Pa | ±1e-9 | required | 4γ/r, γ = 0.025 N/m, r = 2 cm |
| `gravity_drainage_similarity` | 1.0 | ±2% | required | simulated ÷ √(4μz/(ρgt)); μ = 1e-3 Pa·s, z = 1 cm, t = 10 s gives 20.19 µm |
| `film_stops_at_black_floor` | 30 nm | ±1 nm | required | the thinnest cell never goes below the common-black-film floor parameter |
| `catenoid_neck_radius` | 0.84834 | ±0.5% | required | relaxed mesh vs the stable root of R = a cosh(h/2a), R = 1, h = 1 |
| `catenoid_area_beats_two_discs` | 5.9918 | ±0.5% | required | catenoid area for R = h = 1 (two discs = 2π = 6.2832) |
| `catenoid_critical_separation` | 1.3255 | ±0.01 | required | h/R at which the relaxed neck collapses (analytic 1.32549) |
| `plateau_films_meet_at_120` | 120° | ±1° | required | dihedral angle between films along each border, tetrahedral frame |
| `plateau_borders_meet_at_tetrahedral_angle` | 109.47° | ±1° | required | arccos(−1/3) between borders at the central vertex |
| `von_neumann_rate_per_cell` | 1.0 | ±3% | required | measured dA/dt ÷ (π/3)κ(n−6) for every n ≠ 6 cell over a short window |
| `hexagons_hold_area` | <= 1e-3 | — | required | relative area change of isolated n = 6 cells per unit κt |
| `foam_mean_area_grows_linearly` | >= 0.98 | — | target | R² of a linear fit of ⟨A⟩(t) in the scaling regime |
| `films_snapshot_bit_exact` | 0 | exact | required | DrainingFilm, SoapMesh and Foam2d restore and replay |
| `material_without_thickness_map_unchanged` | 0 | exact | required | PBR uniforms byte diff vs today when no map is bound |
| `soap_mesh_catenoid_relax_step` | <= 2.0 ms | — | target | one relaxation step at 64 × 32 vertices (`#[ignore = "realtime_budget"]`, timing-inventory.toml) |

## Scenarios to Demonstrate

- **Iridescent bubble:** a freshly blown bubble in a studio shows swirling pastel high-order bands. Over a minute the colours sweep downward as the film drains, and the cap turns gold, then magenta, then blue, then silver, then black before the bubble pops. The Newton-strip marker follows the cap thickness.
- **Catenoid snap:** pulling the two rings apart narrows the neck, matching the analytic curve on the readout. At h/R ≈ 1.33 the film pinches and jumps to two flat discs. The Goldschmidt ratio is marked where the discs first become the lower-area shape.
- **Plateau's laws:** dipping a tetrahedral wire frame produces six films meeting at a central point. The readouts show 120.0° between films and 109.5° between borders.
- **Foam coarsening:** a 2D foam in a Hele-Shaw cell coarsens over time. Cells with fewer than six sides shrink and vanish, cells with more grow, hexagons stay put, and a live plot shows ⟨A⟩ growing linearly.