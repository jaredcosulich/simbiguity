//! Unit tests for `bridge_exports`: discovering WASM bridge crates, extracting
//! `extern "C"` exports, rendering/parsing `<engine>.exports.js`, writing
//! idempotently, and detecting staleness.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    bridge_info_from_dir, check_all, check_bridge, discover_bridges, format_export_diff,
    parse_exports_js, render_exports_js, rust_exports, rust_exports_in_source, write_all,
    BridgeInfo,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "repo-rules-bridge-exports-{}-{}-{n}",
        std::process::id(),
        tag
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// `bridge_info_from_dir` extracts crate name, underscore engine prefix, and
/// hyphenated JS module stem from `simbiguity-*-wasm` directories and ignores
/// non-bridge directories or files.
#[test]
fn bridge_info_from_dir_parses_bridge_dirs_and_skips_others() {
    let root = temp_dir("info");
    let bridge_dir = root.join("simbiguity-circuits-view-wasm");
    let engine_dir = root.join("simbiguity-circuits");
    let file_path = root.join("simbiguity-fake-wasm");
    fs::create_dir_all(&bridge_dir).unwrap();
    fs::create_dir_all(&engine_dir).unwrap();
    fs::write(&file_path, "").unwrap();

    let info = bridge_info_from_dir(bridge_dir.clone()).expect("bridge dir matches");
    assert_eq!(info.crate_dir, bridge_dir);
    assert_eq!(info.crate_name, "simbiguity-circuits-view-wasm");
    assert_eq!(info.engine, "circuits_view");
    assert_eq!(info.module_stem, "circuits-view");
    assert_eq!(info.wasm_file_name(), "simbiguity_circuits_view_wasm.wasm");
    assert_eq!(
        info.exports_js_path(&root),
        root.join("site/js/engines/circuits-view.exports.js")
    );
    assert_eq!(
        info.module_js_path(&root),
        root.join("site/js/engines/circuits-view.js")
    );

    assert!(bridge_info_from_dir(engine_dir).is_none());
    assert!(bridge_info_from_dir(file_path).is_none());
    let _ = fs::remove_dir_all(&root);
}

/// `discover_bridges` returns every `crates/simbiguity-*-wasm` directory sorted
/// by engine name and errors when no bridge crates exist.
#[test]
fn discover_bridges_sorts_by_engine_and_rejects_empty_crates_dir() {
    let root = temp_dir("discover");
    fs::create_dir_all(root.join("crates/simbiguity-zeta-wasm")).unwrap();
    fs::create_dir_all(root.join("crates/simbiguity-alpha-wasm")).unwrap();
    fs::create_dir_all(root.join("crates/simbiguity-alpha")).unwrap();

    let found = discover_bridges(&root).expect("two bridges found");
    let engines: Vec<&str> = found.iter().map(|b| b.engine.as_str()).collect();
    assert_eq!(engines, vec!["alpha", "zeta"]);

    let empty = temp_dir("discover-empty");
    fs::create_dir_all(empty.join("crates/simbiguity-core")).unwrap();
    let err = discover_bridges(&empty).unwrap_err();
    assert!(err.contains("no bridge crates found"), "got: {err}");

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&empty);
}

/// `rust_exports_in_source` extracts exported `extern "C" fn` identifiers while
/// ignoring commented-out lines and non-C functions.
#[test]
fn rust_exports_in_source_ignores_comments_and_collects_c_exports() {
    let src = r#"
// pub extern "C" fn ignored_comment() {}
#[no_mangle]
pub extern "C" fn alpha_abi_version() -> u32 { 1 }
#[no_mangle]
pub unsafe extern "C" fn alpha_step(ptr: *mut u8) -> i32 { 0 }
pub fn regular_rust_fn() {}
"#;
    let names = rust_exports_in_source(src);
    let expected: BTreeSet<String> = ["alpha_abi_version", "alpha_step"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(names, expected);
}

/// `rust_exports` reads top-level `src/*.rs` files while skipping `tests.rs`,
/// `*_tests.rs`, and nested internal submodules so internal/test exports are
/// never added to `<engine>.exports.js`.
#[test]
fn rust_exports_reads_top_level_src_and_skips_test_and_nested_files() {
    let root = temp_dir("rust-exports");
    let krate = root.join("crates/simbiguity-demo-wasm");
    fs::create_dir_all(krate.join("src/sub")).unwrap();
    fs::write(
        krate.join("src/lib.rs"),
        "pub extern \"C\" fn demo_abi_version() -> u32 { 1 }\n",
    )
    .unwrap();
    fs::write(
        krate.join("src/extra.rs"),
        "pub extern \"C\" fn demo_step() {}\n",
    )
    .unwrap();
    fs::write(
        krate.join("src/sub/internal.rs"),
        "pub extern \"C\" fn demo_internal() {}\n",
    )
    .unwrap();
    fs::write(
        krate.join("src/tests.rs"),
        "pub extern \"C\" fn demo_fake_test_export() {}\n",
    )
    .unwrap();
    fs::write(
        krate.join("src/foo_tests.rs"),
        "pub extern \"C\" fn demo_other_test_export() {}\n",
    )
    .unwrap();

    let names = rust_exports(&krate).expect("src tree parses");
    let expected: BTreeSet<String> = ["demo_abi_version", "demo_step"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(names, expected);
    let _ = fs::remove_dir_all(&root);
}

/// `render_exports_js` and `parse_exports_js` round-trip sorted export lists,
/// and `parse_exports_js` rejects missing or unterminated `EXPORTS` arrays.
#[test]
fn render_and_parse_exports_js_round_trip_and_reject_malformed() {
    let bridge = BridgeInfo {
        crate_dir: PathBuf::from("crates/simbiguity-wind-wasm"),
        crate_name: "simbiguity-wind-wasm".to_string(),
        engine: "wind".to_string(),
        module_stem: "wind".to_string(),
    };
    let exports: BTreeSet<String> = ["wind_abi_version", "wind_new", "wind_step"]
        .into_iter()
        .map(str::to_string)
        .collect();

    let rendered = render_exports_js(&bridge, &exports);
    assert!(rendered.contains("cargo run -p xtask -- exports"));
    assert!(rendered.contains("simbiguity_wind_wasm.wasm"));
    assert_eq!(parse_exports_js(&rendered).unwrap(), exports);

    assert!(parse_exports_js("const x = 1;")
        .unwrap_err()
        .contains("missing"));
    assert!(
        parse_exports_js("export const EXPORTS = Object.freeze([\n  \"a\",\n")
            .unwrap_err()
            .contains("unterminated")
    );
}

/// `format_export_diff` reports missing and stale names cleanly and falls back
/// to a header/formatting note when the export sets match.
#[test]
fn format_export_diff_names_missing_stale_and_formatting_changes() {
    let expected: BTreeSet<String> = ["a_abi_version", "a_new"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let stale_js =
        "export const EXPORTS = Object.freeze([\n  \"a_abi_version\",\n  \"a_old\",\n]);\n";
    let diff = format_export_diff(&expected, stale_js);
    assert!(diff.contains("missing `a_new`"), "got: {diff}");
    assert!(diff.contains("stale `a_old`"), "got: {diff}");

    let same_set =
        "export const EXPORTS = Object.freeze([\n  \"a_abi_version\",\n  \"a_new\",\n]);\n";
    assert_eq!(
        format_export_diff(&expected, same_set),
        "formatting/header differs"
    );
}

/// `write_all` generates `<engine>.exports.js` idempotently and `check_all` /
/// `check_bridge` pass when current and fail naming `xtask exports` when a
/// Rust export is added without regenerating or a file is missing.
#[test]
fn write_all_and_check_all_detect_missing_and_stale_exports() {
    let root = temp_dir("write-check");
    let lib_rs = root.join("crates/simbiguity-alpha-wasm/src/lib.rs");
    fs::create_dir_all(lib_rs.parent().unwrap()).unwrap();
    fs::write(
        &lib_rs,
        "pub extern \"C\" fn alpha_abi_version() -> u32 { 1 }\n",
    )
    .unwrap();

    // Before write_all, check_all reports missing file with regeneration hint.
    let err = check_all(&root).unwrap_err();
    assert!(
        err.contains("alpha.exports.js is missing") && err.contains("xtask -- exports"),
        "got: {err}"
    );

    // write_all generates the file; check_all and check_bridge pass.
    write_all(&root).expect("write_all succeeds");
    check_all(&root).expect("check_all passes after write_all");
    let bridges = discover_bridges(&root).unwrap();
    assert_eq!(check_bridge(&root, &bridges[0]).unwrap(), None);

    // Re-running write_all is idempotent.
    let before = fs::read_to_string(bridges[0].exports_js_path(&root)).unwrap();
    write_all(&root).expect("second write_all succeeds");
    let after = fs::read_to_string(bridges[0].exports_js_path(&root)).unwrap();
    assert_eq!(before, after);

    // Adding a new Rust export without regenerating fails check_all and names the missing symbol.
    fs::write(
        &lib_rs,
        "pub extern \"C\" fn alpha_abi_version() -> u32 { 1 }\npub extern \"C\" fn alpha_extra() {}\n",
    )
    .unwrap();
    let stale_err = check_all(&root).unwrap_err();
    assert!(
        stale_err.contains("missing `alpha_extra`") && stale_err.contains("xtask -- exports"),
        "got: {stale_err}"
    );

    let _ = fs::remove_dir_all(&root);
}
