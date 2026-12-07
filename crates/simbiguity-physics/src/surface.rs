//! What surfaces are made of, for contact friction: room geometry
//! ([`StaticBody`]) and the rule that turns two surfaces' frictions into
//! one coefficient for the pair ([`pair_friction`]).

use simbiguity_materials::Finish;
use simbiguity_math::float::sqrt;

use crate::error::PhysicsError;
use crate::mesh_collider::MeshCollider;

/// Room geometry rigid bodies collide with: a triangle mesh that never
/// moves, and what its surface is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct StaticBody {
    /// The triangles.
    pub collider: MeshCollider,
    /// Representative dry friction coefficient of the surface.
    pub friction: f64,
    /// Coefficient of restitution of the surface.
    pub restitution: f64,
    /// Catalog material id, if any.
    pub material: Option<&'static str>,
    /// Finish and wetness factor on friction (1 = as catalogued).
    pub friction_scale: f64,
}

impl StaticBody {
    /// Static geometry with friction 0.5 and restitution 0.3 until told
    /// otherwise.
    pub fn new(collider: MeshCollider) -> StaticBody {
        StaticBody {
            collider,
            friction: 0.5,
            restitution: 0.3,
            material: None,
            friction_scale: 1.0,
        }
    }

    /// The same geometry surfaced in catalog material `id`, with `finish`
    /// and `wetness` (0 dry … 1 soaked).
    pub fn made_of(
        mut self,
        id: &str,
        finish: Finish,
        wetness: f64,
    ) -> Result<StaticBody, PhysicsError> {
        let (material, friction, scale) = surface_of(id, finish, wetness)?;
        self.material = Some(material);
        self.friction = friction;
        self.friction_scale = scale;
        Ok(self)
    }
}

/// A catalog material's id, its dry friction, and the factor its
/// `finish` and `wetness` put on that friction.
pub fn surface_of(
    id: &str,
    finish: Finish,
    wetness: f64,
) -> Result<(&'static str, f64, f64), PhysicsError> {
    let m = simbiguity_materials::find(id).map_err(|_| PhysicsError::UnknownMaterial)?;
    let dry = m
        .mechanics
        .friction
        .ok_or(PhysicsError::UnknownMaterial)?
        .value;
    let s = m
        .surface(finish, wetness)
        .map_err(|_| PhysicsError::InvalidParameter)?;
    Ok((m.id, dry, s.friction.map_or(1.0, |f| f / dry)))
}

/// A surface for friction: catalog material id (if any), representative
/// dry μ, and finish/wetness factor.
pub type SurfaceFriction<'a> = (Option<&'a str>, f64, f64);

/// The friction coefficient between two surfaces.
///
/// If both name catalog materials and a handbook measured that pair, the
/// measured value is used; otherwise the geometric mean `√(μa·μb)` of the
/// two representative values (the catalog's rule: a frictionless surface
/// makes a frictionless pair, and a material on itself keeps its own μ).
/// Finish and wetness factors of *both* surfaces then multiply in: a film
/// of water or wax on either side changes the whole interface.
pub fn pair_friction(a: SurfaceFriction, b: SurfaceFriction) -> f64 {
    let base = match (a.0, b.0) {
        (Some(ma), Some(mb)) => simbiguity_materials::measured_pair(ma, mb)
            .map(|p| p.mu.value)
            .unwrap_or_else(|| sqrt(a.1 * b.1)),
        _ => sqrt(a.1 * b.1),
    };
    base * a.2 * b.2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a measured value, two surfaces grip with the geometric mean
    /// of their frictions: 0.62 (oak) and 0.40 (pine) give
    /// √(0.62 × 0.40) = 0.498. A material on itself keeps its own μ, and a
    /// frictionless surface makes a frictionless pair.
    #[test]
    fn pair_friction_uses_the_geometric_mean() {
        let oak_pine = pair_friction((Some("oak"), 0.62, 1.0), (Some("pine"), 0.40, 1.0));
        assert!((oak_pine - sqrt(0.248)).abs() < 1e-12);
        assert!((pair_friction((None, 0.3, 1.0), (None, 0.3, 1.0)) - 0.3).abs() < 1e-12);
        assert_eq!(pair_friction((None, 0.0, 1.0), (None, 0.9, 1.0)), 0.0);
    }

    /// When a handbook measured the pair, that wins: steel on steel was
    /// measured at 0.74, though steel's representative 0.5 would give 0.5.
    #[test]
    fn pair_friction_prefers_a_measured_pair() {
        let mu = pair_friction((Some("steel"), 0.5, 1.0), (Some("steel"), 0.5, 1.0));
        assert!((mu - 0.74).abs() < 1e-12);
    }

    /// A film of water on either surface changes the whole interface, so
    /// each side's finish-and-wetness factor multiplies in: soaking one
    /// side of an oak–pine contact (factor 0.6) gives 0.6 × 0.498 = 0.299.
    #[test]
    fn wetness_on_either_side_scales_the_pair() {
        let (_, pine_dry, wet) = surface_of("pine", Finish::Raw, 1.0).unwrap();
        assert!((pine_dry - 0.40).abs() < 1e-12);
        assert!((wet - 0.6).abs() < 1e-9, "soaked factor {wet}");
        let mu = pair_friction((Some("oak"), 0.62, 1.0), (Some("pine"), 0.40, wet));
        assert!((mu - 0.6 * sqrt(0.248)).abs() < 1e-9);
    }

    /// Asking for a material the catalog does not have is an error, not a
    /// silent default friction.
    #[test]
    fn unknown_material_is_an_error() {
        assert_eq!(
            surface_of("unobtainium", Finish::Raw, 0.0),
            Err(PhysicsError::UnknownMaterial)
        );
    }
}
