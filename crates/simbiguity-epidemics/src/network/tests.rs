use alloc::vec::Vec;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

use super::{
    ContactNetwork, HealthStatus, NetworkEpidemic, NetworkEpidemicInput, NetworkEpidemicParams,
    PersonId,
};
use crate::interventions::{InterventionAction, TimedIntervention, VaccinationStrategy};
use crate::EpidemicsError;

/// All five `ContactNetwork` constructors validate arguments, preserve
/// symmetry/deduplication, and compute graph metrics and layouts.
#[test]
fn contact_network_constructors_metrics_and_positions() {
    let mut rng = Rng::new(42);
    assert_eq!(
        ContactNetwork::erdos_renyi(0, 4.0, &mut rng),
        Err(EpidemicsError::EmptyPopulation)
    );
    assert_eq!(
        ContactNetwork::erdos_renyi(10, -1.0, &mut rng),
        Err(EpidemicsError::InvalidParameter("mean_degree"))
    );
    let er = ContactNetwork::erdos_renyi(40, 6.0, &mut rng).unwrap();
    assert_eq!(er.person_count(), 40);
    assert!(er.edge_count() > 40);
    assert!(er.mean_degree() > 2.0);
    assert!(er.degree_second_moment() >= er.mean_degree());
    assert!(er.excess_degree() > 0.0);
    assert!((0.0..=1.0).contains(&er.clustering_coefficient()));
    assert_eq!(er.edges().len(), er.edge_count());

    // Large sparse ER takes the Batagelj–Brandes O(n + m) geometric-skip path
    // and preserves sorted, symmetric adjacency with mean and excess degree ~ 10.
    let er_large = ContactNetwork::erdos_renyi(1_000, 10.0, &mut rng).unwrap();
    assert_eq!(er_large.person_count(), 1_000);
    assert!((er_large.mean_degree() - 10.0).abs() < 0.6);
    assert!((er_large.excess_degree() - 10.0).abs() < 0.8);
    assert_eq!(er_large.edges().len(), er_large.edge_count());
    for i in 0..1_000u32 {
        let contacts = er_large.contacts(PersonId::new(i));
        assert!(contacts.windows(2).all(|w| w[0] < w[1]));
    }

    assert_eq!(
        ContactNetwork::barabasi_albert(0, 2, &mut rng),
        Err(EpidemicsError::EmptyPopulation)
    );
    assert!(matches!(
        ContactNetwork::barabasi_albert(10, 0, &mut rng),
        Err(EpidemicsError::InvalidNetwork(_))
    ));
    assert!(matches!(
        ContactNetwork::barabasi_albert(3, 3, &mut rng),
        Err(EpidemicsError::InvalidNetwork(_))
    ));
    let ba = ContactNetwork::barabasi_albert(80, 2, &mut rng).unwrap();
    let hubs = ba.top_hubs(5);
    assert_eq!(hubs.len(), 5);
    assert!(ba.degree(hubs[0]) >= ba.degree(hubs[4]));
    assert!(ba.excess_degree() > ba.mean_degree());

    assert_eq!(
        ContactNetwork::watts_strogatz(0, 4, 0.2, &mut rng),
        Err(EpidemicsError::EmptyPopulation)
    );
    assert!(matches!(
        ContactNetwork::watts_strogatz(10, 3, 0.2, &mut rng),
        Err(EpidemicsError::InvalidNetwork(_))
    ));
    assert_eq!(
        ContactNetwork::watts_strogatz(10, 4, 1.5, &mut rng),
        Err(EpidemicsError::InvalidParameter("rewire_prob"))
    );
    let ws = ContactNetwork::watts_strogatz(30, 6, 0.0, &mut rng).unwrap();
    // Pure ring lattice with k=6 has high clustering (0.6).
    assert!(ws.clustering_coefficient() > 0.5);
    let ws_rewired = ContactNetwork::watts_strogatz(30, 6, 0.3, &mut rng).unwrap();
    assert_eq!(ws_rewired.edge_count(), 90);

    // Caller-supplied contact lists & edge lists
    assert_eq!(
        ContactNetwork::from_contact_lists(&[]),
        Err(EpidemicsError::EmptyPopulation)
    );
    let p0 = PersonId::new(0);
    let p1 = PersonId::new(1);
    let p2 = PersonId::new(2);
    assert_eq!(
        ContactNetwork::from_contact_lists(&[&[PersonId::new(9)]]),
        Err(EpidemicsError::InvalidPerson(9))
    );
    let custom = ContactNetwork::from_contact_lists(&[&[p0, p1, p1], &[p2], &[]]).unwrap();
    assert_eq!(custom.edge_count(), 2);
    assert_eq!(custom.contacts(p1), &[p0, p2]);
    assert_eq!(custom.contacts(PersonId::new(99)), &[]);

    assert_eq!(
        ContactNetwork::from_edges(0, &[]),
        Err(EpidemicsError::EmptyPopulation)
    );
    assert_eq!(
        ContactNetwork::from_edges(2, &[(p0, PersonId::new(5))]),
        Err(EpidemicsError::InvalidPerson(5))
    );
    let mut from_e = ContactNetwork::from_edges(3, &[(p0, p0), (p0, p1), (p1, p2)]).unwrap();
    assert_eq!(from_e.edge_count(), 2);

    // Position updates and validation
    assert!(matches!(
        from_e.set_positions(&[Vec3::ZERO]),
        Err(EpidemicsError::PositionCountMismatch {
            expected: 3,
            actual: 1
        })
    ));
    assert_eq!(
        from_e.set_positions(&[Vec3::new(f64::NAN, 0.0, 0.0), Vec3::ZERO, Vec3::ZERO]),
        Err(EpidemicsError::InvalidParameter("positions"))
    );
    let coords = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(5.0, 0.0, 0.0),
    ];
    from_e.set_positions(&coords).unwrap();
    assert_eq!(from_e.position(p1), Some(Vec3::new(1.0, 0.0, 0.0)));
    assert_eq!(from_e.positions(), &coords);
}

/// `NetworkEpidemic` exercises SEIR latency, point/spatial queries, manual
/// isolation/infection/vaccination, timed interventions, and snapshots.
#[test]
fn network_epidemic_seir_interventions_and_queries() {
    assert_eq!(
        NetworkEpidemicParams::new(-0.1, 0.2),
        Err(EpidemicsError::InvalidParameter("beta_per_contact"))
    );
    assert_eq!(
        NetworkEpidemicParams::new(0.1, 0.0),
        Err(EpidemicsError::InvalidParameter("gamma"))
    );
    assert_eq!(
        NetworkEpidemicParams::from_r0(-1.0, 0.2, 4.0),
        Err(EpidemicsError::InvalidParameter("r0"))
    );
    assert_eq!(
        NetworkEpidemicParams::from_r0(2.0, 0.0, 4.0),
        Err(EpidemicsError::InvalidParameter("gamma"))
    );
    assert_eq!(
        NetworkEpidemicParams::from_r0(2.0, 0.2, 0.0),
        Err(EpidemicsError::InvalidParameter("excess_degree"))
    );
    assert_eq!(
        NetworkEpidemicParams::from_r0(4.0, 0.2, 4.0),
        Err(EpidemicsError::InvalidParameter("r0"))
    );
    assert_eq!(
        NetworkEpidemicParams::from_r0(5.0, 0.2, 4.0),
        Err(EpidemicsError::InvalidParameter("r0"))
    );
    let zero_r0 = NetworkEpidemicParams::from_r0(0.0, 0.2, 10.0).unwrap();
    assert_eq!(zero_r0.beta_per_contact, 0.0);
    let calibrated = NetworkEpidemicParams::from_r0(2.5, 0.2, 10.0).unwrap();
    assert!((calibrated.beta_per_contact - (0.2 / 3.0)).abs() < 1e-12);
    let params = NetworkEpidemicParams::new(0.85, 0.12)
        .unwrap()
        .with_latency(0.35)
        .unwrap()
        .with_isolation_reduction(0.9)
        .unwrap();
    assert_eq!(
        params.with_latency(-0.1),
        Err(EpidemicsError::InvalidParameter("sigma"))
    );
    assert_eq!(
        params.with_isolation_reduction(1.5),
        Err(EpidemicsError::InvalidParameter("isolation_reduction"))
    );

    let mut rng = Rng::new(7);
    let mut net = ContactNetwork::watts_strogatz(24, 4, 0.2, &mut rng).unwrap();
    let custom_pos: Vec<Vec3> = (0..24).map(|i| Vec3::new(i as f64, 0.0, 0.0)).collect();
    net.set_positions(&custom_pos).unwrap();

    assert_eq!(
        NetworkEpidemic::new(net.clone(), params, &[PersonId::new(99)], 1),
        Err(EpidemicsError::InvalidPerson(99))
    );

    let mut sim = NetworkEpidemic::new(net, params, &[PersonId::new(0)], 15).unwrap();
    assert_eq!(sim.params(), &params);
    assert!(sim.is_active());
    assert_eq!(
        sim.status_of(PersonId::new(0)),
        Some(HealthStatus::Infected)
    );
    assert_eq!(
        sim.status_of(PersonId::new(1)),
        Some(HealthStatus::Susceptible)
    );
    assert!(!sim.is_isolated(PersonId::new(0)));

    // Spatial queries
    let p_uniso = sim.infection_pressure_at(Vec3::new(0.2, 0.0, 0.0), 2.0);
    assert!(p_uniso > 0.5);
    assert_eq!(sim.infection_pressure_at(Vec3::ZERO, 0.0), 0.0);
    let (nearest, dist) = sim.nearest_person(Vec3::new(3.1, 0.0, 0.0)).unwrap();
    assert_eq!(nearest, PersonId::new(3));
    assert!((dist - 0.1).abs() < 1e-9);

    // Isolate person 0 -> reduces infection pressure by 90%
    sim.apply(NetworkEpidemicInput::IsolatePerson(PersonId::new(0), true));
    assert!(sim.is_isolated(PersonId::new(0)));
    assert_eq!(sim.state().isolated, 1);
    let p_iso = sim.infection_pressure_at(Vec3::new(0.2, 0.0, 0.0), 2.0);
    assert!((p_iso / p_uniso - 0.1).abs() < 1e-6);
    sim.apply(NetworkEpidemicInput::IsolatePerson(PersonId::new(0), false));
    assert_eq!(sim.state().isolated, 0);

    // Manual vaccinate & infect
    sim.apply(NetworkEpidemicInput::VaccinatePerson(PersonId::new(23)));
    assert_eq!(
        sim.status_of(PersonId::new(23)),
        Some(HealthStatus::Vaccinated)
    );
    sim.apply(NetworkEpidemicInput::InfectPerson(PersonId::new(5)));
    assert_eq!(
        sim.status_of(PersonId::new(5)),
        Some(HealthStatus::Infected)
    );

    // Timed interventions (immediate and future)
    sim.apply(NetworkEpidemicInput::Schedule(TimedIntervention::new(
        0.0,
        InterventionAction::SetIsolationRate(0.5),
    )));
    sim.apply(NetworkEpidemicInput::Schedule(TimedIntervention::new(
        1.0,
        InterventionAction::SetDistancing(0.5),
    )));
    sim.apply(NetworkEpidemicInput::Schedule(TimedIntervention::new(
        1.5,
        InterventionAction::Vaccinate {
            strategy: VaccinationStrategy::Ring,
            coverage: 0.2,
        },
    )));

    sim.step(Seconds(0.0));
    let mut saw_exposed = false;
    for _ in 0..40 {
        sim.step(Seconds(0.25));
        if sim.state().exposed > 0 {
            saw_exposed = true;
        }
    }
    assert!(
        saw_exposed,
        "SEIR mode should populate the exposed compartment"
    );
    assert!((sim.state().transmission_scale - 0.5).abs() < 1e-12);
    assert!(sim.state().vaccinated > 1);
    assert!(sim.effective_r() >= 0.0);

    // Clear isolation rate
    sim.apply(NetworkEpidemicInput::SetIsolationRate(0.0));
    assert_eq!(sim.state().isolated, 0);

    // Snapshot / restore
    let snap = sim.snapshot();
    sim.step(Seconds(2.0));
    sim.restore(&snap);
    assert_eq!(sim.state(), snap.state_ref());
}

trait SnapshotStateRef {
    fn state_ref(&self) -> &super::NetworkEpidemicState;
}
impl SnapshotStateRef for super::NetworkEpidemicSnapshot {
    fn state_ref(&self) -> &super::NetworkEpidemicState {
        &self.state
    }
}
