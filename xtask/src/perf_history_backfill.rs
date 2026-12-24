//! Worktree backfill workflow for historical git tags (`perf-history backfill <tag>`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::perf_history::{
    build_snapshot, git_out, load_floors_if_present, load_previous_snapshot, read_health_file,
    read_report_flips, DemoMeasurements,
};
use crate::perf_history_io::{
    push_json_str, read_releases_index, upsert_release_entry, write_releases_index, PerfHeader,
    HISTORY_DIR_REL,
};

pub(crate) fn run_backfill_cli(root: &Path, args: &[String]) -> Result<(), String> {
    let mut tag: Option<String> = None;
    let mut runs: u32 = 3;
    let mut allow_software = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runs" => {
                i += 1;
                let n = args
                    .get(i)
                    .ok_or("perf-history backfill: --runs requires a number")?;
                runs = n
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --runs `{n}`"))?;
            }
            "--allow-software" => allow_software = true,
            arg if !arg.starts_with("--") && tag.is_none() => tag = Some(arg.to_string()),
            other => return Err(format!("perf-history backfill: unknown argument `{other}`")),
        }
        i += 1;
    }
    let tag = tag.ok_or("usage: perf-history backfill <tag> [--runs <n>] [--allow-software]")?;
    let written = if runs == 3 && !allow_software {
        backfill(root, &tag)?
    } else {
        backfill_with_options(root, &tag, runs, allow_software)?
    };
    eprintln!("perf-history: backfilled {tag} -> {}", written.display());
    Ok(())
}

/// Backfills one historical git tag (`v0.3.0`, `v0.4.0`, `v0.5.0`, …) using a
/// temporary `git worktree`, building that tag's site and sweeping it with
/// HEAD's `scripts/browser-bench/demo-health.js` (median of 3 runs).
pub fn backfill(root: &Path, tag: &str) -> Result<PathBuf, String> {
    backfill_with_options(root, tag, 3, false)
}

/// Variant of [`backfill`] with explicit run count and software-adapter toggle.
pub fn backfill_with_options(
    root: &Path,
    tag: &str,
    runs: u32,
    allow_software: bool,
) -> Result<PathBuf, String> {
    if runs == 0 {
        return Err("perf-history backfill: --runs must be >= 1".into());
    }
    let commit = git_out(
        root,
        &["rev-parse", "--verify", &format!("{tag}^{{commit}}")],
    )?
    .trim()
    .to_string();
    let date = git_out(root, &["log", "-1", "--format=%cs", tag])?
        .trim()
        .to_string();

    let worktree_dir = create_temp_worktree(root, tag)?;
    let _guard = WorktreeGuard {
        root: root.to_path_buf(),
        worktree: worktree_dir.clone(),
    };

    build_worktree_site(&worktree_dir, tag)?;
    let manifest_path = ensure_worktree_manifest(&worktree_dir)?;
    let (adapter, viewport, median_demos) = run_worktree_sweeps(
        root,
        &worktree_dir,
        tag,
        &manifest_path,
        runs,
        allow_software,
    )?;

    let flip_by_slug = collect_worktree_flips(&worktree_dir);
    let floors = load_floors_if_present(root)?;

    let history_dir = root.join(HISTORY_DIR_REL);
    let mut index = read_releases_index(&history_dir)?;
    let prev = load_previous_snapshot(&history_dir, &index, tag)?;

    let header = PerfHeader {
        release: tag.to_string(),
        commit,
        at: date,
        adapter,
        viewport,
        runs,
        backfilled: true,
    };

    let snapshot = build_snapshot(header, &median_demos, &flip_by_slug, prev.as_ref(), &floors);
    fs::create_dir_all(&history_dir)
        .map_err(|e| format!("creating {}: {e}", history_dir.display()))?;
    let out_path = history_dir.join(format!("{tag}.jsonl"));
    fs::write(&out_path, snapshot.to_jsonl())
        .map_err(|e| format!("writing {}: {e}", out_path.display()))?;

    upsert_release_entry(&mut index, tag);
    write_releases_index(&history_dir, &index)?;
    Ok(out_path)
}

/// Computes the median of a slice of finite `f64` values, or `None` if empty.
pub fn median_f64(values: &[f64]) -> Option<f64> {
    let mut clean: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if clean.is_empty() {
        return None;
    }
    clean.sort_by(|a, b| a.total_cmp(b));
    let mid = clean.len() / 2;
    if clean.len() % 2 == 1 {
        Some(clean[mid])
    } else {
        Some((clean[mid - 1] + clean[mid]) * 0.5)
    }
}

fn create_temp_worktree(root: &Path, tag: &str) -> Result<PathBuf, String> {
    let stamp = std::process::id();
    let safe_tag: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let worktree_dir = std::env::temp_dir().join(format!("simbiguity-backfill-{safe_tag}-{stamp}"));
    if worktree_dir.exists() {
        let _ = fs::remove_dir_all(&worktree_dir);
    }
    let wt_str = worktree_dir.to_string_lossy().into_owned();
    git_out(root, &["worktree", "add", "--detach", &wt_str, tag])?;
    Ok(worktree_dir)
}

fn build_worktree_site(worktree_dir: &Path, tag: &str) -> Result<(), String> {
    let build_script = worktree_dir.join("scripts/build-site.sh");
    if build_script.is_file() {
        let status = Command::new("bash")
            .current_dir(worktree_dir)
            .arg(&build_script)
            .status()
            .map_err(|e| format!("running scripts/build-site.sh in {tag}: {e}"))?;
        if !status.success() {
            return Err(format!("scripts/build-site.sh failed for {tag} ({status})"));
        }
    }
    Ok(())
}

fn run_worktree_sweeps(
    root: &Path,
    worktree_dir: &Path,
    tag: &str,
    manifest_path: &Path,
    runs: u32,
    allow_software: bool,
) -> Result<(String, String, DemoMeasurements), String> {
    let runner_script = root.join("scripts/browser-bench/demo-health.js");
    if !runner_script.is_file() {
        return Err(format!(
            "missing health runner at {}",
            runner_script.display()
        ));
    }

    let mut run_results = Vec::with_capacity(runs as usize);
    let mut adapter = String::new();
    let mut viewport = String::new();
    for run_idx in 0..runs {
        let run_out = worktree_dir.join(format!(".perf-history-run-{run_idx}.json"));
        let mut cmd = Command::new("node");
        cmd.current_dir(worktree_dir)
            .arg(&runner_script)
            .arg("--manifest")
            .arg(manifest_path)
            .arg("--out")
            .arg(&run_out);
        if allow_software {
            cmd.arg("--allow-software");
        }
        let output = cmd
            .output()
            .map_err(|e| format!("running demo-health.js for {tag}: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "demo-health.js failed for {tag} (run {}): {}",
                run_idx + 1,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let parsed = read_health_file(&run_out)?;
        if run_idx == 0 {
            adapter = parsed.adapter;
            viewport = parsed.viewport;
        }
        run_results.push(parsed.demos);
    }

    Ok((adapter, viewport, aggregate_median_runs(&run_results)))
}

pub(crate) fn aggregate_median_runs(runs: &[DemoMeasurements]) -> DemoMeasurements {
    let mut slugs = BTreeSet::new();
    for run in runs {
        for slug in run.keys() {
            slugs.insert(slug.clone());
        }
    }
    let mut out = BTreeMap::new();
    for slug in slugs {
        let loads: Vec<f64> = runs
            .iter()
            .filter_map(|r| r.get(&slug).and_then(|v| v.0))
            .collect();
        let p95s: Vec<f64> = runs
            .iter()
            .filter_map(|r| r.get(&slug).and_then(|v| v.1))
            .collect();
        out.insert(slug, (median_f64(&loads), median_f64(&p95s)));
    }
    out
}

fn ensure_worktree_manifest(worktree_dir: &Path) -> Result<PathBuf, String> {
    let manifest = worktree_dir.join("site/demos/manifest.json");
    if manifest.is_file() {
        return Ok(manifest);
    }
    let demos_dir = worktree_dir.join("site/demos");
    let mut slugs = Vec::new();
    if demos_dir.is_dir() {
        for entry in fs::read_dir(&demos_dir).map_err(|e| format!("reading demos dir: {e}"))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if path.is_dir() && path.join("index.html").is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    slugs.push(name.to_string());
                }
            }
        }
    }
    slugs.sort();
    let mut out = String::from("[\n");
    for (i, slug) in slugs.iter().enumerate() {
        out.push_str("  {\"slug\":");
        push_json_str(&mut out, slug);
        out.push_str(",\"title\":");
        push_json_str(&mut out, slug);
        out.push_str(",\"interaction\":\"orbit\"}");
        if i + 1 < slugs.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    let synthesized = worktree_dir.join(".perf-history-manifest.json");
    fs::write(&synthesized, out)
        .map_err(|e| format!("writing fallback manifest {}: {e}", synthesized.display()))?;
    Ok(synthesized)
}

fn collect_worktree_flips(worktree_dir: &Path) -> BTreeMap<String, f64> {
    let report_out = worktree_dir.join(".perf-history-report.json");
    let status = Command::new("cargo")
        .current_dir(worktree_dir)
        .args(["run", "-p", "xtask", "--", "site-report", "--out"])
        .arg(&report_out)
        .output();
    match status {
        Ok(out) if out.status.success() && report_out.is_file() => {
            read_report_flips(&report_out).unwrap_or_default()
        }
        _ => BTreeMap::new(),
    }
}

struct WorktreeGuard {
    root: PathBuf,
    worktree: PathBuf,
}

impl Drop for WorktreeGuard {
    fn drop(&mut self) {
        let wt = self.worktree.to_string_lossy().into_owned();
        let _ = Command::new("git")
            .current_dir(&self.root)
            .args(["worktree", "remove", "--force", &wt])
            .output();
        if self.worktree.exists() {
            let _ = fs::remove_dir_all(&self.worktree);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `aggregate_median_runs`, `ensure_worktree_manifest`,
    /// `build_worktree_site`, `run_worktree_sweeps`, `create_temp_worktree`,
    /// `collect_worktree_flips`, and `run_backfill_cli` in isolated temp dirs.
    #[test]
    fn backfill_helpers_and_cli_validation_work_in_isolation() {
        // 1. aggregate_median_runs
        let mut r1 = BTreeMap::new();
        r1.insert("alpha".to_string(), (Some(100.0), Some(8.0)));
        r1.insert("beta".to_string(), (None, Some(12.0)));
        let mut r2 = BTreeMap::new();
        r2.insert("alpha".to_string(), (Some(140.0), Some(10.0)));
        r2.insert("beta".to_string(), (Some(50.0), Some(16.0)));
        let mut r3 = BTreeMap::new();
        r3.insert("alpha".to_string(), (Some(120.0), Some(9.0)));
        let agg = aggregate_median_runs(&[r1, r2, r3]);
        assert_eq!(agg.get("alpha"), Some(&(Some(120.0), Some(9.0))));
        assert_eq!(agg.get("beta"), Some(&(Some(50.0), Some(14.0))));

        let tmp = std::env::temp_dir().join(format!(
            "simbiguity-backfill-helpers-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("site/demos/demo-a")).expect("create demo-a");
        fs::create_dir_all(tmp.join("site/demos/demo-b")).expect("create demo-b");
        fs::write(tmp.join("site/demos/demo-a/index.html"), "<html></html>").expect("write a");
        fs::write(tmp.join("site/demos/demo-b/index.html"), "<html></html>").expect("write b");

        // 2. ensure_worktree_manifest (fallback synthesis + existing manifest)
        let synth = ensure_worktree_manifest(&tmp).expect("synthesize manifest");
        let text = fs::read_to_string(&synth).expect("read synthesized");
        assert!(text.contains("\"demo-a\"") && text.contains("\"demo-b\""));
        let real_manifest = tmp.join("site/demos/manifest.json");
        fs::write(&real_manifest, "[]").expect("write real manifest");
        assert_eq!(
            ensure_worktree_manifest(&tmp).expect("existing manifest"),
            real_manifest
        );

        // 3. build_worktree_site (missing script, ok script, failing script)
        build_worktree_site(&tmp, "v0.0.0").expect("no build script is ok");
        fs::create_dir_all(tmp.join("scripts")).expect("create scripts");
        let script = tmp.join("scripts/build-site.sh");
        fs::write(&script, "#!/bin/sh\nexit 0\n").expect("write ok script");
        build_worktree_site(&tmp, "v0.0.0").expect("ok build script");
        fs::write(&script, "#!/bin/sh\nexit 1\n").expect("write fail script");
        assert!(build_worktree_site(&tmp, "v0.0.0").is_err());

        // 4. run_worktree_sweeps (missing runner, then failing stub runner)
        assert!(run_worktree_sweeps(&tmp, &tmp, "v0.0.0", &real_manifest, 1, false).is_err());
        fs::create_dir_all(tmp.join("scripts/browser-bench")).expect("create browser-bench");
        fs::write(
            tmp.join("scripts/browser-bench/demo-health.js"),
            "process.stderr.write('stub fail\\n'); process.exit(1);\n",
        )
        .expect("write stub");
        assert!(run_worktree_sweeps(&tmp, &tmp, "v0.0.0", &real_manifest, 1, true).is_err());

        // 5. create_temp_worktree (non-git temp dir returns Err cleanly)
        assert!(create_temp_worktree(&tmp, "v0.0.0/bad").is_err());

        // 6. collect_worktree_flips (non-cargo temp dir returns empty map)
        assert!(collect_worktree_flips(&tmp).is_empty());

        // 7. run_backfill_cli validation paths
        assert!(run_backfill_cli(&tmp, &[]).is_err());
        assert!(run_backfill_cli(&tmp, &["--runs".into()]).is_err());
        assert!(run_backfill_cli(&tmp, &["--runs".into(), "abc".into()]).is_err());
        assert!(run_backfill_cli(&tmp, &["--unknown".into()]).is_err());
        assert!(run_backfill_cli(
            &tmp,
            &[
                "v0.0.0".into(),
                "--runs".into(),
                "0".into(),
                "--allow-software".into(),
            ],
        )
        .is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
