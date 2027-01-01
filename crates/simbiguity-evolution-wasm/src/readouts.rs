//! JSON readout formatting for `simbiguity-evolution-wasm`.

use std::fmt::Write;
use std::string::String;

use simbiguity_evolution::{
    expected_genotypes, fixation_probability, mean_fixation_time_neutral, step_cline_frequency,
    step_cline_width,
};

use crate::presets::{PresetKind, MANCHESTER_MARKERS};

/// Point in the moth / population allele-frequency history.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HistoryPoint {
    pub year: f64,
    pub generation: u64,
    pub allele_p: f64,
    pub melanic: f64,
    pub soot: f64,
}

/// Aggregated readout inputs passed to [`format_readouts`].
pub(crate) struct ReadoutData<'a> {
    pub kind: PresetKind,
    pub year: f64,
    pub generation: u64,
    pub soot: f64,
    pub bark_lightness: f64,
    pub pop_n: u32,
    pub predation: f64,
    pub dominance: f64,
    pub migration: f64,
    pub allele_p: f64,
    pub melanic: f64,
    pub survival_typica: f64,
    pub survival_carbonaria: f64,
    pub selection_s: f64,
    pub history: &'a [HistoryPoint],
    pub drift_traces: &'a [std::vec::Vec<f32>],
    pub drift_fixed_fraction: f64,
    pub drift_mean_fix_time: Option<f64>,
    pub drift_fixed_count: usize,
    pub drift_lost_count: usize,
    pub drift_poly_count: usize,
    pub drift_hist_bins: &'a [u32],
    pub drift_hist_max_gen: f64,
    pub cline_freqs: &'a [f64],
    pub cline_width: f64,
    pub cline_sigma: f64,
    pub cline_selection_s: f64,
}

/// Formats the current evolution state, Hardy-Weinberg expectations, Kimura
/// references, historical Manchester markers, and chart series into `out`.
pub(crate) fn format_readouts(data: &ReadoutData<'_>, out: &mut String) {
    out.clear();
    let hw = expected_genotypes(data.allele_p).unwrap_or(simbiguity_evolution::GenotypeFreqs {
        hom_dom: 0.0,
        het: 0.0,
        hom_rec: 1.0,
    });
    let p_new = 1.0 / (2.0 * f64::from(data.pop_n.max(1)));
    let kimura_u = fixation_probability(data.pop_n, data.selection_s.max(0.0), p_new);
    let neutral_4n = mean_fixation_time_neutral(data.pop_n, p_new);

    let _ = write!(
        out,
        "{{\"preset\":\"{}\",\"year\":{:.1},\"generation\":{},\"soot\":{:.4},\"barkLightness\":{:.4},\"n\":{},\"predation\":{:.4},\"dominance\":{:.4},\"migration\":{:.4},\"alleleP\":{:.5},\"melanic\":{:.5},\"hwAA\":{:.5},\"hwAa\":{:.5},\"hwaa\":{:.5},\"survivalTypica\":{:.4},\"survivalCarbonaria\":{:.4},\"selectionS\":{:.4},\"kimuraU\":{:.5},\"neutralFixProb\":{:.5},\"neutralFixTime\":{:.1},\"driftFixedFrac\":{:.5},\"driftFixedCount\":{},\"driftLostCount\":{},\"driftPolyCount\":{},\"driftHistMaxGen\":{:.1},\"clineWidth\":{:.3},\"clineSigma\":{:.4},\"clineSelectionS\":{:.6},",
        data.kind.slug(),
        data.year,
        data.generation,
        data.soot,
        data.bark_lightness,
        data.pop_n,
        data.predation,
        data.dominance,
        data.migration,
        data.allele_p,
        data.melanic,
        hw.hom_dom,
        hw.het,
        hw.hom_rec,
        data.survival_typica,
        data.survival_carbonaria,
        data.selection_s,
        kimura_u,
        p_new,
        neutral_4n,
        data.drift_fixed_fraction,
        data.drift_fixed_count,
        data.drift_lost_count,
        data.drift_poly_count,
        data.drift_hist_max_gen,
        data.cline_width,
        data.cline_sigma,
        data.cline_selection_s,
    );

    if let Ok(theory_w) = step_cline_width(data.migration, data.cline_selection_s) {
        let _ = write!(out, "\"clineTheoryWidth\":{theory_w:.4},");
    } else {
        out.push_str("\"clineTheoryWidth\":null,");
    }

    if let Some(t) = data.drift_mean_fix_time {
        let _ = write!(out, "\"driftMeanFixTime\":{t:.1},");
    } else {
        out.push_str("\"driftMeanFixTime\":null,");
    }

    // Historical Manchester reference markers (cited, not fitted).
    out.push_str("\"markers\":[");
    for (i, m) in MANCHESTER_MARKERS.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"year\":{:.0},\"melanic\":{:.3},\"label\":\"{}\"}}",
            m.year, m.melanic, m.label
        );
    }
    out.push_str("],\"history\":[");
    for (i, pt) in data.history.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "[{:.1},{},{:.4},{:.4},{:.3}]",
            pt.year, pt.generation, pt.allele_p, pt.melanic, pt.soot
        );
    }
    out.push_str("],\"driftHist\":[");
    for (i, &c) in data.drift_hist_bins.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{c}");
    }
    out.push_str("],\"driftTraces\":[");
    for (ti, tr) in data.drift_traces.iter().enumerate() {
        if ti > 0 {
            out.push(',');
        }
        out.push('[');
        for (j, &v) in tr.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            let _ = write!(out, "{v:.3}");
        }
        out.push(']');
    }
    out.push_str("],\"cline\":[");
    for (i, &p) in data.cline_freqs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{p:.4}");
    }
    out.push_str("],\"clineTheory\":[");
    write_cline_theory_array(
        out,
        data.cline_freqs.len(),
        data.migration,
        data.cline_selection_s,
    );
    out.push_str("]}");
}

/// Appends the comma-separated Haldane-Nagylaki closed-form frequency curve
/// evaluated at each deme centre `x = (i + 0.5) - deme_count / 2`.
fn write_cline_theory_array(out: &mut String, deme_count: usize, migration: f64, selection_s: f64) {
    if selection_s <= 0.0 {
        return;
    }
    let split = (deme_count / 2) as f64;
    for i in 0..deme_count {
        if i > 0 {
            out.push(',');
        }
        let x = (i as f64 + 0.5) - split;
        let p = step_cline_frequency(migration, selection_s, x).unwrap_or(0.5);
        let _ = write!(out, "{p:.4}");
    }
}
