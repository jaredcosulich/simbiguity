//! # Terrain quickstart: Priority-Flood pit removal and D8 drainage conservation
//!
//! Steps a `24 × 24` (`576`-cell) `LandscapeSim` plateau through 50,000 years
//! of Braun–Willett stream-power incision and hillslope diffusion, takes a
//! `Snapshot`, and verifies the exact hydrological invariants from
//! `acceptance::priority_flood_leaves_no_pits` and
//! `acceptance::flow_accumulation_sums_to_cell_count`:
//!
//! - Priority-Flood eliminates every interior pit (`count_pits == 0`)
//! - Perimeter D8 outlet accumulation sums to every cell in the grid
//!   (`boundary_outlet_sum == 24 * 24 = 576.0`, zero error)
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-terrain --example terrain_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_terrain::{
    boundary_outlet_sum, count_pits, FlowWorkspace, LandscapePreset, LandscapeSim, TerrainError,
    SECONDS_PER_YEAR,
};

struct Quickstart {
    cell_count: usize,
    elapsed_years: f64,
    pits_after_flood: usize,
    outlet_sum: f64,
    initial_hash: u64,
    final_hash: u64,
}

fn run() -> Result<Quickstart, TerrainError> {
    let size = 24usize;
    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, size, 42)?;
    let initial_hash = sim.state().height_hash();

    for _ in 0..5 {
        sim.step(Seconds(SECONDS_PER_YEAR * 10_000.0));
    }
    let snap = sim.snapshot();
    let st = snap.state();

    let mut ws = FlowWorkspace::new(st.width, st.height);
    ws.route_d8(&st.heights);
    let pits_after_flood = count_pits(st.width, st.height, &ws.filled);
    let outlet_sum = boundary_outlet_sum(st.width, st.height, &ws.area_cells);

    Ok(Quickstart {
        cell_count: st.width * st.height,
        elapsed_years: st.elapsed_years,
        pits_after_flood,
        outlet_sum,
        initial_hash,
        final_hash: st.height_hash(),
    })
}

fn main() -> Result<(), TerrainError> {
    let q = run()?;
    println!(
        "24x24 Plateau after {:.0} geological years",
        q.elapsed_years
    );
    println!(
        "  interior pits after Priority-Flood: {}     (textbook 0)",
        q.pits_after_flood
    );
    println!(
        "  perimeter D8 outlet sum:            {:.1} (textbook {:.1} cells)",
        q.outlet_sum, q.cell_count as f64
    );
    println!(
        "  heightfield hash changed:           {}",
        q.initial_hash != q.final_hash
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After 50,000 years of stream-power and hillslope evolution on a 24x24
    /// plateau, Priority-Flood leaves zero interior pits and D8 boundary
    /// outlets account for all 576 cells with zero error.
    #[test]
    fn eroded_plateau_drains_all_cells_without_pits() {
        let q = run().expect("terrain quickstart parameters are valid");
        assert_eq!(q.cell_count, 576);
        assert!((q.elapsed_years - 50_000.0).abs() < 1e-6);
        assert_eq!(q.pits_after_flood, 0);
        assert_eq!(q.outlet_sum - q.cell_count as f64, 0.0);
        assert_ne!(q.initial_hash, q.final_hash);
    }
}
