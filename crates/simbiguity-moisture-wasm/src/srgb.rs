//! Linear-to-sRGB 8-bit encoder for dynamic moisture PBR textures.

use simbiguity_math::float;

/// Converts a linear light component (`0..=1`) to an sRGB-encoded `u8` using
/// the IEC 61966-2-1 transfer function.
#[inline]
pub(crate) fn linear_to_srgb_u8(linear: f64) -> u8 {
    if linear <= 0.0 || linear.is_nan() {
        return 0;
    }
    if linear >= 1.0 {
        return 255;
    }
    let s = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * float::powf(linear, 1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_srgb_u8(linear: f64) -> u8 {
        let c = linear.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    }

    /// Out-of-range and NaN linear values clamp cleanly to 0 or 255.
    #[test]
    fn linear_to_srgb_u8_clamps_bounds_and_nan() {
        assert_eq!(linear_to_srgb_u8(f64::NAN), 0);
        assert_eq!(linear_to_srgb_u8(f64::NEG_INFINITY), 0);
        assert_eq!(linear_to_srgb_u8(-0.25), 0);
        assert_eq!(linear_to_srgb_u8(0.0), 0);
        assert_eq!(linear_to_srgb_u8(1.0), 255);
        assert_eq!(linear_to_srgb_u8(2.5), 255);
    }

    /// Encoder matches the standard `f64::powf` sRGB curve across the linear
    /// toe, knee transition, and 10,000 dense samples over `[0, 1]`.
    #[test]
    fn linear_to_srgb_u8_matches_powf_reference_exactly() {
        for sample in [0.0001, 0.003_130_7, 0.003_130_8, 0.003_130_9, 0.18, 0.5] {
            assert_eq!(linear_to_srgb_u8(sample), reference_srgb_u8(sample));
        }
        for i in 0..=10_000usize {
            let lin = i as f64 / 10_000.0;
            assert_eq!(
                linear_to_srgb_u8(lin),
                reference_srgb_u8(lin),
                "mismatch at linear={lin}"
            );
        }
    }
}
