//! Preset initialization, Manchester soot timeline curve, and stepping-stone
//! cline helpers for [`crate::scene::EvolutionView`].

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_evolution::{
    bark_lightness_from_soot, camouflage_fitness, manchester_soot_for_year, Cline, EvolutionError,
    Fitness, Mutation, PepperedMoth, Population, PredatorModel,
};

use crate::presets::PresetKind;
use crate::readouts::HistoryPoint;

/// Initial simulation parameters derived from a [`PresetKind`].
pub(crate) struct PresetInitialSims {
    pub soot: f64,
    pub moth: PepperedMoth,
    pub drift_pop: Population,
    pub drift_mutants: Population,
    pub cline: Cline,
}

/// Builds the starting [`PepperedMoth`], Wright-Fisher [`Population`] ensembles,
/// and 24-deme [`Cline`] for `kind`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_initial_sims(
    kind: PresetKind,
    pop_n: u32,
    predation: f64,
    dominance: f64,
    migration: f64,
    drift_visible_lines: usize,
    drift_mutant_lines: usize,
    cline_demes: usize,
) -> Result<PresetInitialSims, EvolutionError> {
    let soot = match kind {
        PresetKind::Clean1848 => 0.05,
        PresetKind::Industrial1895 => 0.95,
        PresetKind::Recovery2000 => 0.08,
        PresetKind::DriftLab => 0.49,
        PresetKind::Cline => 0.50,
    };
    let predator = PredatorModel::new(predation, 0.24)?;
    let start_p = match kind {
        PresetKind::Clean1848 | PresetKind::Industrial1895 | PresetKind::Recovery2000 => 0.005,
        PresetKind::DriftLab | PresetKind::Cline => 0.5,
    };
    let mutation = match kind {
        PresetKind::Clean1848 => Mutation::new(1e-4, 0.0022)?,
        PresetKind::Recovery2000 => Mutation::new(0.014, 0.0015)?,
        _ => Mutation::new(1e-4, 1e-4)?,
    };
    let moth = PepperedMoth::new(
        None,
        start_p,
        bark_lightness_from_soot(soot),
        predator,
        dominance,
        mutation,
        1848,
    )?;
    let drift_pop = Population::from_frequency(
        pop_n,
        drift_visible_lines,
        0.5,
        Fitness::neutral(),
        Mutation::none(),
        2025,
    )?;
    let drift_mutants = Population::new(
        pop_n,
        drift_mutant_lines,
        1,
        Fitness::neutral(),
        Mutation::none(),
        9001,
    )?;
    let cline = build_city_countryside_cline(cline_demes, migration, predator, dominance)?;
    Ok(PresetInitialSims {
        soot,
        moth,
        drift_pop,
        drift_mutants,
        cline,
    })
}

/// Historical Manchester soot curve tuned so the 1848→1895 sweep and 1956→2003
/// Clean Air Act recovery align with published Manchester surveys.
pub(crate) fn historical_demo_soot(year: f64) -> f64 {
    if year < 1848.0 {
        manchester_soot_for_year(year)
    } else if year <= 1858.0 {
        let t = (year - 1848.0) / 10.0;
        0.10 + 0.85 * t
    } else if year <= 1956.0 {
        0.95
    } else if year <= 1974.0 {
        let t = (year - 1956.0) / 18.0;
        0.95 - 0.89 * (t * t * (3.0 - 2.0 * t))
    } else {
        0.06
    }
}

/// Builds per-deme camouflage fitnesses across a sooty city (left) to clean
/// countryside (right) boundary.
pub(crate) fn cline_fitness_vector(
    num_demes: usize,
    predator: PredatorModel,
    dominance: f64,
) -> Vec<Fitness> {
    let split = num_demes / 2;
    let mut out = Vec::with_capacity(num_demes);
    for i in 0..num_demes {
        let soot = if i < split { 0.94 } else { 0.05 };
        let l = bark_lightness_from_soot(soot);
        out.push(camouflage_fitness(l, predator, dominance));
    }
    out
}

/// Effective symmetric genic selection coefficient `s` across the city
/// (`soot = 0.94`) to countryside (`soot = 0.05`) step for Nagylaki's
/// `w = √(3m / s)` reference width.
pub(crate) fn cline_effective_selection(predator: PredatorModel, dominance: f64) -> f64 {
    let fit_left = camouflage_fitness(bark_lightness_from_soot(0.94), predator, dominance);
    let fit_right = camouflage_fitness(bark_lightness_from_soot(0.05), predator, dominance);
    let denom_l = fit_left.w_dom + fit_left.w_rec;
    let denom_r = fit_right.w_rec + fit_right.w_dom;
    let s_left = if denom_l > 0.0 {
        (fit_left.w_dom - fit_left.w_rec) / denom_l
    } else {
        0.0
    };
    let s_right = if denom_r > 0.0 {
        (fit_right.w_rec - fit_right.w_dom) / denom_r
    } else {
        0.0
    };
    (0.5 * (s_left + s_right)).max(0.0)
}

/// Builds the 24-deme city-to-countryside stepping-stone [`Cline`].
pub(crate) fn build_city_countryside_cline(
    num_demes: usize,
    migration: f64,
    predator: PredatorModel,
    dominance: f64,
) -> Result<Cline, EvolutionError> {
    let split = num_demes / 2;
    let mut init = Vec::with_capacity(num_demes);
    for i in 0..num_demes {
        init.push(if i < split { 0.92 } else { 0.08 });
    }
    let fitness = cline_fitness_vector(num_demes, predator, dominance);
    Cline::new(init, fitness, migration, None, Mutation::none(), 777)
}

/// Appends the current moth state to `history`, keeping the latest 260 points.
pub(crate) fn push_history_point(
    history: &mut Vec<HistoryPoint>,
    moth: &PepperedMoth,
    year: f64,
    soot: f64,
) {
    let st = *moth.state();
    history.push(HistoryPoint {
        year,
        generation: st.generation,
        allele_p: st.carbonaria_allele,
        melanic: st.melanic_phenotype,
        soot,
    });
    if history.len() > 260 {
        let drop_n = history.len() - 260;
        history.drain(0..drop_n);
    }
}

/// Appends the current allele frequencies of the tracked drift lines.
pub(crate) fn record_drift_traces_step(drift_traces: &mut [Vec<f32>], drift_pop: &Population) {
    for (i, tr) in drift_traces.iter_mut().enumerate() {
        tr.push(drift_pop.allele_frequency(i) as f32);
        if tr.len() > 220 {
            let drop_n = tr.len() - 220;
            tr.drain(0..drop_n);
        }
    }
}

/// Warms a newly constructed preset into its starting visual/scientific state.
#[allow(clippy::too_many_arguments)]
pub(crate) fn warmup_preset_state(
    kind: PresetKind,
    pop_n: u32,
    year: &mut f64,
    soot: &mut f64,
    moth: &mut PepperedMoth,
    drift_pop: &mut Population,
    drift_mutants: &mut Population,
    cline: &mut Cline,
    history: &mut Vec<HistoryPoint>,
    drift_traces: &mut [Vec<f32>],
) {
    history.clear();
    for tr in drift_traces.iter_mut() {
        tr.clear();
    }
    match kind {
        PresetKind::Clean1848 => {
            *soot = 0.05;
            let _ = moth.set_bark_lightness(bark_lightness_from_soot(*soot));
            *year = 1835.0;
            push_history_point(history, moth, *year, *soot);
            for _ in 0..13 {
                moth.step_generation();
                *year += 1.0;
                push_history_point(history, moth, *year, *soot);
            }
        }
        PresetKind::Industrial1895 => {
            *year = 1848.0;
            *soot = 0.12;
            let _ = moth.set_bark_lightness(bark_lightness_from_soot(*soot));
            push_history_point(history, moth, *year, *soot);
            for step in 1..=47 {
                *year = 1848.0 + step as f64;
                let t = (step as f64 / 8.0).min(1.0);
                *soot = 0.12 + 0.84 * t;
                let _ = moth.set_bark_lightness(bark_lightness_from_soot(*soot));
                moth.step_generation();
                push_history_point(history, moth, *year, *soot);
            }
        }
        PresetKind::Recovery2000 => {
            *year = 1848.0;
            *soot = 0.10;
            let _ = moth.set_bark_lightness(bark_lightness_from_soot(*soot));
            push_history_point(history, moth, *year, *soot);
            for yr in 1849..=2003 {
                *year = yr as f64;
                *soot = historical_demo_soot(*year);
                let _ = moth.set_bark_lightness(bark_lightness_from_soot(*soot));
                moth.step_generation();
                push_history_point(history, moth, *year, *soot);
            }
        }
        PresetKind::DriftLab => {
            *soot = 0.49;
            let _ = moth.set_bark_lightness(0.28);
            record_drift_traces_step(drift_traces, drift_pop);
            for _ in 0..120 {
                drift_pop.step_generation();
                drift_mutants.step_generation();
                record_drift_traces_step(drift_traces, drift_pop);
            }
            let extra = u64::from(pop_n).saturating_mul(6).min(1200);
            drift_mutants.run_until_absorbed(extra);
        }
        PresetKind::Cline => {
            *soot = 0.50;
            cline.step_generations(80);
        }
    }
}

/// Replays the Manchester peppered moth population deterministically from 1848
/// to `target_yr`, synchronizing `moth`, `year`, `soot`, and `history`.
pub(crate) fn replay_historical_year(
    target_yr: f64,
    predation: f64,
    dominance: f64,
    year: &mut f64,
    soot: &mut f64,
    moth: &mut PepperedMoth,
    history: &mut Vec<HistoryPoint>,
) -> Result<(), EvolutionError> {
    let predator = PredatorModel::new(predation, 0.24)?;
    let start_yr = 1848.0;
    let soot_now = historical_demo_soot(target_yr);
    *soot = soot_now;
    *year = target_yr;

    *moth = PepperedMoth::new(
        None,
        0.005,
        bark_lightness_from_soot(historical_demo_soot(start_yr)),
        predator,
        dominance,
        Mutation::new(0.014, 0.0015)?,
        1848,
    )?;
    history.clear();
    if target_yr <= start_yr {
        moth.set_bark_lightness(bark_lightness_from_soot(soot_now))?;
        push_history_point(history, moth, *year, *soot);
    } else {
        let mut yr = start_yr;
        *year = yr;
        *soot = historical_demo_soot(yr);
        push_history_point(history, moth, *year, *soot);
        let steps = (target_yr - start_yr) as u32;
        for _ in 0..steps {
            yr += 1.0;
            *year = yr;
            *soot = historical_demo_soot(yr);
            moth.set_bark_lightness(bark_lightness_from_soot(*soot))?;
            moth.step_generation();
            push_history_point(history, moth, *year, *soot);
        }
        *year = target_yr;
        *soot = soot_now;
    }
    Ok(())
}
