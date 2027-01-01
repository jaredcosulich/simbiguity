//! Material parameters and Lamé-constant conversions for volumetric soft bodies.

use simbiguity_materials::Material as CatalogMaterial;

use crate::error::PhysicsError;

/// Material parameters driving a [`crate::SoftBody`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoftBodyMaterial {
    /// Density ρ, kg/m³.
    pub density: f64,
    /// Young's modulus `E`, Pa.
    pub youngs_modulus: f64,
    /// Poisson's ratio `ν`, in `[0, 0.4995]`.
    pub poisson_ratio: f64,
    /// Loss factor `η` (dimensionless damping hint).
    pub loss_factor: f64,
    /// Optional von Mises yield strength `σ_y`, Pa (`None` for purely elastic
    /// materials such as rubber).
    pub yield_strength: Option<f64>,
    /// Maximum accumulated equivalent plastic strain per tetrahedron (default `0.5`).
    pub max_plastic_strain: f64,
    /// Surface friction coefficient for contacts (`0..=1`).
    pub friction: f64,
}

impl SoftBodyMaterial {
    /// Constructs a custom soft-body material, checking all physical ranges.
    pub fn new(
        density: f64,
        youngs_modulus: f64,
        poisson_ratio: f64,
        loss_factor: f64,
        yield_strength: Option<f64>,
    ) -> Result<Self, PhysicsError> {
        if !positive(density) || !positive(youngs_modulus) {
            return Err(PhysicsError::InvalidParameter);
        }
        if !poisson_ratio.is_finite() || !(0.0..0.4999).contains(&poisson_ratio) {
            return Err(PhysicsError::InvalidParameter);
        }
        if !loss_factor.is_finite() || loss_factor < 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        if let Some(sy) = yield_strength {
            if !positive(sy) {
                return Err(PhysicsError::InvalidParameter);
            }
        }
        Ok(Self {
            density,
            youngs_modulus,
            poisson_ratio,
            loss_factor,
            yield_strength,
            max_plastic_strain: 0.5,
            friction: 0.5,
        })
    }

    /// Reads density, Young's modulus, Poisson's ratio, loss factor, friction
    /// and optional yield strength from a catalog [`CatalogMaterial`].
    pub fn from_material(mat: &CatalogMaterial) -> Result<Self, PhysicsError> {
        let el = mat.mechanics.elastic.ok_or(PhysicsError::UnknownMaterial)?;
        let mut out = Self::new(
            mat.mechanics.density.value,
            el.youngs_modulus.value,
            el.poisson_ratio.value,
            el.loss_factor.value,
            el.yield_strength.map(|c| c.value),
        )?;
        if let Some(mu) = mat.mechanics.friction {
            out.friction = mu.value.clamp(0.0, 1.0);
        }
        Ok(out)
    }

    /// Looks up a catalog material by id (e.g. `"rubber"`, `"copper"`, `"steel"`).
    pub fn from_catalog(id: &str) -> Result<Self, PhysicsError> {
        let mat = simbiguity_materials::find(id).map_err(|_| PhysicsError::UnknownMaterial)?;
        Self::from_material(mat)
    }

    /// Shifted stable neo-Hookean shear modulus `μ_s = μ = E / (2(1 + ν))`.
    #[inline]
    pub fn mu(&self) -> f64 {
        self.youngs_modulus / (2.0 * (1.0 + self.poisson_ratio))
    }

    /// First Lamé parameter `λ = Eν / ((1 + ν)(1 − 2ν))`.
    #[inline]
    pub fn lambda(&self) -> f64 {
        self.youngs_modulus * self.poisson_ratio
            / ((1.0 + self.poisson_ratio) * (1.0 - 2.0 * self.poisson_ratio))
    }

    /// Shifted stable neo-Hookean first Lamé parameter `λ_s = λ + μ`.
    #[inline]
    pub fn lambda_stable(&self) -> f64 {
        self.lambda() + self.mu()
    }

    /// Hydrostatic rest offset `γ = 1 + μ / λ_s` so rest stress is zero.
    #[inline]
    pub fn gamma(&self) -> f64 {
        1.0 + self.mu() / self.lambda_stable()
    }
}

#[inline]
pub(crate) fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}
