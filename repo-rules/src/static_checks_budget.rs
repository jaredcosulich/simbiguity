//! Isolated temporary-fixture runner for verifying that
//! `scripts/check-budgets.sh` refuses over-budget WASM artifacts before commit.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FIXTURE_ID: AtomicUsize = AtomicUsize::new(0);

/// Temporary directory removed automatically when dropped, with a unique
/// per-process counter so parallel tests never collide.
pub(crate) struct TempFixtureDir(PathBuf);

impl TempFixtureDir {
    pub(crate) fn create(prefix: &str) -> Result<Self, String> {
        let id = NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("create temp dir: {e}"))?;
        Ok(Self(dir))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFixtureDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes an isolated budget file, minimal `build-site.sh` bridge list, and
/// dummy WASM artifact of `actual_bytes` bytes into `dir`.
fn write_over_budget_fixture(
    dir: &Path,
    bridge_crate: &str,
    artifact_name: &str,
    budget_bytes: usize,
    actual_bytes: usize,
) -> Result<(PathBuf, PathBuf), String> {
    let budget_path = dir.join("pkg-budget.txt");
    let build_script = dir.join("build-site.sh");
    let artifact_path = dir.join(artifact_name);

    fs::write(
        &budget_path,
        format!("# reason: scratch over-budget check\n{artifact_name} {budget_bytes}\n"),
    )
    .map_err(|e| format!("write budget fixture: {e}"))?;
    fs::write(
        &build_script,
        format!("#!/usr/bin/env sh\nbridges=\"{bridge_crate}\"\n"),
    )
    .map_err(|e| format!("write build-site fixture: {e}"))?;
    fs::write(&artifact_path, vec![0u8; actual_bytes])
        .map_err(|e| format!("write wasm fixture: {e}"))?;

    Ok((budget_path, build_script))
}

/// Classifies the output of `scripts/check-budgets.sh` into allowed (`Ok(false)`),
/// refused for exceeding budget (`Ok(true)`), or an unexpected failure (`Err`).
pub(crate) fn interpret_budget_output(
    output: &Output,
    artifact_name: &str,
) -> Result<bool, String> {
    if output.status.success() {
        return Ok(false);
    }
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if combined.contains(artifact_name) && combined.contains("exceeds budget") {
        Ok(true)
    } else {
        Err(format!(
            "scripts/check-budgets.sh failed unexpectedly: {combined}"
        ))
    }
}

/// Runs the repository's real `scripts/check-budgets.sh` gate (the check
/// invoked by `scripts/build-site.sh`) against an isolated fixture where
/// `artifact_name` has `actual_bytes` bytes against a `budget_bytes` limit.
///
/// Returns `Ok(true)` when the gate refuses the artifact (non-zero exit naming
/// `artifact_name` and `"exceeds budget"`), and `Ok(false)` when it allows it.
pub fn check_over_budget_refusal(
    root: &Path,
    bridge_crate: &str,
    artifact_name: &str,
    budget_bytes: usize,
    actual_bytes: usize,
) -> Result<bool, String> {
    let script_path = root.join("scripts/check-budgets.sh");
    let script_abs = fs::canonicalize(&script_path)
        .map_err(|e| format!("resolve {}: {e}", script_path.display()))?;
    let fixture_dir = TempFixtureDir::create("repo-rules-over-budget")?;
    let (budget_path, build_script) = write_over_budget_fixture(
        fixture_dir.path(),
        bridge_crate,
        artifact_name,
        budget_bytes,
        actual_bytes,
    )?;

    let output = Command::new("sh")
        .current_dir(fixture_dir.path())
        .arg(&script_abs)
        .arg(&budget_path)
        .arg(fixture_dir.path())
        .arg(&build_script)
        .output()
        .map_err(|e| format!("run scripts/check-budgets.sh: {e}"))?;

    interpret_budget_output(&output, artifact_name)
}
