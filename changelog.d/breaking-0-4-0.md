---
section: breaking
---
- **`SpeciesKind` gained `Beech` (`simbiguity-plants`).** `SpeciesKind::ALL` is now `[SpeciesKind; 7]`, so an exhaustive `match` on `SpeciesKind` needs a `Beech` arm and code that names the array type `[SpeciesKind; 6]` should use `SpeciesKind::ALL.len()` instead.
- **`Species` has a new public field `roots: RootTraits` (`simbiguity-plants`).** Code that builds a `Species` with a struct literal must add `roots`; start from a preset (`kind.species()` or `Species::oak()` etc.) and override the fields you need.
- **`Uniform::COUNT` is now 102 (`simbiguity-render`).** A new uniform slot (`u_cloudCoverage`, 101) was added; executors that size uniform tables from `Uniform::COUNT` pick it up automatically, but hard-coded `101` must be updated.
- **`simbiguity-circuits-wasm::golden` was removed.** The bridge now uses the shared determinism contract (`simbiguity-core::determinism` and `determinism.toml`); use `check_golden` / `parse_golden_file` from `simbiguity-core` instead.
