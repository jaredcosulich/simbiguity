//! `xtask gpu-sim-parity`: exports canonical initial states & CPU reference
//! fields from the five grid simulation crates (`simbiguity-waves`,
//! `simbiguity-rivers`, `simbiguity-morphogenesis`, `simbiguity-wildfire`,
//! `simbiguity-optics`), runs the matching WGSL compute shaders in headless
//! Chromium Dawn via `scripts/gpu-sim-parity/runner.js`, and verifies CPU–GPU
//! numerical agreement and mass conservation.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use crate::gpu_sim_parity_fixtures::export_parity_fixtures;

/// Acceptance ceiling for `gpu_ocean_matches_cpu` (relative RMS height difference after 600 steps).
pub const OCEAN_PARITY_MAX_REL_RMS: f64 = 1e-3;

/// Required acceptance ceiling for `gpu_shallow_water_conserves_mass` (relative mass change).
pub const SHALLOW_WATER_MAX_REL_MASS_CHANGE: f64 = 1e-4;

/// Advisory target for `gpu_ocean_1024_step_cost` on a reference hardware GPU (milliseconds).
pub const OCEAN_1024_TARGET_MS: f64 = 1.0;

/// Parity ceiling for Gray–Scott reaction-diffusion activator `v` (relative RMS).
pub const RD_PARITY_MAX_REL_RMS: f64 = 1e-3;

/// Parity ceiling for wildfire `STENCIL_48` arrival times (relative RMS).
pub const WILDFIRE_PARITY_MAX_REL_RMS: f64 = 1e-2;

/// Energy conservation ceiling for GPU atomic caustic accumulation.
pub const CAUSTICS_MAX_REL_ENERGY_ERR: f64 = 1e-3;

/// Acceptance ceiling for `gpu_smoke3d_matches_cpu_laminar` (24x40x24 candle, 15 steps).
pub const SMOKE3D_PARITY_MAX_REL_RMS: f64 = 2e-2;

/// Acceptance ceiling for `gpu_smoke3d_divergence_after_projection` (max |∇·u|, 1/s).
pub const SMOKE3D_MAX_DIVERGENCE: f64 = 1e-3;

/// Acceptance ceiling for `gpu_smoke3d_closed_box_conserves_smoke` (relative smoke drift).
pub const SMOKE3D_MAX_REL_SMOKE_DRIFT: f64 = 1e-3;

/// Acceptance ceiling for `gpu_smoke3d_plume_rise_matches_cpu_64` (relative centroid error).
pub const SMOKE3D_PLUME_RISE_MAX_REL_ERR: f64 = 0.10;

/// Advisory target for `gpu_smoke3d_128_step_ms` on a reference hardware GPU (milliseconds).
pub const SMOKE3D_128_TARGET_MS: f64 = 6.0;

/// Summary metrics returned by headless Chromium Dawn for all GPU compute kernels.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuSimParitySummary {
    pub ocean_rel_rms: f64,
    pub ocean_1024_wall_ms: Option<f64>,
    pub ocean_1024_gpu_ms: Option<f64>,
    pub ocean_1024_software: bool,
    pub sw_rel_mass_change: f64,
    pub sw_rel_rms: f64,
    pub rd_rel_rms: f64,
    pub wildfire_rel_rms: f64,
    pub caustics_rel_energy_err: f64,
    pub caustics_rel_rms: f64,
    pub smoke3d_rel_rms: f64,
    pub smoke3d_replay_diff_bytes: u64,
    pub smoke3d_max_divergence: f64,
    pub smoke3d_rel_smoke_drift: f64,
    pub smoke3d_plume_rise_rel_err: f64,
    pub smoke3d_128_wall_ms: Option<f64>,
    pub smoke3d_128_gpu_ms: Option<f64>,
    pub smoke3d_128_software: bool,
}

/// Computes `rms(actual - expected) / rms(expected)` over equal-length slices.
pub fn relative_rms(actual: &[f64], expected: &[f64]) -> Result<f64, String> {
    if actual.len() != expected.len() || actual.is_empty() {
        return Err(format!(
            "relative_rms dimension mismatch: actual={}, expected={}",
            actual.len(),
            expected.len()
        ));
    }
    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for (&a, &e) in actual.iter().zip(expected.iter()) {
        if !(a.is_finite() && e.is_finite()) {
            return Err("relative_rms encountered non-finite value".into());
        }
        let d = a - e;
        num += d * d;
        den += e * e;
    }
    let rms_err = (num / actual.len() as f64).sqrt();
    let rms_ref = (den / expected.len() as f64).sqrt();
    Ok(if rms_ref > 1e-12 {
        rms_err / rms_ref
    } else {
        rms_err
    })
}

/// Computes `|final_mass - initial_mass| / initial_mass`.
pub fn relative_mass_change(initial_mass: f64, final_mass: f64) -> Result<f64, String> {
    if !(initial_mass.is_finite() && final_mass.is_finite() && initial_mass > 0.0) {
        return Err(format!(
            "invalid masses: initial={initial_mass}, final={final_mass}"
        ));
    }
    Ok((final_mass - initial_mass).abs() / initial_mass)
}

/// Validates acceptance thresholds on a parsed `GpuSimParitySummary`.
pub fn check_parity_acceptance(s: &GpuSimParitySummary) -> Result<(), String> {
    if !(s.ocean_rel_rms.is_finite() && s.ocean_rel_rms <= OCEAN_PARITY_MAX_REL_RMS) {
        return Err(format!(
            "gpu_ocean_matches_cpu failed: rel_rms={:.6e} > {:.6e}",
            s.ocean_rel_rms, OCEAN_PARITY_MAX_REL_RMS
        ));
    }
    if !(s.sw_rel_mass_change.is_finite()
        && s.sw_rel_mass_change <= SHALLOW_WATER_MAX_REL_MASS_CHANGE)
    {
        return Err(format!(
            "gpu_shallow_water_conserves_mass failed: rel_mass_change={:.6e} > {:.6e}",
            s.sw_rel_mass_change, SHALLOW_WATER_MAX_REL_MASS_CHANGE
        ));
    }
    if !(s.rd_rel_rms.is_finite() && s.rd_rel_rms <= RD_PARITY_MAX_REL_RMS) {
        return Err(format!(
            "gpu reaction-diffusion parity failed: rel_rms={:.6e} > {:.6e}",
            s.rd_rel_rms, RD_PARITY_MAX_REL_RMS
        ));
    }
    if !(s.wildfire_rel_rms.is_finite() && s.wildfire_rel_rms <= WILDFIRE_PARITY_MAX_REL_RMS) {
        return Err(format!(
            "gpu wildfire parity failed: rel_rms={:.6e} > {:.6e}",
            s.wildfire_rel_rms, WILDFIRE_PARITY_MAX_REL_RMS
        ));
    }
    if !(s.caustics_rel_energy_err.is_finite()
        && s.caustics_rel_energy_err <= CAUSTICS_MAX_REL_ENERGY_ERR)
    {
        return Err(format!(
            "gpu caustics energy conservation failed: rel_err={:.6e} > {:.6e}",
            s.caustics_rel_energy_err, CAUSTICS_MAX_REL_ENERGY_ERR
        ));
    }
    if !(s.smoke3d_rel_rms.is_finite() && s.smoke3d_rel_rms <= SMOKE3D_PARITY_MAX_REL_RMS) {
        return Err(format!(
            "gpu_smoke3d_matches_cpu_laminar failed: rel_rms={:.6e} > {:.6e}",
            s.smoke3d_rel_rms, SMOKE3D_PARITY_MAX_REL_RMS
        ));
    }
    if s.smoke3d_replay_diff_bytes != 0 {
        return Err(format!(
            "gpu_smoke3d_replay_bit_identical failed: diff_bytes={} != 0",
            s.smoke3d_replay_diff_bytes
        ));
    }
    if !(s.smoke3d_max_divergence.is_finite() && s.smoke3d_max_divergence <= SMOKE3D_MAX_DIVERGENCE)
    {
        return Err(format!(
            "gpu_smoke3d_divergence_after_projection failed: max_div={:.6e} > {:.6e}",
            s.smoke3d_max_divergence, SMOKE3D_MAX_DIVERGENCE
        ));
    }
    if !(s.smoke3d_rel_smoke_drift.is_finite()
        && s.smoke3d_rel_smoke_drift <= SMOKE3D_MAX_REL_SMOKE_DRIFT)
    {
        return Err(format!(
            "gpu_smoke3d_closed_box_conserves_smoke failed: rel_drift={:.6e} > {:.6e}",
            s.smoke3d_rel_smoke_drift, SMOKE3D_MAX_REL_SMOKE_DRIFT
        ));
    }
    if !(s.smoke3d_plume_rise_rel_err.is_finite()
        && s.smoke3d_plume_rise_rel_err <= SMOKE3D_PLUME_RISE_MAX_REL_ERR)
    {
        return Err(format!(
            "gpu_smoke3d_plume_rise_matches_cpu_64 failed: rel_err={:.6e} > {:.6e}",
            s.smoke3d_plume_rise_rel_err, SMOKE3D_PLUME_RISE_MAX_REL_ERR
        ));
    }
    Ok(())
}

/// Extracts a numeric JSON field `key` inside section `section` from runner output.
fn extract_section_f64(json: &str, section: &str, key: &str) -> Result<f64, String> {
    let sec_pat = format!("\"{section}\"");
    let sec_start = json
        .find(&sec_pat)
        .ok_or_else(|| format!("missing JSON section `{section}`"))?;
    let rest = &json[sec_start..];
    let key_pat = format!("\"{key}\"");
    let key_pos = rest
        .find(&key_pat)
        .ok_or_else(|| format!("missing JSON key `{section}.{key}`"))?;
    let after = &rest[key_pos + key_pat.len()..];
    let colon = after
        .find(':')
        .ok_or_else(|| format!("malformed JSON key `{section}.{key}`"))?;
    let val_str = after[colon + 1..].trim_start();
    let end = val_str
        .find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+' | 'e' | 'E'))
        .unwrap_or(val_str.len());
    val_str[..end]
        .parse::<f64>()
        .map_err(|e| format!("parsing `{section}.{key}`=`{}`: {e}", &val_str[..end]))
}

/// Parses the JSON stdout written by `scripts/gpu-sim-parity/runner.js`.
pub fn parse_runner_summary(json: &str) -> Result<GpuSimParitySummary, String> {
    let sw_init = extract_section_f64(json, "shallowWater", "initialMass")?;
    let sw_final = extract_section_f64(json, "shallowWater", "finalMass")?;
    let software = json.contains("\"software\": true");
    Ok(GpuSimParitySummary {
        ocean_rel_rms: extract_section_f64(json, "ocean", "relRms")?,
        ocean_1024_wall_ms: extract_section_f64(json, "ocean1024", "wallMsPerStep").ok(),
        ocean_1024_gpu_ms: extract_section_f64(json, "ocean1024", "gpuTimestampMs").ok(),
        ocean_1024_software: software,
        sw_rel_mass_change: relative_mass_change(sw_init, sw_final)?,
        sw_rel_rms: extract_section_f64(json, "shallowWater", "relRms")?,
        rd_rel_rms: extract_section_f64(json, "reactionDiffusion", "relRms")?,
        wildfire_rel_rms: extract_section_f64(json, "wildfire", "relRms")?,
        caustics_rel_energy_err: extract_section_f64(json, "caustics", "relEnergyErr")?,
        caustics_rel_rms: extract_section_f64(json, "caustics", "relRms")?,
        smoke3d_rel_rms: extract_section_f64(json, "smoke3d", "laminarRelRms")?,
        smoke3d_replay_diff_bytes: extract_section_f64(json, "smoke3d", "replayDiffBytes")? as u64,
        smoke3d_max_divergence: extract_section_f64(json, "smoke3d", "maxDivergence")?,
        smoke3d_rel_smoke_drift: extract_section_f64(json, "smoke3d", "closedBoxRelDrift")?,
        smoke3d_plume_rise_rel_err: extract_section_f64(json, "smoke3d", "plumeRiseRelErr")?,
        smoke3d_128_wall_ms: extract_section_f64(json, "smoke3d128", "wallMsPerStep").ok(),
        smoke3d_128_gpu_ms: extract_section_f64(json, "smoke3d128", "gpuTimestampMs").ok(),
        smoke3d_128_software: software,
    })
}

/// Formats a concise diagnostic table including advisory GPU timing targets.
pub fn format_parity_report(s: &GpuSimParitySummary) -> String {
    let bench = match (s.ocean_1024_gpu_ms, s.ocean_1024_wall_ms) {
        (Some(g), Some(w)) => format!(
            "{g:.3} ms GPU timestamp / {w:.2} ms wall (target <= {OCEAN_1024_TARGET_MS:.1} ms on ref hardware; software={})",
            s.ocean_1024_software
        ),
        (None, Some(w)) => format!(
            "{w:.2} ms wall (target <= {OCEAN_1024_TARGET_MS:.1} ms on ref hardware; software={})",
            s.ocean_1024_software
        ),
        _ => "skipped".into(),
    };
    let smoke_bench = match (s.smoke3d_128_gpu_ms, s.smoke3d_128_wall_ms) {
        (Some(g), Some(w)) => format!(
            "{g:.3} ms GPU timestamp / {w:.2} ms wall (target <= {SMOKE3D_128_TARGET_MS:.1} ms on ref hardware; software={})",
            s.smoke3d_128_software
        ),
        (None, Some(w)) => format!(
            "{w:.2} ms wall (target <= {SMOKE3D_128_TARGET_MS:.1} ms on ref hardware; software={})",
            s.smoke3d_128_software
        ),
        _ => "skipped".into(),
    };
    format!(
        "gpu_ocean_matches_cpu: rel_rms={:.3e} (limit <= {:.0e})\n\
         gpu_shallow_water_conserves_mass: rel_mass_change={:.3e} (limit <= {:.0e}), depth_rel_rms={:.3e}\n\
         gpu_ocean_1024_step_cost: {bench}\n\
         gpu_reaction_diffusion_matches_cpu: rel_rms={:.3e}\n\
         gpu_wildfire_matches_cpu: rel_rms={:.3e}\n\
         gpu_caustics_matches_cpu: energy_err={:.3e}, irrad_rel_rms={:.3e}\n\
         gpu_smoke3d_matches_cpu_laminar: rel_rms={:.3e} (limit <= {:.0e})\n\
         gpu_smoke3d_replay_bit_identical: diff_bytes={}\n\
         gpu_smoke3d_divergence_after_projection: max_div={:.3e} (limit <= {:.0e})\n\
         gpu_smoke3d_closed_box_conserves_smoke: rel_drift={:.3e} (limit <= {:.0e})\n\
         gpu_smoke3d_plume_rise_matches_cpu_64: rel_err={:.3e} (limit <= {:.2})\n\
         gpu_smoke3d_128_step_ms: {smoke_bench}",
        s.ocean_rel_rms,
        OCEAN_PARITY_MAX_REL_RMS,
        s.sw_rel_mass_change,
        SHALLOW_WATER_MAX_REL_MASS_CHANGE,
        s.sw_rel_rms,
        s.rd_rel_rms,
        s.wildfire_rel_rms,
        s.caustics_rel_energy_err,
        s.caustics_rel_rms,
        s.smoke3d_rel_rms,
        SMOKE3D_PARITY_MAX_REL_RMS,
        s.smoke3d_replay_diff_bytes,
        s.smoke3d_max_divergence,
        SMOKE3D_MAX_DIVERGENCE,
        s.smoke3d_rel_smoke_drift,
        SMOKE3D_MAX_REL_SMOKE_DRIFT,
        s.smoke3d_plume_rise_rel_err,
        SMOKE3D_PLUME_RISE_MAX_REL_ERR,
    )
}

/// CLI entry point for `cargo run -p xtask -- gpu-sim-parity [--out <json>] [--export-only <dir>] [--no-bench]`.
pub fn run(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut export_only: Option<PathBuf> = None;
    let mut out_json: Option<PathBuf> = None;
    let mut no_bench = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--export-only" => {
                i += 1;
                export_only = Some(PathBuf::from(
                    args.get(i).ok_or("--export-only requires a directory")?,
                ));
            }
            "--out" => {
                i += 1;
                out_json = Some(PathBuf::from(
                    args.get(i).ok_or("--out requires a file path")?,
                ));
            }
            "--no-bench" => {
                no_bench = true;
            }
            other => return Err(format!("unknown gpu-sim-parity argument `{other}`")),
        }
        i += 1;
    }

    if let Some(dir) = export_only {
        export_parity_fixtures(&dir)?;
        eprintln!("gpu-sim-parity: exported CPU fixtures to {}", dir.display());
        return Ok(());
    }

    let tmp_dir =
        std::env::temp_dir().join(format!("simbiguity-gpu-sim-parity-{}", std::process::id()));
    export_parity_fixtures(&tmp_dir)?;

    let runner = repo_root.join("scripts/gpu-sim-parity/runner.js");
    let mut cmd = Command::new("node");
    cmd.current_dir(repo_root)
        .arg(&runner)
        .arg("--fixtures")
        .arg(&tmp_dir);
    if let Some(ref p) = out_json {
        cmd.arg("--out").arg(p);
    }
    if no_bench {
        cmd.arg("--no-bench");
    }

    let output = cmd
        .output()
        .map_err(|e| format!("spawning {}: {e}", runner.display()))?;
    let _ = fs::remove_dir_all(&tmp_dir);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!("gpu-sim-parity runner failed:\n{stderr}{stdout}"));
    }
    let stdout_text = if let Some(ref p) = out_json {
        fs::read_to_string(p).map_err(|e| format!("reading {}: {e}", p.display()))?
    } else {
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let summary = parse_runner_summary(&stdout_text)?;
    check_parity_acceptance(&summary)?;
    eprintln!("{}", format_parity_report(&summary));
    if out_json.is_none() {
        print!("{stdout_text}");
    }
    // Sanity-check relative_rms helper against self-consistency.
    let _ = relative_rms(&[1.0], &[1.0])?;
    Ok(())
}

#[cfg(test)]
#[path = "gpu_sim_parity_tests.rs"]
mod tests;
