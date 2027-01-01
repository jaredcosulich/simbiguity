//! Data types and reusable solver scratch buffers for [`super::TubeNetwork`].

use alloc::vec::Vec;
use simbiguity_math::{SparseLu, SparseLuScratch, SparseMatrix};

use super::TubeNetwork;

/// Newtype identifier for a junction node in a [`TubeNetwork`], returned by
/// [`TubeNetwork::add_node`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TubeNodeId(pub usize);

impl TubeNodeId {
    /// The zero-based index into [`TubeNetwork::nodes`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Newtype identifier for a protoplasmic tube edge in a [`TubeNetwork`],
/// returned by [`TubeNetwork::add_edge`] and [`TubeNetwork::add_euclidean_edge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TubeEdgeId(pub usize);

impl TubeEdgeId {
    /// The zero-based index into [`TubeNetwork::edges`].
    pub const fn index(self) -> usize {
        self.0
    }
}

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
    /// First endpoint node identifier.
    pub u: TubeNodeId,
    /// Second endpoint node identifier.
    pub v: TubeNodeId,
    /// Physical length `L_ij` of the tube in metres.
    pub length: f64,
    /// Current adaptive conductivity `D_ij`.
    pub conductivity: f64,
    /// Signed flux `Q_ij` from `u` to `v` computed on the last step.
    pub flux: f64,
}

/// Observable summary state returned by [`simbiguity_core::Simulation::state`]
/// for [`TubeNetwork`].
#[derive(Debug, Clone, PartialEq)]
pub struct TubeNetworkState {
    /// Steps executed.
    pub steps: u64,
    /// Elapsed simulated time in seconds.
    pub time: f64,
    /// Source node identifier.
    pub source: TubeNodeId,
    /// Sink node identifier.
    pub sink: TubeNodeId,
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

/// Inputs applied to a [`TubeNetwork`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum TubeNetworkInput {
    /// Changes the source and sink nodes.
    SetSourceSink {
        /// New source node identifier.
        source: TubeNodeId,
        /// New sink node identifier.
        sink: TubeNodeId,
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
    pub(super) network: TubeNetwork,
}

/// Reusable Kirchhoff sparse-solve workspace so warmed-up steps allocate nothing.
#[derive(Debug, Clone)]
pub(super) struct FlowScratch {
    pub(super) diag: Vec<f64>,
    pub(super) rhs: Vec<f64>,
    pub(super) pressures: Vec<f64>,
    pub(super) mat: SparseMatrix,
    pub(super) lu: SparseLu,
    pub(super) lu_scratch: SparseLuScratch,
}

impl FlowScratch {
    pub(super) fn new() -> Self {
        Self {
            diag: Vec::new(),
            rhs: Vec::new(),
            pressures: Vec::new(),
            mat: SparseMatrix::new(0, 0),
            lu: SparseLu::empty(0),
            lu_scratch: SparseLuScratch::new(0),
        }
    }

    pub(super) fn ensure_nodes(&mut self, n: usize) {
        if self.diag.len() != n {
            self.diag.resize(n, 0.0);
        }
        if self.rhs.len() != n {
            self.rhs.resize(n, 0.0);
        }
        if self.pressures.len() != n {
            self.pressures.resize(n, 0.0);
        }
        if self.lu.n != n {
            let factor_cap = (n.saturating_mul(n) / 2).min(n.saturating_mul(64));
            self.lu = SparseLu::with_capacity(n, factor_cap);
            self.lu_scratch = SparseLuScratch::new(n);
        }
    }
}

impl PartialEq for FlowScratch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `TubeNodeId` and `TubeEdgeId` preserve their zero-based indices and
    /// ordering semantics.
    #[test]
    fn tube_node_and_edge_ids_preserve_indices() {
        assert_eq!(TubeNodeId(0).index(), 0);
        assert_eq!(TubeNodeId(4).index(), 4);
        assert_eq!(TubeEdgeId(2).index(), 2);
        assert!(TubeNodeId(0) < TubeNodeId(1));
        assert!(TubeEdgeId(1) < TubeEdgeId(2));
    }
}
