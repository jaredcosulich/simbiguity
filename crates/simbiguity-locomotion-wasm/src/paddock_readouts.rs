//! Allocation-light JSON readout encoder, footfall history sampler, and
//! deterministic FNV-1a state fingerprinting for `PaddockView`.

use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_locomotion::{Animal, Gait, Species};
use simbiguity_math::Vec3;

/// Samples one compact `[time, x, y, speed, c0, c1, c2, c3]` footfall history row.
pub(crate) fn sample_history_row(animal: &Animal) -> [f64; 8] {
    let st = <Animal as Simulation>::state(animal);
    let contacts = animal.foot_contacts();
    let mut c = [0.0; 4];
    for (i, fc) in contacts.iter().enumerate().take(4) {
        c[i] = if fc.in_contact { 1.0 } else { 0.0 };
    }
    [
        st.time,
        st.position.x,
        st.position.y,
        st.speed,
        c[0],
        c[1],
        c[2],
        c[3],
    ]
}

/// Encodes the paddock readout telemetry and rolling footfall history into `out`
/// without pulling in `core::fmt::float` formatting bloat.
#[allow(clippy::too_many_arguments)]
pub(crate) fn format_readouts_json(
    out: &mut String,
    animal: &Animal,
    species: Species,
    terrain_kind: u32,
    active_puffs: usize,
    follow: bool,
    history: &[[f64; 8]],
) -> usize {
    let st = <Animal as Simulation>::state(animal);
    let plan = animal.body_plan();
    let contacts = animal.foot_contacts();

    out.clear();
    out.push_str("{\"species\":\"");
    out.push_str(species_slug(species));
    out.push_str("\",\"gait\":\"");
    out.push_str(gait_slug(st.gait));
    out.push('"');
    push_f64_field(out, "time", st.time, 3);
    push_f64_field(out, "speed", st.speed, 3);
    push_f64_field(out, "targetSpeed", st.target_speed, 3);
    push_f64_field(out, "maxSpeed", plan.max_speed_m_s, 2);
    push_f64_field(out, "froude", st.froude_number, 3);
    push_f64_field(out, "dutyFactor", st.duty_factor, 3);
    push_f64_field(out, "strideFreqHz", st.stride_frequency_hz, 3);
    push_f64_field(out, "legLength", plan.leg_length_m, 3);
    push_f64_field(out, "pitchRad", st.pitch_rad, 4);
    push_f64_field(out, "posX", st.position.x, 3);
    push_f64_field(out, "posY", st.position.y, 3);
    push_u64_field(out, "terrainKind", u64::from(terrain_kind));
    push_u64_field(out, "legCount", st.leg_count as u64);
    push_u64_field(out, "activeDustPuffs", active_puffs as u64);
    out.push_str(if follow {
        ",\"follow\":true"
    } else {
        ",\"follow\":false"
    });

    out.push_str(",\"legs\":[");
    for (i, fc) in contacts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"inContact\":");
        out.push_str(if fc.in_contact { "true" } else { "false" });
        push_f64_field(out, "phase", fc.phase, 3);
        push_f64_field(out, "compression", fc.spring_compression, 4);
        out.push('}');
    }

    out.push_str("],\"history\":[");
    for (i, row) in history.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        push_fixed(out, row[0], 3);
        out.push(',');
        push_fixed(out, row[1], 3);
        out.push(',');
        push_fixed(out, row[2], 3);
        out.push(',');
        push_fixed(out, row[3], 2);
        for c in 0..st.leg_count.min(4) {
            out.push(',');
            out.push(if row[4 + c] >= 0.5 { '1' } else { '0' });
        }
        out.push(']');
    }
    out.push_str("]}");
    out.len()
}

/// Computes a deterministic 64-bit FNV-1a fingerprint over animal pose, leg joints,
/// dust puff count, and chase camera target.
pub(crate) fn compute_fingerprint(animal: &Animal, total_puffs: u64, cam_target: Vec3) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bits: u64| {
        for b in bits.to_le_bytes() {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let st = <Animal as Simulation>::state(animal);
    mix(&mut h, st.time.to_bits());
    mix(&mut h, st.position.x.to_bits());
    mix(&mut h, st.position.y.to_bits());
    mix(&mut h, st.position.z.to_bits());
    mix(&mut h, st.speed.to_bits());
    mix(&mut h, st.froude_number.to_bits());
    mix(&mut h, st.pitch_rad.to_bits());
    mix(&mut h, total_puffs);
    mix(&mut h, cam_target.x.to_bits());
    mix(&mut h, cam_target.y.to_bits());
    mix(&mut h, cam_target.z.to_bits());
    for a in animal.leg_angles() {
        mix(&mut h, a.hip_position.x.to_bits());
        mix(&mut h, a.knee_position.y.to_bits());
        mix(&mut h, a.foot_position.x.to_bits());
        mix(&mut h, a.foot_position.y.to_bits());
    }
    h
}

fn species_slug(species: Species) -> &'static str {
    match species {
        Species::Human => "human",
        Species::Dog => "dog",
        Species::Horse => "horse",
        Species::Cat => "cat",
    }
}

fn gait_slug(gait: Gait) -> &'static str {
    match gait {
        Gait::Walk => "walk",
        Gait::Run => "run",
        Gait::Trot => "trot",
        Gait::Pace => "pace",
        Gait::Canter => "canter",
        Gait::Gallop => "gallop",
    }
}

#[inline(never)]
fn push_f64_field(out: &mut String, key: &str, val: f64, decimals: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, val, decimals);
}

#[inline(never)]
fn push_u64_field(out: &mut String, key: &str, val: u64) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_u64(out, val);
}

#[inline(never)]
fn push_u64(out: &mut String, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if v == 0 {
        out.push('0');
        return;
    }
    while v > 0 {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

#[inline(never)]
fn push_fixed(out: &mut String, val: f64, decimals: u32) {
    if !val.is_finite() {
        out.push('0');
        return;
    }
    let neg = val < 0.0;
    let abs_v = if neg { -val } else { val };
    let scale = match decimals {
        0 => 1u64,
        1 => 10,
        2 => 100,
        3 => 1_000,
        _ => 10_000,
    };
    let scaled = (abs_v * (scale as f64) + 0.5) as u64;
    if neg && scaled > 0 {
        out.push('-');
    }
    let int_part = scaled / scale;
    let frac_part = scaled % scale;
    push_u64(out, int_part);
    if decimals > 0 {
        out.push('.');
        let mut div = scale / 10;
        while div > 0 {
            let d = (frac_part / div) % 10;
            out.push((b'0' + d as u8) as char);
            div /= 10;
        }
    }
}
