use simbiguity_glaciers::{
    rate_factor_a, slab_surface_velocity, MELTING_TEMP_K, SECONDS_PER_YEAR, TEMPERATE_A,
};

const CUFFEY_MANIFEST: &str = include_str!("../validation/cuffey-paterson-2010-rate-factor.toml");
const CUFFEY_CSV: &str = include_str!("../validation/data/cuffey-paterson-2010-rate-factor.csv");
const RAYMOND_MANIFEST: &str = include_str!("../validation/raymond-1971-athabasca.toml");
const RAYMOND_CSV: &str = include_str!("../validation/data/raymond-1971-athabasca.csv");

fn parse_pinned_measured(toml: &str) -> f64 {
    toml.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == "measured").then(|| v.trim().parse::<f64>().expect("valid measured f64"))
        })
        .expect("manifest must define `measured`")
}

/// Validates `rate_factor_a(T)` against Cuffey & Paterson (2010) Table 3.4 from
/// 0 °C down to −50 °C, verifying max relative error `<= 0.10` and exact match
/// against the manifest's pinned `measured` value.
#[test]
fn cuffey_paterson_rate_factor_table() {
    let rows: Vec<(f64, f64)> = CUFFEY_CSV
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("temp_c"))
        .map(|l| {
            let cols: Vec<&str> = l.split(',').collect();
            let temp_c: f64 = cols[0].trim().parse().expect("temp_c");
            let pub_a: f64 = cols[1].trim().parse().expect("rate_factor_a");
            (temp_c, pub_a)
        })
        .collect();
    assert_eq!(rows.len(), 12);

    let mut max_rel_err = 0.0_f64;
    for &(temp_c, pub_a) in &rows {
        let sim_a = rate_factor_a(MELTING_TEMP_K + temp_c);
        let rel = (sim_a - pub_a).abs() / pub_a;
        max_rel_err = max_rel_err.max(rel);
    }

    assert!(
        max_rel_err <= 0.10,
        "Cuffey & Paterson (2010) max relative error {max_rel_err:.6} exceeds 0.10"
    );

    let pinned = parse_pinned_measured(CUFFEY_MANIFEST);
    let rel_pin = (max_rel_err - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in cuffey-paterson-2010-rate-factor.toml: computed={max_rel_err:.15}, pinned={pinned:.15}"
    );
}

/// Compares `slab_surface_velocity` (with Raymond's geometric Nye shape factor
/// `f = 0.58`) against Raymond (1971) Section A centre-line borehole
/// deformational velocity on Athabasca Glacier, confirming the ratio lies in
/// `[0.5, 2.0]` and matches the manifest pin.
#[test]
fn athabasca_deformation_velocity_ratio() {
    let row = RAYMOND_CSV
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("A_centerline,"))
        .expect("Section A centre-line row");
    let cols: Vec<&str> = row.split(',').collect();
    let thickness_m: f64 = cols[1].trim().parse().expect("thickness_m");
    let slope_deg: f64 = cols[2].trim().parse().expect("surface_slope_deg");
    let measured_deform_m_yr: f64 = cols[5].trim().parse().expect("deformational_velocity_m_yr");
    let nye_f: f64 = cols[6].trim().parse().expect("nye_shape_factor");

    let sin_alpha = slope_deg.to_radians().sin();
    let u_raw_m_yr = slab_surface_velocity(thickness_m, sin_alpha, TEMPERATE_A) * SECONDS_PER_YEAR;
    // Valley-wall drag scales basal shear stress by f and Glen deformation (n = 3) by f^3.
    let u_nye_m_yr = u_raw_m_yr * nye_f.powi(3);
    let raw_ratio = u_raw_m_yr / measured_deform_m_yr;
    let nye_ratio = u_nye_m_yr / measured_deform_m_yr;

    assert!(
        raw_ratio > nye_ratio,
        "raw infinite-slab ratio ({raw_ratio:.3}) should exceed Nye-corrected ratio ({nye_ratio:.3})"
    );
    assert!(
        (0.5..=2.0).contains(&nye_ratio),
        "Athabasca Nye-corrected deformation ratio = {nye_ratio:.6} outside [0.5, 2.0]"
    );

    let pinned = parse_pinned_measured(RAYMOND_MANIFEST);
    let rel_pin = (nye_ratio - pinned).abs() / pinned.abs().max(1e-15);
    assert!(
        rel_pin <= 1e-12,
        "stale measured pin in raymond-1971-athabasca.toml: computed={nye_ratio:.15}, pinned={pinned:.15}"
    );
}
