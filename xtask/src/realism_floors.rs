//! Floor-file parsing and per-demo regression gate checks for
//! `site/realism-floor.txt`.

use std::collections::{BTreeMap, HashMap};

use crate::realism_demos::RealismScore;

/// Parsed ceiling limits for one demo from `site/realism-floor.txt`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DemoFloor {
    pub max_flip: Option<f64>,
    pub max_delta_e: Option<f64>,
    pub max_gap: Option<f64>,
    pub max_log_rmse: Option<f64>,
    pub max_clipped: Option<f64>,
    pub max_crushed: Option<f64>,
    pub max_untextured: Option<f64>,
    pub max_lights_without_shadow: Option<usize>,
    pub max_floating_objects: Option<usize>,
    pub max_detail_energy: Option<f64>,
    pub max_temporal_stability: Option<f64>,
    pub max_unlit: Option<f64>,
    pub max_constant_ambient: Option<f64>,
    pub max_texture_repetition: Option<f64>,
}

fn parse_f64_limit(val_str: &str, metric: &str, lineno: usize) -> Result<f64, String> {
    let parsed = val_str
        .parse::<f64>()
        .map_err(|_| format!("line {}: invalid {metric} limit `{val_str}`", lineno + 1))?;
    if !parsed.is_finite() || parsed < 0.0 {
        return Err(format!(
            "line {}: invalid {metric} limit `{val_str}`",
            lineno + 1
        ));
    }
    Ok(parsed)
}

fn parse_usize_limit(val_str: &str, metric: &str, lineno: usize) -> Result<usize, String> {
    val_str
        .parse::<usize>()
        .map_err(|_| format!("line {}: invalid {metric} limit `{val_str}`", lineno + 1))
}

/// Parses `site/realism-floor.txt` lines of the form `<demo> <metric> <limit>`.
///
/// Mirrors `xtask/src/bench.rs::parse_budget`: blank lines and `#` comments
/// are ignored; invalid numbers or unknown metric names return an error.
pub fn parse_floors(content: &str) -> Result<BTreeMap<String, DemoFloor>, String> {
    let mut map: BTreeMap<String, DemoFloor> = BTreeMap::new();
    for (lineno, raw) in content.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(format!(
                "line {}: expected `<demo> <metric> <limit>`, got `{line}`",
                lineno + 1
            ));
        }
        let (demo, metric, val_str) = (parts[0], parts[1], parts[2]);
        let entry = map.entry(demo.to_string()).or_default();
        match metric {
            "flip" => entry.max_flip = Some(parse_f64_limit(val_str, metric, lineno)?),
            "deltaE" => entry.max_delta_e = Some(parse_f64_limit(val_str, metric, lineno)?),
            "gap" => entry.max_gap = Some(parse_f64_limit(val_str, metric, lineno)?),
            "log_rmse" => entry.max_log_rmse = Some(parse_f64_limit(val_str, metric, lineno)?),
            "clipped" => entry.max_clipped = Some(parse_f64_limit(val_str, metric, lineno)?),
            "crushed" => entry.max_crushed = Some(parse_f64_limit(val_str, metric, lineno)?),
            "untextured" => entry.max_untextured = Some(parse_f64_limit(val_str, metric, lineno)?),
            "lights_without_shadow" => {
                entry.max_lights_without_shadow = Some(parse_usize_limit(val_str, metric, lineno)?);
            }
            "floating_objects" => {
                entry.max_floating_objects = Some(parse_usize_limit(val_str, metric, lineno)?);
            }
            "detail_energy" => {
                entry.max_detail_energy = Some(parse_f64_limit(val_str, metric, lineno)?);
            }
            "temporal_stability" => {
                entry.max_temporal_stability = Some(parse_f64_limit(val_str, metric, lineno)?);
            }
            "unlit" => entry.max_unlit = Some(parse_f64_limit(val_str, metric, lineno)?),
            "constant_ambient" => {
                entry.max_constant_ambient = Some(parse_f64_limit(val_str, metric, lineno)?);
            }
            "texture_repetition" => {
                entry.max_texture_repetition = Some(parse_f64_limit(val_str, metric, lineno)?);
            }
            other => {
                return Err(format!(
                    "line {}: unknown realism metric `{other}`",
                    lineno + 1
                ));
            }
        }
    }
    Ok(map)
}

fn check_f64_ceiling(
    slug: &str,
    label: &str,
    value: f64,
    limit: Option<f64>,
    failures: &mut Vec<String>,
) {
    if let Some(max_allowed) = limit {
        if value > max_allowed {
            failures.push(format!(
                "{slug}: {label} {value:.4} exceeds floor {max_allowed:.4}"
            ));
        }
    }
}

/// Checks one demo's measured [`RealismScore`] against its [`DemoFloor`].
pub fn check_single_demo_floor(
    slug: &str,
    floor: &DemoFloor,
    score: &RealismScore,
    failures: &mut Vec<String>,
) {
    check_f64_ceiling(slug, "FLIP", score.flip_mean, floor.max_flip, failures);
    check_f64_ceiling(slug, "clipped", score.clipped, floor.max_clipped, failures);
    check_f64_ceiling(slug, "crushed", score.crushed, floor.max_crushed, failures);
    check_f64_ceiling(
        slug,
        "untextured",
        score.untextured,
        floor.max_untextured,
        failures,
    );
    check_f64_ceiling(
        slug,
        "detail_energy",
        score.detail_energy,
        floor.max_detail_energy,
        failures,
    );
    if let Some(stability) = score.temporal_stability {
        check_f64_ceiling(
            slug,
            "temporal_stability",
            stability,
            floor.max_temporal_stability,
            failures,
        );
    }
    check_f64_ceiling(slug, "unlit", score.unlit, floor.max_unlit, failures);
    check_f64_ceiling(
        slug,
        "constant_ambient",
        score.constant_ambient,
        floor.max_constant_ambient,
        failures,
    );
    check_f64_ceiling(
        slug,
        "texture_repetition",
        score.texture_repetition,
        floor.max_texture_repetition,
        failures,
    );
    if let Some(limit) = floor.max_lights_without_shadow {
        if score.lights_without_shadow > limit {
            failures.push(format!(
                "{slug}: lights_without_shadow {} exceeds floor {}",
                score.lights_without_shadow, limit
            ));
        }
    }
    if let Some(limit) = floor.max_floating_objects {
        if score.floating_objects > limit {
            failures.push(format!(
                "{slug}: floating_objects {} exceeds floor {}",
                score.floating_objects, limit
            ));
        }
    }
}

/// Checks measured [`RealismScore`]s against parsed floors. Returns `Ok(())`
/// when every configured floor passes, or `Err` listing every failure.
pub fn check_floors(
    floors: &BTreeMap<String, DemoFloor>,
    scores: &[RealismScore],
) -> Result<(), String> {
    let by_slug: HashMap<&str, &RealismScore> =
        scores.iter().map(|s| (s.slug.as_str(), s)).collect();
    let mut failures = Vec::new();

    for (slug, floor) in floors {
        let Some(score) = by_slug.get(slug.as_str()) else {
            failures.push(format!("missing realism score for demo `{slug}`"));
            continue;
        };
        check_single_demo_floor(slug, floor, score, &mut failures);
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}
