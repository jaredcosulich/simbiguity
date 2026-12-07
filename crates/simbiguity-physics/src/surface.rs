//! What surfaces are made of, for contact friction: room geometry
//! ([`StaticBody`]) and the rule that turns two surfaces' frictions into
//! a `(μs, μk)` pair ([`pair_friction`]).

use simbiguity_materials::{Finish, DEFAULT_KINETIC_RATIO};
use simbiguity_math::float::sqrt;

use crate::error::PhysicsError;
use crate::mesh_collider::MeshCollider;

/// Room geometry rigid bodies collide with: a triangle mesh that never
/// moves, and what its surface is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct StaticBody {
    /// The triangles.
    pub collider: MeshCollider,
    /// Representative dry static friction coefficient μs of the surface.
    pub friction: f64,
    /// Representative dry kinetic (sliding) friction coefficient μk of the
    /// surface. Defaults to `0.75 × friction` (0.375 for the default 0.5).
    pub friction_kinetic: f64,
    /// Coefficient of restitution of the surface.
    pub restitution: f64,
    /// Catalog material id, if any.
    pub material: Option<&'static str>,
    /// Finish and wetness factor on friction (1 = as catalogued).
    pub friction_scale: f64,
}

impl StaticBody {
    /// Static geometry with static friction 0.5, kinetic friction 0.375
    /// (`0.75 × 0.5`) and restitution 0.3 until told otherwise.
    pub fn new(collider: MeshCollider) -> StaticBody {
        StaticBody {
            collider,
            friction: 0.5,
            friction_kinetic: 0.5 * DEFAULT_KINETIC_RATIO,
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
        let (material, friction, friction_kinetic, scale) = surface_of(id, finish, wetness)?;
        self.material = Some(material);
        self.friction = friction;
        self.friction_kinetic = friction_kinetic;
        self.friction_scale = scale;
        Ok(self)
    }
}

/// Internal lookup shared by [`surface_of`] and [`crate::rigid::RigidBody::made_of`]:
/// returns the catalog material, its dry static and kinetic friction, and the
/// finish/wetness scaling factor.
pub(crate) fn material_surface(
    id: &str,
    finish: Finish,
    wetness: f64,
) -> Result<(&'static simbiguity_materials::Material, f64, f64, f64), PhysicsError> {
    let m = simbiguity_materials::find(id).map_err(|_| PhysicsError::UnknownMaterial)?;
    let dry = m
        .mechanics
        .friction
        .ok_or(PhysicsError::UnknownMaterial)?
        .value;
    let dry_kinetic = m
        .mechanics
        .friction_kinetic
        .map_or(dry * DEFAULT_KINETIC_RATIO, |k| k.value);
    let s = m
        .surface(finish, wetness)
        .map_err(|_| PhysicsError::InvalidParameter)?;
    Ok((m, dry, dry_kinetic, s.friction.map_or(1.0, |f| f / dry)))
}

/// A catalog material's id, its dry static friction μs, its dry kinetic
/// friction μk, and the factor its `finish` and `wetness` put on friction.
pub fn surface_of(
    id: &str,
    finish: Finish,
    wetness: f64,
) -> Result<(&'static str, f64, f64, f64), PhysicsError> {
    let (m, dry, dry_kinetic, scale) = material_surface(id, finish, wetness)?;
    Ok((m.id, dry, dry_kinetic, scale))
}

/// A surface for friction: catalog material id (if any), representative
/// dry static μs, dry kinetic μk, and finish/wetness factor.
pub type SurfaceFriction<'a> = (Option<&'a str>, f64, f64, f64);

/// The static and kinetic friction coefficients `(μs, μk)` between two
/// surfaces.
///
/// If both name catalog materials and a handbook measured that pair, the
/// measured static and kinetic values are used; otherwise each coefficient
/// combines by the geometric mean `√(μa·μb)` (the catalog's rule: a
/// frictionless surface makes a frictionless pair, and a material on itself
/// keeps its own μ). Finish and wetness factors of *both* surfaces then
/// multiply in: a film of water or wax on either side changes the whole
/// interface. Kinetic friction is never allowed to exceed static friction.
pub fn pair_friction(a: SurfaceFriction, b: SurfaceFriction) -> (f64, f64) {
    let pair =
        a.0.zip(b.0)
            .and_then(|(ma, mb)| simbiguity_materials::measured_pair(ma, mb));
    let (base_s, base_k) = match pair {
        Some(p) => (p.mu.value, p.mu_kinetic.value),
        None => (sqrt(a.1 * b.1), sqrt(a.2 * b.2)),
    };
    let scale = a.3 * b.3;
    let mu_s = base_s * scale;
    let mu_k = (base_k * scale).min(mu_s);
    (mu_s, mu_k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a measured value, two surfaces grip with the geometric mean
    /// of their static and kinetic frictions: oak (0.62, 0.48) and pine
    /// (0.40, 0.30) give √(0.62 × 0.40) and √(0.48 × 0.30). A material on
    /// itself keeps its own coefficients, and a frictionless surface makes
    /// a frictionless pair.
    #[test]
    fn pair_friction_uses_the_geometric_mean() {
        let (mu_s, mu_k) = pair_friction(
            (Some("oak"), 0.62, 0.48, 1.0),
            (Some("pine"), 0.40, 0.30, 1.0),
        );
        assert!((mu_s - sqrt(0.248)).abs() < 1e-12);
        assert!((mu_k - sqrt(0.144)).abs() < 1e-12);
        let (same_s, same_k) = pair_friction((None, 0.3, 0.225, 1.0), (None, 0.3, 0.225, 1.0));
        assert!((same_s - 0.3).abs() < 1e-12);
        assert!((same_k - 0.225).abs() < 1e-12);
        assert_eq!(
            pair_friction((None, 0.0, 0.0, 1.0), (None, 0.9, 0.675, 1.0)),
            (0.0, 0.0)
        );
    }

    /// When a handbook measured the pair, that wins for both static and
    /// kinetic: steel on steel was measured at μs = 0.74 and μk = 0.57,
    /// though steel's representative values (0.50, 0.375) would give those.
    #[test]
    fn pair_friction_prefers_a_measured_pair() {
        let (mu_s, mu_k) = pair_friction(
            (Some("steel"), 0.5, 0.375, 1.0),
            (Some("steel"), 0.5, 0.375, 1.0),
        );
        assert!((mu_s - 0.74).abs() < 1e-12);
        assert!((mu_k - 0.57).abs() < 1e-12);
    }

    /// A film of water on either surface changes the whole interface, so
    /// each side's finish-and-wetness factor multiplies into both static
    /// and kinetic coefficients: soaking one side of an oak–pine contact
    /// (factor 0.6) scales both by 0.6.
    #[test]
    fn wetness_on_either_side_scales_the_pair() {
        let (_, pine_dry, pine_kin, wet) = surface_of("pine", Finish::Raw, 1.0).unwrap();
        assert!((pine_dry - 0.40).abs() < 1e-12);
        assert!((pine_kin - 0.30).abs() < 1e-12);
        assert!((wet - 0.6).abs() < 1e-9, "soaked factor {wet}");
        let (mu_s, mu_k) = pair_friction(
            (Some("oak"), 0.62, 0.48, 1.0),
            (Some("pine"), 0.40, 0.30, wet),
        );
        assert!((mu_s - 0.6 * sqrt(0.248)).abs() < 1e-9);
        assert!((mu_k - 0.6 * sqrt(0.144)).abs() < 1e-9);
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
