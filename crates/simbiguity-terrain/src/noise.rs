//! Deterministic 2D value noise and fractional Brownian motion (fBm) for
//! seeding initial uplift and micro-relief perturbations.
//!
//! Presentation-layer `simbiguity-texture` cannot be imported by an engine, so
//! `simbiguity-terrain` implements its own tiny, zero-dependency value noise
//! built purely on integer hashing and `simbiguity_math::float`.

use simbiguity_math::float;

/// Deterministic 2D hash mapping integer lattice coordinates `(ix, iz)` and a
/// 64-bit `seed` to a uniform value in `[0.0, 1.0)`.
#[inline]
pub fn hash_2d(ix: i64, iz: i64, seed: u64) -> f64 {
    let mut h = (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (iz as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ seed.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    ((h >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

/// Smoothstep 2D value noise in `[0.0, 1.0]` at continuous coordinates `(x, z)`.
pub fn value_noise_2d(x: f64, z: f64, seed: u64) -> f64 {
    let ix = float::floor(x) as i64;
    let iz = float::floor(z) as i64;
    let fx = x - ix as f64;
    let fz = z - iz as f64;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uz = fz * fz * (3.0 - 2.0 * fz);

    let a = hash_2d(ix, iz, seed);
    let b = hash_2d(ix + 1, iz, seed);
    let c = hash_2d(ix, iz + 1, seed);
    let d = hash_2d(ix + 1, iz + 1, seed);

    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uz
}

/// Deterministic multi-octave fractional Brownian motion in `[0.0, 1.0]`.
pub fn fbm_2d(x: f64, z: f64, octaves: u32, seed: u64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    let count = octaves.max(1);
    for o in 0..count {
        let s = seed.wrapping_add(u64::from(o).wrapping_mul(0x517C_C1B7_2722_0A95));
        sum += amp * value_noise_2d(x * freq, z * freq, s);
        norm += amp;
        freq *= 2.03;
        amp *= 0.5;
    }
    if norm > 0.0 {
        sum / norm
    } else {
        0.0
    }
}
