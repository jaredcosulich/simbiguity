//! Energy bookkeeping for [`World`]: kinetic, gravitational, and spring energy.

use crate::energy::Energy;
use crate::world::World;

impl World {
    fn compute_kinetic_energy(&self) -> f64 {
        let mut k = 0.0;
        for p in &self.particles {
            if !p.pinned {
                k += 0.5 * p.mass * p.velocity.length_squared();
            }
        }
        k
    }

    fn compute_uniform_gravity_potential(&self) -> f64 {
        let mut u = 0.0;
        for p in &self.particles {
            u += p.mass * -self.gravity.acceleration.y * p.position.y;
        }
        u
    }

    fn compute_attractors_potential(&self) -> f64 {
        let mut u = 0.0;
        for p in &self.particles {
            for a in &self.attractors {
                let diff = a.position - p.position;
                let r2 = diff.length_squared();
                let r = simbiguity_math::float::sqrt(r2);
                if r > 1e-12 {
                    u -= a.gm * p.mass / r;
                }
            }
        }
        u
    }

    fn compute_mutual_gravity_potential(&self) -> f64 {
        let mut u = 0.0;
        if let Some(g) = self.mutual_gravity {
            for i in 0..self.particles.len() {
                for j in (i + 1)..self.particles.len() {
                    let diff = self.particles[i].position - self.particles[j].position;
                    let r = diff.length();
                    if r > 1e-12 {
                        u -= g * self.particles[i].mass * self.particles[j].mass / r;
                    }
                }
            }
        }
        u
    }

    fn compute_spring_potential(&self) -> f64 {
        let mut u = 0.0;
        for s in &self.springs {
            let p1 = &self.particles[s.p1.index()];
            let p2 = &self.particles[s.p2.index()];
            let diff = p2.position - p1.position;
            let dist = diff.length();
            let stretch = dist - s.rest_length;
            u += 0.5 * s.k * stretch * stretch;
        }
        u
    }

    /// Measures the world's kinetic, gravitational and spring energy in
    /// joules, including any cloth. Useful for checking conservation.
    pub fn compute_energy(&self) -> Energy {
        #[allow(unused_mut)]
        let mut e = Energy {
            kinetic: self.compute_kinetic_energy(),
            potential_gravity: self.compute_uniform_gravity_potential()
                + self.compute_attractors_potential()
                + self.compute_mutual_gravity_potential(),
            potential_spring: self.compute_spring_potential(),
        };
        #[cfg(feature = "cloth")]
        for c in &self.cloths {
            let ce = c.energy(self.gravity.acceleration);
            e.kinetic += ce.kinetic;
            e.potential_gravity += ce.potential_gravity;
            e.potential_spring += ce.potential_spring;
        }
        #[cfg(feature = "softbody")]
        for sb in &self.soft_bodies {
            let se = sb.energy(self.gravity.acceleration);
            e.kinetic += se.kinetic;
            e.potential_gravity += se.potential_gravity;
            e.potential_spring += se.potential_spring;
        }
        #[cfg(feature = "granular")]
        for gs in &self.grain_sets {
            let ge = gs.energy(self.gravity.acceleration);
            e.kinetic += ge.kinetic;
            e.potential_gravity += ge.potential_gravity;
            e.potential_spring += ge.potential_spring;
        }
        e
    }
}
