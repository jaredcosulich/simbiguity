//! Pure Rust runners for Hodgkin–Huxley membrane and LIF f–I WASM exports.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float;
use simbiguity_neurons::{
    temperature_factor, HhInput, HhParams, HodgkinHuxley, Lif, LifParams, NeuronError,
};

/// Result tuple returned by WASM simulation runners: `(out_buf, metrics, count)`.
pub(crate) type RunResult = Result<(Vec<f64>, [f64; 8], i32), NeuronError>;

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_hh_simulate(
    pulse1_ua: f64,
    pulse1_start_ms: f64,
    pulse1_dur_ms: f64,
    pulse2_ua: f64,
    pulse2_start_ms: f64,
    pulse2_dur_ms: f64,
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
    let params = HhParams::squid_1952().at_temperature(temp_c);
    let mut hh = HodgkinHuxley::try_new(params)?;
    let steps = (float::round(duration_ms / dt_ms) as usize).max(1);
    let stride = (steps / 600).max(1);
    let mut out = Vec::with_capacity(((steps / stride) + 2) * 6);

    let rest_mv = hh.state().voltage_mv;
    let mut peak_mv = rest_mv;
    let mut min_mv = rest_mv;
    let mut first_spike_ms = -1.0;
    let mut second_spike_ms = -1.0;
    let mut samples = 0usize;

    for step in 0..=steps {
        let t_ms = step as f64 * dt_ms;
        let in1 = pulse1_dur_ms > 0.0
            && t_ms >= pulse1_start_ms
            && t_ms < pulse1_start_ms + pulse1_dur_ms;
        let in2 = pulse2_dur_ms > 0.0
            && t_ms >= pulse2_start_ms
            && t_ms < pulse2_start_ms + pulse2_dur_ms;
        let i_ext = (if in1 { pulse1_ua } else { 0.0 }) + (if in2 { pulse2_ua } else { 0.0 });

        if step > 0 {
            hh.apply(HhInput::SetCurrent(i_ext));
            hh.step(Seconds(dt_ms * 1e-3));
        }

        let st = hh.state();
        if st.voltage_mv > peak_mv {
            peak_mv = st.voltage_mv;
        }
        if st.voltage_mv < min_mv {
            min_mv = st.voltage_mv;
        }
        if st.spiked {
            if let Some(ts) = st.last_spike_ms {
                if first_spike_ms < 0.0 {
                    first_spike_ms = ts;
                } else if second_spike_ms < 0.0 {
                    second_spike_ms = ts;
                }
            }
        }

        if step % stride == 0 || step == steps {
            out.push(st.time_ms);
            out.push(st.voltage_mv);
            out.push(st.m);
            out.push(st.h);
            out.push(st.n);
            out.push(i_ext);
            samples += 1;
        }
    }

    let metrics = [
        rest_mv,
        peak_mv,
        min_mv,
        hh.state().spike_count as f64,
        first_spike_ms,
        second_spike_ms,
        temperature_factor(temp_c),
        0.0,
    ];
    Ok((out, metrics, samples as i32))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_lif_fi_curve(
    v_rest_mv: f64,
    v_th_mv: f64,
    r_mohm: f64,
    tau_ms: f64,
    refractory_ms: f64,
    i_min_na: f64,
    i_max_na: f64,
    count: usize,
) -> RunResult {
    if count < 2 {
        return Err(NeuronError::NonPositiveParameter {
            name: "count",
            value: count as f64,
        });
    }
    let params = LifParams {
        v_rest_mv,
        v_reset_mv: v_rest_mv,
        v_threshold_mv: v_th_mv,
        resistance_mohm: r_mohm,
        tau_ms,
        refractory_ms,
    };
    params.validate()?;
    let mut currents = Vec::with_capacity(count);
    for i in 0..count {
        let frac = (i as f64) / ((count - 1) as f64);
        currents.push(i_min_na + frac * (i_max_na - i_min_na));
    }
    let curve = Lif::measure_fi_curve(params, &currents, 400.0, 0.1)?;
    let mut out = Vec::with_capacity(count * 3);
    let mut max_rate = 0.0_f64;
    for (i_na, sim_hz, ana_hz) in &curve {
        out.push(*i_na);
        out.push(*sim_hz);
        out.push(*ana_hz);
        if *ana_hz > max_rate {
            max_rate = *ana_hz;
        }
    }
    let metrics = [
        params.rheobase_na(),
        params.analytic_firing_rate_hz(2.0),
        params.capacitance_nf(),
        max_rate,
        0.0,
        0.0,
        0.0,
        0.0,
    ];
    Ok((out, metrics, count as i32))
}
