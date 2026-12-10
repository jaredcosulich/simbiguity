//! JSON readout formatting for Lotka–Volterra cycles, the three-species
//! predator garden, and Mendelian Punnett-square crosses.

use std::fmt::Write;
use std::string::String;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_life::{
    chi_squared, Allele, Garden, Gene, Genotype, LotkaVolterra, Phenotype, PunnettSquare, Rational,
    TraitExpression, MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS,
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
    let _ = write!(
        out,
        "{{\"scene\":\"cycles\",\"prey\":{:.3},\"predators\":{:.3},\"time\":{:.2},\"eq_prey\":{:.3},\"eq_predators\":{:.3},\"period\":{:.3},\"invariant\":{:.6},\"invariant_drift\":{:.3e},\"alpha\":{:.2},\"beta\":{:.2},\"delta\":{:.2},\"gamma\":{:.2},\"status\":\"Closed Lotka–Volterra orbit\"}}",
        sim.prey(),
        sim.predators(),
        sim.time(),
        eq_x,
        eq_y,
        period,
        if inv.is_finite() { inv } else { 0.0 },
        drift,
        p.alpha,
        p.beta,
        p.delta,
        p.gamma,
    );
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
    let _ = write!(
        out,
        "{{\"scene\":\"garden\",\"aphids\":{:.1},\"ladybirds\":{:.1},\"birds\":{:.2},\"start_aphids\":{:.0},\"start_ladybirds\":{:.0},\"start_birds\":{:.1},\"peak_aphids\":{:.1},\"eq_aphids\":{:.0},\"eq_ladybirds\":{:.1},\"eq_birds\":{:.1},\"time_days\":{:.1},\"all_alive\":{},\"aphids_extinct\":{},\"ladybirds_extinct\":{},\"birds_extinct\":{},\"status\":\"{}\"}}",
        a,
        l,
        b,
        start.0,
        start.1,
        start.2,
        peak_aphids,
        eq_a,
        eq_l,
        eq_b,
        garden.time(),
        all_alive,
        a == 0.0,
        l == 0.0,
        b == 0.0,
        status,
    );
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

    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"cross_mode\":{},\"parent_a\":\"{}\",\"parent_b\":\"{}\",\"parent_a_label\":\"{}\",\"parent_b_label\":\"{}\",\"total\":{},\"seed\":{},\"chi_squared\":{:.3},\"recessive_count\":{},\"mendel_1866\":{{\"round\":{},\"wrinkled\":{},\"total\":{},\"chi_squared\":{:.3}}},",
        scene_slug,
        rep.mode,
        pa_sym,
        pb_sym,
        pa_lbl,
        pb_lbl,
        rep.total,
        rep.seed,
        rep.chi2,
        blue_or_rec,
        MENDEL_ROUND_PEAS,
        MENDEL_WRINKLED_PEAS,
        MENDEL_ROUND_PEAS + MENDEL_WRINKLED_PEAS,
        mendel_chi2,
    );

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
        let _ = write!(out, "\"{}\"", format_gamete(g, &rep.genes));
    }
    out.push_str("],\"punnett_cols\":[");
    for (i, g) in rep.square.paternal_gametes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "\"{}\"", format_gamete(g, &rep.genes));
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
            let _ = write!(
                out,
                "{{\"genotype\":\"{}\",\"phenotype\":\"{}\",\"tone\":\"{}\"}}",
                g_sym, p_lbl, tone
            );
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
        let _ = write!(
            out,
            "{{\"phenotype\":\"{}\",\"tone\":\"{}\",\"num\":{},\"den\":{},\"expected_frac\":{:.4},\"expected_count\":{:.2},\"observed\":{},\"observed_frac\":{:.4}}}",
            lbl,
            tone,
            rat.num,
            rat.den,
            rat.as_f64(),
            exp_count,
            obs,
            obs_frac
        );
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
        let _ = write!(
            out,
            "{{\"genotype\":\"{}\",\"phenotype\":\"{}\",\"tone\":\"{}\"}}",
            g_sym, lbl, tone
        );
    }
    out.push(']');
}
