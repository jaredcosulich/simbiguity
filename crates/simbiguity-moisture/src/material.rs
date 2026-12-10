//! Material properties for a moisture-transport [`crate::Sheet`].

use simbiguity_materials::Material;

use crate::error::MoistureError;

/// Material properties that govern moisture transport in a [`crate::Sheet`].
///
/// Build one directly with [`SheetMaterial::porous`] or
/// [`SheetMaterial::non_porous`], or read it from the shared material catalog
/// via [`SheetMaterial::from_material`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetMaterial {
    /// Open porosity `φ`, `0..1` (`0.0` for non-porous materials).
    pub porosity: f64,
    /// Capillary water sorptivity `S` in `m / √s` (`0.0` for non-porous).
    pub sorptivity: f64,
    /// Saturated volumetric moisture content `θ_sat`, `0..=φ` (`0.0` for
    /// non-porous materials such as glass or metal).
    pub saturated_moisture: f64,
    /// Sheet thickness in metres (sets water volume per unit area and
    /// evaporation timescale).
    pub thickness: f64,
    /// Directional wicking anisotropy `[along_x, along_y]`, both positive.
    /// `[1.0, 1.0]` is isotropic; `[1.8, 1.0]` wicks faster along the `x`
    /// grain direction (such as machine-made paper or wood grain).
    pub grain_anisotropy: [f64; 2],
}

impl SheetMaterial {
    /// Porous sheet properties with validated `porosity`, `sorptivity`
    /// (`m / √s`), `saturated_moisture` (`0 < θ_sat ≤ φ`) and `thickness` (m).
    pub fn porous(
        porosity: f64,
        sorptivity: f64,
        saturated_moisture: f64,
        thickness: f64,
    ) -> Result<SheetMaterial, MoistureError> {
        let m = SheetMaterial {
            porosity,
            sorptivity,
            saturated_moisture,
            thickness,
            grain_anisotropy: [1.0, 1.0],
        };
        m.validate()?;
        Ok(m)
    }

    /// A non-porous surface (such as glass, metal or glazed porcelain) of
    /// `thickness` metres: absorbs zero water into pores; drops bead on top.
    pub fn non_porous(thickness: f64) -> Result<SheetMaterial, MoistureError> {
        let m = SheetMaterial {
            porosity: 0.0,
            sorptivity: 0.0,
            saturated_moisture: 0.0,
            thickness,
            grain_anisotropy: [1.0, 1.0],
        };
        m.validate()?;
        Ok(m)
    }

    /// Builds a [`SheetMaterial`] from an entry in `simbiguity-materials`,
    /// using its cited [`simbiguity_materials::Porous`] block if present or
    /// treating it as non-porous when `material.porous` is `None`.
    pub fn from_material(
        material: &Material,
        thickness: f64,
    ) -> Result<SheetMaterial, MoistureError> {
        match material.porous {
            Some(p) => Self::porous(
                p.porosity.value,
                p.sorptivity.value,
                p.saturated_moisture.value,
                thickness,
            ),
            None => Self::non_porous(thickness),
        }
    }

    /// Returns a copy with directional grain wicking multipliers `[along_x, along_y]`.
    pub fn with_grain_anisotropy(
        mut self,
        along_x: f64,
        along_y: f64,
    ) -> Result<SheetMaterial, MoistureError> {
        if !along_x.is_finite() || along_x <= 0.0 || !along_y.is_finite() || along_y <= 0.0 {
            return Err(MoistureError::InvalidParameter("grain_anisotropy"));
        }
        self.grain_anisotropy = [along_x, along_y];
        Ok(self)
    }

    /// True if this material can absorb liquid water into pores.
    #[inline]
    pub fn is_porous(&self) -> bool {
        self.saturated_moisture > 0.0 && self.sorptivity > 0.0
    }

    /// Validates that every property is finite and within physical bounds.
    pub fn validate(&self) -> Result<(), MoistureError> {
        if !self.porosity.is_finite() || !(0.0..=1.0).contains(&self.porosity) {
            return Err(MoistureError::InvalidParameter("porosity"));
        }
        if !self.sorptivity.is_finite() || self.sorptivity < 0.0 {
            return Err(MoistureError::InvalidParameter("sorptivity"));
        }
        if !self.saturated_moisture.is_finite()
            || self.saturated_moisture < 0.0
            || self.saturated_moisture > self.porosity + 1e-12
        {
            return Err(MoistureError::InvalidParameter("saturated_moisture"));
        }
        if !self.thickness.is_finite() || self.thickness <= 0.0 {
            return Err(MoistureError::InvalidParameter("thickness"));
        }
        if !self.grain_anisotropy[0].is_finite()
            || self.grain_anisotropy[0] <= 0.0
            || !self.grain_anisotropy[1].is_finite()
            || self.grain_anisotropy[1] <= 0.0
        {
            return Err(MoistureError::InvalidParameter("grain_anisotropy"));
        }
        Ok(())
    }
}
