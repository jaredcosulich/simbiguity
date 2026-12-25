//! Real-world / ground-truth validation manifest pin check for
//! `crates/simbiguity-reference/validation/lamp_wall_live_matches_reference.toml`.

use simbiguity_reference::ground_truth::evaluate_lamp_wall;

const LAMP_WALL_MANIFEST: &str =
    include_str!("../validation/lamp_wall_live_matches_reference.toml");

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

/// Verifies that `validation/lamp_wall_live_matches_reference.toml`'s pinned
/// `measured` wall mean relative error matches `evaluate_lamp_wall(96, 96, 16, 42)`
/// and stays within the 3% target ceiling.
#[test]
fn lamp_wall_validation_manifest_pin_matches() {
    let report = evaluate_lamp_wall(96, 96, 16, 42);
    assert!(
        report.wall_mean_rel_err <= 0.03,
        "lamp-wall live vs reference wall mean rel err {:.6} exceeds 0.03",
        report.wall_mean_rel_err
    );
    let pinned = parse_pinned_measured(LAMP_WALL_MANIFEST);
    let rel_pin = (report.wall_mean_rel_err - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in lamp_wall_live_matches_reference.toml: computed={:.15}, pinned={:.15}",
        report.wall_mean_rel_err,
        pinned
    );
}
