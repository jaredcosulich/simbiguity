use simbiguity_core::{Seconds, Simulation, Snapshot};

use super::{
    basic_reproduction_number, effective_reproduction_number, final_size, herd_immunity_threshold,
    Seir, SeirInput, SeirParams, Sir, SirInput, SirParams,
};
use crate::EpidemicsError;

/// Analytical R0, R_eff, herd immunity threshold, and final-size formulas
/// return exact values across regimes and reject invalid inputs.
#[test]
fn analytical_formulas_and_validation() {
    assert!((basic_reproduction_number(0.5, 0.25).unwrap() - 2.0).abs() < 1e-12);
    assert_eq!(basic_reproduction_number(0.0, 0.25).unwrap(), 0.0);
    assert_eq!(
        basic_reproduction_number(-0.1, 0.25),
        Err(EpidemicsError::InvalidParameter("beta"))
    );
    assert_eq!(
        basic_reproduction_number(0.5, 0.0),
        Err(EpidemicsError::InvalidParameter("gamma"))
    );

    assert!((effective_reproduction_number(3.0, 0.5).unwrap() - 1.5).abs() < 1e-12);
    assert_eq!(
        effective_reproduction_number(-1.0, 0.5),
        Err(EpidemicsError::InvalidParameter("r0"))
    );
    assert_eq!(
        effective_reproduction_number(2.0, 1.2),
        Err(EpidemicsError::InvalidParameter("susceptible_fraction"))
    );

    assert_eq!(herd_immunity_threshold(0.8).unwrap(), 0.0);
    assert_eq!(herd_immunity_threshold(1.0).unwrap(), 0.0);
    assert!((herd_immunity_threshold(4.0).unwrap() - 0.75).abs() < 1e-12);
    assert_eq!(
        herd_immunity_threshold(f64::NAN),
        Err(EpidemicsError::InvalidParameter("r0"))
    );

    assert_eq!(final_size(0.9).unwrap(), 0.0);
    assert_eq!(final_size(1.0).unwrap(), 0.0);
    let z3 = final_size(3.0).unwrap();
    assert!((z3 - (1.0 - (-3.0 * z3).exp())).abs() < 1e-12);
    assert!(z3 > 0.94);
    assert_eq!(
        final_size(-2.0),
        Err(EpidemicsError::InvalidParameter("r0"))
    );
}

/// `Sir` validates parameters/initial counts, supports distancing/vaccination
/// inputs, tracks effective_r/attack_rate, and restores snapshots bit-exactly.
#[test]
fn sir_inputs_validation_and_snapshot() {
    assert_eq!(
        SirParams::new(-1.0, 0.2, 100.0),
        Err(EpidemicsError::InvalidParameter("beta"))
    );
    assert_eq!(
        SirParams::new(0.4, 0.0, 100.0),
        Err(EpidemicsError::InvalidParameter("gamma"))
    );
    assert_eq!(
        SirParams::new(0.4, 0.2, 0.0),
        Err(EpidemicsError::EmptyPopulation)
    );
    assert_eq!(
        SirParams::from_r0(-0.5, 0.2, 100.0),
        Err(EpidemicsError::InvalidParameter("r0"))
    );

    let params = SirParams::from_r0(2.5, 0.2, 1000.0).unwrap();
    assert!((params.r0() - 2.5).abs() < 1e-12);
    assert_eq!(
        Sir::with_initial_recovered(params, -1.0, 0.0),
        Err(EpidemicsError::InvalidParameter("initial_infected"))
    );
    assert_eq!(
        Sir::with_initial_recovered(params, 1.0, -1.0),
        Err(EpidemicsError::InvalidParameter("initial_recovered"))
    );
    assert_eq!(
        Sir::with_initial_recovered(params, 600.0, 500.0),
        Err(EpidemicsError::InvalidParameter("initial_counts"))
    );

    let mut sir = Sir::new(params, 10.0).unwrap();
    assert_eq!(sir.params(), &params);
    assert!((sir.effective_r() - 2.5 * 0.99).abs() < 1e-9);

    // Non-positive dt is a no-op.
    sir.step(Seconds(0.0));
    sir.step(Seconds(-1.0));
    assert_eq!(sir.state().time, 0.0);

    sir.step(Seconds(2.0));
    let snap = sir.snapshot();
    sir.apply(SirInput::SetTransmissionScale(0.5));
    sir.apply(SirInput::SetBeta(0.6));
    sir.apply(SirInput::SetGamma(0.3));
    sir.apply(SirInput::VaccinateFraction(0.25));
    sir.step(Seconds(4.0));
    assert!(sir.attack_rate() > 0.2);

    sir.restore(&snap);
    assert_eq!(sir, snap);
}

/// `Seir` models latent incubation delaying the infection peak while
/// conserving `S + E + I + R = N` and supporting inputs and snapshots.
#[test]
fn seir_dynamics_inputs_and_snapshot() {
    assert_eq!(
        SeirParams::new(-1.0, 0.5, 0.2, 100.0),
        Err(EpidemicsError::InvalidParameter("beta"))
    );
    assert_eq!(
        SeirParams::new(0.4, 0.0, 0.2, 100.0),
        Err(EpidemicsError::InvalidParameter("sigma"))
    );
    assert_eq!(
        SeirParams::new(0.4, 0.5, 0.0, 100.0),
        Err(EpidemicsError::InvalidParameter("gamma"))
    );
    assert_eq!(
        SeirParams::new(0.4, 0.5, 0.2, 0.0),
        Err(EpidemicsError::EmptyPopulation)
    );
    assert_eq!(
        SeirParams::from_r0(-1.0, 0.5, 0.2, 100.0),
        Err(EpidemicsError::InvalidParameter("r0"))
    );

    let params = SeirParams::from_r0(2.5, 0.3, 0.2, 1000.0).unwrap();
    assert!((params.r0() - 2.5).abs() < 1e-12);
    assert_eq!(
        Seir::with_initial_counts(params, -1.0, 1.0, 0.0),
        Err(EpidemicsError::InvalidParameter("initial_exposed"))
    );
    assert_eq!(
        Seir::with_initial_counts(params, 0.0, -1.0, 0.0),
        Err(EpidemicsError::InvalidParameter("initial_infected"))
    );
    assert_eq!(
        Seir::with_initial_counts(params, 0.0, 1.0, -1.0),
        Err(EpidemicsError::InvalidParameter("initial_recovered"))
    );
    assert_eq!(
        Seir::with_initial_counts(params, 400.0, 400.0, 300.0),
        Err(EpidemicsError::InvalidParameter("initial_counts"))
    );

    let mut seir = Seir::new(params, 5.0).unwrap();
    assert_eq!(seir.params(), &params);
    seir.step(Seconds(0.0));
    assert_eq!(seir.state().time, 0.0);

    let mut sir = Sir::new(SirParams::from_r0(2.5, 0.2, 1000.0).unwrap(), 5.0).unwrap();
    for _ in 0..200 {
        seir.step(Seconds(0.5));
        sir.step(Seconds(0.5));
    }
    // Latency delays the peak relative to SIR with the same R0 and gamma.
    assert!(seir.state().peak_time > sir.state().peak_time);
    assert!(seir.attack_rate() > 0.5);
    assert!(seir.effective_r() < 1.0);

    let snap = seir.snapshot();
    seir.apply(SeirInput::SetTransmissionScale(0.4));
    seir.apply(SeirInput::SetBeta(0.7));
    seir.apply(SeirInput::SetSigma(0.4));
    seir.apply(SeirInput::SetGamma(0.25));
    seir.apply(SeirInput::VaccinateFraction(0.5));
    seir.step(Seconds(1.0));
    seir.restore(&snap);
    assert_eq!(seir, snap);
}
