//! Deterministic procedural noise, capillary ripple fields, and sRGB / linear
//! byte encoding helpers for coastal PBR texture baking and sea-spray jitter.

use simbiguity_math::float::powf;

/// Deterministic pseudo-random hash in `0..1` for subtle sand/spray variation.
#[inline]
pub(crate) fn hash01(ix: u32, iz: u32, salt: u32) -> f64 {
    let mut x = ix
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(iz.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(salt.wrapping_mul(0xC2B2_AE35));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    f64::from(x) / 4_294_967_296.0
}

/// Linear `0..=1` channel to sRGB byte.
#[inline]
pub(crate) fn linear_to_srgb_u8(v: f64) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * powf(c, 1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Linear `0..=1` scalar to linear byte.
#[inline]
pub(crate) fn lin_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Smooth deterministic 2D value noise in `0..1` for organic sand grain and foam lace.
#[inline]
pub(crate) fn value_noise(x: f64, y: f64) -> f64 {
    let xi = x.floor();
    let yi = y.floor();
    let xf = x - xi;
    let yf = y - yi;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);

    let h = |ix: i32, iy: i32| -> f64 {
        let mut n = (ix as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add((iy as u32).wrapping_mul(668_265_263));
        n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        n ^= n >> 16;
        f64::from(n & 0xFFFF) / 65535.0
    };

    let ix = xi as i32;
    let iy = yi as i32;
    let a = h(ix, iy);
    let b = h(ix + 1, iy);
    let c = h(ix, iy + 1);
    let d = h(ix + 1, iy + 1);
    let top = a + (b - a) * u;
    let bot = c + (d - c) * u;
    top + (bot - top) * v
}

/// Two-octave fractal noise in `0..1` for lacy aerated whitewater foam.
#[inline]
pub(crate) fn fbm2(x: f64, y: f64) -> f64 {
    0.65 * value_noise(x, y) + 0.35 * value_noise(x * 2.13 + 17.3, y * 2.17 - 9.1)
}

/// Smooth organic capillary wave field (non-axis-aligned rotated value noise)
/// avoiding periodic grid/waffle specular aliasing.
#[inline]
pub(crate) fn capillary_height(x: f64, z: f64, time: f64) -> f64 {
    let rx = x * 0.866 + z * 0.500 - time * 0.65;
    let rz = -x * 0.500 + z * 0.866 + time * 0.35;
    let n1 = value_noise(rx * 0.55, rz * 0.55);
    let n2 = value_noise(rx * 1.25 + 11.4, rz * 1.25 - 6.7);
    0.65 * n1 + 0.35 * n2
}
