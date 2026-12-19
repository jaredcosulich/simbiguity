//! Periodic bilinear interpolation and chop-inversion helpers for
//! [`Ocean`](crate::Ocean) and [`OceanF32`](crate::OceanF32).

use simbiguity_math::{float, Vec3};

/// Inverts horizontal chop displacement `p = g + D(g)` via two fixed-point steps.
pub(crate) fn invert_chop(
    n: usize,
    patch_size: f64,
    choppiness: f64,
    disp: &[Vec3],
    x: f64,
    z: f64,
) -> (f64, f64) {
    if choppiness <= 1e-9 {
        return (x, z);
    }
    let mut gx = x;
    let mut gz = z;
    for _ in 0..2 {
        let d = bilerp_vec3(n, patch_size, disp, gx, gz);
        gx = x - d.x;
        gz = z - d.z;
    }
    (gx, gz)
}

pub(crate) fn bilerp_coords(
    n: usize,
    patch_size: f64,
    x: f64,
    z: f64,
) -> (usize, usize, usize, usize, f64, f64) {
    let mask = n - 1;
    let inv_l = (n as f64) / patch_size;
    let fx = x * inv_l;
    let fz = z * inv_l;
    let ix0_f = float::floor(fx);
    let iz0_f = float::floor(fz);
    let tx = fx - ix0_f;
    let tz = fz - iz0_f;
    let ix0 = ((ix0_f as i64).rem_euclid(n as i64)) as usize;
    let iz0 = ((iz0_f as i64).rem_euclid(n as i64)) as usize;
    let ix1 = (ix0 + 1) & mask;
    let iz1 = (iz0 + 1) & mask;
    (ix0, iz0, ix1, iz1, tx, tz)
}

pub(crate) fn bilerp_vec3(n: usize, patch_size: f64, grid: &[Vec3], x: f64, z: f64) -> Vec3 {
    let (ix0, iz0, ix1, iz1, tx, tz) = bilerp_coords(n, patch_size, x, z);
    let c00 = grid[iz0 * n + ix0];
    let c10 = grid[iz0 * n + ix1];
    let c01 = grid[iz1 * n + ix0];
    let c11 = grid[iz1 * n + ix1];
    let a = Vec3::new(
        c00.x + (c10.x - c00.x) * tx,
        c00.y + (c10.y - c00.y) * tx,
        c00.z + (c10.z - c00.z) * tx,
    );
    let b = Vec3::new(
        c01.x + (c11.x - c01.x) * tx,
        c01.y + (c11.y - c01.y) * tx,
        c01.z + (c11.z - c01.z) * tx,
    );
    Vec3::new(
        a.x + (b.x - a.x) * tz,
        a.y + (b.y - a.y) * tz,
        a.z + (b.z - a.z) * tz,
    )
}

pub(crate) fn bilerp_f64(n: usize, patch_size: f64, grid: &[f64], x: f64, z: f64) -> f64 {
    let (ix0, iz0, ix1, iz1, tx, tz) = bilerp_coords(n, patch_size, x, z);
    let c00 = grid[iz0 * n + ix0];
    let c10 = grid[iz0 * n + ix1];
    let c01 = grid[iz1 * n + ix0];
    let c11 = grid[iz1 * n + ix1];
    let a = c00 + (c10 - c00) * tx;
    let b = c01 + (c11 - c01) * tx;
    a + (b - a) * tz
}

/// Bilinearly interpolates a single periodic `f32` grid at `(x, z)`, returning `f64`.
pub(crate) fn bilerp_f32(n: usize, patch_size: f64, grid: &[f32], x: f64, z: f64) -> f64 {
    let (ix0, iz0, ix1, iz1, tx, tz) = bilerp_coords(n, patch_size, x, z);
    let c00 = f64::from(grid[iz0 * n + ix0]);
    let c10 = f64::from(grid[iz0 * n + ix1]);
    let c01 = f64::from(grid[iz1 * n + ix0]);
    let c11 = f64::from(grid[iz1 * n + ix1]);
    let a = c00 + (c10 - c00) * tx;
    let b = c01 + (c11 - c01) * tx;
    a + (b - a) * tz
}

/// Inverts horizontal chop displacement over SoA `f32` `(dx, dz)` grids via
/// two fixed-point iterations.
pub(crate) fn invert_chop_f32(
    n: usize,
    patch_size: f64,
    choppiness: f64,
    dx: &[f32],
    dz: &[f32],
    x: f64,
    z: f64,
) -> (f64, f64) {
    if choppiness <= 1e-9 {
        return (x, z);
    }
    let mut gx = x;
    let mut gz = z;
    for _ in 0..2 {
        let d_x = bilerp_f32(n, patch_size, dx, gx, gz);
        let d_z = bilerp_f32(n, patch_size, dz, gx, gz);
        gx = x - d_x;
        gz = z - d_z;
    }
    (gx, gz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies periodic bilinear sampling wraps cleanly across patch
    /// boundaries for both `f64` and `f32` grids and negative coordinates.
    #[test]
    fn bilerp_wraps_periodically_for_negative_and_shifted_coords() {
        let n = 4usize;
        let grid: alloc::vec::Vec<f64> = (0..n * n).map(|i| i as f64).collect();
        let grid_f32: alloc::vec::Vec<f32> = grid.iter().map(|&v| v as f32).collect();
        let v0 = bilerp_f64(n, 10.0, &grid, 1.25, 3.75);
        let v1 = bilerp_f64(n, 10.0, &grid, 11.25, -6.25);
        assert!((v0 - v1).abs() < 1e-12);
        let vf0 = bilerp_f32(n, 10.0, &grid_f32, 1.25, 3.75);
        let vf1 = bilerp_f32(n, 10.0, &grid_f32, 11.25, -6.25);
        assert!((vf0 - v0).abs() < 1e-6);
        assert!((vf0 - vf1).abs() < 1e-12);
    }

    /// Verifies `invert_chop` and `invert_chop_f32` are no-ops at zero
    /// choppiness and invert constant horizontal offsets cleanly.
    #[test]
    fn invert_chop_handles_zero_and_constant_horizontal_shift() {
        let n = 4usize;
        let disp = vec![Vec3::new(0.5, 0.0, -0.25); n * n];
        let dx = vec![0.5_f32; n * n];
        let dz = vec![-0.25_f32; n * n];
        assert_eq!(invert_chop(n, 10.0, 0.0, &disp, 2.0, 3.0), (2.0, 3.0));
        assert_eq!(
            invert_chop_f32(n, 10.0, 0.0, &dx, &dz, 2.0, 3.0),
            (2.0, 3.0)
        );
        let (gx64, gz64) = invert_chop(n, 10.0, 1.0, &disp, 2.0, 3.0);
        let (gx32, gz32) = invert_chop_f32(n, 10.0, 1.0, &dx, &dz, 2.0, 3.0);
        assert!((gx64 - 1.5).abs() < 1e-12 && (gz64 - 3.25).abs() < 1e-12);
        assert!((gx32 - 1.5).abs() < 1e-6 && (gz32 - 3.25).abs() < 1e-6);
    }
}
