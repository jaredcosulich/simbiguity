//! Determinism probe and snapshot-replay verification for
//! `simbiguity-epidemics-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Rng, Seconds, Simulation};
use simbiguity_epidemics::{
    ContactNetwork, HealthStatus, NetworkEpidemic, NetworkEpidemicParams, PersonId,
};

const DT: Seconds = Seconds(0.5);

fn build_sim(scenario: u32, seed: u32) -> Option<NetworkEpidemic> {
    let seed_u64 = u64::from(seed).max(1);
    let mut net_rng = Rng::with_stream(seed_u64, 1);
    let network = ContactNetwork::erdos_renyi(24, 4.0, &mut net_rng).ok()?;
    let r0 = if scenario == 0 { 2.8 } else { 1.8 };
    let params = NetworkEpidemicParams::from_r0(r0, 0.20, network.mean_degree().max(1.0)).ok()?;
    let initial = [PersonId::new(0), PersonId::new(1)];
    NetworkEpidemic::with_rng(network, params, &initial, Rng::with_stream(seed_u64, 2)).ok()
}

fn status_code(status: HealthStatus) -> u8 {
    match status {
        HealthStatus::Susceptible => 0,
        HealthStatus::Exposed => 1,
        HealthStatus::Infected => 2,
        HealthStatus::Recovered => 3,
        HealthStatus::Vaccinated => 4,
    }
}

fn fingerprint_sim(sim: &NetworkEpidemic) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .u32(st.susceptible)
        .u32(st.exposed)
        .u32(st.infected)
        .u32(st.recovered)
        .u32(st.vaccinated)
        .u32(st.isolated)
        .u32(st.peak_infected)
        .u32(st.total_ever_infected)
        .f64(st.transmission_scale);
    for &s in &st.statuses {
        fp.u8(status_code(s));
    }
    for &iso in &st.isolated_flags {
        fp.u8(u8::from(iso));
    }
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
