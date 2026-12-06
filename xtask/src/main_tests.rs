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

// Package keys are read from the package table only, with escaped quotes.
#[test]
fn manifest_value_reads_the_package_table() {
    assert_eq!(
        manifest_value(MANIFEST, "name").as_deref(),
        Some("simbiguity-circuits")
    );
    assert_eq!(
        manifest_value(MANIFEST, "description").as_deref(),
        Some("DC circuits, \"solved\".")
    );
    assert_eq!(manifest_value(MANIFEST, "version"), None);
    assert_eq!(manifest_value(MANIFEST, "default"), None);
    assert_eq!(manifest_value("[lib]\nname = \"x\"\n", "name"), None);
}

// Path dependencies are workspace crates; everything else is external.
#[test]
fn dependencies_split_workspace_from_external() {
    let (workspace, external) = dependencies(MANIFEST);
    assert_eq!(workspace, vec!["simbiguity-math", "simbiguity-core"]);
    assert_eq!(external, vec!["serde", "cc"]);
}

// A manifest with no dependency tables has none of either kind.
#[test]
fn dependencies_of_a_bare_manifest() {
    let (workspace, external) = dependencies("[package]\nname = \"x\"\n");
    assert!(workspace.is_empty() && external.is_empty());
}

// Day zero is the Unix epoch and leap days land correctly.
#[test]
fn civil_from_days_converts_known_dates() {
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    assert_eq!(civil_from_days(20_783), (2026, 11, 26));
}

// The timestamp is in the ISO 8601 UTC shape the page parses.
#[test]
fn now_iso8601_has_the_utc_shape() {
    let now = now_iso8601();
    assert_eq!(now.len(), 20);
    assert!(now.ends_with('Z'));
    assert_eq!(&now[4..5], "-");
    assert_eq!(&now[10..11], "T");
}

// Only directories under crates/ with a Cargo.toml count, sorted by name.
#[test]
fn crate_dirs_lists_crates_sorted() {
    let root = std::env::temp_dir().join(format!("xtask-crates-{}", std::process::id()));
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

// A repository without a crates directory is an error, not an empty list.
#[test]
fn crate_dirs_without_crates_is_an_error() {
    assert!(crate_dirs(Path::new("/nonexistent-xtask-root")).is_err());
}

// An unknown flag is refused before any test runs.
#[test]
fn site_report_rejects_an_unknown_argument() {
    let err = site_report(&["--bogus".to_string()]).unwrap_err();
    assert_eq!(err, "unknown argument `--bogus`");
}

// The out flag needs a path after it.
#[test]
fn site_report_requires_a_path_after_out() {
    let err = site_report(&["--out".to_string()]).unwrap_err();
    assert_eq!(err, "--out needs a path");
}

/// A fresh scratch directory under the system temp dir for one test.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The whole offline pipeline as an artist runs it: `sample-glb skinned`
/// writes a `.glb`, then `import-mesh` writes the `.sbmesh` beside a
/// `.import.txt` log whose lines start `warning: ` for what was dropped and
/// end with a summary naming the source file. The page reads that log.
#[test]
fn sample_then_import_writes_model_and_log() {
    let dir = scratch("import");
    let glb = dir.join("skinned.glb").to_string_lossy().into_owned();
    let out = dir.join("skinned.sbmesh").to_string_lossy().into_owned();
    sample_glb_cmd(&["skinned".to_string(), glb.clone()]).unwrap();
    import_mesh_cmd(&[glb, out.clone()]).unwrap();

    let model = simbiguity_render::Model::decode(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(model.triangle_count(), 12);
    let log = fs::read_to_string(dir.join("skinned.import.txt")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert!(
        lines[0].starts_with("warning: skinning is not supported"),
        "{log}"
    );
    let last = lines.last().unwrap();
    assert!(
        last.starts_with("1 part(s), 24 vertices, 12 triangles, "),
        "{last}"
    );
    assert!(last.contains("from skinned.glb"), "{last}");
    let _ = fs::remove_dir_all(&dir);
}

/// Wrong argument counts print the usage line; an unknown sample name and
/// a missing input file are errors that name the problem.
#[test]
fn import_and_sample_commands_report_bad_input() {
    assert_eq!(
        import_mesh_cmd(&["only-one".to_string()]).unwrap_err(),
        "usage: import-mesh <in.glb> <out.sbmesh>"
    );
    assert_eq!(
        sample_glb_cmd(&[]).unwrap_err(),
        "usage: sample-glb <cube|chair|skinned> <out.glb>"
    );
    assert_eq!(
        sample_glb_cmd(&["table".to_string(), "t.glb".to_string()]).unwrap_err(),
        "unknown sample `table`"
    );
    let err =
        import_mesh_cmd(&["/no/such/file.glb".to_string(), "x.sbmesh".to_string()]).unwrap_err();
    assert!(err.starts_with("reading /no/such/file.glb"), "{err}");
}

/// Bytes that are not a `.glb` are refused with the importer's sentence,
/// prefixed by the file name, and no `.sbmesh` is written.
#[test]
fn import_refuses_a_non_glb_file() {
    let dir = scratch("refuse");
    let bad = dir.join("notes.glb");
    fs::write(&bad, b"just some text").unwrap();
    let out = dir.join("notes.sbmesh");
    let err = import_mesh_cmd(&[
        bad.to_string_lossy().into_owned(),
        out.to_string_lossy().into_owned(),
    ])
    .unwrap_err();
    assert!(
        err.ends_with("not a binary glTF file (no `glTF` magic); export as .glb"),
        "{err}"
    );
    assert!(!out.exists());
    let _ = fs::remove_dir_all(&dir);
}
