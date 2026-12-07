//! The one error type every fallible circuit call returns.
//!
//! Most of this crate never fails: [`crate::Circuit::solve`] turns a bad
//! circuit (a short, a floating part) into [`crate::CircuitIssue`]s a learner
//! can read. Errors are kept for *programming* mistakes an outside program
//! can make, such as asking one circuit about a part that belongs to another.

use core::fmt;

use crate::{ComponentId, NodeId};

/// Everything a circuit call can refuse to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitError {
    /// The id names no component in this circuit (it probably came from a
    /// different [`crate::Circuit`]).
    UnknownComponent(ComponentId),
    /// The id names no node in this circuit (it probably came from a
    /// different [`crate::Circuit`]).
    UnknownNode(NodeId),
}

impl fmt::Display for CircuitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CircuitError::UnknownComponent(id) => {
                write!(f, "component {} is not in this circuit", id.0)
            }
            CircuitError::UnknownNode(id) => write!(f, "node {} is not in this circuit", id.0),
        }
    }
}
