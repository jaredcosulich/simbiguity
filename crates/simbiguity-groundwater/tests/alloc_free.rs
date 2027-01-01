use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_groundwater::{
    Aquifer, AquiferConfig, AquiferMode, GroundwaterConfig, GroundwaterInput, GroundwaterSim,
    KarstConfig, KarstNetwork, SolverMethod, SpeleothemConfig, SpeleothemSite, Well,
    SECONDS_PER_YEAR,
};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

fn make_aquifer(mode: AquiferMode, solver: SolverMethod) -> Aquifer {
    let mut cfg = AquiferConfig::new(16, 12, 20.0, mode, 2.0e-5);
    cfg.initial_head_m = 18.0;
    cfg.storativity = 1.0e-3;
    cfg.solver = solver;
    let mut aq = Aquifer::new(cfg).expect("aquifer builds");
    aq.set_left_head(24.0).expect("left head");
    aq.set_right_head(12.0).expect("right head");
    aq.set_uniform_recharge(2.0e-8).expect("recharge");
    aq.add_well(Well::new(8, 6, 2.0e-4, 0.2).expect("well"))
        .expect("add well");
    aq
}

/// Plan acceptance (`warm_step_allocates_nothing == 0`): after warm-up,
/// steady and transient `Aquifer` solves under both `SparseLu` and
/// `MultigridCg`, as well as composed `GroundwaterSim::step` (covering
/// aquifer, karst network, and speleothems), perform zero heap allocations.
#[test]
fn warm_step_allocates_nothing() {
    for mode in [
        AquiferMode::Confined { thickness_m: 15.0 },
        AquiferMode::Unconfined,
    ] {
        for solver in [SolverMethod::SparseLu, SolverMethod::MultigridCg] {
            let mut aq = make_aquifer(mode, solver);
            aq.solve_steady().expect("warm-up steady");
            let (steady_allocs, ()) = count_allocations(|| {
                for k in 0..4 {
                    aq.set_well_rate(
                        simbiguity_groundwater::WellId(0),
                        2.0e-4 + (k as f64) * 1.0e-5,
                    )
                    .expect("well rate");
                    aq.solve_steady().expect("steady solve");
                }
            });
            assert_eq!(
                steady_allocs, 0,
                "Aquifer::solve_steady ({mode:?}, {solver:?}) allocated {steady_allocs}x"
            );

            aq.step_transient(86_400.0).expect("warm-up transient");
            let (transient_allocs, ()) = count_allocations(|| {
                for _ in 0..4 {
                    aq.step_transient(86_400.0).expect("transient step");
                }
            });
            assert_eq!(
                transient_allocs, 0,
                "Aquifer::step_transient ({mode:?}, {solver:?}) allocated {transient_allocs}x"
            );
        }
    }

    // Individual KarstNetwork & SpeleothemSite zero-allocation checks.
    let mut rng = Rng::new(7);
    let mut karst = KarstNetwork::new(KarstConfig::default(), &mut rng).expect("karst");
    karst.step_years(100.0).expect("warm-up karst");
    let (karst_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            karst.step_years(100.0).expect("karst step");
        }
    });
    assert_eq!(
        karst_allocs, 0,
        "KarstNetwork::step_years allocated {karst_allocs}x"
    );

    let mut site = SpeleothemSite::new(SpeleothemConfig::default()).expect("speleothem");
    site.step_years(100.0).expect("warm-up speleothem");
    let (spel_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            site.step_years(100.0).expect("speleothem step");
        }
    });
    assert_eq!(
        spel_allocs, 0,
        "SpeleothemSite::step_years allocated {spel_allocs}x"
    );

    // Composed GroundwaterSim (steady and transient modes): Aquifer + Karst + Speleothem.
    for transient_aquifer in [false, true] {
        let mut cfg = GroundwaterConfig::default();
        cfg.aquifer.nx = 14;
        cfg.aquifer.ny = 8;
        cfg.transient_aquifer = transient_aquifer;
        let mut sim = GroundwaterSim::new(cfg).expect("groundwater sim");
        sim.aquifer_mut().set_left_head(24.0).expect("left");
        sim.aquifer_mut().set_right_head(12.0).expect("right");
        sim.apply(GroundwaterInput::SetUniformRecharge(2.0e-8));
        sim.step(Seconds(100.0 * SECONDS_PER_YEAR));

        let (sim_allocs, ()) = count_allocations(|| {
            for _ in 0..5 {
                sim.step(Seconds(100.0 * SECONDS_PER_YEAR));
            }
        });
        assert_eq!(
            sim_allocs, 0,
            "GroundwaterSim::step (transient={transient_aquifer}) allocated {sim_allocs}x"
        );
    }
}
