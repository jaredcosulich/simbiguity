//! Wind-driven ocean spindrift and breaking-crest sea-spray particle emitter.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::{clamp_f64, Vec3};

/// Standard sea-level gravitational acceleration (m/s²) for spray trajectories.
const GRAVITY: f64 = 9.806_65;

/// One wind-blown sea-spray droplet emitted off a breaking whitecap crest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OceanSprayParticle {
    /// World-space position (metres).
    pub pos: Vec3,
    /// World-space velocity (m/s).
    pub vel: Vec3,
    /// Elapsed age since launch (seconds).
    pub age: f64,
    /// Total lifetime before falling back into the sea (seconds).
    pub life: f64,
}

/// Deterministic wind-driven sea-spray emitter and ballistic integrator.
///
/// Emits spindrift and breaking-crest spray droplets once 10 m wind speed
/// exceeds the Beaufort Force-5 breaking threshold (`8.5 m/s`), scaling up to
/// dense sheets of wind-whipped spray in Force-7/8 gales.
#[derive(Debug, Clone)]
pub struct OceanSprayField {
    max_particles: usize,
    particles: Vec<OceanSprayParticle>,
    rng: Rng,
}

impl OceanSprayField {
    /// Creates an empty spray field capped at `max_particles` live droplets.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new(max_particles: usize, seed: u64) -> OceanSprayField {
        OceanSprayField {
            max_particles,
            particles: Vec::with_capacity(max_particles),
            rng: Rng::new(seed),
        }
    }

    /// Number of currently airborne spray droplets.
    pub fn len(&self) -> usize {
        self.particles.len()
    }

    /// Returns `true` when no spray droplets are airborne.
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Active airborne spray droplets.
    pub fn particles(&self) -> &[OceanSprayParticle] {
        &self.particles
    }

    /// Clears all live droplets.
    pub fn clear(&mut self) {
        self.particles.clear();
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn emit_spray_droplet(
        &mut self,
        rx: f64,
        h: f64,
        rz: f64,
        wind_vec: Vec3,
        gust: f64,
        intensity: f64,
    ) {
        self.particles.push(OceanSprayParticle {
            pos: Vec3::new(
                rx + self.rng.range(-0.45, 0.45),
                h + 0.14 + self.rng.range(0.0, 0.28),
                rz + self.rng.range(-0.45, 0.45),
            ),
            vel: Vec3::new(
                wind_vec.x * gust + self.rng.range(-1.2, 1.2),
                self.rng.range(0.8, 2.1 + 1.0 * intensity),
                wind_vec.z * gust + self.rng.range(-1.2, 1.2),
            ),
            age: 0.0,
            life: self.rng.range(0.55, 1.25),
        });
    }

    /// Advances airborne droplets and emits new droplets off foamy crests
    /// around `anchor_xz` according to `wind_speed` (m/s) and `wind_dir` (rad).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        anchor_xz: [f64; 2],
        wind_dir: f64,
        wind_speed: f64,
        dt: f64,
        sample_foam: impl Fn(f64, f64) -> f64,
        sample_height: impl Fn(f64, f64) -> f64,
        out_offsets: &mut Vec<Vec3>,
    ) {
        let (ws, wc) = sin_cos(wind_dir);
        let wind_vec = Vec3::new(wc * wind_speed, 0.0, ws * wind_speed);

        let mut i = 0;
        while i < self.particles.len() {
            self.particles[i].age += dt;
            if self.particles[i].age >= self.particles[i].life || self.particles[i].pos.y < -1.2 {
                self.particles.swap_remove(i);
            } else {
                let p = &mut self.particles[i];
                p.vel.x += (wind_vec.x * 0.72 - p.vel.x) * 1.55 * dt;
                p.vel.z += (wind_vec.z * 0.72 - p.vel.z) * 1.55 * dt;
                p.vel.y -= GRAVITY * 0.42 * dt;
                p.pos.x += p.vel.x * dt;
                p.pos.y += p.vel.y * dt;
                p.pos.z += p.vel.z * dt;
                i += 1;
            }
        }

        // Beaufort Force-5+ spindrift onset at 8.5 m/s, saturating by Force-8 gale.
        if wind_speed >= 8.5 && self.max_particles > 0 {
            let intensity = clamp_f64((wind_speed - 8.5) / 8.5, 0.0, 1.0);
            let target = (intensity * sqrt(intensity) * (self.max_particles as f64)) as usize;
            let mut attempts = 0usize;
            let max_attempts = 96;
            while self.particles.len() < target && attempts < max_attempts {
                attempts += 1;
                let rx = anchor_xz[0] + self.rng.range(-22.0, 22.0);
                let rz = anchor_xz[1] + self.rng.range(-22.0, 22.0);
                let f = sample_foam(rx, rz);
                if f > 0.06 {
                    let h = sample_height(rx, rz);
                    let gust = 0.56 + 0.28 * intensity;
                    // Emit a tight wind-blown spindrift cluster of fine droplets off the crest.
                    let burst = 3usize.min(target.saturating_sub(self.particles.len()));
                    for _ in 0..burst {
                        self.emit_spray_droplet(rx, h, rz, wind_vec, gust, intensity);
                    }
                }
            }
        }

        out_offsets.clear();
        for p in &self.particles {
            out_offsets.push(p.pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `OceanSprayField` stays empty in calm winds, emits deterministic
    /// downwind spindrift droplets in gales over foamy crests, and expires them.
    #[test]
    fn spray_field_emits_in_gale_advects_downwind_and_expires() {
        let mut calm = OceanSprayField::new(64, 42);
        let mut offsets = Vec::new();
        calm.step(
            [0.0, 0.0],
            0.0,
            5.0,
            0.1,
            |_, _| 0.5,
            |_, _| 0.3,
            &mut offsets,
        );
        assert!(calm.is_empty());
        assert!(offsets.is_empty());

        let mut gale_a = OceanSprayField::new(64, 42);
        let mut gale_b = OceanSprayField::new(64, 42);
        let mut off_a = Vec::new();
        let mut off_b = Vec::new();
        for _ in 0..4 {
            gale_a.step(
                [0.0, 0.0],
                0.0,
                16.0,
                0.1,
                |_, _| 0.4,
                |_, _| 0.6,
                &mut off_a,
            );
            gale_b.step(
                [0.0, 0.0],
                0.0,
                16.0,
                0.1,
                |_, _| 0.4,
                |_, _| 0.6,
                &mut off_b,
            );
        }
        assert!(!gale_a.is_empty());
        assert_eq!(gale_a.len(), off_a.len());
        assert_eq!(gale_a.particles(), gale_b.particles());
        assert!(gale_a.particles().iter().all(|p| p.vel.x > 0.0));

        // After wind drops below breaking threshold, airborne droplets expire within 2 s.
        for _ in 0..25 {
            gale_a.step(
                [0.0, 0.0],
                0.0,
                3.0,
                0.1,
                |_, _| 0.0,
                |_, _| 0.0,
                &mut off_a,
            );
        }
        assert!(gale_a.is_empty());

        gale_b.clear();
        assert!(gale_b.is_empty());
    }
}
