//! CLI configuration parsing and runner argument construction for
//! `xtask browser-bench`.

use std::path::{Path, PathBuf};

/// Default output path for partial (`--demo`, `--scalar-only`, `--simd-only`)
/// runs when `--out` is not explicitly provided, keeping `site/status/bench.json`
/// free of incomplete local snapshots.
pub const DEFAULT_PARTIAL_BENCH_OUT: &str = "target/browser-bench/partial-bench.json";

/// Parsed CLI configuration for `xtask browser-bench`.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserBenchConfig {
    pub out: PathBuf,
    pub budget: PathBuf,
    pub manifest: PathBuf,
    pub demos: Vec<String>,
    pub frames: usize,
    pub rounds: usize,
    pub variants: Vec<String>,
    pub check_only: Option<PathBuf>,
    pub load_json: Option<PathBuf>,
    pub repeatability_runs: usize,
    pub slow_demo: Option<String>,
    pub slow_ms: f64,
}

impl Default for BrowserBenchConfig {
    fn default() -> Self {
        Self {
            out: PathBuf::from("site/status/bench.json"),
            budget: PathBuf::from("site/bench-budget.txt"),
            manifest: PathBuf::from("site/demos/manifest.json"),
            demos: Vec::new(),
            frames: 30,
            rounds: 5,
            variants: vec!["scalar".into(), "simd".into()],
            check_only: None,
            load_json: None,
            repeatability_runs: 1,
            slow_demo: None,
            slow_ms: 0.0,
        }
    }
}

fn parse_positive_usize(flag: &str, raw: Option<&String>) -> Result<usize, String> {
    let text = raw.ok_or_else(|| format!("{flag} needs a positive integer"))?;
    let n: usize = text
        .parse()
        .map_err(|_| format!("invalid {flag} value `{text}`"))?;
    if n == 0 {
        return Err(format!("{flag} must be at least 1"));
    }
    Ok(n)
}

/// Returns `true` when `cfg` selects a subset of demos or a single variant.
pub fn is_subset_run(cfg: &BrowserBenchConfig) -> bool {
    !cfg.demos.is_empty() || cfg.variants.len() < 2
}

/// Parses CLI arguments for `xtask browser-bench`.
pub fn parse_args(args: &[String]) -> Result<BrowserBenchConfig, String> {
    let mut cfg = BrowserBenchConfig::default();
    let mut explicit_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                cfg.out = PathBuf::from(args.get(i).ok_or("--out needs a path")?);
                explicit_out = true;
            }
            "--budget" => {
                i += 1;
                cfg.budget = PathBuf::from(args.get(i).ok_or("--budget needs a path")?);
            }
            "--manifest" => {
                i += 1;
                cfg.manifest = PathBuf::from(args.get(i).ok_or("--manifest needs a path")?);
            }
            "--demo" => {
                i += 1;
                let slug = args.get(i).ok_or("--demo needs a slug")?;
                if slug.trim().is_empty() {
                    return Err("--demo slug must not be empty".into());
                }
                cfg.demos.push(slug.clone());
            }
            "--frames" => {
                i += 1;
                cfg.frames = parse_positive_usize("--frames", args.get(i))?;
            }
            "--rounds" => {
                i += 1;
                cfg.rounds = parse_positive_usize("--rounds", args.get(i))?;
            }
            "--scalar-only" => cfg.variants = vec!["scalar".into()],
            "--simd-only" => cfg.variants = vec!["simd".into()],
            "--check-only" => {
                i += 1;
                cfg.check_only = Some(PathBuf::from(
                    args.get(i).ok_or("--check-only needs a bench.json path")?,
                ));
            }
            "--load-json" => {
                i += 1;
                cfg.load_json = Some(PathBuf::from(
                    args.get(i).ok_or("--load-json needs a load.json path")?,
                ));
            }
            "--repeatability-runs" => {
                i += 1;
                cfg.repeatability_runs = parse_positive_usize("--repeatability-runs", args.get(i))?;
            }
            "--slow-demo" => {
                i += 1;
                cfg.slow_demo = Some(args.get(i).ok_or("--slow-demo needs a slug")?.clone());
            }
            "--slow-ms" => {
                i += 1;
                let raw = args.get(i).ok_or("--slow-ms needs a number")?;
                let ms: f64 = raw
                    .parse()
                    .map_err(|_| format!("invalid --slow-ms value `{raw}`"))?;
                if !(ms.is_finite() && ms >= 0.0) {
                    return Err("--slow-ms must be finite and non-negative".into());
                }
                cfg.slow_ms = ms;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    if !explicit_out && is_subset_run(&cfg) && cfg.check_only.is_none() && cfg.load_json.is_none() {
        cfg.out = PathBuf::from(DEFAULT_PARTIAL_BENCH_OUT);
    }
    Ok(cfg)
}

/// Builds the Node runner CLI arguments for `scripts/browser-bench-runner.js`.
pub fn build_runner_args(root: &Path, cfg: &BrowserBenchConfig) -> Vec<String> {
    let resolve = |p: &Path| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }
    };
    let mut out = vec![
        root.join("scripts/browser-bench-runner.js")
            .to_string_lossy()
            .into_owned(),
        "--manifest".into(),
        resolve(&cfg.manifest).to_string_lossy().into_owned(),
        "--out".into(),
        resolve(&cfg.out).to_string_lossy().into_owned(),
        "--budget".into(),
        resolve(&cfg.budget).to_string_lossy().into_owned(),
        "--frames".into(),
        cfg.frames.to_string(),
        "--rounds".into(),
        cfg.rounds.to_string(),
        "--variants".into(),
        cfg.variants.join(","),
    ];
    for demo in &cfg.demos {
        out.push("--demo".into());
        out.push(demo.clone());
    }
    if let Some(ref slow) = cfg.slow_demo {
        out.push("--slow-demo".into());
        out.push(slow.clone());
    }
    if cfg.slow_ms > 0.0 {
        out.push("--slow-ms".into());
        out.push(cfg.slow_ms.to_string());
    }
    out
}

/// Builds single-demo re-measurement CLI arguments for retrying an over-budget key.
pub fn build_remeasure_args(
    root: &Path,
    cfg: &BrowserBenchConfig,
    budget_key: &str,
    temp_out: &Path,
) -> Vec<String> {
    let (slug, variant) = if let Some(base) = budget_key.strip_suffix("_simd") {
        (base, "simd")
    } else if let Some(base) = budget_key.strip_suffix(" (SIMD)") {
        (base, "simd")
    } else {
        (budget_key, "scalar")
    };
    let resolve = |p: &Path| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }
    };
    let mut out = vec![
        root.join("scripts/browser-bench-runner.js")
            .to_string_lossy()
            .into_owned(),
        "--manifest".into(),
        resolve(&cfg.manifest).to_string_lossy().into_owned(),
        "--out".into(),
        temp_out.to_string_lossy().into_owned(),
        "--demo".into(),
        slug.into(),
        "--frames".into(),
        cfg.frames.to_string(),
        "--rounds".into(),
        cfg.rounds.to_string(),
        "--variants".into(),
        variant.into(),
        "--retries".into(),
        "1".into(),
        "--no-gate".into(),
    ];
    if let Some(ref slow) = cfg.slow_demo {
        out.push("--slow-demo".into());
        out.push(slow.clone());
    }
    if cfg.slow_ms > 0.0 {
        out.push("--slow-ms".into());
        out.push(cfg.slow_ms.to_string());
    }
    out
}
