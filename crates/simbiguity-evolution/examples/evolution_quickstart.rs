//! # Evolution & Peppered Moth quickstart
//!
//! Simulates Haldane's (1924) industrial-melanism sweep in *Biston betularia*
//! on soot-blackened bark (`L_bark = 0.08`) and prints the allele and melanic
//! phenotype rise over 50 generations.
//!
//! ```text
//! cargo run -p simbiguity-evolution --example evolution_quickstart
//! ```

use simbiguity_core::Simulation;
use simbiguity_evolution::{
    bark_lightness_from_soot, EvolutionError, Mutation, PepperedMoth, PepperedMothState,
    PredatorModel,
};

fn run() -> Result<PepperedMothState, EvolutionError> {
    let mut moths = PepperedMoth::new(
        None,
        0.005,
        bark_lightness_from_soot(0.95),
        PredatorModel::default(),
        1.0,
        Mutation::none(),
        42,
    )?;
    moths.step_generations(50);
    Ok(*moths.state())
}

fn main() -> Result<(), EvolutionError> {
    let state = run()?;
    println!(
        "Peppered moth sweep after {} gens: p(C) = {:.3}, melanic = {:.1}%, s = {:.3}",
        state.generation,
        state.carbonaria_allele,
        state.melanic_phenotype * 100.0,
        state.selection_against_typica
    );
    Ok(())
}
