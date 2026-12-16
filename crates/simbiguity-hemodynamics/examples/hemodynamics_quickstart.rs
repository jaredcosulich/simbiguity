//! # Hemodynamics quickstart: Otto Frank two-element Windkessel diastolic decay
//!
//! Steps Otto Frank's (1899) two-element arterial [`Windkessel`] with peripheral
//! resistance `R = 1.0 mmHg·s/mL`, arterial compliance `C = 1.5 mL/mmHg`,
//! initial pressure `P0 = 100 mmHg`, and zero inflow (`Q_in = 0`), then takes a
//! [`Snapshot`] at `t = τ = R·C = 1.5 s` and compares the simulated diastolic
//! pressure and `1/e` crossing time against the analytic RC decay
//! `P(t) = P0 · exp(-t / τ)` (`P(τ) = 100 / e ≈ 36.7879 mmHg` at `τ = 1.5 s`).
//!
//! Reuses the worked-example scenario from `tests::windkessel_diastolic_decay`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-hemodynamics --example hemodynamics_quickstart
//! ```

use core::f64::consts::E;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_hemodynamics::{HemodynamicsError, Windkessel, WindkesselParams};

struct Quickstart {
    analytic_tau_s: f64,
    simulated_tau_s: f64,
    analytic_pressure_mmhg: f64,
    simulated_pressure_mmhg: f64,
}

fn run() -> Result<Quickstart, HemodynamicsError> {
    let params = WindkesselParams::try_two_element(1.0, 1.5)?;
    let p0 = 100.0;
    let analytic_tau_s = params.time_constant_s();
    let analytic_pressure_mmhg = p0 / E;

    let mut sim = Windkessel::try_new(params, p0)?;
    let dt = 0.005;
    let mut prev_t = 0.0;
    let mut prev_p = p0;
    let mut simulated_tau_s = 0.0;
    let mut found_crossing = false;
    let mut snap_at_tau = None;

    for step in 1..=400 {
        sim.step(Seconds(dt));
        let st = *sim.state();
        if step == 300 {
            snap_at_tau = Some(sim.snapshot());
        }
        if !found_crossing && st.compliance_pressure_mmhg <= analytic_pressure_mmhg {
            let frac = (prev_p - analytic_pressure_mmhg) / (prev_p - st.compliance_pressure_mmhg);
            simulated_tau_s = prev_t + frac * dt;
            found_crossing = true;
        }
        prev_t = st.time_s;
        prev_p = st.compliance_pressure_mmhg;
        if found_crossing && snap_at_tau.is_some() {
            break;
        }
    }

    let simulated_pressure_mmhg = match snap_at_tau {
        Some(snap) => snap.state().compliance_pressure_mmhg,
        None => sim.state().compliance_pressure_mmhg,
    };

    Ok(Quickstart {
        analytic_tau_s,
        simulated_tau_s,
        analytic_pressure_mmhg,
        simulated_pressure_mmhg,
    })
}

fn main() -> Result<(), HemodynamicsError> {
    let q = run()?;
    println!("Two-element arterial Windkessel: R = 1.0 mmHg·s/mL, C = 1.5 mL/mmHg, P0 = 100 mmHg");
    println!(
        "  1/e decay time tau:  {:.4} s    (textbook R*C = {:.4} s)",
        q.simulated_tau_s, q.analytic_tau_s
    );
    println!(
        "  pressure at t = tau: {:.4} mmHg (textbook P0/e = {:.4} mmHg)",
        q.simulated_pressure_mmhg, q.analytic_pressure_mmhg
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-element Windkessel with R = 1.0 and C = 1.5 decays exponentially
    /// from 100 mmHg to 100/e (~36.7879 mmHg) at tau = R*C = 1.5 s.
    #[test]
    fn two_element_windkessel_decays_with_rc_time_constant() {
        let q = run().expect("Windkessel quickstart parameters are valid");
        let tau_rel_err = (q.simulated_tau_s - q.analytic_tau_s).abs() / q.analytic_tau_s;
        assert!(
            tau_rel_err <= 0.005,
            "simulated tau = {:.6} s (rel err {:.4}%)",
            q.simulated_tau_s,
            tau_rel_err * 100.0
        );
        assert!(
            (q.simulated_pressure_mmhg - q.analytic_pressure_mmhg).abs() < 1e-4,
            "pressure at tau = {:.6} mmHg",
            q.simulated_pressure_mmhg
        );
    }
}
