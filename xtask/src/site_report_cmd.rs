//! `xtask site-report`: runs workspace tests, scans test descriptions and
//! capabilities, evaluates realism + validation reports, and writes
//! `site/status/report.json`.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use repo_rules::{capabilities, crate_dirs, dependencies, test_descriptions, validation_store};

use crate::paths::repo_root;
use crate::report::{self, Build, CrateInput};
use crate::{libtest_output, realism, realism_ground_truth};

pub(crate) fn site_report(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let mut out = root.join("site/status/report.json");
    let mut reuse_logs = false;
    let mut gpu_realism = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).ok_or("--out needs a path")?);
            }
            "--reuse-logs" => reuse_logs = true,
            "--gpu" => gpu_realism = true,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    // Check every `proves`, `breaks`, and `watch` entry upfront: it takes
    // milliseconds, where running every crate's tests takes minutes.
    check_manifest_links(&root)?;

    let log_dir = root.join("target/xtask");
    fs::create_dir_all(&log_dir).map_err(|e| format!("creating {}: {e}", log_dir.display()))?;

    let mut inputs = Vec::new();
    for crate_dir in crate_dirs(&root)? {
        let manifest =
            fs::read_to_string(crate_dir.join("Cargo.toml")).map_err(|e| e.to_string())?;
        let name = manifest_value(&manifest, "name")
            .ok_or_else(|| format!("{} has no name", crate_dir.display()))?;
        let description = manifest_value(&manifest, "description").unwrap_or_default();
        let (workspace_dependencies, external_dependencies) = dependencies(&manifest);

        let log_path = log_dir.join(format!("{name}.log"));
        if !reuse_logs || !log_path.exists() {
            eprintln!("site-report: testing {name}");
            run_tests(&root, &name, &log_path)?;
        }
        let log = fs::read_to_string(&log_path).map_err(|e| e.to_string())?;
        let results = libtest_output::parse(&log);
        let build_failed = results.is_empty() && log.contains("error: could not compile");

        let mut targets: Vec<String> = results
            .iter()
            .map(|r| r.target.clone())
            .filter(|t| t != "doc")
            .collect();
        targets.sort();
        targets.dedup();
        let sources = targets
            .into_iter()
            .map(|t| (t.clone(), test_descriptions::scan(&crate_dir, &t)))
            .collect();

        let capabilities = capabilities::load_crate(&crate_dir)?;
        let validations = validation_store::load_crate(&crate_dir)?;
        // `cargo test` refuses a missing model card; warn here as well so a
        // report built from a stale tree says what it is publishing without.
        for gap in capabilities::model_card_gaps(&name, &capabilities) {
            eprintln!("site-report: warning: no complete model card for {gap}");
        }

        inputs.push(CrateInput {
            name,
            description,
            workspace_dependencies,
            external_dependencies,
            results,
            sources,
            capabilities,
            validations,
            build_failed,
        });
    }

    let mut report = report::join(&inputs);
    let images_dir = out.parent().map(|d| d.join("realism"));
    let gpu_opts = gpu_realism.then(realism::GpuCaptureOptions::default);
    report.realism = realism::evaluate_for_report_with_gpu(
        &root,
        images_dir.as_deref(),
        "realism/",
        realism::DEFAULT_SAMPLES,
        gpu_opts.as_ref(),
    )?;
    report
        .validation
        .extend(realism_ground_truth::ground_truth_validation_reports(
            &root,
        )?);
    let build = Build {
        commit: git(&root, &["rev-parse", "HEAD"]).unwrap_or_default(),
        committed_at: git(&root, &["log", "-1", "--format=%cI"]).unwrap_or_default(),
        generated_at: now_iso8601(),
        repository: workspace_repository(&root).unwrap_or_default(),
    };
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&out, report::to_json(&report, &build))
        .map_err(|e| format!("writing {}: {e}", out.display()))?;

    let passed: usize = report.crates.iter().map(|c| c.passed).sum();
    let failed: usize = report.crates.iter().map(|c| c.failed).sum();
    let ignored: usize = report.crates.iter().map(|c| c.ignored).sum();
    let untested = report
        .capabilities
        .iter()
        .filter(|c| c.status == "untested")
        .count();
    eprintln!(
        "site-report: {passed} passed, {failed} failed, {ignored} ignored across {} crates; {} capabilities ({untested} untested) → {}",
        report.crates.len(),
        report.capabilities.len(),
        out.display()
    );
    // A `proves` entry that matches no test publishes its capability as
    // "untested" even when it is tested, so list every one and then fail:
    // the Pages deploy stops instead of quietly publishing a wrong status.
    let unmatched = report::unmatched_proves(&report);
    for line in &unmatched {
        eprintln!("site-report: error: {line}");
    }
    if !unmatched.is_empty() {
        return Err(format!(
            "{} capability `proves` entr{} matched no test (listed above); point each at a real Rust test path",
            unmatched.len(),
            if unmatched.len() == 1 { "y" } else { "ies" }
        ));
    }
    Ok(())
}

/// Checks upfront that every `proves`, `breaks`, and `watch` link in every
/// crate's capability manifests resolves to a real test or demo page.
pub(crate) fn check_manifest_links(root: &Path) -> Result<(), String> {
    let crates_dir = root.join("crates");
    let dangling = capabilities::dangling_proves(&crates_dir)?;
    if !dangling.is_empty() {
        for line in &dangling {
            eprintln!("site-report: error: proves entry matches no test: {line}");
        }
        return Err(format!(
            "{} capability `proves` entr{} match no test (listed above); point each at a real Rust test path",
            dangling.len(),
            if dangling.len() == 1 { "y" } else { "ies" }
        ));
    }
    let dangling_breaks = capabilities::dangling_breaks(&crates_dir)?;
    if !dangling_breaks.is_empty() {
        for line in &dangling_breaks {
            eprintln!("site-report: error: assumption breaks entry matches no test: {line}");
        }
        return Err(format!(
            "{} assumption `breaks` entr{} match no test (listed above); point each at a real Rust test path",
            dangling_breaks.len(),
            if dangling_breaks.len() == 1 { "y" } else { "ies" }
        ));
    }
    let dangling_watches = capabilities::dangling_watches(&crates_dir, &root.join("site"))?;
    if !dangling_watches.is_empty() {
        for line in &dangling_watches {
            eprintln!("site-report: error: assumption watch page does not exist: {line}");
        }
        return Err(format!(
            "{} assumption `watch` link{} point to a missing demo page (listed above)",
            dangling_watches.len(),
            if dangling_watches.len() == 1 { "" } else { "s" }
        ));
    }
    Ok(())
}

/// Run one crate's tests with stdout and stderr interleaved in one log, so
/// each `Running` header lands above the results it introduces.
pub(crate) fn run_tests(root: &Path, name: &str, log_path: &Path) -> Result<(), String> {
    let log = File::create(log_path).map_err(|e| e.to_string())?;
    let log_err = log.try_clone().map_err(|e| e.to_string())?;
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    Command::new(cargo)
        .current_dir(root)
        .args(["test", "-p", name, "--no-fail-fast", "--color", "never"])
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err))
        .status()
        .map_err(|e| format!("running cargo test -p {name}: {e}"))?;
    Ok(())
}

/// The first `key = "value"` in a manifest's `[package]` table.
pub(crate) fn manifest_value(manifest: &str, key: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                let v = v.trim();
                if let Some(s) = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                    return Some(s.replace("\\\"", "\""));
                }
            }
        }
    }
    None
}

pub(crate) fn workspace_repository(root: &Path) -> Option<String> {
    let manifest = fs::read_to_string(root.join("Cargo.toml")).ok()?;
    manifest.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "repository").then(|| v.trim().trim_matches('"').to_string())
    })
}

pub(crate) fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The current UTC time as `YYYY-MM-DDTHH:MM:SSZ`, without a date crate.
pub(crate) fn now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-since-epoch → (year, month, day).
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}
