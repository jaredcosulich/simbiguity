---
title: "perf -- Coupled worlds: one fixed-step schedule carries the weather to wet stone, dawn dew, garden grass and the curtain in the weather room"
mode: ui
createdAt: "2026-12-21T21:21:50Z"
prefix: "perf"
order: 36
source: manual
dependsOn: ["perf--real-meadows-dense-clumped-wind-bent-grass-that-hides-the-ground-with-cover-measured-by-beer-lambert"]
---

## Summary

The weather demo's room becomes one connected little world instead of a few effects running side by side. Several engines take part, none of them knows about the others, and a short documented schedule passes numbers between them in a fixed order at a fixed step.

What changes on screen:

- **A strip of garden grass outside the window.** When a gust rolls across it, the grass bends first, and moments later the same gust reaches the window and lifts the curtain. The delay is the distance divided by the wind speed: 7.2 m at 6 m/s is 1.2 s.
- **Wet stone that remembers the rain.** Today the sill, paving and garden wall go dark the moment the rain rate is above zero and dry out the instant it stops. After this change they soak up rain (`simbiguity-moisture`) and dry over the following hours at a speed set by the air's temperature and humidity.
- **Dew at dawn.** After a clear, calm night the grass and the sill are damp at sunrise and dry once the sun is up. After an overcast night there is far less dew, because the cloud blankets the ground (`simbiguity-weather`'s `NightSurface`).
- **New readouts:** dew (mm), how wet the sill is (%), and the gust's travel time from the grass to the curtain.
- **A new "Shower" sky:** an hour of rain after lunch, so you can slide the time on and watch the stone dry.

The same schedule is written up as Recipe 5 in `docs/coupling.md`, so an outside program can build its own coupled world from the same building blocks. Fire and waves join in named follow-ups.

## Key Decisions

- **Coupling lives in the demo layer, never between engines.** The weather demo is already where `simbiguity-sky`, `simbiguity-weather`, `simbiguity-physics`, `simbiguity-moisture` and `simbiguity-render` meet (`crates/simbiguity-render-wasm/src/weather_scene.rs`; its `Cargo.toml` lists the exceptions). This plan adds `simbiguity-plants` to that exception list for the garden grass, with a comment saying why. No engine gains a dependency.
  - `simbiguity-plants` takes the wind through `GrassField::step_with(dt, wind_at)`.
  - `simbiguity-physics` takes it through `Cloth::wind`.
  - `simbiguity-moisture` takes `AmbientAir` and `Sheet::wet_at`.
  - `NightSurface` takes `NightSurfaceInput::{SetCloudCover, SetWindSpeed}`.
  - Everything that passes between them is plain numbers in SI units.

  This follows ARCHITECTURE.md ("Combining engines happens in your program") and the keep-engines-modular note. There is no world-builder or game crate: the schedule is a module of the demo bridge and a recipe in the docs.
- **Two clocks, both fixed and documented.**
  - **Day clock:** `DAY_STEP_S = 300 s`. It already re-runs the day from midnight in `outdoors()`. It now also steps the sill's moisture sheet and the night surface, so wetness and dew depend only on the page's settings and replay bit-identically when the hour slider moves.
  - **Real-time clock:** `CLOTH_DT = 1/60 s`. It now runs through `simbiguity_core::Lockstep::advance_with` with a `FixedClock` limited by `with_max_steps(6)`, replacing the hand-rolled `pending` counter in `WeatherView::tick`.
- **Fixed order inside each step.** Each step reads the previous step's outputs and writes the next one's inputs, so the result does not depend on which engine is "first". The order is written down as a `const SCHEDULE: [Stage; N]` with a doc comment and is checked by a test.
  - **Each day step:**
    1. sky → sun height;
    2. weather `apply(SunHeight)`;
    3. read the weather state;
    4. the moisture sheet takes the rain volume and `AmbientAir(T, RH)`, then steps;
    5. the night surface takes cloud and wind, steps after sunset and before sunrise, and its dew evaporates in daylight;
    6. room heat steps;
    7. weather steps.
  - **Each real-time step:**
    1. gusts `advance`;
    2. the travelling wind field gets `set_wind(mean, gust)`, then `step`;
    3. the grass gets `step_with(wind_at)`;
    4. the curtain gets `room_wind(wind_at(window))`, then the cloth steps;
    5. the rain drops are updated.
- **One wind for grass and curtain (frozen turbulence).** `simbiguity_plants::WindField` (plants' `grass.rs`) already advects its gust pattern at the mean wind, which is Taylor's frozen-turbulence hypothesis. Sampling the same field at the garden tiles and at the window gives the travel delay `Δt = d / U` without anything new. The weather's compass wind `(east, north)` turns into the room frame `(out, right)` in one documented function, `outdoor_wind_in_room_frame`, reusing the rotation in `room_wind`.
- **Moisture decides how fast things dry.** The sill is a small `simbiguity_moisture::Sheet` built from the catalog's `sandstone`.
  - Its mean wetness becomes `SurfaceWeather::soak` and its surface water becomes `puddle_level`, set as a struct literal, as `surface_weather_scenes/street.rs` already does.
  - We do not call `SurfaceWeather::from_simulations`. It would dry the stone a second time with its built-in `PORE_DRY_TAU_S` decay.
  - Outdoor nodes switch from the instant `Scene::set_rain` wetness to the `surface-weather` layer. `rain_mm_per_h` is still passed to the drops on the glass.
- **Every realism addition has a speed guard, and vice versa.**
  - Speed guards: the extra day-clock work must stay within a ratio of the plain weather-only day loop, the real-time tick within a ratio of a cloth-only tick, and the browser p95 within 16.7 ms.
  - Realism guards: hand-computed gust delay, dew within Monteith's physical limit, drying that follows the evaporation flux, and dry noon frames that stay bit-identical to today.
- **Prerequisite:** `perf--real-meadows-dense-clumped-wind-bent-grass-that-hides-the-ground-with-cover-measured-by-beer-lambert`. It adds the shared `simbiguity-render` meadow builder (`build_blade_clump_mesh`, `scatter_meadow`). Without it this plan would need a fifth copy of `build_grass_tuft_mesh`, which that plan deletes.
- **Follow-ups (not in this milestone):**
  - **Fire.** The `wildfire` demo takes the same travelling `WindField` through `Wildfire::set_wind_from_field`, so flames lean and grass bends with the same gust.
  - **Waves.** The `sea` demo's wind speed comes from `WeatherSim`, so whitecaps and grass agree.
  - **Walkable world.** `perf--one-walkable-world-step-out-of-a-furnished-cottage-onto-the-landscape-under-one-live-sun-with-exterior-portals` milestone M3 reuses this schedule instead of writing its own.
  - **Snow.** `simbiguity-snow` settles on the sill when `frost_mm` / sub-zero rain appears.

## Implementation

### 1. The coupling schedule module

**New file**: `crates/simbiguity-render-wasm/src/weather_coupling.rs`

- **`pub enum Stage`** and **`pub const DAY_SCHEDULE` / `TICK_SCHEDULE`**: the fixed order, each stage with a teaching doc comment naming what flows (units included).
- **`pub fn outdoor_wind_in_room_frame(wind_en: Vec2, facing_deg: f64) -> Vec2`**: compass to room frame.
- **`pub struct SurfaceHistory`**: owns the sill `Sheet` (8 × 4 cells, `SheetMaterial::from_material(sandstone, 0.03)`) and a `NightSurface`.
  - `step_day(dt, &Weather, sun_elevation_deg)` follows the order above.
    - Rain volume per step is `r · dx² · dt`, added to each cell with `Sheet::wet_at`.
    - The air is `AmbientAir::new(T, RH)`.
    - The night surface is seeded at midnight from the weather's `temperature_c` and `dew_point_c`.
    - Dew evaporates after sunrise at `evaporation_flux_m_per_s`.
  - `surface_weather(time_s, wind_xz) -> SurfaceWeather` returns `soak = max(sheet mean wetness, dew film fraction)` and `puddle_level` from the surface water.
  - Accessors: `dew_mm()`, `sill_wetness()`.
- **`pub struct GardenWind`**: `simbiguity_plants::WindField` + `GrassField` (24 × 16 tiles over x ∈ [3.4, 11.4] m, z ∈ [−4, 4] m) + `Gusts`.
  - `tick(dt, mean_room_wind, gustiness)` follows the tick order.
  - `wind_at_window() -> Vec3`.
  - `pack_bend(&mut Vec<u32>)`.
- Tests sit next to the code. Each has a `///` description, and each is listed in Acceptance Values.

### 2. Day clock: wetness and dew in `outdoors()`, plus a Shower sky

**File**: `crates/simbiguity-render-wasm/src/weather_scene.rs`

- In `outdoors()`, create a `SurfaceHistory` beside `RoomModel` and call `step_day` in the existing 300 s loop, before `sim.step`. Add `pub surface: SurfaceHistory` to `Outdoors`.
- In `WeatherRoom::show`:
  - set `scene.surface_weather` from `out.surface.surface_weather(..)`;
  - give the sill, paving and wall nodes `MaterialWeather::for_catalog("sandstone", 1.0)`;
  - keep `scene.set_rain` only for the drops on the glass (`rain_mm_per_h`), with outdoor wetness now coming from the surface-weather layer.
- Add a fifth sky, `"shower"`, to `SKIES` in `weather_sim`: dry until 13:00, 6 mm/h from 13:00 to 14:00, clearing by 15:00.

### 3. Real-time clock: one gust field moves grass and curtain

**File**: `crates/simbiguity-render-wasm/src/weather.rs`

- `WeatherView::tick` keeps a `Lockstep::new(FixedClock::new(Seconds(CLOTH_DT)).with_max_steps(6))` and moves its loop body into `advance_with`. Each step calls `GardenWind::tick`, then `room.tick(CLOTH_DT, room_wind(window sample), rain, time_s)`.
- `room_wind_now()` reads the new `wind_at_window()` method (added in step 1), so the "Right now" readout is the gust that is actually at the curtain.
- `WX_READOUT_COUNT` goes from 17 to 20, adding dew mm, sill wetness 0..1 and gust travel time s.
- **File**: `crates/simbiguity-render-wasm/src/weather_scene.rs`: `WeatherRoom::new` adds `scene.grass = Some(GrassLayer { .. })`.
  - Blades come from the meadow builder (`scatter_meadow`), restricted to the garden strip beyond the wall (x > 3.4 m) and visible through the window.
  - `bend_texels` is refreshed from `GardenWind::pack_bend` after each tick.

### 4. Bridge dependency and layer note

**File**: `crates/simbiguity-render-wasm/Cargo.toml`

- Add `simbiguity-plants = { path = "../simbiguity-plants", features = ["std"] }` under the weather-demo exception comment: "the weather demo's garden grass bends in the same gust field as the curtain".
- Register `mod weather_coupling` in `crates/simbiguity-render-wasm/src/lib.rs`.
- Add the speed tests to `crates/simbiguity-render-wasm/timing-inventory.toml`.
- Run `cargo run -p xtask -- exports` and `headers`: export names are unchanged, but the readout length changes.

### 5. Page: readouts, Shower button, blurb

**File**: `site/demos/weather/readouts.js`

- Add `dewText(mm)` ("none", "0.12 mm"), sill wetness as a percentage, and `gustDelayText(s)`, all pure and tested in `readouts.test.js`.
- `site/js/weather-bridge.js`: `SKIES` gains `"shower"`. `site/demos/weather/state.js`: `LABELS.sky.shower = "Shower after lunch"`, with `state.test.js` covering it.
- Add the three new rows to `site/demos/weather/index.html`, and say in the `demo.toml` blurb that engines are coupled by a fixed schedule. Add `"weather.coupled.schedule"` to `capabilities`.

### 6. Recipe 5 in the coupling cookbook

**File**: `docs/coupling.md`

- Add "Recipe 5: Weather → wet stone, dew, grass and curtain (a coupled schedule)":
  - what flows, with units;
  - both stage tables in order;
  - why the order is fixed;
  - the physics checks (`Δt = d/U`, Monteith's dew limit, drying by Magnus–Tetens evaporation flux);
  - a link to `crates/simbiguity-render-wasm/src/weather_coupling.rs` as the full tested example.
- Add a short pointer to Recipe 5 in `ARCHITECTURE.md`'s "Combining engines happens in your program" paragraph.

## Reused existing code

- `crates/simbiguity-render-wasm/src/weather_scene.rs`: the room, curtain, `outdoors()` day loop, `room_wind`, `gusts`, `gustiness`, `CLOTH_DT` and `DAY_STEP_S`. This is the existing weather + sky + physics coupling, and the plan extends it rather than replacing it.
- `crates/simbiguity-render-wasm/src/weather.rs`: `WeatherView::tick` and `readouts`.
- `crates/simbiguity-core/src/lockstep.rs` (`Lockstep::advance_with`) and `crates/simbiguity-core/src/clock.rs` (`FixedClock::with_max_steps`).
- `crates/simbiguity-plants/src/grass.rs`: `WindField` (gusts carried along at the mean wind) and `GrassField::step_with` / `pack_bend_rgba8`. `crates/simbiguity-wind-wasm/src/scene.rs` is the existing example of passing a wind field to grass.
- `crates/simbiguity-weather/src/moist/night.rs`: `NightSurface`, `NightSurfaceState::dew_mm`, `NightSurfaceInput`. `crates/simbiguity-weather/src/noise.rs`: `Gusts`.
- `crates/simbiguity-moisture/src/sheet.rs` (`Sheet::wet_at`, `set_air`, `mean_moisture`, `surface_water_grid`), `crates/simbiguity-moisture/src/step.rs` (`step_seconds`) and `crates/simbiguity-moisture/src/evaporation.rs` (`AmbientAir`, `evaporation_flux_m_per_s`).
- `crates/simbiguity-render/src/surface_weather/state.rs` (`SurfaceWeather`) and `crates/simbiguity-render/src/surface_weather/material.rs` (`MaterialWeather::for_catalog`). `crates/simbiguity-render-wasm/src/surface_weather_scenes/street.rs` is the precedent for building `SurfaceWeather` by hand from moisture results.
- `crates/simbiguity-render/src/scene.rs`: `GrassLayer`.
- The `docs/coupling.md` recipes 1–4 and `crates/simbiguity/examples/coupling_recipes.rs` set the style for Recipe 5.
- `simbiguity_core::timing::measure_interleaved_ratio` / `check_ratio_budget` for the speed guards.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| gust_reaches_curtain_after_crossing_the_garden | 1.2 | ± 0.0167 s | required | Cross-correlation peak lag between a garden tile 7.2 m upwind and the window at U = 6 m/s; Taylor's Δt = d/U |
| wind_turns_from_compass_into_the_room_frame | 0.0 | ± 1e-12 | required | A west wind through a west-facing window is pure −x (into the room); the z component is exactly zero |
| schedule_runs_in_its_documented_order | 0 | exact | required | Number of out-of-order stages recorded by a probe over 10 day steps and 60 ticks |
| coupled_room_replays_bit_identically | 0 | exact | required | Fingerprint difference after 600 ticks plus a full storm day, two runs with the same seed |
| dew_on_a_clear_night_stays_under_half_a_millimetre | ≤ 0.5 | 0 | required | mm; Monteith's physical limit on dew per night; clear sky, London June, 04:30 |
| clear_night_leaves_visible_dew_at_dawn | ≥ 0.02 | 0 | target | mm; Clear, calm sky (2.5 m/s, 0.05 cloud) at 04:30 |
| overcast_night_leaves_less_dew_than_a_clear_one | ≤ 0.5 | 0 | required | ratio dew(overcast) / dew(clear) at 04:30; cloud blankets the longwave loss |
| sill_soaks_in_the_shower_and_dries_after | ≥ 0.6 | 0 | required | Sill wetness at 14:00, Shower sky; at 18:00 the wetness must also be below the 14:00 value and above 0 |
| sill_drying_follows_the_evaporation_flux | 1.0 | ± 0.15 | target | Water lost 15:00–16:00 ÷ (`evaporation_flux_m_per_s` × area × 3600 s) |
| dry_noon_frame_is_unchanged_by_coupling | 0 | exact | required | Clear sky, 12:00, grass hidden: frame words match the pre-change fixture (realism guard against side effects) |
| coupled_day_cost_ratio | ≤ 3.0 | 0 | target | Median ratio; `outdoors()` with SurfaceHistory vs the weather-only day loop, interleaved (speed guard) |
| coupled_tick_cost_ratio | ≤ 1.5 | 0 | target | Median ratio; One tick with grass and cloth vs cloth only, interleaved (speed guard) |
| weather_room_p95_frame_ms | ≤ 16.7 | 0 | advisory | ms; Browser survey on the reference Mac (today 16.7 ms p95, readyMs 2609) |
| weather_room_ready_ms | ≤ 3000 | 0 | advisory | ms; The day-clock work must not push first paint past 3 s (today 2609 ms) |

## Scenarios to Demonstrate

1. **Dew at dawn:** `/demos/weather/#sky=clear&hour=4.5&t=3`. The grass and sill look damp and glossy, and the readouts show Dew ≈ 0.1 mm and a sill wetness above 0%.
2. **Same dawn under cloud:** `/demos/weather/#sky=overcast&hour=4.5&t=3`. Visibly drier, with less than half the clear night's dew in the readout.
3. **Storm gust crossing the garden:** `/demos/weather/#sky=storm&hour=21&facing=w&t=4`. The garden grass is flattened by a gust while the curtain billows into the room. The readout shows the gust travel time (about 0.5 s at 14 m/s) and the stone is dark and wet.
4. **Shower, then drying:** `/demos/weather/#sky=shower&hour=14&t=3` shows the sill soaked with drops on the glass. `/demos/weather/#sky=shower&hour=17.5&t=3` shows the sill lighter and partly dry, with no drops on the glass and a sill wetness below the 14:00 value.