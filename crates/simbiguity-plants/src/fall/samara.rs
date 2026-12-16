//! Autorotating single-winged maple seed (samara) governed by blade-element
//! momentum (BEM) balance across the coned rotor disc.

use core::f64::consts::{FRAC_PI_2, PI, TAU};

use simbiguity_core::Rng;
use simbiguity_math::float::{atan2, clamp_f64, exp, sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::error::PlantError;
use crate::oscillator::AIR_DENSITY_KG_M3;

use super::{GRAVITY_M_S2, MAPLE_SAMARA_CONING_RAD};

// Blade-element momentum constants for a thin low-Re samara wing with a
// leading-edge vortex (Norberg 1973; Azuma & Yasuda 1989; Lentink et al. 2009).
const SAMARA_CL_MAX: f64 = 1.55;
const SAMARA_CD0: f64 = 0.08;
const SAMARA_CD_MAX: f64 = 1.35;
const SAMARA_PITCH_RAD: f64 = -2.0 * PI / 180.0;
const SAMARA_ROOT_FRAC: f64 = 0.22;
const SAMARA_BEM_ELEMENTS: usize = 12;

/// Solves steady autorotating blade-element momentum equilibrium for a
/// single-winged samara, returning `(descent_speed_m_s, omega_rad_s)`.
fn solve_samara_bem(
    mass_kg: f64,
    wing_span_m: f64,
    wing_chord_m: f64,
    coning_angle_rad: f64,
    air_density_kg_m3: f64,
) -> (f64, f64) {
    if !(mass_kg.is_finite()
        && mass_kg > 0.0
        && wing_span_m.is_finite()
        && wing_span_m > 0.0
        && wing_chord_m.is_finite()
        && wing_chord_m > 0.0
        && coning_angle_rad.is_finite()
        && air_density_kg_m3.is_finite()
        && air_density_kg_m3 > 0.0)
    {
        return (0.0, 0.0);
    }
    let beta = clamp_f64(coning_angle_rad, 0.0, 1.25);
    let (_, cos_b) = sin_cos(beta);
    let r_disc = wing_span_m * cos_b;
    let disc_area = PI * r_disc * r_disc;
    if disc_area <= 1e-12 {
        return (0.0, 0.0);
    }

    // 1. Find tip-speed ratio lambda = (omega * R * cos(beta)) / v_i where
    //    integrated aerodynamic driving torque Q(lambda) = 0.
    let torque_coeff = |lambda: f64| -> f64 {
        let mut q = 0.0;
        let dr = (1.0 - SAMARA_ROOT_FRAC) / SAMARA_BEM_ELEMENTS as f64;
        for i in 0..SAMARA_BEM_ELEMENTS {
            let xi = SAMARA_ROOT_FRAC + (i as f64 + 0.5) * dr;
            let tan_v = lambda * xi;
            let u2 = 1.0 + tan_v * tan_v;
            let phi = atan2(1.0, tan_v);
            let alpha = clamp_f64(phi + SAMARA_PITCH_RAD, 0.0, FRAC_PI_2);
            let (s_a, _) = sin_cos(alpha);
            let (s_2a, _) = sin_cos(2.0 * alpha);
            let (s_p, c_p) = sin_cos(phi);
            let cl = SAMARA_CL_MAX * s_2a;
            let cd = SAMARA_CD0 + SAMARA_CD_MAX * s_a * s_a;
            // Tapered wing planform: wider near 65% span, narrower at root & tip.
            let chord_w =
                0.72 + 0.52 * sin_cos(PI * (xi - SAMARA_ROOT_FRAC) / (1.0 - SAMARA_ROOT_FRAC)).0;
            q += u2 * chord_w * (cl * s_p - cd * c_p) * xi * dr;
        }
        q
    };

    let mut lo = 0.5;
    let mut hi = 12.0;
    for _ in 0..36 {
        let mid = 0.5 * (lo + hi);
        if torque_coeff(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let lambda = 0.5 * (lo + hi);

    // 2. Integrate blade-element vertical thrust coefficient K_T = T / (0.5 rho A_disc v_i^2).
    let mut thrust_int = 0.0;
    let dr = (1.0 - SAMARA_ROOT_FRAC) / SAMARA_BEM_ELEMENTS as f64;
    for i in 0..SAMARA_BEM_ELEMENTS {
        let xi = SAMARA_ROOT_FRAC + (i as f64 + 0.5) * dr;
        let tan_v = lambda * xi;
        let u2 = 1.0 + tan_v * tan_v;
        let phi = atan2(1.0, tan_v);
        let alpha = clamp_f64(phi + SAMARA_PITCH_RAD, 0.0, FRAC_PI_2);
        let (s_a, _) = sin_cos(alpha);
        let (s_2a, _) = sin_cos(2.0 * alpha);
        let (s_p, c_p) = sin_cos(phi);
        let cl = SAMARA_CL_MAX * s_2a;
        let cd = SAMARA_CD0 + SAMARA_CD_MAX * s_a * s_a;
        let chord_w =
            0.72 + 0.52 * sin_cos(PI * (xi - SAMARA_ROOT_FRAC) / (1.0 - SAMARA_ROOT_FRAC)).0;
        thrust_int += u2 * chord_w * (cl * c_p + cd * s_p) * dr;
    }
    let solidity = wing_chord_m / (PI * wing_span_m * cos_b);
    let k_t = (solidity * thrust_int).max(0.05);

    // 3. Couple blade-element thrust with Glauert momentum balance:
    //    (1 - a)^2 * K_T = C_T(a), using Glauert's empirical turbulent-wake
    //    continuation above a = 0.4.
    let ct_momentum = |a: f64| -> f64 {
        if a <= 0.4 {
            4.0 * a * (1.0 - a)
        } else {
            0.96 + 1.6 * (a - 0.4)
        }
    };
    let mut a_lo = 0.0;
    let mut a_hi = 0.85;
    for _ in 0..40 {
        let a_mid = 0.5 * (a_lo + a_hi);
        let lhs = (1.0 - a_mid) * (1.0 - a_mid) * k_t;
        if lhs > ct_momentum(a_mid) {
            a_lo = a_mid;
        } else {
            a_hi = a_mid;
        }
    }
    let a = 0.5 * (a_lo + a_hi);
    let v_i = sqrt((2.0 * mass_kg * GRAVITY_M_S2) / (air_density_kg_m3 * disc_area * k_t));
    let v_d = v_i / (1.0 - a).max(0.15);
    let omega = (lambda * v_i) / r_disc;
    (v_d, omega)
}

/// Steady autorotating descent speed (m/s) of a single-winged samara computed
/// from blade-element momentum balance across the coned rotor disc
/// (Norberg 1973; Azuma & Yasuda 1989).
///
/// For a typical *Acer* (maple) samara (`m ≈ 0.16 g`, `R ≈ 3.6 cm`,
/// `c ≈ 1.0 cm`, coning angle `20°`), this yields `~1.0 m/s`.
pub fn samara_descent_speed(
    mass_kg: f64,
    wing_span_m: f64,
    wing_chord_m: f64,
    coning_angle_rad: f64,
    air_density_kg_m3: f64,
) -> f64 {
    solve_samara_bem(
        mass_kg,
        wing_span_m,
        wing_chord_m,
        coning_angle_rad,
        air_density_kg_m3,
    )
    .0
}

/// Autorotating single-winged maple seed (samara).
///
/// Equilibrium descent speed and angular spin rate are computed from
/// blade-element momentum balance across the coned rotor disc
/// ([`samara_descent_speed`]; Norberg 1973; Azuma & Yasuda 1989). After a
/// brief ~0.35 s spin-up transient upon detachment, the seed descends steadily
/// while drifting downwind at the local air velocity.
#[derive(Debug, Clone, PartialEq)]
pub struct Samara {
    /// Seed mass, kg.
    mass_kg: f64,
    /// Wing span (rotor tip radius from CG), metres.
    wing_span_m: f64,
    /// Mean wing chord, metres.
    wing_chord_m: f64,
    /// Measured stable coning angle above horizontal, radians.
    coning_angle_rad: f64,
    /// Steady BEM autorotation descent speed, m/s.
    eq_descent_m_s: f64,
    /// Steady BEM rotor angular velocity, rad/s.
    eq_spin_rad_s: f64,
    /// World-space CG position, metres.
    pub(super) position: Vec3,
    /// World-space velocity, m/s.
    velocity: Vec3,
    /// Current rotor azimuth angle around `+Y`, radians.
    azimuth_rad: f64,
    /// Current angular spin rate, rad/s.
    spin_rate_rad_s: f64,
    /// Current dynamic coning angle, radians.
    current_coning_rad: f64,
    /// Spin direction (`+1.0` or `-1.0`, left- vs right-handed maple wing).
    handedness: f64,
    /// Ground elevation `y`, metres.
    ground_y: f64,
    /// True once landed on `ground_y`.
    landed: bool,
    /// Visual scale for rendering, metres.
    scale: f64,
    /// Linear sRGB colour tint for rendering.
    color: [f32; 3],
}

impl Samara {
    /// Constructs a canonical *Acer* (maple) samara with cited physical
    /// dimensions (Norberg 1973; Azuma & Yasuda 1989: `m = 0.16 g`,
    /// `R = 3.6 cm`, `c = 1.0 cm`, coning angle `20°`).
    pub fn maple() -> Self {
        Self::maple_seeded(1)
    }

    /// Constructs a deterministically seeded *Acer* (maple) samara with small
    /// natural individual variation in initial phase and wing handedness.
    ///
    /// Uses cited *Acer platanoides* / *Acer saccharum* measurements
    /// (Norberg 1973; Azuma & Yasuda 1989: `m ≈ 0.145 g`, `R ≈ 3.8 cm`,
    /// `c ≈ 1.05 cm`, stable coning angle `20°`, steady descent `~1.0 m/s`).
    pub fn maple_seeded(seed: u64) -> Self {
        let mut rng = Rng::new(seed ^ 0xBF58_476D_1CE4_E5B9);
        let mass_kg = 0.000_145 * (0.94 + 0.12 * rng.next_f64());
        let wing_span_m = 0.038 * (0.96 + 0.08 * rng.next_f64());
        let wing_chord_m = 0.010_5 * (0.96 + 0.08 * rng.next_f64());
        let coning_angle_rad = MAPLE_SAMARA_CONING_RAD;
        let (eq_descent_m_s, eq_spin_rad_s) = solve_samara_bem(
            mass_kg,
            wing_span_m,
            wing_chord_m,
            coning_angle_rad,
            AIR_DENSITY_KG_M3,
        );
        let handedness = if (rng.next_u32() & 1) == 0 { 1.0 } else { -1.0 };
        Self {
            mass_kg,
            wing_span_m,
            wing_chord_m,
            coning_angle_rad,
            eq_descent_m_s,
            eq_spin_rad_s,
            position: Vec3::new(0.0, 8.0, 0.0),
            velocity: Vec3::ZERO,
            azimuth_rad: rng.next_f64() * TAU,
            spin_rate_rad_s: 0.15 * eq_spin_rad_s,
            current_coning_rad: 0.05,
            handedness,
            ground_y: 0.0,
            landed: false,
            scale: 0.34,
            color: [0.76, 0.56, 0.24],
        }
    }

    /// Constructs a custom samara from validated physical parameters.
    pub fn new(
        mass_kg: f64,
        wing_span_m: f64,
        wing_chord_m: f64,
        coning_angle_rad: f64,
        seed: u64,
    ) -> Result<Self, PlantError> {
        if !(mass_kg.is_finite() && mass_kg > 0.0) {
            return Err(PlantError::InvalidParameter(
                "mass_kg must be finite and > 0",
            ));
        }
        if !(wing_span_m.is_finite() && wing_span_m > 0.0) {
            return Err(PlantError::InvalidParameter(
                "wing_span_m must be finite and > 0",
            ));
        }
        if !(wing_chord_m.is_finite() && wing_chord_m > 0.0) {
            return Err(PlantError::InvalidParameter(
                "wing_chord_m must be finite and > 0",
            ));
        }
        if !(coning_angle_rad.is_finite() && (0.0..=1.25).contains(&coning_angle_rad)) {
            return Err(PlantError::InvalidParameter(
                "coning_angle_rad must be finite and in 0..=1.25",
            ));
        }
        let (eq_descent_m_s, eq_spin_rad_s) = solve_samara_bem(
            mass_kg,
            wing_span_m,
            wing_chord_m,
            coning_angle_rad,
            AIR_DENSITY_KG_M3,
        );
        let mut rng = Rng::new(seed ^ 0xBF58_476D_1CE4_E5B9);
        let handedness = if (rng.next_u32() & 1) == 0 { 1.0 } else { -1.0 };
        Ok(Self {
            mass_kg,
            wing_span_m,
            wing_chord_m,
            coning_angle_rad,
            eq_descent_m_s,
            eq_spin_rad_s,
            position: Vec3::new(0.0, 8.0, 0.0),
            velocity: Vec3::ZERO,
            azimuth_rad: rng.next_f64() * TAU,
            spin_rate_rad_s: 0.15 * eq_spin_rad_s,
            current_coning_rad: 0.05,
            handedness,
            ground_y: 0.0,
            landed: false,
            scale: clamp_f64(wing_span_m * 9.5, 0.22, 0.50),
            color: [0.76, 0.56, 0.24],
        })
    }

    /// Sets the release world-space position.
    pub fn set_position(&mut self, position: Vec3) {
        if position.is_finite() {
            self.position = position;
            self.landed = self.position.y <= self.ground_y;
        }
    }

    /// Sets the ground plane elevation `y`.
    pub fn set_ground_y(&mut self, ground_y: f64) {
        if ground_y.is_finite() {
            self.ground_y = ground_y;
        }
    }

    /// Equilibrium BEM autorotation descent speed, m/s.
    pub fn descent_speed(&self) -> f64 {
        self.eq_descent_m_s
    }

    /// Equilibrium rotor angular speed, rad/s.
    pub fn equilibrium_spin_rate(&self) -> f64 {
        self.eq_spin_rad_s
    }

    /// Current rotor angular speed, rad/s.
    pub fn spin_rate_rad_s(&self) -> f64 {
        self.spin_rate_rad_s
    }

    /// Target stable coning angle above horizontal, radians.
    pub fn coning_angle_rad(&self) -> f64 {
        self.coning_angle_rad
    }

    /// Current rotor azimuth around `+Y`, radians.
    pub fn azimuth_rad(&self) -> f64 {
        self.azimuth_rad
    }

    /// Seed mass, kg.
    pub fn mass_kg(&self) -> f64 {
        self.mass_kg
    }

    /// Wing span (rotor tip radius), metres.
    pub fn wing_span_m(&self) -> f64 {
        self.wing_span_m
    }

    /// Mean wing chord, metres.
    pub fn wing_chord_m(&self) -> f64 {
        self.wing_chord_m
    }

    /// World-space CG position, metres.
    pub fn position(&self) -> Vec3 {
        self.position
    }

    /// World-space velocity, m/s.
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    /// Visual rendering scale, metres.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Linear sRGB colour tint for rendering.
    pub fn color(&self) -> [f32; 3] {
        self.color
    }

    /// True once the samara has landed on the ground.
    pub fn is_landed(&self) -> bool {
        self.landed
    }

    /// World-space rigid transform `(position, orientation)` incorporating
    /// helicopter spin azimuth and coning angle.
    pub fn transform(&self) -> (Vec3, Quat) {
        let q_spin = Quat::from_axis_angle(Vec3::Y, self.azimuth_rad);
        let q_cone = Quat::from_axis_angle(Vec3::Z, self.current_coning_rad);
        let q_pitch = Quat::from_axis_angle(Vec3::X, SAMARA_PITCH_RAD * self.handedness);
        let rot = (q_spin * q_cone * q_pitch).normalize();
        (self.position, rot)
    }

    /// Advances the samara by `dt` seconds under gravity, BEM autorotation
    /// aerodynamics, and the ambient wind field `wind_at(pos)`.
    pub fn step(&mut self, dt: f64, wind_at: impl Fn(Vec3) -> Vec3) {
        if self.landed || !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let substeps = ((dt / 0.016_7) as usize + 1).min(32);
        let h = dt / substeps as f64;
        // Spin-up time constant (~0.18 s, reaching 90% steady spin in ~0.35 s, Norberg 1973).
        let tau_spin = 0.18;
        let tau_horiz = (self.eq_descent_m_s / GRAVITY_M_S2).max(0.06);

        for _ in 0..substeps {
            let wind = wind_at(self.position);
            // Exponential relaxation of spin rate and coning angle toward BEM equilibrium.
            let spin_alpha = 1.0 - exp(-h / tau_spin);
            self.spin_rate_rad_s += (self.eq_spin_rad_s - self.spin_rate_rad_s) * spin_alpha;
            self.current_coning_rad +=
                (self.coning_angle_rad - self.current_coning_rad) * spin_alpha;

            let spin_ratio = clamp_f64(
                self.spin_rate_rad_s / self.eq_spin_rad_s.max(1e-6),
                0.0,
                1.5,
            );
            // Vertical aerodynamic thrust scales quadratically with relative fall speed
            // and rotor spin ratio, matching steady equilibrium T = m g at v_rel_y = -v_d.
            let v_rel_y = self.velocity.y - wind.y;
            let thrust_accel = if v_rel_y < 0.0 && self.eq_descent_m_s > 1e-6 {
                let speed_ratio = (-v_rel_y) / self.eq_descent_m_s;
                GRAVITY_M_S2 * speed_ratio * speed_ratio * (0.25 + 0.75 * spin_ratio * spin_ratio)
            } else {
                0.0
            };
            let ay = thrust_accel - GRAVITY_M_S2;
            let horiz_alpha = 1.0 - exp(-h / tau_horiz);
            let vx = self.velocity.x + (wind.x - self.velocity.x) * horiz_alpha;
            let vz = self.velocity.z + (wind.z - self.velocity.z) * horiz_alpha;
            let vy = self.velocity.y + ay * h;

            // Subtle helical precession around the spin axis (observed in real samara drops).
            let (s_az, c_az) = sin_cos(self.azimuth_rad);
            let wobble = 0.035 * spin_ratio;
            self.velocity = Vec3::new(vx, vy, vz);
            self.position = Vec3::new(
                self.position.x + (vx + wobble * c_az) * h,
                self.position.y + vy * h,
                self.position.z + (vz + wobble * s_az) * h,
            );
            self.azimuth_rad += self.handedness * self.spin_rate_rad_s * h;

            if self.position.y <= self.ground_y {
                self.position.y = self.ground_y;
                self.velocity = Vec3::ZERO;
                self.spin_rate_rad_s = 0.0;
                self.current_coning_rad = 0.02;
                self.landed = true;
                break;
            }
        }
    }
}
