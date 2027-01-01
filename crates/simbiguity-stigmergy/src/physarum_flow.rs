//! Tero, Kobayashi & Nakagaki (2007) mathematical *Physarum* tube-adaptation
//! flow model for exact shortest-path maze solving.
//!
//! Each tube `(u, v)` has a fixed physical length `L_ij` and an adaptive
//! conductivity `D_ij`. At every step:
//! 1. Kirchhoff's law with Poiseuille conductance `D_ij / L_ij` is assembled
//!    into a [`simbiguity_math::SparseMatrix`] and solved for nodal pressures
//!    `p` with [`simbiguity_math::SparseLu`].
//! 2. Edge fluxes follow `Q_ij = (D_ij / L_ij) · (p_i − p_j)`.
//! 3. Conductivities adapt via `dD_ij/dt = |Q_ij|^μ − γ · D_ij` (integrated
//!    semi-implicitly so `D_ij` stays strictly positive).
//!
//! For `μ = 1`, the fixed point is provably the unique shortest path between
//! source and sink (Tero et al. 2007; Bonifaci et al. 2012): dead ends and
//! longer detours collapse to zero conductivity while the shortest path carries
//! the entire flux `I_0`.

mod maze;
mod types;

use alloc::boxed::Box;
use alloc::vec::Vec;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{float, SymbolicLu};

use crate::error::StigmergyError;

use types::FlowScratch;
pub use types::{
    TubeEdge, TubeEdgeId, TubeNetworkInput, TubeNetworkSnapshot, TubeNetworkState, TubeNode,
    TubeNodeId,
};

/// Smallest conductivity floor keeping the Kirchhoff matrix strictly
/// non-singular as pruned tubes collapse to zero.
const CONDUCTIVITY_FLOOR: f64 = 1e-11;

/// Adaptive *Physarum* Poiseuille tube network (Tero et al. 2007).
#[derive(Debug, Clone, PartialEq)]
pub struct TubeNetwork {
    pub(super) nodes: Vec<TubeNode>,
    pub(super) edges: Vec<TubeEdge>,
    pub(super) source: TubeNodeId,
    pub(super) sink: TubeNodeId,
    flux_in: f64,
    mu: f64,
    gamma: f64,
    symbolic: Option<SymbolicLu>,
    scratch: Box<FlowScratch>,
    pub(super) state: TubeNetworkState,
}

impl TubeNetwork {
    /// Creates an empty tube network with `source = TubeNodeId(0)`,
    /// `sink = TubeNodeId(0)`, unit input flux `I_0 = 1.0`, linear
    /// shortest-path feedback `mu = 1.0`, and decay `gamma = 1.0`.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            source: TubeNodeId(0),
            sink: TubeNodeId(0),
            flux_in: 1.0,
            mu: 1.0,
            gamma: 1.0,
            symbolic: None,
            scratch: Box::new(FlowScratch::new()),
            state: TubeNetworkState {
                steps: 0,
                time: 0.0,
                source: TubeNodeId(0),
                sink: TubeNodeId(0),
                active_length: 0.0,
                active_edges: 0,
                max_conductivity: 0.0,
                shortest_path_length: None,
            },
        }
    }

    /// Adds a node at `(x, z)` and returns its [`TubeNodeId`].
    pub fn add_node(&mut self, x: f64, z: f64) -> Result<TubeNodeId, StigmergyError> {
        if !x.is_finite() || !z.is_finite() {
            return Err(StigmergyError::InvalidParameter {
                name: "node_pos",
                value: if x.is_finite() { z } else { x },
            });
        }
        let id = TubeNodeId(self.nodes.len());
        self.nodes.push(TubeNode {
            x,
            z,
            pressure: 0.0,
        });
        self.scratch.diag.push(0.0);
        self.scratch.rhs.push(0.0);
        self.scratch.pressures.push(0.0);
        self.symbolic = None;
        Ok(id)
    }

    /// Adds an undirected tube between nodes `u` and `v` with explicit length
    /// `length > 0` and initial conductivity `initial_conductivity > 0`,
    /// returning its [`TubeEdgeId`].
    pub fn add_edge(
        &mut self,
        u: TubeNodeId,
        v: TubeNodeId,
        length: f64,
        initial_conductivity: f64,
    ) -> Result<TubeEdgeId, StigmergyError> {
        let count = self.nodes.len();
        if u.index() >= count || v.index() >= count || u == v {
            return Err(StigmergyError::InvalidEdge {
                u: u.index(),
                v: v.index(),
            });
        }
        if !(length.is_finite() && length > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "length",
                value: length,
            });
        }
        if !(initial_conductivity.is_finite() && initial_conductivity > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "initial_conductivity",
                value: initial_conductivity,
            });
        }
        let id = TubeEdgeId(self.edges.len());
        self.edges.push(TubeEdge {
            u,
            v,
            length,
            conductivity: initial_conductivity,
            flux: 0.0,
        });
        self.symbolic = None;
        self.state.shortest_path_length = None;
        self.refresh_summary();
        Ok(id)
    }

    /// Adds an undirected tube whose length is the Euclidean distance between
    /// nodes `u` and `v`, returning its [`TubeEdgeId`].
    pub fn add_euclidean_edge(
        &mut self,
        u: TubeNodeId,
        v: TubeNodeId,
    ) -> Result<TubeEdgeId, StigmergyError> {
        let count = self.nodes.len();
        if u.index() >= count || v.index() >= count || u == v {
            return Err(StigmergyError::InvalidEdge {
                u: u.index(),
                v: v.index(),
            });
        }
        let dx = self.nodes[v.index()].x - self.nodes[u.index()].x;
        let dz = self.nodes[v.index()].z - self.nodes[u.index()].z;
        let len = float::sqrt(dx * dx + dz * dz);
        self.add_edge(u, v, len, 1.0)
    }

    /// Sets the food source and sink nodes.
    pub fn set_source_sink(
        &mut self,
        source: TubeNodeId,
        sink: TubeNodeId,
    ) -> Result<(), StigmergyError> {
        let count = self.nodes.len();
        if source.index() >= count {
            return Err(StigmergyError::InvalidNode {
                index: source.index(),
                count,
            });
        }
        if sink.index() >= count {
            return Err(StigmergyError::InvalidNode {
                index: sink.index(),
                count,
            });
        }
        if source == sink {
            return Err(StigmergyError::InvalidSourceSink);
        }
        self.source = source;
        self.sink = sink;
        self.state.source = source;
        self.state.sink = sink;
        self.symbolic = None;
        self.state.shortest_path_length = self.dijkstra_shortest_path_length();
        Ok(())
    }

    /// Sets the feedback exponent `mu > 0` (`1.0` for exact shortest paths).
    pub fn with_mu(mut self, mu: f64) -> Result<Self, StigmergyError> {
        if !(mu.is_finite() && mu > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "mu",
                value: mu,
            });
        }
        self.mu = mu;
        Ok(self)
    }

    /// Sets the decay constant `gamma > 0`.
    pub fn with_gamma(mut self, gamma: f64) -> Result<Self, StigmergyError> {
        if !(gamma.is_finite() && gamma > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "gamma",
                value: gamma,
            });
        }
        self.gamma = gamma;
        Ok(self)
    }

    /// All nodes in the tube network.
    pub fn nodes(&self) -> &[TubeNode] {
        &self.nodes
    }

    /// All adaptive tube edges in the network.
    pub fn edges(&self) -> &[TubeEdge] {
        &self.edges
    }

    /// Source node identifier.
    pub fn source(&self) -> TubeNodeId {
        self.source
    }

    /// Sink node identifier.
    pub fn sink(&self) -> TubeNodeId {
        self.sink
    }

    /// Feedback exponent `mu`.
    pub fn mu(&self) -> f64 {
        self.mu
    }

    /// Decay rate `gamma`.
    pub fn gamma(&self) -> f64 {
        self.gamma
    }

    /// Total physical length of every tube whose conductivity is at least
    /// `threshold_fraction * max_conductivity`.
    pub fn active_tube_length(&self, threshold_fraction: f64) -> f64 {
        let max_d = self.max_conductivity();
        if max_d <= 0.0 {
            return 0.0;
        }
        let cutoff = max_d * threshold_fraction;
        let mut sum = 0.0;
        for e in &self.edges {
            if e.conductivity >= cutoff {
                sum += e.length;
            }
        }
        sum
    }

    /// Assembles the Kirchhoff conductance matrix and right-hand side into
    /// reusable scratch storage without allocating.
    fn assemble_kirchhoff_matrix(&mut self, n: usize) {
        self.scratch.ensure_nodes(n);
        self.scratch.diag.fill(0.0);
        self.scratch.rhs.fill(0.0);
        self.scratch.mat.reset(n, n);

        let sink = self.sink.index();
        for e in &self.edges {
            let (eu, ev) = (e.u.index(), e.v.index());
            let g = e.conductivity.max(CONDUCTIVITY_FLOOR) / e.length;
            if eu != sink {
                self.scratch.diag[eu] += g;
                if ev != sink {
                    self.scratch.mat.add(eu, ev, -g);
                }
            }
            if ev != sink {
                self.scratch.diag[ev] += g;
                if eu != sink {
                    self.scratch.mat.add(ev, eu, -g);
                }
            }
        }
        for (i, &d) in self.scratch.diag.iter().enumerate() {
            if i == sink {
                self.scratch.mat.add(i, i, 1.0);
            } else {
                self.scratch.mat.add(i, i, d.max(CONDUCTIVITY_FLOOR));
            }
        }
        self.scratch.rhs[self.source.index()] = self.flux_in;
    }

    /// Updates edge fluxes and adapts tube conductivities semi-implicitly from
    /// the solved pressures in `self.scratch.pressures`.
    fn adapt_conductivities(&mut self, dt: f64) {
        for (node, &p) in self.nodes.iter_mut().zip(self.scratch.pressures.iter()) {
            node.pressure = p;
        }
        let denom = 1.0 + dt * self.gamma;
        for e in &mut self.edges {
            let g = e.conductivity.max(CONDUCTIVITY_FLOOR) / e.length;
            let q = g * (self.scratch.pressures[e.u.index()] - self.scratch.pressures[e.v.index()]);
            e.flux = q;
            let aq = float::abs(q);
            let feedback = if (self.mu - 1.0).abs() <= 1e-12 {
                aq
            } else {
                float::powf(aq, self.mu)
            };
            let next_d = (e.conductivity + dt * feedback) / denom;
            e.conductivity = next_d.max(CONDUCTIVITY_FLOOR);
        }
    }

    /// Solves one Kirchhoff flow + Tero conductance-adaptation step of size `dt`.
    pub fn step_flow(&mut self, dt: f64) -> Result<(), StigmergyError> {
        let n = self.nodes.len();
        if n < 2 || self.source.index() >= n || self.sink.index() >= n || self.source == self.sink {
            return Err(StigmergyError::InvalidSourceSink);
        }
        if !(dt.is_finite() && dt > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "dt",
                value: dt,
            });
        }

        self.assemble_kirchhoff_matrix(n);

        if self.symbolic.as_ref().map_or(true, |s| s.n != n) {
            self.symbolic = Some(SymbolicLu::new(&self.scratch.mat));
        }
        let Some(sym) = self.symbolic.as_ref() else {
            return Err(StigmergyError::SingularNetwork);
        };

        let scratch = &mut *self.scratch;
        scratch
            .lu
            .factor_into(sym, &scratch.mat, &mut scratch.lu_scratch)
            .map_err(|_| StigmergyError::SingularNetwork)?;
        scratch
            .lu
            .solve_into(
                &scratch.rhs,
                &mut scratch.pressures,
                &mut scratch.lu_scratch,
            )
            .map_err(|_| StigmergyError::SingularNetwork)?;

        self.adapt_conductivities(dt);

        self.state.steps = self.state.steps.saturating_add(1);
        self.state.time += dt;
        self.refresh_summary();
        Ok(())
    }

    pub(super) fn max_conductivity(&self) -> f64 {
        let mut best = 0.0;
        for e in &self.edges {
            if e.conductivity > best {
                best = e.conductivity;
            }
        }
        best
    }

    pub(super) fn refresh_summary(&mut self) {
        let max_d = self.max_conductivity();
        let cutoff = max_d * 0.05;
        let mut active_len = 0.0;
        let mut active_cnt = 0usize;
        for e in &self.edges {
            if max_d > 0.0 && e.conductivity >= cutoff {
                active_len += e.length;
                active_cnt += 1;
            }
        }
        self.state.max_conductivity = max_d;
        self.state.active_length = active_len;
        self.state.active_edges = active_cnt;
        self.state.source = self.source;
        self.state.sink = self.sink;
        if self.state.shortest_path_length.is_none() {
            self.state.shortest_path_length = self.dijkstra_shortest_path_length();
        }
    }
}

impl Default for TubeNetwork {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulation for TubeNetwork {
    type State = TubeNetworkState;
    type Input = TubeNetworkInput;

    fn step(&mut self, dt: Seconds) {
        let secs = dt.get();
        if secs.is_finite() && secs > 0.0 {
            let _ = self.step_flow(secs);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            TubeNetworkInput::SetSourceSink { source, sink } => {
                let _ = self.set_source_sink(source, sink);
            }
            TubeNetworkInput::SetMu(mu) => {
                if mu.is_finite() && mu > 0.0 {
                    self.mu = mu;
                }
            }
            TubeNetworkInput::SetGamma(gamma) => {
                if gamma.is_finite() && gamma > 0.0 {
                    self.gamma = gamma;
                }
            }
            TubeNetworkInput::ResetConductivities(val) => {
                if val.is_finite() && val > 0.0 {
                    for e in &mut self.edges {
                        e.conductivity = val;
                        e.flux = 0.0;
                    }
                    self.state.steps = 0;
                    self.state.time = 0.0;
                    self.refresh_summary();
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for TubeNetwork {
    type Snapshot = TubeNetworkSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        TubeNetworkSnapshot {
            network: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.network.clone();
    }
}
