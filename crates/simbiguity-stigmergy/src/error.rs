//! Error type for `simbiguity-stigmergy`.

use core::fmt;

/// Every error returned by fallible constructors and operations in
/// `simbiguity-stigmergy`.
#[derive(Debug, Clone, PartialEq)]
pub enum StigmergyError {
    /// Grid dimensions or channel count are invalid (must be at least `2 × 2`
    /// with at least one channel).
    InvalidGrid {
        /// Requested grid width in cells.
        width: usize,
        /// Requested grid height in cells.
        height: usize,
        /// Requested number of pheromone channels.
        channels: usize,
    },
    /// A numeric parameter is non-finite or outside its physically valid range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A channel index is out of range for the trail field.
    InvalidChannel {
        /// Requested channel index.
        channel: usize,
        /// Number of channels available.
        count: usize,
    },
    /// A node index is out of range for a [`crate::TubeNetwork`].
    InvalidNode {
        /// Requested node index.
        index: usize,
        /// Number of nodes in the graph.
        count: usize,
    },
    /// An edge connects a node to itself or references an out-of-range node.
    InvalidEdge {
        /// First endpoint node index.
        u: usize,
        /// Second endpoint node index.
        v: usize,
    },
    /// Source and sink nodes coincide or are not set on a tube network.
    InvalidSourceSink,
    /// The Kirchhoff conductance linear system is singular (disconnected graph
    /// or zero conductance across a cut).
    SingularNetwork,
    /// A colony or slime-mould swarm was requested with zero agents.
    NoAgents,
}

impl fmt::Display for StigmergyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            StigmergyError::InvalidGrid {
                width,
                height,
                channels,
            } => write!(
                f,
                "invalid trail grid {width}x{height} with {channels} channel(s): need width >= 2, height >= 2, channels >= 1"
            ),
            StigmergyError::InvalidParameter { name, value } => {
                write!(f, "invalid parameter `{name}`: {value}")
            }
            StigmergyError::InvalidChannel { channel, count } => {
                write!(f, "channel {channel} out of range (count {count})")
            }
            StigmergyError::InvalidNode { index, count } => {
                write!(f, "node index {index} out of range (count {count})")
            }
            StigmergyError::InvalidEdge { u, v } => {
                write!(f, "invalid tube edge between nodes {u} and {v}")
            }
            StigmergyError::InvalidSourceSink => {
                write!(f, "source and sink nodes must be distinct valid nodes")
            }
            StigmergyError::SingularNetwork => {
                write!(f, "tube network flow system is singular (disconnected graph)")
            }
            StigmergyError::NoAgents => {
                write!(f, "agent count must be at least 1")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for StigmergyError {}
