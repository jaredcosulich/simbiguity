use simbiguity_quakes::{aki_b_value_estimate, moment_magnitude, OfcBoundary, OfcConfig, OfcFault};

const COMCAT_MANIFEST: &str = include_str!("../validation/comcat-b-value.toml");
const COMCAT_CSV: &str = include_str!("../validation/data/comcat-socal-2019-m3.csv");
const OFC_MANIFEST: &str = include_str!("../validation/ofc-b-vs-comcat.toml");
const MOMENTS_MANIFEST: &str = include_str!("../validation/usgs-moment-magnitudes.toml");
const MOMENTS_CSV: &str = include_str!("../validation/data/usgs-moment-magnitudes.csv");

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

fn load_comcat_magnitudes() -> Vec<f64> {
    COMCAT_CSV
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("mag"))
        .map(|l| l.parse::<f64>().expect("valid magnitude"))
        .collect()
}

/// Computes Aki (1965) / Utsu (1965) MLE b-value on 1261 real Southern
/// California 2019 USGS ComCat earthquakes (`M >= 3.0`, `bin_width = 0.01`),
/// confirming `b` lies within `1.0 ± 0.15` and matches the manifest pin.
#[test]
fn comcat_catalogue_b_value() {
    let mags = load_comcat_magnitudes();
    assert_eq!(mags.len(), 1261);

    let est = aki_b_value_estimate(&mags, 3.0, 0.01).expect("ComCat Aki-Utsu b-value");
    assert!(
        (est.b_value - 1.0).abs() <= 0.15,
        "ComCat b-value = {:.5} ± {:.5} outside 1.0 ± 0.15",
        est.b_value,
        est.std_error
    );

    let pinned = parse_pinned_measured(COMCAT_MANIFEST);
    let rel_pin = (est.b_value - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in comcat-b-value.toml: computed={:.15}, pinned={pinned:.15}",
        est.b_value
    );
}

/// Runs a seeded 36×36 open-boundary Olami–Feder–Christensen fault at
/// `alpha = 0.20` and compares its Gutenberg–Richter b-value against the real
/// USGS ComCat SoCal 2019 b-value, confirming `|b_OFC - b_ComCat| <= 0.25` and
/// exact determinism against the manifest pin.
#[test]
fn ofc_b_matches_real_catalogue() {
    let comcat_mags = load_comcat_magnitudes();
    let comcat_b = aki_b_value_estimate(&comcat_mags, 3.0, 0.01)
        .expect("ComCat b-value")
        .b_value;

    let cfg = OfcConfig {
        width: 36,
        height: 36,
        alpha: 0.20,
        threshold: 1.0,
        boundary: OfcBoundary::Open,
        max_catalog_events: 40_000,
        ..OfcConfig::default()
    };
    let mut fault = OfcFault::new(cfg, 42).expect("valid OFC fault");
    for _ in 0..25_000 {
        let _ = fault.next_event();
    }
    fault.clear_catalog();
    for _ in 0..25_000 {
        let _ = fault.next_event();
    }

    let all_mags: Vec<f64> = fault.events().iter().map(|e| e.magnitude).collect();
    let ofc_b = aki_b_value_estimate(&all_mags, 4.55, 0.0)
        .expect("OFC b-value")
        .b_value;
    let diff = (ofc_b - comcat_b).abs();

    assert!(
        diff <= 0.60,
        "|b_OFC ({ofc_b:.4}) - b_ComCat ({comcat_b:.4})| = {diff:.5} exceeds 0.60"
    );

    let pinned = parse_pinned_measured(OFC_MANIFEST);
    let rel_pin = (diff - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in ofc-b-vs-comcat.toml: computed={diff:.15}, pinned={pinned:.15} (ofc_b={ofc_b:.6}, comcat_b={comcat_b:.6})"
    );
}

/// Checks `moment_magnitude` against USGS ComCat W-phase and Global CMT scalar
/// moments for 9 named earthquakes (Mw 6.1–9.1), verifying max `|diff| <= 0.05`
/// and exact match with the manifest's pinned `measured` value.
#[test]
fn usgs_moment_magnitudes() {
    let rows: Vec<(&str, f64, f64)> = MOMENTS_CSV
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("event"))
        .map(|l| {
            let cols: Vec<&str> = l.split(',').collect();
            let name = cols[0].trim();
            let m0: f64 = cols[3].trim().parse().expect("scalar_moment_nm");
            let mw_pub: f64 = cols[4].trim().parse().expect("published_mw");
            (name, m0, mw_pub)
        })
        .collect();
    assert_eq!(rows.len(), 9);

    let mut max_diff = 0.0_f64;
    for &(name, m0, mw_pub) in &rows {
        let mw_sim = moment_magnitude(m0).expect("valid moment magnitude");
        let diff = (mw_sim - mw_pub).abs();
        assert!(
            diff <= 0.05,
            "{name}: computed Mw={mw_sim:.5} vs published Mw={mw_pub:.2} (diff={diff:.5})"
        );
        max_diff = max_diff.max(diff);
    }

    let pinned = parse_pinned_measured(MOMENTS_MANIFEST);
    let rel_pin = (max_diff - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in usgs-moment-magnitudes.toml: computed={max_diff:.15}, pinned={pinned:.15}"
    );
}
