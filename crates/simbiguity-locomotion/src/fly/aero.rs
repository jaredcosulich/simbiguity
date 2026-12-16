//! Pure aerodynamic formulas, quasi-steady blade-element lift, wing kinematics,
//! and Pennycuick (2008) mechanical power curves.

use core::f64::consts::{FRAC_PI_2, PI, TAU};

use simbiguity_math::float::{atan2, clamp_f64, cos, powf, sin, sqrt};

use super::plan::{FlightRegime, FlyerPlan, WING_STRIPS};

/// Articulated wing pose for rendering and animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WingAngles {
    /// Dihedral / elevation angle in radians (`+` = wing raised above horizontal).
    pub flap_rad: f64,
    /// Wing twist / feathering pitch angle in radians (`+` = leading edge pitched up).
    pub pitch_rad: f64,
    /// Fore-aft sweep angle in radians (`+` = swept forward in the stroke plane).
    pub sweep_rad: f64,
    /// Wing span flexion factor in `[0.55, 1.0]` (`1.0` = fully extended on downstroke).
    pub fold: f64,
    /// Normalised wingbeat cycle phase in `[0, 1)`.
    pub phase: f64,
}

/// Wing loading $W / S = m g / S$ in $\text{N/m}^2$.
pub fn wing_loading(mass_kg: f64, wing_area_m2: f64, gravity: f64) -> f64 {
    if !mass_kg.is_finite()
        || !wing_area_m2.is_finite()
        || !gravity.is_finite()
        || mass_kg <= 0.0
        || wing_area_m2 <= 0.0
        || gravity <= 0.0
    {
        return 0.0;
    }
    (mass_kg * gravity) / wing_area_m2
}

/// Minimum level flight speed $V_{\min} = \sqrt{\frac{2 m g}{\rho S C_{L,\max}}}$ in m/s.
pub fn minimum_flight_speed(
    mass_kg: f64,
    wing_area_m2: f64,
    cl_max: f64,
    air_density: f64,
    gravity: f64,
) -> f64 {
    if !mass_kg.is_finite()
        || !wing_area_m2.is_finite()
        || !cl_max.is_finite()
        || !air_density.is_finite()
        || !gravity.is_finite()
        || mass_kg <= 0.0
        || wing_area_m2 <= 0.0
        || cl_max <= 0.0
        || air_density <= 0.0
        || gravity <= 0.0
    {
        return 0.0;
    }
    sqrt((2.0 * mass_kg * gravity) / (air_density * wing_area_m2 * cl_max))
}

/// Pennycuick (1996, 2008) wingbeat frequency scaling in Hz:
///
/// $$f = m^{3/8} g^{1/2} b^{-23/24} S^{-1/3} \rho^{-3/8}.$$
pub fn pennycuick_wingbeat_frequency(
    mass_kg: f64,
    wingspan_m: f64,
    wing_area_m2: f64,
    air_density: f64,
    gravity: f64,
) -> f64 {
    if !mass_kg.is_finite()
        || !wingspan_m.is_finite()
        || !wing_area_m2.is_finite()
        || !air_density.is_finite()
        || !gravity.is_finite()
        || mass_kg <= 0.0
        || wingspan_m <= 0.0
        || wing_area_m2 <= 0.0
        || air_density <= 0.0
        || gravity <= 0.0
    {
        return 0.0;
    }
    powf(mass_kg, 0.375)
        * sqrt(gravity)
        * powf(wingspan_m, -23.0 / 24.0)
        * powf(wing_area_m2, -1.0 / 3.0)
        * powf(air_density, -0.375)
}

/// Quasi-steady airfoil lift coefficient $C_L(\alpha)$ with linear attached-flow
/// slope and post-stall drop beyond the stall angle.
pub fn blade_element_lift_coeff(alpha_rad: f64, cl_max: f64) -> f64 {
    if !alpha_rad.is_finite() || !cl_max.is_finite() || cl_max <= 0.0 {
        return 0.0;
    }
    let sign = if alpha_rad < 0.0 { -1.0 } else { 1.0 };
    let a = if alpha_rad < 0.0 {
        -alpha_rad
    } else {
        alpha_rad
    };
    let slope = 5.5;
    let alpha_stall = cl_max / slope;
    let cl_mag = if a <= alpha_stall {
        slope * a
    } else if a <= FRAC_PI_2 {
        let t = clamp_f64((a - alpha_stall) / 0.16, 0.0, 1.0);
        let dropped = cl_max * (1.0 - 0.34 * t);
        let plate = 0.72 * cl_max * sin(2.0 * a).abs();
        if dropped > plate {
            dropped
        } else {
            plate
        }
    } else {
        0.0
    };
    sign * cl_mag
}

pub(crate) struct AeroContext {
    pub v_fwd: f64,
    pub v_y: f64,
    pub airspeed: f64,
    pub v_min: f64,
    pub base_hz: f64,
    pub weight: f64,
    pub altitude_m: f64,
    pub target_altitude_m: f64,
    pub target_speed: f64,
    pub throttle: f64,
    pub phase_rad: f64,
}

pub(crate) struct AeroForces {
    pub regime: FlightRegime,
    pub stalled: bool,
    pub active_hz: f64,
    pub lift_n: f64,
    pub thrust_n: f64,
    pub drag_n: f64,
    pub body_pitch: f64,
}

pub(crate) fn eval_hover_aero(plan: &FlyerPlan, ctx: &AeroContext) -> AeroForces {
    let hover_hz = ctx.base_hz * 1.32 * clamp_f64(ctx.throttle, 0.2, 1.4);
    let omega = TAU * hover_hz;
    let phi = plan.stroke_amplitude_rad;
    let half_span = 0.5 * plan.wingspan_m;
    let rho = plan.air_density_kg_m3;
    let s_area = plan.wing_area_m2;

    let mut mean_be_lift = 0.0;
    let mut weight_sum = 0.0;
    for i in 0..WING_STRIPS {
        let eta = (i as f64 + 0.5) / (WING_STRIPS as f64);
        let chord_w = sqrt(clamp_f64(1.0 - 0.85 * eta * eta, 0.05, 1.0)) * (0.65 + 0.55 * eta);
        weight_sum += chord_w;
        let r = eta * half_span;
        let v_sweep_sq = 0.5 * (r * omega * phi) * (r * omega * phi);
        let v_loc_sq = v_sweep_sq + ctx.v_fwd * ctx.v_fwd;
        let cl_eff = 0.88 * plan.cl_max;
        mean_be_lift += 0.5 * rho * v_loc_sq * chord_w * cl_eff;
    }
    let raw_lift = if weight_sum > 0.0 {
        (mean_be_lift / weight_sum) * s_area
    } else {
        0.0
    };

    let alt_err = ctx.target_altitude_m - ctx.altitude_m;
    let trim = clamp_f64(1.0 + 0.25 * alt_err - 0.45 * ctx.v_y, 0.72, 1.28);
    let beat_ripple = 1.0 + 0.03 * cos(2.0 * ctx.phase_rad);
    let lift_n = raw_lift * trim * beat_ripple * clamp_f64(ctx.throttle, 0.0, 1.3);

    let drag_n = 0.5
        * rho
        * (plan.parasite_drag_area_m2 + s_area * plan.cd_profile)
        * ctx.airspeed
        * ctx.airspeed
        + 0.008 * ctx.v_fwd;
    let speed_err = ctx.target_speed - ctx.v_fwd;
    let thrust_n = drag_n + plan.mass_kg * clamp_f64(3.0 * speed_err, -6.0, 8.0);
    let stalled = ctx.throttle < 0.65 && lift_n < 0.75 * ctx.weight;
    let regime = if stalled {
        FlightRegime::Stall
    } else if ctx.v_fwd < 1.2 {
        FlightRegime::Hover
    } else {
        FlightRegime::Cruise
    };
    let body_pitch = clamp_f64(0.50 - 0.045 * ctx.v_fwd, 0.08, 0.55);
    AeroForces {
        regime,
        stalled,
        active_hz: hover_hz,
        lift_n,
        thrust_n,
        drag_n,
        body_pitch,
    }
}

pub(crate) fn eval_forward_aero(plan: &FlyerPlan, ctx: &AeroContext) -> AeroForces {
    let rho = plan.air_density_kg_m3;
    let s_area = plan.wing_area_m2;
    let ar = plan.aspect_ratio();
    let half_span = 0.5 * plan.wingspan_m;
    let taking_off = ctx.v_fwd < ctx.v_min && ctx.throttle > 1.08 && ctx.target_speed >= ctx.v_min;
    let stalled = ctx.v_fwd < ctx.v_min && !taking_off;

    let active_hz = if ctx.throttle <= 0.05 {
        0.0
    } else if taking_off {
        ctx.base_hz * 1.18
    } else if stalled {
        ctx.base_hz * clamp_f64(0.75 + 0.35 * ctx.throttle, 0.5, 1.1)
    } else {
        ctx.base_hz * clamp_f64(0.85 + 0.20 * ctx.throttle, 0.7, 1.2)
    };

    let q_fwd = 0.5 * rho * ctx.v_fwd * ctx.v_fwd * s_area;
    let cl_needed = if q_fwd > 1e-6 {
        ctx.weight / q_fwd
    } else {
        10.0
    };
    let alpha_stall = plan.cl_max / 5.5;
    let alpha_cmd = if stalled {
        alpha_stall + 0.24
    } else {
        let alt_corr = clamp_f64(
            0.04 * (ctx.target_altitude_m - ctx.altitude_m) - 0.08 * ctx.v_y,
            -0.18,
            0.22,
        );
        clamp_f64((cl_needed * (1.0 + alt_corr)) / 5.5, 0.02, alpha_stall)
    };

    let omega = TAU * active_hz;
    let phi = plan.stroke_amplitude_rad;
    let mut be_lift = 0.0;
    let mut area_w_sum = 0.0;
    let flap_vel_factor = -sin(ctx.phase_rad);
    for i in 0..WING_STRIPS {
        let eta = (i as f64 + 0.5) / (WING_STRIPS as f64);
        let w_i = sqrt(clamp_f64(1.0 - eta * eta, 0.04, 1.0));
        area_w_sum += w_i;
        let r = eta * half_span;
        let v_flap = r * omega * phi * flap_vel_factor;
        let v_loc_sq = ctx.v_fwd * ctx.v_fwd + 0.35 * v_flap * v_flap;
        let d_alpha = if ctx.v_fwd > 1.0 {
            clamp_f64(atan2(0.20 * v_flap, ctx.v_fwd), -0.18, 0.18)
        } else {
            0.0
        };
        let cl_i = blade_element_lift_coeff(alpha_cmd + d_alpha, plan.cl_max);
        be_lift += 0.5 * rho * v_loc_sq * w_i * cl_i;
    }
    let mut lift_n = if area_w_sum > 0.0 {
        (be_lift / area_w_sum) * s_area
    } else {
        0.0
    };

    if taking_off {
        let takeoff_boost = ctx.weight * (1.08 - 0.08 * (ctx.v_fwd / ctx.v_min));
        if lift_n < takeoff_boost {
            lift_n = takeoff_boost;
        }
    }

    let cl_eff = if q_fwd > 1e-6 {
        clamp_f64(lift_n / q_fwd, 0.0, plan.cl_max)
    } else {
        0.0
    };
    let cd_induced = 1.2 * cl_eff * cl_eff / (PI * ar);
    let stall_drag_extra = if stalled { 0.35 } else { 0.0 };
    let speed_err = ctx.target_speed - ctx.v_fwd;
    let flare_drag_extra = if speed_err < -0.5 {
        clamp_f64(-0.14 * speed_err, 0.0, 0.95)
    } else {
        0.0
    };
    let drag_n = 0.5
        * rho
        * (plan.parasite_drag_area_m2
            + s_area * (plan.cd_profile + cd_induced + stall_drag_extra + flare_drag_extra))
        * ctx.airspeed
        * ctx.airspeed;

    let max_thrust = ctx.weight * 0.65 * ctx.throttle;
    let desired_thrust = if ctx.throttle <= 0.05 {
        0.0
    } else {
        drag_n + plan.mass_kg * (1.8 * speed_err)
    };
    let thrust_n = clamp_f64(desired_thrust, 0.0, max_thrust);

    let regime = if taking_off {
        FlightRegime::Takeoff
    } else if stalled {
        FlightRegime::Stall
    } else {
        FlightRegime::Cruise
    };

    let body_pitch = match regime {
        FlightRegime::Takeoff => 0.24,
        FlightRegime::Cruise => clamp_f64(atan2(ctx.v_y, ctx.v_fwd.max(2.0)) + 0.04, -0.25, 0.30),
        FlightRegime::Stall => clamp_f64(-0.32 + 0.08 * ctx.v_y, -0.58, -0.15),
        FlightRegime::Hover => 0.48,
    };

    AeroForces {
        regime,
        stalled,
        active_hz,
        lift_n,
        thrust_n,
        drag_n,
        body_pitch,
    }
}

pub(crate) fn eval_wing_angles(
    plan: &FlyerPlan,
    phase_rad: f64,
    throttle: f64,
    regime: FlightRegime,
    airspeed: f64,
) -> WingAngles {
    let phase = wrap_tau(phase_rad) / TAU;
    let amp_scale = match regime {
        FlightRegime::Takeoff => 1.15,
        FlightRegime::Stall => 0.65,
        FlightRegime::Hover => 1.0,
        FlightRegime::Cruise => clamp_f64(0.5 + 0.5 * throttle, 0.15, 1.15),
    };
    let amp = plan.stroke_amplitude_rad * amp_scale;

    if plan.can_hover && airspeed < 2.0 {
        let sweep = amp * sin(phase_rad);
        let flap = 0.22 * sin(2.0 * phase_rad);
        let pitch = 0.62 * cos(phase_rad);
        WingAngles {
            flap_rad: flap,
            pitch_rad: pitch,
            sweep_rad: sweep,
            fold: 0.98,
            phase,
        }
    } else {
        let flap = 0.08 + amp * cos(phase_rad);
        let downstroke = sin(phase_rad) >= 0.0;
        let fold = if downstroke {
            1.0
        } else {
            0.72 + 0.28 * cos(phase_rad).abs()
        };
        let pitch = if regime == FlightRegime::Stall {
            0.38 + 0.12 * sin(phase_rad)
        } else {
            0.10 - 0.24 * sin(phase_rad)
        };
        let sweep = 0.16 * sin(phase_rad);
        WingAngles {
            flap_rad: flap,
            pitch_rad: pitch,
            sweep_rad: sweep,
            fold,
            phase,
        }
    }
}

/// Pennycuick (2008) U-shaped mechanical flight power curve: induced + parasite + profile.
pub(crate) fn pennycuick_power(
    plan: &FlyerPlan,
    airspeed: f64,
    wingbeat_hz: f64,
    throttle: f64,
) -> f64 {
    let rho = plan.air_density_kg_m3;
    let weight = plan.mass_kg * plan.gravity;
    let disk_area = 0.25 * PI * plan.wingspan_m * plan.wingspan_m;
    let v_i = sqrt(weight / (2.0 * rho * disk_area));
    let v_eff = sqrt(airspeed * airspeed + v_i * v_i);

    let p_induced = (1.2 * weight * weight) / (2.0 * rho * disk_area * v_eff);
    let p_parasite = 0.5 * rho * plan.parasite_drag_area_m2 * airspeed * airspeed * airspeed;

    let v_tip = 0.5 * plan.wingspan_m * TAU * wingbeat_hz * plan.stroke_amplitude_rad;
    let v_ref = sqrt(airspeed * airspeed + 0.25 * v_tip * v_tip);
    let p_profile = 0.5
        * rho
        * plan.wing_area_m2
        * plan.cd_profile
        * v_ref
        * v_ref
        * v_ref
        * clamp_f64(throttle, 0.2, 1.4);

    p_induced + p_parasite + p_profile
}

pub(crate) fn wrap_tau(angle: f64) -> f64 {
    let cycles = (angle / TAU) as i64 as f64;
    let mut r = angle - cycles * TAU;
    if r < 0.0 {
        r += TAU;
    }
    r
}
