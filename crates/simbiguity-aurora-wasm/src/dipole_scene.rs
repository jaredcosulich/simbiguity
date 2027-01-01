//! Live Boris-integrated particle state inside the 3D Earth Dipole Magnetic
//! Bottle visualization.

use std::collections::VecDeque;
use std::vec::Vec;

use simbiguity_aurora::{ChargedParticle, DipoleField, DEFAULT_ATMOSPHERE_ALT_KM};
use simbiguity_math::{float, Vec3};

/// Visual scaling: 1 Earth radius (`R_E`) = 1.6 scene units so the globe and
/// L = 3.5..6.5 shells frame cleanly inside the orbit camera.
pub(crate) const RE_SCALE: f64 = 1.6;
pub(crate) const TRAIL_LEN: usize = 72;

/// Converts geomagnetic Cartesian `(x, y, z)` (magnetic north `+z`) into
/// renderer world coordinates (`+y` up, scaled by `RE_SCALE`).
#[inline]
pub(crate) fn geomag_re_to_world(p_re: Vec3) -> Vec3 {
    Vec3::new(p_re.x * RE_SCALE, p_re.z * RE_SCALE, p_re.y * RE_SCALE)
}

/// Live traced particle inside the 3D Dipole Magnetic Bottle.
pub(crate) struct BottleParticle {
    pub particle: ChargedParticle,
    pub is_loss_cone: bool,
    pub l_shell: f64,
    pub lon_rad: f64,
    pub initial_pitch_rad: f64,
    pub speed_m_s: f64,
    pub q_over_m: f64,
    pub trail: VecDeque<Vec3>,
    pub mirror_bounces: u32,
    pub precipitations: u32,
    prev_vpar_sign: f64,
}

/// State of the 3D dipole particle trapping visualization.
pub(crate) struct DipoleBottleState {
    pub dipole: DipoleField,
    pub particles: Vec<BottleParticle>,
    pub elapsed_s: f64,
}

impl DipoleBottleState {
    /// Deterministic initial fingerprint of `DipoleBottleState::new()`, used
    /// by fjord presets to skip unused Boris trajectory warm-up while
    /// preserving bit-exact `AuroraView::fingerprint` parity.
    pub(crate) const INITIAL_FINGERPRINT: u64 = 0x5623_44c7_8f58_1528;
    /// Deterministic initial relative energy drift of `DipoleBottleState::new()`.
    pub(crate) const INITIAL_ENERGY_DRIFT: f64 = 1.708_984_375e-15;
    /// Deterministic initial mirror-bounce count of `DipoleBottleState::new()`.
    pub(crate) const INITIAL_BOUNCES: u32 = 0;
    /// Deterministic initial precipitation count of `DipoleBottleState::new()`.
    pub(crate) const INITIAL_PRECIP: u32 = 0;

    /// Initializes 4 trapped bouncing electrons and 2 loss-cone precipitating
    /// electrons across L-shells `4.2` to `5.4`.
    pub(crate) fn new() -> Self {
        let dipole = DipoleField::earth();
        let mut particles = Vec::new();
        // Scaled charge-to-mass ratio so the 3D helical gyromotion around
        // the dipole field lines is clearly visible at planetary scale while
        // still using the exact energy-conserving Boris integrator.
        let specs: &[(f64, f64, f64, bool)] = &[
            (4.2, 0.25, 34.0, false),
            (4.2, 2.35, 22.0, false),
            (5.4, 1.30, 42.0, false),
            (5.4, 4.45, 28.0, false),
            (4.4, 3.40, 4.2, true),
            (5.2, 5.55, 2.8, true),
        ];

        for &(l_shell, lon_rad, pitch_deg, is_loss_cone) in specs {
            let pitch_rad = pitch_deg * (core::f64::consts::PI / 180.0);
            let speed_m_s = 1.6e7;
            let b_eq = dipole.equatorial_field_t(l_shell);
            let target_rl = 0.13 * dipole.radius_m;
            let q_over_m = -(speed_m_s / (b_eq * target_rl));
            if let Ok(p) = ChargedParticle::custom_at_equator(
                &dipole, l_shell, lon_rad, speed_m_s, pitch_rad, q_over_m, 1.0,
            ) {
                let mut trail = VecDeque::with_capacity(TRAIL_LEN);
                trail.push_back(geomag_re_to_world(p.pos_m * (1.0 / dipole.radius_m)));
                particles.push(BottleParticle {
                    particle: p,
                    is_loss_cone,
                    l_shell,
                    lon_rad,
                    initial_pitch_rad: pitch_rad,
                    speed_m_s,
                    q_over_m,
                    trail,
                    mirror_bounces: 0,
                    precipitations: 0,
                    prev_vpar_sign: 1.0,
                });
            }
        }

        let mut state = Self {
            dipole,
            particles,
            elapsed_s: 0.0,
        };
        // Pre-warm trails so initial frame already displays graceful helices.
        for _ in 0..48 {
            state.advance(0.04);
        }
        state
    }

    /// Advances all dipole particles via sub-stepped Boris integration.
    pub(crate) fn advance(&mut self, dt_s: f64) {
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        self.elapsed_s += dt_s;
        let substeps = 12usize;
        let sub_dt = (dt_s.min(0.1) * 0.45) / (substeps as f64);

        for bp in &mut self.particles {
            for _ in 0..substeps {
                let omega = bp.particle.gyrofrequency_rad_s(&self.dipole);
                let max_dt = if omega > 1e-12 { 0.18 / omega } else { sub_dt };
                let step = sub_dt.min(max_dt);
                bp.particle.step_boris(&self.dipole, step);

                let alt_km = bp.particle.altitude_km(&self.dipole);
                let vpar = bp.particle.v_parallel(&self.dipole);
                let sign = if vpar >= 0.0 { 1.0 } else { -1.0 };
                if sign * bp.prev_vpar_sign < 0.0 {
                    bp.mirror_bounces = bp.mirror_bounces.saturating_add(1);
                }
                bp.prev_vpar_sign = sign;

                if alt_km <= DEFAULT_ATMOSPHERE_ALT_KM + 120.0 {
                    bp.precipitations = bp.precipitations.saturating_add(1);
                    if let Ok(fresh) = ChargedParticle::custom_at_equator(
                        &self.dipole,
                        bp.l_shell,
                        bp.lon_rad,
                        bp.speed_m_s,
                        bp.initial_pitch_rad,
                        bp.q_over_m,
                        1.0,
                    ) {
                        bp.particle = fresh;
                        bp.prev_vpar_sign = 1.0;
                        bp.trail.clear();
                    }
                    break;
                }
            }

            let w = geomag_re_to_world(bp.particle.pos_m * (1.0 / self.dipole.radius_m));
            if bp.trail.len() >= TRAIL_LEN {
                bp.trail.pop_front();
            }
            bp.trail.push_back(w);
        }
    }

    /// Relative kinetic energy drift of the first trapped particle (verifying
    /// Boris symplectic conservation live in the UI readout).
    pub(crate) fn relative_energy_drift(&self) -> f64 {
        let Some(bp) = self.particles.first() else {
            return 0.0;
        };
        let k0 = 0.5 * bp.speed_m_s * bp.speed_m_s;
        let k = bp.particle.kinetic_energy_j();
        float::abs(k - k0) / k0.max(1e-30)
    }

    /// Deterministic 64-bit fingerprint of all dipole particles.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, bits: u64| {
            *hash ^= bits;
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(&mut h, self.elapsed_s.to_bits());
        for bp in &self.particles {
            mix(&mut h, bp.particle.pos_m.x.to_bits());
            mix(&mut h, bp.particle.pos_m.y.to_bits());
            mix(&mut h, bp.particle.pos_m.z.to_bits());
            mix(&mut h, bp.particle.vel_m_s.x.to_bits());
            mix(&mut h, bp.particle.vel_m_s.y.to_bits());
            mix(&mut h, bp.particle.vel_m_s.z.to_bits());
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `DipoleBottleState::new()` matches the compile-time initial
    /// fingerprint, energy drift, mirror-bounce, and precipitation constants
    /// bit-for-bit so fjord presets can skip unused Boris trajectory warm-up.
    #[test]
    fn dipole_bottle_initial_state_is_deterministic() {
        let s1 = DipoleBottleState::new();
        let s2 = DipoleBottleState::new();
        let bounces: u32 = s1.particles.iter().map(|p| p.mirror_bounces).sum();
        let precip: u32 = s1.particles.iter().map(|p| p.precipitations).sum();
        let drift = s1.relative_energy_drift();
        assert_eq!(s1.fingerprint(), s2.fingerprint());
        assert_eq!(s1.fingerprint(), DipoleBottleState::INITIAL_FINGERPRINT);
        assert_eq!(
            drift.to_bits(),
            DipoleBottleState::INITIAL_ENERGY_DRIFT.to_bits()
        );
        assert_eq!(bounces, DipoleBottleState::INITIAL_BOUNCES);
        assert_eq!(precip, DipoleBottleState::INITIAL_PRECIP);
    }
}
