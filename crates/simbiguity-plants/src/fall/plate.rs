//! 2.5D rigid falling plate / leaf governed by the Andersen, Pesavento & Wang
//! (2005) quasi-steady aerodynamic model.

use core::f64::consts::{PI, TAU};

use simbiguity_core::Rng;
use simbiguity_math::float::{abs, clamp_f64, round, sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::error::PlantError;
use crate::oscillator::AIR_DENSITY_KG_M3;
use crate::species::SpeciesKind;
use crate::types::Leaf;

use super::{APW_FLUTTER_TUMBLE_I_STAR, GRAVITY_M_S2};

// Andersen, Pesavento & Wang (2005, §6.2) quasi-steady aerodynamic constants.
// Full chord `l` with translational lift `C_T = 1.2` and rotational lift
// `C_R = pi` (Pesavento & Wang 2004; Andersen, Pesavento & Wang 2005 §6.2).
const APW_C_T: f64 = 1.2;
const APW_C_R: f64 = PI;
const APW_C_D0: f64 = 0.2;
const APW_C_D90: f64 = 2.0;
const APW_MU_1: f64 = 0.2;
const APW_MU_2: f64 = 0.2;
const MAX_PLATE_SUBSTEP_S: f64 = 0.017;

/// Qualitative falling-plate motion regime in the Andersen, Pesavento & Wang
/// (2005) phase diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallingRegime {
    /// Side-to-side gliding oscillation with bounded pitch angle.
    Flutter,
    /// Continuous end-over-end rotation with net horizontal drift.
    Tumble,
}

/// 2.5D rigid falling plate / leaf driven by the Andersen, Pesavento & Wang
/// (2005) quasi-steady aerodynamic model.
///
/// The plate moves in a vertical fall plane oriented at azimuth `heading_rad`
/// while coupling to arbitrary 3D wind vectors via the `wind_at(Vec3) -> Vec3`
/// closure passed to [`Self::step`].
#[derive(Debug, Clone, PartialEq)]
pub struct FallingPlate {
    chord_m: f64,
    thickness_m: f64,
    span_m: f64,
    density_kg_m3: f64,
    air_density_kg_m3: f64,
    pub(super) position: Vec3,
    velocity: Vec3,
    angle_rad: f64,
    initial_angle_rad: f64,
    angular_velocity: f64,
    heading_rad: f64,
    ground_y: f64,
    landed: bool,
    age_s: f64,
    scale: f64,
    color: [f32; 3],
    mass_kg: f64,
    buoyant_mass_kg: f64,
    inertia: f64,
    m11: f64,
    m22: f64,
    ia: f64,
}

impl FallingPlate {
    /// Creates a falling leaf configured with realistic blade dimensions and
    /// areal density for `species`, deterministically seeded by `seed`.
    pub fn leaf(species: SpeciesKind, seed: u64) -> Self {
        // Dry autumn leaf properties (chord l, thickness h, span b, solid density, colour).
        let (chord_m, thickness_m, span_m, density_kg_m3, scale, color) = match species {
            SpeciesKind::Birch => (0.075, 0.000_060, 0.060, 460.0, 0.36, [0.88, 0.68, 0.14]),
            SpeciesKind::Maple => (0.092, 0.000_078, 0.088, 480.0, 0.44, [0.84, 0.18, 0.09]),
            SpeciesKind::Oak => (0.090, 0.000_180, 0.064, 700.0, 0.42, [0.68, 0.36, 0.12]),
            SpeciesKind::Apple => (0.078, 0.000_072, 0.056, 480.0, 0.36, [0.82, 0.56, 0.14]),
            SpeciesKind::Pine => (0.042, 0.000_500, 0.008, 720.0, 0.24, [0.42, 0.36, 0.16]),
            SpeciesKind::Hedge => (0.062, 0.000_060, 0.044, 460.0, 0.30, [0.65, 0.48, 0.15]),
            SpeciesKind::Beech => (0.082, 0.000_070, 0.054, 520.0, 0.38, [0.76, 0.42, 0.14]),
        };
        let mut rng = Rng::new(seed ^ 0xD1B5_4A32_D192_ED03);
        let heading_rad = rng.next_f64() * TAU;
        let sign = if (rng.next_u32() & 1) == 0 { 1.0 } else { -1.0 };
        let angle_rad = sign * (0.28 + 0.30 * rng.next_f64());
        let mut plate = Self::build_unchecked(
            chord_m,
            thickness_m,
            span_m,
            density_kg_m3,
            AIR_DENSITY_KG_M3,
            Vec3::new(0.0, 6.0, 0.0),
            heading_rad,
            angle_rad,
            scale,
            color,
        );
        plate.angular_velocity = sign * (0.15 * (rng.next_f64() - 0.5));
        plate
    }

    /// Creates a [`FallingPlate`] from a canopy [`Leaf`] detached from a [`crate::Plant`].
    pub fn from_leaf(leaf: &Leaf, species: SpeciesKind, seed: u64) -> Self {
        let mut plate = Self::leaf(species, seed);
        plate.position = leaf.position;
        plate.color = leaf.color;
        plate.scale = clamp_f64(leaf.scale * 0.52, 0.22, 0.55);
        plate
    }

    /// Creates a custom rigid plate with validated dimensions and density.
    pub fn custom(
        chord_m: f64,
        thickness_m: f64,
        span_m: f64,
        density_kg_m3: f64,
        position: Vec3,
        seed: u64,
    ) -> Result<Self, PlantError> {
        if !(chord_m.is_finite() && chord_m > 0.0) {
            return Err(PlantError::InvalidParameter(
                "chord_m must be finite and > 0",
            ));
        }
        if !(thickness_m.is_finite() && thickness_m > 0.0) {
            return Err(PlantError::InvalidParameter(
                "thickness_m must be finite and > 0",
            ));
        }
        if !(span_m.is_finite() && span_m > 0.0) {
            return Err(PlantError::InvalidParameter(
                "span_m must be finite and > 0",
            ));
        }
        if !(density_kg_m3.is_finite() && density_kg_m3 > AIR_DENSITY_KG_M3) {
            return Err(PlantError::InvalidParameter(
                "density_kg_m3 must be finite and exceed air density",
            ));
        }
        if !position.is_finite() {
            return Err(PlantError::InvalidParameter("position must be finite"));
        }
        let mut rng = Rng::new(seed ^ 0x94D0_49BB_1331_11EB);
        let heading_rad = rng.next_f64() * TAU;
        let angle_rad = 0.42 + 0.18 * rng.next_f64();
        Ok(Self::build_unchecked(
            chord_m,
            thickness_m,
            span_m,
            density_kg_m3,
            AIR_DENSITY_KG_M3,
            position,
            heading_rad,
            angle_rad,
            clamp_f64(chord_m * 4.5, 0.22, 0.55),
            [0.78, 0.34, 0.11],
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn build_unchecked(
        chord_m: f64,
        thickness_m: f64,
        span_m: f64,
        density_kg_m3: f64,
        air_density_kg_m3: f64,
        position: Vec3,
        heading_rad: f64,
        angle_rad: f64,
        scale: f64,
        color: [f32; 3],
    ) -> Self {
        let vol = chord_m * thickness_m * span_m;
        let mass_kg = density_kg_m3 * vol;
        let buoyant_mass_kg = ((density_kg_m3 - air_density_kg_m3) * vol).max(0.0);
        let inertia = (1.0 / 12.0) * mass_kg * (chord_m * chord_m + thickness_m * thickness_m);
        let m11 = 0.25 * PI * air_density_kg_m3 * thickness_m * thickness_m * span_m;
        let m22 = 0.25 * PI * air_density_kg_m3 * chord_m * chord_m * span_m;
        let diff = chord_m * chord_m - thickness_m * thickness_m;
        let ia = (PI / 128.0) * air_density_kg_m3 * diff * diff * span_m;
        Self {
            chord_m,
            thickness_m,
            span_m,
            density_kg_m3,
            air_density_kg_m3,
            position,
            velocity: Vec3::ZERO,
            angle_rad,
            initial_angle_rad: angle_rad,
            angular_velocity: 0.0,
            heading_rad,
            ground_y: 0.0,
            landed: false,
            age_s: 0.0,
            scale,
            color,
            mass_kg,
            buoyant_mass_kg,
            inertia,
            m11,
            m22,
            ia,
        }
    }

    /// Sets the initial world-space release position.
    pub fn set_position(&mut self, position: Vec3) {
        if position.is_finite() {
            self.position = position;
            self.landed = self.position.y <= self.ground_y;
        }
    }

    /// Sets the fall-plane heading azimuth (radians around `+Y`).
    pub fn set_heading(&mut self, heading_rad: f64) {
        if heading_rad.is_finite() {
            self.heading_rad = heading_rad;
        }
    }

    /// Sets the initial pitch angle (radians) and resets accumulated rotation.
    pub fn set_angle(&mut self, angle_rad: f64) {
        if angle_rad.is_finite() {
            self.angle_rad = angle_rad;
            self.initial_angle_rad = angle_rad;
        }
    }

    /// Sets the ground plane elevation `y` where the plate comes to rest.
    pub fn set_ground_y(&mut self, ground_y: f64) {
        if ground_y.is_finite() {
            self.ground_y = ground_y;
        }
    }

    /// Sets the reflected linear sRGB colour used for rendering.
    pub fn set_color(&mut self, color: [f32; 3]) {
        self.color = color;
    }

    /// Dimensionless moment of inertia
    /// `I* = (8 / 3π) · (ρ_s / ρ_f) · (h / l) · (1 + (h / l)²)`.
    pub fn dimensionless_inertia(&self) -> f64 {
        let beta = self.thickness_m / self.chord_m;
        (8.0 / (3.0 * PI))
            * (self.density_kg_m3 / self.air_density_kg_m3)
            * beta
            * (1.0 + beta * beta)
    }

    /// Thickness-to-chord aspect ratio `β = h / l`.
    pub fn thickness_ratio(&self) -> f64 {
        self.thickness_m / self.chord_m
    }

    /// Plate mass in kilograms.
    pub fn mass_kg(&self) -> f64 {
        self.mass_kg
    }

    /// Planform area `b · l` in square metres.
    pub fn area_m2(&self) -> f64 {
        self.span_m * self.chord_m
    }

    /// Predicted APW 2005 motion regime from [`Self::dimensionless_inertia`].
    pub fn regime(&self) -> FallingRegime {
        if self.dimensionless_inertia() >= APW_FLUTTER_TUMBLE_I_STAR {
            FallingRegime::Tumble
        } else {
            FallingRegime::Flutter
        }
    }

    /// World-space centre-of-mass position, metres.
    pub fn position(&self) -> Vec3 {
        self.position
    }

    /// World-space velocity, m/s.
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    /// Unwrapped pitch angle `θ` in the fall plane, radians.
    pub fn angle_rad(&self) -> f64 {
        self.angle_rad
    }

    /// Pitch angular velocity `ω = dθ/dt`, rad/s.
    pub fn angular_velocity(&self) -> f64 {
        self.angular_velocity
    }

    /// Total net pitch rotation `|θ(t) - θ(0)|` since release, radians.
    pub fn net_rotation_rad(&self) -> f64 {
        abs(self.angle_rad - self.initial_angle_rad)
    }

    /// Fall-plane heading azimuth around `+Y`, radians.
    pub fn heading_rad(&self) -> f64 {
        self.heading_rad
    }

    /// Visual blade scale, metres.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Linear sRGB colour for rendering.
    pub fn color(&self) -> [f32; 3] {
        self.color
    }

    /// True once the plate has come to rest on the ground.
    pub fn is_landed(&self) -> bool {
        self.landed
    }

    /// World-space rigid transform `(position, orientation)` of the plate.
    pub fn transform(&self) -> (Vec3, Quat) {
        let q_yaw = Quat::from_axis_angle(Vec3::Y, self.heading_rad);
        let q_pitch = Quat::from_axis_angle(Vec3::Z, self.angle_rad);
        // Subtle gentle roll coupling during flutter for visual liveliness.
        let (s_th, _) = sin_cos(self.angle_rad);
        let q_roll = Quat::from_axis_angle(Vec3::X, 0.18 * s_th);
        let rot = (q_yaw * q_pitch * q_roll).normalize();
        (self.position, rot)
    }

    /// Advances the plate by `dt` seconds under gravity and the ambient 3D
    /// wind field `wind_at(pos)`.
    pub fn step(&mut self, dt: f64, wind_at: impl Fn(Vec3) -> Vec3) {
        if self.landed || !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let (sin_psi, cos_psi) = sin_cos(self.heading_rad);
        let wind = wind_at(self.position);
        let mut rem = dt;
        let area = self.span_m * self.chord_m;
        let drag_scale = 0.5 * self.air_density_kg_m3 * area * APW_C_D90;
        let m_eff = self.mass_kg + self.m11;
        let l = self.chord_m;
        let l4 = l * l * l * l;
        let c_tau = (PI / 16.0) * self.air_density_kg_m3 * self.span_m * l4
            / (self.inertia + self.ia).max(1e-18);

        for _ in 0..128 {
            if rem <= 1e-12 {
                break;
            }
            let v_rel = self.velocity - wind;
            let rel_speed = sqrt(v_rel.x * v_rel.x + v_rel.y * v_rel.y + v_rel.z * v_rel.z);
            let om_abs = abs(self.angular_velocity);
            let h_max = if rel_speed > 1.8 || om_abs > 12.0 {
                let rate_lin = (drag_scale * rel_speed / m_eff).max(1.0);
                let rate_rot = (c_tau * (APW_MU_1 * rel_speed / l + 2.0 * APW_MU_2 * om_abs)
                    + om_abs
                    + rel_speed / l)
                    .max(1.0);
                MAX_PLATE_SUBSTEP_S
                    .min(0.45 / rate_lin)
                    .min(0.45 / rate_rot)
                    .max(0.000_05)
            } else {
                MAX_PLATE_SUBSTEP_S
            };
            let h = rem.min(h_max);
            self.rk4_substep(h, wind, cos_psi, sin_psi);
            rem -= h;
            self.age_s += h;
            if self.position.y <= self.ground_y {
                self.position.y = self.ground_y;
                self.velocity = Vec3::ZERO;
                self.angular_velocity = 0.0;
                // Settle nearly flat on the meadow floor.
                let turns = round(self.angle_rad / PI);
                self.angle_rad = turns * PI;
                self.landed = true;
                break;
            }
        }
    }

    fn deriv(
        &self,
        vel: Vec3,
        theta: f64,
        omega: f64,
        wind: Vec3,
        cos_psi: f64,
        sin_psi: f64,
    ) -> (Vec3, f64, f64) {
        let v_rel = vel - wind;
        let vh = v_rel.x * cos_psi + v_rel.z * sin_psi;
        let vy = v_rel.y;
        let v_lat = -v_rel.x * sin_psi + v_rel.z * cos_psi;

        let (sin_th, cos_th) = sin_cos(theta);
        let vx_p = vh * cos_th + vy * sin_th;
        let vy_p = -vh * sin_th + vy * cos_th;
        let v2 = vx_p * vx_p + vy_p * vy_p;
        let speed = sqrt(v2);

        let l = self.chord_m;
        let b = self.span_m;
        let rho = self.air_density_kg_m3;

        let gamma = if speed > 1e-9 {
            -APW_C_T * l * (vx_p * vy_p) / speed
        } else {
            0.0
        } + 0.5 * APW_C_R * l * l * omega;

        let cd = if v2 > 1e-18 {
            let inv_v2 = 1.0 / v2;
            APW_C_D0 * (vx_p * vx_p * inv_v2) + APW_C_D90 * (vy_p * vy_p * inv_v2)
        } else {
            APW_C_D90
        };
        let drag_k = 0.5 * rho * b * l * cd * speed;
        let fd_x = drag_k * vx_p;
        let fd_y = drag_k * vy_p;

        let l4 = l * l * l * l;
        let tau_d =
            (PI / 16.0) * rho * b * l4 * (APW_MU_1 * speed / l + APW_MU_2 * abs(omega)) * omega;

        let a_xp = ((self.mass_kg + self.m22) * omega * vy_p
            - rho * b * gamma * vy_p
            - self.buoyant_mass_kg * GRAVITY_M_S2 * sin_th
            - fd_x)
            / (self.mass_kg + self.m11);
        let a_yp = (-(self.mass_kg + self.m11) * omega * vx_p + rho * b * gamma * vx_p
            - self.buoyant_mass_kg * GRAVITY_M_S2 * cos_th
            - fd_y)
            / (self.mass_kg + self.m22);
        let alpha = ((self.m11 - self.m22) * vx_p * vy_p - tau_d) / (self.inertia + self.ia);

        // Transform body-frame velocity derivatives back into the inertial frame.
        let ax_in = a_xp - omega * vy_p;
        let ay_in = a_yp + omega * vx_p;
        let ah = ax_in * cos_th - ay_in * sin_th;
        let ay = ax_in * sin_th + ay_in * cos_th;

        // Lateral out-of-plane aerodynamic drag couples 3D crosswinds smoothly.
        let a_lat =
            -0.5 * rho * (b * l * 0.65) * abs(v_lat) * v_lat / (self.mass_kg + 0.5 * self.m22);
        let ax = ah * cos_psi - a_lat * sin_psi;
        let az = ah * sin_psi + a_lat * cos_psi;

        (Vec3::new(ax, ay, az), omega, alpha)
    }

    fn rk4_substep(&mut self, h: f64, wind: Vec3, cos_psi: f64, sin_psi: f64) {
        let p0 = self.position;
        let v0 = self.velocity;
        let th0 = self.angle_rad;
        let om0 = self.angular_velocity;

        let (a1, dth1, dom1) = self.deriv(v0, th0, om0, wind, cos_psi, sin_psi);
        let v1 = v0 + a1 * (0.5 * h);
        let (a2, dth2, dom2) = self.deriv(
            v1,
            th0 + 0.5 * h * dth1,
            om0 + 0.5 * h * dom1,
            wind,
            cos_psi,
            sin_psi,
        );
        let v2 = v0 + a2 * (0.5 * h);
        let (a3, dth3, dom3) = self.deriv(
            v2,
            th0 + 0.5 * h * dth2,
            om0 + 0.5 * h * dom2,
            wind,
            cos_psi,
            sin_psi,
        );
        let v3 = v0 + a3 * h;
        let (a4, dth4, dom4) =
            self.deriv(v3, th0 + h * dth3, om0 + h * dom3, wind, cos_psi, sin_psi);

        let sixth = h / 6.0;
        self.position = p0 + (v0 + v1 * 2.0 + v2 * 2.0 + v3) * sixth;
        self.velocity = v0 + (a1 + a2 * 2.0 + a3 * 2.0 + a4) * sixth;
        self.angle_rad = th0 + (dth1 + 2.0 * dth2 + 2.0 * dth3 + dth4) * sixth;
        self.angular_velocity = om0 + (dom1 + 2.0 * dom2 + 2.0 * dom3 + dom4) * sixth;
    }
}
