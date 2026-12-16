//! Vaccination, isolation, and distancing interventions for contact-network
//! and compartmental epidemics.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::network::{ContactNetwork, HealthStatus, PersonId};

/// Strategy used to pick susceptible individuals for vaccination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaccinationStrategy {
    /// Picks susceptible individuals uniformly at random (seeded via `Rng`).
    Random,
    /// Picks the highest-degree susceptible hubs first (ties broken by `PersonId`).
    TargetedByDegree,
    /// Ring vaccination: prioritizes direct contacts of currently infected (or
    /// exposed) individuals, expanding outward hop-by-hop if budget remains.
    Ring,
}

/// An intervention action that can be applied immediately or scheduled at a
/// future simulation time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InterventionAction {
    /// Vaccinates `coverage` fraction (`[0, 1]`) of the total population among
    /// currently susceptible individuals according to `strategy`.
    Vaccinate {
        /// Selection strategy (random, targeted hub, or ring).
        strategy: VaccinationStrategy,
        /// Target fraction of the total population to vaccinate (`0.0..=1.0`).
        coverage: f64,
    },
    /// Multiplies per-contact transmission by `scale` (`0.0..=10.0`; `0.5` halves
    /// transmission to flatten the epidemic curve).
    SetDistancing(f64),
    /// Sets the fraction/rate of infected individuals that isolate (`0.0..=1.0`).
    SetIsolationRate(f64),
}

/// A timed intervention applied automatically once `state.time >= trigger_time`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedIntervention {
    /// Simulation time at which `action` fires.
    pub trigger_time: f64,
    /// Action to apply when triggered.
    pub action: InterventionAction,
}

impl TimedIntervention {
    /// Creates a new timed intervention.
    pub const fn new(trigger_time: f64, action: InterventionAction) -> Self {
        Self {
            trigger_time,
            action,
        }
    }
}

/// Selects up to `target_count` susceptible individuals from `network` under
/// `strategy`, returning them in deterministic application order.
pub(crate) fn select_vaccination_targets(
    network: &ContactNetwork,
    statuses: &[HealthStatus],
    strategy: VaccinationStrategy,
    target_count: usize,
    rng: &mut Rng,
) -> Vec<PersonId> {
    if target_count == 0 || statuses.is_empty() {
        return Vec::new();
    }

    match strategy {
        VaccinationStrategy::Random => {
            let mut candidates: Vec<PersonId> = statuses
                .iter()
                .enumerate()
                .filter_map(|(idx, &st)| {
                    (st == HealthStatus::Susceptible).then_some(PersonId::new(idx as u32))
                })
                .collect();
            let take = target_count.min(candidates.len());
            // Partial Fisher-Yates shuffle using unbiased range_u32.
            for i in 0..take {
                let j = rng.range_u32(i as u32, candidates.len() as u32) as usize;
                candidates.swap(i, j);
            }
            candidates.truncate(take);
            candidates
        }
        VaccinationStrategy::TargetedByDegree => {
            let mut candidates: Vec<(usize, PersonId)> = statuses
                .iter()
                .enumerate()
                .filter_map(|(idx, &st)| {
                    if st == HealthStatus::Susceptible {
                        let id = PersonId::new(idx as u32);
                        Some((network.degree(id), id))
                    } else {
                        None
                    }
                })
                .collect();
            // Highest degree first; break ties deterministically by PersonId ascending.
            candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            candidates
                .into_iter()
                .take(target_count)
                .map(|(_, id)| id)
                .collect()
        }
        VaccinationStrategy::Ring => {
            let n = statuses.len();
            let mut visited = vec![false; n];
            let mut queue = VecDeque::new();

            for (idx, &st) in statuses.iter().enumerate() {
                if matches!(st, HealthStatus::Infected | HealthStatus::Exposed) {
                    visited[idx] = true;
                    queue.push_back((PersonId::new(idx as u32), 0u32));
                }
            }

            let mut ring_candidates: Vec<(u32, usize, PersonId)> = Vec::new();
            while let Some((u, dist)) = queue.pop_front() {
                for &v in network.contacts(u) {
                    let vi = v.index();
                    if vi < n && !visited[vi] {
                        visited[vi] = true;
                        let next_dist = dist + 1;
                        if statuses[vi] == HealthStatus::Susceptible {
                            ring_candidates.push((next_dist, network.degree(v), v));
                        }
                        queue.push_back((v, next_dist));
                    }
                }
            }

            // Closest ring first; within a ring, highest degree first; tie-break by id.
            ring_candidates.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.2.cmp(&b.2))
            });

            let mut chosen: Vec<PersonId> = ring_candidates
                .into_iter()
                .take(target_count)
                .map(|(_, _, id)| id)
                .collect();

            // If infected components don't reach enough susceptibles, fill remaining
            // slots deterministically from the remaining susceptibles by degree.
            if chosen.len() < target_count {
                let mut rest: Vec<(usize, PersonId)> = statuses
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, &st)| {
                        if st == HealthStatus::Susceptible && !visited[idx] {
                            let id = PersonId::new(idx as u32);
                            Some((network.degree(id), id))
                        } else {
                            None
                        }
                    })
                    .collect();
                rest.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let need = target_count - chosen.len();
                chosen.extend(rest.into_iter().take(need).map(|(_, id)| id));
            }
            chosen
        }
    }
}

/// Converts a coverage fraction in `[0, 1]` and population size into a clamped count.
pub(crate) fn coverage_to_count(coverage: f64, population: usize) -> usize {
    if !coverage.is_finite() || coverage <= 0.0 || population == 0 {
        return 0;
    }
    let frac = float::clamp_f64(coverage, 0.0, 1.0);
    let count = float::round(frac * population as f64) as usize;
    count.min(population)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// `coverage_to_count` clamps non-finite, negative, zero, and >1 fractions.
    #[test]
    fn coverage_to_count_clamps_bounds() {
        assert_eq!(coverage_to_count(f64::NAN, 100), 0);
        assert_eq!(coverage_to_count(-0.5, 100), 0);
        assert_eq!(coverage_to_count(0.5, 0), 0);
        assert_eq!(coverage_to_count(0.25, 100), 25);
        assert_eq!(coverage_to_count(1.5, 100), 100);
    }

    /// `select_vaccination_targets` handles Random, TargetedByDegree, and Ring
    /// strategies including disconnected component fallback.
    #[test]
    fn vaccination_target_selection_all_strategies() {
        // Two disconnected components: star 0-{1,2,3,4} and pair 5-6.
        let edges = [
            (PersonId::new(0), PersonId::new(1)),
            (PersonId::new(0), PersonId::new(2)),
            (PersonId::new(0), PersonId::new(3)),
            (PersonId::new(0), PersonId::new(4)),
            (PersonId::new(5), PersonId::new(6)),
        ];
        let net = ContactNetwork::from_edges(7, &edges).unwrap();
        let mut statuses = vec![HealthStatus::Susceptible; 7];
        statuses[5] = HealthStatus::Infected;
        let mut rng = Rng::new(7);

        // Zero target or empty statuses returns empty.
        assert!(select_vaccination_targets(
            &net,
            &statuses,
            VaccinationStrategy::Random,
            0,
            &mut rng
        )
        .is_empty());
        assert!(
            select_vaccination_targets(&net, &[], VaccinationStrategy::Random, 3, &mut rng)
                .is_empty()
        );

        // TargetedByDegree picks node 0 (degree 4) first.
        let targeted = select_vaccination_targets(
            &net,
            &statuses,
            VaccinationStrategy::TargetedByDegree,
            2,
            &mut rng,
        );
        assert_eq!(targeted[0], PersonId::new(0));
        assert_eq!(targeted.len(), 2);

        // Ring picks direct contact 6 of infected node 5 first, then falls back to hub 0.
        let ring =
            select_vaccination_targets(&net, &statuses, VaccinationStrategy::Ring, 3, &mut rng);
        assert_eq!(ring[0], PersonId::new(6));
        assert_eq!(ring[1], PersonId::new(0));
        assert_eq!(ring.len(), 3);

        // Random returns requested count of distinct susceptible ids.
        let random =
            select_vaccination_targets(&net, &statuses, VaccinationStrategy::Random, 4, &mut rng);
        assert_eq!(random.len(), 4);
        assert!(!random.contains(&PersonId::new(5)));
    }
}
