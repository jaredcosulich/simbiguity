---
section: added
---
- **Shared 2D field sampling and multi-engine coupling cookbook (`simbiguity-core`, `simbiguity-terrain`, `simbiguity-wind`, `simbiguity-wildfire`, `simbiguity-rivers`, `simbiguity-aeolian`, `simbiguity`).** Added `simbiguity_core::field` (`ScalarField2`, `VectorField2`, `GridField2`, `VectorGrid2`, `ConstantField2`, `ConstantVector2`, `FnField`/`from_fn`, `FnVectorField`/`from_vec_fn`, `rasterize`, `rasterize_vector`, `FieldError`), additive engine adapters (`Heightfield: ScalarField2`, `WindField::horizontal_at_height` / `WindSlice`, `Wildfire::set_wind_from_field`, `RiverField::set_rain_from_field`, `DuneField::set_friction_velocity_from_field`), tested examples `valley_fire.rs` and `coupling_recipes.rs`, and the cookbook in `docs/coupling.md`.
