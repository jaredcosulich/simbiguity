---
title: "The README crate table lists every crate that exists, generated from each Cargo.toml"
mode: backend
createdAt: "2026-12-27T11:04:30Z"
source: manual
---

## Summary

The first table a new reader meets in `README.md` is headed "Crates (planned)" and lists 13 crates. The workspace has 62 non-bridge crates. Two of the 13 rows name crates that do not exist (`simbiguity-markets`, `simbiguity-plot3d`; the plotting crate is `simbiguity-plot`). About fifty engines and libraries that do exist are missing, among them glaciers, optics, sky, weather, ciphers, epidemics and neurons. A learner choosing "just the engine I need" cannot find most of them, and the "(planned)" heading makes a shipped 0.6 release look like a sketch. This plan generates the table from each crate's own `Cargo.toml` `description`, grouped by the layer `repo-rules` already assigns, and fails `repo-rules` when it goes stale. That is the same pattern the Demos list already uses.

## Investigation

- `README.md` line 14 is `## Crates (planned)`, and lines 18–30 hold the hand-written table. `simbiguity-markets` (line 25) and `simbiguity-plot3d` (line 28) do not exist under `crates/`.
- `ls crates | grep -v -- -wasm` gives 62 crates. Every crate's `Cargo.toml` has a `description`. Examples: `crates/simbiguity-ciphers/Cargo.toml` has "Classical ciphers: Caesar shift, keyword substitution, Vigenere and frequency analysis.", and `crates/simbiguity-plot/Cargo.toml` has "Time-series charts and 2D plotting compiled to simbiguity-render draw commands."
- `repo-rules/src/layers.rs` maps every workspace crate to a `Layer` (`Foundation`, `Runtime`, `Engine`, `Presentation`, `View`, `Bridge`). That is the grouping the table should use.
- The Demos list solved the same drift already. `repo-rules/src/readme_demos.rs` rewrites only the region between `<!-- demos:start -->` and `<!-- demos:end -->` (`render_readme`, `write_readme`, `check_readme`). `xtask/src/release.rs::readme` regenerates it, and `check_readme` fails with the regeneration command.
- `xtask/src/new_engine.rs` (`print_scaffold_summary`) already lists `README.md` as a generated file when an engine is scaffolded, so a generated crate table stays current for new engines at no extra cost.
- Nothing in `repo-rules` checks the crate table today. `grep -rn "Crates (planned)" repo-rules xtask` finds nothing.

## Key Decisions

- **Generate from `Cargo.toml` `description`, not from a new metadata file.** The description is already written for crates.io, and it is what the reader sees there. A second copy would drift the same way.
- **Group by `Layer`, and leave bridges out.** `*-wasm` bridges and `View` crates are not imported on their own by a Rust user. One line under the table points to them ("each engine also has a `-wasm` browser bridge; see the browser API guide"). Foundation, Runtime, Engine and Presentation get one sub-table each, with crates sorted by name inside it.
- **Retitle to `## Crates`.** "Planned" is false for every crate that is listed.
- **Same marker pattern as Demos (`<!-- crates:start -->` / `<!-- crates:end -->`)**, so `cargo run -p xtask -- readme` regenerates both regions in one pass.

## Implementation

### 1. Render the crate table

**New file**: `repo-rules/src/readme_crates.rs`

Read each workspace member's `name` and `description` with `load_workspace_packages` from `repo-rules/src/publish_manifest.rs`, which already parses `description` into `PackageFacts`. Look up its layer, drop `Bridge` and `View`, and render one Markdown table per layer. Add `render_crate_region`, plus `check` and `write` functions shaped like `check_readme` / `write_readme`. A crate with no layer entry or no description is an error that names the crate.

### 2. Wire it into the README regeneration and the rule check

**File**: `repo-rules/src/readme_demos.rs`

Have `write_readme` and `check_readme` (or a thin wrapper beside them) also rewrite and verify the crates region, so one `xtask readme` call regenerates both. The stale message names `cargo run -p xtask -- readme`.

### 3. Replace the hand-written table

**File**: `README.md`

Replace lines 14–30 with `## Crates`, the markers, and the generated content. The intro sentence and the ARCHITECTURE.md pointer stay as they are.

## Reused existing code

- `render_readme`, `write_readme` and `check_readme` from `repo-rules/src/readme_demos.rs`: the marker-region rewrite and the staleness message
- `load_workspace_packages` / `PackageFacts` from `repo-rules/src/publish_manifest.rs`: crate names and descriptions
- `Layer` from `repo-rules/src/layers.rs`: grouping
- `first_difference` from `repo-rules/src/public_api.rs`: the stale diff excerpt
- `xtask/src/release.rs::readme`: the existing regeneration entry point

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `readme_crate_table_lists_every_importable_crate` | 0 | — | required | missing or extra crate rows vs workspace minus bridges/views |
| `readme_crate_table_is_current` | 0 | — | required | stale-region diffs |

## Scenarios to Demonstrate

- The README crate table rendered with all four layer groups, including ciphers, glaciers and sky
- A crate whose `description` was edited, so `repo-rules` fails and names `cargo run -p xtask -- readme`
- A newly scaffolded engine (`cargo xtask new-engine demo --dry-run`) appearing in the regenerated table