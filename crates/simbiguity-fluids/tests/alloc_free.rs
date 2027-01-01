use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_fluids::{
    Advection, Emitter, Fluid, FluidInput, FluidParams, Liquid, LiquidParams, Preconditioner,
};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`warm_step_allocates_nothing == 0`): after warm-up,
/// `Fluid::step` (with emitters, viscosity, smoke diffusion, buoyancy, and
/// vorticity confinement under both `Multigrid` and `Mic0`) and `Liquid::step`
/// (with ghost-fluid free surface, both full FLIP and narrow-band FLIP) perform
/// zero heap allocations.
#[test]
fn warm_step_allocates_nothing() {
    for preconditioner in [Preconditioner::Multigrid, Preconditioner::Mic0] {
        // 1. Stable fluid (smoke + heat + emitters + viscosity + diffusion + vorticity),
        //    under both semi-Lagrangian and MacCormack advection.
        for advection in [Advection::SemiLagrangian, Advection::MacCormack] {
            let mut p = FluidParams::air(16, 16, 1, 0.05, 0.02);
            p.preconditioner = preconditioner;
            p.advection = advection;
            p.viscosity = 1e-4;
            p.smoke_diffusion = 1e-4;
            p.vorticity = 1.5;
            p.cooling_rate = 0.1;
            p.smoke_decay = 0.05;
            let mut fluid = Fluid::new(p).expect("fluid builds");
            fluid.apply(FluidInput::AddEmitter(Emitter {
                centre: [0.4, 0.15, 0.025],
                radius: 0.08,
                smoke_rate: 2.0,
                temperature: 120.0,
                velocity: [0.0, 0.5, 0.0],
                jitter: 0.1,
            }));
            fluid.apply(FluidInput::Inject {
                centre: [0.4, 0.4, 0.025],
                radius: 0.08,
                smoke: 0.5,
                temperature: Some(80.0),
            });
            fluid.step(Seconds(0.02));
            fluid.step(Seconds(0.02));

            let (fluid_allocs, ()) = count_allocations(|| {
                for _ in 0..5 {
                    fluid.apply(FluidInput::Inject {
                        centre: [0.4, 0.4, 0.025],
                        radius: 0.08,
                        smoke: 0.1,
                        temperature: None,
                    });
                    fluid.step(Seconds(0.02));
                }
            });
            assert_eq!(
                fluid_allocs, 0,
                "Fluid::step ({preconditioner:?}, {advection:?}) allocated {fluid_allocs}x after warm-up"
            );
            assert!(fluid.state().steps >= 7);
        }

        // 2. FLIP liquid with ghost-fluid free surface (both full and narrow-band).
        for narrow_band_cells in [0usize, 2usize] {
            let mut lp = LiquidParams::water(12, 12, 1, 0.05, 0.01);
            lp.preconditioner = preconditioner;
            lp.ghost_fluid = true;
            lp.narrow_band_cells = narrow_band_cells;
            let mut liquid = Liquid::new(lp).expect("liquid builds");
            liquid.fill_box([0.0; 3], [0.6, 0.4, 1.0]);
            for _ in 0..3 {
                liquid.step(Seconds(0.01));
            }

            let (liquid_allocs, ()) = count_allocations(|| {
                for _ in 0..5 {
                    liquid.step(Seconds(0.01));
                }
            });
            assert_eq!(
                liquid_allocs, 0,
                "Liquid::step ({preconditioner:?}, narrow_band={narrow_band_cells}) allocated {liquid_allocs}x after warm-up"
            );
            assert!(liquid.state().steps >= 8);
        }
    }
}
