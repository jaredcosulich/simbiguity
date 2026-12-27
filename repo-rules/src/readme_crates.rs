//! Generated `README.md` crate tables built from each workspace crate's
//! `Cargo.toml` `[package] description` and architectural [`Layer`].
//!
//! `cargo run -p xtask -- readme` rewrites the `<!-- crates:start -->` ..
//! `<!-- crates:end -->` region of `README.md` alongside the Demos list, and
//! `repo-rules` fails if the region drifts or if any workspace crate lacks a
//! layer entry or non-empty description.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::layers::{self, Layer};
use crate::publish::{load_workspace_packages, PackageFacts};
use crate::readme_regions::{extract_marked_region, replace_marked_region};

/// Opening marker for the generated Crates tables in `README.md`.
pub const CRATES_START: &str = "<!-- crates:start -->";
/// Closing marker for the generated Crates tables in `README.md`.
pub const CRATES_END: &str = "<!-- crates:end -->";

/// The four importable layers rendered as sub-tables in `README.md`, in display order.
pub const TABLE_LAYERS: &[(Layer, &str)] = &[
    (Layer::Foundation, "Foundation"),
    (Layer::Runtime, "Runtime"),
    (Layer::Engine, "Engine"),
    (Layer::Presentation, "Presentation"),
];

/// One importable workspace crate row rendered into `README.md`'s Crates tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrateEntry {
    /// Package name from `Cargo.toml` (e.g. `"simbiguity-ciphers"`).
    pub name: String,
    /// Architectural layer (`Foundation`, `Runtime`, `Engine`, or `Presentation`).
    pub layer: Layer,
    /// Trimmed `[package] description` from `Cargo.toml`.
    pub description: String,
}

/// Load every importable workspace crate under `root/crates/` (dropping
/// `Bridge`, `View`, and `Umbrella` crates, and ignoring workspace tools
/// outside `crates/`), sorted by display layer then alphabetically by name.
///
/// Reads `repo-rules/src/layers.rs` on disk when present so in-process
/// scaffolding (such as `xtask new-engine`) picks up newly added `LAYER_TABLE`
/// rows without recompiling `repo-rules`. Fails naming the offending crate if
/// any crate under `crates/` has no layer entry or any importable crate lacks a
/// non-empty `description`.
pub fn load_crate_entries(root: &Path) -> Result<Vec<CrateEntry>, String> {
    let (_version, packages) = load_workspace_packages(root).map_err(|e| e.to_string())?;
    let crates_dir = root.join("crates");
    let overrides = load_layer_overrides(root)?;

    let mut entries = Vec::new();
    for pkg in &packages {
        if let Some(entry) = package_to_crate_entry(pkg, &crates_dir, overrides.as_ref())? {
            entries.push(entry);
        }
    }

    entries.sort_by(|a, b| {
        layer_rank(a.layer)
            .cmp(&layer_rank(b.layer))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

/// Render all importable crates grouped into one Markdown sub-table per layer
/// (`Foundation`, `Runtime`, `Engine`, `Presentation`), sorted by crate name
/// within each layer.
pub fn render_crate_region(entries: &[CrateEntry]) -> String {
    let mut out = String::new();
    let mut first_section = true;

    for &(layer, heading) in TABLE_LAYERS {
        let mut group: Vec<&CrateEntry> = entries.iter().filter(|e| e.layer == layer).collect();
        if group.is_empty() {
            continue;
        }
        group.sort_by(|a, b| a.name.cmp(&b.name));

        if !first_section {
            out.push('\n');
        }
        first_section = false;
        append_layer_table(&mut out, heading, &group);
    }

    out
}

/// Rewrite only the region of `readme` between `<!-- crates:start -->` and
/// `<!-- crates:end -->`, leaving every surrounding line untouched.
pub fn render_readme(readme: &str, entries: &[CrateEntry]) -> Result<String, String> {
    replace_marked_region(
        readme,
        CRATES_START,
        CRATES_END,
        &render_crate_region(entries),
    )
}

/// Regenerate the Crates region of `README.md` from workspace `Cargo.toml`
/// manifests. Returns `Ok(true)` if `README.md` changed, `Ok(false)` if
/// already current.
pub fn write_readme(root: &Path) -> Result<bool, String> {
    let (path, have, want) = read_and_render_crates(root)?;
    if have == want {
        return Ok(false);
    }
    fs::write(&path, &want).map_err(|e| format!("writing README.md: {e}"))?;
    Ok(true)
}

/// Verify `README.md`'s Crates region matches workspace `Cargo.toml`
/// descriptions and layers, failing with the regeneration command if stale.
pub fn check_readme(root: &Path) -> Result<(), String> {
    let (_, have, want) = read_and_render_crates(root)?;
    if have == want {
        return Ok(());
    }
    let diff = crate::public_api::first_difference(&want, &have);
    Err(format!(
        "README.md Crates region is out of date ({diff}); run `cargo run -p xtask -- readme`"
    ))
}

/// Extract the crate names listed in Markdown table rows inside the
/// `<!-- crates:start -->` .. `<!-- crates:end -->` region of `readme`.
pub fn listed_crates_in_readme(readme: &str) -> Result<Vec<String>, String> {
    let region = extract_marked_region(readme, CRATES_START, CRATES_END)?;

    let mut names = Vec::new();
    for raw in region.lines() {
        let line = raw.trim();
        if !line.starts_with('|') {
            continue;
        }
        let Some(first_cell) = line.split('|').nth(1).map(str::trim) else {
            continue;
        };
        if first_cell.is_empty() || first_cell == "Crate" || first_cell.chars().all(|c| c == '-') {
            continue;
        }
        if let Some(name) = extract_backtick_name(first_cell) {
            names.push(name.to_string());
        }
    }
    Ok(names)
}

/// Compare importable workspace crates against the rows listed in `README.md`'s
/// Crates region, returning `(missing, extra)` sorted crate name lists.
pub fn crate_table_mismatches(root: &Path) -> Result<(Vec<String>, Vec<String>), String> {
    let expected: BTreeSet<String> = load_crate_entries(root)?
        .into_iter()
        .map(|e| e.name)
        .collect();
    let readme = fs::read_to_string(root.join("README.md"))
        .map_err(|e| format!("reading README.md: {e}"))?;
    let actual: BTreeSet<String> = listed_crates_in_readme(&readme)?.into_iter().collect();

    let missing: Vec<String> = expected.difference(&actual).cloned().collect();
    let extra: Vec<String> = actual.difference(&expected).cloned().collect();
    Ok((missing, extra))
}

fn package_to_crate_entry(
    pkg: &PackageFacts,
    crates_dir: &Path,
    overrides: Option<&BTreeMap<String, Layer>>,
) -> Result<Option<CrateEntry>, String> {
    if pkg.dir.parent() != Some(crates_dir) {
        return Ok(None);
    }
    let Some(layer) = resolve_layer(&pkg.name, overrides) else {
        return Err(format!(
            "crate `{}` has no layer entry in repo-rules/src/layers.rs",
            pkg.name
        ));
    };
    if matches!(layer, Layer::Bridge | Layer::View | Layer::Umbrella) {
        return Ok(None);
    }
    let Some(desc) = pkg
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(format!(
            "crate `{}` is missing a non-empty `description` in Cargo.toml",
            pkg.name
        ));
    };
    Ok(Some(CrateEntry {
        name: pkg.name.clone(),
        layer,
        description: normalize_table_cell(desc),
    }))
}

fn append_layer_table(out: &mut String, heading: &str, group: &[&CrateEntry]) {
    out.push_str(&format!("### {heading}\n\n"));
    out.push_str("| Crate | Purpose |\n");
    out.push_str("|---|---|\n");
    for entry in group {
        let cell = normalize_table_cell(&entry.description);
        out.push_str(&format!(
            "| [`{name}`](crates/{name}) | {cell} |\n",
            name = entry.name
        ));
    }
}

fn read_and_render_crates(root: &Path) -> Result<(PathBuf, String, String), String> {
    let entries = load_crate_entries(root)?;
    let path = root.join("README.md");
    let have = fs::read_to_string(&path).map_err(|e| format!("reading README.md: {e}"))?;
    let want = render_readme(&have, &entries)?;
    Ok((path, have, want))
}

fn load_layer_overrides(root: &Path) -> Result<Option<BTreeMap<String, Layer>>, String> {
    let path = root.join("repo-rules/src/layers.rs");
    if !path.is_file() {
        return Ok(None);
    }
    let src = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let rows = layers::parse_layer_table_source(&src)?;
    let mut map = BTreeMap::new();
    for (name, variant) in rows {
        let Some(layer) = parse_layer_variant(&variant) else {
            return Err(format!(
                "{}: unknown Layer variant `{variant}` for `{name}`",
                path.display()
            ));
        };
        map.insert(name, layer);
    }
    Ok(Some(map))
}

fn parse_layer_variant(variant: &str) -> Option<Layer> {
    match variant {
        "Foundation" => Some(Layer::Foundation),
        "Runtime" => Some(Layer::Runtime),
        "Engine" => Some(Layer::Engine),
        "Presentation" => Some(Layer::Presentation),
        "View" => Some(Layer::View),
        "Bridge" => Some(Layer::Bridge),
        "Umbrella" => Some(Layer::Umbrella),
        _ => None,
    }
}

fn resolve_layer(name: &str, overrides: Option<&BTreeMap<String, Layer>>) -> Option<Layer> {
    if name.ends_with("-wasm") {
        return Some(Layer::Bridge);
    }
    if name.ends_with("-view") {
        return Some(Layer::View);
    }
    match overrides {
        Some(map) => map.get(name).copied(),
        None => layers::layer_of(name),
    }
}

fn layer_rank(layer: Layer) -> usize {
    TABLE_LAYERS
        .iter()
        .position(|(l, _)| *l == layer)
        .unwrap_or(TABLE_LAYERS.len())
}

fn normalize_table_cell(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.replace('|', "\\|")
}

fn extract_backtick_name(cell: &str) -> Option<&str> {
    let start = cell.find('`')? + 1;
    let end = cell[start..].find('`')?;
    Some(&cell[start..start + end])
}
