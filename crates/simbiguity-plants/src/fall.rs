//! Falling leaves, autorotating maple samaras, and ballistic seed dispersal.
//!
//! - **Falling leaves ([`FallingPlate`])**: 2.5D rigid plate governed by the
//!   quasi-steady lift, drag, added-mass, and Kirchhoff-torque model of
//!   Andersen, Pesavento & Wang (2005, *J. Fluid Mech.* 541, 65–90; Pesavento
//!   & Wang 2004, *Phys. Rev. Lett.* 93, 144501). Whether a leaf flutters
//!   side to side or tumbles end over end emerges directly from its
//!   dimensionless moment of inertia
//!   `I* = (8 / 3π) · (ρ_s / ρ_f) · (h / l) · (1 + (h / l)²)`.
//! - **Autorotating samaras ([`Samara`])**: single-winged maple seeds (*Acer*)
//!   whose steady descent speed and spin rate follow from blade-element
//!   momentum (BEM) balance across the swept rotor disc at the measured stable
//!   coning angle (Norberg 1973, *Biol. Rev.* 48, 561–596; Azuma & Yasuda
//!   1989, *J. Theor. Biol.* 138, 23–53).
//! - **Seed dispersal ([`ballistic_dispersal_distance`])**: ballistic downwind
//!   travel `x = H · U / v_t` plus batch stepping through [`FallField`], which
//!   implements [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`].
//!
//! Pure `#![no_std]` with `alloc`, zero external dependencies, deterministic
//! bit-for-bit across native and WebAssembly builds.

mod field;
mod plate;
mod samara;

#[cfg(test)]
mod tests;

use core::f64::consts::PI;

use simbiguity_math::float::sqrt;

pub use field::{FallField, FallInput, FallSnapshot, FallState};
pub use plate::{FallingPlate, FallingRegime};
pub use samara::{samara_descent_speed, Samara};

/// Standard gravitational acceleration at sea level, m/s².
pub const GRAVITY_M_S2: f64 = 9.806_65;

/// Approximate critical dimensionless moment of inertia `I*` separating
/// fluttering (`I* < I*_c`) from end-over-end tumbling (`I* > I*_c`) in the
/// Andersen, Pesavento & Wang (2005) falling-plate phase diagram.
pub const APW_FLUTTER_TUMBLE_I_STAR: f64 = 0.45;

/// Measured stable coning angle of an autorotating *Acer* (maple) samara
/// above the horizontal plane (~20°; Norberg 1973; Azuma & Yasuda 1989).
pub const MAPLE_SAMARA_CONING_RAD: f64 = 20.0 * PI / 180.0;

/// Steady-state broadside terminal velocity `v_t = sqrt(2 m g / (ρ C_d A))` (m/s)
/// of a falling flat plate or leaf with mass `mass_kg`, planform area `area_m2`,
/// broadside drag coefficient `drag_coeff`, in air of density `air_density_kg_m3`.
///
/// Returns `0.0` if any argument is non-finite or non-positive.
pub fn terminal_velocity_broadside(
    mass_kg: f64,
    area_m2: f64,
    drag_coeff: f64,
    air_density_kg_m3: f64,
) -> f64 {
    if !(mass_kg.is_finite()
        && mass_kg > 0.0
        && area_m2.is_finite()
        && area_m2 > 0.0
        && drag_coeff.is_finite()
        && drag_coeff > 0.0
        && air_density_kg_m3.is_finite()
        && air_density_kg_m3 > 0.0)
    {
        return 0.0;
    }
    sqrt((2.0 * mass_kg * GRAVITY_M_S2) / (air_density_kg_m3 * drag_coeff * area_m2))
}

/// Ballistic downwind seed-dispersal distance `x = H · U / v_t` (metres) for a
/// seed released at height `release_height_m` into horizontal wind `wind_speed_m_s`
/// descending at steady speed `descent_speed_m_s`.
///
/// Returns `0.0` if `descent_speed_m_s <= 0` or any input is non-finite, or if
/// `release_height_m <= 0`.
pub fn ballistic_dispersal_distance(
    release_height_m: f64,
    wind_speed_m_s: f64,
    descent_speed_m_s: f64,
) -> f64 {
    if !(release_height_m.is_finite()
        && release_height_m > 0.0
        && wind_speed_m_s.is_finite()
        && descent_speed_m_s.is_finite()
        && descent_speed_m_s > 0.0)
    {
        return 0.0;
    }
    release_height_m * wind_speed_m_s / descent_speed_m_s
}
