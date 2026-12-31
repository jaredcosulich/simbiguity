//! Westerhof three-element Windkessel input impedance, sinusoidal inflow
//! sourcing, and exact closed-form periodic steady state for half-sine
//! ventricular ejection.
//!
//! Reference: Westerhof, Lankhaar & Westerhof, "The arterial Windkessel",
//! *Med. Biol. Eng. Comput.* 47:131–141 (2009).

use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float;

use crate::error::{check_positive_param, check_positive_tc, HemodynamicsError};
use crate::windkessel::{CardiacWave, PulseSummary, Windkessel, WindkesselParams};

/// Number of uniform grid intervals across systole used to evaluate the
/// closed-form periodic half-sine arterial pressure waveform.
const STEADY_STATE_GRID_STEPS: usize = 4096;

/// Private inflow driver backing [`Windkessel`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum InflowSource {
    /// Constant manual inflow `Q_in` in `mL/s`.
    Constant(f64),
    /// Periodic half-sine ventricular ejection wave.
    Cardiac(CardiacWave),
    /// Sinusoidal inflow `Q_in(t) = mean + amplitude * sin(2 * pi * f * t)`.
    Sinusoid {
        mean_ml_per_s: f64,
        amplitude_ml_per_s: f64,
        frequency_hz: f64,
    },
}

impl InflowSource {
    /// Validates and constructs a sinusoidal inflow source.
    pub(crate) fn try_sinusoid(
        mean_ml_per_s: f64,
        amplitude_ml_per_s: f64,
        frequency_hz: f64,
    ) -> Result<Self, HemodynamicsError> {
        if !mean_ml_per_s.is_finite() {
            return Err(HemodynamicsError::NonFiniteInput);
        }
        check_positive_param("amplitude_ml_per_s", amplitude_ml_per_s)?;
        check_positive_param("frequency_hz", frequency_hz)?;
        Ok(Self::Sinusoid {
            mean_ml_per_s,
            amplitude_ml_per_s,
            frequency_hz,
        })
    }

    /// Evaluates instantaneous inflow `Q_in(t)` in `mL/s` at time `t_s`.
    pub(crate) fn flow_ml_per_s(&self, t_s: f64) -> f64 {
        match *self {
            Self::Constant(q) => q,
            Self::Cardiac(w) => w.flow_ml_per_s(t_s),
            Self::Sinusoid {
                mean_ml_per_s,
                amplitude_ml_per_s,
                frequency_hz,
            } => mean_ml_per_s + amplitude_ml_per_s * float::sin(2.0 * PI * frequency_hz * t_s),
        }
    }
}

/// Closed-form Westerhof input impedance `Z(i*omega) = Z_c + R / (1 + i*omega*R*C)`
/// at frequency `frequency_hz` (`Hz`).
///
/// Returns `(magnitude, phase_rad)`, where `magnitude` is `|Z|` in
/// `mmHg·s/mL` and `phase_rad` is `arg(Z)` in radians (`(-pi/2, 0]` for
/// positive frequencies and `0.0` at DC).
pub fn input_impedance(params: WindkesselParams, frequency_hz: f64) -> (f64, f64) {
    let omega = 2.0 * PI * frequency_hz;
    let wt = omega * params.resistance * params.compliance;
    let denom = 1.0 + wt * wt;
    let re = params.characteristic_impedance + params.resistance / denom;
    let im = if wt == 0.0 {
        0.0
    } else {
        -params.resistance * wt / denom
    };
    let magnitude = float::sqrt(re * re + im * im);
    let phase_rad = float::atan2(im, re);
    (magnitude, phase_rad)
}

/// Closed-form coefficients for one periodic half-sine ejection cycle.
struct HalfSineCoeffs {
    t_sys: f64,
    q_peak: f64,
    tau: f64,
    a: f64,
    b: f64,
    hom_coeff: f64,
}

/// Solves `C * dP_c/dt + (P_c - P_v) / R = Q_peak * sin(pi * t / t_sys)` over
/// systole with periodic boundary matching `P_c(0) = P_c(T)`.
fn solve_half_sine_coeffs(params: WindkesselParams, wave: CardiacWave) -> HalfSineCoeffs {
    let period = wave.period_s();
    let t_sys = wave.systolic_fraction * period;
    let t_dia = period - t_sys;
    let q_peak = (PI * wave.stroke_volume_ml) / (2.0 * t_sys);
    let omega = PI / t_sys;
    let tau = params.time_constant_s();
    let wt = omega * tau;
    let denom = 1.0 + wt * wt;

    // Particular solution u_p(t) = a * sin(omega * t) + b * cos(omega * t)
    // for u(t) = P_c(t) - P_v during systole.
    let a = (q_peak * params.resistance) / denom;
    let b = -wt * a;

    // Periodic matching u(T) = u(0) = u0 across systole + exponential diastole.
    let exp_dia = float::exp(-t_dia / tau);
    let exp_period = float::exp(-period / tau);
    let u0 = (-b) * (exp_dia + exp_period) / (1.0 - exp_period);

    HalfSineCoeffs {
        t_sys,
        q_peak,
        tau,
        a,
        b,
        hom_coeff: u0 - b,
    }
}

/// Samples the exact closed-form arterial pressure across systole `[0, t_sys]`
/// to obtain `(systolic, diastolic)`.
///
/// Diastolic pressure decreases monotonically from `t_sys` to `T = 0`, so both
/// global extrema of `P_a(t)` occur within `[0, t_sys]`.
fn sample_systolic_extrema(params: WindkesselParams, coeffs: &HalfSineCoeffs) -> (f64, f64) {
    let mut systolic = f64::NEG_INFINITY;
    let mut diastolic = f64::INFINITY;
    let inv_steps = 1.0 / STEADY_STATE_GRID_STEPS as f64;
    for i in 0..=STEADY_STATE_GRID_STEPS {
        let frac = i as f64 * inv_steps;
        let t = coeffs.t_sys * frac;
        let (sin_wt, cos_wt) = float::sin_cos(PI * frac);
        let pc = params.venous_pressure_mmhg
            + coeffs.a * sin_wt
            + coeffs.b * cos_wt
            + coeffs.hom_coeff * float::exp(-t / coeffs.tau);
        let pa = pc + params.characteristic_impedance * coeffs.q_peak * sin_wt;
        if pa > systolic {
            systolic = pa;
        }
        if pa < diastolic {
            diastolic = pa;
        }
    }
    (systolic, diastolic)
}

/// Exact analytical periodic mean arterial pressure `MAP = P_v + (R + Z_c) * SV / T`.
fn exact_mean_arterial_pressure(params: WindkesselParams, wave: CardiacWave) -> f64 {
    params.venous_pressure_mmhg
        + (params.resistance + params.characteristic_impedance)
            * (wave.stroke_volume_ml / wave.period_s())
}

/// Exact closed-form periodic steady-state pressure summary for a
/// two- or three-element Windkessel driven by a half-sine [`CardiacWave`].
///
/// Solves `C * dP_c/dt + (P_c - P_v) / R = Q_in(t)` analytically over one
/// beat with periodic boundary matching `P_c(0) = P_c(T)`, then evaluates
/// `P_a(t) = P_c(t) + Z_c * Q_in(t)` on a dense grid over systole to obtain
/// exact systolic and diastolic pressures alongside the exact analytical mean
/// arterial pressure `MAP = P_v + (R + Z_c) * SV / T`.
pub fn half_sine_steady_state(params: WindkesselParams, wave: CardiacWave) -> PulseSummary {
    let coeffs = solve_half_sine_coeffs(params, wave);
    let (systolic, diastolic) = sample_systolic_extrema(params, &coeffs);
    let mean = exact_mean_arterial_pressure(params, wave);
    PulseSummary {
        systolic_mmhg: systolic,
        diastolic_mmhg: diastolic,
        mean_mmhg: mean,
        pulse_pressure_mmhg: systolic - diastolic,
    }
}

/// Records systolic, diastolic, mean, and pulse pressures across one cardiac cycle.
fn measure_one_cycle(
    sim: &mut Windkessel,
    steps_per_beat: usize,
    step_dt: Seconds,
) -> PulseSummary {
    let mut systolic = f64::NEG_INFINITY;
    let mut diastolic = f64::INFINITY;
    let mut sum_p = 0.0;
    for _ in 0..steps_per_beat {
        sim.step(step_dt);
        let p = sim.state().arterial_pressure_mmhg;
        if p > systolic {
            systolic = p;
        }
        if p < diastolic {
            diastolic = p;
        }
        sum_p += p;
    }
    PulseSummary {
        systolic_mmhg: systolic,
        diastolic_mmhg: diastolic,
        mean_mmhg: sum_p / steps_per_beat as f64,
        pulse_pressure_mmhg: systolic - diastolic,
    }
}

/// Runs warm-up cardiac cycles and records one steady-state beat's pressure summary.
pub(crate) fn run_steady_pulse_summary(
    params: WindkesselParams,
    wave: CardiacWave,
    warmup_cycles: usize,
    dt_s: f64,
) -> Result<PulseSummary, HemodynamicsError> {
    params.validate()?;
    let dt = check_positive_tc("dt_s", dt_s)?;
    let period = wave.period_s();
    let mean_q = wave.stroke_volume_ml / period;
    let initial_p = params.venous_pressure_mmhg + params.resistance * mean_q;
    let mut sim = Windkessel::try_new(params, initial_p)?.with_cardiac_wave(wave);

    let steps_per_beat = (float::round(period / dt) as usize).max(1);
    let step_dt = Seconds(period / steps_per_beat as f64);

    for _ in 0..(warmup_cycles * steps_per_beat) {
        sim.step(step_dt);
    }

    Ok(measure_one_cycle(&mut sim, steps_per_beat, step_dt))
}
