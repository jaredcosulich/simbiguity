//! Unit tests for `bridge_abi` and `bridge_abi_version`: signature extraction,
//! record parsing/rendering, Rust and JS `ABI_VERSION` scanning, pure merge
//! compatibility enforcement, and atomic record writing.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::bridge_abi::{
    abi_signatures_from_listing, check_abi_compatibility, merge_abi_record, parse_abi_record,
    render_abi_record, rust_abi_signatures, write_abi_records, AbiRecord,
};
use crate::bridge_abi_version::{
    parse_js_abi_version, parse_rust_abi_version_const, rust_abi_version,
    rust_abi_version_fn_returns_const,
};
use crate::bridge_exports::BridgeInfo;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "repo-rules-bridge-abi-{}-{}-{n}",
        std::process::id(),
        tag
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sigs(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn demo_bridge(root: &std::path::Path) -> BridgeInfo {
    BridgeInfo {
        crate_dir: root.join("crates/simbiguity-glaciers-wasm"),
        crate_name: "simbiguity-glaciers-wasm".to_string(),
        engine: "glaciers".to_string(),
        module_stem: "glaciers".to_string(),
    }
}

fn sample_public_api_listing() -> String {
    [
        "lib.rs: pub const ABI_VERSION: u32",
        r#"lib.rs: pub extern "C" fn demo_abi_version() -> u32"#,
        r#"abi.rs: mod abi :: pub unsafe extern "C" fn demo_step(handle: usize, ptr: *const core::ffi::c_char) -> i32"#,
        "status.rs: pub fn internal_helper()",
        "unformatted line without colon",
    ]
    .join("\n")
}

/// `abi_signatures_from_listing` strips file and module prefixes before
/// `extern "C" fn` while preserving qualified parameter types such as
/// `core::ffi::c_char` and ignoring non-extern items.
#[test]
fn abi_signatures_from_listing_normalizes_prefixes_and_preserves_param_paths() {
    assert!(abi_signatures_from_listing("").is_empty());
    let listing = sample_public_api_listing();
    let parsed = abi_signatures_from_listing(&listing);
    assert_eq!(
        parsed,
        sigs(&[
            "pub extern \"C\" fn demo_abi_version() -> u32",
            "pub unsafe extern \"C\" fn demo_step(handle: usize, ptr: *const core::ffi::c_char) -> i32",
        ])
    );
}

/// `render_abi_record` and `parse_abi_record` round-trip sorted ABI records
/// and reject empty files, invalid headers, bad version numbers, and
/// non-extern lines.
#[test]
fn render_and_parse_abi_record_round_trip_and_reject_malformed() {
    let record = AbiRecord {
        abi_version: 2,
        signatures: sigs(&[
            "pub extern \"C\" fn glaciers_abi_version() -> u32",
            "pub unsafe extern \"C\" fn glaciers_step(h: usize) -> i32",
        ]),
    };
    let rendered = render_abi_record(&record);
    assert!(rendered.starts_with("abi_version = 2\n"));
    assert_eq!(parse_abi_record(&rendered).unwrap(), record);

    let empty_sigs = AbiRecord {
        abi_version: 1,
        signatures: BTreeSet::new(),
    };
    assert_eq!(
        parse_abi_record(&render_abi_record(&empty_sigs)).unwrap(),
        empty_sigs
    );

    assert!(parse_abi_record("   \n").unwrap_err().contains("empty"));
    assert!(parse_abi_record("version = 1\n")
        .unwrap_err()
        .contains("expected `abi_version = N`"));
    assert!(parse_abi_record("abi_version = abc\n")
        .unwrap_err()
        .contains("invalid abi_version"));
    assert!(parse_abi_record("abi_version = 1\npub fn not_extern()\n")
        .unwrap_err()
        .contains("non-extern"));
}

/// `parse_rust_abi_version_const` parses `pub const ABI_VERSION: u32 = N;`
/// while ignoring line comments and both out-of-line and inline `#[cfg(test)]`
/// modules.
#[test]
fn parse_rust_abi_version_const_ignores_comments_and_cfg_test() {
    let src = r#"
// pub const ABI_VERSION: u32 = 99;
#[cfg(test)]
mod tests;

pub const ABI_VERSION: u32 = 2; // bumped after v0.6.0

#[cfg(test)]
mod inline_tests {
    pub const ABI_VERSION: u32 = 77;
}
"#;
    assert_eq!(parse_rust_abi_version_const(src), Some(2));
    assert_eq!(
        parse_rust_abi_version_const("#[cfg(test)]\nmod t { pub const ABI_VERSION: u32 = 5; }\n"),
        None
    );
    assert_eq!(
        parse_rust_abi_version_const("pub const OTHER: u32 = 1;"),
        None
    );
}

/// `rust_abi_version_fn_returns_const` accepts `ABI_VERSION` and qualified
/// `<mod>::ABI_VERSION`, rejects bare literals, ignores comments and tests,
/// and returns `None` when the export is absent.
#[test]
fn rust_abi_version_fn_returns_const_checks_const_vs_literal() {
    let direct = "pub extern \"C\" fn sky_abi_version() -> u32 {\n    ABI_VERSION\n}\n";
    assert_eq!(rust_abi_version_fn_returns_const(direct, "sky"), Some(true));

    let qualified = "pub extern \"C\" fn glaciers_abi_version() -> u32 { status::ABI_VERSION }\n";
    assert_eq!(
        rust_abi_version_fn_returns_const(qualified, "glaciers"),
        Some(true)
    );

    let literal = "pub extern \"C\" fn sky_abi_version() -> u32 { 1 }\n";
    assert_eq!(
        rust_abi_version_fn_returns_const(literal, "sky"),
        Some(false)
    );

    let only_in_test = "\
// pub extern \"C\" fn sky_abi_version() -> u32 { 1 }
#[cfg(test)]
mod tests {
    pub extern \"C\" fn sky_abi_version() -> u32 { ABI_VERSION }
}
";
    assert_eq!(rust_abi_version_fn_returns_const(only_in_test, "sky"), None);
}

/// `rust_abi_version` discovers `ABI_VERSION` across top-level `src/*.rs`
/// files, skips `tests.rs` / `*_tests.rs`, and flags duplicate constants,
/// missing constants, and missing `_abi_version` exports.
#[test]
fn rust_abi_version_reads_crate_and_reports_invalid_declarations() {
    let root = temp_dir("rust-ver");
    let bridge = demo_bridge(&root);
    fs::create_dir_all(bridge.crate_dir.join("src")).unwrap();
    fs::write(
        bridge.crate_dir.join("src/status.rs"),
        "pub const ABI_VERSION: u32 = 2;\n",
    )
    .unwrap();
    fs::write(
        bridge.crate_dir.join("src/lib.rs"),
        "pub extern \"C\" fn glaciers_abi_version() -> u32 { status::ABI_VERSION }\n",
    )
    .unwrap();
    fs::write(
        bridge.crate_dir.join("src/tests.rs"),
        "pub const ABI_VERSION: u32 = 99;\n",
    )
    .unwrap();

    let info = rust_abi_version(&bridge).expect("valid bridge parses");
    assert_eq!(info.version, 2);
    assert_eq!(
        info.const_rel_path,
        "crates/simbiguity-glaciers-wasm/src/status.rs"
    );
    assert!(info.fn_returns_const);

    // Duplicate constant in lib.rs is rejected.
    fs::write(
        bridge.crate_dir.join("src/lib.rs"),
        "pub const ABI_VERSION: u32 = 2;\npub extern \"C\" fn glaciers_abi_version() -> u32 { ABI_VERSION }\n",
    )
    .unwrap();
    assert!(rust_abi_version(&bridge).unwrap_err().contains("duplicate"));

    // Missing constant is rejected.
    fs::remove_file(bridge.crate_dir.join("src/status.rs")).unwrap();
    fs::write(
        bridge.crate_dir.join("src/lib.rs"),
        "pub extern \"C\" fn glaciers_abi_version() -> u32 { 1 }\n",
    )
    .unwrap();
    assert!(rust_abi_version(&bridge)
        .unwrap_err()
        .contains("missing `pub const ABI_VERSION: u32 = N;`"));

    // Missing export is rejected.
    fs::write(
        bridge.crate_dir.join("src/lib.rs"),
        "pub const ABI_VERSION: u32 = 1;\n",
    )
    .unwrap();
    assert!(rust_abi_version(&bridge)
        .unwrap_err()
        .contains("missing `glaciers_abi_version`"));

    let _ = fs::remove_dir_all(&root);
}

/// `parse_js_abi_version` reads `export const ABI_VERSION = N;`, ignores
/// comments, and reports missing or non-numeric declarations.
#[test]
fn parse_js_abi_version_parses_and_validates_js_modules() {
    let js = "\
// export const ABI_VERSION = 99;
export const ENGINE = \"glaciers\";
export const ABI_VERSION = 2; // current
";
    assert_eq!(parse_js_abi_version(js).unwrap(), 2);
    assert!(parse_js_abi_version("export const ABI_VERSION = \"two\";")
        .unwrap_err()
        .contains("invalid JS ABI_VERSION"));
    assert!(parse_js_abi_version("export const ENGINE = \"glaciers\";")
        .unwrap_err()
        .contains("missing"));
}

/// `merge_abi_record` and `check_abi_compatibility` enforce the browser ABI
/// bump rule purely in memory: additions pass at an equal version, removals or
/// signature changes fail at an equal version naming the bridge and fix, and
/// raising the version permits the rewrite.
#[test]
fn merge_abi_record_and_check_abi_compatibility_enforce_bump_rules() {
    let bridge = demo_bridge(std::path::Path::new("/repo"));
    let const_path = "crates/simbiguity-glaciers-wasm/src/status.rs";
    let v1_sigs = sigs(&[
        "pub extern \"C\" fn glaciers_abi_version() -> u32",
        "pub extern \"C\" fn glaciers_encode(handle: usize, width: u32, height: u32) -> i32",
    ]);
    let recorded = AbiRecord {
        abi_version: 1,
        signatures: v1_sigs.clone(),
    };

    // No existing record creates one at source_version.
    let created = merge_abi_record(None, 1, &v1_sigs, &bridge, const_path).unwrap();
    assert_eq!(created, recorded);

    // Adding an export at the same version succeeds and preserves all signatures.
    let mut with_addition = v1_sigs.clone();
    with_addition.insert("pub extern \"C\" fn glaciers_extra() -> u32".to_string());
    let merged = merge_abi_record(Some(&recorded), 1, &with_addition, &bridge, const_path).unwrap();
    assert_eq!(merged.abi_version, 1);
    assert_eq!(merged.signatures, with_addition);

    // Removing a recorded export at an equal version fails naming bridge, signature, and fix.
    let after_removal = sigs(&["pub extern \"C\" fn glaciers_abi_version() -> u32"]);
    let err =
        check_abi_compatibility(&recorded, 1, &after_removal, &bridge, const_path).unwrap_err();
    assert!(err.contains("glaciers:"), "got: {err}");
    assert!(err.contains("glaciers_encode"), "got: {err}");
    assert!(err.contains(const_path), "got: {err}");
    assert!(err.contains("site/js/engines/glaciers.js"), "got: {err}");
    assert!(err.contains("cargo run -p xtask -- exports"), "got: {err}");

    // Changing a signature's parameter type at an equal version is also refused.
    let changed_sig = sigs(&[
        "pub extern \"C\" fn glaciers_abi_version() -> u32",
        "pub extern \"C\" fn glaciers_encode(handle: u32, width: u32, height: u32) -> i32",
    ]);
    assert!(merge_abi_record(Some(&recorded), 1, &changed_sig, &bridge, const_path).is_err());

    // Raising the source version above the recorded version passes and rewrites cleanly.
    check_abi_compatibility(&recorded, 2, &after_removal, &bridge, const_path)
        .expect("bumped version permits removal");
    let bumped = merge_abi_record(Some(&recorded), 2, &after_removal, &bridge, const_path).unwrap();
    assert_eq!(bumped.abi_version, 2);
    assert_eq!(bumped.signatures, after_removal);

    // Lowering the version below the recorded version is refused.
    let regressed =
        merge_abi_record(Some(&bumped), 1, &after_removal, &bridge, const_path).unwrap_err();
    assert!(
        regressed.contains("lower than recorded"),
        "got: {regressed}"
    );
}

/// `rust_abi_signatures` and `write_abi_records` create records, append new
/// exports at an equal version, refuse to drop an export at an equal version
/// without touching disk, and rewrite once `ABI_VERSION` is bumped.
#[test]
fn write_abi_records_refuses_break_without_modifying_disk_and_allows_bump() {
    let root = temp_dir("write-abi");
    let bridge = demo_bridge(&root);
    let lib_rs = bridge.crate_dir.join("src/lib.rs");
    fs::create_dir_all(lib_rs.parent().unwrap()).unwrap();
    fs::write(
        &lib_rs,
        "\
pub const ABI_VERSION: u32 = 1;
pub extern \"C\" fn glaciers_abi_version() -> u32 { ABI_VERSION }
pub extern \"C\" fn glaciers_encode(handle: usize) -> i32 { handle as i32 }
pub fn internal_rust_helper() {}
",
    )
    .unwrap();

    // rust_abi_signatures collects only extern "C" exports.
    let initial_sigs = rust_abi_signatures(&bridge.crate_dir).unwrap();
    assert_eq!(initial_sigs.len(), 2);
    assert!(initial_sigs
        .iter()
        .any(|s| s.contains("glaciers_encode(handle: usize) -> i32")));

    // First write creates api/browser-abi/glaciers.txt.
    write_abi_records(&root).expect("initial write succeeds");
    let record_path = bridge.abi_record_path(&root);
    let v1_disk = fs::read_to_string(&record_path).unwrap();
    assert!(v1_disk.starts_with("abi_version = 1\n"));
    assert!(v1_disk.contains("glaciers_encode"));

    // Adding an export at version 1 updates the record cleanly and idempotently.
    fs::write(
        &lib_rs,
        "\
pub const ABI_VERSION: u32 = 1;
pub extern \"C\" fn glaciers_abi_version() -> u32 { ABI_VERSION }
pub extern \"C\" fn glaciers_encode(handle: usize) -> i32 { handle as i32 }
pub extern \"C\" fn glaciers_step(handle: usize) -> i32 { handle as i32 }
",
    )
    .unwrap();
    write_abi_records(&root).expect("addition at equal version succeeds");
    let v1_plus_disk = fs::read_to_string(&record_path).unwrap();
    assert!(v1_plus_disk.contains("glaciers_step"));
    write_abi_records(&root).expect("idempotent second write succeeds");
    assert_eq!(fs::read_to_string(&record_path).unwrap(), v1_plus_disk);

    // Removing glaciers_encode while ABI_VERSION stays 1 fails and leaves disk untouched.
    fs::write(
        &lib_rs,
        "\
pub const ABI_VERSION: u32 = 1;
pub extern \"C\" fn glaciers_abi_version() -> u32 { ABI_VERSION }
pub extern \"C\" fn glaciers_step(handle: usize) -> i32 { handle as i32 }
",
    )
    .unwrap();
    let break_err = write_abi_records(&root).unwrap_err();
    assert!(break_err.contains("glaciers_encode"), "got: {break_err}");
    assert_eq!(
        fs::read_to_string(&record_path).unwrap(),
        v1_plus_disk,
        "failed write_abi_records must leave existing record untouched"
    );

    // Raising ABI_VERSION to 2 lets write_abi_records rewrite at version 2.
    fs::write(
        &lib_rs,
        "\
pub const ABI_VERSION: u32 = 2;
pub extern \"C\" fn glaciers_abi_version() -> u32 { ABI_VERSION }
pub extern \"C\" fn glaciers_step(handle: usize) -> i32 { handle as i32 }
",
    )
    .unwrap();
    write_abi_records(&root).expect("bumped version rewrite succeeds");
    let v2_disk = fs::read_to_string(&record_path).unwrap();
    assert!(v2_disk.starts_with("abi_version = 2\n"));
    assert!(!v2_disk.contains("glaciers_encode"));
    assert!(v2_disk.contains("glaciers_step"));

    let _ = fs::remove_dir_all(&root);
}
