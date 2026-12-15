//! # Soap Films and Bubbles quickstart
//!
//! Computes thin-film peak reflectance, bubble Laplace pressure, relaxes a
//! catenoid between two coaxial rings, and coarsens a 2D Voronoi foam.
//!
//! ```text
//! cargo run -p simbiguity-films --example films_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_films::{
    bubble_pressure, catenoid_neck_radius, first_order_peak_thickness, DrainageParams,
    DrainingFilm, FilmsError, Foam2d, SoapMesh, SOAP_FILM_IOR,
};

fn run() -> Result<(f64, f64, f64, usize), FilmsError> {
    let peak_nm = first_order_peak_thickness(550.0, SOAP_FILM_IOR);
    let dp_pa = bubble_pressure(0.025, 0.02)?;

    let mut film = DrainingFilm::new(DrainageParams::studio_bubble(0.03), 1)?;
    film.step(Seconds(10.0));

    let mut mesh = SoapMesh::catenoid_between_rings(1.0, 1.0, (48, 24))?;
    mesh.relax(200);
    let neck = mesh.neck_radius();
    let _analytic = catenoid_neck_radius(1.0, 1.0).unwrap_or(0.0);

    let mut foam = Foam2d::voronoi(25, 7)?;
    foam.step(Seconds(0.5));
    Ok((peak_nm, dp_pa, neck, foam.alive_cell_count()))
}

fn main() -> Result<(), FilmsError> {
    let (peak_nm, dp_pa, neck, alive) = run()?;
    println!(
        "simbiguity-films quickstart: peak = {peak_nm:.2} nm, Δp = {dp_pa:.2} Pa, catenoid neck = {neck:.4}, foam cells = {alive}"
    );
    Ok(())
}
