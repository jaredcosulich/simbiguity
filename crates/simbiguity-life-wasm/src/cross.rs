//! Mendelian cross decoding, report building, and `simbiguity-plot` series
//! population for `simbiguity-life-wasm`.

use std::vec::Vec;

use simbiguity_life::{
    chi_squared_ratios, cross, expected_ratios, offspring, Allele, Gene, Genotype, LifeError,
    MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS,
};
use simbiguity_plot::Series;

use crate::readouts::CrossReport;

/// Decodes a single-locus parent selector (`0` = AA, `1` = Aa, `2` = aa).
pub(crate) fn decode_monohybrid_parent(code: u32) -> Genotype {
    match code {
        0 => Genotype::monohybrid(Allele::Dominant, Allele::Dominant),
        2 => Genotype::monohybrid(Allele::Recessive, Allele::Recessive),
        _ => Genotype::monohybrid(Allele::Dominant, Allele::Recessive),
    }
}

/// Decodes a two-locus dihybrid parent selector (`0` = RRYY, `1` = RrYy, `2` = Rryy, `3` = rrYy, `4` = rryy).
pub(crate) fn decode_dihybrid_parent(code: u32) -> Result<Genotype, LifeError> {
    let symbols = match code {
        0 => "RRYY",
        2 => "Rryy",
        3 => "rrYy",
        4 => "rryy",
        _ => "RrYy",
    };
    Genotype::from_symbols(symbols)
}

/// Builds a complete [`CrossReport`] for `mode` (`0` vines, `1` monohybrid,
/// `2` dihybrid, `3` Mendel 1866 historical counts).
pub(crate) fn build_cross_report(
    mode: u32,
    parent_a_code: u32,
    parent_b_code: u32,
    count: usize,
    seed: u64,
) -> Result<CrossReport, LifeError> {
    let (genes, parent_a, parent_b) = match mode {
        0 => (
            std::vec![Gene::conservatory_bloom()],
            decode_monohybrid_parent(parent_a_code),
            decode_monohybrid_parent(parent_b_code),
        ),
        2 => (
            std::vec![Gene::mendel_seed_shape(), Gene::mendel_seed_colour()],
            decode_dihybrid_parent(parent_a_code)?,
            decode_dihybrid_parent(parent_b_code)?,
        ),
        _ => (
            std::vec![Gene::mendel_seed_shape()],
            decode_monohybrid_parent(parent_a_code),
            decode_monohybrid_parent(parent_b_code),
        ),
    };

    let square = cross(&parent_a, &parent_b)?;
    let expected = expected_ratios(&parent_a, &parent_b, &genes)?;

    if mode == 3 {
        let observed_counts = std::vec![MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS];
        let ratios: Vec<_> = expected.iter().map(|(_, r)| *r).collect();
        let chi2 = chi_squared_ratios(&observed_counts, &ratios).unwrap_or(0.0);
        return Ok(CrossReport {
            mode,
            genes,
            parent_a,
            parent_b,
            square,
            expected,
            observed_counts,
            children: Vec::new(),
            total: MENDEL_ROUND_PEAS + MENDEL_WRINKLED_PEAS,
            seed,
            chi2,
        });
    }

    let children = offspring(&parent_a, &parent_b, seed, count)?;
    let mut observed_counts = std::vec![0u64; expected.len()];
    for child in &children {
        let pheno = child.phenotype(&genes)?;
        if let Some(pos) = expected.iter().position(|(p, _)| *p == pheno) {
            observed_counts[pos] += 1;
        }
    }
    let ratios: Vec<_> = expected.iter().map(|(_, r)| *r).collect();
    let chi2 = if expected.len() > 1 {
        chi_squared_ratios(&observed_counts, &ratios).unwrap_or(0.0)
    } else {
        0.0
    };

    Ok(CrossReport {
        mode,
        genes,
        parent_a,
        parent_b,
        square,
        expected,
        observed_counts,
        children,
        total: count as u64,
        seed,
        chi2,
    })
}

/// Populates convergence curves (`series_a/b/c`) and expected-vs-observed bar
/// pillars (`phase_series`, `eq_marker`) from `rep`.
pub(crate) fn populate_cross_series(
    rep: &CrossReport,
    series_a: &mut Series,
    series_b: &mut Series,
    series_c: &mut Series,
    phase_series: &mut Series,
    eq_marker: &mut Series,
) {
    let last_exp = rep.expected.last().map(|(_, r)| r.as_f64()).unwrap_or(0.25);

    if rep.children.is_empty() {
        let obs_first =
            (rep.observed_counts.first().copied().unwrap_or(0) as f64) / (rep.total.max(1) as f64);
        let obs_last =
            (rep.observed_counts.last().copied().unwrap_or(0) as f64) / (rep.total.max(1) as f64);
        series_a.push(1.0, obs_last);
        series_a.push(20.0, obs_last);
        series_b.push(1.0, obs_first);
        series_b.push(20.0, obs_first);
        series_c.push(1.0, last_exp);
        series_c.push(20.0, last_exp);
    } else {
        let n = rep.children.len();
        let stride = (n / 200).max(1);
        let mut count_first = 0u64;
        let mut count_last = 0u64;
        let first_pheno = rep.expected.first().map(|(p, _)| p.clone());
        let last_pheno = rep.expected.last().map(|(p, _)| p.clone());

        for (idx, child) in rep.children.iter().enumerate() {
            if let Ok(p) = child.phenotype(&rep.genes) {
                if Some(&p) == first_pheno.as_ref() {
                    count_first += 1;
                }
                if Some(&p) == last_pheno.as_ref() {
                    count_last += 1;
                }
            }
            let step_num = idx + 1;
            if step_num == 1 || step_num % stride == 0 || step_num == n {
                let x = step_num as f64;
                series_a.push(x, (count_last as f64) / x);
                series_b.push(x, (count_first as f64) / x);
                series_c.push(x, last_exp);
            }
        }
    }

    let total_f = (rep.total.max(1)) as f64;
    for (i, ((_, rat), &obs)) in rep
        .expected
        .iter()
        .zip(rep.observed_counts.iter())
        .enumerate()
    {
        let x_exp = (i as f64) + 0.72;
        let x_obs = (i as f64) + 1.08;
        let exp_f = rat.as_f64();
        let obs_f = (obs as f64) / total_f;

        phase_series.push(x_exp - 0.12, 0.0);
        phase_series.push(x_exp - 0.09, exp_f);
        phase_series.push(x_exp + 0.09, exp_f);
        phase_series.push(x_exp + 0.12, 0.0);

        eq_marker.push(x_obs - 0.12, 0.0);
        eq_marker.push(x_obs - 0.09, obs_f);
        eq_marker.push(x_obs + 0.09, obs_f);
        eq_marker.push(x_obs + 0.12, 0.0);
    }
}
