//! Unit and repository rule tests for `bridge_headers`: closed C type mapping,
//! multi-line `extern "C"` parsing, C header rendering/diffing, and live parity
//! and staleness across all 42 `crates/simbiguity-*-wasm` bridges.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::bridge_exports::{discover_bridges, rust_exports, BridgeInfo};
use crate::bridge_headers_render::sanitize_c_param_name;
use crate::repo_root;

use super::{
    c_type, check_all, check_bridge, crate_exports, format_header_diff, format_prototype,
    header_path, parse_exports, parse_header_prototype_names, render_header,
    source_uses_static_mut, write_all, CType, ExportSig,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "repo-rules-bridge-headers-{}-{}-{n}",
        std::process::id(),
        tag
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every Rust type in the closed bridge ABI table (12 distinct forms: 8 scalars,
/// `*const T`, `*mut T`, `*const core::ffi::c_char`, and unit `()`) maps to its
/// documented `<stdint.h>` / C99 type string.
#[test]
fn c_type_maps_every_bridge_type() {
    let cases = [
        ("u8", CType::U8, "uint8_t"),
        ("u16", CType::U16, "uint16_t"),
        ("u32", CType::U32, "uint32_t"),
        ("u64", CType::U64, "uint64_t"),
        ("i32", CType::I32, "int32_t"),
        ("usize", CType::Usize, "uintptr_t"),
        ("f32", CType::F32, "float"),
        ("f64", CType::F64, "double"),
        (
            "*const core::ffi::c_char",
            CType::ConstCCharPtr,
            "const char*",
        ),
        (
            "*const u8",
            CType::ConstPtr(Box::new(CType::U8)),
            "const uint8_t*",
        ),
        ("*mut f64", CType::MutPtr(Box::new(CType::F64)), "double*"),
        ("()", CType::Void, "void"),
    ];
    assert_eq!(cases.len(), 12);
    for (rust_ty, expected, c_str) in cases {
        let mapped = c_type(rust_ty).unwrap_or_else(|e| panic!("failed to map `{rust_ty}`: {e}"));
        assert_eq!(mapped, expected);
        assert_eq!(mapped.as_c(), c_str);
        assert_eq!(format!("{mapped}"), c_str);
    }
    assert_eq!(c_type("*const c_char").unwrap(), CType::ConstCCharPtr);
    assert_eq!(
        c_type("*const std::ffi::c_char").unwrap(),
        CType::ConstCCharPtr
    );
}

/// Rejecting an unknown Rust type (`String`) inside an `extern "C" fn` signature
/// fails loudly with an error naming both the export and the rejected type.
#[test]
fn c_type_rejects_unknown_type() {
    let direct_err = c_type("String").unwrap_err();
    assert!(
        direct_err.contains("String") && direct_err.contains("unmappable"),
        "got: {direct_err}"
    );
    assert!(c_type("*const String").is_err());
    assert!(c_type("*mut String").is_err());

    let src = "#[no_mangle]\npub extern \"C\" fn x_bad(v: String) -> u32 { 0 }\n";
    let errors: Vec<String> = parse_exports(src).err().into_iter().collect();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].contains("x_bad") && errors[0].contains("String"),
        "error should name both export and bad type, got: {}",
        errors[0]
    );
}

/// Multi-line `extern "C" fn` signatures such as `wildfire_new` parse with all
/// parameters, doc comments across `#[no_mangle]`, and return type intact.
#[test]
fn parse_exports_reads_multiline_signature() {
    let src = r#"
/// Creates a new interactive wildfire preset scene.
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn wildfire_new(
    preset_code: u32,
    wind_speed_m_s: f64, // m/s
    wind_from_deg: f64,
    dead_moisture: f64,
    fuel_override: u32,
) -> u32 {
    0
}
"#;
    let sigs = parse_exports(src).expect("multiline signature parses");
    assert_eq!(sigs.len(), 1);
    let sig = &sigs[0];
    assert_eq!(sig.name, "wildfire_new");
    assert_eq!(sig.params.len(), 5);
    assert_eq!(
        sig.params,
        vec![
            ("preset_code".to_string(), CType::U32),
            ("wind_speed_m_s".to_string(), CType::F64),
            ("wind_from_deg".to_string(), CType::F64),
            ("dead_moisture".to_string(), CType::F64),
            ("fuel_override".to_string(), CType::U32),
        ]
    );
    assert_eq!(sig.ret, Some(CType::U32));
    assert_eq!(
        sig.doc,
        vec![
            "Creates a new interactive wildfire preset scene.",
            "Returns `1` on success, `0` on failure.",
        ]
    );
    assert_eq!(
        format_prototype(sig),
        "uint32_t wildfire_new(uint32_t preset_code, double wind_speed_m_s, double wind_from_deg, double dead_moisture, uint32_t fuel_override);"
    );

    // Also verify the live `wildfire_new` in crates/simbiguity-wildfire-wasm/src/lib.rs.
    let wildfire_dir = repo_root().join("crates/simbiguity-wildfire-wasm");
    let (live_sigs, singleton) = crate_exports(&wildfire_dir).expect("wildfire crate parses");
    assert!(singleton, "wildfire bridge uses static mut SCENE");
    let live = live_sigs
        .iter()
        .find(|s| s.name == "wildfire_new")
        .expect("wildfire_new present");
    assert_eq!(live.params.len(), 5);
    assert_eq!(
        live.params
            .iter()
            .map(|(_, t)| t.as_c())
            .collect::<Vec<_>>(),
        vec!["uint32_t", "double", "double", "double", "uint32_t"]
    );
    assert_eq!(live.ret, Some(CType::U32));
}

/// Edge cases in `parse_exports`: `mut` parameter bindings, unit returns,
/// commented-out exports, `////` banners, and malformed signatures.
#[test]
fn parse_exports_handles_mut_params_void_returns_and_malformed_inputs() {
    let src = r#"
//// Section banner should not attach as doc comment
// pub extern "C" fn commented_out() -> u32 { 0 }
/// Releases resources.
#[no_mangle]
pub extern "C" fn demo_free(mut handle: usize) -> () {}

#[no_mangle]
pub extern "C" fn demo_ping() {}
"#;
    let sigs = parse_exports(src).expect("edge-case exports parse");
    assert_eq!(sigs.len(), 2);
    assert_eq!(sigs[0].name, "demo_free");
    assert_eq!(sigs[0].params, vec![("handle".to_string(), CType::Usize)]);
    assert_eq!(sigs[0].ret, None);
    assert_eq!(sigs[0].doc, vec!["Releases resources."]);
    assert_eq!(sigs[1].name, "demo_ping");
    assert!(sigs[1].params.is_empty());
    assert_eq!(sigs[1].ret, None);

    assert!(parse_exports("pub extern \"C\" fn bad_unit(x: ()) {}").is_err());
    assert!(parse_exports("pub extern \"C\" fn bad_param(x) {}").is_err());
    assert!(parse_exports("pub extern \"C\" fn bad_ret() -> String {}").is_err());
    assert!(parse_exports("pub extern \"C\" fn bad_after() where T: Copy {}").is_err());
}

/// `sanitize_c_param_name`, `format_prototype`, `render_header`,
/// `parse_header_prototype_names`, and `format_header_diff` produce valid C/C++
/// syntax, escape reserved words and `*/`, distinguish singleton vs handle-based
/// banners, and summarize missing/stale symbols accurately.
#[test]
fn render_and_diff_header_handle_reserved_names_banners_and_drift() {
    assert_eq!(sanitize_c_param_name("_", 0), "arg0");
    assert_eq!(sanitize_c_param_name("", 2), "arg2");
    assert_eq!(sanitize_c_param_name("new", 1), "new_");
    assert_eq!(sanitize_c_param_name("class", 1), "class_");
    assert_eq!(sanitize_c_param_name("dt", 1), "dt");

    let bridge = BridgeInfo {
        crate_dir: PathBuf::from("crates/simbiguity-demo-wasm"),
        crate_name: "simbiguity-demo-wasm".to_string(),
        engine: "demo".to_string(),
        module_stem: "demo".to_string(),
    };
    let sigs = vec![
        ExportSig {
            name: "demo_step".to_string(),
            params: vec![
                ("class".to_string(), CType::Usize),
                ("_".to_string(), CType::F64),
            ],
            ret: Some(CType::I32),
            doc: vec![
                "Advances with */ comment safety.".to_string(),
                "".to_string(),
                "Returns 0 on success.".to_string(),
            ],
        },
        ExportSig {
            name: "demo_abi_version".to_string(),
            params: vec![],
            ret: Some(CType::U32),
            doc: vec!["Returns ABI version /* 1 */.".to_string()],
        },
    ];

    let singleton_hdr = render_header(&bridge, &sigs, true);
    assert!(singleton_hdr.contains("#ifndef SIMBIGUITY_DEMO_H"));
    assert!(singleton_hdr.contains("singleton (static mut)"));
    assert!(singleton_hdr.contains("uint32_t demo_abi_version(void);"));
    assert!(singleton_hdr.contains("int32_t demo_step(uintptr_t class_, double arg1);"));
    assert!(singleton_hdr.contains("* /"));
    assert!(!singleton_hdr.contains("with */ comment"));

    let handle_hdr = render_header(&bridge, &sigs, false);
    assert!(handle_hdr.contains("handle-based, not thread-safe"));

    let parsed = parse_header_prototype_names(&singleton_hdr);
    let expected: BTreeSet<String> = ["demo_abi_version", "demo_step"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(parsed, expected);

    let stale_hdr = "uint32_t demo_abi_version(void);\nvoid demo_old(void);\n";
    let diff = format_header_diff(&expected, stale_hdr);
    assert!(diff.contains("missing `demo_step`"), "got: {diff}");
    assert!(diff.contains("stale `demo_old`"), "got: {diff}");
    assert_eq!(
        format_header_diff(&expected, &singleton_hdr),
        "signature/comment/formatting differs"
    );
}

/// `source_uses_static_mut` detects live `static mut` declarations while
/// ignoring commented-out mentions.
#[test]
fn source_uses_static_mut_ignores_comments_and_detects_singletons() {
    assert!(!source_uses_static_mut(
        "// static mut SCENE: Option<S> = None;\n"
    ));
    assert!(!source_uses_static_mut("pub fn foo() -> u32 { 1 }\n"));
    assert!(source_uses_static_mut(
        "static mut SCENE: Option<S> = None;\n"
    ));
    assert!(source_uses_static_mut(
        "pub(crate) static mut STATE: u32 = 0;\n"
    ));
}

/// `write_all`, `check_bridge`, and `check_all` generate headers idempotently,
/// report missing headers before generation, and report drift when Rust exports
/// change without regenerating.
#[test]
fn write_all_and_check_all_detect_missing_and_stale_headers() {
    let root = temp_dir("write-check");
    let lib_rs = root.join("crates/simbiguity-alpha-wasm/src/lib.rs");
    fs::create_dir_all(lib_rs.parent().unwrap()).unwrap();
    fs::write(
        &lib_rs,
        "/// ABI version.\n#[no_mangle]\npub extern \"C\" fn alpha_abi_version() -> u32 { 1 }\n",
    )
    .unwrap();

    // Missing header fails with regeneration hint.
    let err = check_all(&root).unwrap_err();
    assert!(
        err.contains("simbiguity_alpha.h is missing") && err.contains("xtask -- headers"),
        "got: {err}"
    );

    // write_all creates header; check_all and check_bridge pass.
    write_all(&root).expect("write_all succeeds");
    check_all(&root).expect("check_all passes after write_all");
    let bridges = discover_bridges(&root).unwrap();
    assert_eq!(check_bridge(&bridges[0]).unwrap(), None);

    // Re-running write_all is idempotent.
    let hdr_path = header_path(&bridges[0]);
    let before = fs::read_to_string(&hdr_path).unwrap();
    write_all(&root).expect("second write_all succeeds");
    let after = fs::read_to_string(&hdr_path).unwrap();
    assert_eq!(before, after);

    // Changing a Rust export without regenerating fails check_all naming the symbol.
    fs::write(
        &lib_rs,
        "#[no_mangle]\npub extern \"C\" fn alpha_abi_version() -> u32 { 1 }\n#[no_mangle]\npub extern \"C\" fn alpha_extra(x: f64) -> i32 { 0 }\n",
    )
    .unwrap();
    let stale = check_all(&root).unwrap_err();
    assert!(
        stale.contains("missing `alpha_extra`") && stale.contains("xtask -- headers"),
        "got: {stale}"
    );

    let _ = fs::remove_dir_all(&root);
}

/// Every bridge crate's checked-in C header declares the exact same set of
/// function names as `bridge_exports::rust_exports` (0 set difference across
/// all 42 bridges).
#[test]
fn header_names_match_rust_exports() {
    let root = repo_root();
    let bridges = discover_bridges(&root).expect("discover bridges");
    assert!(!bridges.is_empty());
    let mut diffs = Vec::new();
    for bridge in &bridges {
        let expected = rust_exports(&bridge.crate_dir).expect("rust_exports");
        let path = header_path(bridge);
        let text =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let actual = parse_header_prototype_names(&text);
        if actual != expected {
            diffs.push(format!(
                "{}: missing={:?}, extra={:?}",
                bridge.crate_name,
                expected.difference(&actual).collect::<Vec<_>>(),
                actual.difference(&expected).collect::<Vec<_>>()
            ));
        }
    }
    assert_eq!(
        diffs.len(),
        0,
        "header prototype names drifted from Rust exports:\n{}",
        diffs.join("\n")
    );
}

/// Every checked-in `crates/simbiguity-*-wasm/include/simbiguity_<engine>.h`
/// header matches `cargo run -p xtask -- headers` byte-for-byte (0 stale or
/// missing headers across all 42 bridges).
#[test]
fn generated_bridge_headers_are_up_to_date() {
    let root = repo_root();
    let bridges = discover_bridges(&root).expect("discover bridges");
    let mut issues = Vec::new();
    for bridge in &bridges {
        if let Some(issue) = check_bridge(bridge).expect("check_bridge") {
            issues.push(issue);
        }
    }
    assert_eq!(
        issues.len(),
        0,
        "bridge C headers out of date:\n{}",
        issues.join("\n")
    );
    check_all(&root).unwrap_or_else(|e| panic!("bridge C headers out of date:\n{e}"));
}
