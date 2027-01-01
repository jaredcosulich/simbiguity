#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! Ant foraging and *Physarum* slime-mould networks through stigmergy.
//!
//! Stigmergy is indirect coordination through a shared environment: individuals
//! leave local chemical traces that evaporate and diffuse, and respond to the
//! traces left by others without a leader or global map.
//!
//! # Quickstart
//!
//! See `examples/stigmergy_quickstart.rs` for the full stepped `TubeNetwork`
//! Nakagaki maze-solving example
//! (`cargo run -p simbiguity-stigmergy --example stigmergy_quickstart`).
//!
//! ```
//! use simbiguity_stigmergy::{deneubourg_choice_probability, TubeNetwork};
//!
//! let net = TubeNetwork::nakagaki_maze().unwrap();
//! let shortest_m = net.dijkstra_shortest_path_length().unwrap();
//! assert!((shortest_m - 110.0).abs() < 1e-9);
//! assert!((deneubourg_choice_probability(1.0, 1.0, 0.2, 2.0) - 0.5).abs() < 1e-12);
//! ```
//!
//! This crate provides one shared 2D ground-plane trail field and two
//! biological models built over it:
//!
//! - [`TrailField`]: multi-channel 2D `(x, z)` pheromone / chemoattractant
//!   field with mass-conserving 5-point diffusion, exact discrete evaporation
//!   `M_n = M_0 (1 - rho)^n`, zero-flux obstacle walls, and allocation-free
//!   bilinear point queries [`TrailField::trail_at`].
//! - [`Colony`]: foraging ants with nest, depletable food sources, obstacles,
//!   dual to-home and to-food pheromone channels, and the Deneubourg choice
//!   rule [`deneubourg_choice_probability`] (Goss et al. 1989) that solves the
//!   asymmetric double bridge and adapts when food moves.
//! - [`SlimeMould`]: Jones (2010) motorised *Physarum polycephalum* agent swarm
//!   forming emergent protoplasmic webs between oat-flake food sources over
//!   [`TrailField`].
//! - [`TubeNetwork`]: Tero, Kobayashi & Nakagaki (2007) adaptive Poiseuille
//!   tube network solved with [`simbiguity_math::SparseLu`], which provably
//!   converges to the exact shortest path through a maze.
//!
//! All three simulations implement [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`] for deterministic stepping, undo/replay, and
//! [`simbiguity_core::Lockstep`] composition with other engines.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod ants;
pub mod error;
pub mod physarum_agents;
pub mod physarum_flow;
pub mod trail;

pub use ants::{
    deneubourg_choice_probability, Ant, BridgeMonitor, Colony, ColonyConfig, ColonyInput,
    ColonySnapshot, ColonyState, FoodSource, Nest, CHANNEL_FOOD, CHANNEL_HOME,
};
pub use error::StigmergyError;
pub use physarum_agents::{
    OatFlake, SlimeAgent, SlimeMould, SlimeMouldConfig, SlimeMouldInput, SlimeMouldSnapshot,
    SlimeMouldState,
};
pub use physarum_flow::{
    TubeEdge, TubeEdgeId, TubeNetwork, TubeNetworkInput, TubeNetworkSnapshot, TubeNetworkState,
    TubeNode, TubeNodeId,
};
pub use trail::{BoundaryMode, TrailField};
