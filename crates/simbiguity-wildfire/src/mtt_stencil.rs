//! 48-neighbor coprime MTT stencil offsets, precomputed unit ray geometry, and
//! supercover firebreak clearance checks.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::stencil::{gradient_2d, Halo};

/// 48-neighbor coprime stencil `(dx, dz)` within Chebyshev radius 4.
///
/// Covers angles `0°, 14.0°, 18.4°, 26.6°, 33.7°, 36.9°, 45.0°` in every
/// octant (maximum angular gap 14.0°), eliminating teardrop facet artifacts on
/// elongated wind-driven Anderson (1983) ellipses (`LB > 3`) and keeping
/// still-air circles isotropic within ~1%.
pub(crate) const STENCIL_48: [(i32, i32); 48] = [
    // Radius 1 (8)
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
    // Radius 2 coprime (8)
    (2, 1),
    (2, -1),
    (-2, 1),
    (-2, -1),
    (1, 2),
    (1, -2),
    (-1, 2),
    (-1, -2),
    // Radius 3 coprime (16)
    (3, 1),
    (3, -1),
    (-3, 1),
    (-3, -1),
    (1, 3),
    (1, -3),
    (-1, 3),
    (-1, -3),
    (3, 2),
    (3, -2),
    (-3, 2),
    (-3, -2),
    (2, 3),
    (2, -3),
    (-2, 3),
    (-2, -3),
    // Radius 4 coprime (16)
    (4, 1),
    (4, -1),
    (-4, 1),
    (-4, -1),
    (1, 4),
    (1, -4),
    (-1, 4),
    (-1, -4),
    (4, 3),
    (4, -3),
    (-4, 3),
    (-4, -3),
    (3, 4),
    (3, -4),
    (-3, 4),
    (-3, -4),
];

/// Precomputed `(ux, uz, horiz_cells)` for every ray of [`STENCIL_48`].
pub(crate) const STENCIL_UNIT: [(f64, f64, f64); 48] = {
    const S2: f64 = core::f64::consts::SQRT_2;
    const S5: f64 = 2.236_067_977_499_79;
    const S10: f64 = 3.162_277_660_168_379_5;
    const S13: f64 = 3.605_551_275_463_989;
    const S17: f64 = 4.123_105_625_617_661;
    const S25: f64 = 5.0;
    [
        (1.0, 0.0, 1.0),
        (-1.0, 0.0, 1.0),
        (0.0, 1.0, 1.0),
        (0.0, -1.0, 1.0),
        (1.0 / S2, 1.0 / S2, S2),
        (1.0 / S2, -1.0 / S2, S2),
        (-1.0 / S2, 1.0 / S2, S2),
        (-1.0 / S2, -1.0 / S2, S2),
        (2.0 / S5, 1.0 / S5, S5),
        (2.0 / S5, -1.0 / S5, S5),
        (-2.0 / S5, 1.0 / S5, S5),
        (-2.0 / S5, -1.0 / S5, S5),
        (1.0 / S5, 2.0 / S5, S5),
        (1.0 / S5, -2.0 / S5, S5),
        (-1.0 / S5, 2.0 / S5, S5),
        (-1.0 / S5, -2.0 / S5, S5),
        (3.0 / S10, 1.0 / S10, S10),
        (3.0 / S10, -1.0 / S10, S10),
        (-3.0 / S10, 1.0 / S10, S10),
        (-3.0 / S10, -1.0 / S10, S10),
        (1.0 / S10, 3.0 / S10, S10),
        (1.0 / S10, -3.0 / S10, S10),
        (-1.0 / S10, 3.0 / S10, S10),
        (-1.0 / S10, -3.0 / S10, S10),
        (3.0 / S13, 2.0 / S13, S13),
        (3.0 / S13, -2.0 / S13, S13),
        (-3.0 / S13, 2.0 / S13, S13),
        (-3.0 / S13, -2.0 / S13, S13),
        (2.0 / S13, 3.0 / S13, S13),
        (2.0 / S13, -3.0 / S13, S13),
        (-2.0 / S13, 3.0 / S13, S13),
        (-2.0 / S13, -3.0 / S13, S13),
        (4.0 / S17, 1.0 / S17, S17),
        (4.0 / S17, -1.0 / S17, S17),
        (-4.0 / S17, 1.0 / S17, S17),
        (-4.0 / S17, -1.0 / S17, S17),
        (1.0 / S17, 4.0 / S17, S17),
        (1.0 / S17, -4.0 / S17, S17),
        (-1.0 / S17, 4.0 / S17, S17),
        (-1.0 / S17, -4.0 / S17, S17),
        (4.0 / S25, 3.0 / S25, S25),
        (4.0 / S25, -3.0 / S25, S25),
        (-4.0 / S25, 3.0 / S25, S25),
        (-4.0 / S25, -3.0 / S25, S25),
        (3.0 / S25, 4.0 / S25, S25),
        (3.0 / S25, -4.0 / S25, S25),
        (-3.0 / S25, 4.0 / S25, S25),
        (-3.0 / S25, -4.0 / S25, S25),
    ]
};

/// Checks whether a stencil step `(dx, dz)` from `(col, row)` is blocked by a
/// non-burnable firebreak cell along the supercover segment.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub(crate) fn segment_is_clear(
    width: usize,
    fuel_codes: &[u16],
    col: usize,
    row: usize,
    dx: i32,
    dz: i32,
) -> bool {
    let ax = dx.abs();
    let az = dz.abs();
    if ax + az <= 1 {
        return true;
    }
    if ax == 1 && az == 1 {
        let c1 = (col as i32 + dx) as usize;
        let r1 = (row as i32 + dz) as usize;
        return fuel_codes[row * width + c1] != 0 || fuel_codes[r1 * width + col] != 0;
    }
    let steps = ax.max(az) * 2;
    let c0 = col as f64 + 0.5;
    let r0 = row as f64 + 0.5;
    let dxf = dx as f64;
    let dzf = dz as f64;
    let inv_steps = 1.0 / (steps as f64);
    for s in 1..steps {
        let t = (s as f64) * inv_steps;
        let mc = (c0 + dxf * t) as usize;
        let mr = (r0 + dzf * t) as usize;
        if fuel_codes[mr * width + mc] == 0 {
            return false;
        }
    }
    true
}

/// Computes central-difference terrain slope gradient `(dh/dx, dh/dz)` for
/// every cell in a `width × height` heightfield using [`gradient_2d`].
pub(crate) fn compute_gradients(
    width: usize,
    height: usize,
    cell_size_m: f64,
    heights: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let n = width * height;
    let mut dh_dx = vec![0.0; n];
    let mut dh_dz = vec![0.0; n];
    let inv_dx = 1.0 / cell_size_m;
    if simbiguity_math::stencil::HAS_HW_SIMD {
        gradient_2d(
            heights,
            &mut dh_dx,
            &mut dh_dz,
            width,
            height,
            inv_dx,
            Halo::CLAMP,
        );
    } else {
        for row in 0..height {
            let r_prev = row.saturating_sub(1);
            let r_next = (row + 1).min(height - 1);
            let dz_span = (r_next - r_prev) as f64;
            for col in 0..width {
                let c_prev = col.saturating_sub(1);
                let c_next = (col + 1).min(width - 1);
                let dx_span = (c_next - c_prev) as f64;
                let idx = row * width + col;
                if dx_span > 0.0 {
                    dh_dx[idx] = (heights[row * width + c_next] - heights[row * width + c_prev])
                        * (inv_dx / dx_span);
                }
                if dz_span > 0.0 {
                    dh_dz[idx] = (heights[r_next * width + col] - heights[r_prev * width + col])
                        * (inv_dx / dz_span);
                }
            }
        }
    }
    (dh_dx, dh_dz)
}

#[cfg(test)]
mod tests {
    use simbiguity_math::float::sqrt;

    use super::{STENCIL_48, STENCIL_UNIT};

    /// Verifies precomputed `STENCIL_UNIT` matches dynamic `sqrt(dx^2 + dz^2)`
    /// division bit-for-bit across all 48 stencil rays.
    #[test]
    fn stencil_unit_matches_dynamic_sqrt_bit_for_bit() {
        for (k, &(dx, dz)) in STENCIL_48.iter().enumerate() {
            let horiz = sqrt((dx * dx + dz * dz) as f64);
            let ux = (dx as f64) / horiz;
            let uz = (dz as f64) / horiz;
            let (tx, tz, th) = STENCIL_UNIT[k];
            assert_eq!(ux.to_bits(), tx.to_bits(), "ux mismatch at ray {k}");
            assert_eq!(uz.to_bits(), tz.to_bits(), "uz mismatch at ray {k}");
            assert_eq!(horiz.to_bits(), th.to_bits(), "horiz mismatch at ray {k}");
        }
    }
}
