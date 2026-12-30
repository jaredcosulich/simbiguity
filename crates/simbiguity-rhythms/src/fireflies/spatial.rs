//! Deterministic CSR spatial hash grid and pulse-propagation passes for
//! [`Swarm`](super::Swarm).

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::{float, Vec3};

use super::types::{adapt_frequency, ms_affine, wrap_unit};
use super::{Swarm, FLASH_EPSILON, MAX_CASCADE_WAVES};
use crate::kuramoto::OrderParameter;

/// Deterministic CSR spatial hash grid for fast finite-radius neighbour queries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpatialIndex {
    pub(crate) all_to_all: bool,
    flat_y: bool,
    inv_cell: f64,
    bucket_mask: usize,
    offsets: Vec<usize>,
    items: Vec<usize>,
    sorted_cells: Vec<(i32, i32, i32)>,
    sorted_positions: Vec<Vec3>,
    cells: Vec<(i32, i32, i32)>,
}

impl SpatialIndex {
    pub(crate) fn build(positions: &[Vec3], radius: f64) -> Self {
        let n = positions.len();
        if !radius.is_finite() || n <= 1 {
            return Self::all_to_all_index();
        }
        let mut lo = positions[0];
        let mut hi = positions[0];
        for &p in &positions[1..] {
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        let diag = (hi - lo).length();
        if radius >= diag {
            return Self::all_to_all_index();
        }

        let inv_cell = 1.0 / radius;
        let flat_y = (hi.y - lo.y) <= radius;
        let num_buckets = n.next_power_of_two().clamp(64, 16_384);
        let bucket_mask = num_buckets - 1;

        let mut cells = Vec::with_capacity(n);
        let mut counts = vec![0usize; num_buckets];
        for &p in positions {
            let c = cell_of(p, inv_cell, flat_y);
            cells.push(c);
            counts[hash_cell(c) & bucket_mask] += 1;
        }
        let mut offsets = vec![0usize; num_buckets + 1];
        for b in 0..num_buckets {
            offsets[b + 1] = offsets[b] + counts[b];
        }
        let mut cursor = offsets[..num_buckets].to_vec();
        let mut items = vec![0usize; n];
        let mut sorted_cells = vec![(0, 0, 0); n];
        let mut sorted_positions = vec![Vec3::ZERO; n];
        for (idx, &c) in cells.iter().enumerate() {
            let b = hash_cell(c) & bucket_mask;
            let dst = cursor[b];
            items[dst] = idx;
            sorted_cells[dst] = c;
            sorted_positions[dst] = positions[idx];
            cursor[b] = dst + 1;
        }
        Self {
            all_to_all: false,
            flat_y,
            inv_cell,
            bucket_mask,
            offsets,
            items,
            sorted_cells,
            sorted_positions,
            cells,
        }
    }

    fn all_to_all_index() -> Self {
        Self {
            all_to_all: true,
            flat_y: true,
            inv_cell: 0.0,
            bucket_mask: 0,
            offsets: Vec::new(),
            items: Vec::new(),
            sorted_cells: Vec::new(),
            sorted_positions: Vec::new(),
            cells: Vec::new(),
        }
    }

    pub(crate) fn for_each_candidate(&self, point: Vec3, mut f: impl FnMut(usize)) {
        let cell = cell_of(point, self.inv_cell, self.flat_y);
        self.for_each_candidate_cell(cell, |idx, _| f(idx));
    }

    pub(crate) fn for_each_candidate_cell(
        &self,
        cell: (i32, i32, i32),
        #[allow(unused_mut)] mut f: impl FnMut(usize, Vec3),
    ) {
        #[cfg(target_arch = "wasm32")]
        self.for_each_candidate_cell_dyn(cell, &mut f);
        #[cfg(not(target_arch = "wasm32"))]
        self.for_each_candidate_cell_inner(cell, f);
    }

    #[cfg(target_arch = "wasm32")]
    #[inline(never)]
    fn for_each_candidate_cell_dyn(&self, cell: (i32, i32, i32), f: &mut dyn FnMut(usize, Vec3)) {
        self.for_each_candidate_cell_inner(cell, |idx, pos| f(idx, pos));
    }

    fn for_each_candidate_cell_inner(
        &self,
        (cx, cy, cz): (i32, i32, i32),
        mut f: impl FnMut(usize, Vec3),
    ) {
        let offsets = &self.offsets;
        let items = &self.items;
        let sorted_cells = &self.sorted_cells;
        let sorted_positions = &self.sorted_positions;
        let mask = self.bucket_mask;
        let (dy_lo, dy_hi, base_y) = if self.flat_y { (0, 0, 0) } else { (-1, 1, cy) };
        for dx in -1..=1 {
            for dy in dy_lo..=dy_hi {
                for dz in -1..=1 {
                    let key = (cx + dx, base_y + dy, cz + dz);
                    let b = hash_cell(key) & mask;
                    let start = offsets[b];
                    let end = offsets[b + 1];
                    for slot in start..end {
                        if sorted_cells[slot] == key {
                            f(items[slot], sorted_positions[slot]);
                        }
                    }
                }
            }
        }
    }
}

#[inline]
fn cell_of(p: Vec3, inv_cell: f64, flat_y: bool) -> (i32, i32, i32) {
    let cx = float::floor(p.x * inv_cell) as i32;
    let cy = if flat_y {
        0
    } else {
        float::floor(p.y * inv_cell) as i32
    };
    let cz = float::floor(p.z * inv_cell) as i32;
    (cx, cy, cz)
}

#[inline]
fn hash_cell((cx, cy, cz): (i32, i32, i32)) -> usize {
    let h = (cx as u32).wrapping_mul(73_856_093)
        ^ (cy as u32).wrapping_mul(19_349_663)
        ^ (cz as u32).wrapping_mul(83_492_791);
    h as usize
}

impl Swarm {
    /// Cheap point query: maximum emissive flash intensity within `radius`
    /// metres of `point` (`0.0` if no firefly is within range).
    pub fn flash_intensity_at(&self, point: Vec3, radius: f64) -> f64 {
        if !point.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let r2 = radius * radius;
        let mut best = 0.0_f64;
        if !self.spatial.all_to_all && radius <= self.state.params.visibility_radius {
            self.spatial.for_each_candidate(point, |idx| {
                if (self.state.positions[idx] - point).length_squared() <= r2 {
                    best = best.max(self.state.flashes[idx]);
                }
            });
        } else {
            for (idx, &p) in self.state.positions.iter().enumerate() {
                if (p - point).length_squared() <= r2 {
                    best = best.max(self.state.flashes[idx]);
                }
            }
        }
        best
    }

    /// Cheap point query: local Kuramoto [`OrderParameter`] of fireflies within
    /// `radius` metres of `point`.
    pub fn local_order_at(&self, point: Vec3, radius: f64) -> OrderParameter {
        if !point.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return OrderParameter::default();
        }
        let r2 = radius * radius;
        let mut sum_cos = 0.0;
        let mut sum_sin = 0.0;
        let mut count = 0usize;
        let mut visit = |idx: usize| {
            if (self.state.positions[idx] - point).length_squared() <= r2 {
                let (s, c) = float::sin_cos(self.state.phases[idx] * TAU);
                sum_sin += s;
                sum_cos += c;
                count += 1;
            }
        };
        if !self.spatial.all_to_all && radius <= self.state.params.visibility_radius {
            self.spatial.for_each_candidate(point, visit);
        } else {
            for idx in 0..self.state.positions.len() {
                visit(idx);
            }
        }
        if count == 0 {
            return OrderParameter::default();
        }
        let inv = 1.0 / (count as f64);
        let re = sum_cos * inv;
        let im = sum_sin * inv;
        OrderParameter {
            r: float::sqrt(re * re + im * im),
            psi: float::atan2(im, re),
        }
    }

    pub(crate) fn step_leds<F>(
        &mut self,
        h: f64,
        decay: f64,
        exp_b_minus_1: f64,
        has_custom_occluder: bool,
        custom_occluded: &mut F,
    ) where
        F: FnMut(Vec3, Vec3) -> bool,
    {
        let params = self.state.params;
        let r2 = params.visibility_radius * params.visibility_radius;
        let has_box_occluders = !self.state.occluders.is_empty();

        for led_idx in 0..self.state.leds.len() {
            let led_flash = self.state.leds[led_idx].flash_intensity * decay;
            self.state.leds[led_idx].flash_intensity = if led_flash < FLASH_EPSILON {
                0.0
            } else {
                led_flash
            };
            if !self.state.leds[led_idx].enabled {
                continue;
            }
            let next_phase = self.state.leds[led_idx].phase + h / self.state.leds[led_idx].period_s;
            if next_phase < 1.0 {
                self.state.leds[led_idx].phase = next_phase;
                continue;
            }
            let led_reset_phase = wrap_unit(next_phase);
            self.state.leds[led_idx].phase = led_reset_phase;
            self.state.leds[led_idx].flash_intensity = 1.0;

            let led_pos = self.state.leds[led_idx].position;
            let strength = self.state.leds[led_idx].strength;
            let (alpha, beta) = ms_affine(strength, params.concavity, exp_b_minus_1);

            for i in 0..self.state.phases.len() {
                if self.fired_flag[i] {
                    continue;
                }
                if let Some(lp) = led_pos {
                    let pos_i = self.state.positions[i];
                    if params.visibility_radius.is_finite() && (pos_i - lp).length_squared() > r2 {
                        continue;
                    }
                    if has_box_occluders && self.state.occluders.iter().any(|o| o.blocks(lp, pos_i))
                    {
                        continue;
                    }
                    if has_custom_occluder && custom_occluded(lp, pos_i) {
                        continue;
                    }
                }
                let pre_phi = self.state.phases[i];
                if params.adaptation_rate > 0.0 {
                    adapt_frequency(
                        &mut self.state.frequencies[i],
                        self.state.natural_frequencies[i],
                        pre_phi,
                        1.0,
                        params,
                    );
                }
                if self.refractory[i] <= 0.0 && strength > 0.0 {
                    let jumped = alpha * pre_phi + beta;
                    if jumped >= 1.0 {
                        self.absorb_firefly(i, led_reset_phase);
                    } else {
                        self.state.phases[i] = jumped;
                    }
                }
            }
        }
    }

    pub(crate) fn propagate_all_to_all(&mut self, exp_b_minus_1: f64) {
        let params = self.state.params;
        let n = self.state.phases.len();
        for _ in 0..MAX_CASCADE_WAVES {
            if self.wave_firers.is_empty() || self.all_fired.len() == n {
                break;
            }
            let k = self.wave_firers.len();
            let mut sum_reset = 0.0;
            for &j in &self.wave_firers {
                sum_reset += self.state.phases[j];
            }
            let target_reset = sum_reset / (k as f64);
            let delta_x = (k as f64) * params.epsilon;
            let (alpha, beta) = ms_affine(delta_x, params.concavity, exp_b_minus_1);
            let adapt_weight = delta_x.min(0.25);

            self.next_wave.clear();
            for i in 0..n {
                if self.fired_flag[i] {
                    continue;
                }
                let pre_phi = self.state.phases[i];
                if params.adaptation_rate > 0.0 {
                    adapt_frequency(
                        &mut self.state.frequencies[i],
                        self.state.natural_frequencies[i],
                        pre_phi,
                        adapt_weight,
                        params,
                    );
                }
                if self.refractory[i] <= 0.0 {
                    let jumped = alpha * pre_phi + beta;
                    if jumped >= 1.0 {
                        self.state.phases[i] = target_reset;
                        self.state.flashes[i] = 1.0;
                        self.refractory[i] = params.refractory_s;
                        self.fired_flag[i] = true;
                        self.all_fired.push(i);
                        self.next_wave.push(i);
                    } else {
                        self.state.phases[i] = jumped;
                    }
                }
            }
            core::mem::swap(&mut self.wave_firers, &mut self.next_wave);
        }
    }

    pub(crate) fn propagate_spatial<F>(
        &mut self,
        exp_b_minus_1: f64,
        has_custom_occluder: bool,
        custom_occluded: &mut F,
    ) where
        F: FnMut(Vec3, Vec3) -> bool,
    {
        let params = self.state.params;
        let r2 = params.visibility_radius * params.visibility_radius;
        let check_radius = params.visibility_radius.is_finite();
        let has_box = !self.state.occluders.is_empty();
        let has_occ = has_box || has_custom_occluder;
        let (alpha_1, beta_1) = ms_affine(params.epsilon, params.concavity, exp_b_minus_1);
        let max_waves = if self.spatial.all_to_all {
            MAX_CASCADE_WAVES
        } else {
            1
        };

        for _ in 0..max_waves {
            if self.wave_firers.is_empty() {
                break;
            }
            self.touched.clear();
            for idx_pos in 0..self.wave_firers.len() {
                let j = self.wave_firers[idx_pos];
                let pos_j = self.state.positions[j];
                let phase_j = self.state.phases[j];

                if self.spatial.all_to_all {
                    for i in 0..self.state.positions.len() {
                        if self.fired_flag[i] {
                            continue;
                        }
                        let pos_i = self.state.positions[i];
                        if has_box && self.state.occluders.iter().any(|o| o.blocks(pos_j, pos_i)) {
                            continue;
                        }
                        if has_custom_occluder && custom_occluded(pos_j, pos_i) {
                            continue;
                        }
                        if self.pending_pulses[i] == 0 {
                            self.touched.push(i);
                            self.trigger_phase[i] = phase_j;
                        }
                        self.pending_pulses[i] += 1;
                    }
                } else {
                    let cell_j = self.spatial.cells[j];
                    let no_adapt = params.adaptation_rate == 0.0;
                    self.spatial.for_each_candidate_cell(cell_j, |i, pos_i| {
                        if self.fired_flag[i] || (no_adapt && self.refractory[i] > 0.0) {
                            return;
                        }
                        if check_radius && (pos_i - pos_j).length_squared() > r2 {
                            return;
                        }
                        if has_occ {
                            if has_box
                                && self.state.occluders.iter().any(|o| o.blocks(pos_j, pos_i))
                            {
                                return;
                            }
                            if has_custom_occluder && custom_occluded(pos_j, pos_i) {
                                return;
                            }
                        }
                        if self.pending_pulses[i] == 0 {
                            self.touched.push(i);
                            self.trigger_phase[i] = phase_j;
                        }
                        self.pending_pulses[i] += 1;
                    });
                }
            }

            self.next_wave.clear();
            for idx_pos in 0..self.touched.len() {
                let i = self.touched[idx_pos];
                let k = self.pending_pulses[i];
                self.pending_pulses[i] = 0;
                if k == 0 || self.fired_flag[i] {
                    continue;
                }
                let pre_phi = self.state.phases[i];
                let delta_x = (k as f64) * params.epsilon;
                if params.adaptation_rate > 0.0 {
                    adapt_frequency(
                        &mut self.state.frequencies[i],
                        self.state.natural_frequencies[i],
                        pre_phi,
                        delta_x.min(0.25),
                        params,
                    );
                }
                if self.refractory[i] <= 0.0 {
                    let (alpha, beta) = if k == 1 {
                        (alpha_1, beta_1)
                    } else {
                        ms_affine(delta_x, params.concavity, exp_b_minus_1)
                    };
                    let jumped = alpha * pre_phi + beta;
                    if jumped >= 1.0 {
                        self.state.phases[i] = self.trigger_phase[i];
                        self.state.flashes[i] = 1.0;
                        self.refractory[i] = params.refractory_s;
                        self.fired_flag[i] = true;
                        self.all_fired.push(i);
                        self.next_wave.push(i);
                    } else {
                        self.state.phases[i] = jumped;
                    }
                }
            }
            core::mem::swap(&mut self.wave_firers, &mut self.next_wave);
        }
    }

    #[inline]
    pub(crate) fn absorb_firefly(&mut self, i: usize, reset_phase: f64) {
        self.state.phases[i] = reset_phase;
        self.state.flashes[i] = 1.0;
        self.refractory[i] = self.state.params.refractory_s;
        self.fired_flag[i] = true;
        self.all_fired.push(i);
        self.wave_firers.push(i);
    }
}
