//! Spatial pulse-coupled firefly oscillators (Mirollo–Strogatz 1990) with
//! frequency adaptation (Ermentrout 1991).
//!
//! Each firefly is an integrate-and-fire oscillator with phase `φ ∈ [0, 1)`
//! mapped through the strictly concave Mirollo–Strogatz state function
//! `x = f_b(φ) = (1 / b) ln(1 + (e^b − 1) φ)`. When a visible neighbour (or
//! external torch/LED) flashes, the receiver's state jumps by `ε` and pulls
//! forward via the exact affine map `φ' = e^{b Δx} φ + (e^{b Δx} − 1) / (e^b − 1)`,
//! absorbing into the flashing cluster whenever `φ' ≥ 1`.
//!
//! Optional Ermentrout (1991) frequency adaptation adjusts each firefly's
//! intrinsic firing rate `f_i` within `[min_frequency_ratio, max_frequency_ratio]`
//! of its natural rate so a firefly (*Pteroptyx malaccae*) can entrain to an
//! external flashing torch with near-zero phase lag.
//!
//! References:
//! - Mirollo & Strogatz (1990), *Synchronization of Pulse-Coupled Biological
//!   Oscillators*, SIAM J. Appl. Math. 50(6):1645–1662.
//! - Ermentrout (1991), *An adaptive model for synchrony in the firefly
//!   Pteroptyx malaccae*, J. Math. Biol. 29:571–585.

mod sim_impl;
mod spatial;
mod types;

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds};
use simbiguity_math::{float, Vec3};

use crate::error::{check_finite, check_non_negative, check_positive, RhythmsError};
use crate::kuramoto::OrderParameter;

use spatial::SpatialIndex;
use types::{adapt_frequency, clamp_f64, ms_affine, wrap_unit};

pub use types::{
    inverse_state_function, state_function, FireflyParams, LedSource, LineOccluder, SwarmInput,
    SwarmState,
};

/// Newtype identifier for an external LED/torch in a [`Swarm`], returned by
/// [`Swarm::add_led`] and [`Swarm::add_led_at`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LedId(pub usize);

impl LedId {
    /// The zero-based index into [`Swarm::leds`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Newtype identifier for a line-of-sight [`LineOccluder`] in a [`Swarm`],
/// returned by [`Swarm::add_occluder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OccluderId(pub usize);

impl OccluderId {
    /// The zero-based index into the swarm's occluder list.
    pub const fn index(self) -> usize {
        self.0
    }
}

pub(crate) const MAX_CASCADE_WAVES: usize = 8;
pub(crate) const FLASH_EPSILON: f64 = 1e-6;

/// A deterministic swarm of Mirollo–Strogatz pulse-coupled fireflies with
/// spatial visibility, line-of-sight occluders, and Ermentrout frequency
/// adaptation.
#[derive(Debug, PartialEq)]
pub struct Swarm {
    pub(crate) state: SwarmState,
    pub(crate) rng: Rng,
    pub(crate) refractory: Vec<f64>,
    pub(crate) spatial: SpatialIndex,
    pub(crate) exp_b_minus_1: f64,
    // Reusable per-step scratch buffers (zero heap allocations during `step`).
    pub(crate) fired_flag: Vec<bool>,
    pub(crate) all_fired: Vec<usize>,
    pub(crate) wave_firers: Vec<usize>,
    pub(crate) next_wave: Vec<usize>,
    pub(crate) pending_pulses: Vec<u32>,
    pub(crate) touched: Vec<usize>,
    pub(crate) trigger_phase: Vec<f64>,
}

impl Swarm {
    /// Builds a firefly swarm at `positions` with seeded random initial phases
    /// in `[0, 1)` and validated [`FireflyParams`].
    pub fn new(
        positions: Vec<Vec3>,
        params: FireflyParams,
        seed: u64,
    ) -> Result<Self, RhythmsError> {
        let mut rng = Rng::new(seed);
        let n = positions.len();
        let mut phases = Vec::with_capacity(n);
        for _ in 0..n {
            phases.push(rng.next_f64());
        }
        Self::from_parts(positions, phases, params, rng)
    }

    /// Builds a firefly swarm from explicit initial normalized phases in `[0, 1)`.
    pub fn with_phases(
        positions: Vec<Vec3>,
        phases: Vec<f64>,
        params: FireflyParams,
        seed: u64,
    ) -> Result<Self, RhythmsError> {
        Self::from_parts(positions, phases, params, Rng::new(seed))
    }

    fn from_parts(
        positions: Vec<Vec3>,
        mut phases: Vec<f64>,
        params: FireflyParams,
        mut rng: Rng,
    ) -> Result<Self, RhythmsError> {
        let n = positions.len();
        if n == 0 {
            return Err(RhythmsError::EmptyNetwork);
        }
        if phases.len() != n {
            return Err(RhythmsError::MatrixDimensionMismatch {
                expected: n,
                got: phases.len(),
            });
        }
        params.validate()?;
        for &p in &positions {
            if !p.is_finite() {
                return Err(RhythmsError::InvalidParameter {
                    name: "position",
                    value: f64::NAN,
                });
            }
        }
        for phi in &mut phases {
            check_finite("phase", *phi)?;
            *phi = wrap_unit(*phi);
        }

        let base_freq = 1.0 / params.natural_period_s;
        let mut natural_frequencies = Vec::with_capacity(n);
        for _ in 0..n {
            if params.period_spread > 0.0 {
                let factor = clamp_f64(1.0 + params.period_spread * rng.normal(), 0.5, 2.0);
                natural_frequencies.push(base_freq / factor);
            } else {
                natural_frequencies.push(base_freq);
            }
        }
        let frequencies = natural_frequencies.clone();
        let spatial = SpatialIndex::build(&positions, params.visibility_radius);
        let exp_b_minus_1 = float::exp(params.concavity) - 1.0;
        Ok(Self {
            state: SwarmState {
                time: 0.0,
                positions,
                phases,
                frequencies,
                natural_frequencies,
                flashes: vec![0.0; n],
                params,
                leds: Vec::new(),
                occluders: Vec::new(),
            },
            rng,
            refractory: vec![0.0; n],
            spatial,
            exp_b_minus_1,
            fired_flag: vec![false; n],
            all_fired: Vec::with_capacity(n),
            wave_firers: Vec::with_capacity(n),
            next_wave: Vec::with_capacity(n),
            pending_pulses: vec![0u32; n],
            touched: Vec::with_capacity(n),
            trigger_phase: vec![0.0; n],
        })
    }

    /// Number of fireflies in the swarm.
    pub fn len(&self) -> usize {
        self.state.positions.len()
    }

    /// Always `false` for a constructed swarm.
    pub fn is_empty(&self) -> bool {
        self.state.positions.is_empty()
    }

    /// Current emissive flash intensities in `[0, 1]`, one per firefly.
    pub fn flashes(&self) -> &[f64] {
        &self.state.flashes
    }

    /// Current normalized phases `φᵢ ∈ [0, 1)`, one per firefly.
    pub fn phases(&self) -> &[f64] {
        &self.state.phases
    }

    /// Current adaptive frequencies in Hz, one per firefly.
    pub fn frequencies(&self) -> &[f64] {
        &self.state.frequencies
    }

    /// World positions in metres, one per firefly.
    pub fn positions(&self) -> &[Vec3] {
        &self.state.positions
    }

    /// External periodic LED/torch sources driving this swarm.
    pub fn leds(&self) -> &[LedSource] {
        &self.state.leds
    }

    /// Adds a globally visible periodic flashing LED/torch with `period`
    /// seconds and returns its [`LedId`].
    pub fn add_led(&mut self, period: f64) -> Result<LedId, RhythmsError> {
        check_positive("period", period)?;
        let strength = self.state.params.epsilon.max(0.08);
        let id = LedId(self.state.leds.len());
        self.state.leds.push(LedSource {
            position: None,
            period_s: period,
            phase: 0.0,
            strength,
            flash_intensity: 0.0,
            enabled: true,
        });
        Ok(id)
    }

    /// Adds a positioned periodic flashing LED/torch obeying visibility radius
    /// and line-of-sight occluders, returning its [`LedId`].
    pub fn add_led_at(
        &mut self,
        position: Vec3,
        period: f64,
        strength: f64,
    ) -> Result<LedId, RhythmsError> {
        if !position.is_finite() {
            return Err(RhythmsError::InvalidParameter {
                name: "led_position",
                value: f64::NAN,
            });
        }
        check_positive("period", period)?;
        check_non_negative("strength", strength)?;
        let id = LedId(self.state.leds.len());
        self.state.leds.push(LedSource {
            position: Some(position),
            period_s: period,
            phase: 0.0,
            strength,
            flash_intensity: 0.0,
            enabled: true,
        });
        Ok(id)
    }

    /// Removes all LED/torch sources.
    pub fn clear_leds(&mut self) {
        self.state.leds.clear();
    }

    /// Fires a one-shot external torch pulse into the swarm immediately,
    /// respecting visibility radius, stored occluders, and Ermentrout
    /// frequency adaptation.
    pub fn flash_torch(&mut self, position: Option<Vec3>, strength: f64) {
        if !strength.is_finite() || strength < 0.0 || position.is_some_and(|p| !p.is_finite()) {
            return;
        }
        let params = self.state.params;
        let exp_b_minus_1 = self.exp_b_minus_1;
        let (alpha, beta) = ms_affine(strength, params.concavity, exp_b_minus_1);
        let r2 = params.visibility_radius * params.visibility_radius;
        let has_box = !self.state.occluders.is_empty();
        for i in 0..self.state.phases.len() {
            if let Some(lp) = position {
                let pos_i = self.state.positions[i];
                if params.visibility_radius.is_finite() && (pos_i - lp).length_squared() > r2 {
                    continue;
                }
                if has_box && self.state.occluders.iter().any(|o| o.blocks(lp, pos_i)) {
                    continue;
                }
            }
            let pre_phi = self.state.phases[i];
            if params.adaptation_rate > 0.0 {
                adapt_frequency(
                    &mut self.state.frequencies[i],
                    self.state.natural_frequencies[i],
                    pre_phi,
                    1.0,
                    params,
                );
            }
            if self.refractory[i] <= 0.0 && strength > 0.0 {
                let jumped = alpha * pre_phi + beta;
                if jumped >= 1.0 {
                    self.state.phases[i] = 0.0;
                    self.state.flashes[i] = 1.0;
                    self.refractory[i] = params.refractory_s;
                } else {
                    self.state.phases[i] = jumped;
                }
            }
        }
    }

    /// Adds a line-of-sight box occluder and returns its [`OccluderId`].
    pub fn add_occluder(&mut self, occluder: LineOccluder) -> OccluderId {
        let id = OccluderId(self.state.occluders.len());
        self.state.occluders.push(occluder);
        id
    }

    /// Removes all line-of-sight occluders.
    pub fn clear_occluders(&mut self) {
        self.state.occluders.clear();
    }

    /// Global Kuramoto [`OrderParameter`] computed over `2π · φᵢ` without
    /// allocating an intermediate radian buffer (bit-identical to
    /// [`OrderParameter::from_phases`]).
    pub fn order(&self) -> OrderParameter {
        let phases = &self.state.phases;
        if phases.is_empty() {
            return OrderParameter::default();
        }
        let mut sum_cos = 0.0;
        let mut sum_sin = 0.0;
        for &phi in phases {
            let (s, c) = float::sin_cos(phi * TAU);
            sum_sin += s;
            sum_cos += c;
        }
        let inv_n = 1.0 / (phases.len() as f64);
        let re = sum_cos * inv_n;
        let im = sum_sin * inv_n;
        OrderParameter {
            r: float::sqrt(re * re + im * im),
            psi: float::atan2(im, re),
        }
    }

    /// Mean adaptive firing frequency across the swarm in Hz.
    pub fn mean_frequency_hz(&self) -> f64 {
        let sum: f64 = self.state.frequencies.iter().copied().sum();
        sum / (self.state.frequencies.len() as f64)
    }

    /// Advances the swarm by validated positive step `dt` (seconds).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), RhythmsError> {
        let h = dt.get();
        if !h.is_finite() || h <= 0.0 {
            return Err(RhythmsError::NonPositiveStep(h));
        }
        self.step_core(h, false, |_, _| false);
        Ok(())
    }

    /// Advances the swarm by `dt` seconds using an external line-of-sight
    /// occlusion closure `occluded(from, to) -> bool` (in addition to any stored
    /// [`LineOccluder`]s).
    pub fn step_with_occluder<F>(&mut self, dt: Seconds, occluded: F) -> Result<(), RhythmsError>
    where
        F: FnMut(Vec3, Vec3) -> bool,
    {
        let h = dt.get();
        if !h.is_finite() || h <= 0.0 {
            return Err(RhythmsError::NonPositiveStep(h));
        }
        self.step_core(h, true, occluded);
        Ok(())
    }

    fn step_core<F>(&mut self, h: f64, has_custom_occluder: bool, mut custom_occluded: F)
    where
        F: FnMut(Vec3, Vec3) -> bool,
    {
        let n = self.state.phases.len();
        let params = self.state.params;
        let decay = float::exp(-h / params.flash_decay_s);
        let exp_b_minus_1 = self.exp_b_minus_1;

        self.all_fired.clear();
        self.wave_firers.clear();

        // 1. Decay visual flashes and advance firefly phases naturally.
        let flashes = &mut self.state.flashes;
        let phases = &mut self.state.phases;
        let freqs = &self.state.frequencies;
        let refractory = &mut self.refractory;
        for i in 0..n {
            if flashes[i] > 0.0 {
                let f = flashes[i] * decay;
                flashes[i] = if f < FLASH_EPSILON { 0.0 } else { f };
            }
            if refractory[i] > 0.0 {
                let r = refractory[i] - h;
                refractory[i] = if r > 0.0 { r } else { 0.0 };
            }

            let next_phi = phases[i] + freqs[i] * h;
            if next_phi >= 1.0 {
                phases[i] = if next_phi < 2.0 {
                    next_phi - 1.0
                } else {
                    wrap_unit(next_phi)
                };
                flashes[i] = 1.0;
                refractory[i] = params.refractory_s;
                self.fired_flag[i] = true;
                self.all_fired.push(i);
                self.wave_firers.push(i);
            } else {
                phases[i] = next_phi;
            }
        }

        // 2. Advance LEDs and deliver external torch pulses.
        self.step_leds(
            h,
            decay,
            exp_b_minus_1,
            has_custom_occluder,
            &mut custom_occluded,
        );

        // 3. Propagate Mirollo–Strogatz firefly pulses (with cascade absorption).
        if params.epsilon > 0.0 && !self.wave_firers.is_empty() {
            let use_fast_all_to_all =
                self.spatial.all_to_all && self.state.occluders.is_empty() && !has_custom_occluder;
            if use_fast_all_to_all {
                self.propagate_all_to_all(exp_b_minus_1);
            } else {
                self.propagate_spatial(exp_b_minus_1, has_custom_occluder, &mut custom_occluded);
            }
        }

        for &idx in &self.all_fired {
            self.fired_flag[idx] = false;
        }
        self.state.time += h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::{Simulation, Snapshot};

    /// Mirollo–Strogatz state function is strictly concave, boundary-exact,
    /// and inverted to machine precision by `inverse_state_function`.
    #[test]
    fn state_function_is_concave_and_invertible() {
        for &b in &[0.0, 0.5, 3.0, 6.0] {
            assert!((state_function(0.0, b) - 0.0).abs() < 1e-12);
            assert!((state_function(1.0, b) - 1.0).abs() < 1e-12);
            for i in 0..=10 {
                let phi = i as f64 / 10.0;
                let x = state_function(phi, b);
                let back = inverse_state_function(x, b);
                assert!(
                    (back - phi).abs() < 1e-12,
                    "b={b}, phi={phi}, x={x}, back={back}"
                );
            }
            if b > 0.0 {
                // Strictly concave: f(0.5) > 0.5
                assert!(state_function(0.5, b) > 0.5);
            }
        }
    }

    /// Parameter and constructor validation rejects empty swarms, mismatched
    /// lengths, non-finite positions, and out-of-domain parameters.
    #[test]
    fn params_and_swarm_constructors_validate_inputs() {
        assert!(Swarm::new(Vec::new(), FireflyParams::default(), 1).is_err());
        assert!(Swarm::with_phases(
            vec![Vec3::ZERO],
            vec![0.1, 0.2],
            FireflyParams::default(),
            1
        )
        .is_err());
        assert!(Swarm::new(
            vec![Vec3::new(f64::NAN, 0.0, 0.0)],
            FireflyParams::default(),
            1
        )
        .is_err());

        let mut bad = FireflyParams::mirollo_strogatz(0.05);
        bad.natural_period_s = 0.0;
        assert!(bad.validate().is_err());
        let mut bad_r = FireflyParams::ermentrout(0.05, 0.1);
        bad_r.visibility_radius = -1.0;
        assert!(bad_r.validate().is_err());
        let bad_ratio = FireflyParams {
            min_frequency_ratio: 1.2,
            ..FireflyParams::default()
        };
        assert!(bad_ratio.validate().is_err());
        let bad_max = FireflyParams {
            max_frequency_ratio: 0.8,
            ..FireflyParams::default()
        };
        assert!(bad_max.validate().is_err());

        let mut ok = Swarm::new(
            vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)],
            FireflyParams::default(),
            7,
        )
        .unwrap();
        assert_eq!(ok.len(), 2);
        assert!(!ok.is_empty());
        assert_eq!(ok.positions().len(), 2);
        assert_eq!(ok.phases().len(), 2);
        assert_eq!(ok.frequencies().len(), 2);
        assert!(ok.try_step(Seconds(0.0)).is_err());
        assert!(ok.step_with_occluder(Seconds(-0.1), |_, _| false).is_err());
    }

    /// Box and closure line-of-sight occluders isolate two halves of a meadow
    /// so fireflies across a stone wall cannot pull each other into unison.
    #[test]
    fn occluder_blocks_line_of_sight_and_isolates_halves() {
        let wall =
            LineOccluder::new(Vec3::new(-0.5, -1.0, -10.0), Vec3::new(0.5, 5.0, 10.0)).unwrap();
        assert!(wall.blocks(Vec3::new(-3.0, 1.0, 0.0), Vec3::new(3.0, 1.0, 0.0)));
        assert!(!wall.blocks(Vec3::new(-3.0, 1.0, 0.0), Vec3::new(-1.0, 1.0, 0.0)));
        assert!(LineOccluder::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::ZERO).is_err());

        let positions = vec![Vec3::new(-5.0, 1.0, 0.0), Vec3::new(5.0, 1.0, 0.0)];
        let params = FireflyParams::mirollo_strogatz(0.15);
        let mut walled = Swarm::with_phases(positions.clone(), vec![0.0, 0.5], params, 1).unwrap();
        walled.add_occluder(wall);
        for _ in 0..200 {
            walled.try_step(Seconds(0.02)).unwrap();
        }
        assert!(
            walled.order().r < 0.2,
            "wall should keep halves out of sync: r={}",
            walled.order().r
        );

        // Closure occluder has the same isolating effect without stored boxes.
        let mut custom = Swarm::with_phases(positions, vec![0.0, 0.5], params, 1).unwrap();
        for _ in 0..200 {
            custom
                .step_with_occluder(Seconds(0.02), |a, b| a.x * b.x < 0.0)
                .unwrap();
        }
        assert!(custom.order().r < 0.2);

        walled.clear_occluders();
        for _ in 0..400 {
            walled.try_step(Seconds(0.02)).unwrap();
        }
        assert!(walled.order().r > 0.99, "removing wall allows synchrony");
    }

    /// Cheap point queries, manual torch flashes, LED controls, and `Simulation`
    /// inputs / `Snapshot` restoration behave accurately.
    #[test]
    fn point_queries_torch_inputs_and_snapshot_restore() {
        let positions = vec![
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(30.0, 1.0, 0.0),
        ];
        let mut params = FireflyParams::ermentrout(0.04, 0.12);
        params.visibility_radius = 5.0;
        let mut swarm = Swarm::with_phases(positions, vec![0.95, 0.96, 0.2], params, 42).unwrap();

        let local_near = swarm.local_order_at(Vec3::new(0.5, 1.0, 0.0), 2.0);
        assert!(local_near.r > 0.99);
        assert_eq!(swarm.local_order_at(Vec3::new(100.0, 0.0, 0.0), 1.0).r, 0.0);
        assert_eq!(
            swarm.flash_intensity_at(Vec3::new(0.0, 1.0, 0.0), -1.0),
            0.0
        );

        swarm.flash_torch(Some(Vec3::new(0.0, 1.0, 0.0)), 0.25);
        assert!(swarm.flash_intensity_at(Vec3::new(0.0, 1.0, 0.0), 2.0) > 0.9);
        assert_eq!(
            swarm.flash_intensity_at(Vec3::new(30.0, 1.0, 0.0), 2.0),
            0.0
        );

        let led_idx = swarm
            .add_led_at(Vec3::new(0.0, 1.0, 0.0), 1.1, 0.1)
            .unwrap();
        assert_eq!(led_idx, LedId(0));
        assert_eq!(swarm.leds().len(), 1);
        swarm.apply(SwarmInput::SetLedPeriod {
            index: 0,
            period_s: 1.2,
        });
        swarm.apply(SwarmInput::SetLedEnabled {
            index: 0,
            enabled: false,
        });
        swarm.apply(SwarmInput::SetEpsilon(0.06));
        swarm.apply(SwarmInput::SetVisibilityRadius(12.0));
        swarm.apply(SwarmInput::SetAdaptationRate(0.05));
        swarm.apply(SwarmInput::NudgePhase {
            index: 2,
            delta: 0.3,
        });
        swarm.apply(SwarmInput::AddLed {
            period_s: 1.0,
            position: None,
            strength: 0.1,
        });
        swarm.apply(SwarmInput::AddOccluder(
            LineOccluder::new(Vec3::new(10.0, 0.0, -5.0), Vec3::new(11.0, 5.0, 5.0)).unwrap(),
        ));

        let snap = swarm.snapshot();
        for _ in 0..50 {
            swarm.step(Seconds(0.02));
        }
        let after = swarm.state().clone();
        swarm.restore(&snap);
        for _ in 0..50 {
            swarm.step(Seconds(0.02));
        }
        assert_eq!(swarm.state(), &after);

        swarm.clear_leds();
        assert!(swarm.leds().is_empty());
        swarm.apply(SwarmInput::ClearOccluders);
        assert!(swarm.state().occluders.is_empty());
    }

    /// Allocation-free `Swarm::order` matches `OrderParameter::from_phases`
    /// bit-for-bit across random, dispersed, and fully synchronous phases, and
    /// all-to-all propagation preserves identical results when every fly fires.
    #[test]
    fn order_matches_kuramoto_from_phases_bit_identically() {
        let positions = vec![
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(2.0, 1.2, 1.0),
            Vec3::new(-3.0, 0.8, 2.5),
            Vec3::new(1.5, 1.5, -2.0),
        ];
        for phases in [
            vec![0.0, 0.0, 0.0, 0.0],
            vec![0.0, 0.25, 0.5, 0.75],
            vec![0.13, 0.41, 0.77, 0.94],
        ] {
            let swarm = Swarm::with_phases(
                positions.clone(),
                phases.clone(),
                FireflyParams::mirollo_strogatz(0.05),
                9,
            )
            .expect("swarm");
            let radians: Vec<f64> = phases.iter().map(|&p| p * TAU).collect();
            let expected = OrderParameter::from_phases(&radians);
            let actual = swarm.order();
            assert_eq!(actual.r.to_bits(), expected.r.to_bits());
            assert_eq!(actual.psi.to_bits(), expected.psi.to_bits());
        }

        // All fireflies firing together exercises the `all_fired.len() == n` short-circuit.
        let mut sync_swarm = Swarm::with_phases(
            positions,
            vec![0.995, 0.996, 0.997, 0.998],
            FireflyParams::mirollo_strogatz(0.05),
            11,
        )
        .expect("sync swarm");
        sync_swarm.try_step(Seconds(0.01)).expect("step");
        assert!(sync_swarm
            .flashes()
            .iter()
            .all(|&f| (f - 1.0).abs() < 1e-12));
        assert!(sync_swarm.order().r > 0.999);
    }

    /// `LedId` and `OccluderId` preserve their zero-based indices across
    /// `add_led`, `add_led_at`, and `add_occluder`.
    #[test]
    fn typed_led_and_occluder_ids_preserve_indices() {
        let mut swarm = Swarm::new(vec![Vec3::ZERO], FireflyParams::default(), 1).expect("swarm");
        let l0 = swarm.add_led(1.0).expect("led 0");
        let l1 = swarm.add_led_at(Vec3::X, 1.2, 0.1).expect("led 1");
        assert_eq!(l0.index(), 0);
        assert_eq!(l1.index(), 1);
        assert!(l0 < l1);

        let wall = LineOccluder::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)).expect("wall");
        let o0 = swarm.add_occluder(wall);
        let o1 = swarm.add_occluder(wall);
        assert_eq!(o0.index(), 0);
        assert_eq!(o1.index(), 1);
        assert!(o0 < o1);
    }
}
