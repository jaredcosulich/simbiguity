# Combining Engines: The Coupling Cookbook

Simbiguity's central architectural rule is that **engines never depend on each other** (see [`ARCHITECTURE.md`](../ARCHITECTURE.md)). You can import `simbiguity-wildfire` without pulling in `simbiguity-wind` or `simbiguity-terrain`, and you can wire any two engines together in your own program — or swap one out for your own game's data — without changing either crate.

To make multi-engine worlds concise and prevent duplicated grid lookup math, `simbiguity-core` provides a small, `#![no_std]`, zero-allocation **field-sampling vocabulary** in `simbiguity_core::field`:

- `ScalarField2` (`fn sample(&self, x_m: f64, z_m: f64) -> f64`)
- `VectorField2` (`fn sample(&self, x_m: f64, z_m: f64) -> Vec2`)
- `GridField2<'a>` / `VectorGrid2<'a>` — borrowed row-major, cell-centred bilinear adapters
- `ConstantField2` / `ConstantVector2` — uniform fields
- `field::from_fn` / `field::from_vec_fn` — closure adapters (`FnField` / `FnVectorField`)
- `field::rasterize` / `field::rasterize_vector` — sample any field back onto a plain row-major slice

All fields use static dispatch (`&impl ScalarField2` / `&impl VectorField2`), and plain slices remain the primary engine inputs.

## Shared Grid Convention

Every 2D horizontal grid in simbiguity uses the right-handed **Y-up** coordinate frame (`+X` East, `+Y` Up, `+Z` South) and row-major storage `index = row * width + col`, with each sample located at the **cell centre** `((col + 0.5) · cell_size_m, (row + 0.5) · cell_size_m)`.

Example 3×2 grid with `cell_size_m = 10.0`:

| `row` | `col` | `index = row * 3 + col` | Cell centre `(x_m, z_m)` |
|---:|---:|---:|---|
| 0 | 0 | 0 | `(5.0, 5.0)` |
| 0 | 1 | 1 | `(15.0, 5.0)` |
| 0 | 2 | 2 | `(25.0, 5.0)` |
| 1 | 0 | 3 | `(5.0, 15.0)` |
| 1 | 1 | 4 | `(15.0, 15.0)` |
| 1 | 2 | 5 | `(25.0, 15.0)` |

`GridField2` and `VectorGrid2` interpolate bilinearly between adjacent cell centres and clamp any coordinate outside `[0.5 · dx, (n - 0.5) · dx]` to the nearest edge cell centre. `GridField2` agrees bit-for-bit with `simbiguity-wind`'s bilinear sampler.

---

## Recipe 1: Terrain → Wind → Wildfire

Full tested example: [`crates/simbiguity/examples/valley_fire.rs`](../crates/simbiguity/examples/valley_fire.rs).

- **What flows:**
  - `simbiguity-terrain` → `simbiguity-wind`: terrain surface elevations `h(x, z)` in metres (`&hf.heights`), row-major.
  - `simbiguity-terrain` → `simbiguity-wildfire`: the same elevation slice inside `TerrainGrid`.
  - `simbiguity-wind` → `simbiguity-wildfire`: steady base horizontal midflame wind `(vx, vz)` in m/s at `1.5 m` AGL via `WindField::horizontal_at_height(1.5)` (`impl VectorField2`) passed into `Wildfire::set_wind_from_field`.

```rust
use simbiguity::prelude::*;

let mut landscape = LandscapeSim::preset(LandscapePreset::Plateau, 64, 0x7A11E1)?;
for _ in 0..3 {
    landscape.step_years(5_000.0);
}
let hf = landscape.state();

let mut wind = WindField::uniform_roughness(64, 64, &hf.heights, 30.0, 0.03, seed)?;
wind.set_mean_wind(8.0, 270.0, 10.0)?; // 8 m/s westerly at 10 m AGL

let grid = TerrainGrid::new(64, 64, 30.0, hf.heights.clone())?;
let mut fire = Wildfire::uniform(grid, 1, seed)?; // Anderson FM1 (short grass)
fire.set_spotting_enabled(false);
fire.set_dead_moisture(0.06)?;
fire.set_wind_from_field(&wind.horizontal_at_height(1.5))?;
```

- **Physics check:** For Anderson fuel model 1 (`β ≈ 0.00106`), Rothermel's slope factor is `φ_s = 5.275 · β^(-0.3) · tan²θ ≈ 3.70` at `tan θ = 0.30`, so still-air upslope head spread runs at `1 + φ_s ≈ 4.70×` the flat-ground rate. With the `8 m/s` westerly, the fire climbs the valley wall faster upslope than downslope (`> 1.5×`) and runs further East downwind than West upwind (`> 1.5×`), producing a deterministic FNV-1a fingerprint on every machine.

---

## Recipe 2: Terrain → Rivers

Full tested example: `terrain_to_rivers` in [`crates/simbiguity/examples/coupling_recipes.rs`](../crates/simbiguity/examples/coupling_recipes.rs).

- **What flows:**
  - `simbiguity-terrain` → `simbiguity-rivers`: bed elevation `h(x, z)` in metres, sampled via `Heightfield: ScalarField2` and `field::rasterize` (so the river grid can even use a different resolution than the terrain grid).
  - Rainfall rate `r(x, z)` in m/s via `RiverField::set_rain_from_field(&ConstantField2(1e-5))`.

```rust
use simbiguity::core::field::{self, ConstantField2};
use simbiguity::rivers::{Boundary as RiverBoundary, RiverField};
use simbiguity::prelude::*;

let bed = field::rasterize(&hf, w, h, dx);
let mut river = RiverField::new(w, h, &bed, dx, 0.03)?;
river.set_boundaries(
    RiverBoundary::Closed,
    RiverBoundary::Closed,
    RiverBoundary::Closed,
    RiverBoundary::Closed,
);
river.set_rain_from_field(&ConstantField2(1.0e-5))?;
for _ in 0..60 {
    river.step(Seconds(10.0));
}
```

- **Physics check:** With closed boundaries and uniform rainfall `r = 10⁻⁵ m/s` over area `A` for `t = 600 s`, `river.water_volume() / (r · A · t) = 1.0 ± 10⁻⁶` — exact volume conservation.

---

## Recipe 3: Wind → Aeolian Dunes

Full tested example: `wind_to_dunes` in [`crates/simbiguity/examples/coupling_recipes.rs`](../crates/simbiguity/examples/coupling_recipes.rs).

- **What flows:**
  - `simbiguity-wind` → `simbiguity-aeolian`: local friction velocity `u*(x, z)` in m/s wrapped with `field::from_fn(|x, z| wind.friction_velocity_at(x, z))` into `DuneField::set_friction_velocity_from_field`, plus horizontal wind direction `(vx, vz)` from `wind.horizontal_at_height(10.0)` into `DuneField::set_wind_direction`.

```rust
use simbiguity::core::field;
use simbiguity::prelude::*;

let mut wind = WindField::uniform_roughness(nx, nz, &flat_bed, dx, 1.0e-4, 42)?;
wind.set_mean_wind(10.0, 270.0, 10.0)?;

let mut dune = DuneField::new(nx, nz, &initial_sand, dx, GrainMaterial::sand())?;
let u_star = field::from_fn(|x, z| wind.friction_velocity_at(x, z));
dune.set_friction_velocity_from_field(&u_star)?;
dune.set_wind_direction(wind.horizontal_at_height(10.0).sample(cx, cz))?;
```

- **Physics check:** Over flat sand (`z₀ = 10⁻⁴ m`) at `U(10 m) = 10 m/s`, the logarithmic boundary-layer law gives `u* = κ · U / ln(z / z₀) = 0.41 · 10 / ln(10 / 10⁻⁴) ≈ 0.356 m/s`, which exceeds Bagnold's saltation threshold for `0.25 mm` quartz sand (`0.230 m/s`) and drives dune transport.

---

## Recipe 4: Weather Moist Air → Clouds → Lightning

Full tested example: `weather_to_lightning` in [`crates/simbiguity/examples/coupling_recipes.rs`](../crates/simbiguity/examples/coupling_recipes.rs).

- **What flows:**
  - `simbiguity-weather` → `simbiguity-lightning`: lifted surface parcel condensation height (`espy_lcl_m` / `lcl_m`, metres) sets the cloud-base altitude of the `strike_point` discharge domain.
  - `simbiguity-terrain` → `simbiguity-lightning`: a 1D elevation cross-section sampled via `Heightfield: ScalarField2` supplies the grounded terrain profile under the storm.

```rust
use simbiguity::lightning::{strike_point, Structure};
use simbiguity::weather::moist::{Parcel, Sounding, STANDARD_PRESSURE_HPA};
use simbiguity::prelude::*;

let parcel = Parcel::surface(25.0, 15.0)?;
let sounding = Sounding::from_lapse(25.0, 15.0, STANDARD_PRESSURE_HPA, 0.008, 12_000.0)?;
let lifted = parcel.lift(&sounding);

let terrain_profile: Vec<f64> = (0..grid_w)
    .map(|col| hf.sample((col as f64 + 0.5) * cell_m, mid_z))
    .collect();
let cloud_cells = (lifted.espy_lcl_m / cell_m).round() as usize;
let outcome = strike_point(grid_w, cloud_cells, cell_m, &terrain_profile, &structures, 2.0, 7)?;
```

- **Physics check:** Espy's lifting condensation level for `T = 25 °C`, `T_d = 15 °C` is `125 · (25 − 15) = 1250 m`, and the Dielectric Breakdown Model (`|E|^η`) steers the downward leader onto the tallest grounded structure on the ridge.

---

## Writing Your Own Adapter

Because engines depend only on `simbiguity-core`'s traits, any external terrain, heightmap, or procedural field plugs straight into simbiguity in five lines:

```rust
use simbiguity::core::field::{self, ScalarField2};
use simbiguity::rivers::RiverField;

struct MyGameHeightmap {
    scale_m: f64,
}

impl ScalarField2 for MyGameHeightmap {
    fn sample(&self, x_m: f64, z_m: f64) -> f64 {
        self.scale_m * ((x_m * 0.01).sin() + (z_m * 0.01).cos())
    }
}

let map = MyGameHeightmap { scale_m: 12.0 };
let bed = field::rasterize(&map, 32, 32, 10.0);
let mut river = RiverField::new(32, 32, &bed, 10.0, 0.03)?;
```

Neither `MyGameHeightmap` nor `RiverField` knows anything about the other — only the shared `(x_m, z_m)` metre convention.
