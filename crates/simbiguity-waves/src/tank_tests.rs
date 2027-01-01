//! Unit and acceptance tests for [`Tank`], [`DoubleSlit`], and
//! [`fringe_spacing`].

use super::*;
use simbiguity_core::Simulation;

/// The plan's textbook setup: λ = 2 cm, slits d = 10 cm apart, screen
/// L = 1 m behind them, eight cells per wavelength.
fn young(courant: f64) -> DoubleSlit {
    DoubleSlit {
        wavelength: 0.02,
        separation: 0.1,
        slit_width: 0.01,
        screen_distance: 1.0,
        half_height: 0.3,
        cells_per_wavelength: 8.0,
        courant,
    }
}

/// A small still tank: 1 m square, 5 cm cells, no sponge.
fn small(courant: f64) -> Result<Tank, WaveError> {
    Tank::new(TankParams {
        width: 1.0,
        height: 1.0,
        spacing: 0.05,
        wave_speed: 1.0,
        dt: courant * 0.05,
        absorbing_width: 0.0,
    })
}

/// The acceptance test for interference. Young's formula says bright
/// fringes are λL/d = 0.02 × 1 / 0.1 = 0.20 m apart. We run the ripple
/// tank until the ripples have settled into a steady pattern, average the
/// brightness on the screen for two wave periods, and measure the gap
/// between bright fringes. It must be within 3% of 0.20 m.
#[test]
fn double_slit_fringe_spacing() {
    let setup = young(0.6);
    assert!((setup.predicted_spacing() - 0.2).abs() < 1e-12);
    let mut tank = setup.build().unwrap_or_else(|e| panic!("{e}"));
    while tank.time() < setup.settle_time() {
        tank.advance();
    }
    tank.reset_intensity();
    let period = setup.wavelength / DoubleSlit::WAVE_SPEED;
    let end = tank.time() + 2.0 * period;
    while tank.time() < end {
        tank.advance();
    }
    let profile = tank.screen(setup.screen_x()).unwrap_or_default();
    let measured = fringe_spacing(&profile, tank.params().spacing).unwrap_or(f64::NAN);
    assert!((measured - 0.2).abs() <= 0.006, "measured {measured} m");
}

/// The acceptance test for stability. The tank's nine-point scheme is
/// stable up to a Courant number of √3/2 ≈ 0.866. Asking for 0.9 must
/// return a `CflViolated` error naming both numbers, never a tank whose
/// water explodes into noise. Exactly at the limit is still allowed.
#[test]
fn cfl_violation_is_an_error() {
    // Plan: 1 = an error is returned (0 would be a tank that blows up).
    let refused = u8::from(young(0.9).build().is_err());
    assert_eq!(refused, 1);
    match young(0.9).build() {
        Err(WaveError::CflViolated { courant, limit }) => {
            assert!((courant - 0.9).abs() < 1e-9);
            assert_eq!(limit, TANK_CFL_LIMIT);
        }
        other => panic!("expected a CFL error, got {other:?}"),
    }
    assert!(small(TANK_CFL_LIMIT).is_ok());
}

/// √3/2 is the limit because a checkerboard (+1, −1, +1, …) is the
/// pattern that changes fastest from cell to cell. Just under the limit a
/// checkerboard keeps its size; that is what "stable" means here.
#[test]
fn a_checkerboard_stays_bounded_at_the_limit() {
    let mut tank = small(TANK_CFL_LIMIT * 0.999).unwrap_or_else(|e| panic!("{e}"));
    let nx = tank.nx();
    for j in 1..tank.ny() - 1 {
        for i in 1..nx - 1 {
            let v = if (i + j) % 2 == 0 { 1e-3 } else { -1e-3 };
            tank.cur[j * nx + i] = v;
            tank.prev[j * nx + i] = v;
        }
    }
    for _ in 0..2000 {
        tank.advance();
    }
    let biggest = tank.field().iter().fold(0.0_f64, |m, u| m.max(u.abs()));
    assert!(biggest < 1e-2, "grew to {biggest}");
}

/// Grid sizes come from width/spacing + 1: a 1 m tank with 5 cm cells is
/// 21 × 21. The point (0.5, 0.25) lies in cell (10, 5); a point outside
/// the tank has no cell.
#[test]
fn cells_are_found_from_positions() {
    let tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((tank.nx(), tank.ny()), (21, 21));
    assert_eq!(tank.cell_at(0.5, 0.25), Ok((10, 5)));
    assert_eq!(tank.cell_at(2.0, 0.5), Err(WaveError::OutOfBounds));
}

/// A line source drives every open cell of its column except the
/// border rows, so in a 21-cell-tall tank with no walls it adds 19
/// sources, all at x = 0.25 m (column 5).
#[test]
fn a_line_source_fills_its_column() {
    let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
    tank.add_line_source(0.25, 2.0, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(tank.sources().len(), 19);
    assert!(tank.sources().iter().all(|s| s.i == 5));
    assert!(tank.add_line_source(0.25, 0.0, 1.0).is_err());
}

/// The double-slit layout: the barrier sits behind a sponge five
/// wavelengths deep plus 2.5 wavelengths of room for the source, so with
/// λ = 2 cm it is at 0.10 + 0.05 = 0.15 m, and the screen L = 1 m beyond.
#[test]
fn double_slit_layout_puts_the_barrier_after_the_sponge() {
    let setup = young(0.6);
    assert!((setup.barrier_x() - 0.15).abs() < 1e-12);
    assert!((setup.screen_x() - 1.15).abs() < 1e-12);
}

/// A barrier with one slit is wall everywhere along its column except
/// the gap: at 5 cm cells, a 10 cm slit centred on y = 0.5 opens the three
/// cells at 0.45, 0.50 and 0.55.
#[test]
fn a_barrier_leaves_its_slit_open() {
    let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
    tank.add_barrier(0.5, &[0.5], 0.1)
        .unwrap_or_else(|e| panic!("{e}"));
    let walls = tank.walls();
    let nx = tank.nx();
    let open: Vec<usize> = walls
        .chunks_exact(nx)
        .enumerate()
        .filter_map(|(j, row)| (!row[10]).then_some(j))
        .collect();
    assert_eq!(open, [9, 10, 11]);
}

/// Wall cells hold the water still: even with a source driving right
/// beside it, a wall cell stays exactly zero.
#[test]
fn walls_hold_the_water_still() {
    let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
    tank.add_wall(0.55, 0.0, 0.6, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    tank.add_point_source(0.5, 0.5, 2.0, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    for _ in 0..200 {
        tank.advance();
    }
    assert_eq!(tank.field()[10 * 21 + 11], 0.0);
    assert!(tank.field()[10 * 21 + 9].abs() > 0.0);
}

/// `fringe_spacing` on a hand-made screen: bright peaks at samples 2, 6
/// and 10 of a profile sampled every 0.05 m are 4 samples = 0.2 m apart.
/// With only two peaks there is no middle fringe to measure around.
#[test]
fn fringe_spacing_on_a_hand_made_profile() {
    let profile = [
        0.0, 0.5, 1.0, 0.5, 0.0, 0.5, 1.0, 0.5, 0.0, 0.5, 1.0, 0.5, 0.0,
    ];
    let s = fringe_spacing(&profile, 0.05).unwrap_or(f64::NAN);
    assert!((s - 0.2).abs() < 1e-12, "{s}");
    assert_eq!(fringe_spacing(&[0.0, 1.0, 0.0, 1.0, 0.0], 0.05), None);
    assert_eq!(fringe_spacing(&[0.0; 8], 0.05), None);
}

/// `Calm` stops every source and stills the water, but walls stay.
#[test]
fn calm_stills_the_tank() {
    let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
    tank.add_wall(0.1, 0.1, 0.1, 0.1)
        .unwrap_or_else(|e| panic!("{e}"));
    tank.apply(TankInput::PointSource {
        x: 0.5,
        y: 0.5,
        frequency: 2.0,
        amplitude: 1.0,
    });
    for _ in 0..50 {
        tank.advance();
    }
    tank.apply(TankInput::Calm);
    assert!(tank.sources().is_empty());
    assert!(tank.field().iter().all(|u| *u == 0.0));
    assert!(tank.walls()[2 * 21 + 2]);
}

/// `drop_impulse` raises a smooth circular bump centred at `(x, y)` that
/// starts from rest and expands symmetrically outward on subsequent steps,
/// while rejecting out-of-bounds centres and non-positive radii.
#[test]
fn drop_impulse_launches_symmetric_ring_and_validates_inputs() {
    let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        tank.drop_impulse(5.0, 0.5, 0.1, 0.02),
        Err(WaveError::OutOfBounds)
    );
    assert!(matches!(
        tank.drop_impulse(0.5, 0.5, 0.0, 0.02),
        Err(WaveError::InvalidParameter(_))
    ));
    assert!(matches!(
        tank.drop_impulse(0.5, 0.5, 0.1, f64::NAN),
        Err(WaveError::InvalidParameter(_))
    ));

    tank.drop_impulse(0.5, 0.5, 0.15, 0.05)
        .unwrap_or_else(|e| panic!("{e}"));
    let centre_idx = 10 * 21 + 10;
    let initial_centre = tank.field()[centre_idx];
    assert!(
        (initial_centre - 0.05).abs() < 1e-12,
        "expected peak 0.05 at centre, got {initial_centre}"
    );
    // Symmetric neighbours equidistant from centre match
    assert!((tank.field()[10 * 21 + 12] - tank.field()[10 * 21 + 8]).abs() < 1e-12);
    assert!((tank.field()[12 * 21 + 10] - tank.field()[8 * 21 + 10]).abs() < 1e-12);

    for _ in 0..8 {
        tank.advance();
    }
    // Centre subsides as the circular wave expands symmetrically outward
    assert!(tank.field()[centre_idx] < initial_centre);
    assert!((tank.field()[10 * 21 + 13] - tank.field()[10 * 21 + 7]).abs() < 1e-12);
    assert!((tank.field()[13 * 21 + 10] - tank.field()[7 * 21 + 10]).abs() < 1e-12);
}

/// `add_circular_rim` encloses a symmetric circular drum whose interior cell
/// count matches `π a² / h²` within 1%, zeros any pre-existing water outside
/// the rim, and refuses non-positive radii or rims that do not fit.
#[test]
fn add_circular_rim_counts_interior_cells_and_validates_bounds() {
    let mut tank = Tank::new(TankParams {
        width: 1.0,
        height: 1.0,
        spacing: 0.005,
        wave_speed: 1.0,
        dt: 0.0025,
        absorbing_width: 0.0,
    })
    .unwrap_or_else(|e| panic!("{e}"));

    assert!(matches!(
        tank.add_circular_rim(0.5, 0.5, 0.0),
        Err(WaveError::InvalidParameter(_))
    ));
    assert!(matches!(
        tank.add_circular_rim(0.5, 0.5, -0.1),
        Err(WaveError::InvalidParameter(_))
    ));
    assert_eq!(
        tank.add_circular_rim(0.5, 0.5, 0.55),
        Err(WaveError::OutOfBounds)
    );
    assert_eq!(
        tank.add_circular_rim(0.2, 0.5, 0.3),
        Err(WaveError::OutOfBounds)
    );
    assert_eq!(
        tank.add_circular_rim(f64::NAN, 0.5, 0.2),
        Err(WaveError::OutOfBounds)
    );

    let radius = 0.45;
    tank.add_circular_rim(0.5, 0.5, radius)
        .unwrap_or_else(|e| panic!("{e}"));

    let nx = tank.nx();
    let ny = tank.ny();
    let walls = tank.walls();
    let open_cells = walls.iter().filter(|&&w| !w).count();
    let expected = core::f64::consts::PI * radius * radius / (0.005 * 0.005);
    let rel_err = (open_cells as f64 - expected).abs() / expected;
    assert!(
        rel_err < 0.01,
        "open cell count {open_cells} deviates from π a²/h² = {expected:.1} by {:.3}%",
        rel_err * 100.0
    );

    // 8-fold symmetry: reflection across x, y, and the main diagonal matches.
    for j in 0..ny {
        for i in 0..nx {
            let w = walls[j * nx + i];
            assert_eq!(w, walls[j * nx + (nx - 1 - i)], "x-symmetry at ({i},{j})");
            assert_eq!(w, walls[(ny - 1 - j) * nx + i], "y-symmetry at ({i},{j})");
            assert_eq!(w, walls[i * nx + j], "diagonal symmetry at ({i},{j})");
        }
    }
}
