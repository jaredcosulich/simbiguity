//! XPBD substep orchestration for [`super::SoftBody`].

use simbiguity_math::vec::Vec3;

use super::contacts::resolve_softbody_contacts;
#[cfg(target_arch = "wasm32")]
use super::kernel::project_neo_hookean_tet;
use super::plasticity::apply_plasticity;
use super::SoftBody;
use crate::constraints::Ground;
use crate::error::PhysicsError;
use crate::rigid::RigidBody;
use crate::solver::StaticBody;
use crate::vec_inline::{add, scale, sub};

/// Per-stage wall durations (nanoseconds) accumulated over a single [`SoftBody::step`].
#[cfg(test)]
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SoftBodyStageNanos {
    pub(crate) integration_ns: u64,
    pub(crate) constraints_ns: u64,
    pub(crate) contacts_ns: u64,
}

impl SoftBody {
    /// Advances the soft body by `dt` seconds under uniform `gravity`, colliding
    /// only against `self.colliders`.
    pub fn step(&mut self, dt: f64, gravity: Vec3) -> Result<(), PhysicsError> {
        self.step_in_world(dt, gravity, None, &[], &mut [])
    }

    /// Advances the soft body by `dt` seconds inside a [`crate::World`], solving
    /// neo-Hookean constraints, plastic yield, and contacts against `ground`,
    /// static [`StaticBody`] meshes, [`RigidBody`] solids and `self.colliders`.
    pub fn step_in_world(
        &mut self,
        dt: f64,
        gravity: Vec3,
        ground: Option<&Ground>,
        statics: &[StaticBody],
        bodies: &mut [RigidBody],
    ) -> Result<(), PhysicsError> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        let n = self.substeps.max(1);
        let h = dt / f64::from(n);
        let inv_h = 1.0 / h;
        let inv_h2 = inv_h * inv_h;
        let keep = 1.0 / (1.0 + self.damping.max(0.0) * h);
        let mu = self.material.mu();
        let lam = self.material.lambda();
        let has_hyd = lam > 0.0;
        self.refresh_compliances(inv_h2, mu, lam, has_hyd);
        let iters = self.iterations.max(1);

        for _ in 0..n {
            self.predict_positions(gravity, h, keep);
            self.resolve_contacts(ground, statics, bodies, h);
            self.enforce_pins();
            self.solve_neo_hookean_constraints(has_hyd, iters);
            self.resolve_contacts(ground, statics, bodies, h);
            self.enforce_pins();
            if let Some(sigma_y) = self.material.yield_strength {
                if apply_plasticity(
                    &mut self.tet_cache,
                    &self.positions,
                    &mut self.plastic_strains,
                    self.material.max_plastic_strain,
                    mu,
                    sigma_y,
                ) {
                    #[cfg(not(target_arch = "wasm32"))]
                    self.color_batches.sync_q(&self.tet_cache);
                }
            }
            self.recover_velocities(inv_h);
        }
        Ok(())
    }

    /// Recomputes cached per-tetrahedron compliances `alpha_d` / `alpha_h`
    /// whenever `(inv_h2, mu, lam)` changes.
    #[inline]
    fn refresh_compliances(&mut self, inv_h2: f64, mu: f64, lam: f64, has_hyd: bool) {
        let compliance_key = (inv_h2.to_bits(), mu.to_bits(), lam.to_bits());
        if self.cached_compliance_key != compliance_key {
            for tet in &mut self.tet_cache {
                tet.alpha_d = inv_h2 / (mu * tet.vol);
                tet.alpha_h = if has_hyd {
                    inv_h2 / (lam * tet.vol)
                } else {
                    0.0
                };
            }
            #[cfg(not(target_arch = "wasm32"))]
            self.color_batches.sync_compliances(&self.tet_cache);
            self.cached_compliance_key = compliance_key;
        }
    }

    /// Predicts vertex positions under `gravity` and external forces, then enforces pins.
    #[inline]
    fn predict_positions(&mut self, gravity: Vec3, h: f64, keep: f64) {
        for i in 0..self.positions.len() {
            let p = self.positions[i];
            self.prev[i] = p;
            let w = self.inv_mass[i];
            if w > 0.0 {
                let accel = add(gravity, scale(self.external_forces[i], w));
                let v = add(scale(self.velocities[i], keep), scale(accel, h));
                self.velocities[i] = v;
                self.positions[i] = add(p, scale(v, h));
            }
        }
        self.enforce_pins();
    }

    /// Snaps every pinned vertex to its target position.
    #[inline]
    fn enforce_pins(&mut self) {
        for pin in &self.pins {
            self.positions[pin.particle] = pin.target;
        }
    }

    /// Resets per-substep Lagrange multipliers and sweeps all tetrahedra in
    /// deterministic graph-coloured order for `iters` iterations.
    #[inline]
    fn solve_neo_hookean_constraints(&mut self, has_hyd: bool, iters: u32) {
        #[cfg(target_arch = "wasm32")]
        {
            for tet in &mut self.tet_cache {
                tet.lambda_d = 0.0;
                tet.lambda_h = 0.0;
            }
            for _ in 0..iters {
                for tet in &mut self.tet_cache {
                    project_neo_hookean_tet(
                        tet.t,
                        &tet.q,
                        tet.alpha_d,
                        tet.alpha_h,
                        has_hyd,
                        &mut self.positions,
                        &self.inv_mass,
                        &mut tet.lambda_d,
                        &mut tet.lambda_h,
                    );
                }
                self.enforce_pins();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if iters == 1 {
                self.color_batches.solve_pass::<false>(
                    &mut self.tet_cache,
                    has_hyd,
                    &mut self.positions,
                    &self.inv_mass,
                );
                self.enforce_pins();
                return;
            }
            self.color_batches.reset_lambdas(&mut self.tet_cache);
            for _ in 0..iters {
                self.color_batches.solve_pass::<true>(
                    &mut self.tet_cache,
                    has_hyd,
                    &mut self.positions,
                    &self.inv_mass,
                );
                self.enforce_pins();
            }
        }
    }

    /// Recovers vertex velocities from actual substep position deltas.
    #[inline]
    fn recover_velocities(&mut self, inv_h: f64) {
        for i in 0..self.positions.len() {
            if self.inv_mass[i] > 0.0 {
                self.velocities[i] = scale(sub(self.positions[i], self.prev[i]), inv_h);
            } else {
                self.velocities[i] = Vec3::ZERO;
            }
        }
    }

    /// Resolves contacts of surface vertices against analytical colliders,
    /// ground plane, static triangle meshes, and rigid bodies.
    #[inline]
    fn resolve_contacts(
        &mut self,
        ground: Option<&Ground>,
        statics: &[StaticBody],
        bodies: &mut [RigidBody],
        h: f64,
    ) {
        resolve_softbody_contacts(
            &mut self.positions,
            &self.prev,
            &self.inv_mass,
            &self.surface_vertices,
            &self.colliders,
            self.material.friction,
            self.thickness,
            ground,
            statics,
            bodies,
            h,
        );
    }

    /// Test-only twin of [`Self::step`] that records per-stage durations
    /// (integration vs tet constraints vs contacts) without altering state.
    #[cfg(test)]
    pub(crate) fn step_timed(&mut self, dt: f64, gravity: Vec3) -> SoftBodyStageNanos {
        extern crate std;
        let n = self.substeps.max(1);
        let h = dt / f64::from(n);
        let inv_h = 1.0 / h;
        let inv_h2 = inv_h * inv_h;
        let keep = 1.0 / (1.0 + self.damping.max(0.0) * h);
        let mu = self.material.mu();
        let lam = self.material.lambda();
        let has_hyd = lam > 0.0;
        self.refresh_compliances(inv_h2, mu, lam, has_hyd);
        let iters = self.iterations.max(1);

        let mut timings = SoftBodyStageNanos::default();
        for _ in 0..n {
            let t0 = std::time::Instant::now();
            self.predict_positions(gravity, h, keep);
            let t1 = std::time::Instant::now();
            self.resolve_contacts(None, &[], &mut [], h);
            self.enforce_pins();
            let t2 = std::time::Instant::now();
            self.solve_neo_hookean_constraints(has_hyd, iters);
            let t3 = std::time::Instant::now();
            self.resolve_contacts(None, &[], &mut [], h);
            self.enforce_pins();
            let t4 = std::time::Instant::now();
            if let Some(sigma_y) = self.material.yield_strength {
                if apply_plasticity(
                    &mut self.tet_cache,
                    &self.positions,
                    &mut self.plastic_strains,
                    self.material.max_plastic_strain,
                    mu,
                    sigma_y,
                ) {
                    #[cfg(not(target_arch = "wasm32"))]
                    self.color_batches.sync_q(&self.tet_cache);
                }
            }
            self.recover_velocities(inv_h);
            let t5 = std::time::Instant::now();

            timings.integration_ns += (t1 - t0).as_nanos() as u64 + (t5 - t4).as_nanos() as u64;
            timings.contacts_ns += (t2 - t1).as_nanos() as u64 + (t4 - t3).as_nanos() as u64;
            timings.constraints_ns += (t3 - t2).as_nanos() as u64;
        }
        timings
    }
}
