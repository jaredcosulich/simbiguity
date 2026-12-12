//! Photograph-based material calibrator (`cargo run -p xtask -- fit-material`).
//!
//! For each first-room surface, downloads the cited CC0 Poly Haven 1k PNG scan
//! set (`Diffuse`, `Rough`, `nor_gl`) into a git-ignored cache directory,
//! computes its [`MaterialStats`] and runs a deterministic coordinate-search
//! optimiser over the procedural generator's parameters to minimise the
//! statistical distance while anchoring mean linear albedo to
//! `simbiguity-materials`.
//!
//! Writes:
//! - `crates/simbiguity-texture/calibration.toml` (versioned human-readable
//!   parameters, measured target statistics, citations and fit distances);
//! - `crates/simbiguity-texture/src/calibrated/calibrated_data.rs` (zero-cost
//!   `#![no_std]` Rust constants mirroring the data file).
//!
//! Scans are never committed to the repository.

use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_texture::calibrated::ALL_CALIBRATED;
use simbiguity_texture::stats::{MaterialDistance, MaterialStats, ANALYSIS_SIZE};

use crate::fit_material_fetch::load_or_fetch_photo_stats;
use crate::fit_material_format::{render_rust, render_toml};
use crate::fit_material_specs::{
    bake_params, build_params, family_bounds, family_starts, resolve_target_albedo, Bounds,
    FittedParams, TargetSpec, TARGETS,
};

/// Default calibration date when `--date` is not passed (matches current UTC day).
fn today_date() -> String {
    crate::now_iso8601().chars().take(10).collect()
}

#[derive(Clone)]
pub(crate) struct FitResult {
    pub(crate) spec_idx: usize,
    pub(crate) target_albedo: [f64; 3],
    pub(crate) photo_stats: MaterialStats,
    pub(crate) gen_stats: MaterialStats,
    pub(crate) distance: MaterialDistance,
    pub(crate) params: FittedParams,
}

#[derive(Debug, PartialEq, Eq)]
struct FitArgs {
    only: Option<String>,
    cache_dir: PathBuf,
    date: String,
    check_only: bool,
}

fn parse_args(repo_root: &Path, args: &[String]) -> Result<FitArgs, String> {
    let mut only: Option<String> = None;
    let mut cache_dir = repo_root.join(".codeyam/tmp/cc0-scans");
    let mut date = today_date();
    let mut check_only = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--material" => {
                i += 1;
                only = Some(args.get(i).ok_or("--material needs an id")?.clone());
            }
            "--cache-dir" => {
                i += 1;
                cache_dir = PathBuf::from(args.get(i).ok_or("--cache-dir needs a path")?);
            }
            "--date" => {
                i += 1;
                date = args.get(i).ok_or("--date needs YYYY-MM-DD")?.clone();
            }
            "--check" => check_only = true,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    Ok(FitArgs {
        only,
        cache_dir,
        date,
        check_only,
    })
}

/// Entry point for `cargo run -p xtask -- fit-material`.
pub fn run(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let opts = parse_args(repo_root, args)?;
    if opts.check_only {
        return check_recorded();
    }

    fs::create_dir_all(&opts.cache_dir)
        .map_err(|e| format!("creating cache dir {}: {e}", opts.cache_dir.display()))?;

    let mut results = Vec::new();
    for (idx, spec) in TARGETS.iter().enumerate() {
        if let Some(ref wanted) = opts.only {
            if spec.id != wanted {
                continue;
            }
        }
        eprintln!(
            "fit-material: [{}] fetching CC0 scan `{}` from Poly Haven...",
            spec.id, spec.asset_id
        );
        let photo_stats = load_or_fetch_photo_stats(&opts.cache_dir, spec.asset_id)?;
        let target_albedo = resolve_target_albedo(spec);
        let res = fit_one(idx, spec, target_albedo, photo_stats)?;
        let shift = max_albedo_shift(res.gen_stats.mean_albedo, target_albedo);
        eprintln!(
            "fit-material: [{}] spec={:.4} max_ah={:.4} rough_h={:.4} orient={:.4} slope={:.4} albedo_shift={:.4}",
            spec.id,
            res.distance.spectrum,
            res.distance.max_albedo_hist(),
            res.distance.roughness_hist,
            res.distance.orientation,
            res.distance.normal_slope,
            shift,
        );
        results.push(res);
    }

    if results.is_empty() {
        return Err("no matching material target found".into());
    }

    if opts.only.is_none() {
        let toml_path = repo_root.join("crates/simbiguity-texture/calibration.toml");
        let rs_path = repo_root.join("crates/simbiguity-texture/src/calibrated/calibrated_data.rs");
        fs::write(&toml_path, render_toml(&results, &opts.date))
            .map_err(|e| format!("writing {}: {e}", toml_path.display()))?;
        fs::write(&rs_path, render_rust(&results, &opts.date))
            .map_err(|e| format!("writing {}: {e}", rs_path.display()))?;
        eprintln!(
            "fit-material: wrote {} and {}",
            toml_path.display(),
            rs_path.display()
        );
    }

    Ok(())
}

fn check_recorded() -> Result<(), String> {
    let mut bad = 0usize;
    for cal in ALL_CALIBRATED {
        let maps = cal
            .preset
            .bake(cal.fit_seed, ANALYSIS_SIZE)
            .map_err(|e| format!("baking {}: {e:?}", cal.id))?;
        let gen = MaterialStats::from_maps(&maps);
        let target = cal.target_stats();
        let d = gen.distance(&target);
        let shift = max_albedo_shift(gen.mean_albedo, cal.target_albedo);
        eprintln!(
            "check [{}]: spec={:.4} max_ah={:.4} rough_h={:.4} orient={:.4} slope={:.4} albedo_shift={:.4}",
            cal.id,
            d.spectrum,
            d.max_albedo_hist(),
            d.roughness_hist,
            d.orientation,
            d.normal_slope,
            shift
        );
        if cal.enforce_mean_albedo && shift > 0.02 {
            bad += 1;
        }
    }
    if bad > 0 {
        return Err(format!("{bad} material(s) drifted past albedo tolerance"));
    }
    Ok(())
}

pub(crate) fn max_albedo_shift(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0])
        .abs()
        .max((a[1] - b[1]).abs())
        .max((a[2] - b[2]).abs())
}

struct CandidateState {
    x: Vec<f64>,
    params: FittedParams,
    stats: MaterialStats,
    dist: MaterialDistance,
    loss: f64,
}

fn coordinate_sweep(
    spec: &TargetSpec,
    target_albedo: [f64; 3],
    photo_stats: &MaterialStats,
    bounds: &[Bounds],
    step_frac: f64,
    cur: &mut CandidateState,
) -> Result<bool, String> {
    let mut improved = false;
    for (j, bound) in bounds.iter().enumerate() {
        let delta = (bound.hi - bound.lo) * step_frac;
        for dir in [-1.0, 1.0] {
            let cand_val = (cur.x[j] + dir * delta).clamp(bound.lo, bound.hi);
            if (cand_val - cur.x[j]).abs() <= 1e-9 {
                continue;
            }
            let mut cand = cur.x.clone();
            cand[j] = cand_val;
            let (p, s, d, loss) = eval_candidate(spec, target_albedo, photo_stats, &cand)?;
            if loss < cur.loss - 1e-6 {
                cur.x = cand;
                cur.params = p;
                cur.stats = s;
                cur.dist = d;
                cur.loss = loss;
                improved = true;
            }
        }
    }
    Ok(improved)
}

fn pattern_accelerate(
    spec: &TargetSpec,
    target_albedo: [f64; 3],
    photo_stats: &MaterialStats,
    bounds: &[Bounds],
    prev_x: &[f64],
    cur: &mut CandidateState,
) -> Result<(), String> {
    let accel: Vec<f64> = cur
        .x
        .iter()
        .zip(prev_x)
        .zip(bounds)
        .map(|((&xi, &pi), b)| (xi + 0.6 * (xi - pi)).clamp(b.lo, b.hi))
        .collect();
    let (p, s, d, loss) = eval_candidate(spec, target_albedo, photo_stats, &accel)?;
    if loss < cur.loss - 1e-6 {
        cur.x = accel;
        cur.params = p;
        cur.stats = s;
        cur.dist = d;
        cur.loss = loss;
    }
    Ok(())
}

fn fit_one(
    spec_idx: usize,
    spec: &TargetSpec,
    target_albedo: [f64; 3],
    photo_stats: MaterialStats,
) -> Result<FitResult, String> {
    let bounds = family_bounds(spec.family);
    let starts = family_starts(spec.family);

    let mut best: Option<CandidateState> = None;
    for start in starts {
        let (params, stats, dist, loss) =
            eval_candidate(spec, target_albedo, &photo_stats, &start)?;
        let mut cur = CandidateState {
            x: start,
            params,
            stats,
            dist,
            loss,
        };
        for &step_frac in &[0.32, 0.16, 0.08, 0.035, 0.015] {
            for _round in 0..2 {
                let prev_x = cur.x.clone();
                let improved = coordinate_sweep(
                    spec,
                    target_albedo,
                    &photo_stats,
                    &bounds,
                    step_frac,
                    &mut cur,
                )?;
                if improved {
                    pattern_accelerate(
                        spec,
                        target_albedo,
                        &photo_stats,
                        &bounds,
                        &prev_x,
                        &mut cur,
                    )?;
                } else {
                    break;
                }
            }
        }
        if best.as_ref().map_or(true, |b| cur.loss < b.loss) {
            best = Some(cur);
        }
    }

    let winner = best.ok_or_else(|| "no starting point configured".to_string())?;
    Ok(FitResult {
        spec_idx,
        target_albedo,
        photo_stats,
        gen_stats: winner.stats,
        distance: winner.dist,
        params: winner.params,
    })
}

fn calibrate_albedo_gain(
    spec: &TargetSpec,
    target_albedo: [f64; 3],
    x: &[f64],
) -> Result<(FittedParams, MaterialStats), String> {
    let mut gain = [1.0, 1.0, 1.0];
    let mut params = build_params(spec, target_albedo, x, gain);
    let mut maps = bake_params(&params, spec.fit_seed, ANALYSIS_SIZE)?;
    let mut stats = MaterialStats::from_maps(&maps);

    if spec.enforce_mean_albedo {
        for _ in 0..2 {
            for c in 0..3 {
                if stats.mean_albedo[c] > 1e-6 {
                    gain[c] = (gain[c] * target_albedo[c] / stats.mean_albedo[c]).clamp(0.4, 2.5);
                }
            }
            params = build_params(spec, target_albedo, x, gain);
            maps = bake_params(&params, spec.fit_seed, ANALYSIS_SIZE)?;
            stats = MaterialStats::from_maps(&maps);
        }
    }
    Ok((params, stats))
}

fn compute_fit_loss(
    dist: &MaterialDistance,
    mean_albedo: [f64; 3],
    target_albedo: [f64; 3],
    enforce_mean_albedo: bool,
) -> f64 {
    let spec_pen = (dist.spectrum - 0.080).max(0.0) * 6.0;
    let ah_pen = (dist.max_albedo_hist() - 0.042).max(0.0) * 6.0;
    let rh_pen = (dist.roughness_hist - 0.042).max(0.0) * 3.0;
    let albedo_pen = if enforce_mean_albedo {
        (max_albedo_shift(mean_albedo, target_albedo) - 0.015).max(0.0) * 20.0
    } else {
        0.0
    };
    dist.total + spec_pen + ah_pen + rh_pen + albedo_pen
}

fn eval_candidate(
    spec: &TargetSpec,
    target_albedo: [f64; 3],
    photo_stats: &MaterialStats,
    x: &[f64],
) -> Result<(FittedParams, MaterialStats, MaterialDistance, f64), String> {
    let (params, stats) = calibrate_albedo_gain(spec, target_albedo, x)?;
    let dist = stats.distance(photo_stats);
    let loss = compute_fit_loss(
        &dist,
        stats.mean_albedo,
        target_albedo,
        spec.enforce_mean_albedo,
    );
    Ok((params, stats, dist, loss))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse_args` accepts all documented CLI flags (`--material`,
    /// `--cache-dir`, `--date`, `--check`) and rejects unknown or incomplete
    /// arguments.
    #[test]
    fn parse_args_handles_flags_and_errors() {
        let root = Path::new("/tmp/repo");
        let parsed = parse_args(
            root,
            &[
                "--material".into(),
                "walnut".into(),
                "--cache-dir".into(),
                "/tmp/cache".into(),
                "--date".into(),
                "2026-12-12".into(),
                "--check".into(),
            ],
        )
        .expect("valid args");
        assert_eq!(parsed.only.as_deref(), Some("walnut"));
        assert_eq!(parsed.cache_dir, PathBuf::from("/tmp/cache"));
        assert_eq!(parsed.date, "2026-12-12");
        assert!(parsed.check_only);

        assert!(parse_args(root, &["--bogus".into()]).is_err());
        assert!(parse_args(root, &["--material".into()]).is_err());
        assert!(parse_args(root, &["--date".into()]).is_err());
    }

    /// `compute_fit_loss` penalises spectrum, histogram and mean-albedo drift
    /// above target thresholds while leaving compliant candidates unpenalised.
    #[test]
    fn compute_fit_loss_penalises_threshold_violations() {
        let good = MaterialDistance {
            spectrum: 0.05,
            albedo_hist: [0.02, 0.02, 0.02],
            roughness_hist: 0.01,
            orientation: 0.05,
            normal_slope: 0.03,
            total: 0.04,
        };
        let l_good = compute_fit_loss(&good, [0.5, 0.4, 0.3], [0.5, 0.4, 0.3], true);
        assert!((l_good - good.total).abs() < 1e-12);

        let drifted = compute_fit_loss(&good, [0.6, 0.4, 0.3], [0.5, 0.4, 0.3], true);
        assert!(drifted > l_good + 1.0);

        let bad_spec = MaterialDistance {
            spectrum: 0.15,
            ..good
        };
        assert!(compute_fit_loss(&bad_spec, [0.5; 3], [0.5; 3], false) > bad_spec.total);
    }

    /// `check_recorded` verifies every recorded calibration preset in
    /// `ALL_CALIBRATED` stays within the `±0.02` albedo anchor tolerance.
    #[test]
    fn check_recorded_passes_for_calibrated_presets() {
        check_recorded().expect("recorded presets pass albedo check");
    }
}
