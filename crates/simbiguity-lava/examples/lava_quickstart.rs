//! # Lava quickstart: Jeffreys sheet velocity and Bingham yield thickness
//!
//! Evaluates the Jeffreys (1925) Newtonian sheet velocity
//! `u_J = ρ g H² sin(α) / (3 μ) ≈ 2.964 m/s` on a `5°` slope (`H = 2.0 m`,
//! `μ = 1000 Pa·s`, `ρ = 2600 kg/m³`) and the Hulme (1974) critical Bingham
//! yield thickness `h_c = τ_y / (ρ g sin α) ≈ 0.450 m` (`τ_y = 1000 Pa`), then
//! steps a `24 × 8` inclined [`LavaFlow`] with a [`Snapshot`] restore to verify
//! the 2D finite-volume interior velocity matches `u_J`.
//!
//! Reuses the worked-example scenarios from `tests/acceptance.rs`
//! (`jeffreys_sheet_velocity` and `flow_stops_at_yield_thickness`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-lava --example lava_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_lava::{
    jeffreys_velocity, yield_thickness, LavaError, LavaFlow, LavaKind, LavaParams,
};

struct Quickstart {
    analytic_velocity_m_s: f64,
    solver_velocity_m_s: f64,
    transverse_velocity_m_s: f64,
    yield_thickness_m: f64,
    replay_velocity_error: f64,
}

fn run() -> Result<Quickstart, LavaError> {
    let rho = 2600.0;
    let h = 2.0;
    let mu = 1000.0;
    let alpha = 5.0_f64.to_radians();
    let sin_a = alpha.sin();

    let analytic_velocity_m_s = jeffreys_velocity(rho, h, mu, sin_a);
    let yield_thickness_m = yield_thickness(1000.0, rho, sin_a);

    let nx = 24;
    let nz = 8;
    let dx = 5.0;
    let tan_a = alpha.tan();
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = (nx - 1 - ix) as f64 * dx * tan_a;
        }
    }

    let params = LavaParams::isothermal(rho, mu, 0.0);
    let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Custom(params))?;
    let sheet = vec![h; nx * nz];
    flow.set_initial_sheet(&sheet, 1440.0)?;

    let initial = flow.snapshot();
    flow.step(Seconds(0.05));
    let sample_x = (nx as f64 * 0.5) * dx;
    let sample_z = (nz as f64 * 0.5) * dx;
    let v_mid = flow.velocity_at(sample_x, sample_z);

    flow.restore(&initial);
    flow.step(Seconds(0.05));
    let v_replay = flow.velocity_at(sample_x, sample_z);
    let replay_velocity_error = (v_replay - v_mid).length();

    Ok(Quickstart {
        analytic_velocity_m_s,
        solver_velocity_m_s: v_mid.x,
        transverse_velocity_m_s: v_mid.y,
        yield_thickness_m,
        replay_velocity_error,
    })
}

fn main() -> Result<(), LavaError> {
    let q = run()?;
    println!("Jeffreys sheet on a 5-degree slope (H = 2.0 m, mu = 1000 Pa·s, rho = 2600 kg/m^3)");
    println!(
        "  analytic Jeffreys speed: {:.4} m/s (textbook 2.964 m/s)",
        q.analytic_velocity_m_s
    );
    println!(
        "  2D LavaFlow speed (vx):  {:.4} m/s (24x8 inclined plane, vy = {:.3e} m/s)",
        q.solver_velocity_m_s, q.transverse_velocity_m_s
    );
    println!(
        "  yield thickness (1 kPa): {:.4} m   (textbook tau_y / (rho g sin a) = 0.450 m)",
        q.yield_thickness_m
    );
    println!(
        "  snapshot replay error:   {:.3e} m/s",
        q.replay_velocity_error
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a 5-degree slope, a 2 m sheet with viscosity 1000 Pa*s flows at
    /// 2.964 m/s both analytically and inside a stepped 24x8 LavaFlow grid,
    /// while a 1000 Pa Bingham yield stress stalls sheets thinner than 0.450 m.
    #[test]
    fn jeffreys_sheet_velocity_and_bingham_yield_thickness() {
        let q = run().expect("lava quickstart parameters are valid");
        assert!(
            (q.analytic_velocity_m_s - 2.964).abs() <= 0.005,
            "analytic u_J = {}",
            q.analytic_velocity_m_s
        );
        assert!(
            (q.solver_velocity_m_s - 2.964).abs() <= 0.005,
            "solver vx = {}",
            q.solver_velocity_m_s
        );
        assert!(
            q.transverse_velocity_m_s.abs() <= 1e-9,
            "transverse vy = {}",
            q.transverse_velocity_m_s
        );
        assert!(
            (q.yield_thickness_m - 0.450).abs() <= 0.450 * 0.05,
            "yield thickness = {}",
            q.yield_thickness_m
        );
        assert_eq!(q.replay_velocity_error, 0.0);
    }
}
