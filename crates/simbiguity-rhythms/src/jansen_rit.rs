//! Jansen & Rit (1995) six-variable cortical column model of the EEG alpha
//! rhythm (~10 Hz).
//!
//! Three interacting neural subpopulations — pyramidal cells (`y₀`), excitatory
//! interneurons (`y₁`), and inhibitory interneurons (`y₂`) — communicate
//! through second-order synaptic impulse responses (`y₃ = ẏ₀`, `y₄ = ẏ₁`,
//! `y₅ = ẏ₂`) and the firing-rate sigmoid `S(v) = 2 e₀ / (1 + exp(r (v₀ − v)))`.
//!
//! The summed pyramidal postsynaptic potential `v_eeg = y₁ − y₂` (in
//! millivolts) models an EEG recording over a cortical column. With the classic
//! 1995 parameters (`C = 135`, mean exogenous input `p ≈ 220 s⁻¹`), the column
//! spontaneously oscillates near 10 Hz (Berger's alpha rhythm); raising `p`
//! past ~320 s⁻¹ drives it out of alpha (alpha blocking on eyes open).
//!
//! Reference: Jansen & Rit (1995), *Electroencephalogram and visual evoked
//! potential generation in a mathematical model of coupled cortical columns*,
//! Biological Cybernetics 73(4):357–366.

use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_signals::{
    baseline_correct, default_welch_segment_len, peak_frequency_in_band, welch_psd, Psd,
    SignalError,
};

use crate::error::{check_finite, check_non_negative, check_positive, RhythmsError};

/// Maximum internal RK4 substep (seconds) keeping `a · dt ≤ 0.2`.
const MAX_SUBSTEP: f64 = 0.002;

/// Parameters for a [`JansenRit`] cortical column (SI units: seconds and mV).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JansenRitParams {
    /// Average excitatory synaptic gain `A` in millivolts (`3.25 mV`).
    pub a_gain: f64,
    /// Average inhibitory synaptic gain `B` in millivolts (`22.0 mV`).
    pub b_gain: f64,
    /// Excitatory dendritic rate constant `a` in `s⁻¹` (`100.0 s⁻¹`).
    pub a_rate: f64,
    /// Inhibitory dendritic rate constant `b` in `s⁻¹` (`50.0 s⁻¹`).
    pub b_rate: f64,
    /// Pyramidal-to-excitatory connectivity `C₁ = C` (`135.0`).
    pub c1: f64,
    /// Excitatory-to-pyramidal connectivity `C₂ = 0.8 C` (`108.0`).
    pub c2: f64,
    /// Pyramidal-to-inhibitory connectivity `C₃ = 0.25 C` (`33.75`).
    pub c3: f64,
    /// Inhibitory-to-pyramidal connectivity `C₄ = 0.25 C` (`33.75`).
    pub c4: f64,
    /// Half-activation membrane potential `v₀` in millivolts (`6.0 mV`).
    pub v0: f64,
    /// Half of the maximum firing rate `e₀` in `s⁻¹` (`2.5 s⁻¹`).
    pub e0: f64,
    /// Sigmoid steepness `r` in `mV⁻¹` (`0.56 mV⁻¹`).
    pub r: f64,
    /// Mean exogenous afferent firing rate `p` in `s⁻¹` (`220.0 s⁻¹` for alpha).
    pub input_mean: f64,
    /// White-noise intensity on exogenous input `σ_p ≥ 0` in `s⁻¹ · √s`.
    pub input_noise: f64,
}

impl JansenRitParams {
    /// Standard Jansen & Rit (1995, Table 1) alpha-rhythm parameters.
    pub fn alpha_1995() -> Self {
        let c = 135.0;
        Self {
            a_gain: 3.25,
            b_gain: 22.0,
            a_rate: 100.0,
            b_rate: 50.0,
            c1: c,
            c2: 0.8 * c,
            c3: 0.25 * c,
            c4: 0.25 * c,
            v0: 6.0,
            e0: 2.5,
            r: 0.56,
            input_mean: 220.0,
            input_noise: 1.5,
        }
    }

    /// Validates that every parameter is finite and within its physical domain.
    pub fn validate(&self) -> Result<(), RhythmsError> {
        check_positive("a_gain", self.a_gain)?;
        check_positive("b_gain", self.b_gain)?;
        check_positive("a_rate", self.a_rate)?;
        check_positive("b_rate", self.b_rate)?;
        check_non_negative("c1", self.c1)?;
        check_non_negative("c2", self.c2)?;
        check_non_negative("c3", self.c3)?;
        check_non_negative("c4", self.c4)?;
        check_finite("v0", self.v0)?;
        check_positive("e0", self.e0)?;
        check_positive("r", self.r)?;
        check_finite("input_mean", self.input_mean)?;
        check_non_negative("input_noise", self.input_noise)?;
        Ok(())
    }
}

impl Default for JansenRitParams {
    fn default() -> Self {
        Self::alpha_1995()
    }
}

/// Evaluates the Jansen–Rit firing-rate sigmoid `S(v) = 2 e₀ / (1 + exp(r (v₀ − v)))`.
#[inline]
pub fn jansen_rit_sigmoid(v: f64, e0: f64, v0: f64, r: f64) -> f64 {
    let exponent = (r * (v0 - v)).clamp(-60.0, 60.0);
    (2.0 * e0) / (1.0 + float::exp(exponent))
}

/// Observable state of a [`JansenRit`] cortical column.
#[derive(Debug, Clone, PartialEq)]
pub struct JansenRitState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// Six-variable state `[y₀, y₁, y₂, y₃, y₄, y₅]` (`y₀..y₂` in mV, `y₃..y₅` in mV/s).
    pub y: [f64; 6],
    /// Active cortical column parameters.
    pub params: JansenRitParams,
}

impl JansenRitState {
    /// Pyramidal-cell EEG-like output voltage `y₁ − y₂` in millivolts.
    #[inline]
    pub fn eeg_mv(&self) -> f64 {
        self.y[1] - self.y[2]
    }
}

/// Control inputs applied to a [`JansenRit`] simulation between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JansenRitInput {
    /// Sets the mean exogenous input rate `p` in `s⁻¹`.
    SetInputMean(f64),
    /// Sets the exogenous input noise intensity `σ_p ≥ 0` in `s⁻¹ · √s`.
    SetInputNoise(f64),
}

/// Jansen & Rit (1995) cortical column integrated by RK4 with Euler–Maruyama
/// stochastic exogenous input from a seeded [`Rng`].
#[derive(Debug, Clone, PartialEq)]
pub struct JansenRit {
    state: JansenRitState,
    rng: Rng,
}

impl JansenRit {
    /// Creates a cortical column with the given parameters and RNG seed.
    pub fn new(params: JansenRitParams, seed: u64) -> Result<Self, RhythmsError> {
        params.validate()?;
        Ok(Self {
            state: JansenRitState {
                time: 0.0,
                y: [0.0; 6],
                params,
            },
            rng: Rng::new(seed),
        })
    }

    /// Creates a cortical column with standard 1995 alpha-rhythm parameters.
    pub fn alpha(seed: u64) -> Self {
        Self {
            state: JansenRitState {
                time: 0.0,
                y: [0.0; 6],
                params: JansenRitParams::alpha_1995(),
            },
            rng: Rng::new(seed),
        }
    }

    /// Current pyramidal EEG output `y₁ − y₂` in millivolts.
    #[inline]
    pub fn eeg_mv(&self) -> f64 {
        self.state.eeg_mv()
    }

    /// Advances the column by a validated positive step `dt` (seconds).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), RhythmsError> {
        let h = dt.get();
        if !h.is_finite() || h <= 0.0 {
            return Err(RhythmsError::NonPositiveStep(h));
        }
        self.step_unchecked(h);
        Ok(())
    }

    fn rhs(&self, y: &[f64; 6]) -> [f64; 6] {
        let p = &self.state.params;
        let aa = p.a_gain * p.a_rate;
        let bb = p.b_gain * p.b_rate;
        let a2 = p.a_rate * p.a_rate;
        let b2 = p.b_rate * p.b_rate;

        let s_pyr = jansen_rit_sigmoid(y[1] - y[2], p.e0, p.v0, p.r);
        let s_exc = jansen_rit_sigmoid(p.c1 * y[0], p.e0, p.v0, p.r);
        let s_inh = jansen_rit_sigmoid(p.c3 * y[0], p.e0, p.v0, p.r);

        [
            y[3],
            y[4],
            y[5],
            aa * s_pyr - 2.0 * p.a_rate * y[3] - a2 * y[0],
            aa * (p.input_mean + p.c2 * s_exc) - 2.0 * p.a_rate * y[4] - a2 * y[1],
            bb * (p.c4 * s_inh) - 2.0 * p.b_rate * y[5] - b2 * y[2],
        ]
    }

    fn substep(&mut self, h: f64) {
        let y0 = self.state.y;
        let k1 = self.rhs(&y0);

        let mut y_tmp = [0.0; 6];
        for i in 0..6 {
            y_tmp[i] = y0[i] + 0.5 * h * k1[i];
        }
        let k2 = self.rhs(&y_tmp);

        for i in 0..6 {
            y_tmp[i] = y0[i] + 0.5 * h * k2[i];
        }
        let k3 = self.rhs(&y_tmp);

        for i in 0..6 {
            y_tmp[i] = y0[i] + h * k3[i];
        }
        let k4 = self.rhs(&y_tmp);

        let h6 = h / 6.0;
        let mut next = [0.0; 6];
        for i in 0..6 {
            next[i] = y0[i] + h6 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
        }

        if self.state.params.input_noise > 0.0 {
            let p = &self.state.params;
            let scale = p.a_gain * p.a_rate * p.input_noise * float::sqrt(h);
            next[4] += scale * self.rng.normal();
        }

        self.state.y = next;
        self.state.time += h;
    }

    fn step_unchecked(&mut self, h: f64) {
        let n = if h > MAX_SUBSTEP {
            float::floor(h / MAX_SUBSTEP) as usize + 1
        } else {
            1
        };
        let sub_h = h / (n as f64);
        for _ in 0..n {
            self.substep(sub_h);
        }
    }
}

impl Simulation for JansenRit {
    type State = JansenRitState;
    type Input = JansenRitInput;

    fn step(&mut self, dt: Seconds) {
        let h = dt.get();
        if h.is_finite() && h > 0.0 {
            self.step_unchecked(h);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            JansenRitInput::SetInputMean(mean) if mean.is_finite() => {
                self.state.params.input_mean = mean;
            }
            JansenRitInput::SetInputNoise(sigma) if sigma.is_finite() && sigma >= 0.0 => {
                self.state.params.input_noise = sigma;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for JansenRit {
    type Snapshot = JansenRit;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

fn map_signal_error(err: SignalError, sample_rate_hz: f64) -> RhythmsError {
    match err {
        SignalError::EmptySignal | SignalError::InvalidWindowSize(_) => RhythmsError::EmptyNetwork,
        SignalError::InvalidSampleRate(_) => RhythmsError::InvalidParameter {
            name: "sample_rate_hz",
            value: sample_rate_hz,
        },
        _ => RhythmsError::InvalidParameter {
            name: "samples",
            value: f64::NAN,
        },
    }
}

fn compute_welch_psd(samples: &[f64], sample_rate_hz: f64) -> Result<Psd, RhythmsError> {
    if samples.len() < 4 {
        return Err(RhythmsError::EmptyNetwork);
    }
    check_positive("sample_rate_hz", sample_rate_hz)?;
    let centered = baseline_correct(samples, samples.len())
        .map_err(|e| map_signal_error(e, sample_rate_hz))?;
    let segment_len = default_welch_segment_len(centered.len());
    welch_psd(&centered, sample_rate_hz, segment_len)
        .map_err(|e| map_signal_error(e, sample_rate_hz))
}

/// Computes the one-sided Welch power spectral density `(freq_hz, power)` of a
/// real time series by delegating to [`simbiguity_signals::welch_psd`] after
/// removing the DC mean with [`simbiguity_signals::baseline_correct`].
pub fn power_spectrum(
    samples: &[f64],
    sample_rate_hz: f64,
) -> Result<Vec<(f64, f64)>, RhythmsError> {
    let psd = compute_welch_psd(samples, sample_rate_hz)?;
    Ok(psd.frequencies_hz.into_iter().zip(psd.power).collect())
}

/// Returns the non-DC peak frequency (Hz) of `samples` sampled at
/// `sample_rate_hz`, delegating to [`simbiguity_signals::welch_psd`] and
/// [`simbiguity_signals::peak_frequency_in_band`].
pub fn peak_frequency_hz(samples: &[f64], sample_rate_hz: f64) -> Result<f64, RhythmsError> {
    let psd = compute_welch_psd(samples, sample_rate_hz)?;
    let low_hz = psd.frequencies_hz.get(1).copied().unwrap_or(psd.df_hz);
    let high_hz = psd
        .frequencies_hz
        .last()
        .copied()
        .unwrap_or(sample_rate_hz * 0.5);
    let peak = peak_frequency_in_band(&psd, low_hz, high_hz)
        .map_err(|e| map_signal_error(e, sample_rate_hz))?;
    Ok(peak.map_or(0.0, |(freq_hz, _)| freq_hz))
}

#[cfg(test)]
mod tests {
    use core::f64::consts::TAU;

    use super::*;

    /// The Jansen-Rit column validates parameters, advances deterministically
    /// with RK4 substepping, restores snapshots exactly, and recovers a 10 Hz
    /// sine peak in its power spectrum.
    #[test]
    fn params_validation_substepping_snapshot_and_spectrum() {
        // Half-activation potential v0 = 6.0 mV yields exactly e0 = 2.5 s^-1.
        assert!((jansen_rit_sigmoid(6.0, 2.5, 6.0, 0.56) - 2.5).abs() < 1e-12);

        let bad = JansenRitParams {
            a_gain: 0.0,
            ..Default::default()
        };
        assert!(bad.validate().is_err());

        let mut col = JansenRit::alpha(3);
        assert!(col.try_step(Seconds(-0.001)).is_err());
        let snap = col.snapshot();
        col.apply(JansenRitInput::SetInputMean(220.0));
        col.apply(JansenRitInput::SetInputNoise(0.5));
        col.apply(JansenRitInput::SetInputNoise(-1.0));
        col.try_step(Seconds(0.01)).unwrap();
        assert!(col.state().time > 0.0);
        col.restore(&snap);
        assert_eq!(col.state().time, 0.0);

        assert!(power_spectrum(&[1.0, 2.0], 100.0).is_err());
        assert!(power_spectrum(&[1.0, 2.0, 3.0, 4.0], 0.0).is_err());

        // Pure 10 Hz sine sampled at 256 Hz over 256 samples has exact peak at 10.0 Hz.
        let fs = 256.0;
        let samples: Vec<f64> = (0..256)
            .map(|i| 4.0 + 2.0 * float::sin(TAU * 10.0 * (i as f64) / fs))
            .collect();
        let peak = peak_frequency_hz(&samples, fs).unwrap();
        assert!((peak - 10.0).abs() < 1e-9, "got {peak}");
    }

    /// Signal error mapping translates empty or undersized windows, bad sample rates, and non-finite samples to the matching rhythms errors.
    #[test]
    fn signal_error_mapping_covers_all_variants() {
        assert_eq!(
            map_signal_error(SignalError::EmptySignal, 250.0),
            RhythmsError::EmptyNetwork
        );
        assert_eq!(
            map_signal_error(SignalError::InvalidWindowSize(3), 250.0),
            RhythmsError::EmptyNetwork
        );
        assert_eq!(
            map_signal_error(SignalError::InvalidSampleRate(-10.0), -10.0),
            RhythmsError::InvalidParameter {
                name: "sample_rate_hz",
                value: -10.0,
            }
        );
        assert!(matches!(
            map_signal_error(SignalError::InvalidParameter("non-finite"), 250.0),
            RhythmsError::InvalidParameter {
                name: "samples",
                value,
            } if value.is_nan()
        ));
    }

    /// The rhythms Welch PSD and peak-frequency wrappers match simbiguity-signals directly and reject empty or invalid inputs.
    #[test]
    fn welch_wrappers_match_signals_and_reject_invalid_inputs() {
        assert_eq!(power_spectrum(&[], 250.0), Err(RhythmsError::EmptyNetwork));
        assert_eq!(
            peak_frequency_hz(&[1.0, 2.0, 3.0], 250.0),
            Err(RhythmsError::EmptyNetwork)
        );
        assert!(matches!(
            power_spectrum(&[1.0, 2.0, 3.0, 4.0], -5.0),
            Err(RhythmsError::InvalidParameter {
                name: "sample_rate_hz",
                ..
            })
        ));
        assert!(matches!(
            power_spectrum(&[1.0, f64::NAN, 3.0, 4.0], 250.0),
            Err(RhythmsError::InvalidParameter {
                name: "samples",
                ..
            })
        ));
        assert!(matches!(
            peak_frequency_hz(&[1.0, f64::INFINITY, 3.0, 4.0], 250.0),
            Err(RhythmsError::InvalidParameter {
                name: "samples",
                ..
            })
        ));

        // 1024-sample multi-segment Welch PSD matches direct simbiguity_signals::welch_psd bit-for-bit.
        let fs = 256.0;
        let samples: Vec<f64> = (0..1024)
            .map(|i| 12.5 + 3.0 * float::sin(TAU * 10.0 * (i as f64) / fs))
            .collect();
        let wrapped = power_spectrum(&samples, fs).expect("valid wrapped PSD");
        let direct_centered = baseline_correct(&samples, samples.len()).unwrap();
        let direct = welch_psd(
            &direct_centered,
            fs,
            default_welch_segment_len(samples.len()),
        )
        .unwrap();
        assert_eq!(wrapped.len(), direct.frequencies_hz.len());
        for ((f_w, p_w), (&f_d, &p_d)) in wrapped
            .iter()
            .zip(direct.frequencies_hz.iter().zip(direct.power.iter()))
        {
            assert_eq!(*f_w, f_d);
            assert_eq!(*p_w, p_d);
        }
        assert!((peak_frequency_hz(&samples, fs).unwrap() - 10.0).abs() < 1e-9);
    }
}
