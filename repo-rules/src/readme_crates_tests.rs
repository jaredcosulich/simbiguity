//! Unit and integration tests for `readme_crates` and `readme_regions`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::layers::Layer;
use crate::readme_crates::{
    check_readme, crate_table_mismatches, listed_crates_in_readme, load_crate_entries,
    render_crate_region, render_readme, write_readme, CrateEntry, CRATES_END, CRATES_START,
};
use crate::readme_demos::{self, DEMOS_END, DEMOS_START};
use crate::readme_regions::{extract_marked_region, replace_marked_region};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn scratch(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "repo-rules-readme-crates-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("crates")).expect("create scratch crates dir");
    fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nversion = \"0.6.0\"\n",
    )
    .expect("write root Cargo.toml");
    dir
}

fn write_crate(root: &Path, name: &str, description: Option<&str>) {
    let dir = root.join("crates").join(name);
    fs::create_dir_all(&dir).expect("create crate dir");
    let mut manifest = format!("[package]\nname = \"{name}\"\nversion.workspace = true\n");
    if let Some(desc) = description {
        manifest.push_str(&format!("description = \"{desc}\"\n"));
    }
    fs::write(dir.join("Cargo.toml"), manifest).expect("write crate Cargo.toml");
}

fn write_layers_rs(root: &Path, rows: &[(&str, &str)]) {
    let path = root.join("repo-rules/src/layers.rs");
    fs::create_dir_all(path.parent().unwrap()).expect("create layers dir");
    let mut src = String::from("pub const LAYER_TABLE: &[(&str, Layer)] = &[\n");
    for (name, variant) in rows {
        src.push_str(&format!("    (\"{name}\", Layer::{variant}),\n"));
    }
    src.push_str("];\n");
    fs::write(path, src).expect("write layers.rs");
}

/// `extract_marked_region` and `replace_marked_region` match markers only as
/// full trimmed lines (ignoring inline prose mentions), preserve surrounding
/// text verbatim, and fail naming the missing start or end marker.
#[test]
fn extract_and_replace_marked_region_handle_boundaries_and_missing_markers() {
    let readme = format!(
        "# Header\nMentions `{CRATES_START}` inline.\n\n  {CRATES_START}  \nold body\n{CRATES_END}\n\nFooter\n"
    );

    let extracted = extract_marked_region(&readme, CRATES_START, CRATES_END).expect("extract");
    assert_eq!(extracted, "old body\n");

    let replaced =
        replace_marked_region(&readme, CRATES_START, CRATES_END, "new body\n").expect("replace");
    assert_eq!(
        replaced,
        format!(
            "# Header\nMentions `{CRATES_START}` inline.\n\n  {CRATES_START}  \nnew body\n{CRATES_END}\n\nFooter\n"
        )
    );

    let missing_start = format!("# Only end\n{CRATES_END}\n");
    assert!(
        extract_marked_region(&missing_start, CRATES_START, CRATES_END)
            .unwrap_err()
            .contains(CRATES_START)
    );

    let missing_end = format!("# Only start\n{CRATES_START}\nbody\n");
    assert!(
        replace_marked_region(&missing_end, CRATES_START, CRATES_END, "x\n")
            .unwrap_err()
            .contains(CRATES_END)
    );

    let inverted = format!("{CRATES_END}\n{CRATES_START}\n");
    assert!(extract_marked_region(&inverted, CRATES_START, CRATES_END)
        .unwrap_err()
        .contains(CRATES_END));
}

/// `render_crate_region` groups crates into Foundation, Runtime, Engine, and
/// Presentation sub-tables in display order, sorts alphabetically within each
/// layer, skips empty layers, collapses whitespace, and escapes Markdown pipes.
#[test]
fn render_crate_region_groups_four_layers_sorts_and_escapes_cells() {
    let entries = vec![
        CrateEntry {
            name: "simbiguity-render".into(),
            layer: Layer::Presentation,
            description: "3D renderer | backend-agnostic".into(),
        },
        CrateEntry {
            name: "simbiguity-sky".into(),
            layer: Layer::Engine,
            description: "Sun and\n  clear   sky.".into(),
        },
        CrateEntry {
            name: "simbiguity-ciphers".into(),
            layer: Layer::Engine,
            description: "Classical ciphers.".into(),
        },
        CrateEntry {
            name: "simbiguity-core".into(),
            layer: Layer::Runtime,
            description: "Shared simulation contracts.".into(),
        },
        CrateEntry {
            name: "simbiguity-math".into(),
            layer: Layer::Foundation,
            description: "Vectors and matrices.".into(),
        },
        CrateEntry {
            name: "simbiguity-colour".into(),
            layer: Layer::Foundation,
            description: "Spectra and CIE colour.".into(),
        },
    ];

    let rendered = render_crate_region(&entries);
    let expected = "\
### Foundation

| Crate | Purpose |
|---|---|
| [`simbiguity-colour`](crates/simbiguity-colour) | Spectra and CIE colour. |
| [`simbiguity-math`](crates/simbiguity-math) | Vectors and matrices. |

### Runtime

| Crate | Purpose |
|---|---|
| [`simbiguity-core`](crates/simbiguity-core) | Shared simulation contracts. |

### Engine

| Crate | Purpose |
|---|---|
| [`simbiguity-ciphers`](crates/simbiguity-ciphers) | Classical ciphers. |
| [`simbiguity-sky`](crates/simbiguity-sky) | Sun and clear sky. |

### Presentation

| Crate | Purpose |
|---|---|
| [`simbiguity-render`](crates/simbiguity-render) | 3D renderer \\| backend-agnostic |
";
    assert_eq!(rendered, expected);

    // Omitting empty layers leaves no blank headings.
    let single = render_crate_region(&[CrateEntry {
        name: "simbiguity-glaciers".into(),
        layer: Layer::Engine,
        description: "Shallow-ice glacier dynamics.".into(),
    }]);
    assert!(single.starts_with("### Engine\n"));
    assert!(!single.contains("### Foundation"));
    assert!(!single.contains("### Runtime"));
    assert!(!single.contains("### Presentation"));
}

/// `load_crate_entries` skips workspace tools outside `crates/`, drops Bridge,
/// View, and Umbrella crates, reads `repo-rules/src/layers.rs` dynamically when
/// present (so newly scaffolded crates work without recompilation), and falls
/// back to compiled `LAYER_TABLE` in minimal fixtures.
#[test]
fn load_crate_entries_filters_tools_bridges_views_umbrella_and_sorts() {
    let root = scratch("filter-sort");
    write_crate(&root, "simbiguity", Some("Umbrella re-export crate."));
    write_crate(&root, "simbiguity-math", Some("Deterministic math."));
    write_crate(&root, "simbiguity-core", Some("Simulation contracts."));
    write_crate(&root, "simbiguity-sky", Some("Solar position and sky."));
    write_crate(&root, "simbiguity-ciphers", Some("Classical ciphers."));
    write_crate(&root, "simbiguity-render", Some("3D draw commands."));
    write_crate(&root, "simbiguity-ciphers-wasm", Some("WASM bridge."));
    write_crate(&root, "simbiguity-circuits-view", Some("3D view glue."));
    write_crate(&root, "simbiguity-circuits-puzzle", Some("Puzzle view."));
    // Workspace tools outside `crates/` are ignored even without layer entries.
    fs::create_dir_all(root.join("xtask")).unwrap();
    fs::write(
        root.join("xtask/Cargo.toml"),
        "[package]\nname = \"xtask\"\nversion.workspace = true\n",
    )
    .unwrap();

    // Without repo-rules/src/layers.rs on disk, compiled `layer_of` is used.
    let fallback_entries = load_crate_entries(&root).expect("fallback load_crate_entries");
    let fallback_names: Vec<&str> = fallback_entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        fallback_names,
        vec![
            "simbiguity-math",
            "simbiguity-core",
            "simbiguity-ciphers",
            "simbiguity-sky",
            "simbiguity-render",
        ]
    );

    // Adding a brand-new engine crate plus on-disk layers.rs picks it up dynamically.
    write_crate(&root, "simbiguity-aurorademo", Some("Starter aurora demo."));
    write_layers_rs(
        &root,
        &[
            ("simbiguity", "Umbrella"),
            ("simbiguity-math", "Foundation"),
            ("simbiguity-core", "Runtime"),
            ("simbiguity-aurorademo", "Engine"),
            ("simbiguity-ciphers", "Engine"),
            ("simbiguity-sky", "Engine"),
            ("simbiguity-render", "Presentation"),
            ("simbiguity-circuits-puzzle", "View"),
        ],
    );
    let dynamic_entries = load_crate_entries(&root).expect("dynamic load_crate_entries");
    let dynamic_names: Vec<&str> = dynamic_entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        dynamic_names,
        vec![
            "simbiguity-math",
            "simbiguity-core",
            "simbiguity-aurorademo",
            "simbiguity-ciphers",
            "simbiguity-sky",
            "simbiguity-render",
        ]
    );

    let _ = fs::remove_dir_all(&root);
}

/// `load_crate_entries` fails naming the offending crate when a crate under
/// `crates/` has no layer entry, when an importable crate lacks a non-empty
/// `description`, or when `layers.rs` contains an unknown `Layer` variant.
#[test]
fn load_crate_entries_rejects_missing_layer_or_blank_description() {
    let missing_layer_root = scratch("missing-layer");
    write_crate(&missing_layer_root, "simbiguity-mystery", Some("No layer."));
    let err = load_crate_entries(&missing_layer_root).unwrap_err();
    assert!(
        err.contains("simbiguity-mystery") && err.contains("no layer"),
        "expected error naming crate without layer, got: {err}"
    );
    let _ = fs::remove_dir_all(&missing_layer_root);

    let missing_desc_root = scratch("missing-desc");
    write_crate(&missing_desc_root, "simbiguity-ciphers", None);
    let err = load_crate_entries(&missing_desc_root).unwrap_err();
    assert!(
        err.contains("simbiguity-ciphers") && err.contains("description"),
        "expected error naming crate missing description, got: {err}"
    );

    // Blank whitespace description is also rejected.
    write_crate(&missing_desc_root, "simbiguity-ciphers", Some("   "));
    let blank_err = load_crate_entries(&missing_desc_root).unwrap_err();
    assert!(
        blank_err.contains("simbiguity-ciphers") && blank_err.contains("description"),
        "expected error naming crate with blank description, got: {blank_err}"
    );
    let _ = fs::remove_dir_all(&missing_desc_root);

    let bad_variant_root = scratch("bad-variant");
    write_crate(&bad_variant_root, "simbiguity-ciphers", Some("Ciphers."));
    write_layers_rs(&bad_variant_root, &[("simbiguity-ciphers", "BogusLayer")]);
    let bad_err = load_crate_entries(&bad_variant_root).unwrap_err();
    assert!(
        bad_err.contains("BogusLayer") && bad_err.contains("simbiguity-ciphers"),
        "expected unknown Layer variant error, got: {bad_err}"
    );
    let _ = fs::remove_dir_all(&bad_variant_root);
}

/// `render_readme` replaces only the `<!-- crates:start -->` .. `<!-- crates:end -->`
/// block while preserving surrounding lines, and rejects READMEs missing either
/// marker.
#[test]
fn render_readme_preserves_surrounding_text_and_requires_markers() {
    let readme = format!("# Title\n\n## Crates\n\n{CRATES_START}\nstale\n{CRATES_END}\n\nNote.\n");
    let entries = vec![CrateEntry {
        name: "simbiguity-math".into(),
        layer: Layer::Foundation,
        description: "Deterministic math.".into(),
    }];
    let out = render_readme(&readme, &entries).expect("render_readme");
    assert!(out.starts_with("# Title\n\n## Crates\n\n<!-- crates:start -->\n### Foundation\n"));
    assert!(out.contains("| [`simbiguity-math`](crates/simbiguity-math) | Deterministic math. |"));
    assert!(out.ends_with("<!-- crates:end -->\n\nNote.\n"));

    assert!(render_readme("## Crates\n<!-- crates:end -->\n", &entries)
        .unwrap_err()
        .contains(CRATES_START));
    assert!(
        render_readme("## Crates\n<!-- crates:start -->\n", &entries)
            .unwrap_err()
            .contains(CRATES_END)
    );
}

/// `write_readme` updates `README.md` once and reports `false` on a second pass;
/// editing a crate's `Cargo.toml` description without regenerating causes both
/// `readme_crates::check_readme` and `readme_demos::check_readme` to fail naming
/// `cargo run -p xtask -- readme` while leaving `README.md` untouched on disk.
#[test]
fn write_readme_is_idempotent_and_check_readme_detects_description_drift() {
    let root = scratch("drift");
    write_crate(&root, "simbiguity-ciphers", Some("Original cipher desc."));
    fs::create_dir_all(root.join("site/demos/waves")).unwrap();
    fs::write(
        root.join("site/demos/waves/demo.toml"),
        "title = \"Waves\"\nblurb = \"Surface ripples.\"\n",
    )
    .unwrap();
    fs::write(
        root.join("README.md"),
        format!(
            "# Simbiguity\n\n## Crates\n\n{CRATES_START}\n{CRATES_END}\n\n## Demos\n\n{DEMOS_START}\n{DEMOS_END}\n"
        ),
    )
    .unwrap();

    // `readme_demos::write_readme` regenerates both Crates and Demos regions in one pass.
    assert_eq!(readme_demos::write_readme(&root), Ok(true));
    assert_eq!(readme_demos::write_readme(&root), Ok(false));
    assert_eq!(write_readme(&root), Ok(false));
    assert_eq!(check_readme(&root), Ok(()));
    assert_eq!(readme_demos::check_readme(&root), Ok(()));

    let before_drift = fs::read_to_string(root.join("README.md")).unwrap();
    assert!(before_drift.contains("Original cipher desc."));
    assert!(before_drift.contains("[Waves](site/demos/waves/)"));

    // Mutate crate description without regenerating README.md.
    write_crate(&root, "simbiguity-ciphers", Some("Updated cipher desc."));
    let crates_err = check_readme(&root).unwrap_err();
    assert!(
        crates_err.contains("cargo run -p xtask -- readme"),
        "expected regeneration hint from readme_crates::check_readme, got: {crates_err}"
    );
    let combined_err = readme_demos::check_readme(&root).unwrap_err();
    assert!(
        combined_err.contains("cargo run -p xtask -- readme"),
        "expected regeneration hint from readme_demos::check_readme, got: {combined_err}"
    );
    // Failing checks must leave README.md untouched on disk.
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        before_drift
    );

    // Running `readme_crates::write_readme` updates the drifted Crates region idempotently.
    assert_eq!(write_readme(&root), Ok(true));
    assert_eq!(write_readme(&root), Ok(false));
    assert_eq!(check_readme(&root), Ok(()));
    assert!(fs::read_to_string(root.join("README.md"))
        .unwrap()
        .contains("Updated cipher desc."));

    let _ = fs::remove_dir_all(&root);
}

/// `listed_crates_in_readme` extracts crate names from Markdown table rows inside
/// the Crates markers, and `crate_table_mismatches` reports exact sorted
/// `(missing, extra)` lists when rows drift from the workspace.
#[test]
fn listed_crates_in_readme_and_mismatches_report_missing_and_extra_rows() {
    let root = scratch("mismatches");
    write_crate(&root, "simbiguity-math", Some("Deterministic math."));
    write_crate(&root, "simbiguity-ciphers", Some("Classical ciphers."));
    write_crate(&root, "simbiguity-ciphers-wasm", Some("WASM bridge."));

    let readme = format!(
        "# Simbiguity\n\n{CRATES_START}\n\
### Foundation\n\n\
| Crate | Purpose |\n\
|---|---|\n\
| [`simbiguity-math`](crates/simbiguity-math) | Deterministic math. |\n\n\
### Engine\n\n\
| Crate | Purpose |\n\
|---|---|\n\
| [`simbiguity-markets`](crates/simbiguity-markets) | Does not exist. |\n\
{CRATES_END}\n"
    );
    fs::write(root.join("README.md"), &readme).unwrap();

    let listed = listed_crates_in_readme(&readme).expect("listed_crates_in_readme");
    assert_eq!(listed, vec!["simbiguity-math", "simbiguity-markets"]);

    let (missing, extra) = crate_table_mismatches(&root).expect("crate_table_mismatches");
    assert_eq!(missing, vec!["simbiguity-ciphers"]);
    assert_eq!(extra, vec!["simbiguity-markets"]);

    // Regenerating clears both missing and extra counts to 0.
    assert_eq!(write_readme(&root), Ok(true));
    assert_eq!(crate_table_mismatches(&root), Ok((vec![], vec![])));

    let _ = fs::remove_dir_all(&root);
}
