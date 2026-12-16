//! # Neurons quickstart: leaky integrate-and-fire interspike interval
//!
//! Drives a textbook leaky integrate-and-fire ([`Lif`]) neuron (`V_rest = -70 mV`,
//! `V_th = -55 mV`, `R = 10 MΩ`, `τ = 10 ms`) with `I = 2.0 nA` (above the
//! `1.5 nA` rheobase), steps it through [`Simulation::step`] and [`Snapshot`],
//! and compares the measured interspike interval against the analytic formula
//! `T = τ * ln((V_inf - V_reset) / (V_inf - V_th)) = 10 * ln(4) ≈ 13.8629 ms`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-neurons --example neurons_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_neurons::{Lif, LifInput, LifParams, NeuronError};

struct Quickstart {
    analytic_isi_ms: f64,
    simulated_isi_ms: f64,
    spike_count: u64,
}

fn run() -> Result<Quickstart, NeuronError> {
    let params = LifParams::textbook();
    let current_na = 2.0;
    let analytic_isi_ms = 1000.0 / params.analytic_firing_rate_hz(current_na);

    let mut lif = Lif::try_new(params)?;
    lif.apply(LifInput::SetCurrentNa(current_na));

    let mut first_spike_ms = None;
    let mut second_spike_ms = None;
    for _ in 0..60 {
        lif.step(Seconds(0.0005));
        if lif.state().spiked {
            let t = lif.state().last_spike_ms;
            if first_spike_ms.is_none() {
                first_spike_ms = t;
            } else if second_spike_ms.is_none() {
                second_spike_ms = t;
            }
        }
    }
    let snap = lif.snapshot();
    let simulated_isi_ms = match (first_spike_ms, second_spike_ms) {
        (Some(t1), Some(t2)) => t2 - t1,
        _ => return Err(NeuronError::MeasurementFailed("expected two spikes")),
    };

    Ok(Quickstart {
        analytic_isi_ms,
        simulated_isi_ms,
        spike_count: snap.state().spike_count,
    })
}

fn main() -> Result<(), NeuronError> {
    let q = run()?;
    println!("Textbook LIF neuron at I = 2.0 nA (rheobase 1.5 nA, tau = 10 ms)");
    println!(
        "  analytic ISI:   {:.4} ms (textbook 10 * ln(4) = 13.8629 ms)",
        q.analytic_isi_ms
    );
    println!(
        "  simulated ISI:  {:.4} ms ({} spikes in 30 ms)",
        q.simulated_isi_ms, q.spike_count
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Driven at 2.0 nA, the textbook LIF neuron fires with exact analytic
    /// interspike interval `10 * ln(4) ≈ 13.8629 ms`, matching the stepped
    /// `Simulation::step` spike timestamps to sub-nanosecond precision.
    #[test]
    fn lif_interspike_interval_matches_analytic_formula() {
        let q = run().expect("textbook LIF neuron produces two spikes in 30 ms");
        let textbook_isi_ms = 10.0 * 4.0_f64.ln();
        assert_eq!(q.spike_count, 2);
        assert!(
            (q.analytic_isi_ms - textbook_isi_ms).abs() < 1e-9,
            "analytic ISI = {} ms",
            q.analytic_isi_ms
        );
        assert!(
            (q.simulated_isi_ms - textbook_isi_ms).abs() < 1e-9,
            "simulated ISI = {} ms",
            q.simulated_isi_ms
        );
    }
}
