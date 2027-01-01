//! J2000 solar-system builders and seeded Trojan / asteroid-belt swarm helpers
//! for [`System`].

use core::f64::consts::{PI, TAU};

use simbiguity_math::{
    float::{cos, sin_cos, sqrt},
    Vec3,
};

use crate::constants::{AU, GM_SUN, JPL_J2000_PLANETS};
use crate::error::OrbitsError;
use crate::integrate::Integrator;
use crate::kepler::{elements_to_state, Elements};
use crate::system::{Body, BodyId, System, TestParticle};

impl System {
    /// Constructs the J2000.0 Solar System (Sun + 8 major planets Mercury
    /// through Neptune) from the vendored JPL Table 1 elements, shifted into
    /// the barycentric rest frame, using [`Integrator::Yoshida4`].
    pub fn solar_system_j2000() -> Self {
        Self::build_j2000_subset(&[0, 1, 2, 3, 4, 5, 6, 7], Integrator::Yoshida4, 1)
    }

    /// Constructs the J2000.0 Solar System including Pluto (Sun + 8 major
    /// planets + Pluto), shifted into the barycentric rest frame.
    pub fn solar_system_with_pluto_j2000() -> Self {
        Self::build_j2000_subset(&[0, 1, 2, 3, 4, 5, 6, 7, 8], Integrator::Yoshida4, 1)
    }

    /// Constructs the outer Solar System with Pluto (Sun + Jupiter, Saturn,
    /// Uranus, Neptune, Pluto) for long multi-millennium resonance runs.
    ///
    /// Inner-planet mass is folded into the central solar `GM` so the outer
    /// giant and Pluto mean motions match the full solar system without being
    /// step-limited by Mercury's 88-day period.
    pub fn outer_solar_system_with_pluto_j2000() -> Self {
        let mut sys = Self::with_seed(Integrator::Yoshida4, 1);
        let inner_gm = JPL_J2000_PLANETS[0].gm
            + JPL_J2000_PLANETS[1].gm
            + JPL_J2000_PLANETS[2].gm
            + JPL_J2000_PLANETS[3].gm;
        let gm_central = GM_SUN + inner_gm;
        sys.state.bodies.push(Body {
            gm: gm_central,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
        });
        let mut interior_gm = gm_central;
        let mut sum_gm_r = Vec3::ZERO;
        let mut sum_gm_v = Vec3::ZERO;
        for &idx in &[4usize, 5, 6, 7, 8] {
            let rec = &JPL_J2000_PLANETS[idx];
            let el = rec.elements_j2000();
            let gm_eff = interior_gm + rec.gm;
            if let Ok((pos, vel)) = elements_to_state(&el, gm_eff) {
                sum_gm_r += pos * rec.gm;
                sum_gm_v += vel * rec.gm;
                sys.state.bodies.push(Body {
                    gm: rec.gm,
                    pos,
                    vel,
                });
            }
            interior_gm += rec.gm;
        }
        sys.state.bodies[0].pos = -(sum_gm_r / gm_central);
        sys.state.bodies[0].vel = -(sum_gm_v / gm_central);
        sys
    }

    fn build_j2000_subset(indices: &[usize], integrator: Integrator, seed: u64) -> Self {
        let mut sys = Self::with_seed(integrator, seed);
        sys.state.bodies.push(Body {
            gm: GM_SUN,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
        });
        for &idx in indices {
            let rec = &JPL_J2000_PLANETS[idx];
            let el = rec.elements_j2000();
            if let Ok((pos, vel)) = elements_to_state(&el, GM_SUN + rec.gm) {
                sys.state.bodies.push(Body {
                    gm: rec.gm,
                    pos,
                    vel,
                });
            }
        }
        sys.shift_to_barycentre();
        sys
    }

    /// Seeds a deterministic swarm of `count` Trojan test particles around the
    /// L4 (`l4 = true`, 60° ahead) or L5 (`l4 = false`, 60° behind) equilateral
    /// Lagrange point of `(primary, secondary)`, with Gaussian radial/azimuthal
    /// scatter of scale `spread_m` (metres), using the system's seeded `Rng`.
    pub fn seed_trojan_swarm(
        &mut self,
        primary: BodyId,
        secondary: BodyId,
        count: usize,
        l4: bool,
        spread_m: f64,
    ) -> Result<usize, OrbitsError> {
        let n = self.state.bodies.len();
        let b1 = *self
            .state
            .bodies
            .get(primary.0)
            .ok_or(OrbitsError::InvalidBodyIndex {
                index: primary.0,
                count: n,
            })?;
        let b2 = *self
            .state
            .bodies
            .get(secondary.0)
            .ok_or(OrbitsError::InvalidBodyIndex {
                index: secondary.0,
                count: n,
            })?;
        if !spread_m.is_finite() || spread_m < 0.0 {
            return Err(OrbitsError::InvalidParameter {
                name: "spread_m",
                value: spread_m,
            });
        }

        let r_rel = b2.pos - b1.pos;
        let v_rel = b2.vel - b1.vel;
        let h_hat = r_rel
            .cross(v_rel)
            .normalize()
            .ok_or(OrbitsError::DegenerateOrbit)?;
        let angle = if l4 { PI / 3.0 } else { -PI / 3.0 };
        let base_r = rotate_about_axis(r_rel, h_hat, angle);
        let base_v = rotate_about_axis(v_rel, h_hat, angle);
        let r_hat = base_r.normalize().ok_or(OrbitsError::DegenerateOrbit)?;
        let t_hat = h_hat.cross(r_hat);

        let start_idx = self.state.particles.len();
        for _ in 0..count {
            let dr = self.rng.normal() * spread_m;
            let dt_pos = self.rng.normal() * spread_m * 1.5;
            let dz = self.rng.normal() * spread_m * 0.25;
            let pos = b1.pos + base_r + r_hat * dr + t_hat * dt_pos + h_hat * dz;
            let r_mag = base_r.length();
            let v_mag = base_v.length();
            let dv_tan = -0.5 * v_mag * (dr / r_mag);
            let vel = b1.vel + base_v + t_hat * dv_tan;
            self.state.particles.push(TestParticle { pos, vel });
        }
        Ok(self.state.particles.len() - start_idx)
    }

    /// Seeds a deterministic swarm of `count` test particles in near-circular
    /// orbits between `r_min_m` and `r_max_m` around `central`.
    pub fn seed_asteroid_belt(
        &mut self,
        central: BodyId,
        count: usize,
        r_min_m: f64,
        r_max_m: f64,
        max_inclination_rad: f64,
    ) -> Result<usize, OrbitsError> {
        let n = self.state.bodies.len();
        let c = *self
            .state
            .bodies
            .get(central.0)
            .ok_or(OrbitsError::InvalidBodyIndex {
                index: central.0,
                count: n,
            })?;
        if !r_min_m.is_finite() || !r_max_m.is_finite() || r_min_m <= 0.0 || r_max_m < r_min_m {
            return Err(OrbitsError::InvalidParameter {
                name: "r_min_m",
                value: r_min_m,
            });
        }
        if !max_inclination_rad.is_finite() || max_inclination_rad < 0.0 {
            return Err(OrbitsError::InvalidParameter {
                name: "max_inclination_rad",
                value: max_inclination_rad,
            });
        }

        let start = self.state.particles.len();
        for _ in 0..count {
            let u_r = self.rng.next_f64();
            let a = r_min_m + (r_max_m - r_min_m) * u_r;
            let e = 0.04 * self.rng.next_f64();
            let i = max_inclination_rad * self.rng.next_f64();
            let omega_asc = TAU * self.rng.next_f64();
            let omega_peri = TAU * self.rng.next_f64();
            let mean_anomaly = TAU * self.rng.next_f64();
            let el = Elements {
                a,
                e,
                i,
                omega_asc,
                omega_peri,
                mean_anomaly,
            };
            let (rp, vp) = elements_to_state(&el, c.gm)?;
            self.state.particles.push(TestParticle {
                pos: c.pos + rp,
                vel: c.vel + vp,
            });
        }
        Ok(self.state.particles.len() - start)
    }

    /// Constructs the canonical hierarchical Kozai–Lidov binary system:
    ///
    /// - Body `0`: a 1 M☉ primary star (`GM_SUN`).
    /// - Body `1`: a 1 M☉ companion star (`GM_SUN`) on a circular orbit of
    ///   `a_out = 20 AU` in the `xy`-plane (`P_out ≈ 63.25 yr`).
    /// - Test particle `0`: a massless planet at `a = 1 AU`, `e₀ = 0.01`,
    ///   `ω₀ = 0`, `Ω₀ = 0`, `M₀ = 0`, tilted by `inclination_rad` to the
    ///   `xy`-plane around body `0`.
    ///
    /// The whole system is shifted into the binary's barycentric rest frame.
    /// Above the critical inclination [`KOZAI_CRITICAL_INCLINATION_RAD`]
    /// (`≈ 39.2315°`), the planet undergoes von Zeipel–Lidov–Kozai
    /// oscillations trading inclination for eccentricity up to
    /// [`kozai_max_eccentricity`].
    pub fn planet_in_binary_kozai(
        inclination_rad: f64,
        integrator: Integrator,
    ) -> Result<Self, OrbitsError> {
        if !inclination_rad.is_finite() || !(0.0..=PI).contains(&inclination_rad) {
            return Err(OrbitsError::InvalidParameter {
                name: "inclination_rad",
                value: inclination_rad,
            });
        }
        let mut sys = Self::new(integrator);
        sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO)?;

        let a_out = 20.0 * AU;
        let v_out = circular_speed(a_out, 2.0 * GM_SUN);
        sys.add_body(
            GM_SUN,
            Vec3::new(a_out, 0.0, 0.0),
            Vec3::new(0.0, v_out, 0.0),
        )?;

        let el_planet = Elements {
            a: AU,
            e: 0.01,
            i: inclination_rad,
            omega_asc: 0.0,
            omega_peri: 0.0,
            mean_anomaly: 0.0,
        };
        let (p_pos, p_vel) = elements_to_state(&el_planet, GM_SUN)?;
        sys.add_test_particle(p_pos, p_vel)?;
        sys.shift_to_barycentre();
        Ok(sys)
    }
}

/// Critical inclination for quadrupole von Zeipel–Lidov–Kozai oscillations:
/// `i_crit = arccos(√(3/5))` in radians (`≈ 39.23152°`).
pub const KOZAI_CRITICAL_INCLINATION_RAD: f64 = 0.684_719_203_002_283;

/// Analytical quadrupole-limit peak eccentricity
/// `e_max = √(1 − (5/3)·cos² i₀)` for an initially circular test-particle
/// orbit tilted by `inclination_rad` to a circular distant perturber.
///
/// Returns `0.0` below the critical inclination (`|cos i₀| ≥ √(3/5)`) or for
/// non-finite input.
#[inline]
pub fn kozai_max_eccentricity(inclination_rad: f64) -> f64 {
    if !inclination_rad.is_finite() {
        return 0.0;
    }
    let c = cos(inclination_rad);
    let radicand = 1.0 - (5.0 / 3.0) * c * c;
    if radicand > 0.0 {
        sqrt(radicand)
    } else {
        0.0
    }
}

/// Secular Kozai–Lidov invariant `√(1 − e²)·cos i` conserved across
/// quadrupole test-particle oscillations around a circular perturber.
#[inline]
pub fn kozai_constant(eccentricity: f64, inclination_rad: f64) -> f64 {
    let one_minus_e2 = (1.0 - eccentricity * eccentricity).max(0.0);
    sqrt(one_minus_e2) * cos(inclination_rad)
}

/// Rodrigues' rotation formula: rotates `v` around unit vector `axis` by `angle` radians.
#[inline]
fn rotate_about_axis(v: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let (s, c) = sin_cos(angle);
    v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c))
}

/// Computes the circular speed `√(GM / r)` for a circular orbit of radius `r`.
#[inline]
pub fn circular_speed(radius_m: f64, gm: f64) -> f64 {
    sqrt(gm / radius_m)
}
