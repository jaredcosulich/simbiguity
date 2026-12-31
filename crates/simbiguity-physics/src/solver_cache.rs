//! Contact impulse cache and impact summary recording for [`crate::solver`].

use alloc::vec::Vec;
use simbiguity_math::Vec3;

use crate::rigid::RigidBody;
use crate::solver::RigidStats;
use crate::vec_inline::{add, scale};

/// Summary of a contact resolved during the last rigid-body step, used by
/// brittle fracture checks and impact audio bridges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactContact {
    /// First rigid body index, or `None` when colliding with the ground or a
    /// static triangle mesh.
    pub body_a: Option<usize>,
    /// Second rigid body index.
    pub body_b: usize,
    /// Index into `World::statics` when `body_a` is a static mesh.
    pub static_index: Option<usize>,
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
                (None, Some((c.key.0 & !STATIC_FLAG) as usize))
            } else {
                (Some(c.a), None)
            };
            cache.last_impacts.push(ImpactContact {
                body_a,
                body_b: c.b,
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
