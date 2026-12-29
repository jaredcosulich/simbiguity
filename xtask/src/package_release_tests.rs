//! End-to-end tests for `scripts/package-release.sh`.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::paths::repo_root;

static FIXTURE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// RAII temporary directory that cleans itself up when dropped.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = FIXTURE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp fixture directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Checks whether an executable named `program` exists on `PATH`.
fn command_on_path(program: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if is_executable(&candidate) {
            return true;
        }
        #[cfg(windows)]
        {
            if is_executable(&dir.join(format!("{program}.exe"))) {
                return true;
            }
        }
    }
    false
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Writes `contents` to `path`, creating parent directories as needed.
fn write_file(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create fixture parent dir");
    }
    fs::write(path, contents).expect("write fixture file");
}

/// Builds a minimal repository-shaped fixture containing a copy of
/// `scripts/package-release.sh` plus sample WASM, JS, docs, example, and ABI
/// version files (including `*.test.js` files under both `js/` and `examples/`).
fn build_release_fixture(script_src: &Path) -> TempDir {
    let dir = TempDir::new("simbiguity-package-release");
    let root = dir.path();

    let script_dst = root.join("scripts/package-release.sh");
    fs::create_dir_all(script_dst.parent().unwrap()).expect("create scripts dir");
    fs::copy(script_src, &script_dst).expect("copy package-release.sh into fixture");

    write_file(
        &root.join("site/pkg/simbiguity_physics_wasm.wasm"),
        b"\0asm\x01\0\0\0",
    );
    write_file(
        &root.join("site/js/physics-bridge.js"),
        b"export const ok = true;\n",
    );
    write_file(
        &root.join("site/js/physics-bridge.test.js"),
        b"import test from 'node:test';\n",
    );
    write_file(&root.join("site/docs/browser-api.md"), b"# Browser API\n");
    write_file(
        &root.join("site/examples/box-drop/index.html"),
        b"<!doctype html>\n",
    );
    write_file(
        &root.join("site/examples/box-drop/main.js"),
        b"import { ok } from '../../js/physics-bridge.js';\nconsole.log(ok);\n",
    );
    write_file(
        &root.join("site/examples/box-drop/draw-frame.test.js"),
        b"import test from 'node:test';\n",
    );
    write_file(
        &root.join("site/examples/box-drop/nested/helper.test.js"),
        b"import test from 'node:test';\n",
    );
    write_file(
        &root.join("api/browser-abi/physics.txt"),
        b"abi_version = 3\n",
    );

    dir
}

/// Ensures `sh` and a `zip` implementation are available.
///
/// Returns `None` if the host lacks `sh` or both `zip` and `python3` (so tests
/// skip cleanly on Windows CI). When `zip` is absent on Unix but `python3` is
/// present, installs a tiny test-only `zip` shim inside `fixture_root/.test-bin`
/// and returns `Some(Some(prepended_path))`.
fn prepare_zip_env(fixture_root: &Path) -> Option<Option<OsString>> {
    if !command_on_path("sh") {
        eprintln!("skipping package-release test: `sh` is not on PATH");
        return None;
    }
    if command_on_path("zip") {
        return Some(None);
    }
    #[cfg(unix)]
    if command_on_path("python3") {
        use std::os::unix::fs::PermissionsExt;

        let bin_dir = fixture_root.join(".test-bin");
        fs::create_dir_all(&bin_dir).expect("create test bin dir");
        let shim = bin_dir.join("zip");
        write_file(
            &shim,
            b"#!/usr/bin/env sh\nset -eu\nwhile [ \"$#\" -gt 0 ]; do\n  case \"$1\" in\n    -*) shift ;;\n    *) break ;;\n  esac\ndone\nexec python3 -m zipfile -c \"$@\"\n",
        );
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))
            .expect("mark zip shim executable");

        let mut paths = vec![bin_dir];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        let joined = std::env::join_paths(paths).expect("join PATH with zip shim");
        return Some(Some(joined));
    }

    eprintln!("skipping package-release test: neither `zip` nor `python3` is on PATH");
    None
}

/// Runs `sh scripts/package-release.sh <args...>` inside `fixture_root`.
fn run_package_script(
    fixture_root: &Path,
    args: &[&str],
    path_override: Option<&OsStr>,
) -> std::process::Output {
    let mut cmd = Command::new("sh");
    cmd.arg("scripts/package-release.sh")
        .args(args)
        .current_dir(fixture_root);
    if let Some(path) = path_override {
        cmd.env("PATH", path);
    }
    cmd.output().expect("spawn sh scripts/package-release.sh")
}

/// Runs `scripts/package-release.sh <tag>` and returns the created zip path.
fn run_package_release(fixture_root: &Path, tag: &str, path_override: Option<&OsStr>) -> PathBuf {
    let output = run_package_script(fixture_root, &[tag], path_override);
    assert!(
        output.status.success(),
        "package-release.sh failed (status {:?})\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let zip_path = fixture_root
        .join("dist")
        .join(format!("simbiguity-browser-{tag}.zip"));
    assert!(zip_path.is_file(), "expected zip at {}", zip_path.display());
    zip_path
}

/// Normalizes newline-delimited archive entry names, dropping blank lines and
/// directory-only entries ending in `/`.
fn parse_zip_listing(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|line| line.trim().replace('\\', "/"))
        .filter(|line| !line.is_empty() && !line.ends_with('/'))
        .collect()
}

/// Parses `zip -sf` output, stripping its `Archive contains:` header and
/// `Total ...` trailer lines.
fn parse_zip_sf_listing(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|line| line.trim().replace('\\', "/"))
        .filter(|line| {
            !line.is_empty()
                && !line.ends_with('/')
                && line != "Archive contains:"
                && !line.starts_with("Total ")
        })
        .collect()
}

/// Lists all file entries stored in `zip_path`.
fn list_zip_entries(zip_path: &Path) -> Vec<String> {
    if command_on_path("unzip") {
        let out = Command::new("unzip")
            .arg("-Z1")
            .arg(zip_path)
            .output()
            .expect("spawn unzip -Z1");
        assert!(
            out.status.success(),
            "unzip -Z1 failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return parse_zip_listing(&String::from_utf8_lossy(&out.stdout));
    }
    if command_on_path("python3") {
        let out = Command::new("python3")
            .args([
                "-c",
                "import sys, zipfile; print('\\n'.join(zipfile.ZipFile(sys.argv[1]).namelist()))",
            ])
            .arg(zip_path)
            .output()
            .expect("spawn python3 zipfile listing");
        assert!(
            out.status.success(),
            "python3 zipfile listing failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return parse_zip_listing(&String::from_utf8_lossy(&out.stdout));
    }
    if command_on_path("zip") {
        let out = Command::new("zip")
            .arg("-sf")
            .arg(zip_path)
            .output()
            .expect("spawn zip -sf");
        assert!(
            out.status.success(),
            "zip -sf failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return parse_zip_sf_listing(&String::from_utf8_lossy(&out.stdout));
    }
    panic!("no zip listing tool (unzip, python3, or zip) available on PATH");
}

/// The packaged browser-API zip must not ship any `*.test.js`: they import
/// `node:test`, which an outside program loading the example cannot use.
#[test]
fn release_zip_has_no_test_files() {
    let script_src = repo_root().join("scripts/package-release.sh");
    let fixture = build_release_fixture(&script_src);
    let Some(path_override) = prepare_zip_env(fixture.path()) else {
        return;
    };

    let zip_path = run_package_release(fixture.path(), "test-tag", path_override.as_deref());
    let listing = list_zip_entries(&zip_path);

    for expected in [
        "simbiguity-browser-test-tag/examples/box-drop/main.js",
        "simbiguity-browser-test-tag/examples/box-drop/index.html",
        "simbiguity-browser-test-tag/js/physics-bridge.js",
        "simbiguity-browser-test-tag/docs/browser-api.md",
        "simbiguity-browser-test-tag/pkg/simbiguity_physics_wasm.wasm",
        "simbiguity-browser-test-tag/browser-api-versions.json",
    ] {
        assert!(
            listing.iter().any(|p| p == expected),
            "expected `{expected}` in release zip; got: {listing:?}"
        );
    }

    let tests: Vec<_> = listing.iter().filter(|p| p.ends_with(".test.js")).collect();
    assert!(tests.is_empty(), "test files in the release zip: {tests:?}");

    assert!(
        fixture
            .path()
            .join("dist/browser-api-versions.json")
            .is_file(),
        "standalone dist/browser-api-versions.json should be emitted beside the zip"
    );
    assert!(
        fixture
            .path()
            .join("dist/simbiguity_physics_wasm.wasm")
            .is_file(),
        "standalone dist/*.wasm should be emitted beside the zip"
    );
    assert!(
        !fixture
            .path()
            .join("dist/simbiguity-browser-test-tag")
            .exists(),
        "staged directory should be removed after zipping"
    );
}

/// `package-release.sh` writes `browser-api-versions.json` from every
/// `api/browser-abi/*.txt` record in deterministic sorted order.
#[test]
fn release_script_emits_browser_api_versions_json_for_multiple_engines() {
    let script_src = repo_root().join("scripts/package-release.sh");
    let fixture = build_release_fixture(&script_src);
    write_file(
        &fixture.path().join("api/browser-abi/audio.txt"),
        b"abi_version = 7\n",
    );
    let Some(path_override) = prepare_zip_env(fixture.path()) else {
        return;
    };

    let _zip = run_package_release(fixture.path(), "v1.2.3", path_override.as_deref());
    let json = fs::read_to_string(fixture.path().join("dist/browser-api-versions.json"))
        .expect("read dist/browser-api-versions.json");
    let audio_pos = json
        .find("\"engine\": \"audio\"")
        .expect("audio engine present");
    let physics_pos = json
        .find("\"engine\": \"physics\"")
        .expect("physics engine present");
    assert!(
        audio_pos < physics_pos,
        "engines should be emitted in sorted order: {json}"
    );
    assert!(json.contains("\"wasm\": \"simbiguity_audio_wasm.wasm\""));
    assert!(json.contains("\"abiVersion\": 7"));
    assert!(json.contains("\"abiVersion\": 3"));
}

/// `package-release.sh` refuses a missing release tag and rejects non-numeric
/// `abi_version` entries so broken metadata cannot ship silently.
#[test]
fn release_script_rejects_missing_tag_and_invalid_abi_version() {
    let script_src = repo_root().join("scripts/package-release.sh");
    let fixture = build_release_fixture(&script_src);
    let Some(path_override) = prepare_zip_env(fixture.path()) else {
        return;
    };

    let no_tag = run_package_script(fixture.path(), &[], path_override.as_deref());
    assert!(
        !no_tag.status.success(),
        "running without a tag must fail non-zero"
    );

    write_file(
        &fixture.path().join("api/browser-abi/physics.txt"),
        b"abi_version = not-a-number\n",
    );
    let bad_abi = run_package_script(fixture.path(), &["v0.0.1"], path_override.as_deref());
    assert!(
        !bad_abi.status.success(),
        "non-numeric abi_version must fail non-zero"
    );
    let stderr = String::from_utf8_lossy(&bad_abi.stderr);
    assert!(
        stderr.contains("invalid abi_version"),
        "expected diagnostic on stderr, got: {stderr}"
    );
}

/// `parse_zip_listing` and `parse_zip_sf_listing` normalize path separators
/// and discard empty lines, directory entries, and `zip -sf` framing lines.
#[test]
fn zip_listing_parsers_filter_directories_and_framing() {
    let raw = "\nsimbiguity-browser-v1/\nsimbiguity-browser-v1\\js\\a.js\nsimbiguity-browser-v1/examples/box-drop/main.js\n";
    assert_eq!(
        parse_zip_listing(raw),
        vec![
            "simbiguity-browser-v1/js/a.js",
            "simbiguity-browser-v1/examples/box-drop/main.js",
        ]
    );

    let sf = "Archive contains:\n  simbiguity-browser-v1/\n  simbiguity-browser-v1/docs/browser-api.md\nTotal 2 entries (42 bytes)\n";
    assert_eq!(
        parse_zip_sf_listing(sf),
        vec!["simbiguity-browser-v1/docs/browser-api.md"]
    );
}
