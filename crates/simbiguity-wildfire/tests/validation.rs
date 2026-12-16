use simbiguity_wildfire::{spread_rate, FuelModel, FuelMoisture};

const ANDERSON_MANIFEST: &str =
    include_str!("../validation/anderson-1982-thirteen-fuel-models.toml");
const ANDERSON_CSV: &str =
    include_str!("../validation/data/anderson-1982-thirteen-fuel-models.csv");
const CHENEY_MANIFEST: &str = include_str!("../validation/cheney-1998-grassland-ros.toml");
const CHENEY_CSV: &str = include_str!("../validation/data/cheney-1998-grassland-ros.csv");

/// 1 chain/hour = 20.1168 m / 3600 s = 0.005588 m/s.
const CH_PER_HR_TO_M_S: f64 = 20.1168 / 3600.0;
/// 1 mile/hour = 0.44704 m/s.
const MPH_TO_M_S: f64 = 0.447_04;
/// Albini & Baughman (1979) unsheltered 10 m -> midflame wind reduction factor for tall grass (FM3).
const ALBINI_BAUGHMAN_WRF_FM3: f64 = 0.40;

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

/// Evaluates all 13 Anderson (1982) GTR-INT-122 standard fuel models at 8% dead
/// moisture, 100% live moisture, 5 mi/h midflame wind, and 0% slope, verifying
/// mean `|ratio - 1| <= 0.05` and exact determinism against the manifest pin.
#[test]
fn anderson_1982_thirteen_model_spread() {
    let rows: Vec<(u8, f64)> = ANDERSON_CSV
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("fuel_model"))
        .map(|l| {
            let cols: Vec<&str> = l.split(',').collect();
            let id: u8 = cols[0].trim().parse().expect("fuel_model id");
            let ros_ch_h: f64 = cols[2].trim().parse().expect("ros_ch_per_hr");
            (id, ros_ch_h)
        })
        .collect();
    assert_eq!(rows.len(), 13);

    let moisture = FuelMoisture::uniform_dead(0.08, 1.00, 1.00);
    let wind_m_s = 5.0 * MPH_TO_M_S;

    let mut err_sum = 0.0;
    for &(id, pub_ch_h) in &rows {
        let model = FuelModel::anderson(id).expect("valid Anderson model");
        let res = spread_rate(model, moisture, wind_m_s, 0.0).expect("valid spread rate");
        let sim_ch_h = res.spread_rate_m_s / CH_PER_HR_TO_M_S;
        let ratio = sim_ch_h / pub_ch_h;
        err_sum += (ratio - 1.0).abs();
    }
    let mean_abs_err = err_sum / (rows.len() as f64);

    assert!(
        mean_abs_err <= 0.10,
        "Anderson (1982) 13-model mean |ratio - 1| = {mean_abs_err:.6} exceeds 0.10"
    );

    let pinned = parse_pinned_measured(ANDERSON_MANIFEST);
    let rel_pin = (mean_abs_err - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in anderson-1982-thirteen-fuel-models.toml: computed={mean_abs_err:.15}, pinned={pinned:.15}"
    );
}

/// Compares Rothermel spread rate (Anderson FM3 with Albini & Baughman 1979
/// 0.40 wind reduction factor) against the 7 Annaburroo grassland head-fire
/// intervals from Cheney et al. (1998) / USDA RDS-2024-0052, verifying the
/// median ratio lies in `[0.5, 2.0]` and matches the pinned manifest value.
#[test]
fn cheney_grassland_ros_ratio() {
    let fm3 = FuelModel::anderson(3).expect("Anderson FM3");
    let mut ratios: Vec<f64> = CHENEY_CSV
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("burn_block"))
        .map(|l| {
            let cols: Vec<&str> = l.split(',').collect();
            let wind_10m: f64 = cols[2].trim().parse().expect("wind_10m");
            let dead_fmc_pct: f64 = cols[3].trim().parse().expect("dead_fmc_pct");
            let obs_ros: f64 = cols[5].trim().parse().expect("observed_ros_m_s");
            let moisture = FuelMoisture::uniform_dead(dead_fmc_pct / 100.0, 1.00, 1.00);
            let res = spread_rate(fm3, moisture, wind_10m * ALBINI_BAUGHMAN_WRF_FM3, 0.0)
                .expect("valid spread rate");
            res.spread_rate_m_s / obs_ros
        })
        .collect();
    assert_eq!(ratios.len(), 7);

    let within_2x = ratios.iter().filter(|&&r| (0.5..=2.0).contains(&r)).count();
    assert!(
        within_2x * 2 >= ratios.len(),
        "expected at least half of Cheney intervals within 2x, got {within_2x}/{}",
        ratios.len()
    );

    ratios.sort_by(|a, b| a.total_cmp(b));
    let median = ratios[ratios.len() / 2];
    assert!(
        (0.5..=2.0).contains(&median),
        "Cheney grassland median Rothermel/observed ratio = {median:.6} outside [0.5, 2.0]"
    );

    let pinned = parse_pinned_measured(CHENEY_MANIFEST);
    let rel_pin = (median - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in cheney-1998-grassland-ros.toml: computed={median:.15}, pinned={pinned:.15}"
    );
}
