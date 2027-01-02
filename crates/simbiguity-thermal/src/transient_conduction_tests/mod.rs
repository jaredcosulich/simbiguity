//! Transient one-dimensional conduction verification for [`crate::ThermalNetwork`].
//!
//! Checks a chain of equal brick cells joined by [`crate::LinkKind::Conduction`]
//! against exact analytical solutions from Incropera, DeWitt, Bergman &
//! Lavine, *Fundamentals of Heat and Mass Transfer*, §5.5, §5.7, §5.9 and
//! Carslaw & Jaeger, *Conduction of Heat in Solids*, §2.6:
//!
//! - [`semi_infinite`]: semi-infinite solid with sudden surface temperature
//!   change (`θ = erf(η)` and surface flux `q″ = k·(T_s − T_i) / √(π·α·t)`).
//! - [`bi_one_wall`]: plane wall with surface convection at `Bi = h·L/k = 1`
//!   (centre `θ₀`, surface `θ_s`, and fractional energy transfer `Q/Q₀`).
//! - [`periodic_surface`]: semi-infinite solid under a periodic daily surface
//!   temperature swing (`e^{−x/δ}` damping, `(x/δ)/ω` lag, and `π/4` surface
//!   heat-flux lead).

use alloc::vec::Vec;

use simbiguity_core::Seconds;
use simbiguity_materials::find;

use crate::materials::{heat_capacity_of_volume, wall};
use crate::network::{LinkId, NodeId, ThermalNetwork};

pub(super) const BRICK: &str = "brick";
pub(super) const WALL_LENGTH: f64 = 1.0;
pub(super) const WALL_AREA: f64 = 1.0;
pub(super) const FO_CELL: f64 = 0.25;

/// Linearly interpolates a cell-centred profile `values` (cell `i` at
/// `(i + 0.5) * dx`) at depth `x` (m).
pub(super) fn interpolate_cell_profile(values: &[f64], dx: f64, x: f64) -> f64 {
    let pos = x / dx - 0.5;
    let idx = pos.floor() as usize;
    let frac = pos - idx as f64;
    values[idx] * (1.0 - frac) + values[idx + 1] * frac
}

/// Brick thermal conductivity `k` (W/(m·K)) and thermal diffusivity
/// `α = k/(ρ·c)` (m²/s) from the shared material catalog.
pub(super) fn brick_properties() -> (f64, f64) {
    let m = find(BRICK).unwrap();
    let k = m.heat.conductivity.value;
    let rho_c = m.mechanics.density.value * m.heat.specific_heat.value;
    (k, k / rho_c)
}

/// Uniform `n_cells`-cell brick conduction chain ready for boundary links and
/// backward-Euler time stepping at fixed cell Fourier number `FO_CELL`.
pub(super) struct BrickWallChain {
    pub(super) net: ThermalNetwork,
    pub(super) cells: Vec<NodeId>,
    pub(super) dx: f64,
    pub(super) cell_cap: f64,
    pub(super) conductivity: f64,
    pub(super) alpha: f64,
}

impl BrickWallChain {
    /// Adds a fixed-temperature surface boundary at `surface_temp` (K) linked to
    /// cell `0` through a half-cell brick slab (`0.5 * dx`).
    pub(super) fn attach_half_cell_surface(&mut self, surface_temp: f64) -> (NodeId, LinkId) {
        let surface = self.net.add_boundary(surface_temp).unwrap();
        let link = self
            .net
            .link(
                surface,
                self.cells[0],
                wall(BRICK, WALL_AREA, 0.5 * self.dx).unwrap(),
            )
            .unwrap();
        (surface, link)
    }

    /// Steps the network at `Fo_cell = α·Δt/Δx² = 0.25` to target wall Fourier
    /// number `fo = α·t/L²`.
    pub(super) fn step_to_fourier(&mut self, fo: f64) {
        let n = self.cells.len();
        let dt = FO_CELL * self.dx * self.dx / self.alpha;
        let steps = ((fo * (n * n) as f64) / FO_CELL).round() as usize;
        for _ in 0..steps {
            self.net.try_step(Seconds(dt)).unwrap();
        }
    }
}

/// Builds an `n_cells`-cell brick chain of length `WALL_LENGTH` and cross-section
/// `WALL_AREA`, initially at `initial_temp` (K), with adjacent cells joined by
/// `wall(BRICK, WALL_AREA, dx)`.
pub(super) fn build_brick_wall_chain(n_cells: usize, initial_temp: f64) -> BrickWallChain {
    let (conductivity, alpha) = brick_properties();
    let dx = WALL_LENGTH / n_cells as f64;
    let cell_cap = heat_capacity_of_volume(BRICK, WALL_AREA * dx).unwrap();

    let mut net = ThermalNetwork::new();
    let mut cells = Vec::with_capacity(n_cells);
    for _ in 0..n_cells {
        cells.push(net.add_mass(cell_cap, initial_temp).unwrap());
    }
    for pair in cells.windows(2) {
        net.link(pair[0], pair[1], wall(BRICK, WALL_AREA, dx).unwrap())
            .unwrap();
    }

    BrickWallChain {
        net,
        cells,
        dx,
        cell_cap,
        conductivity,
        alpha,
    }
}

/// Verifies `interpolate_cell_profile` hits exact cell centres and interpolates
/// linearly at midpoints and arbitrary fractional positions across non-unit `dx`.
#[test]
fn interpolate_cell_profile_samples_centres_and_fractions() {
    let values = [10.0, 20.0, 50.0, 90.0];
    let dx = 0.2;
    assert!((interpolate_cell_profile(&values, dx, 0.1) - 10.0).abs() < 1e-12);
    assert!((interpolate_cell_profile(&values, dx, 0.3) - 20.0).abs() < 1e-12);
    assert!((interpolate_cell_profile(&values, dx, 0.2) - 15.0).abs() < 1e-12);
    assert!((interpolate_cell_profile(&values, dx, 0.35) - 27.5).abs() < 1e-12);
    assert!((interpolate_cell_profile(&values, dx, 0.6) - 70.0).abs() < 1e-12);
}

/// Verifies `attach_half_cell_surface` creates a boundary at the requested
/// temperature whose half-cell link carries twice an interior link's conductance.
#[test]
fn attach_half_cell_surface_uses_half_cell_conductance() {
    let mut chain = build_brick_wall_chain(10, 300.0);
    let (surface, link) = chain.attach_half_cell_surface(310.0);
    assert!((chain.net.temperature(surface).unwrap() - 310.0).abs() < 1e-12);
    let expected_flux = chain.conductivity * WALL_AREA * 10.0 / (0.5 * chain.dx);
    let actual_flux = chain.net.flow(link).unwrap();
    assert!((actual_flux - expected_flux).abs() < 1e-9);
}

mod bi_one_wall;
mod periodic_surface;
mod semi_infinite;
