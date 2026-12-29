---
title: "Browser API version numbers that mean something: a removed or changed export fails the build unless the bridge's version goes up"
mode: backend
createdAt: "2026-12-27T22:20:30Z"
source: manual
---

## Summary

simbiguity already has a browser API for outside programs: every bridge uses the `<engine>_<noun>_<verb>` naming pattern, exports `<engine>_abi_version()`, has an ES module under `site/js/engines/`, is documented in `site/docs/browser-api.md`, and ships in tagged releases (v0.1.0 through v0.6.0). The version number is the weak point. `browser-api.md` promises that a bridge's version "goes up by one whenever an export is renamed, removed or changes meaning", but nothing enforces that. v0.6.0 broke the promise: it removed `glaciers_encode` and `glaciers_commands_ptr` from the glaciers bridge (CHANGELOG.md "Removed or moved bridge helpers") and left `glaciers_abi_version()` at 1. A game that pairs a v0.5.0 `glaciers.js` with a v0.6.0 `.wasm` therefore passes the version check and then fails on the first missing function, which is the crash the version check exists to prevent. This plan makes the number trustworthy. A removed or changed export fails the build unless the bridge's version goes up, each JS module's version is checked against its bridge's, glaciers is corrected to version 2, and each release says which version every bridge speaks.

## Investigation

- **The broken promise, with proof.** `api/simbiguity-glaciers-wasm.txt` at tag v0.5.0 lists `lib.rs: pub extern "C" fn glaciers_encode(handle: usize, width: u32, height: u32) -> i32` and `lib.rs: pub extern "C" fn glaciers_commands_ptr(handle: usize) -> *const u32`. At v0.6.0 and at HEAD both are gone, and `crates/simbiguity-glaciers-wasm/src/status.rs` still has `pub const ABI_VERSION: u32 = 1;`. `site/js/engines/glaciers.js` still says `export const ABI_VERSION = 1;`. Removed export signatures were found by comparing each `api/*-wasm.txt` against the tag (with the `file.rs:` prefix stripped). Since v0.6.0 the only further drops are re-export lists (`pub use presets::{…}` in physics) and a `pub const` in render, not `extern "C"` functions.
- **No rule exists.** `repo-rules/src/bridge_api_tests.rs` has `every_export_follows_the_naming_pattern`, `every_bridge_reports_its_abi_version` (only checks that the export exists), `generated_bridge_exports_are_up_to_date` and `bridge_exports_match_js_and_docs`. None compares the export set against an earlier one. `repo-rules/src/public_api.rs` (`listing`) produces the `api/*.txt` listings, and `public_api_listing_matches` in `repo-rules/src/public_api_tests.rs` only checks that the listing is current, so the listing changes along with the code and never blocks a removal. Its header says only "note it in CHANGELOG.md".
- **JS and Rust versions are not tied together.** `site/js/engines/engines.test.js` checks each module against fake exports built from the module's own `ABI_VERSION`, so a module and its bridge can disagree and every test still passes. Nothing in `repo-rules` reads a JS `ABI_VERSION`.
- **The number is spelled in two ways.** 36 bridges define `pub const ABI_VERSION: u32 = 1;` (usually in `status.rs`). 17 return a bare `1` from `<engine>_abi_version()`: bioelectric, ciphers, hemodynamics, learn, lightning, locomotion, morphogenesis, neurons, optics, perception, rhythms, rivers, signals, sky, turbid, weather and wildfire. A rule cannot read a version that is only a literal inside a function body.
- **Releases don't state versions.** `scripts/package-release.sh` zips `site/pkg/*.wasm`, `site/js`, `site/docs/browser-api.md` and `site/examples/box-drop`. `.github/workflows/release.yml` creates the release with fixed notes ("Browser API and native C library files…"). Neither the bundle nor the notes say which version each bridge speaks or which bridges changed, and `browser-api.md` says "all bridges are at **1**" as fixed prose.

## Key Decisions

- **Keep a committed record of each bridge's exports at its current version, and compare against it.** Add `api/browser-abi/<engine>.txt`, which holds the version number and the `extern "C"` signatures that version promises. The rule fails when a recorded signature is missing or changed in source while the source version still equals the recorded one. Adding an export is allowed and is appended to the record. This gives a unit test with no git and no network, in line with the project's testing rules. Comparing against the previous release tag would need git history in a unit test and would not work in a shallow CI checkout.
- **The regenerator can't hide a break.** The xtask command that rewrites the record refuses to drop or change a recorded line unless the source version is higher than the recorded one. Regenerating can therefore never be the "fix" for a failing check, which is how the `api/*.txt` listing let the glaciers removal through.
- **One `ABI_VERSION` constant per bridge.** Move the 17 bare `1` literals to `pub const ABI_VERSION: u32 = 1;` in each bridge's `status.rs` (or `lib.rs` where it has no `status.rs`), returned by `<engine>_abi_version()`. Then the rule reads one spelling, and `xtask new-engine` already scaffolds that shape (`xtask/src/new_engine_templates_bridge.rs`).
- **Correct glaciers to 2 rather than pretending v0.6.0 didn't happen.** After the bump, an old `glaciers.js` refuses a new `.wasm` with the readable mismatch message instead of crashing. Record the bump in `changelog.d/`, explaining it as the version that v0.6.0 should have carried.
- **Don't rename or remove anything else.** This plan enforces the rule and fixes the one known break. It does not tidy names.

## Implementation

### 1. One readable version constant in every bridge

**File**: `crates/simbiguity-sky-wasm/src/lib.rs` (and the same in the other 16 bridges listed under Investigation)

Replace the literal in `<engine>_abi_version()` with `ABI_VERSION`, defined once as `pub const ABI_VERSION: u32 = 1;`. Then regenerate `api/*-wasm.txt` with `cargo run -p xtask -- public-api`. Add a check to `bridge_api_tests.rs` that every bridge defines the constant and that its `_abi_version` export returns it.

### 2. Recorded export sets per version

**New file**: `api/browser-abi/<engine>.txt` (one per bridge, written by xtask)

**File**: `repo-rules/src/bridge_exports.rs`

Add a renderer and parser for the record. The first line is `abi_version = N`, followed by one line per `extern "C"` signature, sorted. Reuse the signature lines that `public_api::listing` already produces, filtered to `extern "C"`. Add the writer to an existing xtask subcommand (`exports` or `public-api` in `xtask/src/main.rs`). It appends new signatures freely, and it refuses with a clear message to drop or change a recorded line while the source `ABI_VERSION` equals the recorded one. When the source version is higher, it rewrites the record at the new version.

### 3. The rules

**File**: `repo-rules/src/bridge_api_tests.rs`

- `removed_exports_raise_the_abi_version`: for every bridge, each recorded signature exists unchanged in source, or the source `ABI_VERSION` is greater than the recorded version. The failure names the bridge, the missing or changed signatures, and the fix: "raise ABI_VERSION in <crate>/src/status.rs and in site/js/engines/<engine>.js, then run `cargo run -p xtask -- exports`".
- `abi_record_is_current`: the record's version equals the source `ABI_VERSION` and lists every current `extern "C"` export, so a new export cannot slip in unrecorded.
- `js_module_speaks_its_bridges_abi_version`: each `site/js/engines/<engine>.js`'s `export const ABI_VERSION = N` equals its bridge's constant.

### 4. Correct glaciers and the docs

**File**: `crates/simbiguity-glaciers-wasm/src/status.rs`

**File**: `site/js/engines/glaciers.js`

**File**: `site/docs/browser-api.md`

Raise glaciers to 2 in both files. In the "Versions" section, replace "all bridges are at **1**" with a sentence saying the versions are listed per bridge in the reference tables and in the release's `browser-api-versions.json`, and state that the build now enforces the bump rule. Add a `changelog.d/` fragment for the glaciers correction.

### 5. Releases say which version each bridge speaks

**File**: `scripts/package-release.sh`

**File**: `.github/workflows/release.yml`

Write `browser-api-versions.json` (an `engine`, `wasm` file name and `abiVersion` for every bridge, read from the records in `api/browser-abi/`) into the zip and attach it to the release beside the `.wasm` files. Use the CHANGELOG.md section for the tag as the release notes in place of the fixed text, so a game developer can see what changed. Add `cargo test -p repo-rules bridge_api` to the release job's existing check step, which already covers it by name filter. Confirm that the new tests' names match that filter.

## Reused existing code

- `discover_bridges`, `rust_exports` and `BridgeInfo` from `repo-rules/src/bridge_exports.rs`: bridge discovery and the export set
- `listing` from `repo-rules/src/public_api.rs`: full signatures for the record
- `bridge_api_tests.rs` helpers `bridges` and `exports_of`: where the new tests sit
- `BridgeVersionError` and `bridgeFromExports` in `site/js/engines/bridge.js`: the existing readable-mismatch path, unchanged
- `xtask/src/new_engine_templates_bridge.rs`: already scaffolds the `ABI_VERSION` constant shape that step 1 standardises on

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `removed_exports_raise_the_abi_version` | 0 | exact | required | bridges with a dropped or changed signature at an unchanged version |
| `js_module_speaks_its_bridges_abi_version` | 0 | exact | required | modules whose ABI_VERSION differs from their bridge |
| `abi_record_is_current` | 0 | exact | required | stale or missing records |

## Tests

- `removed_exports_raise_the_abi_version` against a fixture record listing a signature that the source doesn't have: fails at an equal version and passes once the source version is higher.
- The xtask record writer refuses to drop a line at an equal version (unit test on the pure merge function, no disk).
- After the fix, loading a v1-speaking glaciers module against the version-2 bridge in `engines.test.js` style fake exports throws `BridgeVersionError`.

## Scenarios to Demonstrate

- A release bundle's `browser-api-versions.json` listing every bridge, with glaciers at 2
- The `removed_exports_raise_the_abi_version` failure message for a deliberately removed export, naming the bridge and the fix
- An old glaciers module refusing the new bridge with the "Download both files from the same release" message