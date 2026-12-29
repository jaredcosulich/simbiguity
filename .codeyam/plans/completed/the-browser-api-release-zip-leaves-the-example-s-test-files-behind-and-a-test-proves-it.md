---
title: "The browser-API release zip leaves the example's test files behind, and a test proves it"
mode: backend
createdAt: "2026-12-28T11:44:26Z"
source: manual
---

## Summary

The browser-API release zip ships the example's test files. `scripts/package-release.sh` deletes `*.test.js` from the copied `js/` tree but copies `site/examples/box-drop` whole, so `draw-frame.test.js`, `error-panel.test.js`, `load-physics.test.js` and `readouts.test.js` land in every release for outside programs to trip over (they import `node:test`, which a browser cannot load). Nothing tests the script, which is how the gap shipped. This plan prunes test files from the whole staged tree after every copy, and adds a fast test that runs the packaging over a small fixture and checks what the zip contains.

## Investigation

- `scripts/package-release.sh:46-51`: `cp -R site/js "$out/js"`, then `find "$out/js" -name '*.test.js' -delete`, then `cp -R site/examples/box-drop "$out/examples/box-drop"` with no prune after it.
- `site/examples/box-drop/` holds four `*.test.js` files beside the example's six source files.
- The script is run only by `.github/workflows/release.yml:43` (`sh scripts/package-release.sh "${GITHUB_REF_NAME}"`). No test anywhere invokes it (`git ls-files` finds it only in the workflow).
- The script `cd`s to the repository root computed from its own location (`root="$(cd "$(dirname "$0")/.." && pwd)"`), reads `site/pkg/*.wasm`, `site/js`, `site/docs/browser-api.md`, `site/examples/box-drop` and `api/browser-abi/*.txt`, and writes `dist/`.
- This was raised as an open follow-up by the cycle that built `browser-api-ready-for-outside-programs-stable-names-versions-js-modules-and-releases`.

## Key Decisions

- **Prune once, over the whole staged tree, after the last copy.** Replace the `js/`-only `find` with `find "$out" -name '*.test.js' -delete` placed after every `cp`. A future `examples/` addition is then covered without anyone remembering.
- **Test the script by running it, not by reading its text.** A test copies the script into a temporary directory laid out like the repository with a tiny fixture (one `.wasm` file, a `js/` file and its `.test.js`, `docs/browser-api.md`, an example with a `.test.js`, one `api/browser-abi/*.txt`), runs it with `sh`, and lists the zip. It asserts the zip holds the example's source files and no `*.test.js`. No network, no real build, well under a second.
- **Where the test lives.** Put it beside the other repo-tooling tests in `xtask` (Rust, `#[test]` with a `///` description) so the cargo partition runs it. Skip with a printed reason when `sh` or `zip` is not on `PATH` (Windows CI), rather than failing.
- **Do not change what else the zip contains.** `browser-api-versions.json`, `pkg/`, `docs/` and the standalone `.wasm` files stay as they are.

## Implementation

### 1. Prune every test file

**File**: `scripts/package-release.sh`

Move the `find … -name '*.test.js' -delete` after the `examples/` copy and point it at `"$out"`. Update the comment above `cp -R site/js` ("Tests stay behind.") to say the prune covers the whole tree.

### 2. A test that runs the packaging

**New file**: `xtask/src/package_release_tests.rs`

Builds the fixture tree in a temp dir, runs `sh scripts/package-release.sh test-tag` from it, and asserts on `zip -sf` / `unzip -l` output: `examples/box-drop/main.js` present, no entry ending `.test.js`, `browser-api-versions.json` present.

**File**: `xtask/src/main.rs`

Declare the test module under `#[cfg(test)]`.

## Reused existing code

- `scripts/package-release.sh` (`write_versions_json` is exercised by the fixture's `api/browser-abi/*.txt`)
- The `std::env::temp_dir().join(format!("…-{}", std::process::id()))` fixture-directory pattern used in `xtask/src/gpu_sim_parity_tests.rs` (xtask has no `tempfile` dependency; don't add one)

## Reproduction Test

The release zip contains the box-drop example's `*.test.js` files.

**Target**: `xtask/src/package_release_tests.rs` — run with `codeyam-editor editor refresh-tests --test release_zip_has_no_test_files`.

```rust
/// The packaged browser-API zip must not ship any `*.test.js`: they import
/// `node:test`, which an outside program loading the example cannot use.
#[test]
fn release_zip_has_no_test_files() {
    let fixture = release_fixture(); // repo-shaped temp dir with a box-drop/x.test.js
    let listing = package_and_list(&fixture, "test-tag");
    assert!(listing.iter().any(|p| p.ends_with("examples/box-drop/main.js")));
    let tests: Vec<_> = listing.iter().filter(|p| p.ends_with(".test.js")).collect();
    assert!(tests.is_empty(), "test files in the release zip: {tests:?}");
}
```

Status: PROPOSED — confirm red at execution. Expected failure: the listing contains `examples/box-drop/<name>.test.js`.

## Scenarios to Demonstrate

- Backend only: the zip listing before and after, quoted in the commit message.