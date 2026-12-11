use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

fn temp_repo_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-test-ownership-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp repo dir");
    dir
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write fixture file");
}

/// `normalize_lexical` collapses `.` and `..` components without needing the
/// path to exist on disk, while preserving leading `..` when a relative path
/// escapes its root.
#[test]
fn normalize_lexical_resolves_dot_and_parent_components() {
    assert_eq!(
        normalize_lexical(Path::new("crates/foo/src/../../bar/./lib.rs")),
        PathBuf::from("crates/bar/lib.rs")
    );
    assert_eq!(
        normalize_lexical(Path::new("/repo/crates/a/src/../../../README.md")),
        PathBuf::from("/repo/README.md")
    );
    assert_eq!(
        normalize_lexical(Path::new("../outside/file.txt")),
        PathBuf::from("../outside/file.txt")
    );
    assert_eq!(
        normalize_lexical(Path::new("./a/./b")),
        PathBuf::from("a/b")
    );
}

/// `glob_matches` supports single-segment `*` wildcards that stop at `/` and
/// multi-segment `**` wildcards that cross nested directories.
#[test]
fn glob_matches_single_and_double_star_patterns() {
    assert!(glob_matches(
        "site/models/*.sbmesh",
        "site/models/chair.sbmesh"
    ));
    assert!(!glob_matches(
        "site/models/*.sbmesh",
        "site/models/sub/chair.sbmesh"
    ));
    assert!(glob_matches(
        "site/**/*.sbmesh",
        "site/models/sub/chair.sbmesh"
    ));
    assert!(glob_matches("site/**/*.sbmesh", "site/chair.sbmesh"));
    assert!(!glob_matches(
        "site/models/*.sbmesh",
        "site/models/chair.glb"
    ));
    assert!(glob_matches("", ""));
    assert!(!glob_matches("a", ""));
}

/// `strip_c_style_comments` removes line and block comments (nested for Rust,
/// flat for JS) while keeping string literals containing `//` or `/*` intact.
#[test]
fn strip_c_style_comments_preserves_strings_and_handles_nesting() {
    let rust_src = r#"
        // include_str!("../../../ignored.txt")
        /* outer /* nested */ include_bytes!("../../../also_ignored.bin") */
        const URL: &str = "https://example.com/*keep*/";
        const DATA: &str = include_str!("kept.txt");
    "#;
    let cleaned_rust = strip_c_style_comments(rust_src, true, false);
    assert!(cleaned_rust.contains("\"https://example.com/*keep*/\""));
    assert!(cleaned_rust.contains("include_str!(\"kept.txt\")"));
    assert!(!cleaned_rust.contains("ignored.txt"));
    assert!(!cleaned_rust.contains("also_ignored.bin"));

    let js_src = r#"
        // readFileSync('../pkg/ignored.wasm')
        /* new URL('../pkg/also.wasm', import.meta.url) */
        const s = 'http://keep/*comment*/';
        const p = new URL('./ok.json', import.meta.url);
    "#;
    let cleaned_js = strip_c_style_comments(js_src, false, true);
    assert!(cleaned_js.contains("'http://keep/*comment*/'"));
    assert!(cleaned_js.contains("new URL('./ok.json'"));
    assert!(!cleaned_js.contains("ignored.wasm"));
    assert!(!cleaned_js.contains("also.wasm"));
}

/// `extract_rust_include_paths` finds normal, raw-string, and bracketed
/// `include_str!`/`include_bytes!` targets while ignoring comments, string
/// literals, and identifier-prefixed lookalikes.
#[test]
fn extract_rust_include_paths_handles_macros_raw_strings_and_false_positives() {
    let src = r####"
        // include_str!("../../../commented.md")
        const DOC: &str = "include_str!(\"../../../inside_string.md\")";
        fn my_include_str() {}
        const A: &str = include_str!("data/a.txt");
        const B: &[u8] = include_bytes!(r#"../../../site/models/chair.sbmesh"#);
        const C: &str = include_str!["nested/c.txt"];
        const D: &[u8] = include_bytes!{"../d.bin"};
        // Adjacent macros with no space between them verify exact cursor advance:
        const PAIR: (&str, &str) = (include_str!("e.txt"),include_str!("f.txt"));
    "####;
    let paths = extract_rust_include_paths(src);
    assert_eq!(
        paths,
        vec![
            "data/a.txt",
            "../../../site/models/chair.sbmesh",
            "nested/c.txt",
            "../d.bin",
            "e.txt",
            "f.txt",
        ]
    );
}

/// `extract_js_read_targets` captures local `new URL`, `readFileSync`,
/// `readFile`, and `path.join`/`path.resolve(__dirname, ...)` calls while
/// skipping remote URLs, comments, and quoted text.
#[test]
fn extract_js_read_targets_captures_local_reads_and_skips_remote_urls() {
    let src = r#"
        // new URL("../pkg/commented.wasm", import.meta.url)
        const doc = "readFileSync('../pkg/in-string.wasm')";
        const remote = new URL("https://example.com/demo");
        const dataUrl = new URL("data:text/plain,hello");
        const localUrl = new URL("../pkg/simbiguity_circuits_wasm.wasm", import.meta.url);
        const direct = fs.readFileSync('../demos/manifest.json', 'utf8');
        const asyncRead = await fs.readFile("../../README.md");
        const joined = path.join(__dirname, '../pkg/simbiguity_physics_wasm.wasm');
        const resolved = path.resolve(__dirname, "./local.json");
        const custom = myReadFileSync("../pkg/not_a_match.wasm");
    "#;
    let targets = extract_js_read_targets(src);
    assert_eq!(
        targets,
        vec![
            "../pkg/simbiguity_circuits_wasm.wasm",
            "../demos/manifest.json",
            "../../README.md",
            "../pkg/simbiguity_physics_wasm.wasm",
            "./local.json",
        ]
    );
}

/// `find_out_of_crate_includes` flags a stray `include_str!("../../../README.md")`
/// with the crate name and allowlist hint, while permitting in-crate includes
/// and explicitly allowlisted out-of-crate assets.
#[test]
fn find_out_of_crate_includes_flags_stray_readme_and_respects_allowlist() {
    let root = temp_repo_dir("rust-includes");
    write_file(
        &root.join("crates/alpha/Cargo.toml"),
        "[package]\nname = \"alpha\"\n",
    );
    write_file(
        &root.join("crates/alpha/src/lib.rs"),
        r#"
            const OK: &str = include_str!("../data/in_crate.txt");
            const ALLOWED: &[u8] = include_bytes!("../../../site/models/chair.sbmesh");
            const STRAY: &str = include_str!("../../../README.md");
        "#,
    );

    let allowlist = &[("alpha", "site/models/*.sbmesh", "demo asset")];
    let violations = find_out_of_crate_includes(&root, allowlist);
    let _ = fs::remove_dir_all(&root);

    assert_eq!(
        violations.len(),
        1,
        "expected 1 violation, got {violations:?}"
    );
    let msg = &violations[0];
    assert!(msg.contains("alpha"), "missing crate name: {msg}");
    assert!(msg.contains("README.md"), "missing stray target: {msg}");
    assert!(
        msg.contains("OUT_OF_CRATE_INCLUDES"),
        "missing allowlist hint: {msg}"
    );
}

/// `find_disallowed_node_test_reads` flags plain Node tests reading `site/pkg/`
/// or outside `site/`, while ignoring tests under `site/integration/` and
/// allowing reads of normal `site/` sources.
#[test]
fn find_disallowed_node_test_reads_flags_pkg_and_outside_site_but_skips_integration() {
    let root = temp_repo_dir("node-reads");
    write_file(
        &root.join("site/js/plain.test.js"),
        r#"
            const ok = fs.readFileSync(new URL("../demos/manifest.json", import.meta.url));
            const badWasm = fs.readFileSync(new URL("../pkg/foo.wasm", import.meta.url));
            const badOutside = fs.readFileSync(new URL("../../Cargo.toml", import.meta.url));
        "#,
    );
    write_file(
        &root.join("site/integration/wasm.test.js"),
        r#"
            const allowedWasm = fs.readFileSync(new URL("../pkg/foo.wasm", import.meta.url));
            const allowedFixture = fs.readFileSync(new URL("../../crates/x/golden.json", import.meta.url));
        "#,
    );

    let violations = find_disallowed_node_test_reads(&root);
    let _ = fs::remove_dir_all(&root);

    assert_eq!(
        violations.len(),
        2,
        "expected 2 violations, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("site/js/plain.test.js") && v.contains("site/pkg/foo.wasm")),
        "expected site/pkg violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("site/js/plain.test.js") && v.contains("Cargo.toml")),
        "expected outside-site violation, got {violations:?}"
    );
}
