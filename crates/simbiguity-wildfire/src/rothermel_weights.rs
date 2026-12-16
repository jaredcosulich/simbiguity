//! Fuel-bed weighting, dynamic curing, moisture damping, and preignition
//! heat-sink helpers for Rothermel's (1972) / Albini's (1976) equations.

use simbiguity_math::float::{clamp_f64, exp};

use crate::fuel_models::{FuelModel, FuelMoisture, INV_FT_PER_INV_M, LB_FT2_PER_KG_M2};

/// Standard oven-dry fuel particle density `ρ_p = 32 lb/ft³` (`512.59 kg/m³`).
pub(crate) const PARTICLE_DENSITY_LB_FT3: f64 = 32.0;
/// Standard total mineral content `S_T = 0.0555`.
const TOTAL_MINERAL_CONTENT: f64 = 0.0555;
/// Standard 10-hour dead fuel surface-area-to-volume ratio (`109 ft⁻¹`).
const SAV_10H_INV_FT: f64 = 109.0;
/// Standard 100-hour dead fuel surface-area-to-volume ratio (`30 ft⁻¹`).
const SAV_100H_INV_FT: f64 = 30.0;

/// Internal fuel-class descriptor in US customary units (`lb/ft²`, `ft⁻¹`).
#[derive(Clone, Copy)]
pub(crate) struct FuelClass {
    pub load: f64,
    pub sav: f64,
    pub moisture: f64,
}

/// Aggregated surface-area weights and net fuel load for one category (dead or live).
pub(crate) struct CategoryWeights<const N: usize> {
    pub sum_a: f64,
    pub total_load: f64,
    pub f: [f64; N],
    pub sav: f64,
    pub moisture: f64,
    pub net_load: f64,
}

/// Size-class bin index per Albini (1976) / Andrews (2018) GTR-371 for net fuel loading weight `g_ij`.
#[inline]
fn sav_size_bin(sav_inv_ft: f64) -> usize {
    if sav_inv_ft >= 1200.0 {
        0
    } else if sav_inv_ft >= 192.0 {
        1
    } else if sav_inv_ft >= 96.0 {
        2
    } else if sav_inv_ft >= 48.0 {
        3
    } else if sav_inv_ft >= 16.0 {
        4
    } else {
        5
    }
}

/// Computes Rothermel moisture damping `η_M` for moisture ratio `r_m = M_f / M_x`.
/// Returns exactly `0.0` when `M_f >= M_x`.
#[inline]
pub(crate) fn moisture_damping(mf: f64, mx: f64) -> f64 {
    if mx <= 0.0 || mf >= mx * (1.0 - 1e-12) {
        return 0.0;
    }
    let r = clamp_f64(mf / mx, 0.0, 1.0);
    let eta = 1.0 - 2.59 * r + 5.11 * r * r - 3.52 * r * r * r;
    clamp_f64(eta, 0.0, 1.0)
}

/// Converts SI fuel model + moisture into US customary dead/live classes,
/// applying Scott & Burgan (2005) dynamic herbaceous curing transfer.
pub(crate) fn build_fuel_classes(
    fuel: &FuelModel,
    moisture: FuelMoisture,
) -> ([FuelClass; 4], [FuelClass; 2]) {
    let mut w1 = fuel.load_1h_kg_m2 * LB_FT2_PER_KG_M2;
    let w10 = fuel.load_10h_kg_m2 * LB_FT2_PER_KG_M2;
    let w100 = fuel.load_100h_kg_m2 * LB_FT2_PER_KG_M2;
    let mut wlh = fuel.load_live_herb_kg_m2 * LB_FT2_PER_KG_M2;
    let wlw = fuel.load_live_woody_kg_m2 * LB_FT2_PER_KG_M2;

    let sav1 = fuel.sav_1h_inv_m * INV_FT_PER_INV_M;
    let savlh = fuel.sav_live_herb_inv_m * INV_FT_PER_INV_M;
    let savlw = fuel.sav_live_woody_inv_m * INV_FT_PER_INV_M;

    let mut w_cured = 0.0;
    if fuel.dynamic && wlh > 0.0 {
        let cured_frac = if moisture.live_herb >= 1.20 {
            0.0
        } else if moisture.live_herb <= 0.30 {
            1.0
        } else {
            (1.20 - moisture.live_herb) / 0.90
        };
        w_cured = cured_frac * wlh;
        wlh -= w_cured;
        if savlh <= 0.0 {
            w1 += w_cured;
            w_cured = 0.0;
        }
    }

    let dead = [
        FuelClass {
            load: w1,
            sav: sav1,
            moisture: moisture.dead_1h,
        },
        FuelClass {
            load: w10,
            sav: SAV_10H_INV_FT,
            moisture: moisture.dead_10h,
        },
        FuelClass {
            load: w100,
            sav: SAV_100H_INV_FT,
            moisture: moisture.dead_100h,
        },
        FuelClass {
            load: w_cured,
            sav: savlh,
            moisture: moisture.dead_1h,
        },
    ];
    let live = [
        FuelClass {
            load: wlh,
            sav: savlh,
            moisture: moisture.live_herb,
        },
        FuelClass {
            load: wlw,
            sav: savlw,
            moisture: moisture.live_woody,
        },
    ];
    (dead, live)
}

/// Computes surface-area weighting, characteristic SAV, category moisture,
/// and Albini (1976) size-bin net fuel loading for one category of classes.
pub(crate) fn weight_category<const N: usize>(classes: &[FuelClass; N]) -> CategoryWeights<N> {
    let mut a = [0.0; N];
    let mut sum_a = 0.0;
    let mut total_load = 0.0;
    for (i, c) in classes.iter().enumerate() {
        if c.load > 0.0 && c.sav > 0.0 {
            let area = c.sav * c.load / PARTICLE_DENSITY_LB_FT3;
            a[i] = area;
            sum_a += area;
            total_load += c.load;
        }
    }

    let mut f = [0.0; N];
    let mut sav_num = 0.0;
    let mut moisture_num = 0.0;
    let mut bin_sum = [0.0; 6];
    if sum_a > 0.0 {
        for i in 0..N {
            if a[i] > 0.0 {
                f[i] = a[i] / sum_a;
                sav_num += a[i] * classes[i].sav;
                moisture_num += a[i] * classes[i].moisture;
                bin_sum[sav_size_bin(classes[i].sav)] += f[i];
            }
        }
    }
    let sav = if sum_a > 0.0 { sav_num / sum_a } else { 0.0 };
    let moisture = if sum_a > 0.0 {
        moisture_num / sum_a
    } else {
        0.0
    };

    let mut net_load = 0.0;
    for i in 0..N {
        if a[i] > 0.0 {
            let g = bin_sum[sav_size_bin(classes[i].sav)];
            net_load += g * classes[i].load * (1.0 - TOTAL_MINERAL_CONTENT);
        }
    }

    CategoryWeights {
        sum_a,
        total_load,
        f,
        sav,
        moisture,
        net_load,
    }
}

/// Computes Albini (1976) live fuel moisture of extinction `M_x,live`.
pub(crate) fn live_extinction_moisture(
    dead: &[FuelClass; 4],
    live: &[FuelClass; 2],
    mx_dead: f64,
) -> f64 {
    let mut w_dead_fine = 0.0;
    let mut m_dead_fine_num = 0.0;
    for c in dead.iter() {
        if c.load > 0.0 && c.sav > 0.0 {
            let eff = c.load * exp(-138.0 / c.sav);
            w_dead_fine += eff;
            m_dead_fine_num += eff * c.moisture;
        }
    }
    let mut w_live_fine = 0.0;
    for c in live.iter() {
        if c.load > 0.0 && c.sav > 0.0 {
            w_live_fine += c.load * exp(-500.0 / c.sav);
        }
    }
    if w_live_fine > 0.0 && mx_dead > 0.0 {
        let m_dead_fine = if w_dead_fine > 0.0 {
            m_dead_fine_num / w_dead_fine
        } else {
            0.0
        };
        let w_ratio = w_dead_fine / w_live_fine;
        (2.9 * w_ratio * (1.0 - m_dead_fine / mx_dead) - 0.226).max(mx_dead)
    } else {
        mx_dead
    }
}

/// Computes weighted preignition heat term `Σ f_ij * exp(-138/σ_ij) * Q_ig` for a category.
pub(crate) fn category_heat_sink<const N: usize>(classes: &[FuelClass; N], f: &[f64; N]) -> f64 {
    let mut sink = 0.0;
    for i in 0..N {
        if f[i] > 0.0 {
            let eps = exp(-138.0 / classes[i].sav);
            let q_ig = 250.0 + 1116.0 * classes[i].moisture;
            sink += f[i] * eps * q_ig;
        }
    }
    sink
}
