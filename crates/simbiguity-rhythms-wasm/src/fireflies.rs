//! Spatial pulse-coupled firefly swarm WASM exports.

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_rhythms::{FireflyParams, LineOccluder, RhythmsError, Swarm, SwarmInput};

use crate::{set_error, set_error_msg, write_out_buf};

struct LiveFireflies {
    swarm: Swarm,
    field_size: f64,
    last_radius: f64,
    last_occluder: bool,
    history: Vec<[f64; 4]>,
}

static mut LIVE_FIREFLIES: Option<LiveFireflies> = None;

fn build_meadow_positions(n: usize, field_size: f64, seed: u64) -> Vec<Vec3> {
    let mut rng = Rng::with_stream(seed, 0x51a7_f1ef_1e50_0001);
    let half = 0.5 * field_size;
    let mut positions = Vec::with_capacity(n);
    for _ in 0..n {
        let x = rng.range(-half, half);
        let y = rng.range(0.4, 2.2);
        let z = rng.range(-half, half);
        positions.push(Vec3::new(x, y, z));
    }
    positions
}

fn meadow_wall(field_size: f64) -> LineOccluder {
    LineOccluder {
        min: Vec3::new(-0.4, 0.0, -field_size),
        max: Vec3::new(0.4, 5.0, field_size),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_swarm(
    n: usize,
    field_size: f64,
    epsilon: f64,
    visibility_radius: f64,
    adaptation_rate: f64,
    torch_enabled: i32,
    torch_period: f64,
    occluder_enabled: i32,
    seed: u64,
) -> Result<Swarm, RhythmsError> {
    if !field_size.is_finite() || field_size <= 0.0 {
        return Err(RhythmsError::InvalidParameter {
            name: "field_size",
            value: field_size,
        });
    }
    let capped_n = n.min(2000);
    let radius = if visibility_radius <= 0.0 || visibility_radius >= field_size * 1.45 {
        f64::INFINITY
    } else {
        visibility_radius
    };
    let params = FireflyParams {
        natural_period_s: 1.0,
        period_spread: 0.04,
        epsilon,
        concavity: 3.0,
        visibility_radius: radius,
        adaptation_rate,
        min_frequency_ratio: 0.65,
        max_frequency_ratio: 1.50,
        flash_decay_s: 0.14,
        refractory_s: 0.04,
    };
    let positions = build_meadow_positions(capped_n, field_size, seed);
    let mut swarm = Swarm::new(positions, params, seed)?;
    if torch_enabled != 0 {
        swarm.add_led(torch_period)?;
    }
    if occluder_enabled != 0 {
        swarm.add_occluder(meadow_wall(field_size));
    }
    Ok(swarm)
}

fn sample_history_row(swarm: &Swarm) -> [f64; 4] {
    let order = swarm.order();
    let flashes = swarm.flashes();
    let lit = flashes.iter().filter(|&&f| f > 0.25).count();
    let flash_frac = lit as f64 / (flashes.len().max(1) as f64);
    [
        swarm.state().time,
        order.r,
        flash_frac,
        swarm.mean_frequency_hz(),
    ]
}

fn pack_fireflies(swarm: &Swarm, field_size: f64, history: &[[f64; 4]]) -> i32 {
    let st = swarm.state();
    let order = swarm.order();
    let mean_freq = swarm.mean_frequency_hz();
    let (torch_phase, torch_flash) = st
        .leds
        .first()
        .filter(|l| l.enabled)
        .map_or((f64::NAN, 0.0), |l| (l.phase, l.flash_intensity));
    let n = st.positions.len();
    let mut out = Vec::with_capacity(9 + 6 * n + 4 * history.len());
    out.push(st.time);
    out.push(order.r);
    out.push(order.psi);
    out.push(mean_freq);
    out.push(torch_phase);
    out.push(torch_flash);
    out.push(field_size);
    out.push(n as f64);
    for i in 0..n {
        let p = st.positions[i];
        out.push(p.x);
        out.push(p.y);
        out.push(p.z);
        out.push(st.phases[i]);
        out.push(st.flashes[i]);
        out.push(st.frequencies[i]);
    }
    out.push(history.len() as f64);
    for row in history {
        out.extend_from_slice(row);
    }
    write_out_buf(out)
}

/// Simulates a spatial firefly meadow from `t = 0` to `duration` seconds at
/// step `dt`, writing `[time, r, psi, mean_freq, torch_phase, torch_flash,
/// field_size, n, (x, y, z, phase, flash, freq)..., hist_len, (t, r,
/// flash_frac, mean_freq)...]` into `OUT_BUF`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn rhythms_fireflies_eval(
    n: usize,
    field_size: f64,
    epsilon: f64,
    visibility_radius: f64,
    adaptation_rate: f64,
    torch_enabled: i32,
    torch_period: f64,
    occluder_enabled: i32,
    duration: f64,
    dt: f64,
    seed: u64,
) -> i32 {
    if !duration.is_finite() || duration < 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "duration",
            value: duration,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let mut swarm = match build_swarm(
        n,
        field_size,
        epsilon,
        visibility_radius,
        adaptation_rate,
        torch_enabled,
        torch_period,
        occluder_enabled,
        seed,
    ) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };
    let total_steps = ((duration / dt).round().max(0.0) as usize).min(12_000);
    let stride = (total_steps / 180).max(1);
    let mut history = Vec::with_capacity(182);
    history.push(sample_history_row(&swarm));
    for step in 1..=total_steps {
        swarm.step(Seconds(dt));
        if step % stride == 0 || step == total_steps {
            history.push(sample_history_row(&swarm));
        }
    }
    pack_fireflies(&swarm, field_size, &history)
}

/// Initialises the live-playing spatial firefly meadow and writes its initial
/// snapshot into `OUT_BUF`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn rhythms_fireflies_live_init(
    n: usize,
    field_size: f64,
    epsilon: f64,
    visibility_radius: f64,
    adaptation_rate: f64,
    torch_enabled: i32,
    torch_period: f64,
    occluder_enabled: i32,
    seed: u64,
) -> i32 {
    let swarm = match build_swarm(
        n,
        field_size,
        epsilon,
        visibility_radius,
        adaptation_rate,
        torch_enabled,
        torch_period,
        occluder_enabled,
        seed,
    ) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };
    let history = vec![sample_history_row(&swarm)];
    let len = pack_fireflies(&swarm, field_size, &history);
    let last_radius = swarm.state().params.visibility_radius;
    LIVE_FIREFLIES = Some(LiveFireflies {
        swarm,
        field_size,
        last_radius,
        last_occluder: occluder_enabled != 0,
        history,
    });
    len
}

/// Steps the live firefly meadow forward by `steps` ticks of `dt` seconds while
/// applying updated coupling, visibility, adaptation, torch, and occluder
/// controls.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn rhythms_fireflies_live_step(
    epsilon: f64,
    visibility_radius: f64,
    adaptation_rate: f64,
    torch_enabled: i32,
    torch_period: f64,
    occluder_enabled: i32,
    steps: usize,
    dt: f64,
) -> i32 {
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let Some(live) = LIVE_FIREFLIES.as_mut() else {
        return set_error_msg("live firefly swarm not initialised");
    };
    live.swarm.apply(SwarmInput::SetEpsilon(epsilon));
    let target_r = if visibility_radius <= 0.0 || visibility_radius >= live.field_size * 1.45 {
        f64::INFINITY
    } else {
        visibility_radius
    };
    if (target_r - live.last_radius).abs() > 1e-9
        || (target_r.is_infinite() != live.last_radius.is_infinite())
    {
        live.swarm.apply(SwarmInput::SetVisibilityRadius(target_r));
        live.last_radius = target_r;
    }
    live.swarm
        .apply(SwarmInput::SetAdaptationRate(adaptation_rate));

    let want_torch = torch_enabled != 0;
    if want_torch {
        if live.swarm.leds().is_empty() {
            let _ = live.swarm.add_led(torch_period);
        } else {
            live.swarm.apply(SwarmInput::SetLedEnabled {
                index: 0,
                enabled: true,
            });
            live.swarm.apply(SwarmInput::SetLedPeriod {
                index: 0,
                period_s: torch_period,
            });
        }
    } else if !live.swarm.leds().is_empty() {
        live.swarm.apply(SwarmInput::SetLedEnabled {
            index: 0,
            enabled: false,
        });
    }

    let want_occ = occluder_enabled != 0;
    if want_occ != live.last_occluder {
        live.swarm.clear_occluders();
        if want_occ {
            live.swarm.add_occluder(meadow_wall(live.field_size));
        }
        live.last_occluder = want_occ;
    }

    let clamped = steps.min(600);
    for _ in 0..clamped {
        live.swarm.step(Seconds(dt));
    }
    live.history.push(sample_history_row(&live.swarm));
    if live.history.len() > 240 {
        let excess = live.history.len() - 240;
        live.history.drain(0..excess);
    }
    pack_fireflies(&live.swarm, live.field_size, &live.history)
}

/// Triggers an immediate manual torch flash across the live firefly meadow.
#[no_mangle]
pub unsafe extern "C" fn rhythms_fireflies_torch_pulse(strength: f64, dt: f64) -> i32 {
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let Some(live) = LIVE_FIREFLIES.as_mut() else {
        return set_error_msg("live firefly swarm not initialised");
    };
    let pulse_strength = if strength.is_finite() && strength > 0.0 {
        strength
    } else {
        0.12
    };
    live.swarm.flash_torch(None, pulse_strength);
    live.swarm.step(Seconds(dt));
    live.history.push(sample_history_row(&live.swarm));
    if live.history.len() > 240 {
        let excess = live.history.len() - 240;
        live.history.drain(0..excess);
    }
    pack_fireflies(&live.swarm, live.field_size, &live.history)
}
