//! Unit tests for `simbiguity-films` covering error validation, Laplace
//! equations, interference helpers, drainage inputs, catenoid edge cases,
//! tetrahedral Plateau geometry, and 2D foam topology & inputs.

use alloc::format;
use alloc::vec;

use simbiguity_colour::spectrum::Spectrum;
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::Vec3;

use crate::drainage::{
    gravity_similarity_thickness, DrainageInput, DrainageParams, DrainingFilm, FilmGeometry,
};
use crate::error::FilmsError;
use crate::foam2d::{von_neumann_rate, Foam2d, Foam2dInput, Foam2dParams};
use crate::interference::{
    film_colour_d65, film_colour_srgb, film_colour_srgb_with_ior, film_reflectance,
    film_reflectance_nm, first_order_peak_thickness, is_black, newton_sequence,
    COMMON_BLACK_FILM_NM, NEWTON_BLACK_FILM_NM, SOAP_FILM_IOR,
};
use crate::laplace::{bubble_pressure, drop_pressure, young_laplace, young_laplace_film};
use crate::minimal::{
    catenoid_area, catenoid_neck_radius, critical_separation_ratio, goldschmidt_ratio,
    two_discs_area, SoapMesh, SoapMeshInput,
};
use crate::plateau::regular_tetrahedron_corners;

/// Verifies error formatting and parameter validation on Laplace helpers.
#[test]
fn laplace_and_error_validation() {
    assert!((drop_pressure(0.072, 0.001).unwrap() - 144.0).abs() < 1e-9);
    assert!((bubble_pressure(0.025, 0.01).unwrap() - 10.0).abs() < 1e-9);
    assert!((young_laplace(0.025, 10.0, 10.0).unwrap() - 0.5).abs() < 1e-9);
    assert!((young_laplace_film(0.025, 10.0, 10.0).unwrap() - 1.0).abs() < 1e-9);

    let err_r = bubble_pressure(0.025, 0.0).unwrap_err();
    assert!(matches!(
        err_r,
        FilmsError::InvalidParameter { name: "radius", .. }
    ));
    assert!(format!("{err_r}").contains("radius"));

    let err_g = drop_pressure(-1.0, 0.01).unwrap_err();
    assert!(matches!(err_g, FilmsError::InvalidParameter { .. }));

    let err_k = young_laplace(0.025, f64::NAN, 1.0).unwrap_err();
    assert!(matches!(
        err_k,
        FilmsError::InvalidParameter { name: "k1", .. }
    ));

    let err_geom = FilmsError::InvalidGeometry {
        name: "cells",
        value: 2,
    };
    assert!(format!("{err_geom}").contains("cells"));
}

/// Verifies Airy interference wrappers, black-film classification, and edge inputs.
#[test]
fn interference_helpers_cover_edge_cases() {
    let d65 = Spectrum::d65();
    let spec = film_reflectance(SOAP_FILM_IOR, 100.0, 1.0);
    assert!(spec.at(550.0).is_finite() && (0.0..=1.0).contains(&spec.at(550.0)));
    assert!((film_reflectance_nm(550.0, SOAP_FILM_IOR, 100.0, 1.0) - spec.at(550.0)).abs() < 1e-6);
    assert_eq!(first_order_peak_thickness(0.0, 1.33), 0.0);

    let c1 = film_colour_srgb(100.0, 1.0, &d65);
    let c2 = film_colour_srgb_with_ior(SOAP_FILM_IOR, 100.0, 1.0, &d65);
    let c3 = film_colour_d65(100.0, 1.0);
    assert_eq!(c1, c2);
    assert_eq!(c1, c3);

    assert!(is_black(0.0));
    assert!(is_black(NEWTON_BLACK_FILM_NM));
    assert!(is_black(COMMON_BLACK_FILM_NM));
    assert!(!is_black(80.0));
    assert!(!is_black(f64::NAN));

    assert!(newton_sequence(-10.0, 10.0).is_empty());
    assert!(newton_sequence(100.0, 0.0).is_empty());
    let seq = newton_sequence(100.0, 25.0);
    assert_eq!(seq.len(), 5);
    assert_eq!(seq[0].0, 0.0);
    assert_eq!(seq[4].0, 100.0);
}

/// Verifies DrainingFilm queries, inputs, colour profiles, rupture, and invalid params.
#[test]
fn drainage_inputs_queries_and_validation() {
    assert_eq!(
        gravity_similarity_thickness(0.0, 1000.0, 9.81, 0.01, 10.0),
        0.0
    );

    let bad = DrainageParams {
        cells: 4,
        ..DrainageParams::default()
    };
    assert!(DrainingFilm::new(bad, 1).is_err());

    let mut film = DrainingFilm::new(DrainageParams::studio_bubble(0.02), 5).unwrap();
    assert!((film.pressure_jump() - 5.0).abs() < 1e-9);
    assert!(film.arclength_m() > 0.06);
    assert!(film.thickness_nm_at(0.0) > 100.0);
    assert!((film.thickness_nm_at(0.0) - film.thickness_at(0.0) * 1.0e9).abs() < 1e-6);
    assert_eq!(film.colour_profile(1.0).len(), film.thickness().len());
    let col = film.colour_at(0.0, 1.0);
    assert!(col.iter().all(|c| c.is_finite() && *c >= 0.0));

    film.apply(DrainageInput::SetEvaporationNmS(12.0));
    film.apply(DrainageInput::SetCapillarySuction(0.08));
    film.apply(DrainageInput::SetMarginalRegeneration(0.02));
    film.apply(DrainageInput::SetRuptureHazard(0.5));
    assert_eq!(film.params().evaporation_nm_s, 12.0);
    assert_eq!(film.params().capillary_suction_s, 0.08);
    assert_eq!(film.params().marginal_regeneration, 0.02);
    assert_eq!(film.params().rupture_hazard_per_s, 0.5);

    film.apply(DrainageInput::Pop);
    assert!(film.ruptured());
    let cap_before = film.cap_thickness_nm();
    film.step(Seconds(1.0));
    assert_eq!(film.cap_thickness_nm(), cap_before);

    let v_film = DrainingFilm::new(
        DrainageParams {
            geometry: FilmGeometry::Vertical { height_m: 0.05 },
            ..DrainageParams::default()
        },
        2,
    )
    .unwrap();
    assert_eq!(v_film.pressure_jump(), 0.0);
}

/// Verifies analytic catenoid boundary cases, SoapMesh::from_parts, snap + re-seed, and Plateau geometry.
#[test]
fn minimal_surface_and_plateau_unit_cases() {
    assert_eq!(catenoid_neck_radius(1.0, 0.0), Some(1.0));
    assert!(catenoid_neck_radius(1.0, 1.5).is_none());
    assert!(catenoid_neck_radius(-1.0, 0.5).is_none());
    assert_eq!(catenoid_area(1.0, 0.0), Some(0.0));
    assert!(catenoid_area(1.0, 1.5).is_none());
    assert_eq!(two_discs_area(0.0), 0.0);
    assert!(critical_separation_ratio() > goldschmidt_ratio());

    // Invalid geometry checks.
    assert!(SoapMesh::catenoid_between_rings(1.0, 1.0, (4, 4)).is_err());
    assert!(SoapMesh::catenoid_between_rings(1.0, 1.0, (16, 2)).is_err());
    assert!(SoapMesh::tetrahedral_frame_with_subdivisions(1.0, 1).is_err());

    // Custom mesh via from_parts.
    let custom = SoapMesh::from_parts(
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.5, 0.5, 0.3),
        ],
        vec![[0, 1, 3], [1, 2, 3], [2, 0, 3]],
        vec![true, true, true, false],
    )
    .unwrap();
    assert_eq!(custom.vertices().len(), 4);
    assert_eq!(custom.triangles().len(), 3);
    assert_eq!(custom.fixed().len(), 4);
    assert!(custom.ring_dimensions().is_none());
    assert!(custom.plateau_angles().is_none());
    assert!(custom.tetrahedral_frame_geometry().is_none());

    // Snap past critical separation then bring rings back together to re-seed.
    let mut cat = SoapMesh::catenoid_between_rings(1.0, 1.4, (24, 12)).unwrap();
    cat.apply(SoapMeshInput::SetRelaxationFactor(0.7));
    cat.relax(1200);
    assert!(cat.pinched());
    cat.set_separation(0.95).unwrap();
    assert!(!cat.pinched());
    assert_eq!(cat.ring_dimensions(), Some((1.0, 0.95)));
    assert!(cat.set_separation(-1.0).is_err());
    cat.apply(SoapMeshInput::SetSeparation(0.9));
    assert_eq!(cat.ring_dimensions(), Some((1.0, 0.9)));

    // Tetrahedron corners are equidistant with the requested edge length.
    let corners = regular_tetrahedron_corners(2.0);
    for i in 0..4 {
        for j in (i + 1)..4 {
            assert!(((corners[i] - corners[j]).length() - 2.0).abs() < 1e-12);
        }
    }
    let tetra = SoapMesh::tetrahedral_frame(1.0).unwrap();
    let (_, _, lines) = tetra.tetrahedral_frame_geometry().unwrap();
    assert_eq!(lines.len(), 4);
}

/// Verifies Foam2d validation, von Neumann helper, Euler topology, and SetKappa input.
#[test]
fn foam2d_validation_and_euler_invariant() {
    assert_eq!(von_neumann_rate(6, 0.2), 0.0);
    assert!(von_neumann_rate(7, 0.2) > 0.0);
    assert!(von_neumann_rate(5, 0.2) < 0.0);
    assert_eq!(von_neumann_rate(5, f64::NAN), 0.0);

    assert!(Foam2d::voronoi(4, 1).is_err());
    assert!(Foam2d::voronoi_with_params(
        16,
        1,
        Foam2dParams {
            relax_iters: 0,
            ..Foam2dParams::default()
        }
    )
    .is_err());

    let mut foam = Foam2d::voronoi(25, 19).unwrap();
    assert_eq!(foam.alive_cell_count(), 25);
    assert!((foam.box_size() - 5.0).abs() < 1e-12);
    assert!((foam.mean_area() - 1.0).abs() < 1e-12);

    // Average number of sides on a periodic 2D torus is strictly 6 by Euler's formula.
    let total_sides: usize = foam
        .cells()
        .iter()
        .filter(|c| c.alive)
        .map(|c| c.sides)
        .sum();
    assert_eq!(total_sides, 6 * foam.alive_cell_count());

    foam.apply(Foam2dInput::SetKappa(0.35));
    assert_eq!(foam.params().kappa, 0.35);
    assert!(!foam.edges().is_empty());
    assert!(!foam.vertices().is_empty());
}
