//! Simulation stepping and interactive preset mutations (Hohmann launch,
//! Trojan seeding, Kozai inclination reset, scale/integrator switches) for
//! [`OrbitsView`].

use core::f64::consts::TAU;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{
    float::{sin_cos, sqrt},
    Vec3,
};
use simbiguity_orbits::{
    hohmann, kozai_constant, l1_distance_from_secondary, BodyId, Integrator, OrbitsError, System,
    AU, DAY, GM_SUN, JPL_J2000_PLANETS,
};

use crate::presets::{preset_camera, PresetKind, ScaleMode};
use crate::scene::OrbitsView;

pub(crate) fn sample_stride_for_preset(preset: PresetKind, n_steps: usize) -> usize {
    match preset {
        PresetKind::Resonance => (n_steps / 240).max(1),
        PresetKind::Showdown => (n_steps / 120).max(1),
        PresetKind::Kozai => (n_steps / 60).max(1),
        _ => 1,
    }
}

impl OrbitsView {
    /// Advances the simulation by `days` simulated days using fixed substeps.
    pub fn step_days(&mut self, days: f64) -> Result<(), OrbitsError> {
        if !days.is_finite() || days <= 0.0 {
            return Err(OrbitsError::InvalidParameter {
                name: "days",
                value: days,
            });
        }
        let target_s = days * DAY;
        let dt_s = self.preset.step_dt_s();
        let n_steps = ((target_s / dt_s) as usize).max(1);
        let actual_dt = if target_s < dt_s { target_s } else { dt_s };
        let sample_stride = sample_stride_for_preset(self.preset, n_steps);

        for step_i in 0..n_steps {
            self.system.try_step(Seconds(actual_dt))?;
            if let Some((ref mut lf, _)) = self.showdown_leapfrog {
                lf.try_step(Seconds(actual_dt))?;
            }
            if let Some((ref mut rk, _)) = self.showdown_rk4 {
                rk.try_step(Seconds(actual_dt))?;
            }
            self.step_preset_callbacks(step_i, sample_stride);
        }

        if self.preset == PresetKind::Hohmann {
            self.rebuild_hohmann_trail();
        }
        if self.preset == PresetKind::Kozai {
            self.rebuild_kozai_planet_trail();
        }
        self.sync_scene_transforms();
        self.refresh_readouts();
        Ok(())
    }

    fn step_preset_callbacks(&mut self, step_i: usize, sample_stride: usize) {
        if self.preset == PresetKind::Hohmann {
            self.update_hohmann_flight();
        }
        if (step_i + 1) % sample_stride != 0 {
            return;
        }
        match self.preset {
            PresetKind::Resonance => self.record_resonance_sample(),
            PresetKind::Showdown => self.record_showdown_sample(),
            PresetKind::Kozai => self.record_kozai_sample(),
            _ => {}
        }
    }

    /// Switches between Orrery (log-radial) and True Scale (linear AU) views.
    pub fn set_scale_mode(&mut self, mode: ScaleMode) {
        if self.scale_mode != mode {
            self.scale_mode = mode;
            self.camera = preset_camera(self.preset, mode);
            self.rebuild_static_trails();
            if self.preset == PresetKind::Inner {
                self.rebuild_mercury_wedges();
            }
            if self.preset == PresetKind::Hohmann {
                self.rebuild_hohmann_trail();
            }
            self.sync_scene_transforms();
            self.refresh_readouts();
        }
    }

    /// Sets the active integrator on the primary system (`0=Yoshida4, 1=Leapfrog, 2=WisdomHolman, 3=Rk4`).
    pub fn set_integrator(&mut self, integrator: Integrator) {
        self.system.set_integrator(integrator);
        self.refresh_readouts();
    }

    /// Sets the configured time rate (days per real second).
    pub fn set_time_rate(&mut self, days_per_sec: f64) -> Result<(), OrbitsError> {
        if !days_per_sec.is_finite() || days_per_sec <= 0.0 {
            return Err(OrbitsError::InvalidParameter {
                name: "days_per_sec",
                value: days_per_sec,
            });
        }
        self.days_per_sec = days_per_sec;
        self.refresh_readouts();
        Ok(())
    }

    /// Resets the Kozai–Lidov binary system with initial planet inclination
    /// `inclination_deg` (degrees, `0..=180`), keeping the active integrator.
    pub fn set_kozai_inclination(&mut self, inclination_deg: f64) -> Result<(), OrbitsError> {
        if !inclination_deg.is_finite() || !(0.0..=180.0).contains(&inclination_deg) {
            return Err(OrbitsError::InvalidParameter {
                name: "inclination_deg",
                value: inclination_deg,
            });
        }
        let inc_rad = inclination_deg.to_radians();
        self.system = System::planet_in_binary_kozai(inc_rad, self.system.integrator())?;
        self.initial_energy = self.system.energy();
        self.initial_ang_mom = self.system.angular_momentum().length();
        self.kozai_init_incl_deg = inclination_deg;
        self.kozai_initial_constant = kozai_constant(0.01, inc_rad);
        self.kozai_observed_e_max = 0.01;
        self.kozai_series.clear();
        self.record_kozai_sample();
        self.rebuild_static_trails();
        self.sync_scene_transforms();
        self.refresh_readouts();
        Ok(())
    }

    /// Launches a Hohmann transfer spacecraft from Earth toward `target`
    /// (`0 = Mars`, `1 = Venus`, `2 = Jupiter`).
    pub fn launch_hohmann(&mut self, target: u32) -> Result<(), OrbitsError> {
        let target_planet_idx = match target {
            0 => 3, // Mars
            1 => 1, // Venus
            2 => 4, // Jupiter
            _ => {
                return Err(OrbitsError::InvalidParameter {
                    name: "target",
                    value: f64::from(target),
                })
            }
        };
        self.hohmann_target_planet = target_planet_idx;

        let r1 = JPL_J2000_PLANETS[2].a_au * AU;
        let r2 = JPL_J2000_PLANETS[target_planet_idx].a_au * AU;
        let transfer = hohmann(r1, r2, GM_SUN)?;

        let mut sys = System::with_seed(Integrator::Yoshida4, self.seed);
        sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO)?;

        for &p_idx in &self.planet_indices {
            let rec = &JPL_J2000_PLANETS[p_idx];
            let r = rec.a_au * AU;
            let v_circ = sqrt(GM_SUN / r);
            let theta = if p_idx == 2 {
                0.0
            } else if p_idx == target_planet_idx {
                transfer.departure_phase_angle
            } else {
                rec.l_deg.to_radians()
            };
            let (st, ct) = sin_cos(theta);
            let pos = Vec3::new(r * ct, r * st, 0.0);
            let vel = Vec3::new(-v_circ * st, v_circ * ct, 0.0);
            sys.add_body(rec.gm, pos, vel)?;
        }

        let v_earth = sqrt(GM_SUN / r1);
        let sign = if r2 >= r1 { 1.0 } else { -1.0 };
        let v_launch = v_earth + sign * transfer.dv1;
        let eps = 0.006_f64;
        let (se, ce) = sin_cos(eps);
        let p_craft = Vec3::new(r1 * ce, r1 * se, 0.0);
        let v_craft = Vec3::new(-v_launch * se, v_launch * ce, 0.0);
        sys.add_test_particle(p_craft, v_craft)?;
        sys.shift_to_barycentre();

        self.system = sys;
        self.initial_energy = self.system.energy();
        self.initial_ang_mom = self.system.angular_momentum().length();
        self.hohmann_launch_day = 0.0;
        self.hohmann_arrived = false;
        self.hohmann_trail_m.clear();
        if let Some(p) = self.system.particles().first() {
            self.hohmann_trail_m
                .push(p.pos - self.system.bodies()[0].pos);
        }
        self.rebuild_static_trails();
        self.rebuild_hohmann_trail();
        self.sync_scene_transforms();
        self.refresh_readouts();
        Ok(())
    }

    fn update_hohmann_flight(&mut self) {
        let sun_pos = self.system.bodies()[0].pos;
        let Some(p) = self.system.particles().first().copied() else {
            return;
        };
        let rel = p.pos - sun_pos;
        if self.hohmann_trail_m.len() < 400 {
            self.hohmann_trail_m.push(rel);
        }

        if !self.hohmann_arrived {
            let r1 = JPL_J2000_PLANETS[2].a_au * AU;
            let r2 = JPL_J2000_PLANETS[self.hohmann_target_planet].a_au * AU;
            if let Ok(tr) = hohmann(r1, r2, GM_SUN) {
                let elapsed_s = self.system.time_s() - self.hohmann_launch_day * DAY;
                if elapsed_s >= tr.transfer_time {
                    let sign = if r2 >= r1 { 1.0 } else { -1.0 };
                    if let Some(v_hat) = (p.vel - self.system.bodies()[0].vel).normalize() {
                        self.system
                            .apply(simbiguity_orbits::SystemInput::ApplyParticleImpulse {
                                index: 0,
                                dv: v_hat * (sign * tr.dv2),
                            });
                    }
                    self.hohmann_arrived = true;
                }
            }
        }
    }

    /// Seeds Trojan test particles around Jupiter's L4 & L5 plus an unstable
    /// comparison swarm at L1.
    pub fn add_trojans(&mut self, count: u32) -> Result<(), OrbitsError> {
        let jup_body_idx = self
            .planet_indices
            .iter()
            .position(|&p| p == 4)
            .map(|i| i + 1)
            .ok_or(OrbitsError::EmptySystem)?;

        let per_group = (count as usize).clamp(6, 200) / 3;
        let l4_n = per_group.max(4);
        let l5_n = per_group.max(4);
        let l1_n = per_group.max(4);

        self.system.clear_test_particles();
        self.system
            .seed_trojan_swarm(BodyId(0), BodyId(jup_body_idx), l4_n, true, 0.12 * AU)?;
        self.system
            .seed_trojan_swarm(BodyId(0), BodyId(jup_body_idx), l5_n, false, 0.12 * AU)?;

        let sun = self.system.bodies()[0];
        let jup = self.system.bodies()[jup_body_idx];
        let r_j = jup.pos - sun.pos;
        let v_j = jup.vel - sun.vel;
        let mu_j = jup.gm / (sun.gm + jup.gm);
        let d_l1 = l1_distance_from_secondary(mu_j, r_j.length())?;
        let r_hat = r_j.normalize().unwrap_or(Vec3::X);
        let h_hat = r_j.cross(v_j).normalize().unwrap_or(Vec3::Z);
        let t_hat = h_hat.cross(r_hat);
        let frac = (r_j.length() - d_l1) / r_j.length();
        let l1_pos = sun.pos + r_j * frac;
        let l1_vel = sun.vel + v_j * frac;

        for k in 0..l1_n {
            let phase = (k as f64 / l1_n as f64) * TAU;
            let (sp, cp) = sin_cos(phase);
            let jitter = 0.045 * AU;
            let pos = l1_pos + r_hat * (jitter * cp) + t_hat * (jitter * sp);
            let vel = l1_vel + t_hat * (40.0 * cp);
            self.system.add_test_particle(pos, vel)?;
        }

        self.trojan_l4_count = l4_n;
        self.trojan_l5_count = l5_n;
        self.trojan_l1_count = l1_n;
        self.sync_scene_transforms();
        self.refresh_readouts();
        Ok(())
    }
}
