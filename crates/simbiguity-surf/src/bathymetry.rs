//! Procedural coastal beach bathymetries: planar sloping beaches and
//! submerged offshore sandbars carved by a central rip-current channel.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::exp;

/// Generates a planar sloping beach bathymetry (`bed < 0` offshore, `bed = 0`
/// shoreline at `shore_fraction * width`, `bed > 0` dry beach).
pub fn planar_beach(
    width: usize,
    height: usize,
    cell_size: f64,
    beach_slope: f64,
    shore_fraction: f64,
) -> Vec<f64> {
    let lx = width as f64 * cell_size;
    let x_shore = lx * shore_fraction.clamp(0.45, 0.90);
    let mut bed = vec![0.0; width * height];
    for iz in 0..height {
        for ix in 0..width {
            let x = (ix as f64 + 0.5) * cell_size;
            bed[iz * width + ix] = (x - x_shore) * beach_slope;
        }
    }
    bed
}

/// Generates a 3D coastal beach with a submerged offshore sandbar and a deep
/// central **rip current channel gap**.
///
/// Waves break strongly over the shallow bar shoulders (`z` away from center),
/// building wave set-up in the shoreward trough/lagoon while leaving lower
/// setup in the deeper central gap, driving feeder currents and a strong
/// offshore rip jet through the gap.
pub fn sandbar_rip_beach(
    width: usize,
    height: usize,
    cell_size: f64,
    beach_slope: f64,
    bar_height_m: f64,
    gap_half_width_m: f64,
) -> Vec<f64> {
    let lx = width as f64 * cell_size;
    let lz = height as f64 * cell_size;
    let x_shore = lx * 0.78;
    let x_bar = lx * 0.42;
    let bar_sigma_x = lx * 0.085;
    let z_center = lz * 0.5;
    let gap_sigma = gap_half_width_m.max(cell_size * 2.0);
    let mut bed = vec![0.0; width * height];

    for iz in 0..height {
        let z = (iz as f64 + 0.5) * cell_size;
        let dz = z - z_center;
        // 0 in the central rip gap, 1 on the flanking sandbar shoulders.
        let gap_cut = exp(-0.5 * (dz / gap_sigma) * (dz / gap_sigma));
        let shoulder = 1.0 - gap_cut;

        for ix in 0..width {
            let x = (ix as f64 + 0.5) * cell_size;
            let base = (x - x_shore) * beach_slope;

            // Submerged sandbar ridge at x_bar, cut cleanly by the central rip channel.
            let dx_bar = x - x_bar;
            let bar_env = exp(-0.5 * (dx_bar / bar_sigma_x) * (dx_bar / bar_sigma_x));
            let bar_lift = bar_height_m * bar_env * shoulder;

            // Deeper scour channel carved right through the rip gap across the bar & throat.
            let dx_chan = x - (x_bar + lx * 0.04);
            let chan_env = exp(-0.5 * (dx_chan / (lx * 0.16)) * (dx_chan / (lx * 0.16)));
            let channel_scour = -0.68 * bar_height_m * chan_env * gap_cut;

            // Subtle shoreward trough behind the bar shoulders to feed the rip.
            let dx_trough = x - (x_bar + lx * 0.15);
            let trough_env = exp(-0.5 * (dx_trough / (lx * 0.07)) * (dx_trough / (lx * 0.07)));
            let trough = -0.35 * bar_height_m * trough_env * shoulder;

            let mut z_bed = base + bar_lift + channel_scour + trough;
            // Keep bar submerged so waves break over it cleanly without exposing dry islands.
            if x < x_shore - cell_size * 2.5 {
                z_bed = z_bed.min(-0.82);
            }
            bed[iz * width + ix] = z_bed;
        }
    }
    bed
}
