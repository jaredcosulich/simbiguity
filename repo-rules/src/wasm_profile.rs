//! Release-profile optimisation overrides, Fat-LTO build contract checks, and
//! WASM speedup/size-growth helpers.
//!
//! Keeps hot simulation crates and hot `cdylib` bridges compiled at
//! `opt-level = 3` (with `strip = true` on bridge overrides so Cargo does not
//! downgrade `-C strip=symbols` to `-C strip=debuginfo` and leak `custom:name`
//! sections), and verifies `scripts/build-site.sh` drives real Fat LTO via
//! `cargo rustc --lib --crate-type cdylib` with post-build LTO artifact checks.

use std::collections::BTreeMap;

use crate::wasm_budget::{allowance_sum, BudgetAllowance};

/// Simulation crates that must carry `[profile.release.package.<crate>]` with
/// `opt-level = 3` in the workspace `Cargo.toml`.
pub const HOT_SIM_CRATES: &[&str] = &[
    "simbiguity-aeolian",
    "simbiguity-avalanche",
    "simbiguity-flocks",
    "simbiguity-fluids",
    "simbiguity-glaciers",
    "simbiguity-hurricanes",
    "simbiguity-ice",
    "simbiguity-lava",
    "simbiguity-math",
    "simbiguity-morphogenesis",
    "simbiguity-optics",
    "simbiguity-physics",
    "simbiguity-quakes",
    "simbiguity-rhythms",
    "simbiguity-rivers",
    "simbiguity-surf",
    "simbiguity-terrain",
    "simbiguity-waves",
    "simbiguity-wind",
];

/// Hot WASM `cdylib` bridges that must carry `opt-level = 3` AND `strip = true`
/// so Fat LTO runs its post-link pipeline at `-O3` without leaking unstripped
/// `custom:name` sections.
pub const HOT_WASM_BRIDGES: &[&str] = &[
    "simbiguity-waves-wasm",
    "simbiguity-fluids-wasm",
    "simbiguity-surf-wasm",
    "simbiguity-ice-wasm",
    "simbiguity-avalanche-wasm",
    "simbiguity-rivers-wasm",
    "simbiguity-lava-wasm",
];

/// Minimum SIMD instruction counts (`f32x4`/`f64x2`/`i32x4`/`v128`) enforced by
/// `scripts/build-site.sh --check-lto` on the shipped hot `.simd.wasm` bridges.
pub const HOT_BRIDGE_SIMD_FLOORS: &[(&str, usize)] = &[
    ("simbiguity_waves_wasm.simd.wasm", 1000),
    ("simbiguity_fluids_wasm.simd.wasm", 2500),
    ("simbiguity_surf_wasm.simd.wasm", 1200),
    ("simbiguity_ice_wasm.simd.wasm", 1000),
    ("simbiguity_avalanche_wasm.simd.wasm", 900),
    ("simbiguity_rivers_wasm.simd.wasm", 1000),
    ("simbiguity_lava_wasm.simd.wasm", 800),
];

/// Parsed `[profile.release.package.<crate>]` fields from a root `Cargo.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PackageProfileOverride {
    /// Raw `opt-level` value (e.g. `"3"` or `"z"`), quotes stripped.
    pub opt_level: Option<String>,
    /// Raw `strip` value (e.g. `"true"` or `"debuginfo"`), quotes stripped.
    pub strip: Option<String>,
}

/// Parsed `[profile.release]` defaults and `[profile.release.package.*]`
/// overrides from a workspace `Cargo.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReleaseProfileConfig {
    /// Workspace `[profile.release] opt-level` value, quotes stripped.
    pub opt_level: Option<String>,
    /// Workspace `[profile.release] lto` value, quotes stripped.
    pub lto: Option<String>,
    /// Workspace `[profile.release] strip` value, quotes stripped.
    pub strip: Option<String>,
    /// Per-package overrides keyed by crate name.
    pub packages: BTreeMap<String, PackageProfileOverride>,
}

/// Per-bridge WASM byte growth summary against a pre-change baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeGrowthReport {
    /// Artifact filename (e.g. `simbiguity_waves_wasm.wasm`).
    pub artifact: String,
    /// Pre-change size in bytes.
    pub before_bytes: u64,
    /// Post-change size in bytes.
    pub after_bytes: u64,
    /// Signed byte delta (`after_bytes - before_bytes`).
    pub delta_bytes: i64,
    /// Percentage growth (`(after - before) / before * 100.0`).
    pub growth_pct: f64,
    /// Whether `growth_pct` exceeds the caller's advisory ceiling.
    pub exceeds_advisory: bool,
}

/// Strips an inline `# ...` comment outside quotes and trims whitespace.
fn strip_toml_comment(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return line[..idx].trim(),
            _ => {}
        }
    }
    line.trim()
}

/// Parses a `key = value` TOML assignment, stripping surrounding double quotes
/// from the value.
fn parse_key_value(line: &str) -> Option<(&str, String)> {
    let (key, val) = line.split_once('=')?;
    let key = key.trim();
    let val = val.trim().trim_matches('"').to_string();
    (!key.is_empty() && !val.is_empty()).then_some((key, val))
}

/// Parses `[profile.release]` and all `[profile.release.package.<crate>]`
/// sections from a workspace `Cargo.toml`.
pub fn parse_release_profile(manifest: &str) -> ReleaseProfileConfig {
    enum Section {
        Other,
        Release,
        ReleasePackage(String),
    }

    let mut cfg = ReleaseProfileConfig::default();
    let mut section = Section::Other;

    for raw_line in manifest.lines() {
        let line = strip_toml_comment(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let header = line[1..line.len() - 1].trim();
            section = if header == "profile.release" {
                Section::Release
            } else if let Some(pkg) = header.strip_prefix("profile.release.package.") {
                let pkg_name = pkg.trim().trim_matches('"').to_string();
                cfg.packages.entry(pkg_name.clone()).or_default();
                Section::ReleasePackage(pkg_name)
            } else {
                Section::Other
            };
            continue;
        }

        let Some((key, val)) = parse_key_value(line) else {
            continue;
        };
        match &section {
            Section::Release => match key {
                "opt-level" => cfg.opt_level = Some(val),
                "lto" => cfg.lto = Some(val),
                "strip" => cfg.strip = Some(val),
                _ => {}
            },
            Section::ReleasePackage(pkg) => {
                let entry = cfg.packages.entry(pkg.clone()).or_default();
                match key {
                    "opt-level" => entry.opt_level = Some(val),
                    "strip" => entry.strip = Some(val),
                    _ => {}
                }
            }
            Section::Other => {}
        }
    }

    cfg
}

/// Returns `true` when a TOML `strip` setting strips symbols (`true` or `symbols`).
fn is_symbols_stripped(val: Option<&str>) -> bool {
    matches!(val, Some("true") | Some("symbols"))
}

/// Validates workspace-level `[profile.release]` defaults (`opt-level = "z"`,
/// Fat LTO, and symbol stripping).
fn check_release_defaults(cfg: &ReleaseProfileConfig, violations: &mut Vec<String>) {
    if cfg.opt_level.as_deref() != Some("z") {
        violations.push(format!(
            "[profile.release] must set opt-level = \"z\" (got {:?})",
            cfg.opt_level
        ));
    }
    if cfg.lto.as_deref() != Some("true") && cfg.lto.as_deref() != Some("fat") {
        violations.push(format!(
            "[profile.release] must enable Fat LTO (lto = true, got {:?})",
            cfg.lto
        ));
    }
    if !is_symbols_stripped(cfg.strip.as_deref()) {
        violations.push(format!(
            "[profile.release] must set strip = true (got {:?})",
            cfg.strip
        ));
    }
}

/// Validates every required hot WASM bridge carries `opt-level = 3` and
/// `strip = true`, and rejects any other `*-wasm` release override that omits
/// `strip = true`.
fn check_wasm_bridge_overrides(
    cfg: &ReleaseProfileConfig,
    hot_wasm_bridges: &[&str],
    violations: &mut Vec<String>,
) {
    for &bridge in hot_wasm_bridges {
        match cfg.packages.get(bridge) {
            Some(ov) => {
                if ov.opt_level.as_deref() != Some("3") {
                    violations.push(format!(
                        "[profile.release.package.{bridge}] must set opt-level = 3 (got {:?})",
                        ov.opt_level
                    ));
                }
                if !is_symbols_stripped(ov.strip.as_deref()) {
                    violations.push(format!(
                        "[profile.release.package.{bridge}] must repeat strip = true to avoid unstripped custom:name sections (got {:?})",
                        ov.strip
                    ));
                }
            }
            None => violations.push(format!(
                "missing [profile.release.package.{bridge}] opt-level = 3 + strip = true override"
            )),
        }
    }

    for (pkg, ov) in &cfg.packages {
        if pkg.ends_with("-wasm")
            && !is_symbols_stripped(ov.strip.as_deref())
            && !hot_wasm_bridges.contains(&pkg.as_str())
        {
            violations.push(format!(
                "[profile.release.package.{pkg}] omits strip = true (Cargo would leave an unstripped custom:name section)"
            ));
        }
    }
}

/// Validates workspace `[profile.release]` defaults (`opt-level = "z"`,
/// `lto = true`, `strip = true`), every hot simulation crate's `opt-level = 3`
/// override, every hot WASM bridge's `opt-level = 3` + `strip = true` override,
/// and the general invariant that no `*-wasm` release override omits
/// `strip = true`.
pub fn check_hot_profile_overrides(
    manifest: &str,
    hot_sim_crates: &[&str],
    hot_wasm_bridges: &[&str],
) -> Vec<String> {
    let cfg = parse_release_profile(manifest);
    let mut violations = Vec::new();
    check_release_defaults(&cfg, &mut violations);

    for &krate in hot_sim_crates {
        match cfg.packages.get(krate) {
            Some(ov) if ov.opt_level.as_deref() == Some("3") => {}
            Some(ov) => violations.push(format!(
                "[profile.release.package.{krate}] must set opt-level = 3 (got {:?})",
                ov.opt_level
            )),
            None => violations.push(format!(
                "missing [profile.release.package.{krate}] opt-level = 3 override"
            )),
        }
    }

    check_wasm_bridge_overrides(&cfg, hot_wasm_bridges, &mut violations);
    violations
}

/// Verifies `scripts/build-site.sh` activates real Fat LTO via
/// `cargo rustc --lib --crate-type cdylib`, exposes `--check-lto`, runs
/// post-build LTO verification, checks custom `name` section stripping, and
/// enforces every `(artifact, min_ops)` SIMD floor.
pub fn check_build_site_lto_contract(
    build_script: &str,
    hot_bridge_floors: &[(&str, usize)],
) -> Vec<String> {
    let mut violations = Vec::new();

    if !build_script.contains("cargo rustc")
        || !build_script.contains("--lib")
        || !build_script.contains("--crate-type cdylib")
    {
        violations.push(
            "scripts/build-site.sh must invoke `cargo rustc ... --lib --crate-type cdylib` so Fat LTO runs on cdylib+rlib bridges"
                .to_string(),
        );
    }

    if !build_script.contains("--check-lto") {
        violations.push("scripts/build-site.sh must support `--check-lto`".to_string());
    }

    if !build_script.contains("check_lto_artifacts") {
        violations.push(
            "scripts/build-site.sh must run `check_lto_artifacts` during normal builds".to_string(),
        );
    }

    if !build_script.contains("$2 == \"name\"") {
        violations.push(
            "scripts/build-site.sh must reject unstripped custom `name` sections".to_string(),
        );
    }

    for &(artifact, min_ops) in hot_bridge_floors {
        let token = format!("{artifact}:{min_ops}");
        if !build_script.contains(&token) {
            violations.push(format!(
                "scripts/build-site.sh is missing SIMD floor `{token}`"
            ));
        }
    }

    violations
}

/// Computes `before_ms / after_ms` speedup ratio, rejecting non-finite or
/// non-positive durations.
pub fn compute_speedup_ratio(before_ms: f64, after_ms: f64) -> Result<f64, String> {
    if !before_ms.is_finite() || before_ms <= 0.0 {
        return Err(format!(
            "before_ms must be finite and positive (got {before_ms})"
        ));
    }
    if !after_ms.is_finite() || after_ms <= 0.0 {
        return Err(format!(
            "after_ms must be finite and positive (got {after_ms})"
        ));
    }
    Ok(before_ms / after_ms)
}

/// Computes percentage size growth `((after - before) / before) * 100.0`,
/// rejecting a zero `before_bytes` baseline.
pub fn compute_bridge_size_growth_pct(before_bytes: u64, after_bytes: u64) -> Result<f64, String> {
    if before_bytes == 0 {
        return Err("before_bytes must be positive".to_string());
    }
    let delta = after_bytes as f64 - before_bytes as f64;
    Ok((delta / before_bytes as f64) * 100.0)
}

/// Derives an effective per-bridge baseline byte count by adding any approved
/// per-feature allowances for `artifact` from `site/pkg-budget/allowances/`
/// onto `base_bytes` using saturating arithmetic.
pub fn derive_bridge_baseline(
    artifact: &str,
    base_bytes: u64,
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
) -> u64 {
    let extra = allowances
        .get(artifact)
        .map_or(0, |items| allowance_sum(items));
    base_bytes.saturating_add(extra)
}

/// Evaluates per-bridge WASM byte deltas and percentage growth against
/// `advisory_max_pct`, flagging any bridge whose growth exceeds the advisory
/// ceiling.
pub fn evaluate_bridge_size_growth(
    pairs: &[(&str, u64, u64)],
    advisory_max_pct: f64,
) -> Result<Vec<BridgeGrowthReport>, String> {
    if !advisory_max_pct.is_finite() || advisory_max_pct < 0.0 {
        return Err(format!(
            "advisory_max_pct must be finite and non-negative (got {advisory_max_pct})"
        ));
    }
    let mut reports = Vec::with_capacity(pairs.len());
    for &(artifact, before_bytes, after_bytes) in pairs {
        let growth_pct = compute_bridge_size_growth_pct(before_bytes, after_bytes)
            .map_err(|e| format!("{artifact}: {e}"))?;
        let delta_bytes = after_bytes as i64 - before_bytes as i64;
        reports.push(BridgeGrowthReport {
            artifact: artifact.to_string(),
            before_bytes,
            after_bytes,
            delta_bytes,
            growth_pct,
            exceeds_advisory: growth_pct > advisory_max_pct,
        });
    }
    Ok(reports)
}

#[cfg(test)]
#[path = "wasm_profile_tests.rs"]
mod tests;
