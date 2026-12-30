//! The Hodgkin–Huxley (1952) squid giant axon membrane model.
//!
//! Four coupled state variables — membrane voltage `V` (mV) and dimensionless
//! gating variables `m` (sodium activation), `h` (sodium inactivation), and
//! `n` (potassium activation) — reproduce the all-or-none action potential,
//! overshoot above +30 mV, afterhyperpolarisation, and absolute/relative
//! refractory periods:
//!
//! ```text
//!   C_m * dV/dt = I_ext - g_Na * m^3 * h * (V - E_Na)
//!                       - g_K  * n^4     * (V - E_K)
//!                       - g_L            * (V - E_L)
//!
//!   dx/dt = phi(T) * (alpha_x(V) * (1 - x) - beta_x(V) * x),   x in {m, h, n}
//!   phi(T) = 3^((T - 6.3) / 10)
//! ```
//!
//! Units are the classical electrophysiology units stated in the model card:
//! `V` and reversal potentials in mV, time in ms, `C_m` in µF/cm², conductances
//! in mS/cm², currents in µA/cm², and temperature `T` in °C.
//!
//! Gates are stepped with the unconditionally stable Rush–Larsen exponential
//! Euler scheme and membrane voltage with semi-implicit exponential Euler.
//!
//! Under quasi-static steady current at `6.3 °C`, the membrane remains at rest
//! up to the subcritical Hopf bifurcation near `9.78 µA/cm²` and sustains
//! repetitive firing down to the saddle-node of periodic orbits near
//! `6.26 µA/cm²` (Rinzel 1978), with bistability between them, as pinned by
//! `tests/hh_bifurcation.rs` (`hh_rest_survives_slow_ramp_to_9_5`,
//! `hh_fires_repetitively_above_hopf_at_10_1`, `hh_bistable_at_8_0`,
//! `hh_repetitive_firing_stops_near_6_26`, and
//! `hh_onset_frequency_at_cessation`).

use crate::error::{check_finite, check_non_negative, check_positive, NeuronError};
pub(crate) use crate::kinetics::rush_larsen;
pub use crate::kinetics::{
    alpha_h, alpha_m, alpha_n, beta_h, beta_m, beta_n, steady_state_gates, temperature_factor,
    HH_Q10, HH_REFERENCE_TEMP_C,
};
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

/// Parameters of a Hodgkin–Huxley (1952) membrane patch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HhParams {
    /// Specific membrane capacitance `C_m` in µF/cm² (default `1.0`).
    pub c_m_uf_per_cm2: f64,
    /// Maximum sodium conductance `g_Na` in mS/cm² (default `120.0`).
    pub g_na_ms_per_cm2: f64,
    /// Maximum potassium conductance `g_K` in mS/cm² (default `36.0`).
    pub g_k_ms_per_cm2: f64,
    /// Leak conductance `g_L` in mS/cm² (default `0.3`).
    pub g_l_ms_per_cm2: f64,
    /// Sodium reversal potential `E_Na` in mV (default `+50.0`).
    pub e_na_mv: f64,
    /// Potassium reversal potential `E_K` in mV (default `-77.0`).
    pub e_k_mv: f64,
    /// Leak reversal potential `E_L` in mV (default `-54.387`, giving rest ≈ `-65.0 mV`).
    pub e_l_mv: f64,
    /// Membrane temperature in °C (default `6.3`, Hodgkin & Huxley's squid bath).
    pub temperature_c: f64,
    /// Spike detection threshold in mV (default `0.0` mV upward crossing).
    pub spike_threshold_mv: f64,
}

impl HhParams {
    /// Standard Hodgkin & Huxley (1952) squid giant axon parameters at `6.3 °C`
    /// in modern sign convention (rest ≈ `−65.0 mV`).
    pub const fn squid_1952() -> Self {
        Self {
            c_m_uf_per_cm2: 1.0,
            g_na_ms_per_cm2: 120.0,
            g_k_ms_per_cm2: 36.0,
            g_l_ms_per_cm2: 0.3,
            e_na_mv: 50.0,
            e_k_mv: -77.0,
            e_l_mv: -54.387,
            temperature_c: HH_REFERENCE_TEMP_C,
            spike_threshold_mv: 0.0,
        }
    }

    /// Returns a copy with temperature set to `temp_c` °C.
    pub const fn at_temperature(mut self, temp_c: f64) -> Self {
        self.temperature_c = temp_c;
        self
    }

    /// Scales all active and leak conductances by `factor` (e.g. dense nodal
    /// channels at a node of Ranvier).
    pub fn with_conductance_scale(mut self, factor: f64) -> Self {
        self.g_na_ms_per_cm2 *= factor;
        self.g_k_ms_per_cm2 *= factor;
        self.g_l_ms_per_cm2 *= factor;
        self
    }

    /// Validates all parameters.
    pub fn validate(&self) -> Result<(), NeuronError> {
        check_positive("c_m_uf_per_cm2", self.c_m_uf_per_cm2)?;
        check_non_negative("g_na_ms_per_cm2", self.g_na_ms_per_cm2)?;
        check_non_negative("g_k_ms_per_cm2", self.g_k_ms_per_cm2)?;
        check_non_negative("g_l_ms_per_cm2", self.g_l_ms_per_cm2)?;
        check_finite("e_na_mv", self.e_na_mv)?;
        check_finite("e_k_mv", self.e_k_mv)?;
        check_finite("e_l_mv", self.e_l_mv)?;
        check_finite("temperature_c", self.temperature_c)?;
        check_finite("spike_threshold_mv", self.spike_threshold_mv)?;
        Ok(())
    }

    /// Recommended maximum integration step in ms for accurate Rush–Larsen
    /// integration at this temperature (`0.05 / phi(T)`, capped at `0.1 ms`).
    pub fn max_stable_dt_ms(&self) -> f64 {
        let phi = temperature_factor(self.temperature_c);
        let limit = 0.05 / phi;
        if limit > 0.1 {
            0.1
        } else {
            limit
        }
    }
}

impl Default for HhParams {
    fn default() -> Self {
        Self::squid_1952()
    }
}

/// Observable state of a [`HodgkinHuxley`] membrane patch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HhState {
    /// Membrane potential in mV.
    pub voltage_mv: f64,
    /// Sodium activation gate `m` in `[0, 1]`.
    pub m: f64,
    /// Sodium inactivation gate `h` in `[0, 1]`.
    pub h: f64,
    /// Potassium activation gate `n` in `[0, 1]`.
    pub n: f64,
    /// Elapsed simulation time in ms.
    pub time_ms: f64,
    /// Applied external current density in µA/cm².
    pub current_ua_per_cm2: f64,
    /// Instantaneous sodium current density `I_Na` in µA/cm² (outward positive).
    pub i_na_ua_per_cm2: f64,
    /// Instantaneous potassium current density `I_K` in µA/cm² (outward positive).
    pub i_k_ua_per_cm2: f64,
    /// Instantaneous leak current density `I_L` in µA/cm² (outward positive).
    pub i_l_ua_per_cm2: f64,
    /// Whether `voltage_mv` crossed `spike_threshold_mv` upward on the last step.
    pub spiked: bool,
    /// Time in ms of the most recent upward threshold crossing.
    pub last_spike_ms: Option<f64>,
    /// Cumulative number of action potentials detected.
    pub spike_count: u64,
}

/// External inputs applied to a [`HodgkinHuxley`] membrane patch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HhInput {
    /// Set external injected current density in µA/cm².
    SetCurrent(f64),
    /// Set synaptic conductance contribution `(g_syn_ms_per_cm2, e_syn_mv)`.
    SetSynapticConductance {
        /// Conductance density in mS/cm².
        g_ms_per_cm2: f64,
        /// Reversal potential in mV.
        e_mv: f64,
    },
    /// Set direct synaptic current density in µA/cm² (inward/depolarizing positive).
    SetSynapticCurrent(f64),
    /// Change membrane temperature in °C.
    SetTemperatureC(f64),
    /// Set zero-mean Gaussian current noise density std in µA/cm².
    SetNoiseStd(f64),
}

/// Single-compartment Hodgkin–Huxley neuron implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone)]
pub struct HodgkinHuxley {
    params: HhParams,
    state: HhState,
    synaptic_g_ms_per_cm2: f64,
    synaptic_e_mv: f64,
    synaptic_current_ua_per_cm2: f64,
    noise_std_ua_per_cm2: f64,
    rng: Rng,
}

impl HodgkinHuxley {
    /// Creates a standard 1952 squid axon membrane initialized at `−65.0 mV`
    /// with equilibrium gates `(m_inf, h_inf, n_inf)`.
    pub fn new() -> Self {
        let params = HhParams::squid_1952();
        let v0 = -65.0;
        let (m, h, n) = steady_state_gates(v0);
        let (i_na, i_k, i_l) = Self::ionic_currents(&params, v0, m, h, n);
        Self {
            params,
            state: HhState {
                voltage_mv: v0,
                m,
                h,
                n,
                time_ms: 0.0,
                current_ua_per_cm2: 0.0,
                i_na_ua_per_cm2: i_na,
                i_k_ua_per_cm2: i_k,
                i_l_ua_per_cm2: i_l,
                spiked: false,
                last_spike_ms: None,
                spike_count: 0,
            },
            synaptic_g_ms_per_cm2: 0.0,
            synaptic_e_mv: 0.0,
            synaptic_current_ua_per_cm2: 0.0,
            noise_std_ua_per_cm2: 0.0,
            rng: Rng::new(1),
        }
    }

    /// Creates a Hodgkin–Huxley membrane with validated custom parameters.
    pub fn try_new(params: HhParams) -> Result<Self, NeuronError> {
        params.validate()?;
        let v0 = -65.0;
        let (m, h, n) = steady_state_gates(v0);
        let (i_na, i_k, i_l) = Self::ionic_currents(&params, v0, m, h, n);
        Ok(Self {
            params,
            state: HhState {
                voltage_mv: v0,
                m,
                h,
                n,
                time_ms: 0.0,
                current_ua_per_cm2: 0.0,
                i_na_ua_per_cm2: i_na,
                i_k_ua_per_cm2: i_k,
                i_l_ua_per_cm2: i_l,
                spiked: false,
                last_spike_ms: None,
                spike_count: 0,
            },
            synaptic_g_ms_per_cm2: 0.0,
            synaptic_e_mv: 0.0,
            synaptic_current_ua_per_cm2: 0.0,
            noise_std_ua_per_cm2: 0.0,
            rng: Rng::new(1),
        })
    }

    /// Attaches seeded Gaussian noise current density (µA/cm²) via `simbiguity_core::Rng`.
    pub fn with_noise(mut self, seed: u64, std_ua_per_cm2: f64) -> Result<Self, NeuronError> {
        check_non_negative("noise_std_ua_per_cm2", std_ua_per_cm2)?;
        self.rng = Rng::new(seed);
        self.noise_std_ua_per_cm2 = std_ua_per_cm2;
        Ok(self)
    }

    /// Sets the initial voltage and resets gates to steady state at that voltage.
    pub fn with_initial_voltage(mut self, voltage_mv: f64) -> Result<Self, NeuronError> {
        check_finite("voltage_mv", voltage_mv)?;
        let (m, h, n) = steady_state_gates(voltage_mv);
        let (i_na, i_k, i_l) = Self::ionic_currents(&self.params, voltage_mv, m, h, n);
        self.state.voltage_mv = voltage_mv;
        self.state.m = m;
        self.state.h = h;
        self.state.n = n;
        self.state.i_na_ua_per_cm2 = i_na;
        self.state.i_k_ua_per_cm2 = i_k;
        self.state.i_l_ua_per_cm2 = i_l;
        Ok(self)
    }

    /// Returns the membrane parameters.
    pub fn params(&self) -> &HhParams {
        &self.params
    }

    #[inline]
    fn ionic_currents(p: &HhParams, v: f64, m: f64, h: f64, n: f64) -> (f64, f64, f64) {
        let g_na = p.g_na_ms_per_cm2 * m * m * m * h;
        let n2 = n * n;
        let g_k = p.g_k_ms_per_cm2 * n2 * n2;
        (
            g_na * (v - p.e_na_mv),
            g_k * (v - p.e_k_mv),
            p.g_l_ms_per_cm2 * (v - p.e_l_mv),
        )
    }

    /// Advances the membrane by `dt_ms` milliseconds, rejecting non-positive
    /// steps or steps above the documented stability limit.
    pub fn try_step_ms(&mut self, dt_ms: f64) -> Result<(), NeuronError> {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return Err(NeuronError::NonPositiveStep(dt_ms));
        }
        let max_dt = self.params.max_stable_dt_ms();
        if dt_ms > max_dt {
            return Err(NeuronError::UnstableStep {
                dt_ms,
                max_dt_ms: max_dt,
            });
        }
        self.step_ms_unchecked(dt_ms);
        Ok(())
    }

    /// Steps by `dt_ms` milliseconds, automatically subdividing if `dt_ms`
    /// exceeds the stability ceiling so `Simulation::step` stays stable.
    pub(crate) fn step_ms_unchecked(&mut self, dt_ms: f64) {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        let max_dt = self.params.max_stable_dt_ms();
        let substeps = if dt_ms > max_dt {
            (float::floor(dt_ms / max_dt) as usize) + 1
        } else {
            1
        };
        let sub_dt = dt_ms / (substeps as f64);
        let mut spiked_any = false;
        let mut last_spike = self.state.last_spike_ms;

        for _ in 0..substeps {
            self.substep_ms(sub_dt);
            if self.state.spiked {
                spiked_any = true;
                last_spike = self.state.last_spike_ms;
            }
        }
        self.state.spiked = spiked_any;
        self.state.last_spike_ms = last_spike;
    }

    #[inline]
    fn substep_ms(&mut self, dt_ms: f64) {
        let p = &self.params;
        let v_prev = self.state.voltage_mv;
        let phi = temperature_factor(p.temperature_c);

        // 1. Rush-Larsen exponential Euler for m, h, n at v_prev.
        let m = rush_larsen(self.state.m, alpha_m(v_prev), beta_m(v_prev), phi, dt_ms);
        let h = rush_larsen(self.state.h, alpha_h(v_prev), beta_h(v_prev), phi, dt_ms);
        let n = rush_larsen(self.state.n, alpha_n(v_prev), beta_n(v_prev), phi, dt_ms);

        // 2. Conductances and semi-implicit exponential Euler for V.
        let g_na = p.g_na_ms_per_cm2 * m * m * m * h;
        let n2 = n * n;
        let g_k = p.g_k_ms_per_cm2 * n2 * n2;
        let g_l = p.g_l_ms_per_cm2;
        let g_syn = self.synaptic_g_ms_per_cm2;

        let noise = if self.noise_std_ua_per_cm2 > 0.0 {
            self.noise_std_ua_per_cm2 * self.rng.normal() / float::sqrt(dt_ms)
        } else {
            0.0
        };
        let i_ext = self.state.current_ua_per_cm2 + self.synaptic_current_ua_per_cm2 + noise;

        let g_tot = g_na + g_k + g_l + g_syn;
        let i_eq =
            g_na * p.e_na_mv + g_k * p.e_k_mv + g_l * p.e_l_mv + g_syn * self.synaptic_e_mv + i_ext;

        let v_next = if g_tot > 1e-15 {
            let v_inf = i_eq / g_tot;
            let decay = float::exp(-(g_tot / p.c_m_uf_per_cm2) * dt_ms);
            v_inf + (v_prev - v_inf) * decay
        } else {
            v_prev + (i_ext / p.c_m_uf_per_cm2) * dt_ms
        };

        let t_next = self.state.time_ms + dt_ms;
        let crossed = v_prev < p.spike_threshold_mv && v_next >= p.spike_threshold_mv;
        if crossed {
            let frac = (p.spike_threshold_mv - v_prev) / (v_next - v_prev);
            self.state.spiked = true;
            self.state.spike_count += 1;
            self.state.last_spike_ms = Some(self.state.time_ms + frac * dt_ms);
        } else {
            self.state.spiked = false;
        }

        self.state.voltage_mv = v_next;
        self.state.m = m;
        self.state.h = h;
        self.state.n = n;
        self.state.time_ms = t_next;
        let (i_na, i_k, i_l) = Self::ionic_currents(p, v_next, m, h, n);
        self.state.i_na_ua_per_cm2 = i_na;
        self.state.i_k_ua_per_cm2 = i_k;
        self.state.i_l_ua_per_cm2 = i_l;
    }
}

impl Default for HodgkinHuxley {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulation for HodgkinHuxley {
    type State = HhState;
    type Input = HhInput;

    fn step(&mut self, dt: Seconds) {
        self.step_ms_unchecked(dt.get() * 1000.0);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            HhInput::SetCurrent(i) if i.is_finite() => self.state.current_ua_per_cm2 = i,
            HhInput::SetSynapticConductance { g_ms_per_cm2, e_mv }
                if g_ms_per_cm2.is_finite() && g_ms_per_cm2 >= 0.0 && e_mv.is_finite() =>
            {
                self.synaptic_g_ms_per_cm2 = g_ms_per_cm2;
                self.synaptic_e_mv = e_mv;
            }
            HhInput::SetSynapticCurrent(i) if i.is_finite() => {
                self.synaptic_current_ua_per_cm2 = i;
            }
            HhInput::SetTemperatureC(t) if t.is_finite() => {
                self.params.temperature_c = t;
            }
            HhInput::SetNoiseStd(s) if s.is_finite() && s >= 0.0 => {
                self.noise_std_ua_per_cm2 = s;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for HodgkinHuxley {
    type Snapshot = Self;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With standard 1952 parameters at 6.3 °C and zero injected current,
    /// the Hodgkin-Huxley membrane settles to a stable resting potential near
    /// -65.0 mV (±0.5 mV) without firing spontaneously.
    #[test]
    fn hh_rests_near_minus_65() {
        let mut hh = HodgkinHuxley::new();
        for _ in 0..4_000 {
            hh.step(Seconds(0.000_025)); // 100 ms at 0.025 ms step
        }
        assert_eq!(hh.state().spike_count, 0);
        assert!(
            float::abs(hh.state().voltage_mv - (-65.0)) <= 0.5,
            "expected rest near -65.0 mV, got {} mV",
            hh.state().voltage_mv
        );
    }

    /// A suprathreshold current pulse drives a full all-or-none action
    /// potential whose peak overshoots at least +30 mV before repolarising
    /// into an afterhyperpolarisation below rest.
    #[test]
    fn hh_spike_overshoots() {
        let mut hh = HodgkinHuxley::new();
        let mut peak_mv = f64::NEG_INFINITY;
        let mut min_after_peak = f64::INFINITY;
        let mut saw_peak = false;
        let dt_ms = 0.02;
        for step in 0..1_250 {
            let t_ms = step as f64 * dt_ms;
            let i_ext = if (2.0..3.0).contains(&t_ms) {
                15.0
            } else {
                0.0
            };
            hh.apply(HhInput::SetCurrent(i_ext));
            hh.try_step_ms(dt_ms).expect("stable step");
            let v = hh.state().voltage_mv;
            if v > peak_mv {
                peak_mv = v;
            }
            if v > 20.0 {
                saw_peak = true;
            }
            if saw_peak && v < min_after_peak {
                min_after_peak = v;
            }
        }
        assert_eq!(hh.state().spike_count, 1);
        assert!(peak_mv >= 30.0, "expected peak >= 30 mV, got {peak_mv} mV");
        assert!(
            min_after_peak < -70.0,
            "expected afterhyperpolarisation below -70 mV, got {min_after_peak} mV"
        );
    }

    /// The Q10 = 3 temperature scaling factor phi(T) = 3^((T - 6.3)/10) is
    /// exactly 1.0 at 6.3 °C and 3.0 at 16.3 °C (±1e-12).
    #[test]
    fn temperature_factor_at_16_3_c() {
        assert!(float::abs(temperature_factor(6.3) - 1.0) <= 1e-12);
        let phi_16_3 = temperature_factor(16.3);
        assert!(
            float::abs(phi_16_3 - 3.0) <= 1e-12,
            "expected phi(16.3) = 3.0, got {phi_16_3}"
        );
        // Also verify non-integer exponent (18.5 °C: 3^1.22 ≈ 3.8203).
        let phi_18_5 = temperature_factor(18.5);
        assert!(float::abs(phi_18_5 - 3.820_289) < 1e-4);
    }

    /// A second suprathreshold pulse delivered 2 ms after the first spike
    /// falls inside the absolute refractory period (Na+ inactivated, K+ open)
    /// and elicits 0 additional spikes, while a pulse 20 ms later fires normally.
    #[test]
    fn second_spike_fails_when_refractory() {
        let mut hh = HodgkinHuxley::new();
        let dt_ms = 0.02;
        let mut first_spike_t = None;
        let mut second_pulse_started = false;
        let mut second_pulse_start_t = 0.0;

        for step in 0..1_200 {
            let t_ms = step as f64 * dt_ms;
            if first_spike_t.is_none() && hh.state().spike_count == 1 {
                first_spike_t = hh.state().last_spike_ms;
                second_pulse_start_t = first_spike_t.unwrap_or(t_ms) + 2.0;
                second_pulse_started = true;
            }
            let in_first = (1.0..2.0).contains(&t_ms);
            let in_second = second_pulse_started
                && t_ms >= second_pulse_start_t
                && t_ms < second_pulse_start_t + 1.0;
            let i_ext = if in_first || in_second { 15.0 } else { 0.0 };
            hh.apply(HhInput::SetCurrent(i_ext));
            hh.try_step_ms(dt_ms).expect("stable step");
        }
        assert!(first_spike_t.is_some(), "first pulse must trigger a spike");
        let extra_spikes = hh.state().spike_count - 1;
        assert_eq!(
            extra_spikes, 0,
            "second pulse 2 ms after spike must yield 0 extra spikes, got {extra_spikes}"
        );

        // After recovery (20 ms later), another 1 ms 15 uA/cm^2 pulse fires.
        for step in 0..500 {
            let i_ext = if step < 50 { 15.0 } else { 0.0 };
            hh.apply(HhInput::SetCurrent(i_ext));
            hh.try_step_ms(dt_ms).expect("stable step");
        }
        assert_eq!(hh.state().spike_count, 2);
    }

    /// A weak subthreshold pulse depolarises the membrane transiently and dies
    /// back to rest without triggering an action potential.
    #[test]
    fn hh_subthreshold_pulse_decays_without_spiking() {
        let mut hh = HodgkinHuxley::new();
        let dt_ms = 0.02;
        let mut peak_mv = f64::NEG_INFINITY;
        for step in 0..750 {
            let t_ms = step as f64 * dt_ms;
            let i_ext = if (2.0..3.0).contains(&t_ms) { 3.0 } else { 0.0 };
            hh.apply(HhInput::SetCurrent(i_ext));
            hh.try_step_ms(dt_ms).expect("stable step");
            if hh.state().voltage_mv > peak_mv {
                peak_mv = hh.state().voltage_mv;
            }
        }
        assert_eq!(hh.state().spike_count, 0);
        assert!(peak_mv > -63.0 && peak_mv < -55.0);
        assert!(float::abs(hh.state().voltage_mv - (-65.0)) < 0.5);
    }

    /// The vtrap rate helper smoothly evaluates the removable 0/0 singularities
    /// at V = -40 mV (alpha_m = 1.0) and V = -55 mV (alpha_n = 0.1).
    #[test]
    fn hh_rate_singularities_are_continuous() {
        assert!(float::abs(alpha_m(-40.0) - 1.0) < 1e-12);
        assert!(float::abs(alpha_m(-40.0 + 1e-7) - 1.0) < 1e-7);
        assert!(float::abs(alpha_n(-55.0) - 0.1) < 1e-12);
        assert!(float::abs(alpha_n(-55.0 - 1e-7) - 0.1) < 1e-8);
    }

    /// Rejects non-positive capacitance, non-positive steps, and steps above
    /// the documented stability limit.
    #[test]
    fn hh_rejects_invalid_params_and_unstable_steps() {
        let bad = HhParams {
            c_m_uf_per_cm2: 0.0,
            ..HhParams::squid_1952()
        };
        assert!(matches!(
            HodgkinHuxley::try_new(bad),
            Err(NeuronError::NonPositiveParameter {
                name: "c_m_uf_per_cm2",
                ..
            })
        ));
        let mut hh = HodgkinHuxley::new();
        assert!(matches!(
            hh.try_step_ms(0.0),
            Err(NeuronError::NonPositiveStep(_))
        ));
        assert!(matches!(
            hh.try_step_ms(1.0),
            Err(NeuronError::UnstableStep { .. })
        ));
    }

    /// Conductance scaling, temperature dt ceiling, and custom initial voltage configure HH cleanly.
    #[test]
    fn hh_conductance_scale_dt_limit_and_initial_voltage() {
        let scaled = HhParams::squid_1952()
            .at_temperature(16.3)
            .with_conductance_scale(2.0);
        assert!(float::abs(scaled.g_na_ms_per_cm2 - 240.0) < 1e-12);
        assert!(float::abs(scaled.max_stable_dt_ms() - (0.05 / 3.0)) < 1e-12);
        let hh = HodgkinHuxley::try_new(scaled)
            .expect("valid")
            .with_initial_voltage(-55.0)
            .expect("finite");
        assert!(float::abs(hh.state().voltage_mv - (-55.0)) < 1e-12);
    }
}
