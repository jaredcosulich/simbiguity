//! Repository tooling for simbiguity.
//!
//! ```text
//! cargo run -p xtask -- site-report [--out <path>] [--reuse-logs]
//! ```
//!
//! `site-report` runs `cargo test --no-fail-fast` for every crate under
//! `crates/`, reads each test's description comment from source, joins them
//! with the crates' `capabilities.toml` manifests and writes the engine
//! status page's data to `site/status/report.json`. Failing tests do not
//! fail the command: showing them is the point of the page.

mod acceptance_tests;
mod bake;
#[cfg(test)]
mod bake_tests;
mod bench;
mod bench_fixtures;
#[cfg(test)]
mod budget_restore;
mod cpu_clock;
mod deflate;
mod fit_material;
mod fit_material_fetch;
mod fit_material_format;
mod fit_material_specs;
mod glb_write;
mod gltf;
mod import_mesh;
mod import_prim;
mod libtest_output;
mod new_engine;
mod new_engine_edits;
mod new_engine_plan;
mod new_engine_templates;
mod new_engine_templates_bridge;
mod new_engine_templates_demo;
mod new_engine_templates_meta;
mod new_engine_templates_web;
#[cfg(test)]
mod new_engine_tests;
mod new_engine_umbrella;
mod png_decode;
mod publish;
mod realism;
mod realism_breakdown;
mod realism_breakdown_nodes;
mod realism_breakdown_passes;
mod realism_checks;
mod realism_demos;
mod realism_ground_truth;
mod realism_ground_truth_validation;
mod realism_image;
mod realism_render;
#[cfg(test)]
mod realism_tests;
mod realism_twinkle;
mod release;
mod release_tests;
mod report;
mod report_json;
mod screenshot_tests;
mod shader_parity;
mod shader_parity_composite;
mod shader_parity_json;
mod shader_parity_pbr;
mod shader_parity_pbr_baked;
mod shader_parity_pbr_env;
mod simd_tests;
mod timing_survey;
mod walk_path;
#[cfg(test)]
mod wasm_size_reduction;
mod webgpu_bvh;
mod webgpu_pack;
mod webgpu_prototype;
#[cfg(test)]
mod webgpu_prototype_tests;

pub(crate) use repo_rules::{
    bridge_exports, bridge_headers, capabilities, changelog, crate_dirs, dependencies, json,
    public_api, publish as publish_rules, readme_demos, test_descriptions, validation_store,
    wasm_budget,
};

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use report::{Build, CrateInput};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("site-report") => run_subcommand("site-report", site_report(&args[1..])),
        Some("bench") => run_subcommand("bench", bench::run(&args[1..])),
        Some("check-bench") => run_subcommand("check-bench", bench::check_bench(&args[1..])),
        Some("realism") => run_subcommand("realism", realism::run_cmd(&repo_root(), &args[1..])),
        Some("check-realism") => run_subcommand(
            "check-realism",
            realism::check_cmd(&repo_root(), &args[1..]),
        ),
        Some("reference") => run_subcommand(
            "reference",
            realism::reference_cmd(&repo_root(), &args[1..]),
        ),
        Some("ground-truth") => {
            run_subcommand("ground-truth", realism::ground_truth_cmd(&args[1..]))
        }
        Some("moonlit-twinkle") => {
            run_subcommand("moonlit-twinkle", realism::twinkle_cmd(&args[1..]))
        }
        Some("realism-breakdown") => run_subcommand(
            "realism-breakdown",
            realism_breakdown::breakdown_cmd(&repo_root(), &args[1..]),
        ),
        Some("import-mesh") => run_subcommand("import-mesh", import_mesh_cmd(&args[1..])),
        Some("sample-glb") => run_subcommand("sample-glb", sample_glb_cmd(&args[1..])),
        Some("public-api") => run_subcommand("public-api", public_api::write_all(&repo_root())),
        Some("exports") => run_subcommand("exports", bridge_exports::write_all(&repo_root())),
        Some("headers") => run_subcommand("headers", bridge_headers::write_all(&repo_root())),
        Some("split-capabilities") => run_subcommand(
            "split-capabilities",
            capabilities::migrate_all(&repo_root()),
        ),
        Some("split-budgets") => run_subcommand(
            "split-budgets",
            wasm_budget::migrate_budget_file(&repo_root()).map(|n| {
                eprintln!("split-budgets: wrote {n} per-bundle file(s) under site/pkg-budget/");
            }),
        ),
        Some("readme") => run_subcommand("readme", release::readme(&repo_root())),
        Some("manifest") => run_subcommand("manifest", release::manifest(&repo_root())),
        Some("demos") => run_subcommand("demos", release::demos(&repo_root())),
        Some("changelog") => run_subcommand("changelog", release::changelog(&repo_root())),
        Some("crate-readmes") => {
            run_subcommand("crate-readmes", publish::crate_readmes(&repo_root()))
        }
        Some("publish-order") => {
            run_subcommand("publish-order", publish::print_order(&repo_root()))
        }
        Some("publish") => run_subcommand("publish", publish::run(&repo_root(), &args[1..])),
        Some("release") => run_subcommand("release", release::run(&repo_root(), &args[1..])),
        Some("shader-parity-ref") => {
            run_subcommand("shader-parity-ref", shader_parity::run(&args[1..]))
        }
        Some("webgpu-prototype") => run_subcommand(
            "webgpu-prototype",
            webgpu_prototype::run(&repo_root(), &args[1..]),
        ),
        Some("fit-material") => {
            run_subcommand("fit-material", fit_material::run(&repo_root(), &args[1..]))
        }
        Some("bake") => run_subcommand("bake", bake::run(&repo_root(), &args[1..])),
        Some("timing-survey") => run_subcommand("timing-survey", timing_survey::run(&repo_root())),
        Some("new-engine") => {
            run_subcommand("new-engine", new_engine::run(&repo_root(), &args[1..]))
        }
        _ => {
            eprintln!(
                "usage: cargo run -p xtask -- [site-report|bench] [--out <path>] [--reuse-logs]\n       cargo run -p xtask -- realism [--images-dir <dir>] [--no-images] [--samples <n>]\n       cargo run -p xtask -- check-realism <floor-file> [--samples <n>]\n       cargo run -p xtask -- ground-truth [--samples <n>]\n       cargo run -p xtask -- moonlit-twinkle [--width <w>] [--height <h>] [--frames <n>]\n       cargo run -p xtask -- reference <demo> [--out <path>] [--width <w>] [--height <h>] [--samples <n>] [--seed <n>] [--compare]\n       cargo run -p xtask -- import-mesh <in.glb> <out.sbmesh>\n       cargo run -p xtask -- sample-glb <cube|chair|skinned> <out.glb>\n       cargo run -p xtask -- public-api\n       cargo run -p xtask -- exports\n       cargo run -p xtask -- headers\n       cargo run -p xtask -- readme\n       cargo run -p xtask -- manifest\n       cargo run -p xtask -- demos\n       cargo run -p xtask -- changelog\n       cargo run -p xtask -- crate-readmes\n       cargo run -p xtask -- publish-order\n       cargo run -p xtask -- publish [--dry-run]\n       cargo run -p xtask -- release <version> [--dry-run]\n       cargo run -p xtask -- shader-parity-ref <shadow-filter|shadow-cascades|pbr|composite|moonlit-twinkle> [options]\n       cargo run -p xtask -- fit-material [--material <id>] [--cache-dir <dir>] [--date <YYYY-MM-DD>] [--check]\n       cargo run -p xtask -- timing-survey\n       cargo xtask new-engine <name> [--title \"<Title>\"] [--blurb \"<one line>\"] [--dry-run]"
            );
            ExitCode::FAILURE
        }
    }
}

fn run_subcommand(name: &str, result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `import-mesh <in.glb> <out.sbmesh>`: converts, prints what the model
/// holds and every warning, and writes the `.sbmesh`.
fn import_mesh_cmd(args: &[String]) -> Result<(), String> {
    let [input, output] = args else {
        return Err("usage: import-mesh <in.glb> <out.sbmesh>".into());
    };
    let bytes = fs::read(input).map_err(|e| format!("reading {input}: {e}"))?;
    let imported = import_mesh::import_glb(&bytes).map_err(|e| format!("{input}: {e}"))?;
    let out = imported.model.encode();
    fs::write(output, &out).map_err(|e| format!("writing {output}: {e}"))?;
    let m = &imported.model;
    let mut log: Vec<String> = imported
        .warnings
        .iter()
        .map(|w| format!("warning: {w}"))
        .collect();
    let source = Path::new(input)
        .file_name()
        .map_or(input.clone(), |n| n.to_string_lossy().into_owned());
    log.push(format!(
        "{} part(s), {} vertices, {} triangles, {} bytes from {source} ({} bytes)",
        m.parts.len(),
        m.vertex_count(),
        m.triangle_count(),
        out.len(),
        bytes.len()
    ));
    for line in &log {
        eprintln!("import-mesh: {line}");
    }
    // The log travels with the model, so a page can show what was dropped.
    let log_path = format!("{}.import.txt", output.trim_end_matches(".sbmesh"));
    fs::write(&log_path, log.join("\n") + "\n").map_err(|e| format!("writing {log_path}: {e}"))?;
    Ok(())
}

/// `sample-glb <cube|chair|skinned> <out.glb>`: writes a sample model.
fn sample_glb_cmd(args: &[String]) -> Result<(), String> {
    let [which, output] = args else {
        return Err("usage: sample-glb <cube|chair|skinned> <out.glb>".into());
    };
    let doc = match which.as_str() {
        "cube" => glb_write::cube(),
        "chair" => glb_write::chair(),
        "skinned" => glb_write::skinned_cube(),
        other => return Err(format!("unknown sample `{other}`")),
    };
    let bytes = doc.to_glb();
    fs::write(output, &bytes).map_err(|e| format!("writing {output}: {e}"))?;
    eprintln!("sample-glb: {which} ({} bytes) → {output}", bytes.len());
    Ok(())
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the repo root")
        .to_path_buf()
}

fn site_report(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let mut out = root.join("site/status/report.json");
    let mut reuse_logs = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).ok_or("--out needs a path")?);
            }
            "--reuse-logs" => reuse_logs = true,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    // Check every `proves` entry against the tests in source first: it takes
    // milliseconds, where running every crate's tests takes minutes.
    let dangling = capabilities::dangling_proves(&root.join("crates"))?;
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
    report.realism = realism::evaluate_for_report(
        &root,
        images_dir.as_deref(),
        "realism/",
        realism::DEFAULT_SAMPLES,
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

/// Run one crate's tests with stdout and stderr interleaved in one log, so
/// each `Running` header lands above the results it introduces.
fn run_tests(root: &Path, name: &str, log_path: &Path) -> Result<(), String> {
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
fn manifest_value(manifest: &str, key: &str) -> Option<String> {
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

fn workspace_repository(root: &Path) -> Option<String> {
    let manifest = fs::read_to_string(root.join("Cargo.toml")).ok()?;
    manifest.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "repository").then(|| v.trim().trim_matches('"').to_string())
    })
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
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
fn now_iso8601() -> String {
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
fn civil_from_days(z: i64) -> (i64, u32, u32) {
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

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
