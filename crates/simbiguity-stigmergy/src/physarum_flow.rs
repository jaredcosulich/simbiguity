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

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{float, SparseLu, SparseMatrix, SymbolicLu};

use crate::error::StigmergyError;

/// Smallest conductivity floor keeping the Kirchhoff matrix strictly
/// non-singular as pruned tubes collapse to zero.
const CONDUCTIVITY_FLOOR: f64 = 1e-11;

/// One junction node in a [`TubeNetwork`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TubeNode {
    /// World `x` coordinate in metres.
    pub x: f64,
    /// World `z` coordinate in metres.
    pub z: f64,
    /// Most recently solved hydraulic pressure at this node.
    pub pressure: f64,
}

/// One adaptive protoplasmic tube connecting two nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TubeEdge {
    /// First endpoint node index.
    pub u: usize,
    /// Second endpoint node index.
    pub v: usize,
    /// Physical length `L_ij` of the tube in metres.
    pub length: f64,
    /// Current adaptive conductivity `D_ij`.
    pub conductivity: f64,
    /// Signed flux `Q_ij` from `u` to `v` computed on the last step.
    pub flux: f64,
}

/// Observable summary state returned by [`Simulation::state`] for [`TubeNetwork`].
#[derive(Debug, Clone, PartialEq)]
pub struct TubeNetworkState {
    /// Steps executed.
    pub steps: u64,
    /// Elapsed simulated time in seconds.
    pub time: f64,
    /// Source node index.
    pub source: usize,
    /// Sink node index.
    pub sink: usize,
    /// Total length of tubes whose conductivity exceeds 5% of peak conductivity.
    pub active_length: f64,
    /// Number of tubes currently carrying > 5% of peak conductivity.
    pub active_edges: usize,
    /// Peak conductivity across all edges.
    pub max_conductivity: f64,
    /// Exact Dijkstra shortest-path length from `source` to `sink` (`None` if
    /// disconnected).
    pub shortest_path_length: Option<f64>,
}

/// Inputs applied to a [`TubeNetwork`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum TubeNetworkInput {
    /// Changes the source and sink node indices.
    SetSourceSink {
        /// New source node index.
        source: usize,
        /// New sink node index.
        sink: usize,
    },
    /// Sets the feedback exponent `mu` (`1.0` for exact shortest paths; `> 1.0`
    /// for steeper winner-take-all pruning; `< 1.0` for fault-tolerant loops).
    SetMu(f64),
    /// Sets the conductivity decay rate `gamma > 0`.
    SetGamma(f64),
    /// Resets all tube conductivities back to `value` (typically `1.0`).
    ResetConductivities(f64),
}

/// Complete bit-exact saved state of a [`TubeNetwork`].
#[derive(Debug, Clone, PartialEq)]
pub struct TubeNetworkSnapshot {
    network: TubeNetwork,
}

/// Adaptive *Physarum* Poiseuille tube network (Tero et al. 2007).
#[derive(Debug, Clone, PartialEq)]
pub struct TubeNetwork {
    pub(super) nodes: Vec<TubeNode>,
    pub(super) edges: Vec<TubeEdge>,
    pub(super) source: usize,
    pub(super) sink: usize,
    flux_in: f64,
    mu: f64,
    gamma: f64,
    symbolic: Option<SymbolicLu>,
    pub(super) state: TubeNetworkState,
}

impl TubeNetwork {
    /// Creates an empty tube network with `source = 0`, `sink = 0`, unit input
    /// flux `I_0 = 1.0`, linear shortest-path feedback `mu = 1.0`, and decay
    /// `gamma = 1.0`.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            source: 0,
            sink: 0,
            flux_in: 1.0,
            mu: 1.0,
            gamma: 1.0,
            symbolic: None,
            state: TubeNetworkState {
                steps: 0,
                time: 0.0,
                source: 0,
                sink: 0,
                active_length: 0.0,
                active_edges: 0,
                max_conductivity: 0.0,
                shortest_path_length: None,
            },
        }
    }

    /// Adds a node at `(x, z)` and returns its index.
    pub fn add_node(&mut self, x: f64, z: f64) -> Result<usize, StigmergyError> {
        if !x.is_finite() || !z.is_finite() {
            return Err(StigmergyError::InvalidParameter {
                name: "node_pos",
                value: if x.is_finite() { z } else { x },
            });
        }
        let id = self.nodes.len();
        self.nodes.push(TubeNode {
            x,
            z,
            pressure: 0.0,
        });
        self.symbolic = None;
        Ok(id)
    }

    /// Adds an undirected tube between nodes `u` and `v` with explicit length
    /// `length > 0` and initial conductivity `initial_conductivity > 0`.
    pub fn add_edge(
        &mut self,
        u: usize,
        v: usize,
        length: f64,
        initial_conductivity: f64,
    ) -> Result<usize, StigmergyError> {
        let count = self.nodes.len();
        if u >= count || v >= count || u == v {
            return Err(StigmergyError::InvalidEdge { u, v });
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
        let idx = self.edges.len();
        self.edges.push(TubeEdge {
            u,
            v,
            length,
            conductivity: initial_conductivity,
            flux: 0.0,
        });
        self.symbolic = None;
        self.refresh_summary();
        Ok(idx)
    }

    /// Adds an undirected tube whose length is the Euclidean distance between
    /// nodes `u` and `v`.
    pub fn add_euclidean_edge(&mut self, u: usize, v: usize) -> Result<usize, StigmergyError> {
        let count = self.nodes.len();
        if u >= count || v >= count || u == v {
            return Err(StigmergyError::InvalidEdge { u, v });
        }
        let dx = self.nodes[v].x - self.nodes[u].x;
        let dz = self.nodes[v].z - self.nodes[u].z;
        let len = float::sqrt(dx * dx + dz * dz);
        self.add_edge(u, v, len, 1.0)
    }

    /// Sets the food source and sink node indices.
    pub fn set_source_sink(&mut self, source: usize, sink: usize) -> Result<(), StigmergyError> {
        let count = self.nodes.len();
        if source >= count {
            return Err(StigmergyError::InvalidNode {
                index: source,
                count,
            });
        }
        if sink >= count {
            return Err(StigmergyError::InvalidNode { index: sink, count });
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

    /// Source node index.
    pub fn source(&self) -> usize {
        self.source
    }

    /// Sink node index.
    pub fn sink(&self) -> usize {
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

    /// Solves one Kirchhoff flow + Tero conductance-adaptation step of size `dt`.
    pub fn step_flow(&mut self, dt: f64) -> Result<(), StigmergyError> {
        let n = self.nodes.len();
        if n < 2 || self.source >= n || self.sink >= n || self.source == self.sink {
            return Err(StigmergyError::InvalidSourceSink);
        }
        if !(dt.is_finite() && dt > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "dt",
                value: dt,
            });
        }

        let mut mat = SparseMatrix::new(n, n);
        let mut diag = vec![0.0; n];

        for e in &self.edges {
            let g = e.conductivity.max(CONDUCTIVITY_FLOOR) / e.length;
            if e.u != self.sink {
                diag[e.u] += g;
                if e.v != self.sink {
                    mat.add(e.u, e.v, -g);
                }
            }
            if e.v != self.sink {
                diag[e.v] += g;
                if e.u != self.sink {
                    mat.add(e.v, e.u, -g);
                }
            }
        }
        for (i, &d) in diag.iter().enumerate() {
            if i == self.sink {
                mat.add(i, i, 1.0);
            } else {
                mat.add(i, i, d.max(CONDUCTIVITY_FLOOR));
            }
        }

        let sym = match &self.symbolic {
            Some(s) if s.n == n => s.clone(),
            _ => {
                let s = SymbolicLu::new(&mat);
                self.symbolic = Some(s.clone());
                s
            }
        };

        let lu = SparseLu::factor(&sym, &mat).map_err(|_| StigmergyError::SingularNetwork)?;
        let mut rhs = vec![0.0; n];
        rhs[self.source] = self.flux_in;
        let pressures = lu
            .solve(&rhs)
            .map_err(|_| StigmergyError::SingularNetwork)?;

        for (node, &p) in self.nodes.iter_mut().zip(pressures.iter()) {
            node.pressure = p;
        }

        let denom = 1.0 + dt * self.gamma;
        for e in &mut self.edges {
            let g = e.conductivity.max(CONDUCTIVITY_FLOOR) / e.length;
            let q = g * (pressures[e.u] - pressures[e.v]);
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
        self.state.shortest_path_length = self.dijkstra_shortest_path_length();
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
