//! The answer: every node's voltage and every component's current and power.

use alloc::vec::Vec;

use crate::diagnostics::CircuitIssue;
use crate::netlist::{ComponentId, NodeId};

/// The solved state of a circuit.
///
/// **Sign conventions.** For a battery, [`Solution::current`] is the current
/// it delivers out of its `+` terminal (positive while discharging) and
/// [`Solution::power`] the power it delivers to the rest of the circuit. For
/// every other component, current flows from terminal `a` to terminal `b`
/// and power is what the component absorbs.
#[derive(Debug, Clone, PartialEq)]
pub struct Solution {
    pub(crate) node_voltages: Vec<Option<f64>>,
    pub(crate) across: Vec<Option<f64>>,
    pub(crate) currents: Vec<f64>,
    pub(crate) powers: Vec<f64>,
    pub(crate) energies: Vec<f64>,
    pub(crate) brightness: Vec<Option<f64>>,
    pub(crate) kelvins: Vec<Option<f64>>,
    pub(crate) newton_iterations: usize,
}

impl Solution {
    /// Voltage of `node` relative to ground, or `None` if the node is in a
    /// floating piece of the circuit.
    pub fn node_voltage(&self, node: NodeId) -> Option<f64> {
        self.node_voltages[node.0]
    }

    /// Voltage of terminal `a` minus terminal `b` (a battery's terminal
    /// voltage), or `None` if the component is floating.
    pub fn voltage_across(&self, c: ComponentId) -> Option<f64> {
        self.across[c.0]
    }

    /// Current through the component, in amps (see the sign conventions).
    ///
    /// A loop made *only* of wires carries an undetermined circulating
    /// current; such a loop's share is reported as zero.
    pub fn current(&self, c: ComponentId) -> f64 {
        self.currents[c.0]
    }

    /// Power in watts: delivered by a battery, absorbed by anything else.
    pub fn power(&self, c: ComponentId) -> f64 {
        self.powers[c.0]
    }

    /// Energy stored in the component, in joules.
    pub fn energy(&self, c: ComponentId) -> f64 {
        self.energies[c.0]
    }

    /// A bulb's brightness, `P_actual / P_rated` clamped to `0..=1`
    /// (`0` for a blown bulb). `None` if the component is not a bulb.
    pub fn brightness(&self, c: ComponentId) -> Option<f64> {
        self.brightness[c.0]
    }

    /// A tungsten bulb's filament temperature in kelvin, or `None` if the
    /// component is not a tungsten bulb. A DC solve gives the temperature it
    /// settles at; a time step gives its temperature at the end of the step.
    /// A blown filament sits at room temperature. Feed it to a blackbody
    /// colour function to see the glow: orange when dim, white when bright.
    pub fn filament_kelvin(&self, c: ComponentId) -> Option<f64> {
        self.kelvins[c.0]
    }

    /// Currents for a BJT `(I_c, I_b, I_e)` and operating region.
    pub fn bjt_currents_and_region(
        &self,
        placed: &crate::netlist::Placed,
    ) -> Option<((f64, f64, f64), &'static str)> {
        if let crate::component::Component::Bjt {
            polarity,
            saturation_amps,
            beta_f,
            beta_r,
        } = placed.component
        {
            let vc = self.node_voltage(placed.a)?;
            let vb = self.node_voltage(placed.b)?;
            let ve = self.node_voltage(placed.c?)?;

            let (v_be, v_bc) = match polarity {
                crate::component::Polarity::Npn => (vb - ve, vb - vc),
                crate::component::Polarity::Pnp => (ve - vb, vc - vb),
            };

            let vt = 0.025852;
            let exp_be = simbiguity_math::float::exp(v_be / vt);
            let exp_bc = simbiguity_math::float::exp(v_bc / vt);

            let mut i_c =
                saturation_amps * (exp_be - exp_bc) - (saturation_amps / beta_r) * (exp_bc - 1.0);
            let mut i_b = (saturation_amps / beta_f) * (exp_be - 1.0)
                + (saturation_amps / beta_r) * (exp_bc - 1.0);

            if polarity == crate::component::Polarity::Pnp {
                i_c = -i_c;
                i_b = -i_b;
            }

            let i_e = -(i_c + i_b);

            let region = match (v_be > 0.4, v_bc > 0.4) {
                (false, false) => "Cutoff",
                (true, false) => "Active",
                (true, true) => "Saturation",
                (false, true) => "Reverse",
            };

            Some(((i_c, i_b, i_e), region))
        } else {
            None
        }
    }

    /// Number of Newton-Raphson iterations taken to solve the circuit.
    pub fn newton_iterations(&self) -> usize {
        self.newton_iterations
    }
}

/// Everything [`crate::Circuit::solve`] found: a solution when one exists,
/// and every issue worth telling the learner about.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub(crate) solution: Option<Solution>,
    pub(crate) issues: Vec<CircuitIssue>,
}

impl Analysis {
    /// The solution, or `None` when a fatal issue (see
    /// [`CircuitIssue::is_fatal`]) prevents one.
    pub fn solution(&self) -> Option<&Solution> {
        self.solution.as_ref()
    }

    /// Issues found, fatal ones first, blown bulbs last.
    pub fn issues(&self) -> &[CircuitIssue] {
        &self.issues
    }

    /// Bulbs that are blown in this solution.
    pub fn blown_bulbs(&self) -> impl Iterator<Item = ComponentId> + '_ {
        self.issues.iter().filter_map(|i| match i {
            CircuitIssue::BulbBlown { bulb } => Some(*bulb),
            _ => None,
        })
    }
}
