//! Simulation stepping, interactive preset mutations (Hohmann launch, Trojan
//! seeding, scale/integrator switches), and diagnostic readout aggregation for
//! [`OrbitsView`].

use std::vec::Vec;

use core::f64::consts::{PI, TAU};

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{
    float::{abs, atan2, sin_cos, sqrt},
    Vec3,
};
use simbiguity_orbits::{
    classify_resonance, hohmann, l1_distance_from_secondary, period_ratio, resonant_angle,
    vis_viva, BodyId, Integrator, OrbitsError, ResonanceBehaviour, System, AU, DAY, GM_EARTH_MOON,
    GM_JUPITER, GM_SUN, JPL_J2000_PLANETS,
};

use crate::presets::{preset_camera, PresetKind, ScaleMode};
use crate::readouts::{format_readouts, OrbitsReadoutData};
use crate::scene::OrbitsView;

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

        let sample_stride = if self.preset == PresetKind::Resonance {
            (n_steps / 240).max(1)
        } else if self.preset == PresetKind::Showdown {
            (n_steps / 120).max(1)
        } else {
            1
        };

        for step_i in 0..n_steps {
            self.system.try_step(Seconds(actual_dt))?;

            if let Some((ref mut lf, _)) = self.showdown_leapfrog {
                lf.try_step(Seconds(actual_dt))?;
            }
            if let Some((ref mut rk, _)) = self.showdown_rk4 {
                rk.try_step(Seconds(actual_dt))?;
            }

            if self.preset == PresetKind::Hohmann {
                self.update_hohmann_flight();
            }

            if self.preset == PresetKind::Resonance && (step_i + 1) % sample_stride == 0 {
                self.record_resonance_sample();
            }
            if self.preset == PresetKind::Showdown && (step_i + 1) % sample_stride == 0 {
                self.record_showdown_sample();
            }
        }

        if self.preset == PresetKind::Hohmann {
            self.rebuild_hohmann_trail();
        }
        self.sync_scene_transforms();
        self.refresh_readouts();
        Ok(())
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

    pub(crate) fn record_resonance_sample(&mut self) {
        let Some(nep_pos) = self.planet_indices.iter().position(|&p| p == 7) else {
            return;
        };
        let Some(plu_pos) = self.planet_indices.iter().position(|&p| p == 8) else {
            return;
        };
        let nep_id = BodyId(nep_pos + 1);
        let plu_id = BodyId(plu_pos + 1);
        let sep_au =
            (self.system.bodies()[plu_id.0].pos - self.system.bodies()[nep_id.0].pos).length() / AU;
        if sep_au < self.neptune_pluto_min_au {
            self.neptune_pluto_min_au = sep_au;
        }
        if let (Ok(el_n), Ok(el_p)) = (
            self.system.osculating_elements(nep_id),
            self.system.osculating_elements(plu_id),
        ) {
            let phi = resonant_angle(
                2,
                1,
                el_n.mean_longitude(),
                el_p.mean_longitude(),
                el_p.longitude_of_periapsis(),
            );
            let yr = self.system.time_s() / (365.25 * DAY);
            if self.resonance_series.len() >= 260 {
                self.resonance_series.remove(0);
            }
            self.resonance_series.push((yr, phi.to_degrees()));
        }
    }

    pub(crate) fn record_showdown_sample(&mut self) {
        let yr = self.system.time_s() / (365.25 * DAY);
        let ey = abs((self.system.energy() - self.initial_energy) / self.initial_energy);
        let el = self
            .showdown_leapfrog
            .as_ref()
            .map_or(0.0, |(s, e0)| abs((s.energy() - *e0) / *e0));
        let er = self
            .showdown_rk4
            .as_ref()
            .map_or(0.0, |(s, e0)| abs((s.energy() - *e0) / *e0));
        if self.showdown_series.len() >= 180 {
            self.showdown_series.remove(0);
        }
        self.showdown_series.push((yr, ey, el, er));
    }

    pub(crate) fn refresh_readouts(&mut self) {
        let sun = self.system.bodies()[0];
        let elapsed_days = self.system.time_s() / DAY;
        let rel_energy_err =
            abs((self.system.energy() - self.initial_energy) / self.initial_energy);
        let rel_ang_mom_err = if self.initial_ang_mom > 0.0 {
            abs(
                (self.system.angular_momentum().length() - self.initial_ang_mom)
                    / self.initial_ang_mom,
            )
        } else {
            0.0
        };

        let merc_rec = &JPL_J2000_PLANETS[0];
        let merc_a = merc_rec.a_au * AU;
        let merc_peri =
            vis_viva(merc_a * (1.0 - merc_rec.e), merc_a, GM_SUN).unwrap_or(0.0) / 1000.0;
        let merc_aph =
            vis_viva(merc_a * (1.0 + merc_rec.e), merc_a, GM_SUN).unwrap_or(0.0) / 1000.0;
        let mercury_speed_km_s = self
            .planet_indices
            .iter()
            .position(|&p| p == 0)
            .map(|i| (self.system.bodies()[i + 1].vel - sun.vel).length() / 1000.0)
            .unwrap_or(merc_peri);

        let r1 = JPL_J2000_PLANETS[2].a_au * AU;
        let r2 = JPL_J2000_PLANETS[self.hohmann_target_planet].a_au * AU;
        let tr = hohmann(r1, r2, GM_SUN).ok();
        let hohmann_dv1_km_s = tr.map_or(0.0, |t| t.dv1 / 1000.0);
        let hohmann_dv2_km_s = tr.map_or(0.0, |t| t.dv2 / 1000.0);
        let hohmann_total_km_s = tr.map_or(0.0, |t| t.total / 1000.0);
        let hohmann_time_days = tr.map_or(0.0, |t| t.transfer_time / DAY);
        let hohmann_remaining_days = (hohmann_time_days - elapsed_days).max(0.0);
        let (craft_radius_au, craft_speed_km_s) =
            self.system.particles().first().map_or((1.0, 29.78), |p| {
                (
                    (p.pos - sun.pos).length() / AU,
                    (p.vel - sun.vel).length() / 1000.0,
                )
            });
        let craft_status = if self.hohmann_arrived {
            "Arrived & circularised"
        } else if self.preset == PresetKind::Hohmann {
            "Coasting on transfer ellipse"
        } else {
            "Standby"
        };

        let mu_se = GM_EARTH_MOON / (GM_SUN + GM_EARTH_MOON);
        let sun_earth_l1_km = l1_distance_from_secondary(mu_se, AU).unwrap_or(0.0) / 1000.0;
        let jupiter_mu = GM_JUPITER / (GM_SUN + GM_JUPITER);
        let (trojans_bound, trojans_total, trojans_max_dev_deg, l1_escaped, l1_total) =
            self.compute_trojan_metrics();
        let (neptune_pluto_ratio, resonance_angle_deg, resonance_half_amp_deg, resonance_status) =
            self.compute_resonance_metrics();

        let integrator_name = match self.system.integrator() {
            Integrator::Yoshida4 => "Yoshida4 (4th-order symplectic)",
            Integrator::Leapfrog => "Leapfrog (2nd-order KDK)",
            Integrator::WisdomHolman => "Wisdom-Holman (Kepler split)",
            Integrator::Rk4 => "RK4 (non-symplectic)",
        };

        let data = OrbitsReadoutData {
            preset: self.preset,
            scale_mode: self.scale_mode,
            integrator_name,
            elapsed_days,
            days_per_sec: self.days_per_sec,
            rel_energy_err,
            rel_ang_mom_err,
            mercury_speed_km_s,
            mercury_peri_km_s: merc_peri,
            mercury_aph_km_s: merc_aph,
            equal_area_spread: self.equal_area_spread,
            hohmann_dv1_km_s,
            hohmann_dv2_km_s,
            hohmann_total_km_s,
            hohmann_time_days,
            hohmann_remaining_days,
            craft_radius_au,
            craft_speed_km_s,
            craft_status,
            trojans_bound,
            trojans_total,
            trojans_max_dev_deg,
            l1_escaped,
            l1_total,
            sun_earth_l1_km,
            jupiter_mu,
            neptune_pluto_ratio,
            resonance_angle_deg,
            resonance_half_amp_deg,
            resonance_status,
            neptune_pluto_min_au: if self.neptune_pluto_min_au.is_finite() {
                self.neptune_pluto_min_au
            } else {
                18.5
            },
            resonance_series: self.resonance_series.clone(),
            showdown_series: self.showdown_series.clone(),
        };

        format_readouts(&data, &mut self.text);
    }

    fn compute_trojan_metrics(&self) -> (usize, usize, f64, usize, usize) {
        if self.preset != PresetKind::Trojans {
            return (0, 0, 0.0, 0, 0);
        }
        let Some(jup_idx) = self.planet_indices.iter().position(|&p| p == 4) else {
            return (0, 0, 0.0, 0, 0);
        };
        let sun = self.system.bodies()[0];
        let jup = self.system.bodies()[jup_idx + 1];
        let r_j = jup.pos - sun.pos;
        let theta_j = atan2(r_j.y, r_j.x);
        let mu_j = jup.gm / (sun.gm + jup.gm);
        let d_l1 = l1_distance_from_secondary(mu_j, r_j.length()).unwrap_or(0.0);
        let l1_pos = sun.pos + r_j * ((r_j.length() - d_l1) / r_j.length());

        let parts = self.system.particles();
        let n4 = self.trojan_l4_count.min(parts.len());
        let n5 = self.trojan_l5_count.min(parts.len().saturating_sub(n4));
        let l1_slice = &parts[n4 + n5..];

        let mut bound = 0usize;
        let mut max_dev_deg = 0.0_f64;
        for (idx, p) in parts[..n4 + n5].iter().enumerate() {
            let rp = p.pos - sun.pos;
            let theta_p = atan2(rp.y, rp.x);
            let target = if idx < n4 {
                theta_j + PI / 3.0
            } else {
                theta_j - PI / 3.0
            };
            let mut diff = (theta_p - target) % TAU;
            if diff > PI {
                diff -= TAU;
            }
            if diff < -PI {
                diff += TAU;
            }
            let dev_deg = abs(diff).to_degrees();
            if dev_deg <= 35.0 {
                bound += 1;
            }
            if dev_deg > max_dev_deg {
                max_dev_deg = dev_deg;
            }
        }

        let mut escaped = 0usize;
        for p in l1_slice {
            if (p.pos - l1_pos).length() >= 0.1 * AU {
                escaped += 1;
            }
        }
        (bound, n4 + n5, max_dev_deg, escaped, l1_slice.len())
    }

    fn compute_resonance_metrics(&self) -> (f64, f64, f64, &'static str) {
        let ratio =
            period_ratio(JPL_J2000_PLANETS[8].a_au, JPL_J2000_PLANETS[7].a_au).unwrap_or(1.5);
        let last_phi = self.resonance_series.last().map_or(242.96, |&(_, phi)| phi);
        if self.resonance_series.len() < 3 {
            return (ratio, last_phi, 0.0, "Librating");
        }
        let rads: Vec<f64> = self
            .resonance_series
            .iter()
            .map(|&(_, deg)| deg.to_radians())
            .collect();
        match classify_resonance(&rads) {
            Ok(ResonanceBehaviour::Librating {
                half_amplitude_rad, ..
            }) => (
                ratio,
                last_phi,
                half_amplitude_rad.to_degrees(),
                "Librating",
            ),
            _ => (ratio, last_phi, 180.0, "Circulating"),
        }
    }
}
