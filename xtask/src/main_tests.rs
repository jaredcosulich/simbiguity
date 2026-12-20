use std::fs;
use std::process::ExitCode;

use super::{
    civil_from_days, import_mesh_cmd, manifest_value, now_iso8601, run_subcommand, sample_glb_cmd,
    site_report,
};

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

/// `manifest_value` reads string keys only from the `[package]` table,
/// decodes escaped quotes, and ignores keys in other tables or non-strings.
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

/// `civil_from_days` maps day 0 to the Unix epoch (1970-01-01) and converts
/// negative offsets, leap days (2000-02-29), and modern dates accurately.
#[test]
fn civil_from_days_converts_known_dates() {
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    assert_eq!(civil_from_days(20_783), (2026, 11, 26));
}

/// `now_iso8601` formats the current UTC clock in the 20-character
/// `YYYY-MM-DDTHH:MM:SSZ` shape expected by the status page.
#[test]
fn now_iso8601_has_the_utc_shape() {
    let now = now_iso8601();
    assert_eq!(now.len(), 20);
    assert!(now.ends_with('Z'));
    assert_eq!(&now[4..5], "-");
    assert_eq!(&now[10..11], "T");
}

/// `site_report` rejects an unrecognized CLI flag immediately before running
/// any cargo tests.
#[test]
fn site_report_rejects_an_unknown_argument() {
    let err = site_report(&["--bogus".to_string()]).unwrap_err();
    assert_eq!(err, "unknown argument `--bogus`");
}

/// `site_report` returns an explicit error when `--out` is passed without a
/// following output file path.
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
    assert!(import_mesh_cmd(&["only-one".to_string()])
        .unwrap_err()
        .starts_with("usage: import-mesh <in.glb|in.gltf> <out.sbmesh>"));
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

/// `run_subcommand` maps `Ok(())` to `ExitCode::SUCCESS` and `Err(_)` to
/// `ExitCode::FAILURE` so every CLI subcommand exits consistently.
#[test]
fn run_subcommand_maps_ok_and_err_to_exit_codes() {
    assert_eq!(run_subcommand("demo", Ok(())), ExitCode::SUCCESS);
    assert_eq!(
        run_subcommand("demo", Err("boom".to_string())),
        ExitCode::FAILURE
    );
}

/// `import-mesh` with `--lods`, `--collider`, `--catalog-material`, and
/// `--manifest` writes the `.sbmesh`, `.import.txt` log, and manifest entry.
#[test]
fn import_mesh_cli_with_lods_collider_and_manifest() {
    let dir = scratch("import-lods");
    let glb = dir.join("chair.glb").to_string_lossy().into_owned();
    let out = dir.join("chair.sbmesh").to_string_lossy().into_owned();
    let manifest = dir.join("manifest.json").to_string_lossy().into_owned();
    sample_glb_cmd(&["chair".to_string(), glb.clone()]).unwrap();
    import_mesh_cmd(&[
        glb,
        out.clone(),
        "--lods".into(),
        "--collider".into(),
        "--catalog-material".into(),
        "oak".into(),
        "--floor-center".into(),
        "--manifest".into(),
        manifest.clone(),
    ])
    .unwrap();

    let model = simbiguity_render::Model::decode(&fs::read(&out).unwrap()).unwrap();
    assert!(model.collider.is_some());
    assert_eq!(
        model.catalog_materials.first().map(String::as_str),
        Some("oak")
    );
    let mtext = fs::read_to_string(&manifest).unwrap();
    assert!(mtext.contains("\"id\": \"chair\""));
    let _ = fs::remove_dir_all(&dir);
}
