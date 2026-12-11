//! Two- and three-element arterial Windkessel models (Otto Frank 1899;
//! Westerhof et al. 1971).
//!
//! Units follow standard cardiovascular physiology:
//! - Pressure `P`: millimetres of mercury (`mmHg`)
//! - Flow `Q`: millilitres per second (`mL/s`)
//! - Peripheral resistance `R`: `mmHg·s/mL`
//! - Arterial compliance `C`: `mL/mmHg`
//! - Characteristic aortic impedance `Z_c`: `mmHg·s/mL` (`0` for the two-element model)
//!
//! Governing ODE for the compliance-chamber pressure `P_c`:
//!
//! `C * dP_c/dt = Q_in(t) - (P_c - P_v) / R`
//!
//! Arterial (aortic) pressure:
//!
//! `P_a(t) = P_c(t) + Z_c * Q_in(t)`
//!
//! With `Q_in = 0` and `P_v = 0`, `P_c(t) = P_0 * exp(-t / (R * C))`, the exact
//! hydraulic analogue of an RC circuit discharging with time constant `τ = R * C`.

use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{
    check_non_negative, check_positive_param, check_positive_step, check_positive_tc,
    HemodynamicsError,
};

/// Parameters of a two-element (`characteristic_impedance == 0`) or
/// three-element (`characteristic_impedance > 0`) arterial Windkessel model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindkesselParams {
    /// Peripheral vascular resistance `R` in `mmHg·s/mL` (typical resting adult `1.0`).
    pub resistance: f64,
    /// Total arterial compliance `C` in `mL/mmHg` (compliant aorta `1.5`; stiff `0.6–0.75`).
    pub compliance: f64,
    /// Characteristic aortic impedance `Z_c` in `mmHg·s/mL` (`0.0` for two-element; typical `0.05` for three-element).
    pub characteristic_impedance: f64,
    /// Downstream venous pressure `P_v` in `mmHg` (default `0.0`).
    pub venous_pressure_mmhg: f64,
}

impl Default for WindkesselParams {
    fn default() -> Self {
        Self::three_element_compliant()
    }
}

impl WindkesselParams {
    /// Two-element Otto Frank Windkessel (`Z_c = 0`, `P_v = 0`).
    pub fn try_two_element(resistance: f64, compliance: f64) -> Result<Self, HemodynamicsError> {
        let p = Self {
            resistance,
            compliance,
            characteristic_impedance: 0.0,
            venous_pressure_mmhg: 0.0,
        };
        p.validate()?;
        Ok(p)
    }

    /// Three-element Westerhof Windkessel (`Z_c >= 0`, `P_v = 0`).
    pub fn try_three_element(
        resistance: f64,
        compliance: f64,
        characteristic_impedance: f64,
    ) -> Result<Self, HemodynamicsError> {
        let p = Self {
            resistance,
            compliance,
            characteristic_impedance,
            venous_pressure_mmhg: 0.0,
        };
        p.validate()?;
        Ok(p)
    }

    /// Typical resting compliant adult aorta (`R = 1.05`, `C = 1.5`, `Z_c = 0.05`).
    pub const fn three_element_compliant() -> Self {
        Self {
            resistance: 1.05,
            compliance: 1.5,
            characteristic_impedance: 0.05,
            venous_pressure_mmhg: 0.0,
        }
    }

    /// Stiffened (aged) artery with halved compliance (`C = 0.70`) and doubled pulse pressure.
    pub const fn three_element_stiff() -> Self {
        Self {
            resistance: 1.05,
            compliance: 0.70,
            characteristic_impedance: 0.08,
            venous_pressure_mmhg: 0.0,
        }
    }

    /// Validates that `resistance > 0`, `compliance > 0`, `characteristic_impedance >= 0`,
    /// and `venous_pressure_mmhg` is finite and non-negative.
    pub fn validate(&self) -> Result<(), HemodynamicsError> {
        check_positive_param("resistance", self.resistance)?;
        check_positive_param("compliance", self.compliance)?;
        check_non_negative("characteristic_impedance", self.characteristic_impedance)?;
        check_non_negative("venous_pressure_mmhg", self.venous_pressure_mmhg)?;
        Ok(())
    }

    /// Diastolic exponential decay time constant `τ = R * C` in seconds.
    pub fn time_constant_s(&self) -> f64 {
        self.resistance * self.compliance
    }

    /// Documented maximum stable single RK4 step in seconds (`0.25 * R * C`).
    pub fn max_stable_dt(&self) -> Seconds {
        Seconds(0.25 * self.time_constant_s())
    }
}

/// Periodic half-sine ventricular ejection wave `Q_in(t)` in `mL/s`.
///
/// Over each cardiac period `T = 60 / heart_rate_bpm`, blood is ejected during
/// systole (`0 <= phase < systolic_fraction * T`) with integral equal to
/// `stroke_volume_ml`, and `0` during diastole while the aortic valve is closed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardiacWave {
    /// Heart rate in beats per minute (default `72.0` bpm).
    pub heart_rate_bpm: f64,
    /// Left-ventricular stroke volume in `mL` per beat (default `75.0` mL).
    pub stroke_volume_ml: f64,
    /// Fraction of each beat spent in systole, in `(0, 1)` (default `0.35`).
    pub systolic_fraction: f64,
}

impl Default for CardiacWave {
    fn default() -> Self {
        Self::resting_adult()
    }
}

impl CardiacWave {
    /// Resting adult cardiac ejection (`72 bpm`, `75 mL` stroke volume, `35%` systole).
    pub const fn resting_adult() -> Self {
        Self {
            heart_rate_bpm: 72.0,
            stroke_volume_ml: 75.0,
            systolic_fraction: 0.35,
        }
    }

    /// Validates cardiac wave parameters.
    pub fn try_new(
        heart_rate_bpm: f64,
        stroke_volume_ml: f64,
        systolic_fraction: f64,
    ) -> Result<Self, HemodynamicsError> {
        check_positive_param("heart_rate_bpm", heart_rate_bpm)?;
        check_positive_param("stroke_volume_ml", stroke_volume_ml)?;
        if !systolic_fraction.is_finite() || systolic_fraction <= 0.0 || systolic_fraction >= 1.0 {
            return Err(HemodynamicsError::NonPositiveParameter {
                name: "systolic_fraction",
                value: systolic_fraction,
            });
        }
        Ok(Self {
            heart_rate_bpm,
            stroke_volume_ml,
            systolic_fraction,
        })
    }

    /// Duration of one cardiac cycle `T = 60 / heart_rate_bpm` in seconds.
    pub fn period_s(&self) -> f64 {
        60.0 / self.heart_rate_bpm
    }

    /// Instantaneous aortic inflow `Q_in(t)` in `mL/s` at time `t_s` seconds.
    pub fn flow_ml_per_s(&self, t_s: f64) -> f64 {
        let period = self.period_s();
        let cycles = float::floor(t_s / period);
        let phase = t_s - cycles * period;
        let t_sys = self.systolic_fraction * period;
        if phase < 0.0 || phase >= t_sys {
            return 0.0;
        }
        let q_peak = (PI * self.stroke_volume_ml) / (2.0 * t_sys);
        q_peak * float::sin(PI * phase / t_sys)
    }
}

/// Observable state of the arterial [`Windkessel`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindkesselState {
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// Pressure across the arterial compliance chamber `P_c` in `mmHg`.
    pub compliance_pressure_mmhg: f64,
    /// Aortic / arterial pressure `P_a = P_c + Z_c * Q_in` in `mmHg`.
    pub arterial_pressure_mmhg: f64,
    /// Instantaneous cardiac inflow `Q_in` in `mL/s`.
    pub inflow_ml_per_s: f64,
    /// Peripheral outflow `(P_c - P_v) / R` in `mL/s`.
    pub outflow_ml_per_s: f64,
}

/// Input applied to a [`Windkessel`] simulation before stepping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindkesselInput {
    /// Drives the artery with a fixed inflow `Q_in` in `mL/s` (detaches any cardiac wave).
    SetInflowMlPerS(f64),
    /// Drives the artery with a periodic [`CardiacWave`].
    SetCardiacWave(CardiacWave),
    /// Updates arterial compliance `C` in `mL/mmHg` (ignored if non-positive or non-finite).
    SetCompliance(f64),
    /// Updates peripheral resistance `R` in `mmHg·s/mL` (ignored if non-positive or non-finite).
    SetResistance(f64),
    /// Updates characteristic impedance `Z_c` in `mmHg·s/mL` (ignored if negative or non-finite).
    SetImpedance(f64),
    /// Resets pressure to `initial_pressure_mmhg` and time to `0.0`.
    Reset(f64),
}

/// Summary pressure metrics over one cardiac cycle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PulseSummary {
    /// Peak systolic arterial pressure in `mmHg`.
    pub systolic_mmhg: f64,
    /// Minimum diastolic arterial pressure in `mmHg`.
    pub diastolic_mmhg: f64,
    /// Time-averaged mean arterial pressure (MAP) in `mmHg`.
    pub mean_mmhg: f64,
    /// Pulse pressure `systolic - diastolic` in `mmHg`.
    pub pulse_pressure_mmhg: f64,
}

/// Arterial Windkessel simulation (two- or three-element), stepped with RK4.
#[derive(Debug, Clone, PartialEq)]
pub struct Windkessel {
    params: WindkesselParams,
    state: WindkesselState,
    wave: Option<CardiacWave>,
    manual_inflow: f64,
}

impl Default for Windkessel {
    fn default() -> Self {
        Self::new()
    }
}

impl Windkessel {
    /// Creates a compliant three-element Windkessel at `80 mmHg` driven by a
    /// resting adult cardiac wave.
    pub fn new() -> Self {
        let params = WindkesselParams::three_element_compliant();
        let wave = CardiacWave::resting_adult();
        let q0 = wave.flow_ml_per_s(0.0);
        let pc = 80.0;
        Self {
            params,
            state: WindkesselState {
                time_s: 0.0,
                compliance_pressure_mmhg: pc,
                arterial_pressure_mmhg: pc + params.characteristic_impedance * q0,
                inflow_ml_per_s: q0,
                outflow_ml_per_s: (pc - params.venous_pressure_mmhg) / params.resistance,
            },
            wave: Some(wave),
            manual_inflow: 0.0,
        }
    }

    /// Creates a Windkessel simulation with validated `params`, starting at
    /// `initial_pressure_mmhg` with zero manual inflow (no cardiac wave attached).
    pub fn try_new(
        params: WindkesselParams,
        initial_pressure_mmhg: f64,
    ) -> Result<Self, HemodynamicsError> {
        params.validate()?;
        if !initial_pressure_mmhg.is_finite() {
            return Err(HemodynamicsError::NonFiniteInput);
        }
        Ok(Self {
            params,
            state: WindkesselState {
                time_s: 0.0,
                compliance_pressure_mmhg: initial_pressure_mmhg,
                arterial_pressure_mmhg: initial_pressure_mmhg,
                inflow_ml_per_s: 0.0,
                outflow_ml_per_s: (initial_pressure_mmhg - params.venous_pressure_mmhg)
                    / params.resistance,
            },
            wave: None,
            manual_inflow: 0.0,
        })
    }

    /// Attaches a periodic [`CardiacWave`] and refreshes instantaneous inflow/pressure.
    pub fn with_cardiac_wave(mut self, wave: CardiacWave) -> Self {
        self.apply(WindkesselInput::SetCardiacWave(wave));
        self
    }

    /// Active Windkessel parameters.
    pub const fn params(&self) -> &WindkesselParams {
        &self.params
    }

    /// Diastolic decay time constant `τ = R * C` in seconds.
    pub fn time_constant_s(&self) -> f64 {
        self.params.time_constant_s()
    }

    /// Maximum stable single RK4 step in seconds.
    pub fn max_stable_dt(&self) -> Seconds {
        self.params.max_stable_dt()
    }

    /// Advances by a single checked RK4 step `dt`, returning an error if `dt`
    /// is non-positive or exceeds [`Self::max_stable_dt`].
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), HemodynamicsError> {
        let h = check_positive_step(dt.get())?;
        let max_dt = self.max_stable_dt().get();
        if h > max_dt {
            return Err(HemodynamicsError::StepExceedsLimit { dt: h, max_dt });
        }
        self.rk4_step(h);
        Ok(())
    }

    /// Measures steady-state systolic, diastolic, mean and pulse pressures by
    /// running `warmup_cycles` beats and recording one complete cycle at step `dt_s`.
    pub fn steady_pulse_summary(
        params: WindkesselParams,
        wave: CardiacWave,
        warmup_cycles: usize,
        dt_s: f64,
    ) -> Result<PulseSummary, HemodynamicsError> {
        params.validate()?;
        let dt = check_positive_tc("dt_s", dt_s)?;
        let mean_q = wave.stroke_volume_ml / wave.period_s();
        let initial_p = params.venous_pressure_mmhg + params.resistance * mean_q;
        let mut sim = Self::try_new(params, initial_p)?.with_cardiac_wave(wave);

        let period = wave.period_s();
        let steps_per_beat = ((float::round(period / dt) as usize).max(1)).max(1);
        let step_dt = Seconds(period / steps_per_beat as f64);

        for _ in 0..(warmup_cycles * steps_per_beat) {
            sim.step(step_dt);
        }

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
        Ok(PulseSummary {
            systolic_mmhg: systolic,
            diastolic_mmhg: diastolic,
            mean_mmhg: sum_p / steps_per_beat as f64,
            pulse_pressure_mmhg: systolic - diastolic,
        })
    }

    fn inflow_at(&self, t_s: f64) -> f64 {
        match self.wave {
            Some(w) => w.flow_ml_per_s(t_s),
            None => self.manual_inflow,
        }
    }

    fn dpc_dt(&self, t_s: f64, pc: f64) -> f64 {
        let q_in = self.inflow_at(t_s);
        let q_out = (pc - self.params.venous_pressure_mmhg) / self.params.resistance;
        (q_in - q_out) / self.params.compliance
    }

    fn rk4_step(&mut self, h: f64) {
        let t0 = self.state.time_s;
        let pc0 = self.state.compliance_pressure_mmhg;

        let k1 = self.dpc_dt(t0, pc0);
        let k2 = self.dpc_dt(t0 + 0.5 * h, pc0 + 0.5 * h * k1);
        let k3 = self.dpc_dt(t0 + 0.5 * h, pc0 + 0.5 * h * k2);
        let k4 = self.dpc_dt(t0 + h, pc0 + h * k3);

        let t1 = t0 + h;
        let pc1 = pc0 + (h / 6.0) * (k1 + 2.0 * k2 + 2.0 * k3 + k4);
        let q_in = self.inflow_at(t1);
        let q_out = (pc1 - self.params.venous_pressure_mmhg) / self.params.resistance;

        self.state.time_s = t1;
        self.state.compliance_pressure_mmhg = pc1;
        self.state.inflow_ml_per_s = q_in;
        self.state.outflow_ml_per_s = q_out;
        self.state.arterial_pressure_mmhg = pc1 + self.params.characteristic_impedance * q_in;
    }

    fn refresh_outputs(&mut self) {
        let q_in = self.inflow_at(self.state.time_s);
        let pc = self.state.compliance_pressure_mmhg;
        self.state.inflow_ml_per_s = q_in;
        self.state.outflow_ml_per_s =
            (pc - self.params.venous_pressure_mmhg) / self.params.resistance;
        self.state.arterial_pressure_mmhg = pc + self.params.characteristic_impedance * q_in;
    }
}

impl Simulation for Windkessel {
    type State = WindkesselState;
    type Input = WindkesselInput;

    fn step(&mut self, dt: Seconds) {
        let total = dt.get();
        if !total.is_finite() || total <= 0.0 {
            return;
        }
        let max_dt = self.max_stable_dt().get();
        let substeps = if total <= max_dt {
            1
        } else {
            (float::floor(total / max_dt) as usize) + 1
        };
        let h = total / substeps as f64;
        for _ in 0..substeps {
            self.rk4_step(h);
        }
    }

    fn apply(&mut self, input: WindkesselInput) {
        match input {
            WindkesselInput::SetInflowMlPerS(q) => {
                if q.is_finite() {
                    self.wave = None;
                    self.manual_inflow = q;
                    self.refresh_outputs();
                }
            }
            WindkesselInput::SetCardiacWave(w) => {
                self.wave = Some(w);
                self.refresh_outputs();
            }
            WindkesselInput::SetCompliance(c) => {
                if c.is_finite() && c > 0.0 {
                    self.params.compliance = c;
                }
            }
            WindkesselInput::SetResistance(r) => {
                if r.is_finite() && r > 0.0 {
                    self.params.resistance = r;
                    self.refresh_outputs();
                }
            }
            WindkesselInput::SetImpedance(z) => {
                if z.is_finite() && z >= 0.0 {
                    self.params.characteristic_impedance = z;
                    self.refresh_outputs();
                }
            }
            WindkesselInput::Reset(p0) => {
                if p0.is_finite() {
                    self.state.time_s = 0.0;
                    self.state.compliance_pressure_mmhg = p0;
                    self.refresh_outputs();
                }
            }
        }
    }

    fn state(&self) -> &WindkesselState {
        &self.state
    }
}

impl Snapshot for Windkessel {
    type Snapshot = Windkessel;

    fn snapshot(&self) -> Windkessel {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Windkessel) {
        *self = snapshot.clone();
    }
}
