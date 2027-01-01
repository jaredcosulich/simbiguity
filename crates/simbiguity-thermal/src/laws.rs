//! Thermal laws, unit conversions, link kinds, handles, and I/O types for
//! [`crate::network::ThermalNetwork`].

use alloc::vec::Vec;

use crate::error::{in_range, ThermalError};
pub use crate::fin::{fin_efficiency, pin_fin_heat_watts, pin_fin_tip_kelvin, FinTip};

/// The Stefan–Boltzmann constant σ, W/(m²·K⁴): a perfect black body at
/// temperature `T` kelvin radiates `σ·T⁴` watts from every square metre.
/// CODATA 2018 value (exact since the 2019 SI redefinition).
pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

/// 0 °C in kelvin. Radiation needs absolute temperatures, so the engine
/// works in kelvin throughout; convert at the edges with
/// [`celsius_to_kelvin`] and [`kelvin_to_celsius`].
pub const ZERO_CELSIUS: f64 = 273.15;

/// Degrees Celsius to kelvin: `T_K = T_°C + 273.15`.
pub fn celsius_to_kelvin(celsius: f64) -> f64 {
    celsius + ZERO_CELSIUS
}

/// Kelvin to degrees Celsius: `T_°C = T_K − 273.15`.
pub fn kelvin_to_celsius(kelvin: f64) -> f64 {
    kelvin - ZERO_CELSIUS
}

/// Fourier's law for a flat slab: the heat flow `k·A·ΔT/L` in watts through
/// a slab of conductivity `k` W/(m·K), face area `A` m² and thickness `L` m
/// whose faces differ by `ΔT` kelvin. A 20 cm brick wall (k = 0.72) of
/// 10 m² with 20 K across it conducts 720 W.
pub fn conduction_watts(conductivity: f64, area: f64, thickness: f64, delta_t: f64) -> f64 {
    conductivity * area * delta_t / thickness
}

/// Stefan–Boltzmann: the power `ε·σ·A·T⁴` in watts radiated by a surface of
/// emissivity `ε`, area `A` m² at `T` kelvin. One square metre of black body
/// (ε = 1) at 1000 K, a dull red glow, radiates about 56.7 kW.
pub fn radiated_watts(emissivity: f64, area: f64, kelvin: f64) -> f64 {
    let t2 = kelvin * kelvin;
    emissivity * STEFAN_BOLTZMANN * area * t2 * t2
}

/// A handle to a node, handed out by [`crate::ThermalNetwork::add_mass`] or
/// [`crate::ThermalNetwork::add_boundary`]. Its number is the node's position in
/// [`ThermalState::temperatures`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub(crate) usize);

impl NodeId {
    /// The node's index into [`ThermalState::temperatures`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A handle to a link, handed out by [`crate::ThermalNetwork::link`]. Its number is
/// the link's position in [`ThermalState::flows`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(pub(crate) usize);

impl LinkId {
    /// The link's index into [`ThermalState::flows`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// How a link carries heat between its two nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LinkKind {
    /// Through a solid slab (Fourier's law): conductance `k·A/L`.
    Conduction {
        /// Thermal conductivity `k`, W/(m·K).
        conductivity: f64,
        /// Face area `A`, m².
        area: f64,
        /// Thickness `L` along the heat flow, m.
        thickness: f64,
    },
    /// Between a surface and a moving fluid (Newton's law of cooling):
    /// conductance `h·A`.
    Convection {
        /// Heat-transfer coefficient `h`, W/(m²·K). Still indoor air is
        /// roughly 2–25; wind or a fan pushes it far higher.
        coefficient: f64,
        /// Wetted area `A`, m².
        area: f64,
    },
    /// Radiation from a small surface to large surroundings
    /// (Stefan–Boltzmann): `q = ε·σ·A·(T₁⁴ − T₂⁴)`.
    Radiation {
        /// Emissivity `ε` of the radiating surface, `0..=1`.
        emissivity: f64,
        /// Radiating area `A`, m².
        area: f64,
    },
    /// A plain conductance `G` in W/K, for anything already lumped: a
    /// measured U-value times area, ventilation (`ṁ·c`), or a value carried
    /// straight over from the electrical analogy (`G = 1/R`).
    Conductance(f64),
}

impl LinkKind {
    /// Checks every number is finite and physical.
    pub(crate) fn validate(self) -> Result<LinkKind, ThermalError> {
        match self {
            LinkKind::Conduction {
                conductivity,
                area,
                thickness,
            } => {
                in_range(conductivity, 0.0, f64::MAX, "conductivity")?;
                in_range(area, 0.0, f64::MAX, "area")?;
                in_range(thickness, f64::MIN_POSITIVE, f64::MAX, "thickness")?;
            }
            LinkKind::Convection { coefficient, area } => {
                in_range(coefficient, 0.0, f64::MAX, "convection coefficient")?;
                in_range(area, 0.0, f64::MAX, "area")?;
            }
            LinkKind::Radiation { emissivity, area } => {
                in_range(emissivity, 0.0, 1.0, "emissivity")?;
                in_range(area, 0.0, f64::MAX, "area")?;
            }
            LinkKind::Conductance(g) => {
                in_range(g, 0.0, f64::MAX, "conductance")?;
            }
        }
        Ok(self)
    }

    /// The conductance `G` in W/K between nodes at `t1` and `t2` kelvin, so
    /// that the heat flow from 1 to 2 is `G·(t1 − t2)`. Constant for every
    /// kind except radiation, whose `G = ε·σ·A·(t1² + t2²)(t1 + t2)` grows
    /// steeply with temperature.
    pub fn conductance(self, t1: f64, t2: f64) -> f64 {
        match self {
            LinkKind::Conduction {
                conductivity,
                area,
                thickness,
            } => conductivity * area / thickness,
            LinkKind::Convection { coefficient, area } => coefficient * area,
            LinkKind::Radiation { emissivity, area } => {
                emissivity * STEFAN_BOLTZMANN * area * (t1 * t1 + t2 * t2) * (t1 + t2)
            }
            LinkKind::Conductance(g) => g,
        }
    }

    /// How fast the heat flow from 1 to 2 changes as each end warms, W/K:
    /// `(∂q/∂t1, −∂q/∂t2)`. For a linear link both are just `G`. For
    /// radiation, `q = ε·σ·A·(t1⁴ − t2⁴)` steepens with temperature, so the
    /// slopes are `4·ε·σ·A·t1³` and `4·ε·σ·A·t2³`: the tangent lines Newton's
    /// method follows to find a radiating steady state.
    pub fn slopes(self, t1: f64, t2: f64) -> (f64, f64) {
        match self {
            LinkKind::Radiation { emissivity, area } => {
                let k = 4.0 * emissivity * STEFAN_BOLTZMANN * area;
                (k * t1 * t1 * t1, k * t2 * t2 * t2)
            }
            _ => {
                let g = self.conductance(t1, t2);
                (g, g)
            }
        }
    }

    /// The heat flow in watts from a node at `t1` to a node at `t2` kelvin
    /// (negative when heat flows the other way).
    pub fn heat_flow(self, t1: f64, t2: f64) -> f64 {
        self.conductance(t1, t2) * (t1 - t2)
    }

    /// The thermal resistance `R = 1/G` in K/W at `t1`, `t2`: the thermal
    /// twin of an electrical resistance. Layers in series add their
    /// resistances, just like resistors in series.
    pub fn resistance(self, t1: f64, t2: f64) -> f64 {
        1.0 / self.conductance(t1, t2)
    }
}

/// Everything an observer can read from a thermal network.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThermalState {
    /// Simulated time, s.
    pub time: f64,
    /// Every node's temperature in kelvin, indexed by [`NodeId::index`].
    pub temperatures: Vec<f64>,
    /// Every link's heat flow in watts from its first node to its second,
    /// indexed by [`LinkId::index`], at the current temperatures.
    pub flows: Vec<f64>,
    /// Why the most recent [`simbiguity_core::Simulation::step`] or
    /// [`simbiguity_core::Simulation::apply`] failed, if it did. A failed step
    /// leaves the temperatures unchanged.
    pub last_error: Option<ThermalError>,
}

/// A change requested from outside the network.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThermalInput {
    /// Sets the heat a source pours into a node, W (0 turns it off). A
    /// caller coupling engines passes a bulb's wasted electrical power here.
    SetPower {
        /// The heated node.
        node: NodeId,
        /// Heating power, W (negative for a cooler, such as a fridge coil).
        watts: f64,
    },
    /// Sets a node's temperature, K: moves a boundary (the outdoors cools at
    /// night) or resets a mass (a fresh cup of tea).
    SetTemperature {
        /// The node.
        node: NodeId,
        /// New temperature, K.
        kelvin: f64,
    },
    /// Replaces how a link carries heat (open a window, draw the curtains).
    SetLink {
        /// The link.
        link: LinkId,
        /// Its new kind.
        kind: LinkKind,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fourier's law by hand: a 20 cm brick wall (k = 0.72 W/(m·K)) of 10 m²
    /// with 20 K across it conducts q = k·A·ΔT/L = 720 W.
    #[test]
    fn brick_wall_conducts_seven_hundred_twenty_watts() {
        assert!((conduction_watts(0.72, 10.0, 0.2, 20.0) - 720.0).abs() < 1e-9);
        let brick = LinkKind::Conduction {
            conductivity: 0.72,
            area: 10.0,
            thickness: 0.2,
        };
        assert!((brick.heat_flow(293.15, 273.15) - 720.0).abs() < 1e-9);
    }

    /// Stefan–Boltzmann by hand: one square metre of a perfect black body
    /// (ε = 1) at 1000 K radiates σ·T⁴ ≈ 56 704 W.
    #[test]
    fn blackbody_square_metre_at_1000_k_radiates() {
        let watts = radiated_watts(1.0, 1.0, 1000.0);
        assert!((watts - 56_704.0).abs() < 1.0, "{watts} W");
        let kilowatts = watts / 1000.0;
        assert!((kilowatts - 56.0).abs() < 1.0, "{kilowatts} kW");
    }

    /// Celsius and kelvin differ by exactly 273.15 and the two helpers undo
    /// each other across freezing, boiling, and body temperature.
    #[test]
    fn celsius_and_kelvin_convert_both_ways() {
        assert_eq!(celsius_to_kelvin(0.0), 273.15);
        assert_eq!(celsius_to_kelvin(100.0), 373.15);
        assert_eq!(kelvin_to_celsius(273.15), 0.0);
        assert!((kelvin_to_celsius(celsius_to_kelvin(37.0)) - 37.0).abs() < 1e-12);
    }

    /// Each link kind computes its textbook conductance, with radiation
    /// growing steeply with temperature.
    #[test]
    fn link_kinds_give_their_textbook_conductances() {
        let conduction = LinkKind::Conduction {
            conductivity: 1.0,
            area: 2.0,
            thickness: 0.5,
        };
        assert_eq!(conduction.conductance(0.0, 0.0), 4.0);
        let convection = LinkKind::Convection {
            coefficient: 10.0,
            area: 0.3,
        };
        assert!((convection.conductance(0.0, 0.0) - 3.0).abs() < 1e-12);
        assert_eq!(LinkKind::Conductance(0.7).conductance(1.0, 2.0), 0.7);
        let rad = LinkKind::Radiation {
            emissivity: 1.0,
            area: 1.0,
        };
        let cool = rad.conductance(300.0, 290.0);
        let hot = rad.conductance(1000.0, 290.0);
        assert!(hot > 10.0 * cool);
    }

    /// Radiation link heat flow equals the difference of Stefan–Boltzmann
    /// powers at the two ends.
    #[test]
    fn radiation_link_flow_matches_stefan_boltzmann() {
        let rad = LinkKind::Radiation {
            emissivity: 0.8,
            area: 0.5,
        };
        let expected = radiated_watts(0.8, 0.5, 400.0) - radiated_watts(0.8, 0.5, 300.0);
        assert!((rad.heat_flow(400.0, 300.0) - expected).abs() < 1e-9);
    }

    /// Heat flow runs hot to cold, reverses sign when ends swap, and
    /// resistance is the reciprocal of conductance.
    #[test]
    fn heat_flow_runs_hot_to_cold_and_resistance_is_reciprocal() {
        let g = LinkKind::Conductance(4.0);
        assert_eq!(g.heat_flow(310.0, 300.0), 40.0);
        assert_eq!(g.heat_flow(300.0, 310.0), -40.0);
        assert_eq!(g.resistance(0.0, 0.0), 0.25);
    }

    /// A linear link's slope is its conductance; a radiating link's slopes
    /// are the T⁴ tangents `4·ε·σ·A·T³`.
    #[test]
    fn slopes_are_conductance_or_the_t_to_the_fourth_tangent() {
        assert_eq!(LinkKind::Conductance(2.0).slopes(400.0, 300.0), (2.0, 2.0));
        let rad = LinkKind::Radiation {
            emissivity: 0.5,
            area: 2.0,
        };
        let (k1, k2) = rad.slopes(400.0, 300.0);
        assert!((k1 - 4.0 * STEFAN_BOLTZMANN * 400f64.powi(3)).abs() < 1e-12);
        assert!((k2 - 4.0 * STEFAN_BOLTZMANN * 300f64.powi(3)).abs() < 1e-12);
    }

    /// Links with non-physical parameters are rejected with the offending
    /// parameter name.
    #[test]
    fn link_validation_names_the_bad_number() {
        let bad = |kind: LinkKind| kind.validate().unwrap_err();
        assert_eq!(
            bad(LinkKind::Conduction {
                conductivity: -1.0,
                area: 1.0,
                thickness: 1.0
            }),
            ThermalError::InvalidParameter("conductivity")
        );
        assert_eq!(
            bad(LinkKind::Conduction {
                conductivity: 1.0,
                area: 1.0,
                thickness: 0.0
            }),
            ThermalError::InvalidParameter("thickness")
        );
        assert_eq!(
            bad(LinkKind::Radiation {
                emissivity: 1.5,
                area: 1.0
            }),
            ThermalError::InvalidParameter("emissivity")
        );
        assert_eq!(
            bad(LinkKind::Convection {
                coefficient: 5.0,
                area: -1.0
            }),
            ThermalError::InvalidParameter("area")
        );
        assert_eq!(
            bad(LinkKind::Conductance(f64::NAN)),
            ThermalError::InvalidParameter("conductance")
        );
        assert!(LinkKind::Conductance(0.0).validate().is_ok());
    }
}
