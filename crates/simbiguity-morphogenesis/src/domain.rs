//! Spatial domain geometries and uniform domain growth.
//!
//! Supports:
//! - [`DomainKind::Plane`]: doubly periodic flat sheet (animal flank / panel).
//! - [`DomainKind::Cylinder`]: periodic around the circumference `y`, zero-flux
//!   Neumann along the axis `x` (straight limb or tail).
//! - [`DomainKind::TaperedCylinder`]: surface of revolution whose circumference
//!   tapers linearly from `base_circumference` at `x = 0` to `tip_circumference`
//!   at `x = length`, discretised with the conservative Laplace–Beltrami
//!   operator (Murray 1981).
//!
//! Optional uniform exponential growth (`growth_rate > 0`) scales physical
//! lengths as `s(t) = exp(growth_rate · t)` and applies the Crampin–Gaffney–Maini
//! (1999) area-dilution term `−2 r u` to both chemical concentrations.

use core::f64::consts::TAU;

use crate::models::{check_non_negative, check_positive};
use crate::MorphogenesisError;

/// Geometric shape and boundary topology of a reaction–diffusion domain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DomainKind {
    /// Doubly periodic flat rectangle (`width_phys × height_phys`).
    Plane {
        /// Physical width along `x`.
        width_phys: f64,
        /// Physical height along `y`.
        height_phys: f64,
    },
    /// Straight cylinder: zero-flux along `x` (`length`), periodic around `y`
    /// (`circumference`).
    Cylinder {
        /// Axial length along `x`.
        length: f64,
        /// Constant circumference around `y`.
        circumference: f64,
    },
    /// Tapering cylinder (animal tail): zero-flux along `x` (`length`),
    /// periodic around `y` with circumference tapering linearly from base to
    /// tip.
    TaperedCylinder {
        /// Axial length along `x`.
        length: f64,
        /// Circumference at the base (`x = 0`).
        base_circumference: f64,
        /// Circumference at the tip (`x = length`).
        tip_circumference: f64,
    },
}

/// Complete domain specification: grid resolution, geometry, and growth rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Domain {
    /// Grid columns along `x` (`>= 2`).
    pub width: usize,
    /// Grid rows along `y` (`>= 2`).
    pub height: usize,
    /// Physical geometry and boundary conditions.
    pub kind: DomainKind,
    /// Uniform exponential growth rate `r >= 0` (`s(t) = exp(r t)`).
    pub growth_rate: f64,
}

impl Domain {
    /// Creates a doubly periodic flat plane with uniform grid spacing `dx`.
    pub fn plane(width: usize, height: usize, dx: f64) -> Result<Self, MorphogenesisError> {
        validate_dims(width, height)?;
        let dx = check_positive("dx", dx)?;
        Ok(Self {
            width,
            height,
            kind: DomainKind::Plane {
                width_phys: (width as f64) * dx,
                height_phys: (height as f64) * dx,
            },
            growth_rate: 0.0,
        })
    }

    /// Creates a doubly periodic flat plane with explicit physical extents.
    pub fn plane_extents(
        width: usize,
        height: usize,
        width_phys: f64,
        height_phys: f64,
    ) -> Result<Self, MorphogenesisError> {
        validate_dims(width, height)?;
        Ok(Self {
            width,
            height,
            kind: DomainKind::Plane {
                width_phys: check_positive("width_phys", width_phys)?,
                height_phys: check_positive("height_phys", height_phys)?,
            },
            growth_rate: 0.0,
        })
    }

    /// Creates a straight cylinder of given `length` and `circumference`.
    pub fn cylinder(
        width: usize,
        height: usize,
        length: f64,
        circumference: f64,
    ) -> Result<Self, MorphogenesisError> {
        validate_dims(width, height)?;
        Ok(Self {
            width,
            height,
            kind: DomainKind::Cylinder {
                length: check_positive("length", length)?,
                circumference: check_positive("circumference", circumference)?,
            },
            growth_rate: 0.0,
        })
    }

    /// Creates a tapering cylinder (tail) whose circumference varies linearly
    /// from `base_circumference` at `x = 0` to `tip_circumference` at `x = length`.
    pub fn tapered_cylinder(
        width: usize,
        height: usize,
        length: f64,
        base_circumference: f64,
        tip_circumference: f64,
    ) -> Result<Self, MorphogenesisError> {
        validate_dims(width, height)?;
        Ok(Self {
            width,
            height,
            kind: DomainKind::TaperedCylinder {
                length: check_positive("length", length)?,
                base_circumference: check_positive("base_circumference", base_circumference)?,
                tip_circumference: check_positive("tip_circumference", tip_circumference)?,
            },
            growth_rate: 0.0,
        })
    }

    /// Returns a copy of this domain with uniform exponential growth rate `r >= 0`.
    pub fn with_growth_rate(mut self, growth_rate: f64) -> Result<Self, MorphogenesisError> {
        self.growth_rate = check_non_negative("growth_rate", growth_rate)?;
        Ok(self)
    }

    /// Total cell count `width * height`.
    #[inline]
    pub fn len(&self) -> usize {
        self.width * self.height
    }

    /// Always `false` for validated domains (`width >= 2 && height >= 2`).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Whether the `x` axis wraps periodically (`true` only on [`DomainKind::Plane`]).
    #[inline]
    pub fn periodic_x(&self) -> bool {
        matches!(self.kind, DomainKind::Plane { .. })
    }

    /// Physical extent along `x` at growth scale `scale`.
    #[inline]
    pub fn length_x(&self, scale: f64) -> f64 {
        let base = match self.kind {
            DomainKind::Plane { width_phys, .. } => width_phys,
            DomainKind::Cylinder { length, .. } | DomainKind::TaperedCylinder { length, .. } => {
                length
            }
        };
        base * scale
    }

    /// Axial cell spacing `Δx` at growth scale `scale`.
    #[inline]
    pub fn dx(&self, scale: f64) -> f64 {
        self.length_x(scale) / (self.width as f64)
    }

    /// Physical circumference / height at column `x_idx` (`0..width`) and
    /// growth scale `scale`.
    #[inline]
    pub fn circumference_at_col(&self, x_idx: usize, scale: f64) -> f64 {
        let base = match self.kind {
            DomainKind::Plane { height_phys, .. } => height_phys,
            DomainKind::Cylinder { circumference, .. } => circumference,
            DomainKind::TaperedCylinder {
                base_circumference,
                tip_circumference,
                ..
            } => {
                let frac = if self.width <= 1 {
                    0.0
                } else {
                    (x_idx as f64) / ((self.width - 1) as f64)
                };
                base_circumference + (tip_circumference - base_circumference) * frac
            }
        };
        base * scale
    }

    /// Local cylinder radius `r(x) = C(x) / (2π)` at column `x_idx`.
    #[inline]
    pub fn radius_at_col(&self, x_idx: usize, scale: f64) -> f64 {
        self.circumference_at_col(x_idx, scale) / TAU
    }

    /// Circumferential/vertical cell spacing `Δy` at column `x_idx` and growth
    /// scale `scale`.
    #[inline]
    pub fn dy_at_col(&self, x_idx: usize, scale: f64) -> f64 {
        self.circumference_at_col(x_idx, scale) / (self.height as f64)
    }

    /// Smallest cell spacing `min(Δx, min_i Δy_i)` at growth scale `scale`,
    /// used to compute the explicit diffusion CFL bound.
    pub fn min_spacing(&self, scale: f64) -> f64 {
        let dx = self.dx(scale);
        let min_c = match self.kind {
            DomainKind::Plane { height_phys, .. } => height_phys * scale,
            DomainKind::Cylinder { circumference, .. } => circumference * scale,
            DomainKind::TaperedCylinder {
                base_circumference,
                tip_circumference,
                ..
            } => {
                let c = if base_circumference < tip_circumference {
                    base_circumference
                } else {
                    tip_circumference
                };
                c * scale
            }
        };
        let min_dy = min_c / (self.height as f64);
        if dx < min_dy {
            dx
        } else {
            min_dy
        }
    }
}

fn validate_dims(width: usize, height: usize) -> Result<(), MorphogenesisError> {
    if width < 2 || height < 2 {
        return Err(MorphogenesisError::InvalidGridDimensions { width, height });
    }
    Ok(())
}
