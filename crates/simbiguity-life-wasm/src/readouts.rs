//! JSON readout formatting for Lotka–Volterra cycles, the three-species
//! predator garden, and Mendelian Punnett-square crosses.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_life::{
    chi_squared, Allele, Garden, Gene, Genotype, LotkaVolterra, Phenotype, PunnettSquare, Rational,
    TraitExpression, MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS,
};
use simbiguity_plot::json::{push_fixed, push_sci, push_u64};

pub use crate::daisyworld_readouts::{
    daisyworld_status, sweep_viable_summary, write_daisyworld_json, ViableSweepSummary,
};

/// Summarized Mendelian cross state ready for JSON serialization and plotting.
pub struct CrossReport {
    /// Active cross mode (`0` vines, `1` Mendel monohybrid, `2` dihybrid, `3` Mendel 1866 historical).
    pub mode: u32,
    /// Loci definitions for this cross.
    pub genes: Vec<Gene>,
    /// First parent genotype.
    pub parent_a: Genotype,
    /// Second parent genotype.
    pub parent_b: Genotype,
    /// Exact Punnett square.
    pub square: PunnettSquare,
    /// Exact phenotype ratios `(Phenotype, Rational)`.
    pub expected: Vec<(Phenotype, Rational)>,
    /// Observed counts matching `expected` order.
    pub observed_counts: Vec<u64>,
    /// Seeded offspring list (empty when displaying historical 1866 totals).
    pub children: Vec<Genotype>,
    /// Total offspring count `N`.
    pub total: u64,
    /// RNG seed used for offspring draw.
    pub seed: u64,
    /// Pearson's `χ²` statistic against `expected`.
    pub chi2: f64,
}

impl CrossReport {
    /// CSS tone slug for a phenotype (`"dominant"`, `"intermediate"`, `"recessive"`, or `"mixed"`).
    pub fn tone_for(pheno: &Phenotype) -> &'static str {
        if pheno.traits.len() == 1 {
            match pheno.traits[0] {
                TraitExpression::Dominant => "dominant",
                TraitExpression::Intermediate => "intermediate",
                TraitExpression::Recessive => "recessive",
            }
        } else {
            match (pheno.traits.first(), pheno.traits.get(1)) {
                (Some(TraitExpression::Dominant), Some(TraitExpression::Dominant)) => "dom-dom",
                (Some(TraitExpression::Dominant), _) => "dom-rec",
                (_, Some(TraitExpression::Dominant)) => "rec-dom",
                _ => "recessive",
            }
        }
    }
}

/// Formats a haploid gamete allele slice using `genes`.
pub fn format_gamete(gamete: &[Allele], genes: &[Gene]) -> String {
    let mut s = String::with_capacity(gamete.len());
    for (i, &a) in gamete.iter().enumerate() {
        if let Some(g) = genes.get(i) {
            s.push(a.symbol(g));
        }
    }
    s
}

#[inline(never)]
pub(crate) fn push_kv_f(out: &mut String, key: &str, val: f64, dec: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, val, dec);
}

#[inline(never)]
fn push_kv_u(out: &mut String, key: &str, val: u64) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_u64(out, val);
}

#[inline(never)]
pub(crate) fn push_kv_bool(out: &mut String, key: &str, val: bool) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    out.push_str(if val { "true" } else { "false" });
}

#[inline(never)]
pub(crate) fn push_kv_str(out: &mut String, key: &str, val: &str) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":\"");
    out.push_str(val);
    out.push('"');
}

/// Writes JSON readouts for the two-species [`LotkaVolterra`] scene.
pub fn write_cycles_json(out: &mut String, sim: &LotkaVolterra, initial_invariant: f64) {
    out.clear();
    let (eq_x, eq_y) = sim.equilibrium();
    let period = sim.small_cycle_period();
    let inv = sim.invariant();
    let drift =
        if initial_invariant.is_finite() && initial_invariant.abs() > 1e-12 && inv.is_finite() {
            ((inv - initial_invariant) / initial_invariant).abs()
        } else {
            0.0
        };
    let p = sim.state().params;
    out.push_str("{\"scene\":\"cycles\"");
    push_kv_f(out, "prey", sim.prey(), 3);
    push_kv_f(out, "predators", sim.predators(), 3);
    push_kv_f(out, "time", sim.time(), 2);
    push_kv_f(out, "eq_prey", eq_x, 3);
    push_kv_f(out, "eq_predators", eq_y, 3);
    push_kv_f(out, "period", period, 3);
    push_kv_f(out, "invariant", if inv.is_finite() { inv } else { 0.0 }, 6);
    out.push_str(",\"invariant_drift\":");
    push_sci(out, drift, 3);
    push_kv_f(out, "alpha", p.alpha, 2);
    push_kv_f(out, "beta", p.beta, 2);
    push_kv_f(out, "delta", p.delta, 2);
    push_kv_f(out, "gamma", p.gamma, 2);
    push_kv_str(out, "status", "Closed Lotka–Volterra orbit");
    out.push('}');
}

/// Writes JSON readouts for the three-species [`Garden`] scene.
pub fn write_garden_json(
    out: &mut String,
    garden: &Garden,
    start: (f64, f64, f64),
    peak_aphids: f64,
) {
    out.clear();
    let a = garden.aphids();
    let l = garden.ladybirds();
    let b = garden.birds();
    let all_alive = garden.state().all_alive();
    let status = if all_alive && peak_aphids < 1500.0 {
        "Thriving balance — all 3 species persist"
    } else if l == 0.0 && a > 1200.0 {
        "Collapsed — ladybirds extinct, aphid outbreak"
    } else if a == 0.0 {
        "Collapsed — aphids driven extinct"
    } else if l == 0.0 {
        "Collapsed — ladybirds driven extinct"
    } else if b == 0.0 {
        "Collapsed — birds departed / extinct"
    } else {
        "Stressed — aphid surge near carrying capacity"
    };
    let (eq_a, eq_l, eq_b) = garden.equilibrium();
    out.push_str("{\"scene\":\"garden\"");
    push_kv_f(out, "aphids", a, 1);
    push_kv_f(out, "ladybirds", l, 1);
    push_kv_f(out, "birds", b, 2);
    push_kv_f(out, "start_aphids", start.0, 0);
    push_kv_f(out, "start_ladybirds", start.1, 0);
    push_kv_f(out, "start_birds", start.2, 1);
    push_kv_f(out, "peak_aphids", peak_aphids, 1);
    push_kv_f(out, "eq_aphids", eq_a, 0);
    push_kv_f(out, "eq_ladybirds", eq_l, 1);
    push_kv_f(out, "eq_birds", eq_b, 1);
    push_kv_f(out, "time_days", garden.time(), 1);
    push_kv_bool(out, "all_alive", all_alive);
    push_kv_bool(out, "aphids_extinct", a == 0.0);
    push_kv_bool(out, "ladybirds_extinct", l == 0.0);
    push_kv_bool(out, "birds_extinct", b == 0.0);
    push_kv_str(out, "status", status);
    out.push('}');
}

/// Writes JSON readouts for a Mendelian cross (`vines` or `mendel`).
pub fn write_cross_json(out: &mut String, scene_slug: &str, rep: &CrossReport) {
    out.clear();
    let pa_sym = rep.parent_a.format_symbols(&rep.genes);
    let pb_sym = rep.parent_b.format_symbols(&rep.genes);
    let pa_lbl = rep
        .parent_a
        .phenotype(&rep.genes)
        .map(|p| p.label(&rep.genes))
        .unwrap_or_default();
    let pb_lbl = rep
        .parent_b
        .phenotype(&rep.genes)
        .map(|p| p.label(&rep.genes))
        .unwrap_or_default();

    let mendel_chi2 =
        chi_squared(&[MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS], &[3.0, 1.0]).unwrap_or(0.26288);

    let blue_or_rec = rep
        .expected
        .iter()
        .zip(rep.observed_counts.iter())
        .find(|((p, _), _)| p.traits.iter().all(|&t| t == TraitExpression::Recessive))
        .map(|(_, &c)| c)
        .unwrap_or(0);

    out.push_str("{\"scene\":\"");
    out.push_str(scene_slug);
    out.push('"');
    push_kv_u(out, "cross_mode", u64::from(rep.mode));
    push_kv_str(out, "parent_a", &pa_sym);
    push_kv_str(out, "parent_b", &pb_sym);
    push_kv_str(out, "parent_a_label", &pa_lbl);
    push_kv_str(out, "parent_b_label", &pb_lbl);
    push_kv_u(out, "total", rep.total);
    push_kv_u(out, "seed", rep.seed);
    push_kv_f(out, "chi_squared", rep.chi2, 3);
    push_kv_u(out, "recessive_count", blue_or_rec);
    out.push_str(",\"mendel_1866\":{\"round\":");
    push_u64(out, MENDEL_ROUND_PEAS);
    push_kv_u(out, "wrinkled", MENDEL_WRINKLED_PEAS);
    push_kv_u(out, "total", MENDEL_ROUND_PEAS + MENDEL_WRINKLED_PEAS);
    push_kv_f(out, "chi_squared", mendel_chi2, 3);
    out.push_str("},");

    write_punnett_section(out, rep);
    write_categories_section(out, rep);
    write_preview_section(out, rep);
    out.push('}');
}

fn write_punnett_section(out: &mut String, rep: &CrossReport) {
    out.push_str("\"punnett_rows\":[");
    for (i, g) in rep.square.maternal_gametes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&format_gamete(g, &rep.genes));
        out.push('"');
    }
    out.push_str("],\"punnett_cols\":[");
    for (i, g) in rep.square.paternal_gametes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&format_gamete(g, &rep.genes));
        out.push('"');
    }
    out.push_str("],\"punnett_cells\":[");
    for (r_idx, row) in rep.square.grid.iter().enumerate() {
        if r_idx > 0 {
            out.push(',');
        }
        out.push('[');
        for (c_idx, cell) in row.iter().enumerate() {
            if c_idx > 0 {
                out.push(',');
            }
            let g_sym = cell.format_symbols(&rep.genes);
            let pheno = cell
                .phenotype(&rep.genes)
                .unwrap_or(Phenotype { traits: Vec::new() });
            let p_lbl = pheno.label(&rep.genes);
            let tone = CrossReport::tone_for(&pheno);
            out.push_str("{\"genotype\":\"");
            out.push_str(&g_sym);
            out.push('"');
            push_kv_str(out, "phenotype", &p_lbl);
            push_kv_str(out, "tone", tone);
            out.push('}');
        }
        out.push(']');
    }
    out.push_str("],");
}

fn write_categories_section(out: &mut String, rep: &CrossReport) {
    out.push_str("\"categories\":[");
    let total_f = (rep.total.max(1)) as f64;
    for (i, ((pheno, rat), &obs)) in rep
        .expected
        .iter()
        .zip(rep.observed_counts.iter())
        .enumerate()
    {
        if i > 0 {
            out.push(',');
        }
        let lbl = pheno.label(&rep.genes);
        let tone = CrossReport::tone_for(pheno);
        let exp_count = (rep.total as f64) * rat.as_f64();
        let obs_frac = (obs as f64) / total_f;
        out.push_str("{\"phenotype\":\"");
        out.push_str(&lbl);
        out.push('"');
        push_kv_str(out, "tone", tone);
        push_kv_u(out, "num", rat.num);
        push_kv_u(out, "den", rat.den);
        push_kv_f(out, "expected_frac", rat.as_f64(), 4);
        push_kv_f(out, "expected_count", exp_count, 2);
        push_kv_u(out, "observed", obs);
        push_kv_f(out, "observed_frac", obs_frac, 4);
        out.push('}');
    }
    out.push_str("],");
}

fn write_preview_section(out: &mut String, rep: &CrossReport) {
    out.push_str("\"sample_preview\":[");
    for (i, child) in rep.children.iter().take(40).enumerate() {
        if i > 0 {
            out.push(',');
        }
        let g_sym = child.format_symbols(&rep.genes);
        let pheno = child
            .phenotype(&rep.genes)
            .unwrap_or(Phenotype { traits: Vec::new() });
        let lbl = pheno.label(&rep.genes);
        let tone = CrossReport::tone_for(&pheno);
        out.push_str("{\"genotype\":\"");
        out.push_str(&g_sym);
        out.push('"');
        push_kv_str(out, "phenotype", &lbl);
        push_kv_str(out, "tone", tone);
        out.push('}');
    }
    out.push(']');
}
