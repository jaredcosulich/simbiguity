//! Rod constraint projection, queued input processing, particle integration,
//! and brittle fracture processing for [`World`].

use simbiguity_math::vec::Vec3;

#[cfg(any(feature = "softbody", feature = "granular"))]
use crate::error::PhysicsError;
use crate::id::ParticleId;
use crate::integrate::Integrator;
use crate::world::{PhysicsInput, World};

impl World {
    fn rod_inv_masses(&self, p1: ParticleId, p2: ParticleId) -> (f64, f64) {
        let (i1, i2) = (p1.index(), p2.index());
        let m1 = if self.particles[i1].pinned {
            0.0
        } else {
            self.particles[i1].mass
        };
        let m2 = if self.particles[i2].pinned {
            0.0
        } else {
            self.particles[i2].mass
        };
        let w1 = if m1 > 0.0 { 1.0 / m1 } else { 0.0 };
        let w2 = if m2 > 0.0 { 1.0 / m2 } else { 0.0 };
        (w1, w2)
    }

    fn satisfy_position_constraints(&mut self, dt: f64, old_diffs: &[Vec3]) {
        for _ in 0..10 {
            for (i, r) in self.rods.iter().enumerate() {
                let (i1, i2) = (r.p1.index(), r.p2.index());
                let n0 = if old_diffs[i].length_squared() > 1e-9 {
                    old_diffs[i].normalize().unwrap_or(Vec3::new(1.0, 0.0, 0.0))
                } else {
                    Vec3::new(1.0, 0.0, 0.0)
                };
                let diff = self.particles[i2].position - self.particles[i1].position;
                let (w1, w2) = self.rod_inv_masses(r.p1, r.p2);
                let w = w1 + w2;
                if w > 0.0 {
                    let dot = diff.dot(n0);
                    if dot.abs() > 1e-6 {
                        let lambda =
                            (r.length * r.length - diff.length_squared()) / (2.0 * w * dot);
                        let delta1 = n0 * (-lambda * w1);
                        let delta2 = n0 * (lambda * w2);
                        self.particles[i1].position += delta1;
                        self.particles[i1].velocity += delta1 / dt;
                        self.particles[i2].position += delta2;
                        self.particles[i2].velocity += delta2 / dt;
                    }
                }
            }
        }
    }

    fn satisfy_velocity_constraints(&mut self) {
        for _ in 0..10 {
            for r in &self.rods {
                let (i1, i2) = (r.p1.index(), r.p2.index());
                let diff = self.particles[i2].position - self.particles[i1].position;
                let dist = diff.length();
                if dist > 1e-9 {
                    let dir = diff / dist;
                    let v1 = self.particles[i1].velocity;
                    let v2 = self.particles[i2].velocity;
                    let rel_v = v2 - v1;
                    let v_corr = dir * rel_v.dot(dir);
                    let (w1, w2) = self.rod_inv_masses(r.p1, r.p2);
                    let w = w1 + w2;
                    if w > 0.0 {
                        if w1 > 0.0 {
                            self.particles[i1].velocity += v_corr * (w1 / w);
                        }
                        if w2 > 0.0 {
                            self.particles[i2].velocity -= v_corr * (w2 / w);
                        }
                    }
                }
            }
        }
    }

    /// Drains the input queue, applying pin, gravity and wind changes at once
    /// and returning the pushes as `(particle id, force in N)` for this
    /// step's force tally.
    pub fn process_inputs(&mut self) -> alloc::vec::Vec<(ParticleId, Vec3)> {
        let mut active_pushes = alloc::vec::Vec::new();
        for input in core::mem::take(&mut self.input_queue) {
            match input {
                PhysicsInput::Push { index, force } => {
                    active_pushes.push((index, force));
                }
                // Body pushes are taken out in `step` before this runs,
                // because the forces they add must outlive `apply_forces`.
                PhysicsInput::PushBody { .. } => {}
                PhysicsInput::SetPinned { index, pinned } => {
                    if let Some(p) = self.particles.get_mut(index.index()) {
                        p.pinned = pinned;
                    }
                }
                PhysicsInput::SetGravity { acceleration } => {
                    self.gravity.acceleration = acceleration;
                }
                #[cfg(feature = "cloth")]
                PhysicsInput::SetWind { cloth, velocity } => {
                    if let Some(c) = self.cloths.get_mut(cloth.index()) {
                        c.wind = velocity;
                    }
                }
                hand @ (PhysicsInput::Grab { .. }
                | PhysicsInput::MoveHand { .. }
                | PhysicsInput::SetPrecision { .. }
                | PhysicsInput::Release { .. }) => self.apply_hand_input(hand),
            }
        }
        active_pushes
    }

    /// Advances particles by `dt` seconds with the chosen [`Integrator`], then
    /// enforces the rods. `old_diffs` are each rod's end-to-end vectors from
    /// before the move; `active_pushes` are reused when velocity Verlet
    /// recomputes forces mid-step.
    pub fn integrate_particles(
        &mut self,
        dt: f64,
        old_diffs: &[Vec3],
        active_pushes: &[(ParticleId, Vec3)],
    ) {
        match self.integrator {
            Integrator::ExplicitEuler => {
                crate::integrate::step_explicit_euler(&mut self.particles, dt);
                self.satisfy_position_constraints(dt, old_diffs);
                self.satisfy_velocity_constraints();
            }
            Integrator::SymplecticEuler => {
                crate::integrate::step_symplectic_euler(&mut self.particles, dt);
                self.satisfy_position_constraints(dt, old_diffs);
                self.satisfy_velocity_constraints();
            }
            Integrator::VelocityVerlet => {
                crate::integrate::step_velocity_verlet_part1(&mut self.particles, dt);
                self.satisfy_position_constraints(dt, old_diffs);

                let v_half = crate::integrate::velocity_verlet_step_v_half(&mut self.particles, dt);

                self.apply_forces(active_pushes, self.time + dt);

                crate::integrate::velocity_verlet_step_v_final(&mut self.particles, &v_half, dt);

                self.satisfy_velocity_constraints();
            }
        }
    }

    /// Evaluates last step's contact impulses against any [`crate::Breakable`]
    /// rigid bodies, replacing shattered bodies with convex Voronoi fragments
    /// and recording [`crate::Fractured`] events in [`World::fracture_events`].
    #[cfg(feature = "fracture")]
    pub(crate) fn process_fractures(&mut self) {
        if self.contacts.last_impacts.is_empty()
            || self.bodies.iter().all(|b| b.breakable.is_none())
        {
            return;
        }
        let mut best: alloc::vec::Vec<crate::fracture::FractureAssessment> = alloc::vec::Vec::new();
        for contact in &self.contacts.last_impacts {
            for assessment in crate::fracture::fracture_check(
                contact,
                &self.bodies,
                &self.statics,
                self.ground_material,
            ) {
                if let Some(existing) = best.iter_mut().find(|a| a.body == assessment.body) {
                    if assessment.peak_stress > existing.peak_stress {
                        *existing = assessment;
                    }
                } else {
                    best.push(assessment);
                }
            }
        }
        if best.is_empty() {
            return;
        }
        simbiguity_core::sort::insertion_sort_by(&mut best, |a, b| a.body.cmp(&b.body));

        for assessment in best {
            let body_id = assessment.body;
            let body_idx = body_id.index();
            let (mut frags, _polys) =
                crate::fracture::fracture_body(&self.bodies[body_idx], &assessment);
            if frags.len() < 2 {
                continue;
            }
            let first = frags.remove(0);
            self.bodies[body_idx] = first;
            let mut frag_indices = alloc::vec::Vec::with_capacity(frags.len() + 1);
            frag_indices.push(body_id);
            for f in frags {
                let id = crate::id::BodyId(self.bodies.len());
                self.bodies.push(f);
                frag_indices.push(id);
            }
            // Clear warm-start entries referencing the replaced body index so
            // the old intact body's impulse is not applied to fragment 0.
            let b_u32 = body_idx as u32;
            self.contacts
                .entries
                .retain(|e| e.key.0 != b_u32 && e.key.1 != b_u32);
            self.fracture_events.push(crate::fracture::Fractured {
                body: body_id,
                fragments: frag_indices,
                point: assessment.point,
                energy: assessment.impact_energy,
                peak_stress: assessment.peak_stress,
                strength: assessment.strength,
            });
        }
    }

    /// Advances optional volumetric soft-body and granular subsystems alongside
    /// the rigid bodies and ground plane.
    #[cfg(any(feature = "softbody", feature = "granular"))]
    pub(crate) fn step_continuum_subsystems(&mut self, dt: f64) -> Result<(), PhysicsError> {
        let gravity = self.gravity.acceleration;
        let ground = self.ground.as_ref();
        let statics = &self.statics;
        let bodies = &mut self.bodies;
        #[cfg(feature = "softbody")]
        for sb in &mut self.soft_bodies {
            sb.step_in_world(dt, gravity, ground, statics, bodies)?;
        }
        #[cfg(feature = "granular")]
        {
            for gs in &mut self.grain_sets {
                gs.step_in_world(dt, gravity, ground, statics, bodies)?;
            }
            for gf in &mut self.ground_fields {
                gf.collide_rigid_bodies(bodies);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_math::vec::Vec3;

    use crate::world::World;

    /// Verifies `rod_inv_masses` returns `1 / mass` for free particles and
    /// `0.0` for pinned endpoints so rod constraints never move pinned masses.
    #[test]
    fn rod_inv_masses_zeroes_pinned_endpoints() {
        let mut w = World::new();
        let free_a = w.add_particle(2.0, Vec3::ZERO, false).unwrap();
        let free_b = w.add_particle(4.0, Vec3::X, false).unwrap();
        let pin_a = w.add_particle(2.0, Vec3::Y, true).unwrap();
        let pin_b = w.add_particle(5.0, Vec3::Z, true).unwrap();

        assert_eq!(w.rod_inv_masses(free_a, free_b), (0.5, 0.25));
        assert_eq!(w.rod_inv_masses(pin_a, free_b), (0.0, 0.25));
        assert_eq!(w.rod_inv_masses(free_a, pin_b), (0.5, 0.0));
        assert_eq!(w.rod_inv_masses(pin_a, pin_b), (0.0, 0.0));
    }
}
