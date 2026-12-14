//! Per-step sensing, steering, motion, deposition, and landmark delivery for [`super::Colony`].

use core::f64::consts::{PI, TAU};
use simbiguity_math::float;

use super::types::{deneubourg_choice_probability, Ant, ColonyConfig, CHANNEL_FOOD, CHANNEL_HOME};
use super::Colony;

impl Colony {
    #[inline]
    fn sample_sensor(&self, channel: usize, x: f64, z: f64) -> (f64, bool) {
        if self.is_blocked(x, z) {
            (0.0, true)
        } else {
            (self.trail.trail_at(channel, x, z), false)
        }
    }

    fn deposit_landmark_beacons(&mut self) {
        self.trail
            .deposit(CHANNEL_HOME, self.nest.x, self.nest.z, 2.5);
        for food in &self.foods {
            if food.remaining > 0.0 {
                self.trail.deposit(CHANNEL_FOOD, food.x, food.z, 2.5);
            }
        }
    }

    fn steer_ant_toward_goal(&self, ant: &mut Ant, cfg: ColonyConfig) -> bool {
        if ant.carrying_food {
            let dx = self.nest.x - ant.x;
            let dz = self.nest.z - ant.z;
            let attract_r = self.nest.radius * 2.4;
            if dx * dx + dz * dz <= attract_r * attract_r {
                ant.heading = steer_toward(ant.heading, float::atan2(dz, dx), cfg.turn_rate * 1.4);
                return true;
            }
            return false;
        }
        let mut best_d2 = f64::INFINITY;
        let mut target_angle = ant.heading;
        for food in &self.foods {
            if food.remaining <= 0.0 {
                continue;
            }
            let dx = food.x - ant.x;
            let dz = food.z - ant.z;
            let d2 = dx * dx + dz * dz;
            let attract_r = food.radius * 2.4;
            if d2 <= attract_r * attract_r && d2 < best_d2 {
                best_d2 = d2;
                target_angle = float::atan2(dz, dx);
            }
        }
        if best_d2.is_finite() {
            ant.heading = steer_toward(ant.heading, target_angle, cfg.turn_rate * 1.4);
            true
        } else {
            false
        }
    }

    fn steer_ant_by_sensors(&mut self, ant: &mut Ant, sense_ch: usize, cfg: ColonyConfig) {
        let (sl_sin, sl_cos) = float::sin_cos(ant.heading + cfg.sensor_angle);
        let (sc_sin, sc_cos) = float::sin_cos(ant.heading);
        let (sr_sin, sr_cos) = float::sin_cos(ant.heading - cfg.sensor_angle);

        let (val_l, blk_l) = self.sample_sensor(
            sense_ch,
            ant.x + sl_cos * cfg.sensor_distance,
            ant.z + sl_sin * cfg.sensor_distance,
        );
        let (val_c, blk_c) = self.sample_sensor(
            sense_ch,
            ant.x + sc_cos * cfg.sensor_distance,
            ant.z + sc_sin * cfg.sensor_distance,
        );
        let (val_r, blk_r) = self.sample_sensor(
            sense_ch,
            ant.x + sr_cos * cfg.sensor_distance,
            ant.z + sr_sin * cfg.sensor_distance,
        );

        let p_left =
            deneubourg_choice_probability(val_l, val_r, cfg.deneubourg_k, cfg.deneubourg_n);
        if blk_c {
            if !blk_l && blk_r {
                ant.heading += cfg.turn_rate * 1.5;
            } else if blk_l && !blk_r {
                ant.heading -= cfg.turn_rate * 1.5;
            } else if self.rng.chance(p_left) {
                ant.heading += cfg.turn_rate * 1.6;
            } else {
                ant.heading -= cfg.turn_rate * 1.6;
            }
        } else {
            if val_c >= val_l && val_c >= val_r && val_c > 0.02 {
                ant.heading += (p_left - 0.5) * 0.6 * cfg.turn_rate;
            } else if val_l > 0.01 || val_r > 0.01 {
                if self.rng.chance(p_left) {
                    ant.heading += cfg.turn_rate;
                } else {
                    ant.heading -= cfg.turn_rate;
                }
            }
            if blk_l && !blk_r {
                ant.heading -= cfg.turn_rate * 0.55;
            } else if blk_r && !blk_l {
                ant.heading += cfg.turn_rate * 0.55;
            }
        }
        ant.heading += self.rng.normal() * cfg.wander_noise;
    }

    fn advance_ant_position(&mut self, ant: &mut Ant, step_dist: f64, wx: f64, wz: f64) {
        let (sin_h, cos_h) = float::sin_cos(ant.heading);
        let nx = ant.x + cos_h * step_dist;
        let nz = ant.z + sin_h * step_dist;

        if !self.is_blocked(nx, nz) {
            ant.x = nx;
            ant.z = nz;
        } else if !self.is_blocked(nx, ant.z) {
            ant.x = nx;
            ant.heading = wrap_angle(-ant.heading);
        } else if !self.is_blocked(ant.x, nz) {
            ant.z = nz;
            ant.heading = wrap_angle(PI - ant.heading);
        } else {
            let delta = if self.rng.chance(0.5) { 1.35 } else { -1.35 };
            ant.heading = wrap_angle(ant.heading + delta);
        }
        ant.x = float::clamp_f64(ant.x, 0.5, wx - 0.51);
        ant.z = float::clamp_f64(ant.z, 0.5, wz - 0.51);
    }

    fn handle_landmark_arrival(&mut self, ant: &mut Ant) {
        if !ant.carrying_food {
            for food in &mut self.foods {
                if food.remaining <= 0.0 {
                    continue;
                }
                let dx = ant.x - food.x;
                let dz = ant.z - food.z;
                if dx * dx + dz * dz <= food.radius * food.radius {
                    food.remaining = (food.remaining - 1.0).max(0.0);
                    ant.carrying_food = true;
                    ant.heading = wrap_angle(ant.heading + PI);
                    ant.deposit_strength = 1.0;
                    ant.steps_since_landmark = 0;
                    break;
                }
            }
        } else {
            let dx = ant.x - self.nest.x;
            let dz = ant.z - self.nest.z;
            if dx * dx + dz * dz <= self.nest.radius * self.nest.radius {
                ant.carrying_food = false;
                ant.heading = wrap_angle(ant.heading + PI);
                ant.deposit_strength = 1.0;
                ant.steps_since_landmark = 0;
                self.state.food_delivered = self.state.food_delivered.saturating_add(1);
            }
        }
    }

    pub(super) fn step_once(&mut self, dt_scale: f64) {
        let cfg = self.config;
        let step_dist = cfg.speed * dt_scale;
        let mut carrying_count = 0usize;
        let mut short_ants = 0usize;
        let mut long_ants = 0usize;
        let (wx, wz) = self.trail.world_size();

        self.deposit_landmark_beacons();

        let n_ants = self.ants.len();
        for i in 0..n_ants {
            let mut ant = self.ants[i];
            let (sense_ch, deposit_ch) = if ant.carrying_food {
                (CHANNEL_HOME, CHANNEL_FOOD)
            } else {
                (CHANNEL_FOOD, CHANNEL_HOME)
            };

            if !self.steer_ant_toward_goal(&mut ant, cfg) {
                self.steer_ant_by_sensors(&mut ant, sense_ch, cfg);
            }
            ant.heading = wrap_angle(ant.heading);

            self.advance_ant_position(&mut ant, step_dist, wx, wz);

            let role_weight = if ant.carrying_food { 1.8 } else { 0.85 };
            let dep = cfg.deposit_amount * role_weight * ant.deposit_strength;
            if dep > 1e-4 {
                self.trail.deposit(deposit_ch, ant.x, ant.z, dep);
            }
            ant.deposit_strength *= cfg.deposit_decay;
            ant.steps_since_landmark = ant.steps_since_landmark.saturating_add(1);

            self.handle_landmark_arrival(&mut ant);

            if ant.carrying_food {
                carrying_count += 1;
            }
            if let Some(mon) = self.bridge_monitor {
                if ant.x >= mon.x_min && ant.x <= mon.x_max {
                    if ant.z < mon.z_split {
                        short_ants += 1;
                    } else {
                        long_ants += 1;
                    }
                }
            }
            self.ants[i] = ant;
        }

        let _ =
            self.trail
                .diffuse_and_evaporate(cfg.diffusion, cfg.evaporation, Some(&self.obstacles));

        self.state.steps = self.state.steps.saturating_add(1);
        self.state.carrying_count = carrying_count;
        self.state.short_branch_ants = short_ants;
        self.state.long_branch_ants = long_ants;
        self.state.short_branch_visits = self
            .state
            .short_branch_visits
            .saturating_add(short_ants as u64);
        self.state.long_branch_visits = self
            .state
            .long_branch_visits
            .saturating_add(long_ants as u64);
        self.state.food_remaining = self.foods.iter().map(|f| f.remaining.max(0.0)).sum();
    }
}

#[inline]
pub(super) fn wrap_angle(mut a: f64) -> f64 {
    while a > PI {
        a -= TAU;
    }
    while a <= -PI {
        a += TAU;
    }
    a
}

#[inline]
pub(super) fn steer_toward(current: f64, target: f64, max_delta: f64) -> f64 {
    let diff = wrap_angle(target - current);
    wrap_angle(current + float::clamp_f64(diff, -max_delta, max_delta))
}
