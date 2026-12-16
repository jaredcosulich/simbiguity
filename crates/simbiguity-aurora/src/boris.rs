//! Volume-preserving symplectic Boris pusher for charged particles spiralling
//! and mirroring in a magnetic dipole field.
//!
//! In a purely magnetic field (`E = 0`), the Lorentz force does zero work and
//! kinetic energy `K = 1/2 m |v|^2` is an exact invariant. The Boris algorithm
//! updates velocity via an exact Cayley rotation around `B(x)`, preserving
//! `|v|^2` to floating-point round-off over arbitrarily many gyro-periods while
//! accurately conserving the first adiabatic invariant `mu = m v_perp^2 / (2 B)`
//! whenever the gyroradius is small compared to the field gradient scale.

use simbiguity_math::{float, Vec3};

use crate::dipole::{
    DipoleField, ELECTRON_CHARGE_OVER_MASS, ELECTRON_MASS_KG, ELEMENTARY_CHARGE_C,
};
use crate::error::AuroraError;

/// A single charged particle moving in a magnetic field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChargedParticle {
    /// Position in metres relative to planet centre.
    pub pos_m: Vec3,
    /// Velocity in metres per second.
    pub vel_m_s: Vec3,
    /// Charge-to-mass ratio `q / m` in `C / kg` (negative for electrons).
    pub charge_over_mass: f64,
    /// Particle mass in kilograms (used for kinetic energy and `mu`).
    pub mass_kg: f64,
}

/// Outcome of tracing a particle from the magnetic equator along a dipole shell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrajectoryOutcome {
    /// The particle reversed its parallel velocity above the atmosphere and is
    /// magnetically trapped.
    Mirrored {
        /// Maximum absolute geomagnetic latitude reached (radians).
        max_lat_rad: f64,
        /// Minimum altitude above the planetary surface reached (kilometres).
        min_alt_km: f64,
    },
    /// The particle entered the atmospheric loss cone and precipitated below
    /// the target altitude.
    Precipitated {
        /// Absolute geomagnetic latitude at precipitation (radians).
        impact_lat_rad: f64,
        /// Altitude at precipitation detection (kilometres).
        impact_alt_km: f64,
    },
    /// The integration hit `max_steps` before mirroring or precipitating.
    TimedOut {
        /// Maximum absolute geomagnetic latitude reached (radians).
        max_lat_rad: f64,
        /// Minimum altitude reached (kilometres).
        min_alt_km: f64,
    },
}

impl ChargedParticle {
    /// Constructs an electron launched on the magnetic equator at `(L * R_E, 0, 0)`
    /// with kinetic energy `energy_kev` (keV) and equatorial pitch angle
    /// `pitch_angle_rad` relative to the northward equatorial magnetic field `+z`.
    pub fn electron_at_equator(
        dipole: &DipoleField,
        l_shell: f64,
        energy_kev: f64,
        pitch_angle_rad: f64,
    ) -> Result<Self, AuroraError> {
        if !(l_shell.is_finite() && l_shell > 1.0) {
            return Err(AuroraError::InvalidParameter {
                name: "l_shell",
                reason: "must be finite and greater than 1.0",
            });
        }
        if !(energy_kev.is_finite() && energy_kev > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "energy_kev",
                reason: "must be finite and positive",
            });
        }
        if !pitch_angle_rad.is_finite() {
            return Err(AuroraError::InvalidParameter {
                name: "pitch_angle_rad",
                reason: "must be finite",
            });
        }
        let energy_j = energy_kev * 1000.0 * ELEMENTARY_CHARGE_C;
        let speed = float::sqrt(2.0 * energy_j / ELECTRON_MASS_KG);
        let (sin_a, cos_a) = float::sin_cos(pitch_angle_rad);
        // At (L * R_E, 0, 0), B points along +z and radial +x is orthogonal to
        // both B and the curvature-drift direction (b_hat x kappa), eliminating
        // first-order guiding-center L-shell and magnetic-moment launch offsets.
        Ok(Self {
            pos_m: Vec3::new(l_shell * dipole.radius_m, 0.0, 0.0),
            vel_m_s: Vec3::new(speed * sin_a, 0.0, speed * cos_a),
            charge_over_mass: ELECTRON_CHARGE_OVER_MASS,
            mass_kg: ELECTRON_MASS_KG,
        })
    }

    /// Constructs a particle with arbitrary `charge_over_mass`, speed, and
    /// equatorial pitch angle (handy for scaled guiding-center visualization or
    /// custom-rigidity adiabatic tests).
    pub fn custom_at_equator(
        dipole: &DipoleField,
        l_shell: f64,
        lon_rad: f64,
        speed_m_s: f64,
        pitch_angle_rad: f64,
        charge_over_mass: f64,
        mass_kg: f64,
    ) -> Result<Self, AuroraError> {
        if !(l_shell.is_finite() && l_shell > 1.0) {
            return Err(AuroraError::InvalidParameter {
                name: "l_shell",
                reason: "must be finite and greater than 1.0",
            });
        }
        if !(speed_m_s.is_finite() && speed_m_s > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "speed_m_s",
                reason: "must be finite and positive",
            });
        }
        if !(charge_over_mass.is_finite() && charge_over_mass != 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "charge_over_mass",
                reason: "must be finite and non-zero",
            });
        }
        if !(mass_kg.is_finite() && mass_kg > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "mass_kg",
                reason: "must be finite and positive",
            });
        }
        let (sin_lon, cos_lon) = float::sin_cos(lon_rad);
        let (sin_a, cos_a) = float::sin_cos(pitch_angle_rad);
        let r = l_shell * dipole.radius_m;
        // Radial direction (cos_lon, sin_lon, 0) is orthogonal to both equatorial
        // B (+z) and the curvature-drift vector (b_hat x kappa), keeping the
        // guiding center on L_shell with zero first-order magnetic-moment offset.
        Ok(Self {
            pos_m: Vec3::new(r * cos_lon, r * sin_lon, 0.0),
            vel_m_s: Vec3::new(
                speed_m_s * sin_a * cos_lon,
                speed_m_s * sin_a * sin_lon,
                speed_m_s * cos_a,
            ),
            charge_over_mass,
            mass_kg,
        })
    }

    /// Advances the particle by one time-reversible Drift-Kick-Drift symplectic
    /// Boris step `dt_s` in a purely magnetic dipole field (`E = 0`).
    ///
    /// Position is drifted half a step to `x_half = x + 0.5 * v * dt`, velocity
    /// is rotated at the midpoint via the exact Cayley transform around
    /// `B(x_half)` (`t = 0.5 * (q/m) * B * dt`, `s = 2 t / (1 + |t|^2)`,
    /// `v' = v + v x t`, `v+ = v + v' x s`), and position is drifted the
    /// remaining half step `x+ = x_half + 0.5 * v+ * dt`.
    #[inline]
    pub fn step_boris(&mut self, dipole: &DipoleField, dt_s: f64) {
        let half_dt = 0.5 * dt_s;
        let x_half = self.pos_m + self.vel_m_s * half_dt;
        let b = dipole.field_at_m(x_half);
        let half_qm_dt = 0.5 * self.charge_over_mass * dt_s;
        let t = b * half_qm_dt;
        let s = t * (2.0 / (1.0 + t.dot(t)));
        let v_prime = self.vel_m_s + self.vel_m_s.cross(t);
        self.vel_m_s += v_prime.cross(s);
        self.pos_m = x_half + self.vel_m_s * half_dt;
    }

    /// Advances the particle by one Boris step in uniform/local electric field
    /// `e_v_m` (`V/m`) and magnetic field `b_t` (`T`).
    #[inline]
    pub fn step_boris_with_fields(&mut self, e_v_m: Vec3, b_t: Vec3, dt_s: f64) {
        let half_qm_dt = 0.5 * self.charge_over_mass * dt_s;
        let v_minus = self.vel_m_s + e_v_m * half_qm_dt;
        let t = b_t * half_qm_dt;
        let t_mag2 = t.dot(t);
        let s = t * (2.0 / (1.0 + t_mag2));
        let v_prime = v_minus + v_minus.cross(t);
        let v_plus = v_minus + v_prime.cross(s);
        self.vel_m_s = v_plus + e_v_m * half_qm_dt;
        self.pos_m += self.vel_m_s * dt_s;
    }

    /// Non-relativistic kinetic energy `K = 1/2 m |v|^2` in Joules.
    #[inline]
    pub fn kinetic_energy_j(&self) -> f64 {
        0.5 * self.mass_kg * self.vel_m_s.dot(self.vel_m_s)
    }

    /// Particle speed `|v|` in `m/s`.
    #[inline]
    pub fn speed_m_s(&self) -> f64 {
        self.vel_m_s.length()
    }

    /// Local pitch angle `alpha` in `[0, pi]` (radians) between `v` and `B(x)`.
    pub fn pitch_angle_rad(&self, dipole: &DipoleField) -> f64 {
        let b = dipole.field_at_m(self.pos_m);
        let b_mag = b.length();
        let v_mag = self.vel_m_s.length();
        if b_mag <= 1e-30 || v_mag <= 1e-30 {
            return 0.0;
        }
        let cos_a = float::clamp_f64(self.vel_m_s.dot(b) / (v_mag * b_mag), -1.0, 1.0);
        float::acos(cos_a)
    }

    /// Parallel velocity component `v_parallel = v · b_hat` (`m/s`).
    pub fn v_parallel(&self, dipole: &DipoleField) -> f64 {
        let b = dipole.field_at_m(self.pos_m);
        let b_mag = b.length();
        if b_mag <= 1e-30 {
            return 0.0;
        }
        self.vel_m_s.dot(b) / b_mag
    }

    /// First adiabatic invariant (magnetic moment) `mu = m v_perp^2 / (2 |B|)`
    /// in `J / T`.
    pub fn magnetic_moment(&self, dipole: &DipoleField) -> f64 {
        let b = dipole.field_at_m(self.pos_m);
        let b_mag = b.length();
        if b_mag <= 1e-30 {
            return 0.0;
        }
        let v_par = self.vel_m_s.dot(b) / b_mag;
        let v_perp2 = (self.vel_m_s.dot(self.vel_m_s) - v_par * v_par).max(0.0);
        0.5 * self.mass_kg * v_perp2 / b_mag
    }

    /// Local angular gyrofrequency `omega_c = |q/m| |B|` in `rad/s`.
    pub fn gyrofrequency_rad_s(&self, dipole: &DipoleField) -> f64 {
        float::abs(self.charge_over_mass) * dipole.field_at_m(self.pos_m).length()
    }

    /// Geomagnetic latitude in radians (`asin(z / r)`).
    pub fn latitude_rad(&self) -> f64 {
        let r = self.pos_m.length();
        if r <= 1e-12 {
            return 0.0;
        }
        float::asin(float::clamp_f64(self.pos_m.z / r, -1.0, 1.0))
    }

    /// Altitude above the planetary surface in kilometres.
    pub fn altitude_km(&self, dipole: &DipoleField) -> f64 {
        (self.pos_m.length() - dipole.radius_m) * 1e-3
    }

    /// Traces the particle forward using adaptive gyro-resolved Boris steps
    /// (`dt = phase_per_step / omega_c`) until it either mirrors (`v_parallel`
    /// changes sign) or precipitates below `atm_alt_km`.
    pub fn trace_mirror_or_precipitate(
        &mut self,
        dipole: &DipoleField,
        atm_alt_km: f64,
        phase_per_step: f64,
        max_steps: usize,
    ) -> TrajectoryOutcome {
        let initial_vpar = self.v_parallel(dipole);
        let initial_sign = if initial_vpar >= 0.0 { 1.0 } else { -1.0 };
        let mut max_lat = float::abs(self.latitude_rad());
        let mut min_alt = self.altitude_km(dipole);
        let dphi = float::clamp_f64(phase_per_step, 1e-3, 0.25);

        for _ in 0..max_steps {
            let omega = self.gyrofrequency_rad_s(dipole);
            if omega <= 1e-30 {
                break;
            }
            let dt = dphi / omega;
            self.step_boris(dipole, dt);

            let lat = float::abs(self.latitude_rad());
            let alt = self.altitude_km(dipole);
            if lat > max_lat {
                max_lat = lat;
            }
            if alt < min_alt {
                min_alt = alt;
            }
            if alt <= atm_alt_km {
                return TrajectoryOutcome::Precipitated {
                    impact_lat_rad: lat,
                    impact_alt_km: alt,
                };
            }
            let vpar = self.v_parallel(dipole);
            if vpar * initial_sign < 0.0 {
                return TrajectoryOutcome::Mirrored {
                    max_lat_rad: max_lat,
                    min_alt_km: min_alt,
                };
            }
        }
        TrajectoryOutcome::TimedOut {
            max_lat_rad: max_lat,
            min_alt_km: min_alt,
        }
    }
}
