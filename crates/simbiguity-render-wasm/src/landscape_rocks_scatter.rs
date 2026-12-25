//! Incremental deterministic boulder scatterer shared between eager
//! [`crate::landscape_rocks::scatter_rocks_species`] and staged
//! [`crate::world_stream::WorldStream`].

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sin_cos;
use simbiguity_render::{Heightfield, InstanceTransform};

use crate::landscape_rocks::{
    make_rock_instance, push_hero_boulders, slope_rock_weight, terrain_normal_and_slope_dyn,
};
use crate::landscape_scene::WORLD_HALF_EXTENT_M;

/// Incremental deterministic boulder scatterer used both eagerly by
/// [`crate::landscape_rocks::scatter_rocks_species`] and in time-sliced batches
/// by `world_stream`.
pub(crate) struct RockScatterState {
    rng: Rng,
    species: usize,
    target: usize,
    produced: usize,
    heroes_done: bool,
    exclude_half_xz: Option<(f64, f64)>,
}

impl RockScatterState {
    /// Creates a scatterer for `target` rocks of `species` from `seed`,
    /// optionally skipping any placement inside `|x| <= ex && |z| <= ez`.
    pub(crate) fn new(
        target: usize,
        seed: u64,
        species: usize,
        exclude_half_xz: Option<(f64, f64)>,
    ) -> RockScatterState {
        RockScatterState {
            rng: Rng::new(seed),
            species,
            target,
            produced: 0,
            heroes_done: false,
            exclude_half_xz,
        }
    }

    /// Returns `true` once all `target` instances have been generated.
    pub(crate) fn is_done(&self) -> bool {
        self.produced >= self.target
    }

    /// Generates up to `slice_len` instances into `out`, returning the number
    /// of target slots advanced. Produces identical transforms regardless of
    /// `slice_len`.
    #[inline(never)]
    pub(crate) fn step_slice(
        &mut self,
        hf: &dyn Heightfield,
        slice_len: usize,
        out: &mut Vec<InstanceTransform>,
    ) -> usize {
        if self.produced >= self.target || slice_len == 0 {
            return 0;
        }
        let start_produced = self.produced;
        let stop_at = (self.produced + slice_len).min(self.target);

        if !self.heroes_done {
            self.heroes_done = true;
            let before = out.len();
            push_hero_boulders(
                hf,
                self.target,
                self.species,
                self.exclude_half_xz,
                &mut self.rng,
                out,
            );
            self.produced = (self.produced + (out.len() - before)).min(self.target);
        }

        let near_target = self.target.min(340);
        let base_tone = if self.species == 0 { 0.76 } else { 0.62 };
        while self.produced < stop_at {
            let i = self.produced;
            let mut chosen = None;
            for _ in 0..6 {
                let (x, z, scale) = if i < near_target {
                    let angle = self.rng.next_f64() * core::f64::consts::TAU;
                    let (s, c) = sin_cos(angle);
                    let dist = 12.0 + self.rng.next_f64() * self.rng.next_f64() * 210.0;
                    let max_sc = if dist < 32.0 { 1.45 } else { 2.75 };
                    let sc = 0.55 + self.rng.next_f64() * self.rng.next_f64() * max_sc;
                    (c * dist, s * dist, sc)
                } else {
                    let x = (self.rng.next_f64() * 2.0 - 1.0) * WORLD_HALF_EXTENT_M;
                    let z = (self.rng.next_f64() * 2.0 - 1.0) * WORLD_HALF_EXTENT_M;
                    let sc = 0.85 + self.rng.next_f64() * self.rng.next_f64() * 3.8;
                    (x, z, sc)
                };
                if let Some((ex, ez)) = self.exclude_half_xz {
                    if x.abs() <= ex && z.abs() <= ez {
                        continue;
                    }
                }
                let (normal, slope) = terrain_normal_and_slope_dyn(hf, x, z);
                let weight = slope_rock_weight(slope);
                if self.rng.next_f64() <= weight {
                    chosen = Some((x, z, scale, normal, slope));
                    break;
                }
                chosen = Some((x, z, scale, normal, slope));
            }
            self.produced += 1;
            let Some((x, z, mut scale, normal, slope)) = chosen else {
                continue;
            };
            if slope > 0.25 {
                scale *= 1.0 + (slope - 0.25).min(0.45) * 0.5;
            }
            out.push(make_rock_instance(
                hf,
                x,
                z,
                scale,
                0.14,
                normal,
                0.42,
                base_tone,
                0.36,
                0.12,
                0.35,
                0.8,
                &mut self.rng,
            ));
        }
        self.produced - start_produced
    }
}
