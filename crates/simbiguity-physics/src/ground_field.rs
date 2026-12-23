//! Deformable granular ground height-field ([`GroundField`]) for footprints,
//! wheel ruts and impact craters over wide sandy or earthy patches.
//!
//! Each grid cell stores a surface height `h(x, z)` above a rigid bedrock
//! floor `base_y`. Pressing a [`Shape`] into the surface pushes displaced
//! material out into a raised rim around the depression, and [`GroundField::relax`]
//! slumps any slope steeper than the material's angle of repose (talus angle)
//! into lower neighbours. Both operations transfer exact equal-and-opposite
//! volumes, conserving total granular volume to floating-point precision
//! (`≤ 1e-12` relative error).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{floor, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::error::PhysicsError;
use crate::granular::clamped_talus_slope;
use crate::rigid::{RigidBody, Shape};

/// Position and orientation of a solid pressed into a [`GroundField`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// World-space centre position, metres.
    pub position: Vec3,
    /// World-space orientation (unit quaternion).
    pub orientation: Quat,
}

impl Pose {
    /// Creates a pose from `position` and `orientation`.
    pub fn new(position: Vec3, orientation: Quat) -> Self {
        Self {
            position,
            orientation,
        }
    }

    /// Creates an axis-aligned pose at `position` with identity orientation.
    pub fn from_position(position: Vec3) -> Self {
        Self {
            position,
            orientation: Quat::IDENTITY,
        }
    }
}

/// 2D height-field patch of deformable sand, gravel or soil.
#[derive(Debug, Clone, PartialEq)]
pub struct GroundField {
    nx: usize,
    nz: usize,
    cell_size: f64,
    origin_x: f64,
    origin_z: f64,
    heights: Vec<f64>,
    base_y: f64,
    /// Static angle of repose (talus angle), radians.
    pub talus_angle: f64,
    /// Moisture fraction `0..=1`: damp sand holds steeper footprint rims.
    pub moisture: f64,
    /// Catalog material id (e.g. `"dry-sand"`, `"wet-sand"`, `"soil"`).
    pub material: Option<&'static str>,
    /// Reusable flux accumulator for [`GroundField::relax`].
    delta_buf: Vec<f64>,
    /// Distance walked across this patch since the last stamped footprint.
    pub(crate) stride_distance: f64,
    /// Alternates left (`false`) and right (`true`) footprints on this patch.
    pub(crate) next_foot_right: bool,
}

impl GroundField {
    /// Creates a flat deformable ground patch of `nx × nz` cells, each
    /// `cell_size` metres wide, starting at `(origin_x, origin_z)` with
    /// initial elevation `initial_height` above bedrock `base_y`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        nx: usize,
        nz: usize,
        cell_size: f64,
        origin_x: f64,
        origin_z: f64,
        initial_height: f64,
        base_y: f64,
        talus_angle: f64,
    ) -> Result<Self, PhysicsError> {
        let finite = [
            cell_size,
            origin_x,
            origin_z,
            initial_height,
            base_y,
            talus_angle,
        ]
        .iter()
        .all(|v| v.is_finite());
        if !finite
            || nx < 2
            || nz < 2
            || cell_size <= 0.0
            || initial_height < base_y
            || talus_angle <= 0.0
            || talus_angle >= core::f64::consts::FRAC_PI_2
        {
            return Err(PhysicsError::InvalidParameter);
        }
        let total = nx.checked_mul(nz).ok_or(PhysicsError::InvalidParameter)?;
        Ok(Self {
            nx,
            nz,
            cell_size,
            origin_x,
            origin_z,
            heights: vec![initial_height; total],
            base_y,
            talus_angle,
            moisture: 0.0,
            material: Some("dry-sand"),
            delta_buf: vec![0.0; total],
            stride_distance: 0.0,
            next_foot_right: false,
        })
    }

    /// Creates a flat deformable ground patch configured from a catalog
    /// material id (`"dry-sand"`, `"wet-sand"`, `"gravel"`, `"sugar"`, `"soil"`).
    #[allow(clippy::too_many_arguments)]
    pub fn made_of(
        id: &str,
        nx: usize,
        nz: usize,
        cell_size: f64,
        origin_x: f64,
        origin_z: f64,
        initial_height: f64,
        base_y: f64,
    ) -> Result<Self, PhysicsError> {
        let m = simbiguity_materials::find(id).map_err(|_| PhysicsError::UnknownMaterial)?;
        let (angle, moisture) = match m.mechanics.granular {
            Some(g) => (g.angle_of_repose.value, g.moisture.value),
            None => (34.0 * core::f64::consts::PI / 180.0, 0.0),
        };
        let mut field = Self::new(
            nx,
            nz,
            cell_size,
            origin_x,
            origin_z,
            initial_height,
            base_y,
            angle,
        )?;
        field.moisture = moisture;
        field.material = Some(m.id);
        Ok(field)
    }

    /// Grid dimensions `(nx, nz)`.
    pub fn dims(&self) -> (usize, usize) {
        (self.nx, self.nz)
    }

    /// Cell width in metres.
    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// World-space `(origin_x, origin_z)` corner of cell `(0, 0)`.
    pub fn origin(&self) -> (f64, f64) {
        (self.origin_x, self.origin_z)
    }

    /// Hard bedrock elevation `base_y`, metres.
    pub fn base_y(&self) -> f64 {
        self.base_y
    }

    /// Raw height slice (`iz * nx + ix`), metres.
    pub fn heights(&self) -> &[f64] {
        &self.heights
    }

    /// Mutable access to height at cell `(ix, iz)` if in bounds.
    pub fn height_cell(&self, ix: usize, iz: usize) -> Option<f64> {
        if ix < self.nx && iz < self.nz {
            Some(self.heights[iz * self.nx + ix])
        } else {
            None
        }
    }

    /// World-space centre `(x, z)` of cell `(ix, iz)`.
    #[inline]
    pub fn cell_center(&self, ix: usize, iz: usize) -> (f64, f64) {
        (
            self.origin_x + (ix as f64 + 0.5) * self.cell_size,
            self.origin_z + (iz as f64 + 0.5) * self.cell_size,
        )
    }

    /// Total granular volume stored above [`Self::base_y`], cubic metres.
    pub fn total_volume(&self) -> f64 {
        let cell_area = self.cell_size * self.cell_size;
        let sum_h: f64 = self.heights.iter().map(|&h| h - self.base_y).sum();
        sum_h * cell_area
    }

    /// Bilinearly interpolated surface height at world `(x, z)`, or `None` if
    /// outside the patch bounds.
    pub fn height_at(&self, x: f64, z: f64) -> Option<f64> {
        let gx = (x - self.origin_x) / self.cell_size - 0.5;
        let gz = (z - self.origin_z) / self.cell_size - 0.5;
        if gx < -0.5 || gz < -0.5 || gx > (self.nx as f64) - 0.5 || gz > (self.nz as f64) - 0.5 {
            return None;
        }
        let gx = simbiguity_math::clamp_f64(gx, 0.0, (self.nx - 1) as f64);
        let gz = simbiguity_math::clamp_f64(gz, 0.0, (self.nz - 1) as f64);
        let x0 = floor(gx) as usize;
        let z0 = floor(gz) as usize;
        let x1 = (x0 + 1).min(self.nx - 1);
        let z1 = (z0 + 1).min(self.nz - 1);
        let tx = gx - (x0 as f64);
        let tz = gz - (z0 as f64);
        let h00 = self.heights[z0 * self.nx + x0];
        let h10 = self.heights[z0 * self.nx + x1];
        let h01 = self.heights[z1 * self.nx + x0];
        let h11 = self.heights[z1 * self.nx + x1];
        let h0 = h00 + (h10 - h00) * tx;
        let h1 = h01 + (h11 - h01) * tx;
        Some(h0 + (h1 - h0) * tz)
    }

    /// Outward unit surface normal at world `(x, z)` from central differences.
    pub fn normal_at(&self, x: f64, z: f64) -> Vec3 {
        let eps = self.cell_size;
        let hl = self.height_at(x - eps, z);
        let hr = self.height_at(x + eps, z);
        let hd = self.height_at(x, z - eps);
        let hu = self.height_at(x, z + eps);
        let hc = self.height_at(x, z).unwrap_or(self.base_y);
        let dhdx = (hr.unwrap_or(hc) - hl.unwrap_or(hc)) / (2.0 * eps);
        let dhdz = (hu.unwrap_or(hc) - hd.unwrap_or(hc)) / (2.0 * eps);
        Vec3::new(-dhdx, 1.0, -dhdz).normalize().unwrap_or(Vec3::Y)
    }

    /// Presses `shape` at `pose` into the deformable surface.
    ///
    /// Material below the shape's lower hull is depressed down to the shape
    /// bottom (clamped at [`Self::base_y`]) and redistributed conservatively
    /// into a raised rim ring just outside the footprint. Returns the volume
    /// displaced in cubic metres.
    pub fn press(&mut self, shape: &Shape, pose: Pose) -> f64 {
        let he = shape.half_extents();
        let bound_r = he.length();
        let min_x = pose.position.x - bound_r - self.cell_size * 2.0;
        let max_x = pose.position.x + bound_r + self.cell_size * 2.0;
        let min_z = pose.position.z - bound_r - self.cell_size * 2.0;
        let max_z = pose.position.z + bound_r + self.cell_size * 2.0;

        let ix0 = floor((min_x - self.origin_x) / self.cell_size).max(0.0) as usize;
        let ix1 = (floor((max_x - self.origin_x) / self.cell_size) as isize + 1)
            .max(0)
            .min(self.nx as isize) as usize;
        let iz0 = floor((min_z - self.origin_z) / self.cell_size).max(0.0) as usize;
        let iz1 = (floor((max_z - self.origin_z) / self.cell_size) as isize + 1)
            .max(0)
            .min(self.nz as isize) as usize;

        if ix0 >= ix1 || iz0 >= iz1 {
            return 0.0;
        }

        let mut depressed: Vec<(usize, usize)> = Vec::new();
        let mut total_dh = 0.0;

        for iz in iz0..iz1 {
            for ix in ix0..ix1 {
                let (cx, cz) = self.cell_center(ix, iz);
                if let Some(shape_bottom_y) = shape_lower_y(shape, pose, cx, cz) {
                    let idx = iz * self.nx + ix;
                    let cur_h = self.heights[idx];
                    if shape_bottom_y < cur_h {
                        let new_h = shape_bottom_y.max(self.base_y);
                        let dh = cur_h - new_h;
                        if dh > 0.0 {
                            self.heights[idx] = new_h;
                            total_dh += dh;
                            depressed.push((ix, iz));
                        }
                    }
                }
            }
        }

        if total_dh <= 0.0 || depressed.is_empty() {
            return 0.0;
        }

        // Build rim ring: non-depressed cells within 2 grid steps of any depressed cell.
        let rim_min_x = ix0.saturating_sub(2);
        let rim_max_x = (ix1 + 2).min(self.nx);
        let rim_min_z = iz0.saturating_sub(2);
        let rim_max_z = (iz1 + 2).min(self.nz);

        let mut rim_cells: Vec<(usize, f64)> = Vec::new();
        let mut weight_sum = 0.0;

        for iz in rim_min_z..rim_max_z {
            for ix in rim_min_x..rim_max_x {
                // Skip cells inside the footprint itself.
                if depressed.iter().any(|&(dx, dz)| dx == ix && dz == iz) {
                    continue;
                }
                let mut best_d2 = usize::MAX;
                for &(dx, dz) in &depressed {
                    let rx = ix.abs_diff(dx);
                    let rz = iz.abs_diff(dz);
                    let d2 = rx * rx + rz * rz;
                    if d2 < best_d2 {
                        best_d2 = d2;
                    }
                }
                if best_d2 <= 5 {
                    // Closer rim cells receive more displaced sand (realistic raised berm).
                    let w = 1.0 / (best_d2 as f64);
                    rim_cells.push((iz * self.nx + ix, w));
                    weight_sum += w;
                }
            }
        }

        if weight_sum > 0.0 {
            let inv_w = total_dh / weight_sum;
            for (idx, w) in rim_cells {
                self.heights[idx] += w * inv_w;
            }
        } else {
            // Entire grid was covered; restore depressed heights so volume stays conserved.
            let per = total_dh / (depressed.len() as f64);
            for (ix, iz) in depressed {
                self.heights[iz * self.nx + ix] += per;
            }
            return 0.0;
        }

        total_dh * self.cell_size * self.cell_size
    }

    /// Relaxes slopes steeper than the effective angle of repose (talus angle
    /// plus moisture cohesion boost) over `iterations` conservative passes.
    ///
    /// Every height transfer subtracts `flux` from the higher cell and adds
    /// the exact same `flux` to its lower neighbour, conserving total volume
    /// to floating-point precision. Returns total displaced volume (m³).
    pub fn relax(&mut self, iterations: usize) -> f64 {
        let effective_angle = (self.talus_angle + self.moisture * 0.32).min(1.40);
        let max_slope = clamped_talus_slope(effective_angle);
        let max_diff_card = max_slope * self.cell_size;
        let max_diff_diag = max_diff_card * core::f64::consts::SQRT_2;

        let offsets: [(isize, isize, f64); 8] = [
            (-1, 0, max_diff_card),
            (1, 0, max_diff_card),
            (0, -1, max_diff_card),
            (0, 1, max_diff_card),
            (-1, -1, max_diff_diag),
            (1, -1, max_diff_diag),
            (-1, 1, max_diff_diag),
            (1, 1, max_diff_diag),
        ];

        let total = self.nx * self.nz;
        if self.delta_buf.len() != total {
            self.delta_buf.resize(total, 0.0);
        }

        let mut moved_h = 0.0;
        for _ in 0..iterations {
            self.delta_buf.fill(0.0);
            for iz in 0..self.nz {
                for ix in 0..self.nx {
                    let idx = iz * self.nx + ix;
                    let hi = self.heights[idx];
                    let mut excess_sum = 0.0;
                    let mut max_excess = 0.0_f64;
                    let mut excesses = [(0usize, 0.0_f64); 8];
                    let mut count = 0usize;

                    for &(ox, oz, threshold) in &offsets {
                        let nx_i = ix as isize + ox;
                        let nz_i = iz as isize + oz;
                        if nx_i < 0
                            || nz_i < 0
                            || nx_i >= self.nx as isize
                            || nz_i >= self.nz as isize
                        {
                            continue;
                        }
                        let nidx = (nz_i as usize) * self.nx + (nx_i as usize);
                        let diff = hi - self.heights[nidx];
                        if diff > threshold {
                            let ex = diff - threshold;
                            excesses[count] = (nidx, ex);
                            count += 1;
                            excess_sum += ex;
                            if ex > max_excess {
                                max_excess = ex;
                            }
                        }
                    }

                    if count > 0 && excess_sum > 0.0 {
                        // Transfer at most half the steepest excess, never below bedrock.
                        let budget = (0.45 * max_excess).min((hi - self.base_y).max(0.0));
                        let scale = budget / excess_sum;
                        for &(nidx, ex) in &excesses[..count] {
                            let flux = ex * scale;
                            self.delta_buf[idx] -= flux;
                            self.delta_buf[nidx] += flux;
                            moved_h += flux;
                        }
                    }
                }
            }
            for i in 0..total {
                self.heights[i] += self.delta_buf[i];
            }
        }

        moved_h * self.cell_size * self.cell_size
    }

    /// Resolves contacts between dynamic rigid bodies and this deformable
    /// ground field: falling/rolling bodies dent the sand via [`Self::press`]
    /// and receive upward support + granular drag damping.
    pub fn collide_rigid_bodies(&mut self, bodies: &mut [RigidBody]) -> f64 {
        let mut displaced = 0.0;
        for body in bodies.iter_mut() {
            let Some(surface_y) = self.height_at(body.position.x, body.position.z) else {
                continue;
            };
            let lowest = body.position.y - body.shape.half_extents().y;
            if lowest < surface_y {
                let d = self.press(&body.shape, Pose::new(body.position, body.orientation));
                displaced += d;
                if !body.kinematic && body.inv_mass > 0.0 {
                    let new_h = self
                        .height_at(body.position.x, body.position.z)
                        .unwrap_or(self.base_y);
                    let target_y = new_h + body.shape.half_extents().y;
                    if body.position.y < target_y {
                        body.position.y = target_y;
                    }
                    if body.linear_velocity.y < 0.0 {
                        body.linear_velocity.y = 0.0;
                    }
                    // Granular energy absorption damps horizontal rolling/sliding.
                    body.linear_velocity.x *= 0.85;
                    body.linear_velocity.z *= 0.85;
                    body.angular_velocity = body.angular_velocity * 0.85;
                }
            }
        }
        if displaced > 0.0 {
            self.relax(2);
        }
        displaced
    }

    /// Deterministic 64-bit FNV-1a hash of the height field.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &y in &self.heights {
            let bits = if y == 0.0 {
                0.0_f64.to_bits()
            } else {
                y.to_bits()
            };
            for byte in bits.to_le_bytes() {
                h ^= u64::from(byte);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }
}

/// Computes the lowest world-space `y` of `shape` at `pose` along the vertical
/// line `(x, *, z)`, or `None` if that line misses the shape.
fn shape_lower_y(shape: &Shape, pose: Pose, x: f64, z: f64) -> Option<f64> {
    match shape {
        Shape::Sphere { r } => {
            let dx = x - pose.position.x;
            let dz = z - pose.position.z;
            let d2 = dx * dx + dz * dz;
            if d2 >= r * r {
                return None;
            }
            Some(pose.position.y - sqrt(r * r - d2))
        }
        Shape::Box { half_extents } => {
            // Intersect vertical world line p(t) = (x, pose.y + t, z) with local AABB.
            let inv_q = pose.orientation.conjugate();
            let o = inv_q.rotate(Vec3::new(x - pose.position.x, 0.0, z - pose.position.z));
            let d = inv_q.rotate(Vec3::Y);
            let mut t_min = f64::NEG_INFINITY;
            let mut t_max = f64::INFINITY;
            for axis in 0..3 {
                let (oa, da, he) = match axis {
                    0 => (o.x, d.x, half_extents.x),
                    1 => (o.y, d.y, half_extents.y),
                    _ => (o.z, d.z, half_extents.z),
                };
                if da.abs() < 1e-12 {
                    if oa < -he || oa > he {
                        return None;
                    }
                } else {
                    let inv = 1.0 / da;
                    let mut t0 = (-he - oa) * inv;
                    let mut t1 = (he - oa) * inv;
                    if t0 > t1 {
                        core::mem::swap(&mut t0, &mut t1);
                    }
                    t_min = t_min.max(t0);
                    t_max = t_max.min(t1);
                    if t_min > t_max {
                        return None;
                    }
                }
            }
            Some(pose.position.y + t_min)
        }
        Shape::Capsule { half_height, r } => {
            // Segment endpoints in world space.
            let a = pose.position + pose.orientation.rotate(Vec3::new(0.0, -*half_height, 0.0));
            let b = pose.position + pose.orientation.rotate(Vec3::new(0.0, *half_height, 0.0));
            let ab = b - a;
            // Sample exact lower envelope of the swept sphere along segment [a, b].
            // Parameter s ∈ [0, 1] minimizes horizontal distance to (x, z), and endpoints
            // cover vertical/tilted capsules.
            let mut best_y: Option<f64> = None;
            let mut try_sphere = |c: Vec3| {
                let dx = x - c.x;
                let dz = z - c.z;
                let d2 = dx * dx + dz * dz;
                if d2 < r * r {
                    let y = c.y - sqrt(r * r - d2);
                    best_y = Some(best_y.map_or(y, |b_y| b_y.min(y)));
                }
            };
            try_sphere(a);
            try_sphere(b);
            let horiz_len_sq = ab.x * ab.x + ab.z * ab.z;
            if horiz_len_sq > 1e-12 {
                let s_closest = ((x - a.x) * ab.x + (z - a.z) * ab.z) / horiz_len_sq;
                for &s in &[
                    s_closest.clamp(0.0, 1.0),
                    (s_closest - 0.25).clamp(0.0, 1.0),
                    (s_closest + 0.25).clamp(0.0, 1.0),
                    0.5,
                ] {
                    try_sphere(a + ab * s);
                }
            }
            best_y
        }
        Shape::Hull { .. } => {
            let box_shape = Shape::Box {
                half_extents: shape.half_extents(),
            };
            shape_lower_y(&box_shape, pose, x, z)
        }
    }
}
