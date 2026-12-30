//! Allocation-light JSON readout formatting (avoiding `core::fmt::float` in WASM)
//! and deterministic 64-bit FNV-1a fingerprinting for the firefly meadow.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::determinism::Fingerprint;
use simbiguity_core::Simulation;
use simbiguity_rhythms::Swarm;
use simbiguity_sky::night::NightSky;

use crate::presets::PresetKind;

/// Maximum rolling history samples kept for the 2D order chart.
pub(crate) const HISTORY_CAPACITY: usize = 240;

/// Fixed-capacity O(1) ring buffer of `[t, r, flash_frac, mean_freq_hz]` rows.
///
/// Pre-allocates `HISTORY_CAPACITY` slots once so warm `advance` calls push
/// without shifting elements or growing the backing buffer.
pub(crate) struct HistoryRing {
    buf: Vec<[f64; 4]>,
    head: usize,
}

impl HistoryRing {
    /// Creates an empty ring buffer with `HISTORY_CAPACITY` pre-allocated slots.
    pub(crate) fn new() -> Self {
        Self {
            buf: Vec::with_capacity(HISTORY_CAPACITY),
            head: 0,
        }
    }

    /// Appends one history row, overwriting the oldest entry in O(1) once full.
    #[inline]
    pub(crate) fn push(&mut self, row: [f64; 4]) {
        if self.buf.len() < HISTORY_CAPACITY {
            self.buf.push(row);
        } else {
            self.buf[self.head] = row;
            self.head += 1;
            if self.head == HISTORY_CAPACITY {
                self.head = 0;
            }
        }
    }

    /// Returns the stored rows in chronological order as two contiguous slices.
    #[inline]
    pub(crate) fn as_slices(&self) -> (&[[f64; 4]], &[[f64; 4]]) {
        if self.head == 0 || self.buf.len() < HISTORY_CAPACITY {
            (&self.buf, &[])
        } else {
            (&self.buf[self.head..], &self.buf[..self.head])
        }
    }
}

/// Samples one `[time, r, flash_frac, mean_freq_hz]` history row from `swarm`.
pub(crate) fn sample_history(swarm: &Swarm) -> [f64; 4] {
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

/// Writes the UTF-8 JSON telemetry payload into `out` and returns its byte length.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_readouts_json(
    out: &mut String,
    preset: PresetKind,
    swarm: &Swarm,
    firelights: usize,
    ev100: f64,
    eye_level: bool,
    night_jd: f64,
    night: &NightSky,
    history: &HistoryRing,
) -> usize {
    let order = swarm.order();
    let mean_freq = swarm.mean_frequency_hz();
    let flashes = swarm.flashes();
    let lit = flashes.iter().filter(|&&f| f > 0.25).count();
    let moon_illum = night.moon.phase.illuminated_fraction;
    let moon_alt = night.moon.apparent_altitude;
    let moon_lux = night.horizontal_lux();
    let color_temp = night.moonlight.color_temperature;

    out.clear();
    out.push_str("{\"preset\":\"");
    out.push_str(preset.slug());
    out.push('"');
    push_f64_field(out, "time", swarm.state().time, 3);
    push_f64_field(out, "r", order.r, 4);
    push_f64_field(out, "psi", order.psi, 4);
    push_f64_field(out, "meanFreqHz", mean_freq, 4);
    push_usize_field(out, "lit", lit);
    push_usize_field(out, "count", flashes.len());
    push_usize_field(out, "firelights", firelights);
    push_f64_field(out, "ev100", ev100, 2);
    out.push_str(if eye_level {
        ",\"eyeLevel\":true"
    } else {
        ",\"eyeLevel\":false"
    });
    push_f64_field(out, "nightJd", night_jd, 4);
    push_f64_field(out, "moonLux", moon_lux, 4);
    push_f64_field(out, "moonAltDeg", moon_alt, 1);
    push_f64_field(out, "moonIllum", moon_illum, 3);
    push_f64_field(out, "colorTempK", color_temp, 0);
    out.push_str(",\"history\":[");
    let (first, second) = history.as_slices();
    for (i, row) in first.iter().chain(second.iter()).enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        push_fixed(out, row[0], 2);
        out.push(',');
        push_fixed(out, row[1], 4);
        out.push(',');
        push_fixed(out, row[2], 4);
        out.push(',');
        push_fixed(out, row[3], 4);
        out.push(']');
    }
    out.push_str("]}");
    out.len()
}

#[inline(never)]
fn mix_swarm_slices(fp: &mut Fingerprint, swarm: &Swarm) {
    fp.f64s(swarm.phases());
    fp.f64s(swarm.flashes());
    fp.f64s(swarm.frequencies());
}

/// Mixes swarm count, time, phases, flashes, and frequencies into `fp`.
pub(crate) fn mix_swarm_fingerprint(fp: &mut Fingerprint, swarm: &Swarm) {
    fp.usize(swarm.len());
    fp.f64(swarm.state().time);
    mix_swarm_slices(fp, swarm);
}

/// Deterministic 64-bit FNV-1a fingerprint of the swarm phases, flashes,
/// frequencies, and night-sky illuminance.
#[inline(never)]
pub(crate) fn swarm_fingerprint(swarm: &Swarm, night: &NightSky) -> u64 {
    let mut fp = Fingerprint::new();
    fp.usize(swarm.len());
    fp.f64(swarm.state().time);
    fp.f64(night.horizontal_lux());
    mix_swarm_slices(&mut fp, swarm);
    fp.finish()
}

#[inline(never)]
fn push_f64_field(out: &mut String, key: &str, val: f64, decimals: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, val, decimals);
}

#[inline(never)]
fn push_usize_field(out: &mut String, key: &str, val: usize) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_u64(out, val as u64);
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
    let scale = match decimals {
        0 => 1u64,
        1 => 10,
        2 => 100,
        3 => 1_000,
        _ => 10_000,
    };
    let neg = val < 0.0;
    let abs_v = if neg { -val } else { val };
    let scaled = (abs_v * scale as f64 + 0.5) as u64;
    if neg && scaled > 0 {
        out.push('-');
    }
    let whole = scaled / scale;
    let frac = scaled % scale;
    push_u64(out, whole);
    if decimals > 0 {
        out.push('.');
        let mut div = scale / 10;
        while div > 0 {
            out.push((b'0' + ((frac / div) % 10) as u8) as char);
            div /= 10;
        }
    }
}
