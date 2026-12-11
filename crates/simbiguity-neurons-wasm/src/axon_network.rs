//! Pure Rust runners for axon propagation, Helmholtz subtraction, and oscillator WASM exports.

use crate::membrane::RunResult;
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float;
use simbiguity_neurons::{
    AxonParams, Compartmental, CompartmentalInput, HhParams, HodgkinHuxley, MyelinatedAxonParams,
    Network, NetworkInput, NeuronError, NeuronId, SynapseParams,
};

/// Helper to build a bare or myelinated axon for the demo exports, returning
/// `(cable, stim_start_idx, stim_end_idx, elec_a, elec_b, stim_current_ua_per_cm2)`.
fn build_demo_axon(
    myelinated: bool,
    diameter_um: f64,
    r_i_ohm_cm: f64,
    temp_c: f64,
) -> Result<(Compartmental, usize, usize, usize, usize, f64), NeuronError> {
    if myelinated {
        let mut p = MyelinatedAxonParams::standard(diameter_um, 18, temp_c);
        p.r_i_ohm_cm = r_i_ohm_cm;
        let cable = p.build()?;
        let start_idx = p.node_compartment(0);
        let end_idx = p.node_compartment(p.node_count - 1);
        let elec_a = p.node_compartment(5);
        let elec_b = p.node_compartment(13);
        Ok((cable, start_idx, end_idx, elec_a, elec_b, 3_000.0))
    } else if diameter_um >= 200.0 {
        let mut p = AxonParams::squid_giant_1952().at_temperature(temp_c);
        p.diameter_um = diameter_um;
        p.r_i_ohm_cm = r_i_ohm_cm;
        let cable = p.build()?;
        let n = cable.len();
        Ok((cable, 0, n - 1, n / 3, (3 * n) / 4, 1_600.0))
    } else {
        let mut p = AxonParams::unmyelinated(diameter_um, 6.0, temp_c)?;
        p.r_i_ohm_cm = r_i_ohm_cm;
        let cable = p.build()?;
        let n = cable.len();
        Ok((cable, 0, n - 1, n / 3, (3 * n) / 4, 800.0))
    }
}

pub(crate) fn run_axon_propagate(
    myelinated: bool,
    diameter_um: f64,
    r_i_ohm_cm: f64,
    temp_c: f64,
    stim_end: u32,
    duration_ms: f64,
    dt_ms: f64,
) -> RunResult {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return Err(NeuronError::NonPositiveParameter {
            name: "duration_ms",
            value: duration_ms,
        });
    }
    if !dt_ms.is_finite() || dt_ms <= 0.0 {
        return Err(NeuronError::NonPositiveStep(dt_ms));
    }
    let (mut cable, start_idx, end_idx, elec_a, elec_b, stim_ua) =
        build_demo_axon(myelinated, diameter_um, r_i_ohm_cm, temp_c)?;

    let n_comp = cable.len();
    let stim_idx = if stim_end == 0 { start_idx } else { end_idx };
    let steps = (float::round(duration_ms / dt_ms) as usize).max(1);
    let target_frames = 120usize;
    let stride = (steps / target_frames).max(1);

    let mut frame_times = Vec::with_capacity(target_frames + 2);
    let mut voltage_frames = Vec::with_capacity((target_frames + 2) * n_comp);
    let mut elec_traces = Vec::with_capacity((target_frames + 2) * 2);

    let mut prev_a = cable.state().voltages_mv[elec_a];
    let mut prev_b = cable.state().voltages_mv[elec_b];
    let mut arrival_a = -1.0_f64;
    let mut arrival_b = -1.0_f64;

    for step in 0..=steps {
        let t_now = cable.state().time_ms;
        if step > 0 {
            let active = (0.2..0.7).contains(&t_now);
            cable.apply(CompartmentalInput::SetCurrentDensity {
                compartment: stim_idx,
                current_ua_per_cm2: if active { stim_ua } else { 0.0 },
            });
            cable.step(Seconds(dt_ms * 1e-3));

            let va = cable.state().voltages_mv[elec_a];
            let vb = cable.state().voltages_mv[elec_b];
            if arrival_a < 0.0 && prev_a < 0.0 && va >= 0.0 {
                let frac = (0.0 - prev_a) / (va - prev_a);
                arrival_a = t_now + frac * dt_ms;
            }
            if arrival_b < 0.0 && prev_b < 0.0 && vb >= 0.0 {
                let frac = (0.0 - prev_b) / (vb - prev_b);
                arrival_b = t_now + frac * dt_ms;
            }
            prev_a = va;
            prev_b = vb;
        }

        if step % stride == 0 || step == steps {
            let st = cable.state();
            frame_times.push(st.time_ms);
            voltage_frames.extend_from_slice(&st.voltages_mv);
            elec_traces.push(st.voltages_mv[elec_a]);
            elec_traces.push(st.voltages_mv[elec_b]);
        }
    }

    let n_frames = frame_times.len();
    let dist_mm =
        float::abs(cable.state().positions_mm[elec_b] - cable.state().positions_mm[elec_a]);
    let latency = float::abs(arrival_b - arrival_a);
    let velocity = if arrival_a >= 0.0 && arrival_b >= 0.0 && latency > 1e-9 {
        dist_mm / latency
    } else {
        0.0
    };

    let mut out =
        Vec::with_capacity(n_comp * 2 + n_frames + voltage_frames.len() + elec_traces.len());
    out.extend_from_slice(&cable.state().positions_mm);
    for spec in cable.specs() {
        out.push(if spec.is_active() { 1.0 } else { 0.0 });
    }
    out.extend_from_slice(&frame_times);
    out.extend_from_slice(&voltage_frames);
    out.extend_from_slice(&elec_traces);

    let metrics = [
        n_comp as f64,
        n_frames as f64,
        elec_a as f64,
        elec_b as f64,
        arrival_a,
        arrival_b,
        velocity,
        cable.total_length_mm(),
    ];
    Ok((out, metrics, n_frames as i32))
}

pub(crate) fn run_axon_helmholtz(
    myelinated: bool,
    diameter_um: f64,
    r_i_ohm_cm: f64,
    temp_c: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> RunResult {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return Err(NeuronError::NonPositiveParameter {
            name: "duration_ms",
            value: duration_ms,
        });
    }
    if !dt_ms.is_finite() || dt_ms <= 0.0 {
        return Err(NeuronError::NonPositiveStep(dt_ms));
    }
    let (template, _, _, _, _, stim_ua) =
        build_demo_axon(myelinated, diameter_um, r_i_ohm_cm, temp_c)?;

    let (far_site, near_site, rec_site) = if myelinated {
        let p = MyelinatedAxonParams::standard(diameter_um, 18, temp_c);
        (
            p.node_compartment(2),
            p.node_compartment(9),
            p.node_compartment(15),
        )
    } else {
        let n = template.len();
        (n / 10, n / 2, (5 * n) / 6)
    };

    let steps = (float::round(duration_ms / dt_ms) as usize).max(1);
    let stride = (steps / 400).max(1);
    let stim_start = 0.5;
    let stim_dur = 0.5;
    let helm_stim_ua = if myelinated { stim_ua } else { stim_ua * 1.6 };

    let run_trace = |stim_idx: usize| -> (Vec<f64>, Vec<f64>, f64) {
        let mut cable = template.clone();
        let mut times = Vec::with_capacity((steps / stride) + 2);
        let mut trace = Vec::with_capacity((steps / stride) + 2);
        let mut prev_v = cable.state().voltages_mv[rec_site];
        let mut arrival = -1.0_f64;

        for step in 0..=steps {
            let t_now = cable.state().time_ms;
            if step > 0 {
                let active = t_now >= stim_start && t_now < stim_start + stim_dur;
                cable.apply(CompartmentalInput::SetCurrentDensity {
                    compartment: stim_idx,
                    current_ua_per_cm2: if active { helm_stim_ua } else { 0.0 },
                });
                cable.step(Seconds(dt_ms * 1e-3));
                let v = cable.state().voltages_mv[rec_site];
                if arrival < 0.0 && prev_v < 0.0 && v >= 0.0 {
                    let frac = (0.0 - prev_v) / (v - prev_v);
                    arrival = (t_now + frac * dt_ms) - stim_start;
                }
                prev_v = v;
            }
            if step % stride == 0 || step == steps {
                times.push(cable.state().time_ms);
                trace.push(cable.state().voltages_mv[rec_site]);
            }
        }
        (times, trace, arrival)
    };

    let (times, near_trace, near_lat) = run_trace(near_site);
    let (_, far_trace, far_lat) = run_trace(far_site);

    let near_pos = template.state().positions_mm[near_site];
    let far_pos = template.state().positions_mm[far_site];
    let rec_pos = template.state().positions_mm[rec_site];
    let sep_mm = float::abs(near_pos - far_pos);
    let delta_lat = if near_lat >= 0.0 && far_lat >= 0.0 {
        float::abs(far_lat - near_lat)
    } else {
        0.0
    };
    let velocity = if delta_lat > 1e-9 {
        sep_mm / delta_lat
    } else {
        0.0
    };

    let n = times.len();
    let mut out = Vec::with_capacity(n * 3);
    for i in 0..n {
        out.push(times[i]);
        out.push(near_trace[i]);
        out.push(far_trace[i]);
    }
    let metrics = [
        sep_mm, near_lat, far_lat, delta_lat, velocity, near_pos, far_pos, rec_pos,
    ];
    Ok((out, metrics, n as i32))
}

pub(crate) fn run_network_oscillator(
    inhibition_g: f64,
    drive_ua: f64,
    tau_syn_ms: f64,
    delay_ms: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> RunResult {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return Err(NeuronError::NonPositiveParameter {
            name: "duration_ms",
            value: duration_ms,
        });
    }
    if !dt_ms.is_finite() || dt_ms <= 0.0 {
        return Err(NeuronError::NonPositiveStep(dt_ms));
    }
    let mut net = Network::new();
    let params = HhParams::squid_1952();
    let n0 = HodgkinHuxley::try_new(params)?;
    let n1 = HodgkinHuxley::try_new(params)?;
    let a = net.add_hh_node(n0);
    let b = net.add_hh_node(n1);
    let syn_params = SynapseParams::inhibitory(inhibition_g, tau_syn_ms, delay_ms);
    net.connect(a, b, syn_params)?;
    net.connect(b, a, syn_params)?;

    let steps = (float::round(duration_ms / dt_ms) as usize).max(1);
    let stride = (steps / 600).max(1);
    let mut out = Vec::with_capacity(((steps / stride) + 2) * 5);
    let mut samples = 0usize;

    for step in 0..=steps {
        if step > 0 {
            let t_now = net.state().time_ms;
            net.apply(NetworkInput::SetCurrent {
                neuron: a,
                current: drive_ua,
            });
            net.apply(NetworkInput::SetCurrent {
                neuron: b,
                current: if t_now >= 4.0 { drive_ua } else { 0.0 },
            });
            net.step(Seconds(dt_ms * 1e-3));
        }
        if step % stride == 0 || step == steps {
            let st = net.state();
            out.push(st.time_ms);
            out.push(st.voltages_mv[a.0]);
            out.push(st.voltages_mv[b.0]);
            out.push(st.synaptic_conductances[0]);
            out.push(st.synaptic_conductances[1]);
            samples += 1;
        }
    }

    let st = net.state();
    let history = &st.spike_history;
    let alternations = history
        .windows(2)
        .filter(|w| w[0].neuron != w[1].neuron)
        .count();
    let spikes_a: Vec<f64> = history
        .iter()
        .filter(|e| e.neuron == NeuronId(0))
        .map(|e| e.time_ms)
        .collect();
    let mean_period_ms = if spikes_a.len() >= 2 {
        (spikes_a[spikes_a.len() - 1] - spikes_a[0]) / ((spikes_a.len() - 1) as f64)
    } else {
        0.0
    };

    let metrics = [
        st.spike_counts[a.0] as f64,
        st.spike_counts[b.0] as f64,
        alternations as f64,
        mean_period_ms,
        0.0,
        0.0,
        0.0,
        0.0,
    ];
    Ok((out, metrics, samples as i32))
}
