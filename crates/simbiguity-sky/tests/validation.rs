use simbiguity_sky::{boston_station, tides::predict_jd, UtcDateTime};

const MANIFEST: &str = include_str!("../validation/noaa-boston-july-2025.toml");
const DATASET: &str = include_str!("../validation/data/noaa-boston-july-2025.csv");

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

/// Evaluates the bundled NOAA Boston Station 8443970 harmonic tide model across
/// all 120 6-hourly July 2025 MLLW predictions, confirming RMS error `<= 0.05 m`
/// and bit-exact determinism against the manifest's pinned `measured` value.
#[test]
fn noaa_boston_july_2025_rms() {
    let rows: Vec<(f64, f64)> = DATASET
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("hours_since"))
        .map(|l| {
            let mut cols = l.split(',');
            let hours: f64 = cols
                .next()
                .expect("hours")
                .trim()
                .parse()
                .expect("hours f64");
            let mllw: f64 = cols.next().expect("mllw").trim().parse().expect("mllw f64");
            (hours, mllw)
        })
        .collect();
    assert_eq!(rows.len(), 120);

    let boston = boston_station();
    let jd_start = UtcDateTime::new(2025, 7, 1, 0.0)
        .expect("valid start time")
        .julian_day()
        .expect("valid julian day");

    let mut sum_sq = 0.0;
    for &(hours, published_m) in &rows {
        let got = predict_jd(&boston, jd_start + hours / 24.0);
        let diff = got - published_m;
        sum_sq += diff * diff;
    }
    let rms = (sum_sq / (rows.len() as f64)).sqrt();

    assert!(
        rms <= 0.05,
        "NOAA Boston July 2025 RMS error = {rms:.6} m exceeds 0.05 m"
    );

    let pinned = parse_pinned_measured(MANIFEST);
    let rel_pin = (rms - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in noaa-boston-july-2025.toml: computed={rms:.15}, pinned={pinned:.15}"
    );
}
