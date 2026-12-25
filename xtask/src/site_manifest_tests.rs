use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    build_site_manifest, compute_manifest_version, is_excluded_rel_path, render_manifest_json, run,
    write_site_manifest, ManifestEntry, SiteManifest, MANIFEST_SCHEMA,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-site-manifest-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// A file containing the exact bytes `abc` hashes to `ba7816bf8f01cfea` (the
/// first 16 lowercase hex digits of SHA-256("abc")) with byte length 3.
#[test]
fn site_manifest_hash_matches_sha256_of_bytes() {
    let dir = temp_dir("sha256");
    fs::write(dir.join("sample.txt"), b"abc").unwrap();

    let manifest = build_site_manifest(&dir, None).unwrap();
    assert_eq!(manifest.schema, MANIFEST_SCHEMA);
    assert_eq!(manifest.files.len(), 1);
    assert_eq!(manifest.files[0].path, "sample.txt");
    assert_eq!(manifest.files[0].hash16, "ba7816bf8f01cfea");
    assert_eq!(manifest.files[0].bytes, 3);

    let _ = fs::remove_dir_all(&dir);
}

/// Generating the manifest twice for the same directory tree — even with files
/// written in a different order — produces byte-identical, sorted JSON.
#[test]
fn site_manifest_is_byte_identical_for_same_tree() {
    let dir_a = temp_dir("det-a");
    let dir_b = temp_dir("det-b");

    fs::create_dir_all(dir_a.join("js")).unwrap();
    fs::create_dir_all(dir_a.join("demos/dunes")).unwrap();
    fs::write(dir_a.join("index.html"), b"<!doctype html>").unwrap();
    fs::write(dir_a.join("js/app.js"), b"export const v = 1;").unwrap();
    fs::write(
        dir_a.join("demos/dunes/index.html"),
        b"<title>Dunes</title>",
    )
    .unwrap();

    // Populate dir_b in reverse order.
    fs::create_dir_all(dir_b.join("demos/dunes")).unwrap();
    fs::create_dir_all(dir_b.join("js")).unwrap();
    fs::write(
        dir_b.join("demos/dunes/index.html"),
        b"<title>Dunes</title>",
    )
    .unwrap();
    fs::write(dir_b.join("js/app.js"), b"export const v = 1;").unwrap();
    fs::write(dir_b.join("index.html"), b"<!doctype html>").unwrap();

    let json_a = render_manifest_json(&build_site_manifest(&dir_a, None).unwrap());
    let json_b = render_manifest_json(&build_site_manifest(&dir_b, None).unwrap());
    assert_eq!(json_a, json_b);
    let identical: u32 = u32::from(json_a == json_b);
    assert_eq!(identical, 1);

    let m = build_site_manifest(&dir_a, None).unwrap();
    let paths: Vec<&str> = m.files.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["demos/dunes/index.html", "index.html", "js/app.js"]
    );

    let _ = fs::remove_dir_all(&dir_a);
    let _ = fs::remove_dir_all(&dir_b);
}

/// Excludes `status/`, `integration/`, `isolated-components/`, `pkg-budget/`,
/// `*.test.js`, budget text files, hidden dotfiles, and `sw-manifest.json`.
#[test]
fn site_manifest_excludes_status_tests_and_budgets() {
    let dir = temp_dir("excludes");
    for sub in [
        "status",
        "integration",
        "isolated-components",
        "pkg-budget",
        "js",
        "demos/dunes",
    ] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }

    // Files that MUST be excluded:
    fs::write(dir.join("status/bench.json"), b"[]").unwrap();
    fs::write(dir.join("status/report.json"), b"{}").unwrap();
    fs::write(dir.join("integration/smoke.test.js"), b"").unwrap();
    fs::write(dir.join("isolated-components/index.html"), b"").unwrap();
    fs::write(dir.join("pkg-budget/core.txt"), b"100").unwrap();
    fs::write(dir.join("js/sw-core.test.js"), b"").unwrap();
    fs::write(dir.join("demos/dunes/controller.test.js"), b"").unwrap();
    fs::write(dir.join("bench-budget.txt"), b"1.5").unwrap();
    fs::write(dir.join("realism-floor.txt"), b"0.9").unwrap();
    fs::write(dir.join("pkg-baseline.txt"), b"500").unwrap();
    fs::write(dir.join("sw-manifest.json"), b"{}").unwrap();
    fs::write(dir.join(".DS_Store"), b"mac").unwrap();
    fs::write(dir.join("js/.hidden.js"), b"x").unwrap();

    // Shipped files that MUST be included:
    fs::write(dir.join("index.html"), b"<html></html>").unwrap();
    fs::write(dir.join("js/sw-core.js"), b"export {};").unwrap();
    fs::write(dir.join("demos/dunes/index.html"), b"<html></html>").unwrap();

    let manifest = build_site_manifest(&dir, None).unwrap();
    let paths: Vec<&str> = manifest.files.iter().map(|e| e.path.as_str()).collect();
    let excluded_count = paths
        .iter()
        .filter(|p| {
            p.starts_with("status/")
                || p.starts_with("integration/")
                || p.starts_with("isolated-components/")
                || p.starts_with("pkg-budget/")
                || p.ends_with(".test.js")
                || p.ends_with("-budget.txt")
                || p.ends_with("-floor.txt")
                || p.ends_with("-baseline.txt")
                || **p == "sw-manifest.json"
        })
        .count();
    assert_eq!(excluded_count, 0);
    assert_eq!(
        paths,
        vec!["demos/dunes/index.html", "index.html", "js/sw-core.js"]
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Checks `is_excluded_rel_path` edge cases including leading slashes, empty paths, and nested test files.
#[test]
fn is_excluded_rel_path_handles_edge_cases() {
    assert!(is_excluded_rel_path(""));
    assert!(is_excluded_rel_path("/"));
    assert!(is_excluded_rel_path("status/bench.json"));
    assert!(is_excluded_rel_path("/status/report.json"));
    assert!(is_excluded_rel_path("demos/camera/state.test.js"));
    assert!(is_excluded_rel_path("bench-budget.txt"));
    assert!(is_excluded_rel_path("sw-manifest.json"));
    assert!(is_excluded_rel_path("demos/.gitkeep"));

    assert!(!is_excluded_rel_path("index.html"));
    assert!(!is_excluded_rel_path("sw.js"));
    assert!(!is_excluded_rel_path("js/sw-core.js"));
    assert!(!is_excluded_rel_path("pkg/simbiguity_render_wasm.wasm"));
}

/// `compute_manifest_version` changes whenever any path, hash, or byte count changes.
#[test]
fn compute_manifest_version_changes_on_any_mutation() {
    let base = vec![ManifestEntry {
        path: "index.html".into(),
        hash16: "0123456789abcdef".into(),
        bytes: 100,
    }];
    let diff_hash = vec![ManifestEntry {
        path: "index.html".into(),
        hash16: "fedcba9876543210".into(),
        bytes: 100,
    }];
    let diff_bytes = vec![ManifestEntry {
        path: "index.html".into(),
        hash16: "0123456789abcdef".into(),
        bytes: 101,
    }];

    let v_base = compute_manifest_version(&base);
    assert_eq!(v_base.len(), 16);
    assert_ne!(v_base, compute_manifest_version(&diff_hash));
    assert_ne!(v_base, compute_manifest_version(&diff_bytes));
}

/// `render_manifest_json` properly escapes quotes, backslashes, and control characters.
#[test]
fn render_manifest_json_escapes_special_characters() {
    let manifest = SiteManifest {
        schema: MANIFEST_SCHEMA,
        version: "abcdef0123456789".into(),
        files: vec![ManifestEntry {
            path: "a\"b\\c\n\t\x01".into(),
            hash16: "ba7816bf8f01cfea".into(),
            bytes: 3,
        }],
    };
    let json = render_manifest_json(&manifest);
    assert!(json.contains("\"a\\\"b\\\\c\\n\\t\\u0001\": [\"ba7816bf8f01cfea\", 3]"));
}

/// `write_site_manifest` and CLI `run` write a valid JSON file and reject invalid flags or missing dirs.
#[test]
fn write_site_manifest_and_cli_run_handle_valid_and_invalid_inputs() {
    let dir = temp_dir("cli");
    let site = dir.join("site");
    let out = dir.join("out/sw-manifest.json");
    fs::create_dir_all(&site).unwrap();
    fs::write(site.join("index.html"), b"abc").unwrap();

    let written = write_site_manifest(&site, &out).unwrap();
    assert_eq!(written.files.len(), 1);
    let raw = fs::read_to_string(&out).unwrap();
    assert!(raw.contains("\"ba7816bf8f01cfea\""));

    // CLI run with explicit --site-dir and --out.
    let cli_out = dir.join("cli/manifest.json");
    let args = vec![
        "--site-dir".into(),
        site.to_string_lossy().into_owned(),
        "--out".into(),
        cli_out.to_string_lossy().into_owned(),
    ];
    run(&dir, &args).unwrap();
    assert_eq!(fs::read_to_string(&cli_out).unwrap(), raw);

    // Invalid CLI flags and missing directories return Err.
    assert!(run(&dir, &["--unknown".into()]).is_err());
    assert!(run(&dir, &["--site-dir".into()]).is_err());
    assert!(run(&dir, &["--out".into()]).is_err());
    assert!(build_site_manifest(&dir.join("missing"), None).is_err());

    let _ = fs::remove_dir_all(&dir);
}
