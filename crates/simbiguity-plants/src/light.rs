//! Shadow-voxel light competition grid (Palubicki et al. 2009).
//!
//! Each occupied crown voxel casts a downward shadow pyramid along the
//! incoming light direction, reducing light exposure `Q ∈ [0, 1]` for shaded
//! lower branches and neighbouring trees. Buds in shade receive less growth
//! vigour and eventually self-prune, causing forest-grown trees to shed lower
//! limbs and race upward for overhead sky.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

/// A neighbouring tree canopy that shades a growing plant on the shadow grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NeighbourCanopy {
    /// Base position of the neighbouring trunk on the ground plane, metres.
    pub position: Vec3,
    /// Total height of the neighbouring tree, metres.
    pub height_m: f64,
    /// Horizontal crown radius, metres.
    pub crown_radius_m: f64,
    /// Relative foliage shade density (`0..=2`, default `1.0`).
    pub density: f64,
}

impl NeighbourCanopy {
    /// Creates a neighbour canopy at `(x, z)` with `height_m` and `crown_radius_m`.
    pub const fn new(position: Vec3, height_m: f64, crown_radius_m: f64) -> NeighbourCanopy {
        NeighbourCanopy {
            position,
            height_m,
            crown_radius_m,
            density: 1.0,
        }
    }
}

/// 3D shadow-voxel grid measuring light exposure across a plant's volume.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowGrid {
    origin: Vec3,
    voxel_size: f64,
    nx: usize,
    ny: usize,
    nz: usize,
    /// Accumulated shadow value per voxel (`0` = full sky, higher = deeper shade).
    shadow: Vec<f64>,
}

impl ShadowGrid {
    /// Allocates an empty shadow grid covering `[origin, origin + dims * voxel_size]`.
    pub fn new(origin: Vec3, voxel_size: f64, nx: usize, ny: usize, nz: usize) -> ShadowGrid {
        let nx = nx.max(4);
        let ny = ny.max(4);
        let nz = nz.max(4);
        ShadowGrid {
            origin,
            voxel_size: voxel_size.max(0.1),
            nx,
            ny,
            nz,
            shadow: vec![0.0; nx * ny * nz],
        }
    }

    #[inline]
    fn idx(&self, ix: usize, iy: usize, iz: usize) -> usize {
        ix + self.nx * (iz + self.nz * iy)
    }

    fn world_to_cell(&self, p: Vec3) -> (isize, isize, isize) {
        let inv = 1.0 / self.voxel_size;
        let ix = float::floor((p.x - self.origin.x) * inv) as isize;
        let iy = float::floor((p.y - self.origin.y) * inv) as isize;
        let iz = float::floor((p.z - self.origin.z) * inv) as isize;
        (ix, iy, iz)
    }

    /// Deposits a Palubicki et al. (2009) shadow pyramid from an occupied point
    /// `pos` downward along `-light_dir` (and vertically downward for diffuse
    /// sky occlusion).
    pub fn deposit_point(&mut self, pos: Vec3, strength: f64, light_dir: Vec3) {
        let (cx, cy, cz) = self.world_to_cell(pos);
        let ld = light_dir.normalize().unwrap_or(Vec3::Y);
        let tilt_x = if ld.y > 0.25 {
            -ld.x / ld.y
        } else {
            -ld.x * 2.0
        };
        let tilt_z = if ld.y > 0.25 {
            -ld.z / ld.y
        } else {
            -ld.z * 2.0
        };
        let max_depth: isize = 6;
        let mut decay = strength.max(0.0);

        for q in 0..=max_depth {
            let iy = cy - q;
            if iy < 0 || iy >= self.ny as isize {
                decay *= 0.62;
                continue;
            }
            let shift_x = float::round(tilt_x * q as f64) as isize;
            let shift_z = float::round(tilt_z * q as f64) as isize;
            let span = (q / 2).min(2);
            for dz in -span..=span {
                let iz = cz + shift_z + dz;
                if iz < 0 || iz >= self.nz as isize {
                    continue;
                }
                for dx in -span..=span {
                    let ix = cx + shift_x + dx;
                    if ix < 0 || ix >= self.nx as isize {
                        continue;
                    }
                    let radial = float::sqrt((dx * dx + dz * dz) as f64);
                    let w = decay / (1.0 + 0.7 * radial);
                    let slot = self.idx(ix as usize, iy as usize, iz as usize);
                    self.shadow[slot] += w;
                }
            }
            decay *= 0.62;
        }
    }

    /// Deposits shadow from a [`NeighbourCanopy`] volume onto the grid,
    /// shading both the interior of the neighbour crown and the adjacent
    /// lateral/lower space around it.
    pub fn deposit_neighbour(&mut self, neighbour: &NeighbourCanopy, light_dir: Vec3) {
        let r = neighbour.crown_radius_m.max(0.2);
        let h = neighbour.height_m.max(0.5);
        let density = neighbour.density.clamp(0.0, 2.0);
        if density <= 0.0 {
            return;
        }
        let crown_bot = neighbour.position.y + h * 0.15;
        let crown_top = neighbour.position.y + h * 1.05;
        let crown_mid = 0.5 * (crown_bot + crown_top);
        let crown_half_h = (0.5 * (crown_top - crown_bot)).max(0.25);
        let ld = light_dir.normalize().unwrap_or(Vec3::Y);

        for iy in 0..self.ny {
            let y = self.origin.y + (iy as f64 + 0.5) * self.voxel_size;
            if y > crown_top + self.voxel_size {
                continue;
            }
            for iz in 0..self.nz {
                let z = self.origin.z + (iz as f64 + 0.5) * self.voxel_size;
                for ix in 0..self.nx {
                    let x = self.origin.x + (ix as f64 + 0.5) * self.voxel_size;
                    let delta = neighbour_voxel_shadow(
                        Vec3::new(x, y, z),
                        neighbour.position,
                        r,
                        density,
                        crown_bot,
                        crown_top,
                        crown_mid,
                        crown_half_h,
                        ld,
                    );
                    if delta > 0.0 {
                        let slot = self.idx(ix, iy, iz);
                        self.shadow[slot] += delta;
                    }
                }
            }
        }
    }

    /// Returns light exposure `Q ∈ [0, 1]` at world point `pos`
    /// (`1.0` = unobstructed sky, `0.0` = deep shade).
    pub fn exposure_at(&self, pos: Vec3) -> f64 {
        let (ix, iy, iz) = self.world_to_cell(pos);
        if ix < 0
            || iy < 0
            || iz < 0
            || ix >= self.nx as isize
            || iy >= self.ny as isize
            || iz >= self.nz as isize
        {
            return 1.0;
        }
        let s = self.shadow[self.idx(ix as usize, iy as usize, iz as usize)];
        float::exp(-s.max(0.0)).clamp(0.0, 1.0)
    }

    /// Approximate local gradient pointing from shade toward open light.
    pub fn light_gradient_at(&self, pos: Vec3) -> Vec3 {
        let d = self.voxel_size;
        let gx = self.exposure_at(pos + Vec3::new(d, 0.0, 0.0))
            - self.exposure_at(pos - Vec3::new(d, 0.0, 0.0));
        let gy = self.exposure_at(pos + Vec3::new(0.0, d, 0.0))
            - self.exposure_at(pos - Vec3::new(0.0, d, 0.0));
        let gz = self.exposure_at(pos + Vec3::new(0.0, 0.0, d))
            - self.exposure_at(pos - Vec3::new(0.0, 0.0, d));
        Vec3::new(gx, gy, gz)
    }
}

/// Evaluates the shadow contribution of one neighbour canopy at voxel centre `pos`
/// using quadratic ellipsoidal crown falloff plus directional ray-cast occlusion.
#[allow(clippy::too_many_arguments)]
fn neighbour_voxel_shadow(
    pos: Vec3,
    nb_pos: Vec3,
    r: f64,
    density: f64,
    crown_bot: f64,
    crown_top: f64,
    crown_mid: f64,
    crown_half_h: f64,
    ld: Vec3,
) -> f64 {
    let dx = pos.x - nb_pos.x;
    let dz = pos.z - nb_pos.z;
    let horiz_r = float::sqrt(dx * dx + dz * dz);
    // Ellipsoidal crown shading zone: quadratic radial falloff keeps the core
    // dense while leaving a sunlit sky chimney between surrounding crowns.
    let eff_r = r * 1.15;
    let dy_norm = (pos.y - crown_mid) / crown_half_h;
    let mut total = 0.0;
    let mut cast_directional = true;
    if horiz_r < eff_r && pos.y <= crown_top {
        let radial_t = (1.0 - horiz_r / eff_r).clamp(0.0, 1.0);
        let radial_q = radial_t * radial_t;
        let height_t = if pos.y < crown_bot {
            // Under the neighbour's canopy: deep shade.
            0.95
        } else {
            (1.0 - dy_norm * dy_norm * 0.55).clamp(0.22, 1.0)
        };
        total += 3.2 * density * radial_q * height_t;
        cast_directional = radial_t < 0.35;
    }
    if cast_directional && pos.y < crown_top && ld.y > 0.1 {
        let t_mid = (crown_mid - pos.y) / ld.y;
        if t_mid > 0.0 {
            let hit_x = pos.x + ld.x * t_mid - nb_pos.x;
            let hit_z = pos.z + ld.z * t_mid - nb_pos.z;
            let d_hit = float::sqrt(hit_x * hit_x + hit_z * hit_z);
            if d_hit < r {
                let t = 1.0 - d_hit / r;
                total += 1.4 * density * t * t;
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that four surrounding neighbour crowns cast deep shade inside
    /// their own volumes while preserving a brighter central sky chimney and
    /// unobstructed light above the canopy top.
    #[test]
    fn deposit_neighbour_preserves_central_sky_chimney() {
        let mut grid = ShadowGrid::new(Vec3::new(-8.0, 0.0, -8.0), 1.0, 16, 16, 16);
        let light = Vec3::new(0.25, 0.94, 0.22).normalize().expect("unit");
        for (x, z) in [(3.5, 0.3), (-3.5, -0.4), (0.3, 3.5), (-0.3, -3.5)] {
            grid.deposit_neighbour(
                &NeighbourCanopy::new(Vec3::new(x, 0.0, z), 12.0, 4.0),
                light,
            );
        }
        let center_mid = grid.exposure_at(Vec3::new(0.0, 6.0, 0.0));
        let core_mid = grid.exposure_at(Vec3::new(3.5, 6.0, 0.3));
        let above_top = grid.exposure_at(Vec3::new(0.0, 14.0, 0.0));
        assert!(
            center_mid > core_mid * 3.0,
            "central chimney exposure {center_mid} should exceed neighbour core {core_mid}"
        );
        assert!(
            (above_top - 1.0).abs() <= 1e-12,
            "sky above canopy top should be unobstructed (got {above_top})"
        );
    }

    /// Verifies zero-density neighbours leave the shadow grid completely unchanged.
    #[test]
    fn zero_density_neighbour_casts_no_shadow() {
        let mut grid = ShadowGrid::new(Vec3::new(-6.0, 0.0, -6.0), 1.0, 12, 12, 12);
        let mut ghost = NeighbourCanopy::new(Vec3::ZERO, 10.0, 3.5);
        ghost.density = 0.0;
        grid.deposit_neighbour(&ghost, Vec3::Y);
        assert_eq!(grid.exposure_at(Vec3::new(0.0, 3.0, 0.0)), 1.0);
    }
}
