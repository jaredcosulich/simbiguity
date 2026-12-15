---
title: "Generate site/demos/manifest.json from demo.toml and require demo.toml for every demo"
mode: backend
createdAt: "2026-12-15T11:34:44Z"
source: manual
---

## Summary

Two gaps remain in how demos describe themselves on `fast-sim-6`: (1) `site/demos/wildfire/` is missing a `demo.toml`, so `load_demos` silently skips it and Wildfire is absent from `README.md`; and (2) `site/demos/manifest.json` is still a hand-maintained central list that parallel demo plans conflict on, because the post-completion amendment in `1f908cac` was committed into `.codeyam/plans/completed/` and never executed. This plan makes `site/demos/<slug>/demo.toml` the single source of truth for **both** `README.md`'s Demos region and `site/demos/manifest.json`, adds the missing `site/demos/wildfire/demo.toml`, and enforces via `repo-rules` that every demo directory has a `demo.toml` and that both generated artifacts stay in sync.

## Key Decisions

- **Require `demo.toml` for every demo directory.** Any directory under `site/demos/<slug>/` containing an `index.html` must have a `demo.toml`. `load_demos` (or a dedicated completeness check called by `check_readme` and `check_manifest`) returns an error naming the offending directory instead of silently skipping it as `repo-rules/src/readme_demos.rs:49` does today.
- **Carry gallery manifest fields in `demo.toml` with clean defaults.** Extend `DemoMeta` and `parse_demo_toml` with optional `manifest_title` (defaults to `title`), optional `description` (defaults to `blurb`), `capabilities` (`Vec<String>`, defaults to empty), optional `thumbnail` (defaults to `<slug>/thumb.png`), and optional `manifest_order` (integer preserving gallery card order independently of README order, falling back to `order` then `slug`). That keeps existing `README.md` prose and existing `site/demos/manifest.json` card text intact without forcing them to be identical.
- **One-pass migration with zero unintended drift.** Populate the manifest fields across all existing `site/demos/*/demo.toml` files (and add `site/demos/wildfire/demo.toml`) so `cargo run -p xtask -- manifest` reproduces the existing `site/demos/manifest.json` entries cleanly and `cargo run -p xtask -- readme` adds Wildfire to `README.md`.
- **Single-command ergonomics and staleness checks.** Add `xtask manifest` (and keep `xtask readme` working; optionally let `xtask demos` run both) plus a `repo-rules` hygiene test that fails when `site/demos/manifest.json` is stale or any demo directory lacks `demo.toml`, naming the exact regeneration command.

## Implementation

### 1. Extend `DemoMeta`, parser, and completeness check

**File**: `repo-rules/src/readme_demos.rs`

Add `capabilities: Vec<String>`, `description: Option<String>`, `manifest_title: Option<String>`, `thumbnail: Option<String>`, and `manifest_order: Option<u32>` to `DemoMeta`. Add a directory-completeness check (`check_all_demos_have_toml` or inside `load_demos`) that errors if any `site/demos/<slug>/` directory containing `index.html` is missing `demo.toml`. Add `render_manifest_json(demos: &[DemoMeta]) -> String`, `write_manifest(root: &Path) -> Result<bool, String>`, and `check_manifest(root: &Path) -> Result<(), String>`.

**File**: `repo-rules/src/readme_demos_parse.rs`

Parse the new optional keys (`capabilities`, `description`, `manifest_title`, `thumbnail`, `manifest_order`) using the existing zero-dependency TOML subset helpers (`parse_string`, `parse_blurb_value`, `collect_array_value`, `parse_string_array`, `parse_order_value`).

### 2. Wire `xtask` generation and `repo-rules` staleness tests

**File**: `xtask/src/release.rs`

Add `pub fn manifest(root: &Path) -> Result<(), String>` calling `readme_demos::write_manifest(root)` (mirroring `release::readme`).

**File**: `xtask/src/main.rs`

Register the `"manifest"` subcommand dispatching to `release::manifest(&repo_root())` alongside `"readme"` and `"changelog"`.

**File**: `repo-rules/src/repo_hygiene_tests.rs`

Add tests calling `check_manifest(&repo_root())` and asserting every `site/demos/<slug>/index.html` directory has a `demo.toml` (right next to `readme_demos_region_matches_demo_manifests`).

**File**: `repo-rules/src/readme_demos_tests.rs`

Add unit tests for parsing the new manifest fields, deterministic JSON serialization, staleness detection naming `cargo run -p xtask -- manifest`, and rejecting a demo directory that has `index.html` without `demo.toml`.

### 3. Add `site/demos/wildfire/demo.toml` and migrate existing `demo.toml` files

**New file**: `site/demos/wildfire/demo.toml`

Add Wildfire's `title`, `blurb`, `crates = ["simbiguity-wildfire", "simbiguity-wildfire-wasm"]`, `order`, `description`, and `capabilities = ["wildfire.rothermel.spread", "wildfire.mtt.elliptical", "wildfire.byram.intensity"]`.

**File**: `site/demos/manifest.json`

Backfill `capabilities`, `description`, `manifest_title`, `thumbnail`, and `manifest_order` from `site/demos/manifest.json` into each `site/demos/<slug>/demo.toml`, then regenerate both `README.md` (`cargo run -p xtask -- readme`) and `site/demos/manifest.json` (`cargo run -p xtask -- manifest`).

## Reused existing code

- `load_demos`, `check_readme`, `write_readme`, `DemoMeta` from `repo-rules/src/readme_demos.rs` (glossary entries: `load_demos`, `check_readme`)
- `parse_demo_toml` from `repo-rules/src/readme_demos_parse.rs` (glossary entry: `parse_demo_toml`)
- `first_difference` from `repo-rules/src/public_api.rs` for actionable staleness diffs
- `release::readme` from `xtask/src/release.rs`
- Existing-implementation survey: `site/demos/manifest.json` currently has no generator in `xtask/` and no staleness check in `repo-rules/`; `load_demos` currently skips directories lacking `demo.toml` at `repo-rules/src/readme_demos.rs:42`.

## Reproduction Test

`load_demos` silently skips a demo directory that contains `index.html` without a `demo.toml` (as happens today for `site/demos/wildfire/`), allowing demos to vanish from `README.md` unnoticed.

**Target**: `repo-rules/src/readme_demos_tests.rs` — run with `codeyam-editor editor refresh-tests --test load_demos_rejects_demo_directory_missing_toml`.

```rust
/// `load_demos` rejects any demo directory containing `index.html` that lacks
/// a `demo.toml` manifest instead of silently omitting it from generated lists.
#[test]
fn load_demos_rejects_demo_directory_missing_toml() {
    let root = scratch("missing-toml");
    let orphan = root.join("site/demos/wildfire");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("index.html"), "<!doctype html>").unwrap();

    let err = load_demos(&root).expect_err("demo dir with index.html must require demo.toml");
    assert!(
        err.contains("wildfire") && err.contains("demo.toml"),
        "expected error naming missing wildfire/demo.toml, got: {err}"
    );
    let _ = fs::remove_dir_all(&root);
}
```

Status: PROPOSED — confirm red at execution. Expected failure: `load_demos(&root)` currently returns `Ok(vec![])`, so `expect_err` panics.

## Scenarios to Demonstrate

- Running `cargo run -p xtask -- readme` and `cargo run -p xtask -- manifest` produces a clean, idempotent result that includes `wildfire` in both `README.md` and `site/demos/manifest.json`.
- Editing any `site/demos/<slug>/demo.toml` without regenerating causes the `repo-rules` manifest staleness test to fail, naming `cargo run -p xtask -- manifest`.
- Creating a `site/demos/foo/index.html` without `demo.toml` causes `load_demos` and `repo-rules` to fail naming `foo/demo.toml`.