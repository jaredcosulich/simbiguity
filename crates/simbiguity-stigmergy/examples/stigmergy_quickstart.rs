//! # Stigmergy quickstart: Physarum tube network solves Nakagaki's maze
//!
//! Steps the Tero, Kobayashi & Nakagaki (2007) adaptive Poiseuille
//! `TubeNetwork` on Nakagaki's multi-route corridor maze until dead ends and
//! detours collapse, comparing the converged active tube length against
//! Dijkstra's exact shortest path (`110.0 m`, matching
//! `acceptance::tube_network_solves_maze`), verifies Deneubourg's symmetric
//! two-branch choice probability (`0.5`, matching
//! `acceptance::equal_trails_give_even_choice`), and checks `Snapshot::restore`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-stigmergy --example stigmergy_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_stigmergy::{deneubourg_choice_probability, StigmergyError, TubeNetwork};

struct Quickstart {
    dijkstra_m: f64,
    active_length_m: f64,
    traced_length_m: f64,
    even_choice_prob: f64,
    restored_steps: u64,
}

fn run() -> Result<Quickstart, StigmergyError> {
    let mut net = TubeNetwork::nakagaki_maze()?;
    let dijkstra_m = net
        .dijkstra_shortest_path_length()
        .ok_or(StigmergyError::SingularNetwork)?;
    let initial_snap = net.snapshot();

    for _ in 0..160 {
        net.step(Seconds(0.18));
    }
    let active_length_m = net.active_tube_length(0.05);
    let (_, traced_length_m) = net
        .converged_path()
        .ok_or(StigmergyError::SingularNetwork)?;
    let even_choice_prob = deneubourg_choice_probability(1.0, 1.0, 0.2, 2.0);

    net.restore(&initial_snap);
    let restored_steps = net.state().steps;

    Ok(Quickstart {
        dijkstra_m,
        active_length_m,
        traced_length_m,
        even_choice_prob,
        restored_steps,
    })
}

fn main() -> Result<(), StigmergyError> {
    let q = run()?;
    println!("Physarum tube network on Nakagaki's multi-route maze");
    println!(
        "  Dijkstra shortest path:    {:.2} m (textbook 110.00 m)",
        q.dijkstra_m
    );
    println!(
        "  converged active tubes:    {:.2} m (ratio {:.6})",
        q.active_length_m,
        q.active_length_m / q.dijkstra_m
    );
    println!(
        "  traced dominant path:      {:.2} m (ratio {:.6})",
        q.traced_length_m,
        q.traced_length_m / q.dijkstra_m
    );
    println!(
        "  Deneubourg equal-trail P:  {:.4}   (textbook 0.5000)",
        q.even_choice_prob
    );
    println!(
        "  snapshot restored steps:   {}      (expected 0)",
        q.restored_steps
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tero's adaptive Poiseuille tube network prunes dead ends and detours in
    /// Nakagaki's maze to match Dijkstra's 110.0 m shortest path within 1e-6,
    /// while Deneubourg's choice rule returns 0.5 for equal pheromone trails.
    #[test]
    fn physarum_maze_converges_to_dijkstra_shortest_path() {
        let q = run().expect("stigmergy quickstart parameters are valid");
        assert!(
            (q.dijkstra_m - 110.0).abs() <= 1e-9,
            "dijkstra = {}",
            q.dijkstra_m
        );
        assert!(
            (q.active_length_m / q.dijkstra_m - 1.0).abs() <= 1e-6,
            "active ratio = {}",
            q.active_length_m / q.dijkstra_m
        );
        assert!(
            (q.traced_length_m / q.dijkstra_m - 1.0).abs() <= 1e-6,
            "traced ratio = {}",
            q.traced_length_m / q.dijkstra_m
        );
        assert!(
            (q.even_choice_prob - 0.5).abs() <= 1e-12,
            "even choice = {}",
            q.even_choice_prob
        );
        assert_eq!(q.restored_steps, 0);
    }
}
