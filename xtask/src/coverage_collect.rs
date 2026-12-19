//! Native LLVM source-based workspace coverage collection (`rustc -C
//! instrument-coverage`, `llvm-profdata`, and `llvm-cov export --format=lcov`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use repo_rules::json;

/// Locates `llvm-profdata` and `llvm-cov` inside the active `rustc` sysroot's
/// `llvm-tools` component directory.
pub(crate) fn find_llvm_tools() -> Result<(PathBuf, PathBuf), String> {
    let sysroot_out = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .map_err(|e| format!("failed to run `rustc --print sysroot`: {e}"))?;
    if !sysroot_out.status.success() {
        return Err(format!(
            "`rustc --print sysroot` failed: {}",
            String::from_utf8_lossy(&sysroot_out.stderr)
        ));
    }
    let sysroot = String::from_utf8_lossy(&sysroot_out.stdout)
        .trim()
        .to_string();

    let version_out = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|e| format!("failed to run `rustc -vV`: {e}"))?;
    if !version_out.status.success() {
        return Err(format!(
            "`rustc -vV` failed: {}",
            String::from_utf8_lossy(&version_out.stderr)
        ));
    }
    let host = String::from_utf8_lossy(&version_out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host:"))
        .map(str::trim)
        .ok_or("could not parse host triple from `rustc -vV`")?
        .to_string();

    let bin_dir = PathBuf::from(sysroot)
        .join("lib")
        .join("rustlib")
        .join(host)
        .join("bin");
    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };
    let profdata = bin_dir.join(format!("llvm-profdata{exe_suffix}"));
    let llvm_cov = bin_dir.join(format!("llvm-cov{exe_suffix}"));
    if !profdata.exists() || !llvm_cov.exists() {
        return Err(format!(
            "llvm-tools binaries missing in {} (install with `rustup component add llvm-tools-preview`)",
            bin_dir.display()
        ));
    }
    Ok((profdata, llvm_cov))
}

/// Extracts compiled test and binary executable paths from `cargo test
/// --no-run --message-format=json` stdout lines, skipping build scripts.
pub(crate) fn extract_test_executables(cargo_json_stdout: &str) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    for line in cargo_json_stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(doc) = json::parse(trimmed) else {
            continue;
        };
        if doc.get("reason").and_then(|v| v.as_str()) != Some("compiler-artifact") {
            continue;
        }
        let is_test = doc
            .get("profile")
            .and_then(|p| p.get("test"))
            .is_some_and(|v| matches!(v, json::Json::Bool(true)));
        let is_bin = doc
            .get("target")
            .and_then(|t| t.get("kind"))
            .map(json::Json::items)
            .is_some_and(|kinds| {
                kinds.iter().any(|k| k.as_str() == Some("bin"))
                    && !kinds.iter().any(|k| k.as_str() == Some("custom-build"))
            });
        if !is_test && !is_bin {
            continue;
        }
        if let Some(exe) = doc.get("executable").and_then(|v| v.as_str()) {
            if !exe.is_empty() {
                seen.insert(PathBuf::from(exe));
            }
        }
    }
    seen.into_iter().collect()
}

fn build_instrumented_tests(
    root: &Path,
    cargo: &str,
    cov_target_dir: &Path,
    profile_pattern: &Path,
) -> Result<Vec<PathBuf>, String> {
    let build_out = Command::new(cargo)
        .current_dir(root)
        .args(["test", "--workspace", "--no-run", "--message-format=json"])
        .env("CARGO_TARGET_DIR", cov_target_dir)
        .env("RUSTFLAGS", "-C instrument-coverage")
        .env("LLVM_PROFILE_FILE", profile_pattern)
        .env("CARGO_LLVM_COV", "1")
        .output()
        .map_err(|e| format!("failed to build instrumented workspace tests: {e}"))?;
    if !build_out.status.success() {
        return Err(format!(
            "instrumented workspace test build failed:\n{}",
            String::from_utf8_lossy(&build_out.stderr)
        ));
    }

    let executables: Vec<PathBuf> =
        extract_test_executables(&String::from_utf8_lossy(&build_out.stdout))
            .into_iter()
            .filter(|p| p.exists())
            .collect();
    if executables.is_empty() {
        return Err("no instrumented test executables found after cargo test --no-run".to_string());
    }
    Ok(executables)
}

fn run_instrumented_tests(
    root: &Path,
    cargo: &str,
    cov_target_dir: &Path,
    profile_pattern: &Path,
    refresh_pkgs: &[String],
    ignore_run_fail: bool,
) -> Result<(), String> {
    let mut cmd = Command::new(cargo);
    cmd.current_dir(root).arg("test");
    if refresh_pkgs.is_empty() {
        cmd.arg("--workspace");
    } else {
        for pkg in refresh_pkgs {
            cmd.arg("-p").arg(pkg);
        }
    }
    let test_status = cmd
        .arg("--no-fail-fast")
        .env("CARGO_TARGET_DIR", cov_target_dir)
        .env("RUSTFLAGS", "-C instrument-coverage")
        .env("LLVM_PROFILE_FILE", profile_pattern)
        .env("CARGO_LLVM_COV", "1")
        .status()
        .map_err(|e| format!("failed to run instrumented workspace tests: {e}"))?;
    if !test_status.success() {
        if ignore_run_fail {
            eprintln!(
                "coverage: warning: instrumented test suite exited with {test_status}; continuing because --ignore-run-fail was set"
            );
        } else {
            return Err(format!(
                "instrumented workspace test suite failed with status {test_status}"
            ));
        }
    }
    Ok(())
}

fn merge_profraw_files(
    profdata_bin: &Path,
    cov_dir: &Path,
    profraw_dir: &Path,
) -> Result<PathBuf, String> {
    let mut profraw_files = Vec::new();
    for entry in
        fs::read_dir(profraw_dir).map_err(|e| format!("reading {}: {e}", profraw_dir.display()))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) == Some("profraw") {
            profraw_files.push(path);
        }
    }
    profraw_files.sort();
    if profraw_files.is_empty() {
        return Err(format!(
            "no .profraw files produced under {}",
            profraw_dir.display()
        ));
    }

    let list_path = cov_dir.join("profraw-files.txt");
    let list_body = profraw_files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&list_path, format!("{list_body}\n"))
        .map_err(|e| format!("writing {}: {e}", list_path.display()))?;

    let profdata_path = cov_dir.join("simbiguity.profdata");
    let merge_out = Command::new(profdata_bin)
        .arg("merge")
        .arg("--sparse")
        .arg(format!("--input-files={}", list_path.display()))
        .arg("-o")
        .arg(&profdata_path)
        .output()
        .map_err(|e| format!("failed to run llvm-profdata: {e}"))?;
    if !merge_out.status.success() {
        return Err(format!(
            "llvm-profdata merge failed:\n{}",
            String::from_utf8_lossy(&merge_out.stderr)
        ));
    }
    Ok(profdata_path)
}

fn export_lcov(
    llvm_cov_bin: &Path,
    profdata_path: &Path,
    executables: &[PathBuf],
    lcov_out: &Path,
) -> Result<(), String> {
    let mut cov_cmd = Command::new(llvm_cov_bin);
    cov_cmd
        .arg("export")
        .arg("--format=lcov")
        .arg(format!("--instr-profile={}", profdata_path.display()))
        .arg("--ignore-filename-regex=(/\\.cargo/|/rustc/|/target/)")
        .arg(&executables[0]);
    for exe in &executables[1..] {
        cov_cmd.arg("--object").arg(exe);
    }
    let export_out = cov_cmd
        .output()
        .map_err(|e| format!("failed to run llvm-cov export: {e}"))?;
    if !export_out.status.success() {
        return Err(format!(
            "llvm-cov export failed:\n{}",
            String::from_utf8_lossy(&export_out.stderr)
        ));
    }
    fs::write(lcov_out, &export_out.stdout)
        .map_err(|e| format!("writing {}: {e}", lcov_out.display()))?;
    Ok(())
}

/// Collects fresh workspace line coverage into `lcov_out` using native
/// `-C instrument-coverage` + `llvm-profdata` + `llvm-cov export --format=lcov`.
///
/// When `export_only` is true, existing `.profraw` files under
/// `<lcov_out_dir>/profraw` are merged and exported without re-running the test
/// suite. When `ignore_run_fail` is true, non-zero test exit statuses (such as
/// wall-clock timing checks slowed by coverage instrumentation) log a warning
/// and still export the collected profile data.
pub(crate) fn collect_workspace_lcov(
    root: &Path,
    lcov_out: &Path,
    export_only: bool,
    refresh_pkgs: &[String],
    ignore_run_fail: bool,
) -> Result<(), String> {
    let (profdata_bin, llvm_cov_bin) = find_llvm_tools()?;
    let cov_dir = lcov_out
        .parent()
        .unwrap_or_else(|| Path::new("target/llvm-cov"));
    let profraw_dir = cov_dir.join("profraw");
    let cov_target_dir = root.join("target").join("llvm-cov-target");

    if !export_only && refresh_pkgs.is_empty() {
        if profraw_dir.exists() {
            fs::remove_dir_all(&profraw_dir)
                .map_err(|e| format!("cleaning {}: {e}", profraw_dir.display()))?;
        }
        fs::create_dir_all(&profraw_dir)
            .map_err(|e| format!("creating {}: {e}", profraw_dir.display()))?;
    } else {
        fs::create_dir_all(&profraw_dir)
            .map_err(|e| format!("creating {}: {e}", profraw_dir.display()))?;
    }

    let profile_pattern = profraw_dir.join("simbiguity-%p-%m.profraw");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());

    let executables = build_instrumented_tests(root, &cargo, &cov_target_dir, &profile_pattern)?;
    if !export_only {
        run_instrumented_tests(
            root,
            &cargo,
            &cov_target_dir,
            &profile_pattern,
            refresh_pkgs,
            ignore_run_fail,
        )?;
    }
    let profdata_path = merge_profraw_files(&profdata_bin, cov_dir, &profraw_dir)?;
    export_lcov(&llvm_cov_bin, &profdata_path, &executables, lcov_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `extract_test_executables` keeps test and binary artifacts, deduplicates
    /// and sorts them, and skips non-JSON lines, build scripts, and null paths.
    #[test]
    fn extract_test_executables_filters_artifacts_and_skips_build_scripts() {
        let stdout = r#"
not json at all
{"reason":"compiler-message","message":{}}
{"reason":"compiler-artifact","profile":{"test":true},"target":{"kind":["lib"]},"executable":"/tmp/test-b"}
{"reason":"compiler-artifact","profile":{"test":true},"target":{"kind":["test"]},"executable":"/tmp/test-a"}
{"reason":"compiler-artifact","profile":{"test":true},"target":{"kind":["test"]},"executable":"/tmp/test-a"}
{"reason":"compiler-artifact","profile":{"test":false},"target":{"kind":["bin"]},"executable":"/tmp/xtask-bin"}
{"reason":"compiler-artifact","profile":{"test":false},"target":{"kind":["custom-build"]},"executable":"/tmp/build-script"}
{"reason":"compiler-artifact","profile":{"test":true},"target":{"kind":["lib"]},"executable":null}
{"reason":"compiler-artifact","profile":{"test":true},"target":{"kind":["lib"]},"executable":""}
"#;
        let exes = extract_test_executables(stdout);
        assert_eq!(
            exes,
            vec![
                PathBuf::from("/tmp/test-a"),
                PathBuf::from("/tmp/test-b"),
                PathBuf::from("/tmp/xtask-bin"),
            ]
        );
    }

    /// `find_llvm_tools` locates existing `llvm-profdata` and `llvm-cov`
    /// binaries in the active rustc sysroot.
    #[test]
    fn find_llvm_tools_locates_sysroot_binaries() {
        let (profdata, llvm_cov) = find_llvm_tools().expect("llvm-tools installed");
        assert!(profdata.is_file(), "missing {}", profdata.display());
        assert!(llvm_cov.is_file(), "missing {}", llvm_cov.display());
    }

    #[cfg(unix)]
    fn write_stub_script(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }

    /// Collector phase helpers (`build_instrumented_tests`,
    /// `run_instrumented_tests`, `merge_profraw_files`, `export_lcov`, and
    /// `collect_workspace_lcov`) propagate tool failures, honor
    /// `--ignore-run-fail`, and wire arguments cleanly end-to-end.
    #[test]
    fn collector_phase_helpers_handle_success_and_error_paths() {
        let dir = std::env::temp_dir().join(format!("xtask-cov-phases-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let profraw_dir = dir.join("profraw");
        fs::create_dir_all(&profraw_dir).unwrap();

        let empty_err =
            merge_profraw_files(Path::new("/nonexistent"), &dir, &profraw_dir).unwrap_err();
        assert!(empty_err.contains("no .profraw files produced"));

        let bad_root_err =
            collect_workspace_lcov(&dir, &dir.join("lcov.info"), true, &[], false).unwrap_err();
        assert!(bad_root_err.contains("instrumented workspace test build failed"));

        #[cfg(unix)]
        {
            let dummy_exe = dir.join("fake-test-bin");
            fs::write(&dummy_exe, b"bin").unwrap();
            let cargo_ok = dir.join("fake-cargo-ok.sh");
            write_stub_script(
                &cargo_ok,
                &format!(
                    "printf '{{\"reason\":\"compiler-artifact\",\"profile\":{{\"test\":true}},\"target\":{{\"kind\":[\"test\"]}},\"executable\":\"{}\"}}\\n'",
                    dummy_exe.display()
                ),
            );
            let built = build_instrumented_tests(
                &dir,
                &cargo_ok.to_string_lossy(),
                &dir.join("target"),
                &profraw_dir.join("p.profraw"),
            )
            .expect("stub cargo succeeds");
            assert_eq!(built, vec![dummy_exe.clone()]);

            run_instrumented_tests(
                &dir,
                &cargo_ok.to_string_lossy(),
                &dir.join("target"),
                &profraw_dir.join("p.profraw"),
                &["repo-rules".to_string()],
                false,
            )
            .expect("stub cargo test run succeeds");

            let cargo_fail = dir.join("fake-cargo-fail.sh");
            write_stub_script(&cargo_fail, "exit 1");
            assert!(run_instrumented_tests(
                &dir,
                &cargo_fail.to_string_lossy(),
                &dir.join("target"),
                &profraw_dir.join("p.profraw"),
                &[],
                false,
            )
            .unwrap_err()
            .contains("failed with status"));
            run_instrumented_tests(
                &dir,
                &cargo_fail.to_string_lossy(),
                &dir.join("target"),
                &profraw_dir.join("p.profraw"),
                &[],
                true,
            )
            .expect("ignore_run_fail allows non-zero exit");

            fs::write(profraw_dir.join("a.profraw"), b"raw").unwrap();
            let profdata_stub = dir.join("fake-profdata.sh");
            write_stub_script(&profdata_stub, "exit 0");
            let merged = merge_profraw_files(&profdata_stub, &dir, &profraw_dir)
                .expect("stub profdata succeeds");
            assert_eq!(merged, dir.join("simbiguity.profdata"));

            let cov_stub = dir.join("fake-llvm-cov.sh");
            write_stub_script(
                &cov_stub,
                "printf 'SF:/workspace/xtask/src/main.rs\\nDA:1,1\\nend_of_record\\n'",
            );
            let lcov_out = dir.join("exported.info");
            export_lcov(
                &cov_stub,
                &merged,
                &[dummy_exe.clone(), dummy_exe],
                &lcov_out,
            )
            .expect("stub llvm-cov succeeds");
            assert!(fs::read_to_string(&lcov_out)
                .unwrap()
                .contains("SF:/workspace/xtask/src/main.rs"));

            let fail_stub = dir.join("fake-fail.sh");
            write_stub_script(&fail_stub, "echo boom >&2; exit 2");
            assert!(merge_profraw_files(&fail_stub, &dir, &profraw_dir)
                .unwrap_err()
                .contains("llvm-profdata merge failed"));
            assert!(
                export_lcov(&fail_stub, &merged, &[dir.join("x")], &lcov_out)
                    .unwrap_err()
                    .contains("llvm-cov export failed")
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
