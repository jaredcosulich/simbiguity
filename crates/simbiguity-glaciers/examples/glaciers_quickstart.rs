//! # Glaciers quickstart: Glen's-law inclined slab and stepped `Glacier`
//!
//! Evaluates Glen's flow law (`n = 3`, `A = 2.4e-24 Pa^-3 s^-1`) for an
//! isothermal temperate ice slab of thickness `H = 100 m` on a `5°` incline:
//!
//! - analytical surface velocity:
//!   `u_s = [2A / (n + 1)] · (ρ g sin α)^3 · H^4 ≈ 1.825 m/yr`
//! - 2D `Glacier` finite-volume solver reproduces `u_s` to `<= 1e-6` relative
//!   error (matching acceptance test `slab_surface_velocity`)
//! - stepping 1 simulated year with zero mass balance under closed boundaries
//!   conserves total ice volume to `<= 1e-9` relative error (matching
//!   acceptance test `ice_volume_matches_mass_balance`)
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-glaciers --example glaciers_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_glaciers::{
    slab_surface_velocity, Boundary, Glacier, GlacierError, GlacierParams, SECONDS_PER_YEAR,
    TEMPERATE_A,
};

struct Quickstart {
    analytic_surface_m_yr: f64,
    glacier_surface_m_yr: f64,
    cross_slope_m_s: f64,
    volume_rel_err: f64,
}

fn run() -> Result<Quickstart, GlacierError> {
    let h = 100.0;
    let alpha = 5.0_f64.to_radians();
    let analytic_surface_m_yr =
        slab_surface_velocity(h, alpha.sin(), TEMPERATE_A) * SECONDS_PER_YEAR;

    let nx = 17;
    let nz = 5;
    let dx = 100.0;
    let tan_a = alpha.tan();
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = 3000.0 - (ix as f64) * dx * tan_a;
        }
    }

    let mut glacier = Glacier::with_params(nx, nz, &bed, dx, GlacierParams::pure_sia())?;
    glacier.set_boundary(Boundary::Closed);
    glacier.set_uniform_balance(Some(0.0))?;
    glacier.set_thickness(&vec![h; nx * nz])?;

    let vel = glacier.surface_velocity_at(8.0 * dx, 2.0 * dx);
    let glacier_surface_m_yr = vel.x * SECONDS_PER_YEAR;
    let cross_slope_m_s = vel.y;

    let v0 = glacier.initial_volume();
    glacier.step(Seconds(SECONDS_PER_YEAR));
    let volume_rel_err = (glacier.total_volume() - v0).abs() / v0;

    Ok(Quickstart {
        analytic_surface_m_yr,
        glacier_surface_m_yr,
        cross_slope_m_s,
        volume_rel_err,
    })
}

fn main() -> Result<(), GlacierError> {
    let q = run()?;
    println!("Isothermal 100 m temperate ice slab on a 5° incline (Glen n = 3)");
    println!(
        "  analytic slab velocity: {:.4} m/yr (textbook ~1.825 m/yr)",
        q.analytic_surface_m_yr
    );
    println!(
        "  2D Glacier diagnostic:  {:.4} m/yr (cross-slope {:.2e} m/s)",
        q.glacier_surface_m_yr, q.cross_slope_m_s
    );
    println!(
        "  1-year volume drift:    {:.2e}     (closed zero-balance conservation)",
        q.volume_rel_err
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 100 m temperate ice slab on a 5-degree slope flows at ~1.825 m/yr in
    /// both the analytical Glen-law formula and the 2D Glacier solver, while
    /// stepping one year with zero balance conserves total ice volume.
    #[test]
    fn inclined_slab_matches_glens_law_and_conserves_volume() {
        let q = run().expect("glacier quickstart parameters are valid");
        assert!(
            (q.analytic_surface_m_yr - 1.825).abs() < 0.002,
            "analytic u_s = {}",
            q.analytic_surface_m_yr
        );
        assert!(
            (q.glacier_surface_m_yr - q.analytic_surface_m_yr).abs() / q.analytic_surface_m_yr
                <= 1e-6,
            "2D glacier velocity = {} vs analytic = {}",
            q.glacier_surface_m_yr,
            q.analytic_surface_m_yr
        );
        assert!(
            q.cross_slope_m_s.abs() <= 1e-15,
            "cross-slope velocity = {}",
            q.cross_slope_m_s
        );
        assert!(
            q.volume_rel_err <= 1e-9,
            "volume conservation rel err = {:.3e}",
            q.volume_rel_err
        );
    }
}
