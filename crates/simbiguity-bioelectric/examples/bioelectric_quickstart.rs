//! # Bioelectric quickstart: cortical current dipole and spherical head factor
//!
//! Computes the electric potential of a `10 nA·m` cortical current dipole in
//! `σ = 0.33 S/m` brain tissue `7 cm` along its axis
//! (`V = p / (4π σ r²) ≈ 0.4921 µV`), and verifies that enclosing a central
//! dipole inside an insulating [`HomogeneousSphere`] amplifies the surface
//! potential by an exact factor of `3.0` relative to an infinite medium.
//!
//! Reuses the worked-example calculations from `tests::dipole_in_infinite_medium`
//! and `tests::central_dipole_surface_is_three_times_infinite`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-bioelectric --example bioelectric_quickstart
//! ```

use simbiguity_bioelectric::{
    infinite_medium_potential, BioelectricError, CurrentDipole, HomogeneousSphere,
    BRAIN_CONDUCTIVITY,
};
use simbiguity_math::Vec3;

struct Quickstart {
    v_7cm_uv: f64,
    v_scalp_infinite_uv: f64,
    v_scalp_sphere_uv: f64,
    sphere_amplification: f64,
}

fn run() -> Result<Quickstart, BioelectricError> {
    let axial_dipole = CurrentDipole::new(Vec3::ZERO, Vec3::new(0.0, 10e-9, 0.0));
    let v_7cm_uv =
        infinite_medium_potential(&axial_dipole, Vec3::new(0.0, 0.07, 0.0), BRAIN_CONDUCTIVITY)?
            * 1e6;

    let sphere = HomogeneousSphere::default_head();
    let central_dipole = CurrentDipole::new(Vec3::ZERO, Vec3::new(10e-9, 0.0, 0.0));
    let scalp = Vec3::new(sphere.radius, 0.0, 0.0);
    let v_scalp_infinite_uv =
        infinite_medium_potential(&central_dipole, scalp, sphere.conductivity)? * 1e6;
    let v_scalp_sphere_uv = sphere.surface_potential(&central_dipole, scalp)? * 1e6;
    let sphere_amplification = v_scalp_sphere_uv / v_scalp_infinite_uv;

    Ok(Quickstart {
        v_7cm_uv,
        v_scalp_infinite_uv,
        v_scalp_sphere_uv,
        sphere_amplification,
    })
}

fn main() -> Result<(), BioelectricError> {
    let q = run()?;
    println!("Cortical current dipole: p = 10 nA·m in sigma = 0.33 S/m brain tissue");
    println!(
        "  infinite medium at 7 cm:  {:.4} uV (textbook 0.4921 uV)",
        q.v_7cm_uv
    );
    println!(
        "  at R = 9.2 cm (infinite): {:.4} uV",
        q.v_scalp_infinite_uv
    );
    println!(
        "  at R = 9.2 cm (sphere):   {:.4} uV (amplification {:.6}x, textbook 3.000000x)",
        q.v_scalp_sphere_uv, q.sphere_amplification
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 nA*m dipole in 0.33 S/m tissue produces 0.4921 uV at 7 cm along its
    /// axis, and enclosing a central dipole in an insulating head sphere
    /// multiplies its surface potential by exactly 3.
    #[test]
    fn cortical_dipole_and_insulating_sphere_factor_of_three() {
        let q = run().expect("dipole and head sphere parameters are valid");
        let rel_err = (q.v_7cm_uv - 0.4921).abs() / 0.4921;
        assert!(rel_err < 1e-3, "v_7cm_uv = {}", q.v_7cm_uv);
        assert!(q.v_scalp_infinite_uv > 0.0);
        assert!(
            (q.v_scalp_sphere_uv - 3.0 * q.v_scalp_infinite_uv).abs() < 1e-9,
            "sphere = {}, infinite = {}",
            q.v_scalp_sphere_uv,
            q.v_scalp_infinite_uv
        );
        assert!(
            (q.sphere_amplification - 3.0).abs() < 1e-9,
            "amplification = {}",
            q.sphere_amplification
        );
    }
}
