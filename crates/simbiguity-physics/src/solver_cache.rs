//! Contact impulse cache and impact summary recording for [`crate::solver`].

use alloc::vec::Vec;
use simbiguity_math::Vec3;

use crate::id::{BodyId, StaticBodyId};
use crate::rigid::RigidBody;
use crate::solver::RigidStats;
use crate::vec_inline::{add, scale};

/// Summary of a contact resolved during the last rigid-body step, used by
/// brittle fracture checks and impact audio bridges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactContact {
    /// First rigid body handle, or `None` when colliding with the ground or a
    /// static triangle mesh.
    pub body_a: Option<BodyId>,
    /// Second rigid body handle.
    pub body_b: BodyId,
    /// Handle into `World::statics` when `body_a` is a static mesh.
    pub static_index: Option<StaticBodyId>,
    /// World-space contact point (m).
    pub point: Vec3,
    /// Contact normal pointing from A toward B (unit vector).
    pub normal: Vec3,
    /// Total normal impulse across the manifold in this step (N·s).
    pub impulse: f64,
    /// Peak normal closing speed before contact resolution (m/s, `>= 0`).
    pub approach_speed: f64,
    /// Step duration `dt` (s).
    pub dt: f64,
}

/// Contact impulses remembered from the last step, for warm starting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContactCache {
    pub(crate) entries: Vec<CacheEntry>,
    /// What the last step did.
    pub stats: RigidStats,
    /// Active contact impulses solved during the last step.
    pub last_impacts: Vec<ImpactContact>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CacheEntry {
    pub(crate) key: (u32, u32, u32),
    /// The contact normal (A toward B), so the next step can keep the
    /// contact on the side it started on.
    pub(crate) normal: Vec3,
    /// (contact point in body B's frame, normal impulse).
    pub(crate) points: Vec<(Vec3, f64)>,
    /// Patch friction impulse (world) and torsional friction impulse.
    pub(crate) friction: Vec3,
    pub(crate) twist: f64,
    /// Whether the contact was stuck (`μs`) or sliding (`μk`) at the end of
    /// the step.
    pub(crate) stuck: bool,
}

/// Key for "the infinite ground" in a contact key.
pub(crate) const GROUND_KEY: u32 = u32::MAX;
/// Flag marking a static collider index in a contact key.
pub(crate) const STATIC_FLAG: u32 = 1 << 31;

/// Records resolved impacts, sorted warm-start cache entries, and step
/// statistics into `cache` at the end of a rigid-body step.
#[cfg_attr(not(target_arch = "wasm32"), inline(never))]
pub(crate) fn record_impacts_and_cache(
    bodies: &[RigidBody],
    constraints: &[crate::impulse::Constraint],
    swept: usize,
    caught: usize,
    dt: f64,
    cache: &mut ContactCache,
) {
    cache.last_impacts.clear();
    for c in constraints {
        let mut total_impulse = 0.0;
        let mut max_approach = 0.0_f64;
        let mut weighted_point = Vec3::ZERO;
        let mut weight_sum = 0.0;
        for p in c.points() {
            let imp = p.max_lambda_n.max(p.lambda_n);
            total_impulse += imp;
            max_approach = max_approach.max(-p.approach);
            let wp = bodies[c.b].to_world(p.local_b);
            let w = imp.max(1e-12);
            weighted_point = add(weighted_point, scale(wp, w));
            weight_sum += w;
        }
        if total_impulse > 0.0 && weight_sum > 0.0 {
            let (body_a, static_index) = if c.key.0 == GROUND_KEY {
                (None, None)
            } else if c.key.0 & STATIC_FLAG != 0 {
                (None, Some(StaticBodyId((c.key.0 & !STATIC_FLAG) as usize)))
            } else {
                (Some(BodyId(c.a)), None)
            };
            cache.last_impacts.push(ImpactContact {
                body_a,
                body_b: BodyId(c.b),
                static_index,
                point: scale(weighted_point, 1.0 / weight_sum),
                normal: c.normal,
                impulse: total_impulse,
                approach_speed: max_approach,
                dt,
            });
        }
    }

    let mut entries: Vec<CacheEntry> = constraints
        .iter()
        .map(|c| CacheEntry {
            key: c.key,
            normal: c.normal,
            points: c.points().iter().map(|p| (p.local_b, p.lambda_n)).collect(),
            friction: add(scale(c.t1, c.patch.lambda.0), scale(c.t2, c.patch.lambda.1)),
            twist: c.patch.lambda_twist,
            stuck: c.stuck,
        })
        .collect();
    #[cfg(not(target_arch = "wasm32"))]
    if !entries.windows(2).all(|w| w[0].key <= w[1].key) {
        simbiguity_core::sort::heapsort_by(&mut entries, |a, b| a.key.cmp(&b.key));
    }
    #[cfg(target_arch = "wasm32")]
    simbiguity_core::sort::heapsort_by(&mut entries, |a, b| a.key.cmp(&b.key));
    cache.entries = entries;
    cache.stats = RigidStats {
        awake: bodies
            .iter()
            .filter(|b| !b.kinematic && !b.sleeping)
            .count(),
        sleeping: bodies.iter().filter(|b| b.sleeping).count(),
        manifolds: constraints.len(),
        points: constraints.iter().map(|c| c.points().len()).sum(),
        swept,
        caught,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::ManifoldPoint;
    use crate::impulse::{new_constraint_from_slice, Constraint};

    fn make_constraint(a: usize, b: usize, key: (u32, u32, u32), impulse: f64) -> Constraint {
        let mp = [ManifoldPoint {
            point: Vec3::ZERO,
            separation: 0.0,
        }];
        let mut c = new_constraint_from_slice(a, b, key, Vec3::Y, &mp, (0.5, 0.4), 0.2);
        c.points[0].local_a = Vec3::ZERO;
        c.points[0].local_b = Vec3::ZERO;
        c.points[0].normal_mass = 1.0;
        c.points[0].lambda_n = impulse;
        c.points[0].max_lambda_n = impulse;
        c.points[0].approach = -2.5;
        c
    }

    /// `record_impacts_and_cache` populates typed `BodyId` and `StaticBodyId`
    /// handles for ground, static-mesh, and body-body impacts, and ignores
    /// zero-impulse constraints.
    #[test]
    fn record_impacts_assigns_typed_body_and_static_handles() {
        let b0 = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::Y).unwrap();
        let b1 =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 2.0, 0.0)).unwrap();
        let bodies = [b0, b1];

        let ground_c = make_constraint(2, 0, (GROUND_KEY, 0, 0), 1.5);
        let static_c = make_constraint(2, 1, (STATIC_FLAG | 3, 1, 0), 2.0);
        let pair_c = make_constraint(0, 1, (0, 1, 0), 0.75);
        let zero_c = make_constraint(0, 1, (0, 1, 1), 0.0);

        let mut cache = ContactCache::default();
        record_impacts_and_cache(
            &bodies,
            &[ground_c, static_c, pair_c, zero_c],
            2,
            1,
            1.0 / 60.0,
            &mut cache,
        );

        assert_eq!(cache.last_impacts.len(), 3);

        assert_eq!(cache.last_impacts[0].body_a, None);
        assert_eq!(cache.last_impacts[0].body_b, BodyId(0));
        assert_eq!(cache.last_impacts[0].static_index, None);

        assert_eq!(cache.last_impacts[1].body_a, None);
        assert_eq!(cache.last_impacts[1].body_b, BodyId(1));
        assert_eq!(cache.last_impacts[1].static_index, Some(StaticBodyId(3)));

        assert_eq!(cache.last_impacts[2].body_a, Some(BodyId(0)));
        assert_eq!(cache.last_impacts[2].body_b, BodyId(1));
        assert_eq!(cache.last_impacts[2].static_index, None);

        assert_eq!(cache.stats.swept, 2);
        assert_eq!(cache.stats.caught, 1);
    }
}
