//! Kelvin-Helmholtz folding aurora curtain dynamics implementing
//! `simbiguity_core::Simulation` and `simbiguity_core::Snapshot`.
//!
//! An auroral arc is modelled as an ordered ribbon of field-aligned electron
//! precipitation rays (`CurtainRay`) spanning east-west across the polar oval.
//! Magnetospheric velocity shear across the arc drives Kelvin-Helmholtz
//! folding waves and travelling Alfvénic ray striations, while a seeded
//! `Rng` generates deterministic substorm flickering.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

pub use crate::curtain_state::{
    AuroraConfig, AuroraInput, AuroraSnapshot, AuroraState, CurtainRay,
};
use crate::error::AuroraError;

/// Deterministic Kelvin-Helmholtz folding aurora curtain engine.
#[derive(Debug, Clone, PartialEq)]
pub struct AuroraCurtainSim {
    state: AuroraState,
    rng: Rng,
    kh_modes: [f64; 4],
    kh_phases: [f64; 4],
}

impl AuroraCurtainSim {
    /// Creates a new deterministic aurora curtain simulation from `config`.
    pub fn new(config: AuroraConfig) -> Result<Self, AuroraError> {
        config.validate()?;
        let mut rng = Rng::new(config.seed);
        let kh_modes = [1.0, 2.0, 3.0, 5.0];
        let mut kh_phases = [0.0; 4];
        for p in &mut kh_phases {
            *p = rng.range(0.0, TAU);
        }

        let n = config.ray_count;
        let mut rays = Vec::with_capacity(n);
        let inv_n = 1.0 / ((n - 1) as f64);
        for i in 0..n {
            let u = (i as f64) * inv_n;
            let x = (u - 0.5) * config.span;
            let phase = rng.range(0.0, TAU);
            let env = float::sin(u * core::f64::consts::PI);
            let flux = (0.45 + 0.55 * env) * (0.85 + 0.3 * float::sin(phase));
            rays.push(CurtainRay {
                arc_u: u,
                x,
                z: 0.0,
                vx: 0.0,
                vz: 0.0,
                flux,
                alfven_phase: phase,
                fold_curl: 0.0,
            });
        }

        let mut sim = Self {
            state: AuroraState {
                time_s: 0.0,
                kp_index: config.kp_index,
                electron_energy_kev: config.electron_energy_kev,
                shear_rate: config.shear_rate,
                substorm_pulse: 0.0,
                span: config.span,
                rays,
            },
            rng,
            kh_modes,
            kh_phases,
        };
        // Initialize geometry to match t = 0 fold field cleanly.
        sim.evaluate_fold_kinematics(0.0);
        Ok(sim)
    }

    /// Computes a deterministic 64-bit FNV-1a fingerprint over every state
    /// field and curtain ray for bit-exact replay verification.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, bits: u64| {
            *hash ^= bits;
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(&mut h, self.state.time_s.to_bits());
        mix(&mut h, self.state.kp_index.to_bits());
        mix(&mut h, self.state.electron_energy_kev.to_bits());
        mix(&mut h, self.state.shear_rate.to_bits());
        mix(&mut h, self.state.substorm_pulse.to_bits());
        for &p in &self.kh_phases {
            mix(&mut h, p.to_bits());
        }
        for r in &self.state.rays {
            mix(&mut h, r.x.to_bits());
            mix(&mut h, r.z.to_bits());
            mix(&mut h, r.vx.to_bits());
            mix(&mut h, r.vz.to_bits());
            mix(&mut h, r.flux.to_bits());
            mix(&mut h, r.alfven_phase.to_bits());
            mix(&mut h, r.fold_curl.to_bits());
        }
        h
    }

    /// Updates ray ribbon positions and field-aligned ray fluxes using coupled
    /// Kelvin-Helmholtz shear folding + Alfvénic dispersion without heap
    /// allocations.
    fn evaluate_fold_kinematics(&mut self, dt: f64) {
        let n = self.state.rays.len();
        if n < 2 {
            return;
        }
        let kp_norm = float::clamp_f64(self.state.kp_index / 9.0, 0.0, 1.0);
        let activity = 0.35 + 1.35 * kp_norm + 0.75 * self.state.substorm_pulse;
        let shear = self.state.shear_rate * (0.65 + 1.15 * kp_norm);
        let span = self.state.span;
        let t = self.state.time_s;

        // Advance Kelvin-Helmholtz dispersive mode phases.
        if dt > 0.0 {
            for (k, (&m, ph)) in self
                .kh_modes
                .iter()
                .zip(self.kh_phases.iter_mut())
                .enumerate()
            {
                let speed = shear * (0.55 + 0.35 * m) * if k % 2 == 0 { 1.0 } else { -0.82 };
                *ph = (*ph + speed * dt) % TAU;
            }
        }

        // Precompute mode amplitudes scaled by geomagnetic activity.
        let amp_z = [
            span * 0.14 * activity,
            span * 0.075 * activity,
            span * 0.042 * activity * (0.5 + 0.8 * kp_norm),
            span * 0.022 * activity * (0.3 + 1.1 * kp_norm),
        ];
        // Horizontal roll-up (S-shaped Kelvin-Helmholtz vortex folds where
        // steep z-gradients curl back along x).
        let rollup_strength =
            span * 0.055 * (0.25 + 1.35 * kp_norm + 0.6 * self.state.substorm_pulse);

        let inv_n = 1.0 / ((n - 1) as f64);
        let relax = if dt > 0.0 {
            1.0 - float::exp(-2.8 * dt)
        } else {
            1.0
        };

        for (i, ray) in self.state.rays.iter_mut().enumerate() {
            let u = (i as f64) * inv_n;
            let base_x = (u - 0.5) * span;
            let edge_taper = float::sin(u * core::f64::consts::PI);
            let smooth_taper = edge_taper * (0.45 + 0.55 * edge_taper);

            let mut target_z = 0.0;
            let mut dz_du = 0.0;
            let mut target_x_off = 0.0;
            for (k, &amp) in amp_z.iter().enumerate() {
                let k_wave = self.kh_modes[k] * TAU;
                let arg = k_wave * u + self.kh_phases[k];
                let (s, c) = float::sin_cos(arg);
                target_z += amp * s;
                dz_du += amp * k_wave * c;
                // Phase-quadrature roll-up produces classic auroral S-folds and hooks.
                if k >= 1 {
                    let fold_w = 1.0 / (k as f64);
                    target_x_off += rollup_strength * fold_w * c * (0.5 + 0.5 * s);
                }
            }
            target_z *= smooth_taper;
            target_x_off *= smooth_taper;

            let target_x = base_x + target_x_off;
            if dt > 0.0 {
                let prev_x = ray.x;
                let prev_z = ray.z;
                ray.x += (target_x - ray.x) * relax;
                ray.z += (target_z - ray.z) * relax;
                ray.vx = (ray.x - prev_x) / dt;
                ray.vz = (ray.z - prev_z) / dt;
            } else {
                ray.x = target_x;
                ray.z = target_z;
                ray.vx = 0.0;
                ray.vz = 0.0;
            }

            // Local fold curl brightens where the ribbon bends steeply (parallel
            // electric fields / upward field-aligned current sheets concentrate at folds).
            let slope = float::abs(dz_du) / span.max(1.0);
            ray.fold_curl = float::clamp_f64(slope * 0.42, 0.0, 2.2);

            // Alfvénic ray striations drift rapidly along the curtain.
            let alfven_speed = 1.6 + 3.2 * kp_norm + 2.5 * self.state.substorm_pulse;
            if dt > 0.0 {
                let jitter = (self.rng.next_f64() - 0.5) * 0.25 * (0.3 + kp_norm);
                ray.alfven_phase = (ray.alfven_phase + (alfven_speed + jitter) * dt) % TAU;
            }
            let fine_ray = 0.5 + 0.5 * float::sin(u * 46.0 + ray.alfven_phase + 0.8 * t);
            let coarse_ray = 0.5 + 0.5 * float::sin(u * 15.0 - 0.55 * t + self.kh_phases[1]);
            let striation = 0.35 + 0.40 * fine_ray + 0.45 * coarse_ray;
            let target_flux =
                (0.22 + 0.78 * edge_taper) * striation * (0.85 + 0.45 * ray.fold_curl);
            if dt > 0.0 {
                let flux_relax = 1.0 - float::exp(-5.0 * dt);
                ray.flux += (target_flux - ray.flux) * flux_relax;
            } else {
                ray.flux = target_flux;
            }
        }
    }
}

impl Simulation for AuroraCurtainSim {
    type State = AuroraState;
    type Input = AuroraInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        self.state.time_s += dt_s;
        if self.state.substorm_pulse > 0.0 {
            self.state.substorm_pulse *= float::exp(-0.18 * dt_s);
            if self.state.substorm_pulse < 1e-6 {
                self.state.substorm_pulse = 0.0;
            }
        }
        self.evaluate_fold_kinematics(dt_s);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            AuroraInput::SetKp(kp) => {
                if kp.is_finite() {
                    self.state.kp_index = float::clamp_f64(kp, 0.0, 9.0);
                }
            }
            AuroraInput::SetElectronEnergyKev(e0) => {
                if e0.is_finite() {
                    self.state.electron_energy_kev = float::clamp_f64(e0, 0.2, 25.0);
                }
            }
            AuroraInput::SetShearRate(rate) => {
                if rate.is_finite() {
                    self.state.shear_rate = float::clamp_f64(rate, 0.0, 4.0);
                }
            }
            AuroraInput::TriggerSubstormPulse(strength) => {
                if strength.is_finite() && strength > 0.0 {
                    self.state.substorm_pulse =
                        float::clamp_f64(self.state.substorm_pulse + strength, 0.0, 3.0);
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for AuroraCurtainSim {
    type Snapshot = AuroraSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        AuroraSnapshot {
            state: self.state.clone(),
            rng: self.rng.clone(),
            kh_modes: self.kh_modes,
            kh_phases: self.kh_phases,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.rng = snapshot.rng.clone();
        self.kh_modes = snapshot.kh_modes;
        self.kh_phases = snapshot.kh_phases;
    }
}
