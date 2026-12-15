//! JSON telemetry and cut-face section buffer formatting for `simbiguity-groundwater-wasm`.

use std::fmt::Write;
use std::string::String;
use std::vec::Vec;

use simbiguity_groundwater::{
    calcite_solubility_open_system, thiem_drawdown, Aquifer, KarstNetwork, SpeleothemSite,
};

use crate::presets::{PresetKind, HILL_NX, HILL_NY, WELL_N};

/// Writes a compact JSON readout payload into `out` and updates the packed
/// `f32` cross-section buffer (`section`) exposed by `groundwater_section_ptr`.
///
/// Section buffer layout (flat `f32` array):
/// - `[0]` = number of horizontal samples `N`
/// - `[1 .. 1 + N]` = ground surface elevation (m)
/// - `[1 + N .. 1 + 2N]` = hydraulic head / water-table elevation (m)
/// - `[1 + 2N .. 1 + 3N]` = max karst conduit aperture (mm)
#[allow(clippy::too_many_arguments)]
pub(crate) fn format_readouts_and_section(
    kind: PresetKind,
    aquifer: &Aquifer,
    karst: &KarstNetwork,
    speleothems: &[SpeleothemSite],
    surface_elev: &[f64],
    rain_mm_yr: f64,
    well_l_s: f64,
    soil_pco2_atm: f64,
    cave_pco2_atm: f64,
    out: &mut String,
    section: &mut Vec<f32>,
) {
    pack_section_buffer(kind, aquifer, karst, surface_elev, section);

    let (min_head, max_head) = head_bounds(aquifer);
    let spring_l_s = aquifer.total_spring_discharge() * 1000.0;
    let spring_count = aquifer.spring_outflows().len();
    let wb = aquifer.water_balance();
    let (well_drawdown_m, thiem_pred_m) = compute_well_drawdown(kind, aquifer, well_l_s);

    let soil_ca =
        calcite_solubility_open_system(11.0, soil_pco2_atm, true).map_or(0.0, |s| s.ca_mmol_l);
    let cave_ca =
        calcite_solubility_open_system(11.0, cave_pco2_atm, true).map_or(0.0, |s| s.ca_mmol_l);

    let hero = speleothems.get(2).or_else(|| speleothems.first());
    let stalactite_cm = hero.map_or(0.0, |s| s.stalactite_length_m() * 100.0);
    let stalagmite_cm = hero.map_or(0.0, |s| s.stalagmite_height_m() * 100.0);
    let growth_mm_yr = hero.map_or(0.0, |s| s.growth_rate_mm_yr());
    let chamber_years = hero.map_or(0.0, |s| s.elapsed_years());
    let n_sec = section.first().copied().unwrap_or(0.0) as usize;

    out.clear();
    let _ = write!(
        out,
        "{{\"preset\":\"{}\",\"rainMmYr\":{:.1},\"wellLs\":{:.2},\"soilPco2\":{:.5},\"cavePco2\":{:.5},\
         \"maxHeadM\":{:.2},\"minHeadM\":{:.2},\"springDischargeLs\":{:.3},\"springCount\":{},\
         \"waterBalanceRelErr\":{:.3e},\"wellDrawdownM\":{:.3},\"thiemDrawdownM\":{:.3},\
         \"soilCaMmolL\":{:.3},\"caveCaMmolL\":{:.3},\
         \"karstYears\":{:.1},\"karstFlowGain\":{:.2},\"karstOutletLs\":{:.4},\
         \"karstMaxApertureMm\":{:.2},\"karstBreakthroughYear\":",
        kind.slug(),
        rain_mm_yr,
        well_l_s,
        soil_pco2_atm,
        cave_pco2_atm,
        max_head,
        min_head,
        spring_l_s,
        spring_count,
        wb.relative_error,
        well_drawdown_m,
        thiem_pred_m,
        soil_ca,
        cave_ca,
        karst.elapsed_years(),
        karst.flow_gain(),
        karst.outlet_discharge() * 1000.0,
        karst.max_aperture() * 1000.0,
    );
    if let Some(bt) = karst.breakthrough_year() {
        let _ = write!(out, "{:.1}", bt);
    } else {
        let _ = write!(out, "null");
    }
    let _ = write!(
        out,
        ",\"chamberYears\":{:.1},\"stalactiteCm\":{:.2},\"stalagmiteCm\":{:.2},\
         \"speleothemRateMmYr\":{:.4},\"sectionLen\":{},\"surface\":",
        chamber_years, stalactite_cm, stalagmite_cm, growth_mm_yr, n_sec,
    );
    write_f32_json_array(out, &section[1..1 + n_sec]);
    out.push_str(",\"waterTable\":");
    write_f32_json_array(out, &section[1 + n_sec..1 + 2 * n_sec]);
    out.push_str(",\"apertureMm\":");
    write_f32_json_array(out, &section[1 + 2 * n_sec..1 + 3 * n_sec]);
    out.push('}');
}

fn pack_section_buffer(
    kind: PresetKind,
    aquifer: &Aquifer,
    karst: &KarstNetwork,
    surface_elev: &[f64],
    section: &mut Vec<f32>,
) {
    section.clear();
    match kind {
        PresetKind::Well => {
            let n = WELL_N;
            let mid = n / 2;
            section.push(n as f32);
            for c in 0..n {
                section.push(surface_elev[mid * n + c] as f32);
            }
            for c in 0..n {
                section.push(aquifer.head_at(c, mid).unwrap_or(28.0) as f32);
            }
            for _ in 0..n {
                section.push(0.0);
            }
        }
        _ => {
            let n = HILL_NX;
            let mid = HILL_NY / 2;
            section.push(n as f32);
            for c in 0..n {
                section.push(surface_elev[mid * n + c] as f32);
            }
            for c in 0..n {
                section.push(aquifer.water_table_at(c, mid).unwrap_or(12.0) as f32);
            }
            let knx = karst.nx();
            let kny = karst.ny();
            for c in 0..n {
                let kc = ((c * (knx - 1)) / (n - 1)).min(knx - 1);
                let mut max_mm = 0.0_f64;
                for kr in 0..kny {
                    if let Some(a) = karst.aperture_at(kc, kr) {
                        max_mm = max_mm.max(a * 1000.0);
                    }
                }
                section.push(max_mm as f32);
            }
        }
    }
}

fn head_bounds(aquifer: &Aquifer) -> (f64, f64) {
    let mut min_head = f64::INFINITY;
    let mut max_head = f64::NEG_INFINITY;
    for &h in aquifer.heads() {
        min_head = min_head.min(h);
        max_head = max_head.max(h);
    }
    (min_head, max_head)
}

fn compute_well_drawdown(kind: PresetKind, aquifer: &Aquifer, well_l_s: f64) -> (f64, f64) {
    if kind != PresetKind::Well {
        return (0.0, 0.0);
    }
    let mid = WELL_N / 2;
    let avg_ring = |d: usize| -> f64 {
        0.25 * (aquifer.head_at(mid + d, mid).unwrap_or(28.0)
            + aquifer.head_at(mid - d, mid).unwrap_or(28.0)
            + aquifer.head_at(mid, mid + d).unwrap_or(28.0)
            + aquifer.head_at(mid, mid - d).unwrap_or(28.0))
    };
    let sim_diff = (avg_ring(6) - avg_ring(1)).max(0.0);
    let pred = thiem_drawdown(well_l_s * 1e-3, 1.0e-4 * 20.0, 16.0, 96.0).unwrap_or(0.0);
    (sim_diff, pred)
}

fn write_f32_json_array(out: &mut String, slice: &[f32]) {
    out.push('[');
    for (i, &val) in slice.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{:.2}", val);
    }
    out.push(']');
}
