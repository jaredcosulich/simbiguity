//! Annual growth rings and dendrochronology (simplified Vaganov–Shashkin model).
//!
//! Each growing season a tree adds one annual ring whose width is the product
//! of a biological **age trend** (wide juvenile rings tapering toward a mature
//! asymptote as circumference grows) and the **limiting climate factor**
//! `min(f_T, f_W)` of growing-season temperature and soil moisture (Liebig's
//! law of the minimum, following Vaganov, Hughes & Shashkin 2006; Tolwinski-Ward
//! et al. 2011). Dry late summers hasten the transition from pale spring
//! earlywood to dense dark latewood, raising [`latewood_fraction`].
//!
//! Removing the age trend with [`standardise`] yields dimensionless ring-width
//! indices (mean ≈ 1) that isolate the shared regional climate signal so two
//! trees from the same valley — even of different ages or species — can be
//! dated against each other with [`cross_date`].
//!
//! Pure `#![no_std]` with `alloc`, deterministic across native and WebAssembly
//! targets via `simbiguity_math::float`.

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::species::{Species, SpeciesKind};

/// Cambial micro-ring floor so even extreme drought or cold leaves a thin,
/// positive annual ring rather than zero width.
const MIN_GROWTH_FACTOR: f64 = 0.06;

/// Summary of one growing season's climate driving annual wood formation.
///
/// Plain yearly numbers so callers can supply synthetic weather series or
/// aggregate daily output from `simbiguity-weather` without coupling engines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingClimate {
    /// Mean growing-season air temperature, °C (typically `6..=28`).
    pub growing_temp_c: f64,
    /// Relative growing-season soil moisture index (`0.0` wilting to `1.0` field capacity).
    pub soil_moisture: f64,
}

impl RingClimate {
    /// Constructs a yearly growing-season climate record.
    pub const fn new(growing_temp_c: f64, soil_moisture: f64) -> RingClimate {
        RingClimate {
            growing_temp_c,
            soil_moisture,
        }
    }
}

/// Species-specific cambial response thresholds and biological age-trend parameters.
#[derive(Debug, Clone, Copy)]
struct SpeciesRingParams {
    /// Lower temperature threshold below which cambial growth ceases (°C).
    t_min: f64,
    /// Start of the optimal temperature plateau (°C).
    t_opt1: f64,
    /// End of the optimal temperature plateau (°C).
    t_opt2: f64,
    /// Upper heat-stress temperature limit (°C).
    t_max: f64,
    /// Wilting-point soil moisture threshold (`0..=1`).
    w_min: f64,
    /// Soil moisture level reaching unrestricted growth (`0..=1`).
    w_opt: f64,
    /// Potential juvenile ring width at age 1 under ideal climate (mm/yr).
    juvenile_width_mm: f64,
    /// Mature asymptotic ring width under ideal climate (mm/yr).
    asymptote_width_mm: f64,
    /// Exponential biological age-trend decay constant (`1/yr`).
    age_decay_rate: f64,
    /// Latewood fraction under well-watered growing conditions (`0..=1`).
    base_latewood: f64,
    /// Additional latewood fraction shift as soil moisture falls toward zero.
    drought_latewood_gain: f64,
}

impl SpeciesRingParams {
    const fn for_species(species: &Species) -> SpeciesRingParams {
        match species.kind {
            SpeciesKind::Oak => SpeciesRingParams {
                t_min: 8.0,
                t_opt1: 18.0,
                t_opt2: 26.0,
                t_max: 38.0,
                w_min: 0.08,
                w_opt: 0.72,
                juvenile_width_mm: 5.4,
                asymptote_width_mm: 1.15,
                age_decay_rate: 0.028,
                base_latewood: 0.30,
                drought_latewood_gain: 0.38,
            },
            SpeciesKind::Birch => SpeciesRingParams {
                t_min: 6.0,
                t_opt1: 16.0,
                t_opt2: 24.0,
                t_max: 35.0,
                w_min: 0.10,
                w_opt: 0.74,
                juvenile_width_mm: 4.8,
                asymptote_width_mm: 0.95,
                age_decay_rate: 0.034,
                base_latewood: 0.24,
                drought_latewood_gain: 0.34,
            },
            SpeciesKind::Maple => SpeciesRingParams {
                t_min: 7.0,
                t_opt1: 17.5,
                t_opt2: 25.5,
                t_max: 37.0,
                w_min: 0.10,
                w_opt: 0.75,
                juvenile_width_mm: 5.0,
                asymptote_width_mm: 1.10,
                age_decay_rate: 0.030,
                base_latewood: 0.27,
                drought_latewood_gain: 0.36,
            },
            SpeciesKind::Pine => SpeciesRingParams {
                t_min: 5.0,
                t_opt1: 15.0,
                t_opt2: 24.5,
                t_max: 37.0,
                w_min: 0.06,
                w_opt: 0.62,
                juvenile_width_mm: 5.8,
                asymptote_width_mm: 1.20,
                age_decay_rate: 0.026,
                base_latewood: 0.34,
                drought_latewood_gain: 0.38,
            },
            SpeciesKind::Apple => SpeciesRingParams {
                t_min: 8.0,
                t_opt1: 18.0,
                t_opt2: 26.0,
                t_max: 37.0,
                w_min: 0.12,
                w_opt: 0.76,
                juvenile_width_mm: 3.8,
                asymptote_width_mm: 0.85,
                age_decay_rate: 0.036,
                base_latewood: 0.29,
                drought_latewood_gain: 0.35,
            },
            SpeciesKind::Hedge => SpeciesRingParams {
                t_min: 7.5,
                t_opt1: 17.0,
                t_opt2: 25.0,
                t_max: 36.0,
                w_min: 0.10,
                w_opt: 0.72,
                juvenile_width_mm: 2.2,
                asymptote_width_mm: 0.55,
                age_decay_rate: 0.042,
                base_latewood: 0.30,
                drought_latewood_gain: 0.35,
            },
            SpeciesKind::Beech => SpeciesRingParams {
                t_min: 7.0,
                t_opt1: 17.0,
                t_opt2: 25.0,
                t_max: 36.5,
                w_min: 0.12,
                w_opt: 0.78,
                juvenile_width_mm: 4.6,
                asymptote_width_mm: 1.05,
                age_decay_rate: 0.025,
                base_latewood: 0.28,
                drought_latewood_gain: 0.37,
            },
        }
    }
}

/// Piecewise-linear VS-Lite temperature growth response `f_T ∈ [0, 1]`.
fn temp_response(p: SpeciesRingParams, temp_c: f64) -> f64 {
    if !temp_c.is_finite() || temp_c <= p.t_min || temp_c >= p.t_max {
        return 0.0;
    }
    if temp_c < p.t_opt1 {
        (temp_c - p.t_min) / (p.t_opt1 - p.t_min)
    } else if temp_c <= p.t_opt2 {
        1.0
    } else {
        (p.t_max - temp_c) / (p.t_max - p.t_opt2)
    }
}

/// Piecewise-linear VS-Lite soil-moisture growth response `f_W ∈ [0, 1]`.
fn moisture_response(p: SpeciesRingParams, soil_moisture: f64) -> f64 {
    if !soil_moisture.is_finite() {
        return 0.0;
    }
    let w = float::clamp_f64(soil_moisture, 0.0, 1.0);
    if w <= p.w_min {
        0.0
    } else if w >= p.w_opt {
        1.0
    } else {
        (w - p.w_min) / (p.w_opt - p.w_min)
    }
}

/// Biological age-trend potential ring width (mm) at 0-based year index `year_idx`.
fn age_trend_mm(p: SpeciesRingParams, year_idx: usize) -> f64 {
    let decay = float::exp(-p.age_decay_rate * (year_idx as f64));
    p.asymptote_width_mm + (p.juvenile_width_mm - p.asymptote_width_mm) * decay
}

/// Computes annual ring widths (in millimetres) for `species` over `years`.
///
/// Produces exactly one ring per entry in `years`. Each ring width is the
/// product of the species' negative-exponential biological age trend and the
/// limiting climate response `min(f_T, f_W)` floored by a thin cambial
/// micro-ring so severe drought or cold remains visible without collapsing to
/// zero.
pub fn ring_widths(species: &Species, years: &[RingClimate]) -> Vec<f64> {
    let p = SpeciesRingParams::for_species(species);
    let mut out = Vec::with_capacity(years.len());
    for (idx, &climate) in years.iter().enumerate() {
        let f_t = temp_response(p, climate.growing_temp_c);
        let f_w = moisture_response(p, climate.soil_moisture);
        let limiting = f_t.min(f_w);
        let factor = MIN_GROWTH_FACTOR + (1.0 - MIN_GROWTH_FACTOR) * limiting;
        out.push(age_trend_mm(p, idx) * factor);
    }
    out
}

/// Computes the dense dark latewood fraction (`0.12..=0.78`) of a single
/// annual ring for `species` under `climate`.
///
/// Drier growing seasons hasten the shift from pale spring earlywood to dense
/// summer latewood, raising the returned fraction monotonically as
/// `climate.soil_moisture` drops.
pub fn latewood_fraction(species: &Species, climate: RingClimate) -> f64 {
    let p = SpeciesRingParams::for_species(species);
    let w = if climate.soil_moisture.is_finite() {
        float::clamp_f64(climate.soil_moisture, 0.0, 1.0)
    } else {
        0.5
    };
    let t = if climate.growing_temp_c.is_finite() {
        climate.growing_temp_c
    } else {
        16.0
    };
    let dryness = 1.0 - w;
    let warmth = float::clamp_f64((t - 15.0) / 15.0, -1.0, 1.0);
    float::clamp_f64(
        p.base_latewood + p.drought_latewood_gain * dryness + 0.05 * warmth,
        0.12,
        0.78,
    )
}

/// Computes per-year latewood fractions matching [`ring_widths`] for a slice
/// of annual climate records.
pub fn latewood_fractions(species: &Species, years: &[RingClimate]) -> Vec<f64> {
    let mut out = Vec::with_capacity(years.len());
    for &climate in years {
        out.push(latewood_fraction(species, climate));
    }
    out
}

/// Removes the biological age trend from raw `widths`, returning dimensionless
/// standardised ring-width indices (mean ≈ `1.0`).
///
/// Fits a smooth log-space growth curve (convex quadratic in normalised age for
/// series of at least 12 years, falling back to log-linear for shorter series
/// or concave fits) so age-driven narrowing is removed while preserving both
/// single-year anomalies and multi-year drought decades for cross-dating.
pub fn standardise(widths: &[f64]) -> Vec<f64> {
    let n = widths.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return alloc::vec![1.0];
    }

    let nf = n as f64;
    let denom_u = (n - 1) as f64;
    let mut s2 = 0.0;
    let mut s4 = 0.0;
    let mut y0 = 0.0;
    let mut y1 = 0.0;
    let mut y2 = 0.0;

    for (i, &w) in widths.iter().enumerate() {
        let u = 2.0 * (i as f64) / denom_u - 1.0;
        let w_pos = if w.is_finite() && w > 1.0e-6 {
            w
        } else {
            1.0e-6
        };
        let y = float::ln(w_pos);
        let u2 = u * u;
        s2 += u2;
        s4 += u2 * u2;
        y0 += y;
        y1 += u * y;
        y2 += u2 * y;
    }

    // Because u is symmetric on [-1, 1], sum(u) == 0 and sum(u^3) == 0,
    // so c1 decouples cleanly from (c0, c2).
    let c1 = if s2 > 1.0e-12 { y1 / s2 } else { 0.0 };
    let (c0, c2) = if n >= 12 {
        let det = nf * s4 - s2 * s2;
        if det > 1.0e-12 {
            let quad_c2 = (nf * y2 - s2 * y0) / det;
            if quad_c2 >= 0.0 {
                let quad_c0 = (s4 * y0 - s2 * y2) / det;
                (quad_c0, quad_c2)
            } else {
                (y0 / nf, 0.0)
            }
        } else {
            (y0 / nf, 0.0)
        }
    } else {
        (y0 / nf, 0.0)
    };

    let mut out = Vec::with_capacity(n);
    for (i, &w) in widths.iter().enumerate() {
        let u = 2.0 * (i as f64) / denom_u - 1.0;
        let w_pos = if w.is_finite() && w > 1.0e-6 {
            w
        } else {
            1.0e-6
        };
        let trend = float::exp(c0 + c1 * u + c2 * u * u).max(1.0e-6);
        out.push(w_pos / trend);
    }
    out
}

/// Pearson product-moment correlation coefficient `r ∈ [-1, 1]` between two
/// equal-length slices, or `0.0` if shorter than 2 or either series is constant.
pub fn pearson_correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    if n < 2 {
        return 0.0;
    }
    let nf = n as f64;
    let mut sum_a = 0.0;
    let mut sum_b = 0.0;
    for i in 0..n {
        if !(a[i].is_finite() && b[i].is_finite()) {
            return 0.0;
        }
        sum_a += a[i];
        sum_b += b[i];
    }
    let mean_a = sum_a / nf;
    let mean_b = sum_b / nf;
    let mut num = 0.0;
    let mut den_a = 0.0;
    let mut den_b = 0.0;
    for i in 0..n {
        let da = a[i] - mean_a;
        let db = b[i] - mean_b;
        num += da * db;
        den_a += da * da;
        den_b += db * db;
    }
    let denom = float::sqrt(den_a * den_b);
    if denom <= 1.0e-15 {
        return 0.0;
    }
    float::clamp_f64(num / denom, -1.0, 1.0)
}

/// Cross-dates floating sample `b` against master chronology `a`, returning
/// `(offset, r)` where `b[j]` aligns with `a[j + offset]` at maximum Pearson
/// correlation `r`.
///
/// For example, if `b` was sliced from `a[20..70]`, `cross_date(a, b)` returns
/// `(20, 1.0)`. To compare trees of different ages or species, pass their
/// [`standardise`]d ring-width indices.
pub fn cross_date(a: &[f64], b: &[f64]) -> (isize, f64) {
    let na = a.len();
    let nb = b.len();
    let shorter = na.min(nb);
    if shorter < 2 {
        return (0, 0.0);
    }

    let min_overlap = if shorter >= 15 {
        (shorter / 2).max(10)
    } else if shorter >= 3 {
        (shorter * 2).div_ceil(3).max(3)
    } else {
        2
    }
    .min(shorter);

    let min_offset = -(nb as isize) + (min_overlap as isize);
    let max_offset = (na as isize) - (min_overlap as isize);

    let mut best_offset: isize = 0;
    let mut best_r = f64::NEG_INFINITY;
    let mut best_overlap: usize = 0;

    for offset in min_offset..=max_offset {
        let a_start = if offset > 0 { offset as usize } else { 0 };
        let b_start = if offset < 0 { (-offset) as usize } else { 0 };
        let overlap = (na - a_start).min(nb - b_start);
        if overlap < min_overlap {
            continue;
        }
        let r = pearson_correlation(
            &a[a_start..a_start + overlap],
            &b[b_start..b_start + overlap],
        );
        let better = r > best_r + 1.0e-12
            || ((r - best_r).abs() <= 1.0e-12
                && (overlap > best_overlap
                    || (overlap == best_overlap && offset.abs() < best_offset.abs())));
        if better {
            best_r = r;
            best_offset = offset;
            best_overlap = overlap;
        }
    }

    if !best_r.is_finite() {
        (0, 0.0)
    } else {
        (best_offset, best_r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Dry growing seasons raise latewood fraction monotonically, and every
    /// species produces finite, positive widths and bounded latewood fractions.
    #[test]
    fn latewood_rises_in_drought_and_all_species_produce_valid_rings() {
        let dry = RingClimate::new(22.0, 0.15);
        let wet = RingClimate::new(22.0, 0.85);
        let nan_climate = RingClimate::new(f64::NAN, f64::NAN);

        for kind in SpeciesKind::ALL {
            let sp = kind.species();
            let lw_dry = latewood_fraction(&sp, dry);
            let lw_wet = latewood_fraction(&sp, wet);
            assert!(
                lw_dry > lw_wet,
                "{kind:?}: dry latewood {lw_dry} should exceed wet {lw_wet}"
            );
            assert!((0.12..=0.78).contains(&lw_dry));
            assert!((0.12..=0.78).contains(&latewood_fraction(&sp, nan_climate)));

            let widths = ring_widths(&sp, &[wet, dry, RingClimate::new(0.0, 0.5), nan_climate]);
            assert_eq!(widths.len(), 4);
            assert!(widths.iter().all(|&w| w.is_finite() && w > 0.0));
            assert!(widths[1] < widths[0]);
            let lws = latewood_fractions(&sp, &[wet, dry]);
            assert_eq!(lws.len(), 2);
            assert!(lws[1] > lws[0]);
        }
    }

    /// `standardise` handles empty, singleton, short, and non-positive series
    /// safely and detrends a pure age-trend curve back close to `1.0`.
    #[test]
    fn standardise_edge_cases_and_detrending() {
        assert!(standardise(&[]).is_empty());
        assert_eq!(standardise(&[3.2]), vec![1.0]);

        let short = standardise(&[4.0, 3.0, 2.0, 1.5, 1.0]);
        assert_eq!(short.len(), 5);
        assert!(short.iter().all(|&v| v.is_finite() && v > 0.0));

        let bad = standardise(&[0.0, -2.0, f64::NAN, 1.0]);
        assert_eq!(bad.len(), 4);
        assert!(bad.iter().all(|&v| v.is_finite() && v > 0.0));

        let const_climate = vec![RingClimate::new(20.0, 0.72); 80];
        let std_idx = standardise(&ring_widths(&Species::oak(), &const_climate));
        let mean = std_idx.iter().sum::<f64>() / (std_idx.len() as f64);
        assert!((mean - 1.0).abs() < 0.02, "mean standardised index {mean}");
        assert!(std_idx.iter().all(|&v| (v - 1.0).abs() < 0.06));
    }

    /// `pearson_correlation` and `cross_date` handle constant, anti-correlated,
    /// non-finite, short, and negatively offset samples accurately.
    #[test]
    fn pearson_and_cross_date_edge_and_negative_offset() {
        assert_eq!(pearson_correlation(&[1.0], &[1.0]), 0.0);
        assert_eq!(pearson_correlation(&[2.0, 2.0, 2.0], &[1.0, 2.0, 3.0]), 0.0);
        assert_eq!(
            pearson_correlation(&[1.0, f64::NAN, 3.0], &[1.0, 2.0, 3.0]),
            0.0
        );
        assert!((pearson_correlation(&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0]) - 1.0).abs() < 1e-12);
        assert!((pearson_correlation(&[1.0, 2.0, 3.0], &[6.0, 4.0, 2.0]) + 1.0).abs() < 1e-12);

        assert_eq!(cross_date(&[1.0], &[1.0]), (0, 0.0));

        let pattern = [
            1.1, 0.8, 1.3, 0.4, 0.5, 1.2, 0.9, 1.4, 0.7, 1.0, 0.3, 0.6, 1.2, 1.1, 0.8, 1.3,
        ];
        // Sample `b` starts 4 years BEFORE `a` (negative offset = -4).
        let (off, r) = cross_date(&pattern[4..], &pattern);
        assert_eq!(off, -4);
        assert!((r - 1.0).abs() < 1e-12);
    }
}
