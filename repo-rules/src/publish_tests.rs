//! Tests for crates.io publish rules, manifest metadata validation,
//! topological publish ordering, package whitelists, and generated crate READMEs.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bridge_exports::discover_bridges;
use crate::layers::{layer_of, may_depend, Layer, LAYER_TABLE};
use crate::publish::{
    crate_readme_diffs, extract_lead_paragraph, forbidden_packaged_files, is_publishable,
    is_valid_category, is_valid_keyword, load_workspace_packages, matches_include,
    metadata_violations, package_files, package_size_bytes, parse_manifest, publish_order,
    render_crate_readme, short_version, workspace_publish_order, workspace_repository,
    workspace_version, write_crate_readmes, PackageFacts, PathDep, PublishError, MAX_PACKAGE_BYTES,
};
use crate::repo_root;

fn healthy_publishable(name: &str, deps: &[(&str, Option<&str>)]) -> PackageFacts {
    PackageFacts {
        name: name.to_string(),
        dir: PathBuf::from(format!("crates/{name}")),
        layer: layer_of(name),
        publish: None,
        description: Some("Deterministic simulation crate.".to_string()),
        has_license: true,
        has_repository: true,
        readme: Some("README.md".to_string()),
        keywords: vec!["simulation".to_string(), "physics".to_string()],
        categories: vec!["simulation".to_string(), "no-std".to_string()],
        has_docs_rs_metadata: true,
        has_std_feature: true,
        path_deps: deps
            .iter()
            .map(|(n, v)| PathDep {
                name: (*n).to_string(),
                version: v.map(str::to_string),
            })
            .collect(),
        include: Some(vec![
            "src/**".to_string(),
            "Cargo.toml".to_string(),
            "README.md".to_string(),
        ]),
        packaged_files: Vec::new(),
    }
}

fn scratch_dir(label: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("repo-rules-publish-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn expected_layer_table_count(target: Layer) -> usize {
    LAYER_TABLE
        .iter()
        .filter(|(_, layer)| *layer == target)
        .count()
}

/// Every publishable layer sums to the exact publishable crate count in the
/// real workspace, derived directly from `LAYER_TABLE` and `layer_of`.
#[test]
fn publishable_crate_count_matches_the_layers() {
    let (_version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let publishable: Vec<&PackageFacts> = packages
        .iter()
        .filter(|p| is_publishable(&p.name))
        .collect();
    assert!(
        publishable.len() >= 55,
        "expected at least 55 publishable crates, got {}",
        publishable.len()
    );

    let count_layer = |target: Layer| {
        publishable
            .iter()
            .filter(|p| p.layer == Some(target))
            .count()
    };
    let expected_engines = expected_layer_table_count(Layer::Engine);
    assert!(expected_engines >= 39);
    assert_eq!(count_layer(Layer::Umbrella), 1);
    assert_eq!(count_layer(Layer::Foundation), 5);
    assert_eq!(count_layer(Layer::Runtime), 1);
    assert_eq!(count_layer(Layer::Engine), expected_engines);
    assert_eq!(count_layer(Layer::Presentation), 6);
    assert_eq!(count_layer(Layer::View), 3);
    assert_eq!(
        publishable.len(),
        1 + 5 + 1 + expected_engines + 6 + 3,
        "publishable count must equal the sum of all publishable layers"
    );
}

/// Every `-wasm` bridge plus `repo-rules` and `xtask` is non-publishable and
/// explicitly carries `publish = false`.
#[test]
fn bridges_and_tools_are_never_published() {
    let root = repo_root();
    let (_version, packages) = load_workspace_packages(&root).expect("load workspace");
    let bridge_count = discover_bridges(&root).expect("discover bridges").len();
    let non_publishable: Vec<&PackageFacts> = packages
        .iter()
        .filter(|p| !is_publishable(&p.name))
        .collect();
    assert_eq!(
        non_publishable.len(),
        bridge_count + 2,
        "expected {bridge_count} bridges + repo-rules + xtask"
    );
    assert!(non_publishable.len() >= 46);
    for pkg in &non_publishable {
        assert_eq!(
            pkg.publish,
            Some(false),
            "{} must explicitly set publish = false",
            pkg.name
        );
    }
}

/// Every publishable crate in the real repository carries the metadata
/// crates.io and docs.rs require (description, license, repository, readme,
/// 1..=5 valid keywords, valid categories, docs.rs metadata, and an `include`
/// whitelist), with zero violations.
#[test]
fn every_publishable_crate_has_required_metadata() {
    let (version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let violations = metadata_violations(&packages, &version);
    assert_eq!(
        violations.len(),
        0,
        "publish metadata violations:\n  {}",
        violations.join("\n  ")
    );
}

/// Every workspace path dependency in `[dependencies]` or `[build-dependencies]`
/// of a publishable crate specifies the exact workspace version, and missing or
/// mismatched versions are caught naming the crate and dependency.
#[test]
fn publishable_path_dependencies_carry_the_workspace_version() {
    let (version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let mut bad = Vec::new();
    for pkg in packages.iter().filter(|p| is_publishable(&p.name)) {
        for dep in &pkg.path_deps {
            if dep.name != pkg.name && dep.version.as_deref() != Some(version.as_str()) {
                bad.push(format!("{} -> {} ({:?})", pkg.name, dep.name, dep.version));
            }
        }
    }
    assert!(bad.is_empty(), "unversioned/mismatched path deps: {bad:?}");

    // Fixture: missing version and mismatched version are both reported.
    let math = healthy_publishable("simbiguity-math", &[]);
    let missing = healthy_publishable("simbiguity-core", &[("simbiguity-math", None)]);
    let wrong = healthy_publishable("simbiguity-plot", &[("simbiguity-math", Some("0.1.0"))]);
    let found = metadata_violations(&[math, missing, wrong], "0.3.0");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("simbiguity-core") && found[0].contains("missing `version"));
    assert!(found[1].contains("simbiguity-plot") && found[1].contains("expected `0.3.0`"));
}

/// No publishable crate depends on an unpublishable crate, and re-adding
/// `publish = false` to an engine (such as `simbiguity-ciphers`) fails naming
/// both the engine and the umbrella that depends on it.
#[test]
fn publishable_crates_depend_only_on_publishable_crates() {
    let (version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let violations = metadata_violations(&packages, &version);
    let unpub_deps: Vec<&String> = violations
        .iter()
        .filter(|v| v.contains("depends on unpublishable"))
        .collect();
    assert_eq!(
        unpub_deps.len(),
        0,
        "unpublishable dependency violations: {unpub_deps:?}"
    );

    // Fixture: re-adding `publish = false` to `simbiguity-ciphers` breaks `simbiguity`.
    let mut ciphers = healthy_publishable("simbiguity-ciphers", &[]);
    ciphers.publish = Some(false);
    let umbrella = healthy_publishable("simbiguity", &[("simbiguity-ciphers", Some("0.3.0"))]);
    let found = metadata_violations(&[ciphers, umbrella], "0.3.0");
    assert!(
        found
            .iter()
            .any(|v| v.contains("simbiguity: depends on unpublishable crate `simbiguity-ciphers`")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|v| v.contains("simbiguity-ciphers: publishable crate must not set")),
        "{found:?}"
    );
}

/// A hand-computed diamond graph (`b->a`, `c->a`, `d->b`, `d->c`) sorts to
/// `[a, b, c, d]` with alphabetical name tie-breaking between `b` and `c`.
#[test]
fn publish_order_of_a_diamond_is_a_then_b_c_then_d() {
    let edges = vec![
        ("d".to_string(), vec!["c".to_string(), "b".to_string()]),
        ("c".to_string(), vec!["a".to_string()]),
        ("b".to_string(), vec!["a".to_string()]),
        ("a".to_string(), vec![]),
    ];
    let order = publish_order(&edges).expect("acyclic diamond");
    assert_eq!(order.len(), 4);
    assert_eq!(order, vec!["a", "b", "c", "d"]);
}

/// A dependency cycle (`x->y`, `y->x`) returns `PublishError::Cycle` naming
/// both cyclic crates in sorted order.
#[test]
fn publish_order_reports_a_cycle_by_name() {
    let edges = vec![
        ("x".to_string(), vec!["y".to_string()]),
        ("y".to_string(), vec!["x".to_string()]),
        ("base".to_string(), vec![]),
    ];
    let errors: Vec<PublishError> = publish_order(&edges).err().into_iter().collect();
    assert_eq!(errors.len(), 1);
    let err = &errors[0];
    assert_eq!(
        err,
        &PublishError::Cycle {
            crates: vec!["x".to_string(), "y".to_string()]
        }
    );
    if let PublishError::Cycle { crates } = err {
        assert_eq!(crates.len(), 2);
    }
    assert!(err.to_string().contains("x, y"), "{err}");
}

/// In the real workspace's computed publish order, every dependency `b` of a
/// publishable crate `a` appears strictly earlier (`index(b) < index(a)`).
#[test]
fn real_publish_order_puts_every_dependency_first() {
    let (_version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let publishable_count = packages.iter().filter(|p| is_publishable(&p.name)).count();
    let order = workspace_publish_order(&packages).expect("workspace graph is acyclic");
    assert_eq!(order.len(), publishable_count);
    assert!(order.len() >= 55);

    let index: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, name)| (name.as_str(), i))
        .collect();

    let mut violations = Vec::new();
    for pkg in packages.iter().filter(|p| is_publishable(&p.name)) {
        let pkg_idx = index[pkg.name.as_str()];
        for dep in &pkg.path_deps {
            if dep.name == pkg.name {
                continue;
            }
            let dep_idx = index[dep.name.as_str()];
            if dep_idx >= pkg_idx {
                violations.push(format!(
                    "{} (#{pkg_idx}) appears before dependency {} (#{dep_idx})",
                    pkg.name, dep.name
                ));
            }
        }
    }
    assert_eq!(violations.len(), 0, "order violations: {violations:?}");
}

/// The real publish order starts with `simbiguity-math` (no workspace
/// dependencies, alphabetically first), places `simbiguity-anim` second by
/// name tie-break, and finishes last with the `simbiguity` umbrella crate.
#[test]
fn real_publish_order_starts_with_math_and_ends_with_the_umbrella() {
    let (_version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let publishable_count = packages.iter().filter(|p| is_publishable(&p.name)).count();
    let order = workspace_publish_order(&packages).expect("workspace graph is acyclic");
    assert_eq!(order.len(), publishable_count);
    assert!(order.len() >= 55);
    assert_eq!(order[0], "simbiguity-math");
    assert_eq!(order[1], "simbiguity-anim");
    assert_eq!(order.last().map(String::as_str), Some("simbiguity"));
}

/// Every publishable crate's `include` whitelist ships zero forbidden files
/// (`tests/`, `site/`, `capabilities/`, `benches/`, or calibration/timing
/// fixtures).
#[test]
fn packages_ship_only_whitelisted_files() {
    let (_version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let mut violations = Vec::new();
    for pkg in packages.iter().filter(|p| is_publishable(&p.name)) {
        assert!(
            !pkg.packaged_files.is_empty(),
            "{}: expected packaged files from include whitelist",
            pkg.name
        );
        let forbidden = forbidden_packaged_files(&pkg.packaged_files);
        for path in forbidden {
            violations.push(format!("{}: {}", pkg.name, path.display()));
        }
    }
    assert_eq!(
        violations.len(),
        0,
        "forbidden files matched by include: {violations:?}"
    );
}

/// Every publishable crate's uncompressed packaged file set stays within the
/// 4 MiB ceiling (`MAX_PACKAGE_BYTES`), keeping well below crates.io's 10 MB
/// upload cap.
#[test]
fn largest_package_stays_small() {
    let (_version, packages) = load_workspace_packages(&repo_root()).expect("load workspace");
    let mut oversized = Vec::new();
    let mut max_bytes = 0u64;
    for pkg in packages.iter().filter(|p| is_publishable(&p.name)) {
        let bytes = package_size_bytes(&pkg.packaged_files);
        max_bytes = max_bytes.max(bytes);
        if bytes > MAX_PACKAGE_BYTES {
            oversized.push(format!("{}: {} bytes", pkg.name, bytes));
        }
    }
    let max_mib = max_bytes as f64 / (1024.0 * 1024.0);
    assert!(
        max_mib <= 4.0,
        "largest package is {max_mib:.2} MiB, exceeds 4 MiB target"
    );
    assert_eq!(
        oversized.len(),
        0,
        "packages exceed {} bytes: {oversized:?}",
        MAX_PACKAGE_BYTES
    );
}

/// The `simbiguity` umbrella exposes all three View crates behind explicit
/// `dep:` features (`circuits-view`, `physics-view`, `circuits-puzzle`) and
/// re-exports each module in `src/lib.rs`.
#[test]
fn umbrella_reaches_every_view_crate() {
    let root = repo_root();
    let manifest = fs::read_to_string(root.join("crates/simbiguity/Cargo.toml"))
        .expect("read umbrella manifest");
    let lib_rs = fs::read_to_string(root.join("crates/simbiguity/src/lib.rs"))
        .expect("read umbrella lib.rs");

    let mut matched = 0usize;
    for (feature, dep, module) in [
        (
            "circuits-view",
            "dep:simbiguity-circuits-view",
            "circuits_view",
        ),
        (
            "physics-view",
            "dep:simbiguity-physics-view",
            "physics_view",
        ),
        (
            "circuits-puzzle",
            "dep:simbiguity-circuits-puzzle",
            "circuits_puzzle",
        ),
    ] {
        assert!(
            manifest.contains(&format!("{feature} = [")) && manifest.contains(dep),
            "umbrella Cargo.toml missing feature `{feature}` / `{dep}`"
        );
        assert!(
            lib_rs.contains(&format!("as {module};")),
            "umbrella src/lib.rs missing re-export `{module}`"
        );
        matched += 1;
    }
    assert_eq!(matched, 3);
}

/// Every publishable crate's `crates/<name>/README.md` matches the output of
/// `cargo run -p xtask -- crate-readmes`, with zero missing or stale READMEs.
#[test]
fn crate_readmes_are_current() {
    let root = repo_root();
    let (_version, packages) = load_workspace_packages(&root).expect("load workspace");
    let publishable_count = packages.iter().filter(|p| is_publishable(&p.name)).count();
    assert!(publishable_count >= 55);
    let diffs = crate_readme_diffs(&root).expect("check crate READMEs");
    assert_eq!(
        diffs.len(),
        0,
        "stale crate READMEs (run `cargo run -p xtask -- crate-readmes`):\n  {}",
        diffs.join("\n  ")
    );
}

/// CI's `package` job and the tag-driven `release.yml` `crates` job both wire
/// the workspace packaging verification (`xtask -- publish --dry-run`), and
/// `release.yml` gates publishing behind `cargo test -p repo-rules publish`
/// and `CARGO_REGISTRY_TOKEN`.
#[test]
fn cargo_package_workspace_verifies() {
    let root = repo_root();
    let (version, packages) = load_workspace_packages(&root).expect("load workspace");
    let publishable_count = packages.iter().filter(|p| is_publishable(&p.name)).count();
    let order = workspace_publish_order(&packages).expect("workspace publish order");
    assert_eq!(order.len(), publishable_count);
    assert!(order.len() >= 55);
    let mut failures: Vec<String> = metadata_violations(&packages, &version);

    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read ci.yml");
    let release =
        fs::read_to_string(root.join(".github/workflows/release.yml")).expect("read release.yml");

    if !ci.contains("package:") {
        failures.push("ci.yml missing package job".into());
    }
    if !ci.contains("cargo run -p xtask -- publish --dry-run") {
        failures.push("ci.yml package job must verify all publishable packages".into());
    }
    if !release.contains("crates:") {
        failures.push("release.yml missing crates job".into());
    }
    if !release.contains("cargo test -p repo-rules publish") {
        failures.push("release.yml must run repo-rules publish checks".into());
    }
    if !release.contains("cargo run -p xtask -- publish --dry-run") {
        failures.push("release.yml must verify all publishable packages".into());
    }
    if !(release.contains("CARGO_REGISTRY_TOKEN")
        && release.contains("cargo run -p xtask -- publish"))
    {
        failures.push("release.yml must publish crates using CARGO_REGISTRY_TOKEN".into());
    }
    assert_eq!(
        failures.len(),
        0,
        "workflow packaging verification failures: {failures:?}"
    );
}

/// The `native` release job cross-builds C libraries on four runners, and two
/// details decide whether it works anywhere but Linux. `rust-toolchain.toml`
/// pins the compiler, so the cross target must be added to *that* toolchain
/// (`rustup target add` inside the repo), not to `stable`. Without it the
/// x86_64 macOS build fails with "can't find crate for `core`". Windows git
/// checks text out with CRLF line endings, which makes every generated C
/// header look out of date, so the job turns that conversion off before
/// checkout. Finally, the job can be re-run for an existing tag by hand
/// (`workflow_dispatch`), so a fix can rebuild a release's missing archives.
#[test]
fn release_native_job_targets_the_pinned_toolchain_with_lf_checkouts() {
    let root = repo_root();
    let release =
        fs::read_to_string(root.join(".github/workflows/release.yml")).expect("read release.yml");
    let native = release
        .split("\n  native:\n")
        .nth(1)
        .expect("release.yml has a native job");
    let mut failures = Vec::new();
    if !native.contains("rustup target add ${{ matrix.target }}") {
        failures.push("native job must add the matrix target to the pinned toolchain");
    }
    if native.contains("dtolnay/rust-toolchain") {
        failures.push("native job must not install a second (stable) toolchain");
    }
    let autocrlf = native.find("git config --global core.autocrlf false");
    let checkout = native.find("actions/checkout");
    if !matches!((autocrlf, checkout), (Some(a), Some(c)) if a < c) {
        failures.push("native job must disable core.autocrlf before checkout");
    }
    if !release.contains("workflow_dispatch:") {
        failures.push("release.yml must allow re-running native builds for a tag");
    }
    assert!(failures.is_empty(), "native release job: {failures:?}");
}

/// Shared layer rules classify bridges, views, engines, and tools consistently
/// and allow the umbrella crate to depend on the View layer.
#[test]
fn layers_classify_crates_and_allow_umbrella_to_view() {
    assert_eq!(layer_of("simbiguity"), Some(Layer::Umbrella));
    assert_eq!(layer_of("simbiguity-math"), Some(Layer::Foundation));
    assert_eq!(layer_of("simbiguity-physics-view"), Some(Layer::View));
    assert_eq!(layer_of("simbiguity-circuits-puzzle"), Some(Layer::View));
    assert_eq!(layer_of("simbiguity-physics-wasm"), Some(Layer::Bridge));
    assert_eq!(layer_of("xtask"), None);
    assert_eq!(layer_of("repo-rules"), None);

    assert!(may_depend(Layer::Umbrella, Layer::View));
    assert!(!may_depend(Layer::Umbrella, Layer::Bridge));
    assert!(!may_depend(Layer::Engine, Layer::View));
    assert!(is_publishable("simbiguity-physics-view"));
    assert!(!is_publishable("simbiguity-physics-wasm"));
    assert!(!is_publishable("xtask"));
}

/// Keyword and category validators enforce crates.io length, ASCII character,
/// and category slug rules across valid and invalid inputs.
#[test]
fn keyword_and_category_validators_enforce_crates_io_limits() {
    assert!(is_valid_keyword("simulation"));
    assert!(is_valid_keyword("no-std"));
    assert!(is_valid_keyword("c_20"));
    assert!(is_valid_keyword("12345678901234567890")); // 20 chars
    assert!(!is_valid_keyword(""));
    assert!(!is_valid_keyword("subsurface-scattering")); // 21 chars
    assert!(!is_valid_keyword("-leading-hyphen"));
    assert!(!is_valid_keyword("has space"));
    assert!(!is_valid_keyword("café"));

    assert!(is_valid_category("simulation"));
    assert!(is_valid_category("multimedia::audio"));
    assert!(is_valid_category("no-std"));
    assert!(!is_valid_category("not-a-crates-io-slug"));
    assert!(!is_valid_category(""));
}

/// Manifest helpers read `[workspace.package]` fields, multiline arrays,
/// inline path dependency tables, comments, and return an error when `[package]
/// name` is missing.
#[test]
fn manifest_parser_reads_workspace_and_package_fields() {
    let root_toml = r#"
[workspace.package]
version = "0.4.2" # trailing comment
repository = "https://github.com/example/sim"
"#;
    assert_eq!(workspace_version(root_toml).as_deref(), Some("0.4.2"));
    assert_eq!(
        workspace_repository(root_toml).as_deref(),
        Some("https://github.com/example/sim")
    );
    assert_eq!(workspace_version("[package]\nversion = \"1.0.0\"\n"), None);

    let crate_toml = r#"
[package]
name = "simbiguity-physics"
description = "Particles and \"springs\""
license.workspace = true
repository.workspace = true
readme = "README.md"
keywords = [
    "physics",
    "simulation",
]
categories = ["simulation", "no-std"]
include = ["src/**", "Cargo.toml", "README.md"]

[features]
std = []

[dependencies]
simbiguity-math = { path = "../simbiguity-math", version = "0.4.2", default-features = false }

[dev-dependencies]
simbiguity-render = { path = "../simbiguity-render" }

[package.metadata.docs.rs]
features = ["std"]
"#;
    let facts = parse_manifest(Path::new("crates/simbiguity-physics"), crate_toml)
        .expect("parse valid manifest");
    assert_eq!(facts.name, "simbiguity-physics");
    assert_eq!(facts.layer, Some(Layer::Engine));
    assert_eq!(
        facts.description.as_deref(),
        Some("Particles and \"springs\"")
    );
    assert!(facts.has_license && facts.has_repository && facts.has_docs_rs_metadata);
    assert!(facts.has_std_feature);
    assert_eq!(facts.keywords, vec!["physics", "simulation"]);
    assert_eq!(facts.categories, vec!["simulation", "no-std"]);
    assert_eq!(
        facts.path_deps,
        vec![PathDep {
            name: "simbiguity-math".to_string(),
            version: Some("0.4.2".to_string()),
        }]
    );

    let missing_name = parse_manifest(Path::new("crates/broken"), "[package]\nversion = \"0.1\"\n");
    assert!(missing_name.is_err());
}

/// `metadata_violations` reports missing metadata fields, excess or invalid
/// keywords/categories, forbidden `include` patterns, and bridges missing
/// `publish = false`.
#[test]
fn metadata_violations_catches_missing_fields_and_unpublishable_bridges() {
    let broken_engine = PackageFacts {
        name: "simbiguity-waves".to_string(),
        dir: PathBuf::from("crates/simbiguity-waves"),
        layer: Some(Layer::Engine),
        publish: None,
        description: None,
        has_license: false,
        has_repository: false,
        readme: None,
        keywords: vec![
            "a".into(),
            "b".into(),
            "c".into(),
            "d".into(),
            "e".into(),
            "way-too-long-keyword-x".into(),
        ],
        categories: vec!["bogus-slug".into()],
        has_docs_rs_metadata: false,
        has_std_feature: false,
        path_deps: Vec::new(),
        include: Some(vec!["src/**".into(), "tests/**".into()]),
        packaged_files: Vec::new(),
    };
    let unflagged_bridge = PackageFacts {
        name: "simbiguity-waves-wasm".to_string(),
        dir: PathBuf::from("crates/simbiguity-waves-wasm"),
        layer: Some(Layer::Bridge),
        publish: None,
        ..PackageFacts::default()
    };

    let found = metadata_violations(&[broken_engine, unflagged_bridge], "0.3.0");
    assert!(found.iter().any(|v| v.contains("missing `description`")));
    assert!(found.iter().any(|v| v.contains("missing `license`")));
    assert!(found.iter().any(|v| v.contains("missing `repository`")));
    assert!(found.iter().any(|v| v.contains("readme = \"README.md\"")));
    assert!(found.iter().any(|v| v.contains("too many `keywords`")));
    assert!(found
        .iter()
        .any(|v| v.contains("invalid crates.io keyword")));
    assert!(found
        .iter()
        .any(|v| v.contains("unknown crates.io category")));
    assert!(found.iter().any(|v| v.contains("metadata.docs.rs")));
    assert!(found.iter().any(|v| v.contains("ships non-library files")));
    assert!(found.iter().any(|v| {
        v.contains("simbiguity-waves-wasm: non-publishable crate must set `publish = false`")
    }));
}

/// Package file matching supports literal paths, recursive `/**` subtrees, and
/// single-directory `*` wildcards, calculates total bytes, and flags forbidden
/// non-library files.
#[test]
fn package_file_scanner_enforces_include_whitelist_and_forbidden_paths() {
    let patterns = vec![
        "src/**".to_string(),
        "Cargo.toml".to_string(),
        "*.md".to_string(),
    ];
    assert!(matches_include("src/lib.rs", &patterns));
    assert!(matches_include("src/nested/mod.rs", &patterns));
    assert!(matches_include("Cargo.toml", &patterns));
    assert!(matches_include("README.md", &patterns));
    assert!(!matches_include("nested/README.md", &patterns));
    assert!(!matches_include("tests/integration.rs", &patterns));

    let dir = scratch_dir("files");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(dir.join("Cargo.toml"), "abc").unwrap();
    fs::write(dir.join("src/lib.rs"), "12345").unwrap();
    fs::write(dir.join("tests/unit.rs"), "should-not-ship").unwrap();

    let files = package_files(&dir, &patterns).expect("scan crate dir");
    assert_eq!(files.len(), 2);
    assert_eq!(package_size_bytes(&files), 8);
    assert!(forbidden_packaged_files(&files).is_empty());

    let with_bad = vec![
        (PathBuf::from("src/lib.rs"), 10),
        (PathBuf::from("tests/a.rs"), 20),
        (PathBuf::from("calibration.toml"), 30),
    ];
    let bad = forbidden_packaged_files(&with_bad);
    assert_eq!(
        bad,
        vec![
            PathBuf::from("tests/a.rs"),
            PathBuf::from("calibration.toml")
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

/// README helpers extract the first `//!` prose paragraph, shorten semver to
/// `MAJOR.MINOR`, render distinct snippets for the umbrella vs. leaf crates,
/// and round-trip cleanly through `write_crate_readmes` and `crate_readme_diffs`.
#[test]
fn crate_readme_renderer_and_writer_round_trip() {
    let lib_rs =
        "//! # Heading\n//!\n//! First line\n//! second line.\n//!\n//! Another paragraph.\n";
    assert_eq!(
        extract_lead_paragraph(lib_rs).as_deref(),
        Some("First line second line.")
    );
    assert_eq!(extract_lead_paragraph("#![no_std]\n"), None);

    assert_eq!(short_version("0.3.0"), "0.3");
    assert_eq!(short_version("1.12.5"), "1.12");
    assert_eq!(short_version("dev"), "dev");

    let umbrella_md = render_crate_readme(
        "simbiguity",
        "Umbrella crate.",
        "0.3.0",
        "//! An open source simulation engine.\n",
        "https://example.com/repo",
    );
    assert!(umbrella_md.contains("default-features = false"));
    assert!(!umbrella_md.contains("An open source simulation engine"));

    let leaf_md = render_crate_readme(
        "simbiguity-math",
        "Math types.",
        "0.3.0",
        "//! Vectors and matrices.\n",
        "https://example.com/repo",
    );
    assert!(leaf_md.contains("simbiguity-math = \"0.3\""));
    assert!(leaf_md.contains("Vectors and matrices."));
    assert!(leaf_md.contains("https://docs.rs/simbiguity-math"));

    // Scratch workspace round-trip: missing -> write (1) -> 0 diffs -> idempotent write (0).
    let dir = scratch_dir("readmes");
    fs::create_dir_all(dir.join("crates/simbiguity-math/src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.3.0\"\nrepository = \"https://example.com/repo\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/simbiguity-math/Cargo.toml"),
        "[package]\nname = \"simbiguity-math\"\ndescription = \"Math types.\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/simbiguity-math/src/lib.rs"),
        "//! Deterministic vectors.\n",
    )
    .unwrap();

    let missing = crate_readme_diffs(&dir).expect("diffs before write");
    assert_eq!(missing, vec!["crates/simbiguity-math/README.md is missing"]);

    assert_eq!(write_crate_readmes(&dir).expect("write readmes"), 1);
    assert!(crate_readme_diffs(&dir)
        .expect("diffs after write")
        .is_empty());
    assert_eq!(write_crate_readmes(&dir).expect("idempotent write"), 0);

    // Mutate README to verify staleness detection.
    fs::write(dir.join("crates/simbiguity-math/README.md"), "stale").unwrap();
    let stale = crate_readme_diffs(&dir).expect("diffs when stale");
    assert_eq!(
        stale,
        vec!["crates/simbiguity-math/README.md is out of date"]
    );
    let _ = fs::remove_dir_all(&dir);
}
