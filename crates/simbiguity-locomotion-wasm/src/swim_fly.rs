//! Swimmer and flapping-bird WebAssembly FFI exports for `simbiguity-locomotion-wasm`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_locomotion::{
    FlightRegime, Flyer, FlyerPreset, LocomotionError, Swimmer, SwimmerPreset, SwimmingMode,
    MIDLINE_POINTS,
};
use simbiguity_math::Vec3;

use crate::{set_error, set_error_msg, write_out_buf};

struct LiveSwimmer {
    swimmer: Swimmer,
    history: Vec<[f64; 4]>,
}

struct LiveFlyer {
    flyer: Flyer,
    history: Vec<[f64; 6]>,
}

static mut LIVE_SWIMMERS: [Option<LiveSwimmer>; 2] = [None, None];
static mut LIVE_FLYER: Option<LiveFlyer> = None;

fn decode_swimmer_preset(code: u32) -> Option<SwimmerPreset> {
    match code {
        0 => Some(SwimmerPreset::Trout),
        1 => Some(SwimmerPreset::Eel),
        2 => Some(SwimmerPreset::Tuna),
        _ => None,
    }
}

fn encode_swimming_mode(mode: SwimmingMode) -> f64 {
    match mode {
        SwimmingMode::Anguilliform => 0.0,
        SwimmingMode::Carangiform => 1.0,
        SwimmingMode::Thunniform => 2.0,
    }
}

fn decode_flyer_preset(code: u32) -> Option<FlyerPreset> {
    match code {
        0 => Some(FlyerPreset::Pigeon),
        1 => Some(FlyerPreset::Gull),
        2 => Some(FlyerPreset::Hummingbird),
        _ => None,
    }
}

fn encode_flight_regime(regime: FlightRegime) -> f64 {
    match regime {
        FlightRegime::Takeoff => 0.0,
        FlightRegime::Cruise => 1.0,
        FlightRegime::Hover => 2.0,
        FlightRegime::Stall => 3.0,
    }
}

fn swim_sample_row(swimmer: &Swimmer) -> [f64; 4] {
    let st = swimmer.state();
    [st.time, st.speed, st.strouhal, st.thrust_n]
}

fn pack_swimmer(swimmer: &Swimmer, history: &[[f64; 4]]) -> i32 {
    let st = swimmer.state();
    let plan = swimmer.plan();
    let mut out = Vec::with_capacity(16 + 3 * MIDLINE_POINTS + 4 * history.len());
    out.push(st.time);
    out.push(st.position.x);
    out.push(st.position.z);
    out.push(st.speed);
    out.push(st.tail_freq_hz);
    out.push(st.tail_amp_m);
    out.push(st.strouhal);
    out.push(st.thrust_n);
    out.push(st.drag_n);
    out.push(st.power_w);
    out.push(st.efficiency);
    out.push(plan.length_m);
    out.push(plan.wavelength_m());
    out.push(encode_swimming_mode(plan.mode));
    out.push(MIDLINE_POINTS as f64);

    for pt in swimmer.midline() {
        out.push(pt.x);
        out.push(pt.y);
    }
    let denom = (MIDLINE_POINTS - 1) as f64;
    for i in 0..MIDLINE_POINTS {
        out.push(plan.envelope((i as f64) / denom));
    }

    out.push(history.len() as f64);
    for row in history {
        out.extend_from_slice(row);
    }
    write_out_buf(out)
}

fn fly_sample_row(flyer: &Flyer) -> [f64; 6] {
    let st = flyer.state();
    [
        st.time,
        st.position.x,
        st.position.y,
        st.airspeed,
        st.lift_n,
        encode_flight_regime(st.regime),
    ]
}

fn pack_flyer(flyer: &Flyer, history: &[[f64; 6]]) -> i32 {
    let st = flyer.state();
    let plan = flyer.plan();
    let wa = st.wing_angles;
    let mut out = Vec::with_capacity(26 + 6 * history.len());
    out.push(st.time);
    out.push(st.position.x);
    out.push(st.position.y);
    out.push(st.velocity.x);
    out.push(st.velocity.y);
    out.push(st.airspeed);
    out.push(st.target_speed);
    out.push(flyer.minimum_speed());
    out.push(flyer.wingbeat_frequency());
    out.push(st.wingbeat_hz);
    out.push(flyer.wing_loading());
    out.push(plan.wingspan_m);
    out.push(plan.mass_kg);
    out.push(st.body_pitch_rad);
    out.push(st.lift_n);
    out.push(st.drag_n);
    out.push(st.thrust_n);
    out.push(st.power_w);
    out.push(encode_flight_regime(st.regime));
    out.push(if st.stalled { 1.0 } else { 0.0 });
    out.push(wa.flap_rad);
    out.push(wa.pitch_rad);
    out.push(wa.sweep_rad);
    out.push(wa.fold);
    out.push(wa.phase);

    out.push(history.len() as f64);
    for row in history {
        out.extend_from_slice(row);
    }
    write_out_buf(out)
}

/// Evaluates an undulating swimmer (`0` = trout, `1` = eel, `2` = tuna) for `duration` seconds.
///
/// Negative `freq_hz` or `amp_m` uses the preset's nominal cruising values.
#[no_mangle]
pub unsafe extern "C" fn locomotion_swim_eval(
    preset: u32,
    freq_hz: f64,
    amp_m: f64,
    duration: f64,
    dt: f64,
    seed: u64,
) -> i32 {
    let Some(pr) = decode_swimmer_preset(preset) else {
        return set_error_msg("unknown swimmer preset code");
    };
    if !duration.is_finite() || duration < 0.0 {
        return set_error(LocomotionError::InvalidParameter {
            name: "duration",
            value: duration,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let mut swimmer = Swimmer::with_seed(pr, seed);
    let plan = *swimmer.plan();
    let f = if freq_hz.is_finite() && freq_hz >= 0.0 {
        freq_hz
    } else {
        plan.cruise_freq_hz
    };
    let a = if amp_m.is_finite() && amp_m >= 0.0 {
        amp_m
    } else {
        plan.cruise_amp_m
    };
    swimmer.set_tail_beat(f, a);

    let total_steps = ((duration / dt).round().max(0.0) as usize).min(12_000);
    let mut history = Vec::with_capacity(140);
    if total_steps == 0 {
        history.push(swim_sample_row(&swimmer));
    }
    for _ in 0..total_steps {
        swimmer.step(Seconds(dt));
        history.push(swim_sample_row(&swimmer));
    }
    if history.len() > 140 {
        let mut thinned = Vec::with_capacity(140);
        let last = history.len() - 1;
        for k in 0..140 {
            thinned.push(history[(k * last) / 139]);
        }
        history = thinned;
    }
    pack_swimmer(&swimmer, &history)
}

/// Initialises a live-stepping swimmer in slot `0` or `1` and writes its warmed-up snapshot.
#[no_mangle]
pub unsafe extern "C" fn locomotion_swim_live_init(
    slot: u32,
    preset: u32,
    freq_hz: f64,
    amp_m: f64,
    seed: u64,
) -> i32 {
    if slot >= 2 {
        return set_error_msg("swimmer slot must be 0 or 1");
    }
    let Some(pr) = decode_swimmer_preset(preset) else {
        return set_error_msg("unknown swimmer preset code");
    };
    let mut swimmer = Swimmer::with_seed(pr, seed);
    let plan = *swimmer.plan();
    let f = if freq_hz.is_finite() && freq_hz >= 0.0 {
        freq_hz
    } else {
        plan.cruise_freq_hz
    };
    let a = if amp_m.is_finite() && amp_m >= 0.0 {
        amp_m
    } else {
        plan.cruise_amp_m
    };
    swimmer.set_tail_beat(f, a);
    let mut history = Vec::with_capacity(120);
    let dt = 1.0 / 60.0;
    for _ in 0..120 {
        swimmer.step(Seconds(dt));
        history.push(swim_sample_row(&swimmer));
    }
    let len = pack_swimmer(&swimmer, &history);
    LIVE_SWIMMERS[slot as usize] = Some(LiveSwimmer { swimmer, history });
    len
}

/// Steps a live swimmer in slot `0` or `1` forward by `steps` ticks of `dt` seconds.
#[no_mangle]
pub unsafe extern "C" fn locomotion_swim_live_step(
    slot: u32,
    freq_hz: f64,
    amp_m: f64,
    steps: usize,
    dt: f64,
) -> i32 {
    if slot >= 2 {
        return set_error_msg("swimmer slot must be 0 or 1");
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let Some(live) = LIVE_SWIMMERS[slot as usize].as_mut() else {
        return set_error_msg("live swimmer not initialised");
    };
    if freq_hz.is_finite() && freq_hz >= 0.0 && amp_m.is_finite() && amp_m >= 0.0 {
        live.swimmer.set_tail_beat(freq_hz, amp_m);
    }
    let clamped = steps.min(240);
    for _ in 0..clamped {
        live.swimmer.step(Seconds(dt));
        live.history.push(swim_sample_row(&live.swimmer));
    }
    if live.history.len() > 120 {
        let excess = live.history.len() - 120;
        live.history.drain(0..excess);
    }
    pack_swimmer(&live.swimmer, &live.history)
}

/// Evaluates a flapping bird (`0` = pigeon, `1` = gull, `2` = hummingbird).
///
/// `mode`: `0` = steady/target speed, `1` = takeoff climb, `2` = scripted takeoff → cruise → stall sequence.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn locomotion_fly_eval(
    preset: u32,
    mode: u32,
    target_speed: f64,
    throttle: f64,
    duration: f64,
    dt: f64,
    seed: u64,
) -> i32 {
    let Some(pr) = decode_flyer_preset(preset) else {
        return set_error_msg("unknown flyer preset code");
    };
    if !duration.is_finite() || duration < 0.0 {
        return set_error(LocomotionError::InvalidParameter {
            name: "duration",
            value: duration,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let mut flyer = Flyer::with_seed(pr, seed);
    let plan = *flyer.plan();
    if mode == 1 || mode == 2 {
        flyer.start_takeoff();
    } else {
        if target_speed.is_finite() && target_speed >= 0.0 {
            flyer.set_target_speed(target_speed);
        }
        if throttle.is_finite() && throttle >= 0.0 {
            flyer.set_throttle(throttle);
        }
        if !plan.can_hover && target_speed.is_finite() && target_speed < flyer.minimum_speed() {
            flyer.set_position(Vec3::new(0.0, 12.0, 0.0));
            flyer.set_velocity(Vec3::new(flyer.minimum_speed() + 1.5, 0.0, 0.0));
        }
    }

    let total_steps = ((duration / dt).round().max(0.0) as usize).min(12_000);
    let mut history = Vec::with_capacity(160);
    if total_steps == 0 {
        history.push(fly_sample_row(&flyer));
    }
    for s in 0..total_steps {
        if mode == 2 && total_steps > 0 {
            let frac = (s as f64) / (total_steps as f64);
            if frac < 0.34 {
                flyer.set_target_speed(plan.cruise_speed_m_s);
                flyer.set_throttle(1.35);
            } else if frac < 0.76 {
                flyer.set_target_speed(plan.cruise_speed_m_s);
                flyer.set_throttle(1.0);
            } else {
                flyer.set_target_speed(0.55 * flyer.minimum_speed());
                flyer.set_throttle(0.65);
            }
        }
        flyer.step(Seconds(dt), Vec3::ZERO);
        history.push(fly_sample_row(&flyer));
    }
    if history.len() > 160 {
        let mut thinned = Vec::with_capacity(160);
        let last = history.len() - 1;
        for k in 0..160 {
            thinned.push(history[(k * last) / 159]);
        }
        history = thinned;
    }
    pack_flyer(&flyer, &history)
}

/// Initialises the live-stepping flapping bird and writes its initial snapshot.
#[no_mangle]
pub unsafe extern "C" fn locomotion_fly_live_init(
    preset: u32,
    mode: u32,
    target_speed: f64,
    throttle: f64,
    seed: u64,
) -> i32 {
    let Some(pr) = decode_flyer_preset(preset) else {
        return set_error_msg("unknown flyer preset code");
    };
    let mut flyer = Flyer::with_seed(pr, seed);
    if mode == 1 || mode == 2 {
        flyer.start_takeoff();
    } else {
        if target_speed.is_finite() && target_speed >= 0.0 {
            flyer.set_target_speed(target_speed);
        }
        if throttle.is_finite() && throttle >= 0.0 {
            flyer.set_throttle(throttle);
        }
    }
    let mut history = Vec::with_capacity(160);
    let dt = 1.0 / 60.0;
    for _ in 0..30 {
        flyer.step(Seconds(dt), Vec3::ZERO);
        history.push(fly_sample_row(&flyer));
    }
    let len = pack_flyer(&flyer, &history);
    LIVE_FLYER = Some(LiveFlyer { flyer, history });
    len
}

/// Steps the live flapping bird forward by `steps` ticks of `dt` seconds.
#[no_mangle]
pub unsafe extern "C" fn locomotion_fly_live_step(
    target_speed: f64,
    throttle: f64,
    steps: usize,
    dt: f64,
) -> i32 {
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let Some(live) = LIVE_FLYER.as_mut() else {
        return set_error_msg("live flyer not initialised");
    };
    if target_speed.is_finite() && target_speed >= 0.0 {
        live.flyer.set_target_speed(target_speed);
    }
    if throttle.is_finite() && throttle >= 0.0 {
        live.flyer.set_throttle(throttle);
    }
    let clamped = steps.min(240);
    for _ in 0..clamped {
        live.flyer.step(Seconds(dt), Vec3::ZERO);
        live.history.push(fly_sample_row(&live.flyer));
    }
    if live.history.len() > 160 {
        let excess = live.history.len() - 160;
        live.history.drain(0..excess);
    }
    pack_flyer(&live.flyer, &live.history)
}
