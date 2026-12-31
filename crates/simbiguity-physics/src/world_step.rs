//! Declared fixed substeps and the frame-stepping loop for [`World`].

use alloc::vec::Vec;

use simbiguity_math::vec::Vec3;

use crate::error::PhysicsError;
use crate::id::ParticleId;
use crate::solver::{ContactCache, ImpactContact};
use crate::world::World;
use crate::world_joints::BodyPush;

/// Fixed, declared number of substeps executed per [`World::step`] call.
///
/// Choosing `1`, `2`, `4`, or `8` substeps splits each frame `dt` into equal
/// slices `h = dt / n` and runs the full stepping loop (forces, particles,
/// cloth, rigid-body contacts and continuous collision, fracture, and
/// continuum subsystems) `n` times in fixed order. Because the count is
/// declared rather than adaptive, repeated runs for a given choice are
/// bit-identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Substeps {
    /// One full step of `dt` per frame (default).
    #[default]
    One = 1,
    /// Two equal substeps of `dt / 2` per frame.
    Two = 2,
    /// Four equal substeps of `dt / 4` per frame.
    Four = 4,
    /// Eight equal substeps of `dt / 8` per frame.
    Eight = 8,
}

impl Substeps {
    /// The declared substep count as a `usize` (`1`, `2`, `4`, or `8`).
    pub const fn count(self) -> usize {
        self as usize
    }

    /// Converts a raw substep count (`1`, `2`, `4`, or `8`) into [`Substeps`].
    ///
    /// Returns [`PhysicsError::InvalidParameter`] for any other count so only
    /// the declared fixed substep counts can be chosen.
    pub const fn from_count(n: usize) -> Result<Self, PhysicsError> {
        match n {
            1 => Ok(Self::One),
            2 => Ok(Self::Two),
            4 => Ok(Self::Four),
            8 => Ok(Self::Eight),
            _ => Err(PhysicsError::InvalidParameter),
        }
    }
}

/// Aggregates per-substep rigid contact impacts and CCD counters across a
/// multi-substep frame so callers inspecting [`World::contacts`] see every
/// impact and catch from the full frame.
struct SubstepContactAccum {
    impacts: Vec<ImpactContact>,
    swept: usize,
    caught: usize,
}

impl SubstepContactAccum {
    fn new() -> Self {
        Self {
            impacts: Vec::new(),
            swept: 0,
            caught: 0,
        }
    }

    fn record(&mut self, contacts: &ContactCache) {
        self.impacts.extend(contacts.last_impacts.iter().copied());
        self.swept = self.swept.max(contacts.stats.swept);
        self.caught += contacts.stats.caught;
    }

    fn finish(self, contacts: &mut ContactCache) {
        contacts.last_impacts = self.impacts;
        contacts.stats.swept = self.swept;
        contacts.stats.caught = self.caught;
    }
}

impl World {
    /// The declared fixed substep count executed per [`World::step`] call.
    pub const fn substeps(&self) -> Substeps {
        self.substeps
    }

    /// Sets the declared fixed substep count (`1`, `2`, `4`, or `8`) executed
    /// per [`World::step`] call.
    pub fn set_substeps(&mut self, substeps: Substeps) {
        self.substeps = substeps;
    }

    /// Returns this world configured with the declared fixed substep count.
    pub fn with_substeps(mut self, substeps: Substeps) -> Self {
        self.substeps = substeps;
        self
    }

    /// Validates `dt` and executes one frame using the declared [`World::substeps`]
    /// count (`1`, `2`, `4`, or `8` fixed substeps of `dt / n`).
    pub fn step(&mut self, dt: f64) -> Result<(), PhysicsError> {
        if dt.is_nan() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        #[cfg(feature = "fracture")]
        self.fracture_events.clear();
        self.impacts.clear();

        let body_pushes = self.queued_body_pushes();
        let active_pushes = self.process_inputs();

        let substeps = self.substeps.count();
        let h = dt / substeps as f64;
        let start_time = self.time;
        let mut old_diffs = Vec::with_capacity(self.rods.len());
        let mut accum = (substeps > 1).then(SubstepContactAccum::new);

        for sub in 0..substeps {
            if sub > 0 {
                self.time = start_time + sub as f64 * h;
            }
            if let Err(err) = self.step_substep(h, &active_pushes, &body_pushes, &mut old_diffs) {
                self.time = start_time;
                return Err(err);
            }
            if let Some(acc) = accum.as_mut() {
                acc.record(&self.contacts);
            }
        }

        if let Some(acc) = accum {
            acc.finish(&mut self.contacts);
        }
        self.time = start_time + dt;

        Ok(())
    }

    fn step_substep(
        &mut self,
        h: f64,
        active_pushes: &[(ParticleId, Vec3)],
        body_pushes: &[BodyPush],
        old_diffs: &mut Vec<Vec3>,
    ) -> Result<(), PhysicsError> {
        let t = self.time;
        self.apply_forces(active_pushes, t);

        old_diffs.clear();
        for r in &self.rods {
            old_diffs.push(
                self.particles[r.p2.index()].position - self.particles[r.p1.index()].position,
            );
        }

        self.integrate_particles(h, old_diffs, active_pushes);

        crate::collide::resolve_collisions_with_impacts(
            &mut self.particles,
            &self.ground,
            h,
            self.gravity.acceleration.length(),
            Some(&mut self.impacts),
        );

        #[cfg(feature = "cloth")]
        for c in &mut self.cloths {
            c.step(h, self.gravity.acceleration)?;
        }

        // Pushes on rigid bodies land after every force pass (Verlet runs
        // `apply_forces` twice, and each pass resets the bodies' loads).
        self.apply_body_pushes(body_pushes);

        crate::solver::step_with_ropes(
            &mut self.bodies,
            &self.statics,
            self.ground.as_ref(),
            h,
            &self.rigid,
            &mut self.contacts,
            &mut self.joints,
            &mut self.hands,
            &mut self.couplings,
            &mut self.ropes,
        );

        #[cfg(feature = "fracture")]
        self.process_fractures();

        #[cfg(any(feature = "softbody", feature = "granular"))]
        self.step_continuum_subsystems(h)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constraints::Ground;
    use crate::forces::{Drive, DriveKind};
    use crate::rigid::RigidBody;
    use crate::world::PhysicsInput;

    /// Verifies `Substeps::default()` is `One` and each variant reports its
    /// exact declared count (`1`, `2`, `4`, `8`).
    #[test]
    fn substeps_count_and_default() {
        assert_eq!(Substeps::default(), Substeps::One);
        assert_eq!(Substeps::One.count(), 1);
        assert_eq!(Substeps::Two.count(), 2);
        assert_eq!(Substeps::Four.count(), 4);
        assert_eq!(Substeps::Eight.count(), 8);
    }

    /// Verifies `Substeps::from_count` accepts only the declared fixed choices
    /// (`1`, `2`, `4`, `8`) and rejects every other count with
    /// `PhysicsError::InvalidParameter`.
    #[test]
    fn substeps_from_count_accepts_declared_values_and_rejects_others() {
        assert_eq!(Substeps::from_count(1), Ok(Substeps::One));
        assert_eq!(Substeps::from_count(2), Ok(Substeps::Two));
        assert_eq!(Substeps::from_count(4), Ok(Substeps::Four));
        assert_eq!(Substeps::from_count(8), Ok(Substeps::Eight));

        for invalid in [0, 3, 5, 6, 7, 9, 12, 16, usize::MAX] {
            assert_eq!(
                Substeps::from_count(invalid),
                Err(PhysicsError::InvalidParameter),
                "substep count {invalid} must be rejected"
            );
        }
    }

    /// Verifies `World::substeps`, `World::with_substeps`, and
    /// `World::set_substeps` default to `One` and update the declared count.
    #[test]
    fn world_substeps_accessors_and_builder() {
        let w = World::new();
        assert_eq!(w.substeps(), Substeps::One);

        let mut w = w.with_substeps(Substeps::Four);
        assert_eq!(w.substeps(), Substeps::Four);

        w.set_substeps(Substeps::Eight);
        assert_eq!(w.substeps(), Substeps::Eight);

        w.set_substeps(Substeps::Two);
        assert_eq!(w.substeps(), Substeps::Two);
    }

    /// Verifies `RigidBody::with_ccd` enables and disables the small-and-fast
    /// continuous collision flag on a body.
    #[test]
    fn rigid_body_with_ccd_sets_and_clears_flag() {
        let default_body = RigidBody::new_sphere(0.05, 0.01, Vec3::Y).unwrap();
        assert!(!default_body.ccd);

        let enabled = default_body.with_ccd(true);
        assert!(enabled.ccd);

        let disabled = enabled.with_ccd(false);
        assert!(!disabled.ccd);
    }

    /// Verifies `World::step` rejects zero, negative, and NaN timesteps
    /// without mutating `World::time`, even when configured with multiple
    /// substeps.
    #[test]
    fn world_step_rejects_invalid_dt_without_advancing_time() {
        let mut w = World::new().with_substeps(Substeps::Four);
        w.time = 1.25;
        for bad_dt in [0.0, -1.0 / 60.0, f64::NAN] {
            assert_eq!(w.step(bad_dt), Err(PhysicsError::InvalidTimeStep));
            assert_eq!(w.time(), 1.25);
        }
    }

    /// Verifies that one frame of `dt` with `Substeps::Four` produces the
    /// exact same motion as four consecutive frames of `dt / 4` with
    /// `Substeps::One` on a coupled particle-spring and falling rigid-body
    /// scene.
    #[test]
    fn world_step_four_substeps_matches_four_quarter_steps() {
        let build = |substeps| {
            let mut w = World::new().with_substeps(substeps);
            w.ground = Some(Ground {
                y: 0.0,
                restitution: 0.3,
                friction: 0.5,
            });
            let p0 = w.add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), true).unwrap();
            let p1 = w
                .add_particle(0.5, Vec3::new(0.4, 1.4, 0.0), false)
                .unwrap();
            w.add_spring(p0, p1, 0.5, 40.0, 0.2).unwrap();
            let body = RigidBody::new_box(
                0.045,
                Vec3::new(0.03, 0.002, 0.01),
                Vec3::new(0.0, 0.6, 0.0),
            )
            .unwrap()
            .with_ccd(true);
            w.add_body(body);
            w
        };

        let dt = 1.0 / 60.0;
        let mut sub4 = build(Substeps::Four);
        let mut sub1 = build(Substeps::One);

        for _ in 0..30 {
            sub4.step(dt).unwrap();
            for _ in 0..4 {
                sub1.step(dt / 4.0).unwrap();
            }
        }

        assert_eq!(sub4.particles[1].position, sub1.particles[1].position);
        assert_eq!(sub4.particles[1].velocity, sub1.particles[1].velocity);
        assert_eq!(sub4.bodies[0].position, sub1.bodies[0].position);
        assert_eq!(
            sub4.bodies[0].linear_velocity,
            sub1.bodies[0].linear_velocity
        );
        assert_eq!(sub4.bodies[0].orientation, sub1.bodies[0].orientation);
        assert!((sub4.time() - sub1.time()).abs() < 1e-12);
    }

    /// Verifies that every declared substep choice (`1`, `2`, `4`, `8`) is
    /// bit-identical across repeated runs and across `snapshot`/`restore`.
    #[test]
    fn world_step_all_declared_substeps_are_bit_identical_and_snapshot_repeatable() {
        let dt = 1.0 / 60.0;
        for substeps in [
            Substeps::One,
            Substeps::Two,
            Substeps::Four,
            Substeps::Eight,
        ] {
            let make_world = || {
                let mut w = World::new().with_substeps(substeps);
                w.ground = Some(Ground {
                    y: 0.0,
                    restitution: 0.25,
                    friction: 0.4,
                });
                let mut key = RigidBody::new_box(
                    0.045,
                    Vec3::new(0.03, 0.002, 0.01),
                    Vec3::new(0.0, 0.5, 0.0),
                )
                .unwrap()
                .with_ccd(true);
                key.angular_velocity = Vec3::new(6.0, 2.0, -4.0);
                w.add_body(key);
                w
            };

            let run = |mut w: World| {
                for _ in 0..45 {
                    w.step(dt).unwrap();
                }
                let b = &w.bodies[0];
                (
                    b.position.x.to_bits(),
                    b.position.y.to_bits(),
                    b.position.z.to_bits(),
                    b.linear_velocity.y.to_bits(),
                    b.orientation.w.to_bits(),
                    w.time().to_bits(),
                )
            };

            let w1 = make_world();
            let snap = w1.snapshot();
            let mut w2 = World::new();
            w2.restore(&snap);

            assert_eq!(run(w1), run(make_world()));
            assert_eq!(run(w2), run(make_world()));
        }
    }

    /// Verifies a queued `PhysicsInput::PushBody` imparts the same total
    /// impulse `F * dt` across `1`, `2`, `4`, and `8` declared substeps and is
    /// drained after the frame so the next step receives no extra push.
    #[test]
    fn world_step_conserves_queued_push_body_impulse_across_substeps() {
        let dt = 1.0 / 60.0;
        let force = Vec3::new(12.0, 0.0, 0.0);
        let mass = 2.0;
        let expected_vx = (force.x / mass) * dt;

        for substeps in [
            Substeps::One,
            Substeps::Two,
            Substeps::Four,
            Substeps::Eight,
        ] {
            let mut w = World::new().with_substeps(substeps);
            w.gravity.acceleration = Vec3::ZERO;
            w.rigid.sleep = false;
            let body =
                w.add_body(RigidBody::new_box(mass, Vec3::new(0.2, 0.2, 0.2), Vec3::ZERO).unwrap());
            w.apply(PhysicsInput::PushBody {
                index: body,
                force,
                at: Vec3::ZERO,
            });

            w.step(dt).unwrap();
            let vx_after_push = w.bodies[body.index()].linear_velocity.x;
            assert!(
                (vx_after_push - expected_vx).abs() < 1e-12,
                "substeps={substeps:?}: vx={vx_after_push} vs expected={expected_vx}"
            );

            // Second step with no new push must keep constant velocity.
            w.step(dt).unwrap();
            let vx_next = w.bodies[body.index()].linear_velocity.x;
            assert!(
                (vx_next - expected_vx).abs() < 1e-12,
                "substeps={substeps:?}: push leaked into next frame ({vx_next})"
            );
        }
    }

    /// Verifies that a time-varying sinusoidal drive advances its evaluation
    /// time on every substep rather than holding `t = start_time` across the
    /// whole frame.
    #[test]
    fn world_step_advances_time_varying_drive_across_substeps() {
        let build = |substeps| {
            let mut w = World::new().with_substeps(substeps);
            w.gravity.acceleration = Vec3::ZERO;
            let p = w.add_particle(1.0, Vec3::ZERO, false).unwrap();
            w.add_drive(
                p,
                Drive {
                    kind: DriveKind::Sine,
                    amplitude: 10.0,
                    omega: 20.0,
                    phase: 0.3,
                    axis: Vec3::X,
                },
            )
            .unwrap();
            w
        };

        let dt = 1.0 / 60.0;
        let mut sub4 = build(Substeps::Four);
        let mut sub1 = build(Substeps::One);
        let mut coarse = build(Substeps::One);

        for _ in 0..20 {
            sub4.step(dt).unwrap();
            for _ in 0..4 {
                sub1.step(dt / 4.0).unwrap();
            }
            coarse.step(dt).unwrap();
        }

        assert!(
            (sub4.particles[0].position.x - sub1.particles[0].position.x).abs() < 1e-12,
            "4 substeps must evaluate the drive at each substep timestamp"
        );
        assert!(
            (sub4.particles[0].position.x - coarse.particles[0].position.x).abs() > 1e-5,
            "4 substeps must differ from a single coarse step on a fast sine drive"
        );
    }

    /// Verifies `SubstepContactAccum` concatenates impacts, keeps the max
    /// swept count, sums caught counts, and writes the aggregated summary back
    /// to `ContactCache`.
    #[test]
    fn substep_contact_accum_merges_impacts_max_swept_and_summed_caught() {
        let make_impact = |impulse: f64| ImpactContact {
            body_a: None,
            body_b: crate::id::BodyId(0),
            static_index: None,
            point: Vec3::ZERO,
            normal: Vec3::Y,
            impulse,
            approach_speed: 3.0,
            dt: 1.0 / 240.0,
        };

        let mut acc = SubstepContactAccum::new();
        let mut c1 = ContactCache::default();
        c1.last_impacts.push(make_impact(1.2));
        c1.stats.swept = 3;
        c1.stats.caught = 1;
        acc.record(&c1);

        let mut c2 = ContactCache::default();
        c2.last_impacts.push(make_impact(0.4));
        c2.stats.swept = 5;
        c2.stats.caught = 2;
        acc.record(&c2);

        let mut c3 = ContactCache::default();
        c3.stats.swept = 2;
        c3.stats.caught = 0;
        acc.record(&c3);

        let mut out = ContactCache::default();
        acc.finish(&mut out);

        assert_eq!(out.last_impacts.len(), 2);
        assert_eq!(out.last_impacts[0].impulse, 1.2);
        assert_eq!(out.last_impacts[1].impulse, 0.4);
        assert_eq!(out.stats.swept, 5);
        assert_eq!(out.stats.caught, 3);
    }

    /// Verifies a multi-substep frame where a falling rigid body hits the
    /// ground retains the recorded impact in `World::contacts.last_impacts`
    /// even if the hit happens on an earlier substep than the last.
    #[test]
    fn world_step_preserves_rigid_impacts_across_substeps() {
        let mut w = World::new().with_substeps(Substeps::Four);
        w.ground = Some(Ground {
            y: 0.0,
            restitution: 0.5,
            friction: 0.4,
        });
        let mut ball = RigidBody::new_sphere(1.0, 0.05, Vec3::new(0.0, 0.06, 0.0))
            .unwrap()
            .with_ccd(true);
        ball.linear_velocity = Vec3::new(0.0, -4.0, 0.0);
        w.add_body(ball);

        w.step(1.0 / 60.0).unwrap();
        assert!(
            !w.contacts.last_impacts.is_empty(),
            "impact occurring during an earlier substep must be preserved in contacts.last_impacts"
        );
        assert!(w.contacts.stats.swept >= 1);
    }
}
