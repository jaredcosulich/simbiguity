//! JSON telemetry & valley cross-section readout formatting for
//! `simbiguity-glaciers-wasm`.

use std::fmt::Write;
use std::string::String;

use simbiguity_glaciers::{Glacier, SECONDS_PER_YEAR};

use crate::presets::{SceneKind, TerminusRecord, CELL_SIZE_M, GRID_N};

/// Formats the current glacier metrics, terminus retreat history, and mid-valley
/// V-vs-U cross-section profile as a compact JSON string.
pub(crate) fn format_readouts(
    kind: SceneKind,
    glacier: &Glacier,
    initial_bed: &[f64],
    history: &[TerminusRecord],
    hide_ice: bool,
    out: &mut String,
) {
    out.clear();

    let params = glacier.params();
    let max_h = glacier.max_thickness();
    let area_km2 = glacier.glaciated_area() * 1e-6;
    let vol_km3 = glacier.total_volume() * 1e-9;
    let max_speed_myr = glacier.max_surface_speed() * SECONDS_PER_YEAR;
    let max_abrade_mmyr = glacier.max_abrasion_rate() * SECONDS_PER_YEAR * 1000.0;

    let mut max_slide_ms = 0.0_f64;
    for &u in glacier.basal_sliding() {
        if u > max_slide_ms {
            max_slide_ms = u;
        }
    }
    let max_slide_myr = max_slide_ms * SECONDS_PER_YEAR;

    let bed = glacier.bed();
    let thick = glacier.thickness();
    let mut max_carve = 0.0_f64;
    for (i, &b) in bed.iter().enumerate() {
        let cut = initial_bed[i] - b;
        if cut > max_carve {
            max_carve = cut;
        }
    }

    let term = glacier.terminus();

    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"elapsedYears\":{:.1},\"elaM\":{:.1},\"effectiveElaM\":{:.1},\"balanceGradient\":{:.4},\"warmingC\":{:.2},\"hideIce\":{},\"maxThicknessM\":{:.1},\"glaciatedAreaKm2\":{:.2},\"volumeKm3\":{:.3},\"maxSpeedMYr\":{:.1},\"maxSlidingMYr\":{:.1},\"maxAbrasionMmYr\":{:.2},\"maxCarveDepthM\":{:.1},\"terminus\":",
        kind.slug(),
        glacier.elapsed_years(),
        params.balance.ela_m,
        glacier.effective_ela(),
        params.balance.gradient_per_year,
        params.balance.temp_offset_c,
        if hide_ice { "true" } else { "false" },
        max_h,
        area_km2,
        vol_km3,
        max_speed_myr,
        max_slide_myr,
        max_abrade_mmyr,
        max_carve,
    );

    if let Some(t) = term {
        let _ = write!(
            out,
            "{{\"xM\":{:.0},\"zM\":{:.0},\"bedElevM\":{:.0},\"surfaceElevM\":{:.0},\"thicknessM\":{:.1}}}",
            t.x, t.z, t.bed_elevation, t.surface_elevation, t.thickness
        );
    } else {
        out.push_str("null");
    }

    // Terminus history (retreat markers by year).
    out.push_str(",\"terminusHistory\":[");
    for (i, rec) in history.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"year\":{:.0},\"xM\":{:.0},\"bedElevM\":{:.0},\"elaM\":{:.0}}}",
            rec.year, rec.x_m, rec.bed_elevation_m, rec.ela_m
        );
    }
    out.push(']');

    // Mid-valley cross-section (for V-vs-U carving profile chart, sampled at 53% down-valley,
    // right through the carved valley trough where upper V-ridges are dry and untouched!).
    let cross_ix = ((GRID_N * 53) / 100).min(GRID_N - 1);
    let _ = write!(
        out,
        ",\"crossSection\":{{\"xM\":{:.0},\"orig\":[",
        cross_ix as f64 * CELL_SIZE_M
    );
    for iz in 0..GRID_N {
        if iz > 0 {
            out.push(',');
        }
        let _ = write!(out, "{:.1}", initial_bed[iz * GRID_N + cross_ix]);
    }
    out.push_str("],\"bed\":[");
    for iz in 0..GRID_N {
        if iz > 0 {
            out.push(',');
        }
        let _ = write!(out, "{:.1}", bed[iz * GRID_N + cross_ix]);
    }
    out.push_str("],\"surf\":[");
    for iz in 0..GRID_N {
        if iz > 0 {
            out.push(',');
        }
        let idx = iz * GRID_N + cross_ix;
        let _ = write!(out, "{:.1}", bed[idx] + thick[idx]);
    }
    out.push_str("]}");

    // Longitudinal thalweg profile along the valley centre (minimum bed per column).
    out.push_str(",\"longitudinal\":{\"bed\":[");
    let mut thalweg_z = [GRID_N / 2; GRID_N];
    for (ix, tz_slot) in thalweg_z.iter_mut().enumerate() {
        let mut best_iz = GRID_N / 2;
        let mut best_b = f64::INFINITY;
        for iz in 8..(GRID_N - 8) {
            let b = bed[iz * GRID_N + ix];
            if b < best_b {
                best_b = b;
                best_iz = iz;
            }
        }
        *tz_slot = best_iz;
        if ix > 0 {
            out.push(',');
        }
        let _ = write!(out, "{:.1}", best_b);
    }
    out.push_str("],\"surf\":[");
    for (ix, &iz) in thalweg_z.iter().enumerate() {
        if ix > 0 {
            out.push(',');
        }
        let idx = iz * GRID_N + ix;
        let _ = write!(out, "{:.1}", bed[idx] + thick[idx]);
    }
    out.push_str("]}}");
}
