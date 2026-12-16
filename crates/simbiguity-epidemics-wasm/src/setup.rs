//! Scene configuration decoding, preset wiring, buffer packing, and Gillespie
//! ensemble precomputation for `simbiguity-epidemics-wasm`.

use std::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_epidemics::{
    ContactNetwork, EpidemicsError, GillespieSir, GillespieSirParams, HealthStatus,
    NetworkEpidemic, NetworkEpidemicInput, PersonId, Sir, SirInput, VaccinationStrategy,
};

/// Number of stochastic Gillespie trajectories in the fizzle ensemble.
pub const ENSEMBLE_RUNS: usize = 12;

/// Number of time points sampled along each Gillespie ensemble trajectory.
pub const ENSEMBLE_STRIDE: usize = 80;

/// Scene preset selected by the demo tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Well-mixed village contact network compared with the exact SIR ODE curve.
    WellMixed = 0,
    /// Small town near R0 = 1.25 showing stochastic Gillespie fade-outs vs outbreaks.
    Fizzle = 1,
    /// Side-by-side Barabási–Albert hubs: random vs targeted (or ring) vaccination.
    Vaccination = 2,
    /// Curve flattening via distancing and case isolation compared against baseline.
    Distancing = 3,
}

impl SceneKind {
    /// Decodes a numeric scene code from JS.
    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Fizzle,
            2 => Self::Vaccination,
            3 => Self::Distancing,
            _ => Self::WellMixed,
        }
    }
}

/// Contact network topology selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkKind {
    /// Erdős–Rényi well-mixed random contact graph.
    ErdosRenyi = 0,
    /// Barabási–Albert scale-free network with hubs.
    ScaleFree = 1,
    /// Watts–Strogatz small-world ring with shortcuts.
    SmallWorld = 2,
}

impl NetworkKind {
    /// Decodes a numeric network topology code from JS.
    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::ScaleFree,
            2 => Self::SmallWorld,
            _ => Self::ErdosRenyi,
        }
    }
}

pub(crate) fn strategy_from_code(code: u32) -> VaccinationStrategy {
    match code {
        0 => VaccinationStrategy::Random,
        2 => VaccinationStrategy::Ring,
        _ => VaccinationStrategy::TargetedByDegree,
    }
}

pub(crate) fn encode_status(status: HealthStatus, isolated: bool) -> u8 {
    let base = match status {
        HealthStatus::Susceptible => 0u8,
        HealthStatus::Exposed => 1u8,
        HealthStatus::Infected => 2u8,
        HealthStatus::Recovered => 3u8,
        HealthStatus::Vaccinated => 4u8,
    };
    if isolated {
        base | 0x80
    } else {
        base
    }
}

pub(crate) fn validate_scene_params(
    r0: f64,
    vax_cov: f64,
    dist_scale: f64,
    iso_rate: f64,
) -> Result<(), EpidemicsError> {
    if !r0.is_finite() || !(0.0..=12.0).contains(&r0) {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if !vax_cov.is_finite() || !(0.0..=0.95).contains(&vax_cov) {
        return Err(EpidemicsError::InvalidParameter("vax_cov"));
    }
    if !dist_scale.is_finite() || !(0.05..=1.0).contains(&dist_scale) {
        return Err(EpidemicsError::InvalidParameter("dist_scale"));
    }
    if !iso_rate.is_finite() || !(0.0..=1.0).contains(&iso_rate) {
        return Err(EpidemicsError::InvalidParameter("iso_rate"));
    }
    Ok(())
}

pub(crate) fn build_network(
    kind: NetworkKind,
    n: usize,
    rng: &mut Rng,
) -> Result<ContactNetwork, EpidemicsError> {
    match kind {
        NetworkKind::ErdosRenyi => ContactNetwork::erdos_renyi(n, 14.0, rng),
        NetworkKind::ScaleFree => ContactNetwork::barabasi_albert(n, 2, rng),
        NetworkKind::SmallWorld => ContactNetwork::watts_strogatz(n, 8, 0.24, rng),
    }
}

pub(crate) fn pick_initial_cases(scene: SceneKind, network: &ContactNetwork) -> Vec<PersonId> {
    let n = network.person_count();
    match scene {
        SceneKind::Fizzle => std::vec![PersonId::new((n / 3) as u32)],
        SceneKind::Vaccination => {
            let mut by_deg: Vec<(usize, PersonId)> = (0..n)
                .map(|i| {
                    let id = PersonId::new(i as u32);
                    (network.degree(id), id)
                })
                .collect();
            by_deg.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let start = (n / 3).min(n.saturating_sub(3));
            by_deg[start..(start + 3).min(n)]
                .iter()
                .map(|&(_, id)| id)
                .collect()
        }
        _ => std::vec![
            PersonId::new(0),
            PersonId::new((n / 5) as u32),
            PersonId::new(((2 * n) / 5) as u32),
            PersonId::new(((3 * n) / 5) as u32),
            PersonId::new(((4 * n) / 5) as u32),
        ],
    }
}

pub(crate) struct ScenePresetConfig {
    pub(crate) scene: SceneKind,
    pub(crate) strategy: VaccinationStrategy,
    pub(crate) vax_cov: f64,
    pub(crate) dist_scale: f64,
    pub(crate) iso_rate: f64,
}

pub(crate) fn apply_scene_preset(
    cfg: &ScenePresetConfig,
    primary: &mut NetworkEpidemic,
    comparison: &mut NetworkEpidemic,
    ode: &mut Sir,
) {
    match cfg.scene {
        SceneKind::WellMixed => {
            if cfg.vax_cov > 0.0 {
                primary.apply(NetworkEpidemicInput::Vaccinate {
                    strategy: cfg.strategy,
                    coverage: cfg.vax_cov,
                });
                ode.apply(SirInput::VaccinateFraction(cfg.vax_cov));
            }
            primary.apply(NetworkEpidemicInput::SetDistancing(cfg.dist_scale));
            primary.apply(NetworkEpidemicInput::SetIsolationRate(cfg.iso_rate));
            ode.apply(SirInput::SetTransmissionScale(cfg.dist_scale));
        }
        SceneKind::Fizzle => {
            primary.apply(NetworkEpidemicInput::SetDistancing(cfg.dist_scale));
            ode.apply(SirInput::SetTransmissionScale(cfg.dist_scale));
        }
        SceneKind::Vaccination => {
            primary.apply(NetworkEpidemicInput::Vaccinate {
                strategy: VaccinationStrategy::Random,
                coverage: cfg.vax_cov,
            });
            let cmp_strat = if cfg.strategy == VaccinationStrategy::Random {
                VaccinationStrategy::TargetedByDegree
            } else {
                cfg.strategy
            };
            comparison.apply(NetworkEpidemicInput::Vaccinate {
                strategy: cmp_strat,
                coverage: cfg.vax_cov,
            });
            ode.apply(SirInput::VaccinateFraction(cfg.vax_cov));
        }
        SceneKind::Distancing => {
            primary.apply(NetworkEpidemicInput::SetDistancing(cfg.dist_scale));
            primary.apply(NetworkEpidemicInput::SetIsolationRate(cfg.iso_rate));
            ode.apply(SirInput::SetTransmissionScale(cfg.dist_scale));
        }
    }
}

pub(crate) fn pack_network_buffers(network: &ContactNetwork) -> (Vec<f32>, Vec<u32>) {
    let n = network.person_count();
    let mut node_positions = Vec::with_capacity(n * 3);
    for (i, pos) in network.positions().iter().enumerate() {
        let deg = network.degree(PersonId::new(i as u32)) as f32;
        node_positions.push(pos.x as f32);
        node_positions.push(pos.y as f32);
        node_positions.push(deg);
    }
    let raw_edges = network.edges();
    let mut edges = Vec::with_capacity(raw_edges.len() * 2);
    for (u, v) in raw_edges {
        edges.push(u.as_u32());
        edges.push(v.as_u32());
    }
    (node_positions, edges)
}

pub(crate) fn compute_gillespie_ensemble(
    r0: f64,
    gamma: f64,
    n: u32,
    base_seed: u64,
) -> (Vec<f32>, u32, u32) {
    let mut out = Vec::with_capacity(ENSEMBLE_RUNS * ENSEMBLE_STRIDE);
    let mut fizzles = 0u32;
    let mut outbreaks = 0u32;
    let Ok(params) = GillespieSirParams::from_r0(r0, gamma, n) else {
        return (std::vec![0.0; ENSEMBLE_RUNS * ENSEMBLE_STRIDE], 0, 0);
    };
    let dt = 0.75;
    let inv_n = 1.0 / f64::from(n).max(1.0);
    for run in 0..ENSEMBLE_RUNS {
        let seed = base_seed.wrapping_mul(31).wrapping_add(run as u64 + 17);
        let Ok(mut sim) = GillespieSir::new(params, 1, seed) else {
            out.resize(out.len() + ENSEMBLE_STRIDE, 0.0);
            continue;
        };
        for _ in 0..ENSEMBLE_STRIDE {
            let st = sim.state();
            out.push((f64::from(st.infected) * inv_n) as f32);
            sim.step(Seconds(dt));
        }
        let final_r = sim.state().recovered + sim.state().infected;
        if f64::from(final_r) * inv_n < 0.12 {
            fizzles += 1;
        } else {
            outbreaks += 1;
        }
    }
    (out, fizzles, outbreaks)
}
