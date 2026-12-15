---
title: "Publish simbiguity to crates.io: one publish rule, publishable manifests, a computed publish order and tag-driven cargo publish"
mode: backend
createdAt: "2026-12-15T13:49:25Z"
source: manual
---

## Summary

Nothing in simbiguity is on crates.io today: `CHANGELOG.md` and `README.md` tell outside programs to depend on a **git tag**, `.github/workflows/release.yml` only publishes the browser bundle (bridge `.wasm` files and ES modules zipped by `scripts/package-release.sh`), and `cargo run -p xtask -- release` stops after creating the tag. The manifests are not ready to publish either. `publish = false` is set inconsistently: the engine crate `simbiguity-ciphers` has it, which would block the umbrella's `ciphers` feature, while only 16 of the 42 `-wasm` bridges have it. `simbiguity-ciphers` and `simbiguity-ciphers-wasm` have no `license`. `simbiguity-ciphers`, `simbiguity-puzzle`, `simbiguity-plot` and `simbiguity-circuits-puzzle` have no `description`. Four publishable crates (14 entries) and twelve bridges have path dependencies with no `version`, no crate has docs.rs metadata or a crate-level README, and the umbrella exposes none of the three View crates (`simbiguity-circuits-view`, `simbiguity-physics-view`, `simbiguity-circuits-puzzle`). This plan settles one publish rule and fixes every manifest to match it. It adds repo-rules tests that keep the manifests publishable, works out the publish order from the dependency graph (nobody writes the list by hand), and extends the tag-driven release workflow so that the same `v*` tag publishes all 53 library crates to crates.io in that order. After this lands, an outside project writes `simbiguity = { version = "0.3", features = ["physics"] }` and gets docs on docs.rs.

## Key Decisions

- **The publish rule: every crate under `crates/` except a `-wasm` bridge is published, and `repo-rules` and `xtask` never are.** That is the umbrella, the 5 Foundation crates, the Runtime crate, the 37 Engine crates, the 6 Presentation crates and the 3 View crates: **53 publishable crates**. The 42 bridges, `repo-rules` and `xtask` (**44 crates**) carry `publish = false`.
  - Engines + foundation + umbrella alone is not enough. The umbrella's `render`, `anim`, `plot`, `props`, `reference` and `texture` features point at Presentation crates, and cargo refuses to publish a crate whose dependencies are not on the registry. The View crates join because this plan adds them to the umbrella (below).
  - Bridges are not Rust libraries for outside programs. They are `cdylib` WASM modules whose contract is the browser ABI, already versioned and shipped as GitHub release assets by the browser-API plan. Publishing them would freeze an unstable Rust surface and reserve 42 crate names for nothing. Some also read files outside their crate, such as `OUT_OF_CRATE_INCLUDES` → `site/models/*.sbmesh` for `simbiguity-render-wasm`, which would not survive `cargo package`.
  - `simbiguity-ciphers` loses `publish = false`. It is an Engine crate the umbrella already re-exports, so the flag was a leftover, not a decision.
  - The rule is derived from the layer, not kept in a separate list. A test reads `layer_of`, so a new engine is publishable and a new bridge is not without anyone remembering to say so.
- **Add umbrella features for the three View crates and allow Umbrella → View in the architecture.** `may_depend(Umbrella, …)` allows only layers 1–4 today, which is why `circuits-view`, `physics-view` and `circuits-puzzle` were never added. A View only combines engines and presentation that are already in the umbrella, so letting the umbrella reach it adds no new coupling. The new features are `circuits-view`, `physics-view` and `circuits-puzzle`, each with a `std` pass-through where the crate has one, and the reachability check is widened to Engine | Presentation | View.
- **Compute the publish order from the manifests: Kahn's topological sort, ties broken by name.** One pure function in `repo-rules` (`publish_order`) is used by both the tests and `xtask`. Hand-written lists drift every time an engine lands; this repo adds several engines a month.
  - Considered: `cargo publish --workspace` (stable since Cargo 1.90; the pinned toolchain is 1.99.0). It also orders by dependency, but it can't resume after a rate-limit failure, can't skip crates already uploaded at this version, and doesn't let us print or test the order. We keep it as the `--dry-run` cross-check (`cargo package --workspace`), not as the publisher.
- **Make publishing idempotent and resumable, because crates.io rate-limits new crates.** A crate's first upload is throttled (a small burst, then a waiting period between new crates), so the first-ever release of 53 crates takes hours. `xtask publish` asks the crates.io index (`cargo info <crate>@<version>` / sparse-index HTTP lookup done by the cargo CLI, not by a Rust HTTP dependency) whether `name@version` exists and skips it if so. It retries on HTTP 429 after the server's wait. Re-running the workflow continues where it stopped. Before the first release, ask crates.io for a one-off rate-limit raise for the `simbiguity-*` names, and reserve the names.
- **Authentication: a crates.io API token stored as the repository secret `CARGO_REGISTRY_TOKEN`, scoped to `publish-new` + `publish-update` for `simbiguity*`.** Its value never appears in the repo or the plan. After the first release, every crate exists, so the workflow can move to crates.io Trusted Publishing (OIDC, no long-lived token), which only works for crates that already exist. That move is a follow-up, noted in `CHANGELOG.md`.
- **Every package is a whitelist (`include`), not a blacklist.** `include = ["src/**", "build.rs", "data/**", "levels/**", "examples/**", "Cargo.toml", "README.md"]` (each entry kept only if the crate has it). `examples/**` is included so the per-engine quickstart examples, and any `[[example]]` targets declared in the manifest, ship to crates.io. Tests, `capabilities/`, `timing-inventory.toml` and `calibration.toml` stay in the repo. `site/` assets and big fixtures can never ride along. A static repo-rules check sizes what `include` would ship. `cargo package` remains the authority in CI.
  - Considered: shipping `tests/` so `cargo test` works from the tarball. That was rejected: several tests read neighbouring files and fixtures (for example `simbiguity-texture`'s `calibration.toml` via `CARGO_MANIFEST_DIR`), and docs.rs builds only the library.
- **One short README per publishable crate, generated rather than hand-written.** crates.io shows the README on each crate page, and pointing every crate at the repo's top-level `README.md` would show the umbrella's page 53 times. `xtask crate-readmes` writes `crates/<name>/README.md` from the manifest `description` plus the lib.rs `//!` lead paragraph and an install snippet. A test fails when one is stale, following the same pattern as `api/<crate>.txt` and `xtask readme`.
- **docs.rs builds with `std` (all features for the umbrella).** `[package.metadata.docs.rs]` with `features = ["std"]` where the crate has a `std` feature, and `all-features = true` on `simbiguity`. That way the docs show the full surface while the crates stay `#![no_std]` by default.

## Implementation

### 1. Bring all 97 manifests in line with the publish rule

**File**: `crates/simbiguity-ciphers/Cargo.toml`

Remove `publish = false` and switch to `version.workspace`, `license.workspace`, `edition.workspace`, `repository.workspace`, `authors.workspace` and `rust-version.workspace`. Add a `description`, `keywords` and `categories`, and add `version = "0.3.0"` to its two path dependencies.

**File**: `crates/simbiguity-physics/Cargo.toml`

Add `version = "0.3.0"` to all five path dependencies. Do the same for `simbiguity-physics-view` (5), `simbiguity-plot` (2) and `simbiguity-ciphers` (2): the four publishable crates that list path dependencies without one, 14 entries in all. Then, for every one of the 53 publishable crates, make sure it has `description`, `keywords` (≤ 5, each ≤ 20 ASCII characters), `categories` (crates.io slugs such as `simulation`, `science`, `no-std`, `graphics`, `mathematics`, `rendering`, `multimedia::audio`), `readme = "README.md"`, an `include` whitelist and `[package.metadata.docs.rs]`. Today 16 of them lack keywords/categories and 4 lack a description.

**File**: `crates/simbiguity-aeolian-wasm/Cargo.toml`

Add `publish = false` here and in the other 25 bridges that lack it (every `-wasm` crate not already listed above), so all 42 bridges are explicit. Their path dependencies may keep omitting `version` because they are never packaged.

### 2. Umbrella reaches the View crates

**File**: `crates/simbiguity/Cargo.toml`

Add the optional dependencies `simbiguity-circuits-view`, `simbiguity-physics-view` and `simbiguity-circuits-puzzle` (with `version = "0.3.0"`), the features `circuits-view = ["dep:simbiguity-circuits-view", "circuits", "render", "anim"]`, `physics-view = ["dep:simbiguity-physics-view", "physics", "render", "geometry"]` and `circuits-puzzle = ["dep:simbiguity-circuits-puzzle", "circuits", "puzzle"]`, and the `std` pass-throughs for the two View crates that have a `std` feature. Add `[package.metadata.docs.rs] all-features = true`.

**File**: `crates/simbiguity/src/lib.rs`

Add `#[cfg(feature = "circuits-view")] pub use simbiguity_circuits_view as circuits_view;`, along with the matching `physics_view` and `circuits_puzzle` re-exports and docs, and regenerate `api/simbiguity.txt` with `cargo run -p xtask -- public-api`.

**File**: `repo-rules/src/architecture_tests.rs`

Let `may_depend(Umbrella, View)` return true, widen the umbrella-reachability check from `Engine | Presentation` to `Engine | Presentation | View`, and add a fixture test `a_view_missing_from_the_umbrella_fails`. In `ARCHITECTURE.md`, change the Umbrella row from "layers 1–4" to "layers 1–5", and add step 8 to "Adding a new engine crate": "it is published automatically; give its manifest the publish metadata (`cargo test -p repo-rules publish` says what is missing)".

### 3. Publish rules as code, with tests

**New file**: `repo-rules/src/publish.rs` (new)

A zero-dependency module, exported as `pub mod publish` from `repo-rules/src/lib.rs` so `xtask` can use it. It contains:
- `PackageFacts`: name, layer, `publish` flag, metadata keys present, keywords, categories, path dependencies with or without `version`, `include` globs, and the files those globs match with their sizes.
- `is_publishable(name)`: built from the same layer rule as `architecture_tests::layer_of`. The layer table moves into a small shared, non-test `layers` function so both modules read one source.
- `metadata_violations(&[PackageFacts]) -> Vec<String>`: one readable line per missing key, unpublishable dependency, unversioned path dependency, bad keyword or category, or a bridge/tool that is missing `publish = false`.
- `publish_order(&[(String, Vec<String>)]) -> Result<Vec<String>, PublishError>`: Kahn's algorithm with ties broken by name, returning `PublishError::Cycle { crates }` if the graph has a cycle. It reads only `[dependencies]` and `[build-dependencies]`, because cargo strips unversioned dev-dependencies on publish.
- `package_files(dir, include) -> Vec<(PathBuf, u64)>`: a minimal glob matcher for the `dir/**` and literal patterns the manifests use.
- `PublishError`: this module's own error enum.

**New file**: `repo-rules/src/publish_tests.rs` (new)

Fixture tests and real-repo tests, each with a learner-facing `///`, listed in Acceptance Values. Register the file as `#[cfg(test)] mod publish_tests;` in `repo-rules/src/lib.rs`.

### 4. `xtask publish` and generated crate READMEs

**New file**: `xtask/src/publish.rs` (new)

- `cargo run -p xtask -- publish-order` prints the computed order.
- `cargo run -p xtask -- publish [--dry-run]` walks that order, skips any `name@version` already on crates.io, runs `cargo publish -p <name> --locked` (with `--dry-run`, `cargo package -p <name> --locked` against the local overlay), waits for each crate to appear in the index before publishing its dependants, and backs off and retries on HTTP 429.
- `cargo run -p xtask -- crate-readmes` writes `crates/<name>/README.md` for every publishable crate.

Wire the three subcommands into the `match` in `xtask/src/main.rs`. Tests go in `xtask/src/publish_tests.rs` (new). They cover the skip and resume decision as a pure function, `next_to_publish(order, already_published)`, with no network involved.

**File**: `xtask/src/release.rs`

Add a check to `run`: `publish::metadata_violations` is empty, and every crate README is current. This way `xtask release x.y.z --dry-run` refuses a tag that could not reach crates.io.

### 5. Release and CI workflows

**File**: `.github/workflows/release.yml`

Keep the existing browser-API steps, then add a `crates` job (needs: `release`) that does the following:
- Checks out the tag.
- Runs `cargo test -p repo-rules publish` and `cargo package --workspace --locked`, which builds every publishable package from its tarball with the 1.99.0 toolchain from `rust-toolchain.toml`.
- Runs `cargo run -p xtask -- publish` with `CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}`.

Rename the workflow to "Release" and put a header comment above it explaining both halves.

**File**: `.github/workflows/ci.yml`

Add a `package` job on pushes to `main` (not on every PR, because it builds 53 tarballs) that runs `cargo package --workspace --locked`. A manifest change that breaks packaging then shows up within a commit, not on release day. The fast static checks run on every PR through `cargo test -p repo-rules` in `scripts/check-all.sh`.

### 6. Docs: depend on a version, not a tag

**File**: `CHANGELOG.md`

Rewrite "Versioning policy" around crates.io. Install with `simbiguity = { version = "0.3", default-features = false, features = [...] }`, and keep the git-tag form as an alternative. Releasing becomes "run `xtask release`, push the tag, and the workflow publishes the bridges' browser bundle and all crates". Add a `changelog.d/publish-to-crates-io.md` (new) fragment. Update the "Use it from your own Rust program" snippet in `README.md` to match.

## Reused existing code

- `layer_of`, `LAYER_TABLE`, `may_depend`, `violations`, `umbrella_features` and `package_name` in `repo-rules/src/architecture_tests.rs`: the publish rule is derived from these layers.
- `dependencies(manifest)` and `crate_dirs(root)` in `repo-rules/src/lib.rs`: the manifest parsing the publish checks build on.
- `run`, `check_workspace_version`, `workspace_version`, `parse_semver` and `check_tree_ready` in `xtask/src/release.rs`: the existing tag-release command that the publish gate is added to.
- `readme` / `readme_demos::write_readme` in `xtask/src/release.rs` and `repo-rules/src/readme_demos.rs`: the "generated region plus staleness test" pattern reused for crate READMEs.
- `public_api::write_all` / `public_api::differences` in `repo-rules/src/public_api.rs`: regenerate `api/simbiguity.txt` after the umbrella gains features.
- `.github/workflows/release.yml`, `scripts/package-release.sh` and `.github/workflows/ci.yml`: the existing tag workflow (browser bundle only) and CI that this plan extends.
- `OUT_OF_CRATE_INCLUDES` in `repo-rules/src/repo_hygiene_tests.rs`: confirms that only a bridge reaches outside its crate. Every publishable crate's `include_str!` (such as `crates/simbiguity-sky/data/bright-stars.txt` and the level files in `crates/simbiguity-circuits-puzzle/levels/`) stays inside it.
- `license.workspace = "MIT OR Apache-2.0"` in the root `Cargo.toml`: an SPDX expression is all crates.io needs. `include` cannot reach above a crate's directory, so the root `LICENSE-MIT` and `LICENSE-APACHE` are not copied into packages.
- Existing-implementation survey: nothing equivalent exists. No crate is on crates.io, there is no `cargo publish` or `cargo package` anywhere in `scripts/` or `.github/`, and `xtask release` only tags. The umbrella has 49 `dep:` features covering Engine, Presentation, Foundation and Runtime, but none of the View crates.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `publishable_crate_count_matches_the_layers` | 53 | exact | required | 1 umbrella + 5 foundation + 1 runtime + 37 engine + 6 presentation + 3 view |
| `bridges_and_tools_are_never_published` | 44 | exact | required | 42 `-wasm` bridges + `repo-rules` + `xtask`, each with `publish = false` |
| `every_publishable_crate_has_required_metadata` | 0 violations | exact | required | description, license, repository, readme, ≤ 5 keywords, valid categories, docs.rs metadata, `include` |
| `publishable_path_dependencies_carry_the_workspace_version` | 0 violations | exact | required | `[dependencies]` / `[build-dependencies]`; today 14 entries in 4 crates fail |
| `publishable_crates_depend_only_on_publishable_crates` | 0 violations | exact | required | catches a re-added `publish = false` on an engine, as ciphers had |
| `publish_order_of_a_diamond_is_a_then_b_c_then_d` | 4 crates in order a, b, c, d | exact | required | hand-computed fixture: b→a, c→a, d→b, d→c; name breaks the b/c tie |
| `publish_order_reports_a_cycle_by_name` | 1 error naming 2 crates | exact | required | fixture x→y, y→x returns `PublishError::Cycle` |
| `real_publish_order_puts_every_dependency_first` | 0 violations | exact | required | for every edge a→b, index(b) < index(a) |
| `real_publish_order_starts_with_math_and_ends_with_the_umbrella` | 1 = `simbiguity-math`, 53 = `simbiguity` | exact | required | math has no workspace deps; `simbiguity-anim` is 2nd by name tie-break |
| `packages_ship_only_whitelisted_files` | 0 files outside `include` | exact | required | no `site/`, `tests/`, `capabilities/` or fixtures |
| `largest_package_stays_small` | <= 4 MiB | — | target | uncompressed; `simbiguity-render/src` is ~1.8 MiB today; crates.io caps uploads at 10 MB |
| `umbrella_reaches_every_view_crate` | 3 new features | exact | required | `circuits-view`, `physics-view`, `circuits-puzzle` |
| `a_view_missing_from_the_umbrella_fails` | 1 violation | exact | required | fixture for the widened reachability rule |
| `crate_readmes_are_current` | 0 stale | exact | required | regenerate with `xtask crate-readmes` |
| `next_to_publish_skips_versions_already_uploaded` | 2 left of 5 | exact | required | fixture: order of 5 with the first 3 already on the index; resume starts at the 4th |
| `cargo_package_workspace_verifies` | 0 failures | exact | required | CI `package` job and release `crates` job |

## Scenarios to Demonstrate

- `cargo run -p xtask -- publish-order` prints 53 crates, beginning `simbiguity-math`, `simbiguity-anim`, … and ending `simbiguity`. Adding an engine moves it into place with no list to edit.
- Re-adding `publish = false` to `simbiguity-ciphers` makes `cargo test -p repo-rules publish` fail with a message saying that `simbiguity` depends on the unpublishable `simbiguity-ciphers`. Removing `version` from one path dependency fails, naming the crate and the dependency.
- Pushing tag `v0.3.0` runs `release.yml`: the browser bundle is attached to the GitHub release, then the `crates` job publishes all 53 crates in order. A forced rerun after a simulated rate-limit stop skips the ones already uploaded and finishes the rest.
- A fresh outside project with `simbiguity = { version = "0.3", features = ["physics-view"] }` builds, and docs.rs shows the umbrella with every feature, including the three new View re-exports.
- `cargo package -p simbiguity-render --list` shows only `src/**`, `Cargo.toml` and `README.md`: no tests, capabilities or site assets.