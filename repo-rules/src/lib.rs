//! Repository-wide rule tests and zero-dependency manifest/source parsers for
//! simbiguity.
//!
//! `repo-rules` enforces the workspace invariants documented in
//! `ARCHITECTURE.md` without depending on any simulation, rendering, or bridge
//! crate:
//!
//! - **Architecture layers** (`architecture_tests`): crate layer graph, zero
//!   external dependencies, `#![no_std]`, umbrella reachability,
//!   `#![deny(missing_docs)]`, error enums, and `Simulation` impls.
//! - **Repo hygiene & test ownership** (`repo_hygiene_tests`,
//!   `test_ownership`): clean git tree, slim editor static checks, in-crate
//!   `include_str!`/`include_bytes!` ownership, and plain Node test isolation.
//! - **Budgets & realism floor** (`check_budgets_tests`, `pkg_budget_tests`,
//!   `realism_floor_tests`): WASM size limits, budget script checks, and 3D
//!   look/material floor rules.
//! - **Capabilities, bridge API, public API, quickstarts & test descriptions**
//!   (`capabilities`, `bridge_api_tests`, `public_api`, `quickstart_tests`,
//!   `test_descriptions`): `capabilities.toml` manifests and model cards,
//!   Rust/JS/doc browser ABI parity, `api/<crate>.txt` listings, per-engine
//!   headless quickstarts and `# Quickstart` doctests, and learner-facing test
//!   descriptions.
//!
//! Run every rule check with `cargo test -p repo-rules`.

mod bridge_abi;
mod bridge_abi_version;
pub mod bridge_exports;
pub mod bridge_headers;
mod bridge_headers_parse;
mod bridge_headers_render;
pub mod build_site;
pub mod capabilities;
mod capabilities_assumptions;
mod capabilities_store;
pub mod changelog;
mod changelog_render;
pub mod ci_workflow;
mod ci_workflow_audit;
mod coverage_markdown_cells;
pub mod demo_preloads;
mod demo_preloads_graph;
mod demo_preloads_lex;
mod demo_preloads_render;
mod demo_preloads_scan;
pub mod ignored_test_gate;
pub mod json;
pub mod layers;
pub mod lcov;
pub mod per_file_coverage_proof;
mod per_file_coverage_proof_parse;
pub mod photometry_assets;
pub mod public_api;
pub mod publish;
mod publish_files;
mod publish_manifest;
mod publish_readme;
pub mod readme_crates;
pub mod readme_demos;
mod readme_demos_manifest;
mod readme_demos_parse;
mod readme_regions;
mod realtime_budget_crates;
pub mod realtime_budget_gate;
pub mod realtime_budget_proof;
pub mod reference_convergence_gate;
pub mod reference_photos;
mod reference_photos_manifest;
pub mod render_budget_gate;
pub mod round6_coverage_proof;
mod round6_coverage_proof_parse;
pub mod scanned_assets;
pub mod sha256;
pub mod shell_script;
mod shell_script_shards;
pub mod static_checks;
mod static_checks_budget;
pub mod test_descriptions;
mod test_descriptions_lex;
pub mod timing_budget;
mod timing_budget_policy;
mod timing_budget_scan;
pub mod timing_inventory;
pub mod validation_store;
mod validation_store_check;
mod validation_store_parse;
pub mod wasm_budget;
mod wasm_budget_allowances;
mod wasm_budget_files;
mod wasm_budget_fold;
mod wasm_budget_history;
pub mod wasm_profile;
pub mod xtask_heavy_gate;

#[cfg(test)]
mod architecture_tests;
#[cfg(test)]
mod bridge_api_tests;
#[cfg(test)]
mod changelog_tests;
#[cfg(test)]
mod check_budgets_tests;
#[cfg(test)]
mod determinism_tests;
#[cfg(test)]
mod git_hooks_tests;
#[cfg(test)]
mod perf_history_tests;
#[cfg(test)]
mod photometry_assets_tests;
#[cfg(test)]
mod pkg_budget_tests;
#[cfg(test)]
mod public_api_tests;
#[cfg(test)]
mod publish_tests;
#[cfg(test)]
mod quickstart_tests;
#[cfg(test)]
mod readme_crates_tests;
#[cfg(test)]
mod readme_demos_manifest_tests;
#[cfg(test)]
mod readme_demos_tests;
#[cfg(test)]
mod realism_floor_tests;
#[cfg(test)]
mod repo_hygiene_tests;
#[cfg(test)]
mod scanned_assets_tests;
#[cfg(test)]
mod test_ownership;
#[cfg(test)]
mod timing_budget_tests;
#[cfg(test)]
mod validation_store_tests;

use std::fs;
use std::path::{Path, PathBuf};

/// Every `crates/<name>/Cargo.toml`, sorted by name.
pub fn crate_dirs(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(root.join("crates"))
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("Cargo.toml").exists())
        .collect();
    dirs.sort();
    Ok(dirs)
}

/// Repository root directory, one level above the `repo-rules` crate manifest.
#[cfg(test)]
pub(crate) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repo-rules lives directly under the repository root")
        .to_path_buf()
}

/// (workspace path dependencies, everything else) across the dependency,
/// dev-dependency and build-dependency tables.
pub fn dependencies(manifest: &str) -> (Vec<String>, Vec<String>) {
    let mut workspace = Vec::new();
    let mut external = Vec::new();
    let mut in_deps = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_deps = line.ends_with("dependencies]");
            continue;
        }
        if !in_deps || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, spec)) = line.split_once('=') {
            let name = name.trim().to_string();
            let list = if spec.contains("path") {
                &mut workspace
            } else {
                &mut external
            };
            if !list.contains(&name) {
                list.push(name);
            }
        }
    }
    (workspace, external)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
[package]
name = "simbiguity-circuits"
description = "DC circuits, \"solved\"."
version.workspace = true

[dependencies]
simbiguity-math = { path = "../simbiguity-math" }
# a comment
serde = "1"

[dev-dependencies]
simbiguity-core = { path = "../simbiguity-core" }
simbiguity-math = { path = "../simbiguity-math" }

[build-dependencies]
cc = { version = "1" }

[features]
default = []
"#;

    /// Path dependencies are workspace crates; everything else is external.
    #[test]
    fn dependencies_split_workspace_from_external() {
        let (workspace, external) = dependencies(MANIFEST);
        assert_eq!(workspace, vec!["simbiguity-math", "simbiguity-core"]);
        assert_eq!(external, vec!["serde", "cc"]);
    }

    /// A manifest with no dependency tables has none of either kind.
    #[test]
    fn dependencies_of_a_bare_manifest() {
        let (workspace, external) = dependencies("[package]\nname = \"x\"\n");
        assert!(workspace.is_empty() && external.is_empty());
    }

    /// Only directories under crates/ with a Cargo.toml count, sorted by name.
    #[test]
    fn crate_dirs_lists_crates_sorted() {
        let root = std::env::temp_dir().join(format!("repo-rules-crates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["crates/b", "crates/a", "crates/not-a-crate"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("crates/b/Cargo.toml"), "").unwrap();
        fs::write(root.join("crates/a/Cargo.toml"), "").unwrap();
        fs::write(root.join("crates/README.md"), "").unwrap();

        let dirs = crate_dirs(&root);
        let _ = fs::remove_dir_all(&root);

        let names: Vec<String> = dirs
            .unwrap()
            .iter()
            .map(|d| d.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a", "b"]);
    }

    /// A repository without a crates directory is an error, not an empty list.
    #[test]
    fn crate_dirs_without_crates_is_an_error() {
        assert!(crate_dirs(Path::new("/nonexistent-repo-rules-root")).is_err());
    }

    /// `repo_root` resolves to the workspace root containing the root manifest,
    /// `crates/`, and `repo-rules/` so every rule test reads the same tree.
    #[test]
    fn repo_root_points_to_workspace_root() {
        let root = repo_root();
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join("crates").is_dir());
        assert!(root.join("repo-rules/Cargo.toml").is_file());
    }

    /// `repo-rules` itself takes zero workspace or external dependencies so
    /// edits to simulation or rendering crates never recompile or re-run the
    /// repository rule suite.
    #[test]
    fn repo_rules_has_zero_dependencies() {
        let manifest =
            fs::read_to_string(repo_root().join("repo-rules/Cargo.toml")).expect("manifest");
        let (workspace, external) = dependencies(&manifest);
        assert!(
            workspace.is_empty(),
            "repo-rules must not depend on workspace crates: {workspace:?}"
        );
        assert!(
            external.is_empty(),
            "repo-rules must not depend on external crates: {external:?}"
        );
    }
}
