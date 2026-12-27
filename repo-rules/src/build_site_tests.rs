use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

use super::*;
use crate::json;
use crate::render_budget_gate::build_site_matches_path;
use crate::repo_root;
use crate::static_checks::{self, TempFixtureDir};

fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[cfg(unix)]
struct BuildSiteWorkspace {
    dir: TempFixtureDir,
    bin_dir: PathBuf,
    cargo_log: PathBuf,
    real_cargo: PathBuf,
}

#[cfg(unix)]
impl BuildSiteWorkspace {
    fn create(tag: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempFixtureDir::create(tag).expect("create temp workspace");
        let root = dir.path();

        // Copy real scripts so tests exercise the actual shell + Python + AWK code.
        fs::create_dir_all(root.join("scripts")).unwrap();
        for name in [
            "build-site.sh",
            "build-site-cache.py",
            "check-budgets.sh",
            "check-budget-allowances.sh",
            "check-release-baseline.awk",
        ] {
            let src = repo_root().join("scripts").join(name);
            let dst = root.join("scripts").join(name);
            fs::copy(&src, &dst).unwrap();
            let perms = fs::metadata(&src).unwrap().permissions();
            fs::set_permissions(&dst, perms).unwrap();
        }

        // Real 4-member Cargo workspace: demo-a-wasm -> demo-core, demo-b-wasm independent, xtask.
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/demo-core\", \"crates/demo-a-wasm\", \"crates/demo-b-wasm\", \"xtask\"]\nresolver = \"2\"\n",
        )
        .unwrap();
        for (rel, content) in [
            (
                "crates/demo-core/Cargo.toml",
                "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("crates/demo-core/src/lib.rs", "pub fn factor() -> u32 { 1 }\n"),
            ("crates/demo-core/tests/unit.rs", "#[test]\nfn ok() {}\n"),
            (
                "crates/demo-a-wasm/Cargo.toml",
                "[package]\nname = \"demo-a-wasm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n[dependencies]\ndemo-core = { path = \"../demo-core\" }\n",
            ),
            (
                "crates/demo-a-wasm/src/lib.rs",
                "pub fn bridge_a() -> u32 { demo_core::factor() }\n",
            ),
            (
                "crates/demo-b-wasm/Cargo.toml",
                "[package]\nname = \"demo-b-wasm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n",
            ),
            ("crates/demo-b-wasm/src/lib.rs", "pub fn bridge_b() -> u32 { 2 }\n"),
            (
                "xtask/Cargo.toml",
                "[package]\nname = \"xtask\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("xtask/src/main.rs", "fn main() {}\n"),
        ] {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, content).unwrap();
        }

        fs::create_dir_all(root.join("site/pkg-budget")).unwrap();
        fs::write(
            root.join("site/pkg-budget/demo.txt"),
            "# reason: test fixture\ndemo_a_wasm.wasm 1000\ndemo_a_wasm.simd.wasm 1000\ndemo_b_wasm.wasm 1000\ndemo_b_wasm.simd.wasm 1000\n",
        )
        .unwrap();
        fs::write(root.join("site/bench-budget.txt"), "smoke 1000\n").unwrap();
        fs::write(root.join("site/realism-floor.txt"), "smoke flip 0.1\n").unwrap();

        let real_cargo = PathBuf::from(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
        let bin_dir = root.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let cargo_log = root.join("cargo.log");
        let write_wasm_py = bin_dir.join("write_wasm.py");
        fs::write(
            &write_wasm_py,
            r#"import hashlib, os, sys

out_path, crate, flags = sys.argv[1:4]
h = hashlib.sha256((crate + "|" + flags).encode()).hexdigest().encode("ascii")
for root_d, _, files in os.walk("crates"):
    for f in sorted(files):
        if f.endswith(".rs"):
            with open(os.path.join(root_d, f), "rb") as fh:
                h = hashlib.sha256(h + fh.read()).hexdigest().encode("ascii")
payload = b"\x03pad" + h[:885].ljust(885, b"\x00")
with open(out_path, "wb") as out:
    out.write(b"\x00asm\x01\x00\x00\x00\x00\xf9\x06" + payload)
"#,
        )
        .unwrap();

        let cargo_stub = bin_dir.join("cargo");
        let script = format!(
            "#!/usr/bin/env sh\n\
             set -eu\n\
             if [ \"${{1:-}}\" = \"metadata\" ]; then\n\
               exec \"{}\" \"$@\"\n\
             fi\n\
             printf '%s\\n' \"$*\" >> \"{}\"\n\
             case \"${{1:-}}\" in\n\
               rustc)\n\
                 crate=\"\"\n\
                 prev=\"\"\n\
                 for a in \"$@\"; do\n\
                   if [ \"$prev\" = \"-p\" ]; then crate=\"$a\"; break; fi\n\
                   prev=\"$a\"\n\
                 done\n\
                 stem=\"$(printf '%s' \"$crate\" | tr - _)\"\n\
                 out_dir=\"$CARGO_TARGET_DIR/wasm32-unknown-unknown/release\"\n\
                 mkdir -p \"$out_dir\"\n\
                 python3 \"{}\" \"$out_dir/${{stem}}.wasm\" \"$crate\" \"${{RUSTFLAGS:-}}\"\n\
                 ;;\n\
               run)\n\
                 case \"$*\" in\n\
                   *\"--out \"*)\n\
                     out_path=\"$*\"\n\
                     out_path=\"${{out_path#*--out }}\"\n\
                     out_path=\"${{out_path%% *}}\"\n\
                     mkdir -p \"$(dirname \"$out_path\")\"\n\
                     printf '[]\\n' > \"$out_path\"\n\
                     ;;\n\
                 esac\n\
                 ;;\n\
             esac\n",
            real_cargo.display(),
            cargo_log.display(),
            write_wasm_py.display(),
        );
        fs::write(&cargo_stub, script).unwrap();
        let mut perms = fs::metadata(&cargo_stub).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&cargo_stub, perms).unwrap();

        Self {
            dir,
            bin_dir,
            cargo_log,
            real_cargo,
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn clear_log(&self) {
        let _ = fs::remove_file(&self.cargo_log);
    }

    fn log_lines(&self) -> Vec<String> {
        fs::read_to_string(&self.cargo_log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn run_build_site(&self, args: &[&str], ci_env: Option<&str>) -> Output {
        let existing_path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![self.bin_dir.clone()];
        paths.extend(std::env::split_paths(&existing_path));
        let joined = std::env::join_paths(paths).unwrap();

        let mut cmd = Command::new("sh");
        cmd.current_dir(self.path())
            .env("PATH", joined)
            .env("CARGO", &self.real_cargo)
            .env("CARGO_HOME", self.path().join(".cargo-home"))
            .env_remove("CI")
            .env_remove("CARGO_TARGET_DIR")
            .arg(self.path().join("scripts/build-site.sh"))
            .args(args);
        if let Some(ci) = ci_env {
            cmd.env("CI", ci);
        }
        cmd.output().expect("run scripts/build-site.sh")
    }
}

/// Warm incremental `sh scripts/build-site.sh` finishes in <= 10s with zero
/// `cargo rustc` or `xtask` invocations when no inputs changed, pinning the
/// `build_site_warm_noop_s` target acceptance value.
#[cfg(unix)]
#[test]
fn build_site_warm_noop_s() {
    let ws = BuildSiteWorkspace::create("repo-rules-build-site-warm");

    let cold = ws.run_build_site(&[], None);
    assert!(
        cold.status.success(),
        "cold build-site.sh should succeed: {}",
        combined_output(&cold)
    );
    let cold_log = ws.log_lines();
    assert!(
        cold_log.iter().any(|l| l.contains("demo-a-wasm"))
            && cold_log.iter().any(|l| l.contains("demo-b-wasm")),
        "cold build must compile both bridges: {cold_log:?}"
    );
    assert!(
        cold_log.iter().any(|l| l.contains("check-realism")),
        "cold build must run xtask check-realism: {cold_log:?}"
    );

    ws.clear_log();
    let start = Instant::now();
    let warm = ws.run_build_site(&[], None);
    let elapsed_s = start.elapsed().as_secs_f64();
    let warm_out = combined_output(&warm);
    assert!(
        warm.status.success(),
        "warm build-site.sh should succeed: {warm_out}"
    );
    assert!(
        warm_out.contains("up to date; skipping cargo rustc"),
        "warm run should skip cargo rustc: {warm_out}"
    );
    assert!(
        ws.log_lines().is_empty(),
        "warm no-op should invoke neither cargo rustc nor xtask, got: {:?}",
        ws.log_lines()
    );
    eprintln!("build_site_warm_noop_s={elapsed_s:.3}s (target <= 10.0s)");
    assert!(
        elapsed_s <= 10.0,
        "build_site_warm_noop_s exceeded 10s target: {elapsed_s:.3}s"
    );
}

/// Preview warm-start `sh scripts/build-site.sh --if-missing` (and `--ensure`)
/// returns in <= 2s with zero `cargo` calls when `site/pkg/` is populated, and
/// rebuilds only the missing bridge when an artifact is deleted, pinning the
/// `build_site_if_missing_warm_s` advisory acceptance value.
#[cfg(unix)]
#[test]
fn build_site_if_missing_warm_s() {
    let ws = BuildSiteWorkspace::create("repo-rules-build-site-if-missing");
    let cold = ws.run_build_site(&[], None);
    assert!(
        cold.status.success(),
        "cold build failed: {}",
        combined_output(&cold)
    );

    ws.clear_log();
    let start = Instant::now();
    let fast = ws.run_build_site(&["--if-missing"], None);
    let elapsed_s = start.elapsed().as_secs_f64();
    let fast_out = combined_output(&fast);
    assert!(fast.status.success(), "--if-missing failed: {fast_out}");
    assert!(
        fast_out.contains("skipping build (--if-missing)"),
        "expected warm skip message, got: {fast_out}"
    );
    assert!(
        ws.log_lines().is_empty(),
        "--if-missing warm path must not invoke cargo: {:?}",
        ws.log_lines()
    );
    eprintln!("build_site_if_missing_warm_s={elapsed_s:.3}s (advisory <= 2.0s)");
    assert!(
        elapsed_s <= 2.0,
        "build_site_if_missing_warm_s exceeded 2s advisory limit: {elapsed_s:.3}s"
    );

    // `--ensure` alias behaves identically.
    let ensure_out = ws.run_build_site(&["--ensure"], None);
    assert!(ensure_out.status.success());
    assert!(ws.log_lines().is_empty());

    // Deleting one artifact triggers a targeted rebuild of only that bridge.
    let missing_simd = ws.path().join("site/pkg/demo_b_wasm.simd.wasm");
    fs::remove_file(&missing_simd).unwrap();
    ws.clear_log();
    let repair = ws.run_build_site(&["--if-missing"], None);
    assert!(
        repair.status.success(),
        "--if-missing repair failed: {}",
        combined_output(&repair)
    );
    assert!(missing_simd.is_file(), "deleted artifact must be rebuilt");
    let repair_log = ws.log_lines();
    assert!(
        repair_log.iter().any(|l| l.contains("demo-b-wasm")),
        "missing demo-b-wasm artifact must rebuild demo-b-wasm: {repair_log:?}"
    );
    assert!(
        !repair_log.iter().any(|l| l.contains("demo-a-wasm")),
        "healthy demo-a-wasm bridge must be skipped: {repair_log:?}"
    );
}

/// Editing a shared dependency crate invalidates only dependent bridges, edits
/// under `tests/` trigger zero rebuilds, and mutating a shipped `.wasm` file
/// without touching source invalidates only that bridge.
#[cfg(unix)]
#[test]
fn build_site_transitive_invalidation_tests_ignored_and_corruption_detected() {
    let ws = BuildSiteWorkspace::create("repo-rules-build-site-invalidation");
    assert!(ws.run_build_site(&[], None).status.success());

    // 1. Editing `tests/` must trigger zero bridge rebuilds.
    ws.clear_log();
    fs::write(
        ws.path().join("crates/demo-core/tests/unit.rs"),
        "#[test]\nfn ok() { assert_eq!(1, 1); }\n",
    )
    .unwrap();
    let test_only = ws.run_build_site(&[], None);
    assert!(
        test_only.status.success(),
        "{}",
        combined_output(&test_only)
    );
    assert!(
        ws.log_lines().is_empty(),
        "edits inside tests/ must not trigger cargo rustc: {:?}",
        ws.log_lines()
    );

    // 2. Editing `demo-core/src/lib.rs` must rebuild `demo-a-wasm` only, skipping `demo-b-wasm`.
    ws.clear_log();
    fs::write(
        ws.path().join("crates/demo-core/src/lib.rs"),
        "pub fn factor() -> u32 { 2 }\n",
    )
    .unwrap();
    let dep_edit = ws.run_build_site(&[], None);
    assert!(dep_edit.status.success(), "{}", combined_output(&dep_edit));
    let dep_log = ws.log_lines();
    assert_eq!(
        dep_log.iter().filter(|l| l.contains("demo-a-wasm")).count(),
        2,
        "demo-a-wasm must rebuild both scalar and SIMD variants: {dep_log:?}"
    );
    assert!(
        !dep_log.iter().any(|l| l.contains("demo-b-wasm")),
        "independent demo-b-wasm must stay cached: {dep_log:?}"
    );

    // 3. Corrupting `site/pkg/demo_b_wasm.wasm` invalidates `demo-b-wasm` only.
    ws.clear_log();
    let b_wasm = ws.path().join("site/pkg/demo_b_wasm.wasm");
    let mut corrupted = fs::read(&b_wasm).unwrap();
    corrupted[20] ^= 0xff;
    fs::write(&b_wasm, corrupted).unwrap();
    let corrupt_run = ws.run_build_site(&[], None);
    assert!(
        corrupt_run.status.success(),
        "{}",
        combined_output(&corrupt_run)
    );
    let corrupt_log = ws.log_lines();
    assert!(
        corrupt_log.iter().any(|l| l.contains("demo-b-wasm")),
        "corrupted demo_b_wasm.wasm must trigger demo-b-wasm rebuild: {corrupt_log:?}"
    );
    assert!(
        !corrupt_log.iter().any(|l| l.contains("demo-a-wasm")),
        "uncorrupted demo-a-wasm must remain skipped: {corrupt_log:?}"
    );
}

/// `--force` bypasses both bridge and `xtask` caches, while `CI=true` forces
/// `xtask` bench/realism execution even when stamps match.
#[cfg(unix)]
#[test]
fn build_site_force_and_ci_bypass_caches() {
    let ws = BuildSiteWorkspace::create("repo-rules-build-site-force-ci");
    assert!(ws.run_build_site(&[], None).status.success());

    ws.clear_log();
    let forced = ws.run_build_site(&["--force"], None);
    assert!(forced.status.success(), "{}", combined_output(&forced));
    let force_log = ws.log_lines();
    assert!(
        force_log.iter().any(|l| l.contains("demo-a-wasm"))
            && force_log.iter().any(|l| l.contains("demo-b-wasm"))
            && force_log.iter().any(|l| l.contains("check-bench"))
            && force_log.iter().any(|l| l.contains("check-realism")),
        "--force must rebuild every bridge and re-run xtask checks: {force_log:?}"
    );

    ws.clear_log();
    let ci_run = ws.run_build_site(&[], Some("true"));
    assert!(ci_run.status.success(), "{}", combined_output(&ci_run));
    let ci_log = ws.log_lines();
    assert!(
        !ci_log.iter().any(|l| l.starts_with("rustc ")),
        "warm CI run still skips unchanged cargo rustc: {ci_log:?}"
    );
    assert!(
        ci_log.iter().any(|l| l.contains("check-bench"))
            && ci_log.iter().any(|l| l.contains("check-realism")),
        "CI=true must force xtask bench and realism checks: {ci_log:?}"
    );
}

/// `scripts/check-budgets.sh` honors opt-in bench/realism cache stamps,
/// invalidates bench when `site/status/bench.json` is missing, invalidates on
/// hash change, and bypasses stamps when `CHECK_BUDGETS_FORCE=1`.
#[cfg(unix)]
#[test]
fn check_budgets_cache_stamps_hit_miss_and_force() {
    let ws = BuildSiteWorkspace::create("repo-rules-check-budgets-stamps");
    assert!(ws.run_build_site(&[], None).status.success());

    let cache_dir = ws.path().join("stamp-cache");
    let run_budget = |bench_h: &str, realism_h: &str, force: &str| {
        let existing_path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![ws.bin_dir.clone()];
        paths.extend(std::env::split_paths(&existing_path));
        let joined = std::env::join_paths(paths).unwrap();
        let out = Command::new("sh")
            .current_dir(ws.path())
            .env("PATH", joined)
            .env("CHECK_BUDGETS_CACHE_DIR", &cache_dir)
            .env("CHECK_BUDGETS_BENCH_HASH", bench_h)
            .env("CHECK_BUDGETS_REALISM_HASH", realism_h)
            .env("CHECK_BUDGETS_FORCE", force)
            .arg(ws.path().join("scripts/check-budgets.sh"))
            .arg("site/pkg-budget")
            .arg("site/pkg")
            .output()
            .expect("run check-budgets.sh");
        assert!(out.status.success(), "{}", combined_output(&out));
    };

    // Cold stamps invoke bench, check-bench, and check-realism.
    ws.clear_log();
    run_budget("hash-b1", "hash-r1", "0");
    assert_eq!(
        ws.log_lines().len(),
        3,
        "cold stamps must run all 3 xtask commands"
    );

    // Matching stamps with existing bench.json skip all xtask commands.
    ws.clear_log();
    run_budget("hash-b1", "hash-r1", "0");
    assert!(ws.log_lines().is_empty(), "matching stamps must skip xtask");

    // Deleting site/status/bench.json re-runs bench + check-bench only.
    fs::remove_file(ws.path().join("site/status/bench.json")).unwrap();
    ws.clear_log();
    run_budget("hash-b1", "hash-r1", "0");
    let missing_out_log = ws.log_lines();
    assert!(missing_out_log.iter().any(|l| l.contains("check-bench")));
    assert!(!missing_out_log.iter().any(|l| l.contains("check-realism")));

    // Changing realism hash re-runs check-realism only.
    ws.clear_log();
    run_budget("hash-b1", "hash-r2", "0");
    let realism_miss = ws.log_lines();
    assert!(!realism_miss.iter().any(|l| l.contains("check-bench")));
    assert!(realism_miss.iter().any(|l| l.contains("check-realism")));

    // CHECK_BUDGETS_FORCE=1 bypasses both stamps.
    ws.clear_log();
    run_budget("hash-b1", "hash-r2", "1");
    assert_eq!(
        ws.log_lines().len(),
        3,
        "CHECK_BUDGETS_FORCE=1 must run all 3 xtask commands"
    );
}

/// No `*-wasm` bridge crate or transitive runtime/build dependency in the real
/// workspace is excluded by `.codeyam/editor.json`'s `build-site` static check,
/// while non-WASM crates and test/example/bench subtrees are skipped.
#[test]
fn real_build_site_exclusions_preserve_all_wasm_dependencies() {
    let root = repo_root();
    let editor_json = static_checks::load_editor_json(&root).expect(".codeyam/editor.json parses");

    let violations = excluded_wasm_dependency_violations(&root, &editor_json)
        .expect("workspace dependency graph check should run");
    assert!(
        violations.is_empty(),
        "build-site excludePatterns must never exclude a *-wasm transitive dependency: {violations:?}"
    );

    for excluded in [
        "xtask/src/main.rs",
        "repo-rules/src/lib.rs",
        "crates/simbiguity-reference/src/lib.rs",
        "crates/simbiguity/src/lib.rs",
        "crates/simbiguity-render/tests/flagship.rs",
        "crates/simbiguity-render/examples/demo.rs",
        "crates/simbiguity-render/benches/perf.rs",
    ] {
        assert_eq!(
            build_site_matches_path(&editor_json, excluded),
            Ok(false),
            "non-WASM or test/example/bench path must not trigger build-site: {excluded}"
        );
    }

    for included in [
        "crates/simbiguity-render/src/pbr.rs",
        "crates/simbiguity-wind/src/lib.rs",
        "scripts/build-site.sh",
        "scripts/build-site-cache.py",
        "scripts/check-budgets.sh",
        "scripts/check-budget-allowances.sh",
        "scripts/check-release-baseline.awk",
    ] {
        assert_eq!(
            build_site_matches_path(&editor_json, included),
            Ok(true),
            "WASM source or build/budget helper must trigger build-site: {included}"
        );
    }
}

/// The real `.codeyam/editor.json` `apps[0]` (`site`) start command warm-starts
/// via `scripts/build-site.sh --if-missing`, and `apps_site_start_command` /
/// `site_start_uses_if_missing` handle valid, cold, and malformed configs.
#[test]
fn site_app_start_command_uses_warm_if_missing_guard() {
    let editor_json =
        static_checks::load_editor_json(&repo_root()).expect(".codeyam/editor.json parses");
    assert_eq!(site_start_uses_if_missing(&editor_json), Ok(true));

    let warm_ensure = json::parse(
        r#"{"apps":[{"name":"site","startCommand":"sh ../scripts/build-site.sh --ensure && python3 -m http.server 4781"}]}"#,
    )
    .unwrap();
    assert_eq!(site_start_uses_if_missing(&warm_ensure), Ok(true));

    let cold = json::parse(
        r#"{"apps":[{"name":"site","startCommand":"sh ../scripts/build-site.sh && python3 -m http.server 4781"}]}"#,
    )
    .unwrap();
    assert_eq!(site_start_uses_if_missing(&cold), Ok(false));

    let missing_apps = json::parse("{}").unwrap();
    assert!(apps_site_start_command(&missing_apps).is_err());

    let missing_site = json::parse(r#"{"apps":[{"name":"other","startCommand":"true"}]}"#).unwrap();
    assert!(apps_site_start_command(&missing_site).is_err());
}

/// `runtime_workspace_deps`, `transitive_wasm_dependencies`, and
/// `excluded_wasm_dependency_violations` follow normal/build deps while ignoring
/// dev-deps and flagging any excluded crate reachable from a `*-wasm` bridge.
#[test]
fn runtime_workspace_deps_and_exclusion_detector_unit_cases() {
    let manifest = r#"
[package]
name = "demo-wasm"

[dependencies]
demo-core = { path = "../demo-core" }
external = "1.0"

[build-dependencies]
demo-build = { path = "../demo-build" }

[target.'cfg(target_arch = "wasm32")'.dependencies]
demo-wasm-dep = { path = "../demo-wasm-dep" }

[dev-dependencies]
demo-reference = { path = "../demo-reference" }
"#;
    assert_eq!(
        runtime_workspace_deps(manifest),
        vec!["demo-core", "demo-build", "demo-wasm-dep"]
    );

    let fixture = TempFixtureDir::create("repo-rules-wasm-dep-graph").unwrap();
    for (dir, content) in [
        (
            "crates/demo-a-wasm",
            "[package]\nname = \"demo-a-wasm\"\n[dependencies]\ndemo-hidden = { path = \"../demo-hidden\" }\n[dev-dependencies]\ndemo-dev-only = { path = \"../demo-dev-only\" }\n",
        ),
        ("crates/demo-hidden", "[package]\nname = \"demo-hidden\"\n"),
        ("crates/demo-dev-only", "[package]\nname = \"demo-dev-only\"\n"),
    ] {
        let p = fixture.path().join(dir);
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("Cargo.toml"), content).unwrap();
    }

    assert_eq!(
        transitive_wasm_dependencies(fixture.path()),
        Ok(vec!["demo-a-wasm".to_string(), "demo-hidden".to_string()])
    );

    let required_json: Vec<String> = static_checks::REQUIRED_BUILD_SITE_INPUTS
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect();
    let inputs = required_json.join(",");
    let bad_cfg = json::parse(&format!(
        r#"{{"staticChecks":[{{"name":"build-site","command":"sh scripts/build-site.sh","inputs":[{inputs}],"filePatterns":[{inputs}],"excludePatterns":["crates/demo-hidden/**"]}}]}}"#
    ))
    .unwrap();
    assert_eq!(
        excluded_wasm_dependency_violations(fixture.path(), &bad_cfg),
        Ok(vec!["demo-hidden".to_string()])
    );
}

/// Extracted `scripts/build-site-cache.py` compiles cleanly under Python 3 and
/// `scripts/check-release-baseline.awk` parses cleanly under POSIX `awk`.
#[test]
fn extracted_build_site_cache_and_baseline_awk_parse_cleanly() {
    let root = repo_root();
    let pycache_tmp = TempFixtureDir::create("repo-rules-pycache").unwrap();
    let py_out = Command::new("python3")
        .env("PYTHONPYCACHEPREFIX", pycache_tmp.path())
        .args(["-m", "py_compile"])
        .arg(root.join("scripts/build-site-cache.py"))
        .output()
        .expect("python3 -m py_compile should run");
    assert!(
        py_out.status.success(),
        "scripts/build-site-cache.py syntax error: {}",
        combined_output(&py_out)
    );

    let awk_out = Command::new("awk")
        .arg("-f")
        .arg(root.join("scripts/check-release-baseline.awk"))
        .arg("/dev/null")
        .output()
        .expect("awk should parse scripts/check-release-baseline.awk");
    // Empty input exits 1 with "No baseline entries found", proving AWK parsed without syntax errors.
    let awk_text = combined_output(&awk_out);
    assert!(
        awk_text.contains("No baseline entries found"),
        "expected clean AWK parse with empty-baseline diagnostic, got: {awk_text}"
    );
}

/// Required acceptance test `every_demo_marks_ready`: verifies that zero demos
/// under `site/demos/` lack a reachable ready signal (`markReadyAfterFirstFrame`
/// or `dataset.ready = "true"`), and unit-tests synthetic demos both missing and
/// reaching the ready helper via relative ES imports.
#[test]
fn every_demo_marks_ready() {
    let missing =
        demos_missing_ready_signal(&repo_root()).expect("scan site/demos for ready signals");
    assert_eq!(
        missing.len(),
        0,
        "demos whose entry script never reaches the ready signal: {missing:?}"
    );

    let fixture = TempFixtureDir::create("repo-rules-ready-signal").unwrap();
    let root = fixture.path();

    // Shared ready helper module.
    fs::create_dir_all(root.join("site/js")).unwrap();
    fs::write(
        root.join("site/js/frame-pacer.js"),
        "export function markReadyAfterFirstFrame() { document.body.dataset.ready = \"true\"; }\n",
    )
    .unwrap();

    // Demo 1: reaches markReadyAfterFirstFrame via relative import.
    let ok_dir = root.join("site/demos/ok-demo");
    fs::create_dir_all(&ok_dir).unwrap();
    fs::write(
        ok_dir.join("index.html"),
        "<!doctype html><script type=\"module\" src=\"demo.js\"></script>\n",
    )
    .unwrap();
    fs::write(
        ok_dir.join("demo.js"),
        "import { markReadyAfterFirstFrame } from \"../../js/frame-pacer.js\";\nmarkReadyAfterFirstFrame();\n",
    )
    .unwrap();

    // Demo 2: sets dataset.ready directly in a transitive local module.
    let direct_dir = root.join("site/demos/direct-demo");
    fs::create_dir_all(&direct_dir).unwrap();
    fs::write(
        direct_dir.join("index.html"),
        "<!doctype html><script type='module' src='./entry.js'></script>\n",
    )
    .unwrap();
    fs::write(direct_dir.join("entry.js"), "import './boot.js';\n").unwrap();
    fs::write(
        direct_dir.join("boot.js"),
        "document.body.dataset.ready = 'true';\n",
    )
    .unwrap();

    // Demo 3: never signals ready.
    let broken_dir = root.join("site/demos/broken-demo");
    fs::create_dir_all(&broken_dir).unwrap();
    fs::write(
        broken_dir.join("index.html"),
        "<!doctype html><script type=\"module\" src=\"app.js\"></script>\n",
    )
    .unwrap();
    fs::write(
        broken_dir.join("app.js"),
        "console.log('no ready signal');\n",
    )
    .unwrap();

    assert_eq!(
        demos_missing_ready_signal(root),
        Ok(vec!["broken-demo".to_string()])
    );
}
