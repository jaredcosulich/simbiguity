//! Conducting axons — bare (unmyelinated) and myelinated — plus conduction
//! velocity measurement and Helmholtz's (1850) two-site subtraction method.
//!
//! Myelin is **not** simulated by hard-coding a faster speed. Instead,
//! [`MyelinatedAxonParams::build`] constructs a [`Compartmental`] chain of
//! short active Hodgkin–Huxley nodes of Ranvier separated by long passive
//! myelinated internodes (low membrane capacitance `C_m`, high membrane
//! resistance `R_m`). Saltatory conduction — the spike leaping rapidly from
//! node to node — emerges directly from the cable equations.

use crate::cable::{length_constant_mm, CompartmentSpec, Compartmental, CompartmentalInput};
use crate::error::{check_finite, check_non_negative, check_positive, NeuronError};
use crate::hh::HhParams;
use alloc::vec::Vec;
use simbiguity_core::Simulation;
use simbiguity_math::float;

/// Parameters for a uniform unmyelinated (bare) Hodgkin–Huxley axon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxonParams {
    /// Total axon length in mm.
    pub length_mm: f64,
    /// Inner axon diameter in µm.
    pub diameter_um: f64,
    /// Axoplasmic resistivity `R_i` in Ω·cm (`35.4` for squid giant axon, `100.0` typical vertebrate).
    pub r_i_ohm_cm: f64,
    /// Length of each compartment in µm.
    pub compartment_length_um: f64,
    /// Active Hodgkin–Huxley membrane parameters (including temperature).
    pub hh: HhParams,
}

impl AxonParams {
    /// Hodgkin & Huxley's (1952) squid giant axon: `d = 476 µm`,
    /// `R_i = 35.4 Ω·cm`, `T = 18.5 °C`, `60 mm` long in `500 µm` segments
    /// (120 compartments). Their computed conduction velocity is `18.8 m/s`.
    pub const fn squid_giant_1952() -> Self {
        Self {
            length_mm: 60.0,
            diameter_um: 476.0,
            r_i_ohm_cm: 35.4,
            compartment_length_um: 500.0,
            hh: HhParams::squid_1952().at_temperature(18.5),
        }
    }

    /// Creates a bare unmyelinated axon at `diameter_um`, `length_mm`, and
    /// `temperature_c` with `R_i = 100 Ω·cm` and a spatial step chosen well
    /// below the passive length constant.
    pub fn unmyelinated(
        diameter_um: f64,
        length_mm: f64,
        temperature_c: f64,
    ) -> Result<Self, NeuronError> {
        check_positive("diameter_um", diameter_um)?;
        check_positive("length_mm", length_mm)?;
        check_finite("temperature_c", temperature_c)?;
        let r_i = 100.0;
        let r_m = 1000.0 / HhParams::squid_1952().g_l_ms_per_cm2;
        let lambda_um = length_constant_mm(diameter_um, r_m, r_i)? * 1000.0;
        // Aim for ~lambda/12 compartments, bounded so total length fits nicely.
        let mut dx_um = lambda_um / 12.0;
        let max_dx = (length_mm * 1000.0) / 40.0;
        if dx_um > max_dx {
            dx_um = max_dx;
        }
        Ok(Self {
            length_mm,
            diameter_um,
            r_i_ohm_cm: r_i,
            compartment_length_um: dx_um,
            hh: HhParams::squid_1952().at_temperature(temperature_c),
        })
    }

    /// Returns a copy with temperature changed to `temp_c` °C.
    pub const fn at_temperature(mut self, temp_c: f64) -> Self {
        self.hh = self.hh.at_temperature(temp_c);
        self
    }

    /// Validates parameters and builds the [`Compartmental`] simulation.
    pub fn build(&self) -> Result<Compartmental, NeuronError> {
        check_positive("length_mm", self.length_mm)?;
        check_positive("diameter_um", self.diameter_um)?;
        check_positive("r_i_ohm_cm", self.r_i_ohm_cm)?;
        check_positive("compartment_length_um", self.compartment_length_um)?;
        self.hh.validate()?;
        let count = float::round((self.length_mm * 1000.0) / self.compartment_length_um) as usize;
        let count = if count < 3 { 3 } else { count };
        Compartmental::try_active_uniform(
            count,
            self.compartment_length_um,
            self.diameter_um,
            self.r_i_ohm_cm,
            self.hh,
        )
    }
}

/// Parameters for a myelinated axon built from alternating active nodes of
/// Ranvier and passive myelinated internodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MyelinatedAxonParams {
    /// Inner axon diameter in µm (same diameter as the bare axon being compared).
    pub diameter_um: f64,
    /// Axoplasmic resistivity `R_i` in Ω·cm (default `100.0`).
    pub r_i_ohm_cm: f64,
    /// Number of active nodes of Ranvier (at least 3).
    pub node_count: usize,
    /// Length of each active node of Ranvier in µm (default `2.5`).
    pub node_length_um: f64,
    /// Length of each passive myelinated internode in µm (default `1000.0` = 1 mm).
    pub internode_length_um: f64,
    /// Number of passive compartments per internode (default `5`).
    pub internode_subdivisions: usize,
    /// Active channel density multiplier at nodes of Ranvier relative to squid
    /// axon (default `12.0`, reflecting high nodal Na⁺ channel clustering).
    pub nodal_conductance_scale: f64,
    /// Specific capacitance of the multi-wrap myelin sheath in µF/cm² (default `0.005`).
    pub myelin_c_m_uf_per_cm2: f64,
    /// Specific resistance of the multi-wrap myelin sheath in Ω·cm² (default `300_000.0`).
    pub myelin_r_m_ohm_cm2: f64,
    /// Base Hodgkin–Huxley parameters (sets temperature and reversal potentials).
    pub hh: HhParams,
}

impl MyelinatedAxonParams {
    /// Standard vertebrate myelinated fibre of inner diameter `diameter_um`
    /// (with Rushton's `100 × d` internode spacing) at `temperature_c`.
    pub fn standard(diameter_um: f64, node_count: usize, temperature_c: f64) -> Self {
        Self {
            diameter_um,
            r_i_ohm_cm: 100.0,
            node_count,
            node_length_um: 2.5,
            internode_length_um: diameter_um * 100.0,
            internode_subdivisions: 5,
            nodal_conductance_scale: 12.0,
            myelin_c_m_uf_per_cm2: 0.005,
            myelin_r_m_ohm_cm2: 300_000.0,
            hh: HhParams::squid_1952().at_temperature(temperature_c),
        }
    }

    /// Compartment index of the `k`-th node of Ranvier (`0 <= k < node_count`).
    pub const fn node_compartment(&self, node_index: usize) -> usize {
        node_index * (self.internode_subdivisions + 1)
    }

    /// Validates parameters and builds the alternating node/internode
    /// [`Compartmental`] chain.
    pub fn build(&self) -> Result<Compartmental, NeuronError> {
        check_positive("diameter_um", self.diameter_um)?;
        check_positive("r_i_ohm_cm", self.r_i_ohm_cm)?;
        check_positive("node_length_um", self.node_length_um)?;
        check_positive("internode_length_um", self.internode_length_um)?;
        check_positive("nodal_conductance_scale", self.nodal_conductance_scale)?;
        check_positive("myelin_c_m_uf_per_cm2", self.myelin_c_m_uf_per_cm2)?;
        check_positive("myelin_r_m_ohm_cm2", self.myelin_r_m_ohm_cm2)?;
        self.hh.validate()?;
        if self.node_count < 3 {
            return Err(NeuronError::NonPositiveParameter {
                name: "node_count",
                value: self.node_count as f64,
            });
        }
        if self.internode_subdivisions == 0 {
            return Err(NeuronError::NonPositiveParameter {
                name: "internode_subdivisions",
                value: 0.0,
            });
        }

        let nodal_hh = self.hh.with_conductance_scale(self.nodal_conductance_scale);
        let node_spec = CompartmentSpec::active(
            self.node_length_um,
            self.diameter_um,
            self.r_i_ohm_cm,
            nodal_hh,
        );
        let sub_len = self.internode_length_um / (self.internode_subdivisions as f64);
        let internode_spec = CompartmentSpec::passive(
            sub_len,
            self.diameter_um,
            self.r_i_ohm_cm,
            self.myelin_c_m_uf_per_cm2,
            self.myelin_r_m_ohm_cm2,
            -65.0,
        );

        let total = self.node_count + (self.node_count - 1) * self.internode_subdivisions;
        let mut specs = Vec::with_capacity(total);
        for k in 0..self.node_count {
            specs.push(node_spec);
            if k + 1 < self.node_count {
                for _ in 0..self.internode_subdivisions {
                    specs.push(internode_spec);
                }
            }
        }
        Compartmental::try_new(specs)
    }
}

/// Rectangular current pulse applied to one compartment of an axon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stimulus {
    /// Target compartment index.
    pub compartment: usize,
    /// Pulse start time in ms.
    pub start_ms: f64,
    /// Pulse duration in ms.
    pub duration_ms: f64,
    /// Current density in µA/cm² (depolarising positive).
    pub current_ua_per_cm2: f64,
}

impl Stimulus {
    /// Creates a depolarising pulse on `compartment`.
    pub const fn pulse(
        compartment: usize,
        start_ms: f64,
        duration_ms: f64,
        current_ua_per_cm2: f64,
    ) -> Self {
        Self {
            compartment,
            start_ms,
            duration_ms,
            current_ua_per_cm2,
        }
    }

    /// Validates the stimulus against an axon with `compartment_count` compartments.
    pub fn validate(&self, compartment_count: usize) -> Result<(), NeuronError> {
        if self.compartment >= compartment_count {
            return Err(NeuronError::IndexOutOfBounds {
                kind: "compartment",
                index: self.compartment,
                len: compartment_count,
            });
        }
        check_non_negative("start_ms", self.start_ms)?;
        check_positive("duration_ms", self.duration_ms)?;
        check_finite("current_ua_per_cm2", self.current_ua_per_cm2)?;
        Ok(())
    }
}

/// Result of timing a propagating action potential between two recording sites.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConductionMeasurement {
    /// Position of the first recording electrode in mm.
    pub electrode_a_mm: f64,
    /// Position of the second recording electrode in mm.
    pub electrode_b_mm: f64,
    /// Interpolated threshold-crossing time at electrode A in ms.
    pub arrival_a_ms: f64,
    /// Interpolated threshold-crossing time at electrode B in ms.
    pub arrival_b_ms: f64,
    /// Propagation latency `|t_b - t_a|` in ms.
    pub latency_ms: f64,
    /// Conduction velocity `|x_b - x_a| / |t_b - t_a|` in m/s (`mm / ms = m / s`).
    pub velocity_m_per_s: f64,
}

/// Stimulates `cable` with `stimulus` and measures conduction velocity between
/// `electrode_a` and `electrode_b` using rising crossings of `threshold_mv`
/// (typically `0.0 mV`).
///
/// The cable is stepped in place up to `duration_ms` at step `dt_ms` (stopping
/// early once both electrodes have recorded the spike).
pub fn measure_conduction_velocity(
    cable: &mut Compartmental,
    stimulus: Stimulus,
    electrode_a: usize,
    electrode_b: usize,
    threshold_mv: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> Result<ConductionMeasurement, NeuronError> {
    let n = cable.len();
    stimulus.validate(n)?;
    if electrode_a >= n {
        return Err(NeuronError::IndexOutOfBounds {
            kind: "electrode_a",
            index: electrode_a,
            len: n,
        });
    }
    if electrode_b >= n {
        return Err(NeuronError::IndexOutOfBounds {
            kind: "electrode_b",
            index: electrode_b,
            len: n,
        });
    }
    if electrode_a == electrode_b {
        return Err(NeuronError::MeasurementFailed(
            "electrodes must be at distinct compartments",
        ));
    }
    check_finite("threshold_mv", threshold_mv)?;
    check_positive("duration_ms", duration_ms)?;
    if !dt_ms.is_finite() || dt_ms <= 0.0 {
        return Err(NeuronError::NonPositiveStep(dt_ms));
    }
    let max_dt = cable.max_stable_dt_ms();
    if dt_ms > max_dt {
        return Err(NeuronError::UnstableStep {
            dt_ms,
            max_dt_ms: max_dt,
        });
    }

    let steps = float::round(duration_ms / dt_ms) as usize;
    let mut prev_a = cable.state().voltages_mv[electrode_a];
    let mut prev_b = cable.state().voltages_mv[electrode_b];
    let mut arrival_a: Option<f64> = None;
    let mut arrival_b: Option<f64> = None;

    for _ in 0..steps {
        let t_now = cable.state().time_ms;
        let active = t_now >= stimulus.start_ms && t_now < stimulus.start_ms + stimulus.duration_ms;
        let current = if active {
            stimulus.current_ua_per_cm2
        } else {
            0.0
        };
        cable.apply(CompartmentalInput::SetCurrentDensity {
            compartment: stimulus.compartment,
            current_ua_per_cm2: current,
        });
        cable.try_step_ms(dt_ms)?;

        let va = cable.state().voltages_mv[electrode_a];
        let vb = cable.state().voltages_mv[electrode_b];

        if arrival_a.is_none() && prev_a < threshold_mv && va >= threshold_mv {
            let frac = (threshold_mv - prev_a) / (va - prev_a);
            arrival_a = Some(t_now + frac * dt_ms);
        }
        if arrival_b.is_none() && prev_b < threshold_mv && vb >= threshold_mv {
            let frac = (threshold_mv - prev_b) / (vb - prev_b);
            arrival_b = Some(t_now + frac * dt_ms);
        }

        prev_a = va;
        prev_b = vb;

        if arrival_a.is_some() && arrival_b.is_some() {
            break;
        }
    }

    let (Some(ta), Some(tb)) = (arrival_a, arrival_b) else {
        return Err(NeuronError::MeasurementFailed(
            "action potential did not reach both electrodes within duration_ms",
        ));
    };
    let latency_ms = float::abs(tb - ta);
    if latency_ms <= 1e-12 {
        return Err(NeuronError::MeasurementFailed(
            "zero arrival latency between electrodes",
        ));
    }
    let xa = cable.state().positions_mm[electrode_a];
    let xb = cable.state().positions_mm[electrode_b];
    let dist_mm = float::abs(xb - xa);
    Ok(ConductionMeasurement {
        electrode_a_mm: xa,
        electrode_b_mm: xb,
        arrival_a_ms: ta,
        arrival_b_ms: tb,
        latency_ms,
        velocity_m_per_s: dist_mm / latency_ms,
    })
}

/// Result of Helmholtz's (1850) two-site subtraction experiment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HelmholtzResult {
    /// Distance between near and far stimulation sites in mm.
    pub separation_mm: f64,
    /// Arrival time at the distal recording electrode when stimulated at the near site (ms).
    pub near_latency_ms: f64,
    /// Arrival time at the distal recording electrode when stimulated at the far site (ms).
    pub far_latency_ms: f64,
    /// Latency difference `far_latency_ms - near_latency_ms` in ms (cancels
    /// stimulus initiation delay and synaptic/muscle latency).
    pub delta_latency_ms: f64,
    /// Measured conduction speed `separation_mm / delta_latency_ms` in m/s.
    pub velocity_m_per_s: f64,
}

/// Performs Helmholtz's (1850) nerve-speed measurement on two fresh copies of
/// `template`: stimulate at `near_site` and at `far_site`, record arrival at
/// `recording_site`, subtract the two latencies, and divide the distance
/// between stimulation sites by `delta_t`.
#[allow(clippy::too_many_arguments)]
pub fn helmholtz_experiment(
    template: &Compartmental,
    near_site: usize,
    far_site: usize,
    recording_site: usize,
    pulse_current_ua_per_cm2: f64,
    pulse_duration_ms: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> Result<HelmholtzResult, NeuronError> {
    let n = template.len();
    for (kind, idx) in [
        ("near_site", near_site),
        ("far_site", far_site),
        ("recording_site", recording_site),
    ] {
        if idx >= n {
            return Err(NeuronError::IndexOutOfBounds {
                kind,
                index: idx,
                len: n,
            });
        }
    }
    let x_near = template.state().positions_mm[near_site];
    let x_far = template.state().positions_mm[far_site];
    let separation_mm = float::abs(x_far - x_near);
    if separation_mm <= 1e-12 {
        return Err(NeuronError::MeasurementFailed(
            "near and far stimulation sites must be distinct",
        ));
    }

    let run_one = |stim_site: usize| -> Result<f64, NeuronError> {
        let mut cable = template.clone();
        let stim = Stimulus::pulse(stim_site, 0.5, pulse_duration_ms, pulse_current_ua_per_cm2);
        let m = measure_conduction_velocity(
            &mut cable,
            stim,
            stim_site,
            recording_site,
            0.0,
            duration_ms,
            dt_ms,
        )?;
        Ok(m.arrival_b_ms - stim.start_ms)
    };

    let near_latency_ms = run_one(near_site)?;
    let far_latency_ms = run_one(far_site)?;
    let delta_latency_ms = float::abs(far_latency_ms - near_latency_ms);
    if delta_latency_ms <= 1e-12 {
        return Err(NeuronError::MeasurementFailed(
            "near and far stimulation produced identical arrival times",
        ));
    }
    Ok(HelmholtzResult {
        separation_mm,
        near_latency_ms,
        far_latency_ms,
        delta_latency_ms,
        velocity_m_per_s: separation_mm / delta_latency_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hodgkin & Huxley's 1952 squid giant axon (diameter 476 µm,
    /// R_i = 35.4 Ω·cm, T = 18.5 °C) conducts an action potential at ~18.8 m/s
    /// (±15%), matching Hodgkin & Huxley's original computed propagation speed.
    #[test]
    fn squid_axon_conduction_velocity() {
        let params = AxonParams::squid_giant_1952();
        let mut axon = params.build().expect("valid squid axon");
        let stim = Stimulus::pulse(0, 0.2, 0.5, 1_600.0);
        let m = measure_conduction_velocity(&mut axon, stim, 40, 90, 0.0, 6.0, 0.005)
            .expect("spike propagates across squid axon");
        let expected = 18.8;
        let rel_err = float::abs(m.velocity_m_per_s - expected) / expected;
        assert!(
            rel_err <= 0.15,
            "expected squid axon velocity 18.8 m/s (±15%), measured {:.2} m/s",
            m.velocity_m_per_s
        );
    }

    /// At the same 10 µm inner axon diameter (18.5 °C), passive myelinated
    /// internodes between active nodes of Ranvier make saltatory conduction
    /// emerge at >= 5x the conduction velocity of an unmyelinated bare axon.
    #[test]
    fn myelin_speeds_conduction() {
        let d_um = 10.0;
        let temp_c = 18.5;

        // Bare unmyelinated 10 µm axon (6 mm long).
        let bare_params = AxonParams::unmyelinated(d_um, 6.0, temp_c).expect("bare params");
        let mut bare = bare_params.build().expect("bare build");
        let n_bare = bare.len();
        let bare_stim = Stimulus::pulse(0, 0.2, 0.5, 800.0);
        let bare_m = measure_conduction_velocity(
            &mut bare,
            bare_stim,
            n_bare / 3,
            (2 * n_bare) / 3,
            0.0,
            10.0,
            0.005,
        )
        .expect("bare axon conducts");

        // Myelinated 10 µm axon (20 nodes, 1 mm internodes -> 19 mm total).
        let myel_params = MyelinatedAxonParams::standard(d_um, 20, temp_c);
        let mut myel = myel_params.build().expect("myel build");
        let myel_stim = Stimulus::pulse(myel_params.node_compartment(0), 0.2, 0.3, 3_000.0);
        let myel_m = measure_conduction_velocity(
            &mut myel,
            myel_stim,
            myel_params.node_compartment(6),
            myel_params.node_compartment(15),
            0.0,
            8.0,
            0.005,
        )
        .expect("myelinated axon conducts");

        let ratio = myel_m.velocity_m_per_s / bare_m.velocity_m_per_s;
        assert!(
            ratio >= 5.0,
            "myelin should speed conduction by >= 5x: bare={:.2} m/s, myelinated={:.2} m/s, ratio={:.2}x",
            bare_m.velocity_m_per_s,
            myel_m.velocity_m_per_s,
            ratio
        );
    }

    /// Warming an axon increases its Q10-scaled gating rates and speeds up
    /// action potential propagation; cooling it slows conduction down.
    #[test]
    fn warming_axon_speeds_conduction() {
        let cold_p = AxonParams::squid_giant_1952().at_temperature(6.3);
        let warm_p = AxonParams::squid_giant_1952().at_temperature(18.5);

        let mut cold = cold_p.build().expect("cold");
        let mut warm = warm_p.build().expect("warm");

        let stim = Stimulus::pulse(0, 0.2, 0.5, 1_600.0);
        let m_cold = measure_conduction_velocity(&mut cold, stim, 40, 80, 0.0, 12.0, 0.01)
            .expect("cold conducts");
        let m_warm = measure_conduction_velocity(&mut warm, stim, 40, 80, 0.0, 6.0, 0.005)
            .expect("warm conducts");

        assert!(
            m_warm.velocity_m_per_s > m_cold.velocity_m_per_s * 1.4,
            "warm ({:.2} m/s) should be noticeably faster than cold ({:.2} m/s)",
            m_warm.velocity_m_per_s,
            m_cold.velocity_m_per_s
        );
    }

    /// Helmholtz's two-site stimulation method (stimulating near and far from
    /// a distal recording electrode and subtracting latencies) recovers the
    /// same squid-axon conduction velocity (~18.8 m/s) as direct timing.
    #[test]
    fn helmholtz_two_site_subtraction_recovers_axon_speed() {
        let template = AxonParams::squid_giant_1952().build().expect("squid");
        let h = helmholtz_experiment(&template, 50, 10, 100, 2_400.0, 0.5, 8.0, 0.005)
            .expect("helmholtz succeeds");
        assert!(h.far_latency_ms > h.near_latency_ms);
        assert!(
            float::abs(h.velocity_m_per_s - 18.8) / 18.8 <= 0.15,
            "Helmholtz velocity {:.2} m/s should match ~18.8 m/s",
            h.velocity_m_per_s
        );
    }

    /// An action potential propagates symmetrically in both directions when an
    /// axon is stimulated at either end.
    #[test]
    fn axon_conducts_from_either_end() {
        let params = AxonParams::squid_giant_1952();
        let mut fwd = params.build().expect("fwd");
        let mut rev = params.build().expect("rev");
        let n = fwd.len();
        let mf = measure_conduction_velocity(
            &mut fwd,
            Stimulus::pulse(0, 0.2, 0.5, 1_600.0),
            35,
            85,
            0.0,
            6.0,
            0.005,
        )
        .expect("forward");
        let mr = measure_conduction_velocity(
            &mut rev,
            Stimulus::pulse(n - 1, 0.2, 0.5, 1_600.0),
            n - 1 - 35,
            n - 1 - 85,
            0.0,
            6.0,
            0.005,
        )
        .expect("reverse");
        assert!(
            float::abs(mf.velocity_m_per_s - mr.velocity_m_per_s) < 1e-9,
            "forward ({}) and reverse ({}) conduction speeds must match",
            mf.velocity_m_per_s,
            mr.velocity_m_per_s
        );
    }
}
