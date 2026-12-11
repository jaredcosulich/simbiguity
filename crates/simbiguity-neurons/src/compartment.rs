//! Compartment geometry and passive/active membrane specifications.

use crate::error::{check_finite, check_positive, NeuronError};
use crate::hh::HhParams;
use core::f64::consts::PI;

/// Membrane dynamics of one compartment in a [`crate::Compartmental`] chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CompartmentKind {
    /// Passive ohmic leak membrane with specific membrane resistance `R_m`
    /// (Ω·cm²) and resting reversal potential `E_rest` (mV).
    Passive {
        /// Specific membrane resistance `R_m` in Ω·cm².
        r_m_ohm_cm2: f64,
        /// Resting reversal potential in mV (e.g. `-65.0`).
        e_rest_mv: f64,
    },
    /// Excitable Hodgkin–Huxley membrane.
    Active(HhParams),
}

/// Geometry and membrane specification for one cylindrical compartment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompartmentSpec {
    /// Compartment length `dx` in µm.
    pub length_um: f64,
    /// Compartment inner diameter `d` in µm.
    pub diameter_um: f64,
    /// Axial cytoplasmic resistivity `R_i` in Ω·cm.
    pub r_i_ohm_cm: f64,
    /// Specific membrane capacitance `C_m` in µF/cm².
    pub c_m_uf_per_cm2: f64,
    /// Passive or active Hodgkin–Huxley membrane dynamics.
    pub kind: CompartmentKind,
}

impl CompartmentSpec {
    /// Builds a passive cylindrical compartment.
    pub const fn passive(
        length_um: f64,
        diameter_um: f64,
        r_i_ohm_cm: f64,
        c_m_uf_per_cm2: f64,
        r_m_ohm_cm2: f64,
        e_rest_mv: f64,
    ) -> Self {
        Self {
            length_um,
            diameter_um,
            r_i_ohm_cm,
            c_m_uf_per_cm2,
            kind: CompartmentKind::Passive {
                r_m_ohm_cm2,
                e_rest_mv,
            },
        }
    }

    /// Builds an active Hodgkin–Huxley cylindrical compartment.
    pub const fn active(length_um: f64, diameter_um: f64, r_i_ohm_cm: f64, hh: HhParams) -> Self {
        Self {
            length_um,
            diameter_um,
            r_i_ohm_cm,
            c_m_uf_per_cm2: hh.c_m_uf_per_cm2,
            kind: CompartmentKind::Active(hh),
        }
    }

    /// Validates all geometric and electrical parameters.
    pub fn validate(&self) -> Result<(), NeuronError> {
        check_positive("length_um", self.length_um)?;
        check_positive("diameter_um", self.diameter_um)?;
        check_positive("r_i_ohm_cm", self.r_i_ohm_cm)?;
        check_positive("c_m_uf_per_cm2", self.c_m_uf_per_cm2)?;
        match self.kind {
            CompartmentKind::Passive {
                r_m_ohm_cm2,
                e_rest_mv,
            } => {
                check_positive("r_m_ohm_cm2", r_m_ohm_cm2)?;
                check_finite("e_rest_mv", e_rest_mv)?;
            }
            CompartmentKind::Active(hh) => {
                hh.validate()?;
            }
        }
        Ok(())
    }

    /// Membrane surface area `pi * d * dx` in cm².
    pub fn area_cm2(&self) -> f64 {
        let d_cm = self.diameter_um * 1e-4;
        let l_cm = self.length_um * 1e-4;
        PI * d_cm * l_cm
    }

    /// Half-compartment axial resistance `R_i * (dx / 2) / (pi * d^2 / 4)` in Ω.
    pub fn half_axial_resistance_ohm(&self) -> f64 {
        let d_cm = self.diameter_um * 1e-4;
        let l_cm = self.length_um * 1e-4;
        (2.0 * self.r_i_ohm_cm * l_cm) / (PI * d_cm * d_cm)
    }

    /// Returns whether this compartment carries active Hodgkin–Huxley channels.
    pub fn is_active(&self) -> bool {
        matches!(self.kind, CompartmentKind::Active(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cylindrical compartment area and half-axial resistance follow exact cylinder geometry.
    #[test]
    fn compartment_geometry_area_and_axial_resistance() {
        let spec = CompartmentSpec::passive(100.0, 10.0, 100.0, 1.0, 20_000.0, -65.0);
        let expected_area = PI * 10.0e-4 * 100.0e-4;
        assert!((spec.area_cm2() - expected_area).abs() < 1e-15);
        let expected_r = (2.0 * 100.0 * 100.0e-4) / (PI * 10.0e-4 * 10.0e-4);
        assert!((spec.half_axial_resistance_ohm() - expected_r).abs() < 1e-6);
        assert!(!spec.is_active());
    }
}
