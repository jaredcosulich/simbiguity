//! In-memory planning, transactional file application, rollback, and dry-run
//! formatting for `cargo xtask new-engine`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use repo_rules::{publish as publish_rules, readme_demos};

use crate::{
    new_engine::{preflight, validate_name, validate_name_syntax, EngineSpec},
    new_engine_edits, new_engine_templates, new_engine_templates_bridge, new_engine_templates_demo,
    new_engine_templates_meta, new_engine_templates_web,
};

/// One file creation (`before: None`) or in-place update (`before: Some(...)`)
/// computed in memory before anything is written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedEdit {
    /// Repository-relative file path.
    pub path: PathBuf,
    /// Previous contents if the file existed before `apply`, or `None` for a new file.
    pub before: Option<String>,
    /// Full file contents to write.
    pub after: String,
}

/// Computes every file creation and sorted in-place edit in memory without
/// writing to disk.
pub fn plan(root: &Path, spec: &EngineSpec) -> Result<Vec<PlannedEdit>, String> {
    validate_name_syntax(&spec.name)?;
    preflight(root, &spec.name)?;
    validate_name(root, &spec.name)?;

    let root_manifest = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("reading Cargo.toml: {e}"))?;
    let version =
        publish_rules::workspace_version(&root_manifest).unwrap_or_else(|| "0.3.0".to_string());
    let (next_order, next_manifest_order) = next_demo_orders(root)?;

    let mut edits = planned_new_files(spec, &version, next_order, next_manifest_order);
    edits.extend(planned_registry_updates(root, spec, &version)?);
    Ok(edits)
}

fn planned_new_files(
    spec: &EngineSpec,
    version: &str,
    next_order: u32,
    next_manifest_order: u32,
) -> Vec<PlannedEdit> {
    let name = &spec.name;
    vec![
        create_edit(
            format!("crates/simbiguity-{name}/Cargo.toml"),
            new_engine_templates_meta::engine_cargo_toml(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}/src/lib.rs"),
            new_engine_templates::engine_lib_rs(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}/src/error.rs"),
            new_engine_templates::engine_error_rs(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}/src/tests.rs"),
            new_engine_templates_meta::engine_tests_rs(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}/capabilities/{name}-starter-model.toml"),
            new_engine_templates_meta::engine_capability_toml(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}/timing-inventory.toml"),
            new_engine_templates_meta::engine_timing_inventory_toml(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}/examples/{name}_quickstart.rs"),
            new_engine_templates_meta::engine_quickstart_rs(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}-wasm/Cargo.toml"),
            new_engine_templates_bridge::bridge_cargo_toml(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}-wasm/src/lib.rs"),
            new_engine_templates_bridge::bridge_lib_rs(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}-wasm/src/determinism.rs"),
            new_engine_templates_bridge::bridge_determinism_rs(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}-wasm/determinism.toml"),
            new_engine_templates_bridge::bridge_determinism_toml(spec, version),
        ),
        create_edit(
            format!("crates/simbiguity-{name}-wasm/src/tests.rs"),
            new_engine_templates_bridge::bridge_tests_rs(spec, version),
        ),
        create_edit(
            format!("site/js/engines/{name}.js"),
            new_engine_templates_web::site_engine_js(spec),
        ),
        create_edit(
            format!("site/js/engines/{name}.test.js"),
            new_engine_templates_web::site_engine_test_js(spec),
        ),
        create_edit(
            format!("site/integration/{name}-wasm.test.js"),
            new_engine_templates_web::site_integration_test_js(spec),
        ),
        create_edit(
            format!("site/demos/{name}/index.html"),
            new_engine_templates_demo::site_demo_index_html(spec),
        ),
        create_edit(
            format!("site/demos/{name}/demo.js"),
            new_engine_templates_demo::site_demo_js(spec),
        ),
        create_edit(
            format!("site/demos/{name}/demo.toml"),
            new_engine_templates_demo::site_demo_toml(spec, next_order, next_manifest_order),
        ),
        create_edit(
            format!("changelog.d/{name}.md"),
            new_engine_templates_web::changelog_fragment(spec),
        ),
        create_edit(
            format!("site/pkg-budget/simbiguity_{name}_wasm.txt"),
            new_engine_templates_web::pkg_budget_txt(spec),
        ),
    ]
}

fn planned_registry_updates(
    root: &Path,
    spec: &EngineSpec,
    version: &str,
) -> Result<Vec<PlannedEdit>, String> {
    let name = &spec.name;
    let exports = new_engine_templates_bridge::bridge_export_names(name);
    let mut updates = vec![
        update_edit(root, "repo-rules/src/layers.rs", |src| {
            new_engine_edits::insert_layer_row(src, name)
        })?,
        update_edit(root, "ARCHITECTURE.md", |src| {
            new_engine_edits::insert_architecture_md(src, name)
        })?,
        update_edit(root, "crates/simbiguity/Cargo.toml", |src| {
            new_engine_edits::insert_umbrella_manifest(src, name, version)
        })?,
        update_edit(root, "crates/simbiguity/src/lib.rs", |src| {
            new_engine_edits::insert_umbrella_lib(src, name, &spec.title, &spec.blurb)
        })?,
    ];
    if root.join("crates/simbiguity/src/prelude.rs").is_file() {
        updates.push(update_edit(
            root,
            "crates/simbiguity/src/prelude.rs",
            |src| new_engine_edits::insert_umbrella_prelude_file(src, name),
        )?);
    }
    updates.push(update_edit(root, "site/docs/browser-api.md", |src| {
        new_engine_edits::append_browser_api_section(src, name, &exports)
    })?);
    Ok(updates)
}

fn create_edit(rel: String, after: String) -> PlannedEdit {
    PlannedEdit {
        path: PathBuf::from(rel),
        before: None,
        after,
    }
}

fn update_edit(
    root: &Path,
    rel: &str,
    transform: impl FnOnce(&str) -> Result<String, String>,
) -> Result<PlannedEdit, String> {
    let before = fs::read_to_string(root.join(rel)).map_err(|e| format!("reading {rel}: {e}"))?;
    let after = transform(&before)?;
    Ok(PlannedEdit {
        path: PathBuf::from(rel),
        before: Some(before),
        after,
    })
}

fn next_demo_orders(root: &Path) -> Result<(u32, u32), String> {
    let demos = readme_demos::load_demos(root)?;
    let max_order = demos.iter().filter_map(|d| d.order).max().unwrap_or(0);
    let max_manifest = demos
        .iter()
        .filter_map(|d| d.manifest_order.or(d.order))
        .max()
        .unwrap_or(max_order);
    Ok((max_order + 10, max_manifest + 10))
}

/// Writes every planned edit to disk, rolling back all previously written files
/// from their `before` snapshots if any write fails partway.
pub fn apply(root: &Path, edits: &[PlannedEdit]) -> Result<(), String> {
    let mut written: Vec<usize> = Vec::with_capacity(edits.len());
    let mut created_dirs: Vec<PathBuf> = Vec::new();

    for (idx, edit) in edits.iter().enumerate() {
        let dest = root.join(&edit.path);
        if let Some(parent) = dest.parent() {
            if let Err(err) = ensure_dirs(parent, &mut created_dirs) {
                rollback(root, edits, &written, &created_dirs);
                return Err(format!("creating {}: {err}", parent.display()));
            }
        }
        if let Err(err) = fs::write(&dest, &edit.after) {
            rollback(root, edits, &written, &created_dirs);
            return Err(format!("writing {}: {err}", edit.path.display()));
        }
        written.push(idx);
    }
    Ok(())
}

fn ensure_dirs(dir: &Path, created_dirs: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if dir.exists() {
        return Ok(());
    }
    let mut missing = Vec::new();
    let mut cur = dir.to_path_buf();
    while !cur.exists() {
        missing.push(cur.clone());
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent.to_path_buf();
    }
    missing.reverse();
    for d in missing {
        fs::create_dir(&d)?;
        created_dirs.push(d);
    }
    Ok(())
}

fn rollback(root: &Path, edits: &[PlannedEdit], written: &[usize], created_dirs: &[PathBuf]) {
    for &idx in written.iter().rev() {
        let edit = &edits[idx];
        let dest = root.join(&edit.path);
        match &edit.before {
            Some(prev) => {
                let _ = fs::write(&dest, prev);
            }
            None => {
                let _ = fs::remove_file(&dest);
            }
        }
    }
    for dir in created_dirs.iter().rev() {
        let _ = fs::remove_dir(dir);
    }
}

/// Formats a human-readable `--dry-run` summary listing every file that would
/// be created and every line that would be inserted into existing files.
pub fn format_dry_run(edits: &[PlannedEdit]) -> String {
    let mut out = String::new();
    out.push_str("Dry run — no files written:\n");
    for edit in edits {
        let rel = edit.path.to_string_lossy();
        match &edit.before {
            None => out.push_str(&format!("  A  {rel}\n")),
            Some(before) => {
                out.push_str(&format!("  M  {rel}\n"));
                let old_lines: BTreeSet<&str> = before.lines().collect();
                for line in edit.after.lines() {
                    if !old_lines.contains(line) && !line.trim().is_empty() {
                        out.push_str(&format!("       + {line}\n"));
                    }
                }
            }
        }
    }
    out
}
