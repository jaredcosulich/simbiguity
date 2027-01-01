//! Acceptance tests for Descartes' rainbow traced ray by ray through a
//! spherical raindrop (`crates/simbiguity-optics/src/droplet.rs`).
//!
//! Every minimum deviation is found by golden-section search directly on
//! [`trace_droplet`] over `b ∈ (0, 1)`, never by substituting the closed-form
//! Descartes angle.

use simbiguity_optics::droplet::{
    antisolar_angle_deg, descartes_deviation, rainbow_histogram, trace_droplet,
};
use simbiguity_optics::WATER_DISPERSION_RGB;

/// Finds `(impact, min_deviation_deg)` of `trace_droplet(b, n, k)` on `(0, 1)`
/// via golden-section search.
fn find_traced_minimum(n: f64, k: u32) -> (f64, f64) {
    let inv_phi = 0.5 * (5.0_f64.sqrt() - 1.0);
    let mut a = 0.05;
    let mut b = 0.999;
    let mut c = b - inv_phi * (b - a);
    let mut d = a + inv_phi * (b - a);
    let mut fc = trace_droplet(c, n, k).unwrap();
    let mut fd = trace_droplet(d, n, k).unwrap();
    for _ in 0..80 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - inv_phi * (b - a);
            fc = trace_droplet(c, n, k).unwrap();
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + inv_phi * (b - a);
            fd = trace_droplet(d, n, k).unwrap();
        }
    }
    let mid = 0.5 * (a + b);
    let dev = trace_droplet(mid, n, k).unwrap();
    (mid, dev)
}

/// Textbook water (`n = 4/3`) traced ray by ray bends sunlight into Descartes'
/// primary rainbow at 42.0297° from the antisolar point (±0.01°).
#[test]
fn primary_rainbow_at_descartes_angle() {
    let (_, min_dev) = find_traced_minimum(4.0 / 3.0, 1);
    let theta = antisolar_angle_deg(min_dev);
    assert!(
        (theta - 42.0297).abs() <= 0.01,
        "textbook primary rainbow angle {theta:.6}° != 42.0297°"
    );
}

/// Red light (`656 nm`, `n = 1.331`) forms the outer rim of the primary rainbow
/// at 42.3698° from the antisolar point (±0.01°).
#[test]
fn red_primary_rainbow_angle() {
    let n_red = WATER_DISPERSION_RGB[0];
    let (_, min_dev) = find_traced_minimum(n_red, 1);
    let theta = antisolar_angle_deg(min_dev);
    assert!(
        (theta - 42.3698).abs() <= 0.01,
        "red primary rainbow angle {theta:.6}° != 42.3698°"
    );
}

/// Green light (`546 nm`, `n = 1.335`) peaks at 41.7882° in the primary bow
/// (±0.01°).
#[test]
fn green_primary_rainbow_angle() {
    let n_green = WATER_DISPERSION_RGB[1];
    let (_, min_dev) = find_traced_minimum(n_green, 1);
    let theta = antisolar_angle_deg(min_dev);
    assert!(
        (theta - 41.7882).abs() <= 0.01,
        "green primary rainbow angle {theta:.6}° != 41.7882°"
    );
}

/// Blue light (`450 nm`, `n = 1.340`) sits inside red at 41.0710° in the
/// primary bow (±0.01°), giving a 1.30° RGB spread.
#[test]
fn blue_primary_rainbow_angle() {
    let n_blue = WATER_DISPERSION_RGB[2];
    let (_, min_dev) = find_traced_minimum(n_blue, 1);
    let theta = antisolar_angle_deg(min_dev);
    assert!(
        (theta - 41.0710).abs() <= 0.01,
        "blue primary rainbow angle {theta:.6}° != 41.0710°"
    );
}

/// Two internal reflections (`k = 2`) produce the colour-reversed secondary
/// rainbow with green (`n = 1.335`) at 51.4136° (±0.01°) and red inside blue.
#[test]
fn green_secondary_rainbow_angle() {
    let [n_red, n_green, n_blue] = WATER_DISPERSION_RGB;
    let theta_red = antisolar_angle_deg(find_traced_minimum(n_red, 2).1);
    let theta_green = antisolar_angle_deg(find_traced_minimum(n_green, 2).1);
    let theta_blue = antisolar_angle_deg(find_traced_minimum(n_blue, 2).1);
    assert!(
        (theta_green - 51.4136).abs() <= 0.01,
        "green secondary rainbow angle {theta_green:.6}° != 51.4136°"
    );
    assert!(
        theta_red < theta_green && theta_green < theta_blue,
        "secondary bow colour order must be reversed: R={theta_red:.4}° G={theta_green:.4}° B={theta_blue:.4}°"
    );
}

/// Alexander's dark band between the primary and secondary green bows spans
/// `θ₂ − θ₁ = 9.6255°` (±0.02°) at `n = 1.335`.
#[test]
fn alexanders_dark_band_width() {
    let n_green = WATER_DISPERSION_RGB[1];
    let theta1 = antisolar_angle_deg(find_traced_minimum(n_green, 1).1);
    let theta2 = antisolar_angle_deg(find_traced_minimum(n_green, 2).1);
    let width = theta2 - theta1;
    assert!(
        (width - 9.6255).abs() <= 0.02,
        "Alexander's dark band width {width:.6}° != 9.6255°"
    );
}

/// The minimum-deviation primary rainbow ray at `n = 1.335` enters the droplet
/// at Descartes' impact parameter `b / R = 0.859801` (±1e-4).
#[test]
fn rainbow_ray_enters_at_descartes_impact() {
    let n_green = WATER_DISPERSION_RGB[1];
    let (impact, _) = find_traced_minimum(n_green, 1);
    assert!(
        (impact - 0.859801).abs() <= 1e-4,
        "minimum-deviation impact {impact:.6} != 0.859801"
    );
}

/// Ray-by-ray traced deviation agrees with Descartes' closed-form formula
/// `D_k(b) = k·180° + 2i − 2(k + 1)r` within `1e-9` degrees across 1,000 impact
/// parameters for both `k = 1` and `k = 2`.
#[test]
fn traced_deviation_matches_descartes_formula() {
    let n = WATER_DISPERSION_RGB[1];
    let mut max_err = 0.0_f64;
    for k in [1u32, 2u32] {
        for j in 0..1_000 {
            let impact = (j as f64 + 0.5) / 1_001.0;
            let traced = trace_droplet(impact, n, k).unwrap();
            let formula = descartes_deviation(impact, n, k).unwrap();
            let err = (traced - formula).abs();
            if err > max_err {
                max_err = err;
            }
        }
    }
    assert!(
        max_err <= 1e-9,
        "max |D_traced - D_formula| = {max_err:.3e}° exceeds 1e-9°"
    );
}

/// Illuminating the droplet disc uniformly in `b²` with 200,000 rays (`n = 1.335`)
/// piles exit rays into a caustic whose densest `0.05°` histogram bin sits at
/// `41.7882° ± 0.05°`.
#[test]
fn brightest_exit_angle_is_the_rainbow() {
    let n_green = WATER_DISPERSION_RGB[1];
    let bin_deg = 0.05;
    let hist = rainbow_histogram(n_green, 1, 200_000, bin_deg).unwrap();
    let (peak_idx, &peak_count) = hist
        .iter()
        .enumerate()
        .max_by_key(|&(_, count)| count)
        .unwrap();
    let peak_angle = (peak_idx as f64 + 0.5) * bin_deg;
    assert!(
        peak_count > 1_000,
        "expected sharp caustic peak, got {peak_count}"
    );
    assert!(
        (peak_angle - 41.7882).abs() <= 0.05,
        "brightest 0.05° bin centre {peak_angle:.4}° != 41.7882°"
    );
}
