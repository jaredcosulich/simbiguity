//! Scene state and simulation driver for the interactive Epidemics demo.

use std::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_epidemics::{
    final_size, herd_immunity_threshold, EpidemicsError, NetworkEpidemic, NetworkEpidemicInput,
    NetworkEpidemicParams, PersonId, Sir, SirParams,
};

use crate::setup::{
    apply_scene_preset, build_network, compute_gillespie_ensemble, encode_status,
    pack_network_buffers, pick_initial_cases, strategy_from_code, validate_scene_params,
    ScenePresetConfig,
};
pub use crate::setup::{NetworkKind, SceneKind, ENSEMBLE_RUNS, ENSEMBLE_STRIDE};

/// Number of `f32` values per history sample (`[t, netS, netI, netR, odeS, odeI, odeR, cmpI]`).
pub const HISTORY_STRIDE: usize = 8;

/// Number of scalar `f64` readouts packed in `EpidemicScene::readouts`.
pub const READOUT_COUNT: usize = 24;

/// Self-contained epidemic scene state owned by one WASM handle.
pub struct EpidemicScene {
    scene: SceneKind,
    r0: f64,
    gamma: f64,
    primary: NetworkEpidemic,
    comparison: NetworkEpidemic,
    ode: Sir,
    /// Packed `[x, y, degree]` per node (`3 * N` floats).
    node_positions: Vec<f32>,
    /// Packed `[u, v]` per undirected edge (`2 * E` u32s).
    edges: Vec<u32>,
    /// Encoded per-node statuses for the primary village.
    statuses: Vec<u8>,
    /// Encoded per-node statuses for the comparison village.
    cmp_statuses: Vec<u8>,
    /// Time series history, `HISTORY_STRIDE` floats per point.
    history: Vec<f32>,
    /// Precomputed Gillespie stochastic ensemble (`ENSEMBLE_RUNS * ENSEMBLE_STRIDE` floats).
    ensemble: Vec<f32>,
    ensemble_fizzles: u32,
    ensemble_outbreaks: u32,
    /// Cached summary readouts (`READOUT_COUNT` f64s).
    readouts: [f64; READOUT_COUNT],
}

impl EpidemicScene {
    /// Builds a fresh scene with deterministic seeding and initial history sample.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        scene_code: u32,
        network_code: u32,
        r0: f64,
        vax_cov: f64,
        strategy_code: u32,
        dist_scale: f64,
        iso_rate: f64,
        seed: u32,
    ) -> Result<Self, EpidemicsError> {
        validate_scene_params(r0, vax_cov, dist_scale, iso_rate)?;

        let scene = SceneKind::from_code(scene_code);
        let network_kind = NetworkKind::from_code(network_code);
        let strategy = strategy_from_code(strategy_code);
        let n = if scene == SceneKind::Fizzle { 100 } else { 150 };
        let gamma = 0.20;
        let seed_u64 = u64::from(seed).max(1);

        let mut net_rng = Rng::with_stream(seed_u64, 1);
        let network = build_network(network_kind, n, &mut net_rng)?;
        let net_params = NetworkEpidemicParams::from_r0(r0, gamma, network.mean_degree().max(1.0))?;
        let initial_cases = pick_initial_cases(scene, &network);

        let mut primary = NetworkEpidemic::with_rng(
            network.clone(),
            net_params,
            &initial_cases,
            Rng::with_stream(seed_u64, 2),
        )?;
        let mut comparison = NetworkEpidemic::with_rng(
            network.clone(),
            net_params,
            &initial_cases,
            Rng::with_stream(seed_u64, 2),
        )?;
        let mut ode = Sir::new(
            SirParams::from_r0(r0, gamma, n as f64)?,
            initial_cases.len() as f64,
        )?;

        apply_scene_preset(
            &ScenePresetConfig {
                scene,
                strategy,
                vax_cov,
                dist_scale,
                iso_rate,
            },
            &mut primary,
            &mut comparison,
            &mut ode,
        );

        let (node_positions, edges) = pack_network_buffers(&network);
        let (ensemble, ensemble_fizzles, ensemble_outbreaks) =
            compute_gillespie_ensemble(r0 * dist_scale, gamma, n as u32, seed_u64);

        let mut built = Self {
            scene,
            r0,
            gamma,
            primary,
            comparison,
            ode,
            node_positions,
            edges,
            statuses: std::vec![0u8; n],
            cmp_statuses: std::vec![0u8; n],
            history: Vec::with_capacity(240 * HISTORY_STRIDE),
            ensemble,
            ensemble_fizzles,
            ensemble_outbreaks,
            readouts: [0.0; READOUT_COUNT],
        };
        built.sync_buffers();
        built.push_history();
        Ok(built)
    }

    /// Advances the scene by `steps` fixed increments of `dt` days.
    pub fn step(&mut self, dt: f64, steps: u32) -> Result<(), EpidemicsError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(EpidemicsError::InvalidTimeStep);
        }
        let capped = steps.min(600);
        for _ in 0..capped {
            self.primary.step(Seconds(dt));
            self.comparison.step(Seconds(dt));
            self.ode.step(Seconds(dt));
            self.push_history();
        }
        self.sync_buffers();
        Ok(())
    }

    /// Interactively vaccinates, infects, or toggles isolation on one person.
    pub fn toggle_person(&mut self, person_id: u32, action: u32) -> Result<(), EpidemicsError> {
        let id = PersonId::new(person_id);
        if id.index() >= self.primary.network().person_count() {
            return Err(EpidemicsError::InvalidPerson(person_id));
        }
        match action {
            0 => {
                self.primary
                    .apply(NetworkEpidemicInput::VaccinatePerson(id));
                if self.scene == SceneKind::Vaccination {
                    self.comparison
                        .apply(NetworkEpidemicInput::VaccinatePerson(id));
                }
            }
            1 => {
                self.primary.apply(NetworkEpidemicInput::InfectPerson(id));
                self.comparison
                    .apply(NetworkEpidemicInput::InfectPerson(id));
            }
            _ => {
                let next = !self.primary.is_isolated(id);
                self.primary
                    .apply(NetworkEpidemicInput::IsolatePerson(id, next));
            }
        }
        self.sync_buffers();
        Ok(())
    }

    fn push_history(&mut self) {
        if self.history.len() >= 1200 * HISTORY_STRIDE {
            return;
        }
        let ps = self.primary.state();
        let os = self.ode.state();
        let cs = self.comparison.state();
        let inv_n = 1.0 / f64::from(ps.total_population).max(1.0);
        self.history.push(ps.time as f32);
        self.history
            .push((f64::from(ps.susceptible) * inv_n) as f32);
        self.history.push((f64::from(ps.infected) * inv_n) as f32);
        self.history
            .push((f64::from(ps.recovered + ps.vaccinated) * inv_n) as f32);
        self.history.push((os.susceptible * inv_n) as f32);
        self.history.push((os.infected * inv_n) as f32);
        self.history.push((os.recovered * inv_n) as f32);
        self.history.push((f64::from(cs.infected) * inv_n) as f32);
    }

    fn sync_buffers(&mut self) {
        let ps = self.primary.state();
        for i in 0..ps.statuses.len() {
            self.statuses[i] = encode_status(ps.statuses[i], ps.isolated_flags[i]);
        }
        let cs = self.comparison.state();
        for i in 0..cs.statuses.len() {
            self.cmp_statuses[i] = encode_status(cs.statuses[i], cs.isolated_flags[i]);
        }

        let os = self.ode.state();
        let eff_r0 = self.r0 * ps.transmission_scale;
        let hit = herd_immunity_threshold(self.r0).unwrap_or(0.0);
        let z = final_size(eff_r0).unwrap_or(0.0);
        let n = f64::from(ps.total_population);
        let expected_s_peak = if eff_r0 > 1.0 { n / eff_r0 } else { n };
        let s_peak_ratio = if expected_s_peak > 0.0 {
            os.susceptible_at_peak / expected_s_peak
        } else {
            1.0
        };

        let net = self.primary.network();
        self.readouts = [
            ps.time,
            self.r0,
            hit,
            z,
            f64::from(ps.susceptible),
            f64::from(ps.infected),
            f64::from(ps.recovered),
            f64::from(ps.vaccinated),
            f64::from(ps.isolated),
            f64::from(ps.peak_infected),
            f64::from(ps.total_ever_infected),
            self.primary.effective_r(),
            net.mean_degree(),
            net.clustering_coefficient(),
            os.infected,
            os.peak_infected,
            s_peak_ratio,
            f64::from(cs.infected),
            f64::from(cs.peak_infected),
            f64::from(cs.total_ever_infected),
            f64::from(cs.vaccinated),
            f64::from(self.ensemble_fizzles),
            f64::from(self.ensemble_outbreaks),
            n,
        ];
    }

    /// Number of individuals in the contact graph.
    pub fn node_count(&self) -> u32 {
        self.statuses.len() as u32
    }

    /// Pointer to packed `[x, y, degree]` floats (`3 * node_count`).
    pub fn node_positions_ptr(&self) -> *const f32 {
        self.node_positions.as_ptr()
    }

    /// Number of undirected contact edges.
    pub fn edge_count(&self) -> u32 {
        (self.edges.len() / 2) as u32
    }

    /// Pointer to packed `[u, v]` u32 pairs (`2 * edge_count`).
    pub fn edges_ptr(&self) -> *const u32 {
        self.edges.as_ptr()
    }

    /// Pointer to encoded primary village statuses (`node_count` bytes).
    pub fn statuses_ptr(&self) -> *const u8 {
        self.statuses.as_ptr()
    }

    /// Pointer to encoded comparison village statuses (`node_count` bytes).
    pub fn cmp_statuses_ptr(&self) -> *const u8 {
        self.cmp_statuses.as_ptr()
    }

    /// Number of recorded history time points.
    pub fn history_len(&self) -> u32 {
        (self.history.len() / HISTORY_STRIDE) as u32
    }

    /// Pointer to packed time series (`history_len * 8` f32s).
    pub fn history_ptr(&self) -> *const f32 {
        self.history.as_ptr()
    }

    /// Pointer to precomputed Gillespie ensemble (`ENSEMBLE_RUNS * ENSEMBLE_STRIDE` f32s).
    pub fn ensemble_ptr(&self) -> *const f32 {
        self.ensemble.as_ptr()
    }

    /// Pointer to cached scalar readouts (`READOUT_COUNT` f64s).
    pub fn readouts_ptr(&self) -> *const f64 {
        self.readouts.as_ptr()
    }

    /// Recovery rate used by this scene (days^-1).
    pub fn gamma(&self) -> f64 {
        self.gamma
    }

    /// Computes a deterministic FNV-1a 64-bit fingerprint of this scene's state.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut fp = simbiguity_core::Fingerprint::new();
        let os = self.ode.state();
        fp.usize(self.statuses.len())
            .bytes(&self.statuses)
            .bytes(&self.cmp_statuses)
            .f64s(&self.readouts)
            .f64(os.time)
            .f64(os.susceptible)
            .f64(os.infected)
            .f64(os.recovered);
        fp.finish()
    }
}
