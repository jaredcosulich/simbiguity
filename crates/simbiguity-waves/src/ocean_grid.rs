//! Spatial surface normal, Jacobian whitecap foam, and periodic bilinear
//! interpolation helpers for [`Ocean`](crate::Ocean).

use simbiguity_math::float;
use simbiguity_math::Vec3;

/// Computes upward unit surface normals and horizontal-Jacobian whitecap foam
/// across a periodic `n × n` displacement grid with side length `patch_size`.
pub(crate) fn compute_normals_and_foam(
    n: usize,
    patch_size: f64,
    foam_threshold: f64,
    disp: &[Vec3],
    normals: &mut [Vec3],
    foam: &mut [f64],
) {
    let mask = n - 1;
    let cell = patch_size / (n as f64);
    let inv_2cell = 1.0 / (2.0 * cell);
    let inv_thresh = if foam_threshold > 0.05 {
        1.0 / foam_threshold
    } else {
        20.0
    };

    for iz in 0..n {
        let zm = ((iz + n - 1) & mask) * n;
        let z0 = iz * n;
        let zp = ((iz + 1) & mask) * n;
        for ix in 0..n {
            let xm = (ix + n - 1) & mask;
            let xp = (ix + 1) & mask;
            let idx = z0 + ix;

            let dxm = disp[z0 + xm];
            let dxp = disp[z0 + xp];
            let dzm = disp[zm + ix];
            let dzp = disp[zp + ix];

            let ddx_dx = (dxp.x - dxm.x) * inv_2cell;
            let dh_dx = (dxp.y - dxm.y) * inv_2cell;
            let ddz_dx = (dxp.z - dxm.z) * inv_2cell;

            let ddx_dz = (dzp.x - dzm.x) * inv_2cell;
            let dh_dz = (dzp.y - dzm.y) * inv_2cell;
            let ddz_dz = (dzp.z - dzm.z) * inv_2cell;

            // Surface tangents Tx = (1 + dDx/dx, dh/dx, dDz/dx) and
            // Tz = (dDx/dz, dh/dz, 1 + dDz/dz). Upward normal = Tz × Tx.
            let tx = Vec3::new(1.0 + ddx_dx, dh_dx, ddz_dx);
            let tz = Vec3::new(ddx_dz, dh_dz, 1.0 + ddz_dz);
            let raw_n = tz.cross(tx);
            let len = raw_n.length();
            normals[idx] = if len > 1e-12 {
                Vec3::new(raw_n.x / len, raw_n.y.abs() / len, raw_n.z / len)
            } else {
                Vec3::new(0.0, 1.0, 0.0)
            };

            // Horizontal Jacobian J = det(I + ∂D/∂x). Folding crests have J < threshold.
            let j = (1.0 + ddx_dx) * (1.0 + ddz_dz) - ddx_dz * ddz_dx;
            foam[idx] = if foam_threshold > 0.0 && j < foam_threshold {
                ((foam_threshold - j) * inv_thresh).clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies a flat zero-displacement grid yields upward unit normals and
    /// zero Jacobian whitecap foam everywhere.
    #[test]
    fn flat_grid_has_vertical_normals_and_zero_foam() {
        let n = 8usize;
        let disp = vec![Vec3::ZERO; n * n];
        let mut normals = vec![Vec3::ZERO; n * n];
        let mut foam = vec![1.0; n * n];
        compute_normals_and_foam(n, 16.0, 0.6, &disp, &mut normals, &mut foam);
        for (nm, &fm) in normals.iter().zip(foam.iter()) {
            assert!((nm.x).abs() < 1e-12 && (nm.y - 1.0).abs() < 1e-12 && (nm.z).abs() < 1e-12);
            assert_eq!(fm, 0.0);
        }
    }

    /// Verifies strongly converging horizontal displacement lowers the
    /// Jacobian below `foam_threshold` and emits breaking whitecap foam.
    #[test]
    fn folded_horizontal_displacement_triggers_jacobian_foam() {
        let n = 8usize;
        let mut disp = vec![Vec3::ZERO; n * n];
        // Strongly converging Dx at ix = 3 -> dDx/dx < -0.5 -> J < 0.6 -> foam > 0.
        for iz in 0..n {
            disp[iz * n + 2].x = 1.5;
            disp[iz * n + 4].x = -1.5;
        }
        let mut normals = vec![Vec3::Y; n * n];
        let mut foam = vec![0.0; n * n];
        compute_normals_and_foam(n, 8.0, 0.6, &disp, &mut normals, &mut foam);
        assert!(
            foam[3] > 0.5,
            "converging crest should fold and emit foam, got {}",
            foam[3]
        );
    }

    /// Verifies periodic bilinear sampling wraps cleanly across patch
    /// boundaries for both negative and shifted world coordinates.
    #[test]
    fn bilerp_wraps_periodically_for_negative_and_shifted_coords() {
        let n = 4usize;
        let grid: alloc::vec::Vec<f64> = (0..n * n).map(|i| i as f64).collect();
        let v0 = bilerp_f64(n, 10.0, &grid, 1.25, 3.75);
        let v1 = bilerp_f64(n, 10.0, &grid, 11.25, -6.25);
        assert!((v0 - v1).abs() < 1e-12);
    }
}
