//! Deterministic sample-bank synthesis for footsteps, clock ticks, and curtain
//! rustle grains.

use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_core::Rng;
use simbiguity_math::float::{cos, exp, sin_cos};

use crate::contact::{strike, Collision, Hit};
use crate::error::AudioError;
use crate::modal::{modes, Ends, Shape, Solid};
use crate::SAMPLE_RATE;

const FOOTSTEP_SECONDS: f64 = 0.16;
const CLOCK_SECONDS: f64 = 0.05;
const RUSTLE_SECONDS: f64 = 0.25;

/// Synthesizes one deterministic footstep variant for catalog material `mat_id`
/// using Hertz contact (`leather` heel striking the floor solid) driving a
/// floorboard/slab plate's modal resonances.
pub(super) fn synth_footstep(
    mat_id: &str,
    seed: u64,
    mat_idx: u16,
    variant: usize,
) -> Result<Vec<f32>, AudioError> {
    let mut rng = Rng::with_stream(
        seed ^ (u64::from(mat_idx).wrapping_mul(0x9e37_79b9)),
        0x666f_6f74_u64.wrapping_add(variant as u64),
    );
    let heel = Solid::from_catalog("leather")?;
    let floor_solid = Solid::from_catalog(mat_id).unwrap_or(Solid::from_catalog("oak")?);
    // Soft floor coverings (carpet pile, rubber) rest over the wooden subfloor:
    // Hertz contact sees the soft covering (lengthening τ and filtering highs),
    // while the subfloor plate provides the audible low-frequency thud modes.
    let mode_solid = if floor_solid.youngs_modulus < 1.0e8 {
        Solid::from_catalog("oak")?
    } else {
        floor_solid
    };
    let u = rng.range(0.22, 0.78);
    let v = rng.range(0.25, 0.75);
    let shape = Shape::Plate {
        width: 0.85,
        depth: 0.22,
        thickness: 0.024,
    };
    let floor_modes = modes(&shape, &mode_solid, [u, v], 18)?;

    let mass = rng.range(0.055, 0.068);
    let radius = rng.range(0.011, 0.014);
    let speed = rng.range(0.82, 0.98);
    let collision = Collision {
        mass,
        radius,
        speed,
        striker: heel,
        struck: floor_solid,
    };
    let tau = collision.contact_time()?;
    let hit = Hit {
        impulse: mass * speed * 1.15,
        contact_time: tau,
    };
    let mut samples = strike(&floor_modes, &hit, FOOTSTEP_SECONDS, SAMPLE_RATE)?;
    let fade = ((0.010 * SAMPLE_RATE) as usize).min(samples.len());
    let start = samples.len().saturating_sub(fade);
    for (i, s) in samples[start..].iter_mut().enumerate() {
        let t = 1.0 - (i as f32 / fade.max(1) as f32);
        *s *= t;
    }
    Ok(samples)
}

/// Synthesizes a sharp brass clock escapement tick.
pub(super) fn synth_clock_tick() -> Result<Vec<f32>, AudioError> {
    let brass = Solid::from_catalog("brass")?;
    let shape = Shape::Bar {
        length: 0.032,
        thickness: 0.0022,
        ends: Ends::Clamped,
    };
    let clock_modes = modes(&shape, &brass, [0.85, 0.0], 8)?;
    let hit = Hit {
        impulse: 0.05,
        contact_time: 7.0e-5,
    };
    let mut samples = strike(&clock_modes, &hit, CLOCK_SECONDS, SAMPLE_RATE)?;
    for (i, s) in samples.iter_mut().enumerate() {
        let t = i as f64 / SAMPLE_RATE;
        *s = (f64::from(*s) * exp(-t / 0.008)) as f32;
    }
    normalize_peak(&mut samples, 0.85);
    Ok(samples)
}

/// Synthesizes a 0.25 s seeded band-limited linen curtain rustle grain.
pub(super) fn synth_curtain_rustle(seed: u64) -> Vec<f32> {
    let n = (RUSTLE_SECONDS * SAMPLE_RATE) as usize;
    let mut rng = Rng::with_stream(seed, 0x7275_7374);

    // 2nd-order constant-0-dB-peak bandpass centred at 2.2 kHz (Q = 1.2) for
    // woven linen fibre friction rustle.
    let centre = 2_200.0;
    let q = 1.2;
    let w0 = 2.0 * PI * centre / SAMPLE_RATE;
    let (s, c) = sin_cos(w0);
    let alpha = s / (2.0 * q);
    let a0 = 1.0 + alpha;
    let b0 = alpha / a0;
    let b2 = -alpha / a0;
    let a1 = -2.0 * c / a0;
    let a2 = (1.0 - alpha) / a0;

    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let mut out = Vec::with_capacity(n);
    let inv_n = 1.0 / n.max(1) as f64;
    for i in 0..n {
        let x = rng.range(-1.0, 1.0);
        let y = b0 * x + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1;
        x1 = x;
        y2 = y1;
        y1 = y;
        let win = 0.5 * (1.0 - cos(2.0 * PI * (i as f64) * inv_n));
        out.push((y * win) as f32);
    }
    normalize_peak(&mut out, 0.5);
    out
}

fn normalize_peak(samples: &mut [f32], target: f32) {
    let peak = samples.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
    if peak > 0.0 {
        let scale = target / peak;
        for s in samples.iter_mut() {
            *s *= scale;
        }
    }
}
