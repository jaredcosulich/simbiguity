//! Touchdown dust puff tweens (`simbiguity_anim::Tween` + `Ease::CubicOut`),
//! instanced dust puff bins, and gallop `DensityVolume` visuals.

use std::vec::Vec;

use simbiguity_anim::{Ease, Tween};
use simbiguity_core::Rng;
use simbiguity_locomotion::Gait;
use simbiguity_math::float::clamp_f64;
use simbiguity_math::Vec3;
use simbiguity_render::{DensityVolume, Instances, Material, Medium, Scene};

use crate::paddock_assets::build_dust_puff_mesh;

/// Lifetime of each touchdown dust puff, seconds.
const DUST_LIFETIME_S: f64 = 0.60;
/// Maximum simultaneous active dust puffs.
const MAX_DUST_PUFFS: usize = 48;

/// One touchdown dust puff driven by `simbiguity_anim::Tween` with `Ease::CubicOut`.
#[derive(Debug, Clone)]
struct DustPuff {
    origin: Vec3,
    drift: Vec3,
    age: f64,
    radius_tween: Tween<f64>,
    opacity_tween: Tween<f64>,
}

impl DustPuff {
    fn radius(&self) -> f64 {
        self.radius_tween.sample(self.age)
    }

    fn opacity(&self) -> f64 {
        self.opacity_tween.sample(self.age)
    }

    fn position(&self) -> Vec3 {
        let u = self
            .radius_tween
            .ease
            .apply(self.radius_tween.progress(self.age));
        Vec3::new(
            self.origin.x + self.drift.x * u,
            self.origin.y + self.drift.y * u + 0.35 * self.radius(),
            self.origin.z + self.drift.z * u,
        )
    }

    fn is_done(&self) -> bool {
        self.radius_tween.is_done(self.age)
    }
}

/// Manages instanced touchdown dust puffs and the gallop `DensityVolume`.
pub(crate) struct DustSystem {
    rng: Rng,
    bin_indices: [usize; 3],
    puffs: Vec<DustPuff>,
    total_spawned: u64,
}

impl DustSystem {
    /// Registers the three opacity/size dust puff instance bins on `scene`.
    pub(crate) fn new(scene: &mut Scene, seed: u64) -> Self {
        let puff_mesh = scene.add_mesh(build_dust_puff_mesh());
        let specs: [([f32; 3], f32, f64); 3] = [
            ([0.84, 0.72, 0.56], 0.35, 0.085),
            ([0.80, 0.69, 0.54], 0.24, 0.135),
            ([0.74, 0.65, 0.52], 0.14, 0.195),
        ];
        let mut bin_indices = [0usize; 3];
        for (i, (col, em, scale)) in specs.into_iter().enumerate() {
            bin_indices[i] = scene.instances.len();
            scene.instances.push(Instances {
                mesh: puff_mesh,
                material: Material::unlit(col).with_emissive(em),
                scale,
                offsets: Vec::new(),
            });
        }
        Self {
            rng: Rng::new(seed ^ 0xD057_F007),
            bin_indices,
            puffs: Vec::with_capacity(MAX_DUST_PUFFS),
            total_spawned: 0,
        }
    }

    /// Spawns one touchdown dust puff at `foot_pos` scaled by touchdown speed, leg length, and gait.
    pub(crate) fn spawn(&mut self, foot_pos: Vec3, down_speed: f64, leg_length_m: f64, gait: Gait) {
        self.total_spawned += 1;
        let gait_mult = match gait {
            Gait::Walk => 0.60,
            Gait::Run | Gait::Trot | Gait::Pace => 1.0,
            Gait::Canter => 1.35,
            Gait::Gallop => 1.75,
        };
        let speed_scale = clamp_f64(0.65 + 0.18 * down_speed, 0.65, 2.0);
        let l_scale = clamp_f64(leg_length_m / 1.35, 0.35, 1.2);
        let r0 = 0.04 * l_scale * gait_mult;
        let r1 = 0.24 * l_scale * gait_mult * speed_scale;
        let jx = (2.0 * self.rng.next_f64() - 1.0) * 0.28 - 0.32 * gait_mult;
        let jy = 0.22 + 0.28 * self.rng.next_f64() * gait_mult;
        let jz = (2.0 * self.rng.next_f64() - 1.0) * 0.24;

        let puff = DustPuff {
            origin: foot_pos,
            drift: Vec3::new(jx, jy, jz),
            age: 0.0,
            radius_tween: Tween::new(r0, r1, DUST_LIFETIME_S).with_ease(Ease::CubicOut),
            opacity_tween: Tween::new(0.85, 0.0, DUST_LIFETIME_S).with_ease(Ease::CubicOut),
        };
        if self.puffs.len() >= MAX_DUST_PUFFS {
            self.puffs.remove(0);
        }
        self.puffs.push(puff);
    }

    /// Advances all active dust puff tweens by `dt` and expires completed puffs.
    pub(crate) fn step(&mut self, dt: f64) {
        for p in &mut self.puffs {
            p.age += dt;
        }
        self.puffs.retain(|p| !p.is_done());
    }

    /// Syncs active dust puffs into `scene.instances` and updates the gallop `DensityVolume`.
    pub(crate) fn sync_visuals(&self, scene: &mut Scene, gait: Gait) {
        for &idx in &self.bin_indices {
            scene.instances[idx].offsets.clear();
        }
        let mut min_p = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut max_p = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut max_op = 0.0f64;

        for puff in &self.puffs {
            let op = puff.opacity();
            if op <= 0.02 {
                continue;
            }
            let pos = puff.position();
            let bin = if op > 0.55 {
                0
            } else if op > 0.25 {
                1
            } else {
                2
            };
            scene.instances[self.bin_indices[bin]].offsets.push(pos);
            min_p = Vec3::new(min_p.x.min(pos.x), min_p.y.min(pos.y), min_p.z.min(pos.z));
            max_p = Vec3::new(max_p.x.max(pos.x), max_p.y.max(pos.y), max_p.z.max(pos.z));
            max_op = max_op.max(op);
        }

        update_gallop_medium(scene, gait, min_p, max_p, max_op);
    }

    pub(crate) fn total_spawned(&self) -> u64 {
        self.total_spawned
    }

    pub(crate) fn active_count(&self) -> usize {
        self.puffs.len()
    }
}

/// Updates `scene.medium` for gallop/canter dust clouds while reusing the existing
/// `volumes` vector allocation across frames.
fn update_gallop_medium(scene: &mut Scene, gait: Gait, min_p: Vec3, max_p: Vec3, max_op: f64) {
    let mut volumes = core::mem::take(&mut scene.medium.volumes);
    volumes.clear();
    if matches!(gait, Gait::Gallop | Gait::Canter) && max_op > 0.05 && min_p.x.is_finite() {
        volumes.push(DensityVolume {
            min: min_p - Vec3::new(0.45, 0.05, 0.45),
            max: max_p + Vec3::new(0.45, 0.55, 0.45),
            density: 0.65 * max_op,
        });
        let mut med = Medium::dust(0.08);
        med.density = 0.0;
        med.far = 35.0;
        med.volumes = volumes;
        scene.medium = med;
    } else {
        scene.medium = Medium::default();
        scene.medium.volumes = volumes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `update_gallop_medium` populates a dust `DensityVolume` for gallop/canter,
    /// clears volumes for slower gaits or low opacity, and reuses the `volumes` allocation.
    #[test]
    fn update_gallop_medium_reuses_volumes_buffer_across_gaits() {
        let mut scene = Scene::new();
        scene.medium.volumes.reserve(4);
        let ptr = scene.medium.volumes.as_ptr();

        update_gallop_medium(
            &mut scene,
            Gait::Gallop,
            Vec3::new(1.0, 0.0, -0.2),
            Vec3::new(2.0, 0.4, 0.2),
            0.7,
        );
        assert_eq!(scene.medium.volumes.as_ptr(), ptr);
        assert_eq!(scene.medium.volumes.len(), 1);
        assert!((scene.medium.volumes[0].density - 0.65 * 0.7).abs() < 1e-12);

        update_gallop_medium(
            &mut scene,
            Gait::Trot,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(2.0, 0.4, 0.0),
            0.8,
        );
        assert_eq!(scene.medium.volumes.as_ptr(), ptr);
        assert!(scene.medium.volumes.is_empty());

        update_gallop_medium(
            &mut scene,
            Gait::Canter,
            Vec3::new(f64::INFINITY, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.8,
        );
        assert!(scene.medium.volumes.is_empty());
    }
}
