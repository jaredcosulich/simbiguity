//! Contact-network topologies and individual-based SIR/SEIR epidemic simulation
//! over graphs, with vaccination, isolation, distancing, and point queries.

mod graph;
mod layout;
mod sim;
#[cfg(test)]
mod tests;
mod types;

pub use graph::ContactNetwork;
pub use sim::NetworkEpidemic;
pub use types::{
    NetworkEpidemicInput, NetworkEpidemicParams, NetworkEpidemicSnapshot, NetworkEpidemicState,
};

/// Unique identifier for one individual in a [`ContactNetwork`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersonId(pub u32);

impl PersonId {
    /// Creates a `PersonId` from a zero-based `u32` index.
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// Returns the raw `u32` identifier.
    pub const fn as_u32(self) -> u32 {
        self.0
    }

    /// Returns the identifier as a `usize` slice index.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Compartment status of a single individual in a [`NetworkEpidemic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    /// Uninfected and able to catch the disease.
    Susceptible,
    /// Latently infected (used when `sigma > 0` in SEIR mode; not yet infectious).
    Exposed,
    /// Currently infectious and able to transmit along active contact edges.
    Infected,
    /// Recovered from infection and immune.
    Recovered,
    /// Immunised by vaccination without having been infected.
    Vaccinated,
}
