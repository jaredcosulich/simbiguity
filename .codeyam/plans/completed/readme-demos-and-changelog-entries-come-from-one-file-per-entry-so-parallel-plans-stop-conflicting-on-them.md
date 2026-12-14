---
title: "README demos and changelog entries come from one file per entry, so parallel plans stop conflicting on them"
mode: backend
createdAt: "2026-12-14T22:16:20Z"
source: manual
---

## Summary

Every plan that adds an engine or demo appends a bullet to `README.md`'s "Demos" list and a line to `CHANGELOG.md`'s `## [Unreleased]` → `### Added`, so plans built in parallel on one branch collide on those two lists in nearly every sync. On 2026-12-14 six codeyam-fleet machines shared `fast-sim-6` (25 commits in 3 hours); `simbiguity-5` spent 34 minutes in Pre-Commit Sync, two of its syncs stopping on "RESOLVE NOW … genuine source-file conflict(s)" that included `README.md`, and the owed run listed `CHANGELOG.md` and `README.md` among the hand-merged files. This plan gives each entry its own file: a demo describes itself in its own folder, and a change note lives in its own fragment, and the two lists are generated from them — so two plans touch two different files and never conflict.

## Key Decisions

- **Demos describe themselves.** Each `site/demos/<name>/` gets `demo.toml` (title, one-paragraph blurb with its links, crates it uses, order key). `cargo run -p xtask -- readme` rewrites only the region of `README.md` between `<!-- demos:start -->` and `<!-- demos:end -->` from them; everything else in the README stays hand-written. A repo-rules test fails when the region is stale, naming the command to run.
- **Changelog fragments, assembled at release.** A plan adds `changelog.d/<slug>.md` with a front-matter section (`added` / `changed` / `fixed` / `breaking`) and its bullet(s). `## [Unreleased]` in `CHANGELOG.md` is generated from the fragments (`xtask changelog`, run by the same staleness check); `xtask release` folds the fragments into the `## [<version>]` section it already requires and deletes them. Existing released sections stay as written.
- **The site's demo manifest comes from the same files.** `site/demos/manifest.json` (an array of `{slug, title, description, capabilities, thumbnail}`, one per demo) is a second central demo list that every demo plan appends to; on 2026-12-14 `simbiguity-6`'s syncs at 23:26Z and 23:33Z owed test runs for a hand-merged `site/demos/manifest.json`. Generate it from the same per-demo `demo.toml` (which therefore also carries `capabilities`), with the same staleness check.
- **Migration in one pass.** The current README demo bullets become `demo.toml` files (61 demos) and the current Unreleased bullets become fragments, so the generated output matches today's text before any new entry is added.

## Implementation

### 1. Per-demo metadata and the README generator

**New file**: `site/demos/<name>/demo.toml` for each of the 61 demos (generated once from the current README bullets).

**File**: `xtask/src/main.rs` — add a `readme` subcommand that renders the Demos region.

**File**: `README.md` — wrap the Demos list in the generated-region markers.

### 2. Changelog fragments

**New file**: `changelog.d/README.md` explaining the fragment format.

**File**: `xtask/src/release.rs` — read fragments into the release section (it already checks `## [<version>]` is non-empty), then remove them; add a `changelog` subcommand rendering `## [Unreleased]`.

### 3. Staleness checks

**File**: `repo-rules/src/repo_hygiene_tests.rs` — the README Demos region and the Unreleased section must equal the generator output.

## Reused existing code

- `xtask/src/release.rs` — the release command and its CHANGELOG section check ("CHANGELOG.md has no `{heading}` section").
- `repo-rules/src/repo_hygiene_tests.rs` and `repo-rules/src/architecture_tests.rs` — existing README/CHANGELOG checks to extend.
- `site/demos/` (61 demo folders, each with `index.html` and `thumb.png`).
- Existing-implementation survey: there is no `changelog.d/` and no per-demo metadata file today; the README Demos list is hand-written.

## Investigation

codeyam-fleet's `simbiguity-5` (`/opt/codeyam-fleet/workload/repo`), 2026-12-14, `.codeyam/state/command-output/runs/pre-commit-sync-*.txt`: 21:13:47Z `Error: RESOLVE NOW: the rebase has genuine source-file conflict(s) …` listing `.codeyam/data-structure.json`, `README.md`, `crates/simbiguity-plants/capabilities.toml`, `repo-rules/src/timing_budget.rs`, `site/js/engines/plants.js`, `site/pkg-budget.txt`; 21:40:52Z `Running the tests owed by the hand-merged file(s) CHANGELOG.md, README.md, …`. `command-stats.jsonl`: `editor pre-commit-sync runs 4 total 27.5m failed 3`. `git log --since="3 hours ago" origin/fast-sim-6` → 25 commits.

## Scenarios to Demonstrate

- Two plans each adding a demo and a changelog note on one branch: both sync with no conflict, and the README and Unreleased section show both.
- A demo whose `demo.toml` changed without regenerating: the repo-rules check fails and names `cargo run -p xtask -- readme`.
- `xtask release`: the Unreleased fragments become the new version's section and the fragment files are removed.