//! Strike-point selection over terrain and buildings, plus the rolling-sphere
//! lightning protection method (IEC 62305-3 / NFPA 780).

use alloc::vec;

use simbiguity_math::{float, Vec3};

use crate::dbm::{Discharge, GridConfig};
use crate::error::LightningError;

/// Standard Class III / NFPA 780 rolling-sphere striking distance radius in metres.
pub const ROLLING_SPHERE_RADIUS_M: f64 = 45.0;

/// A vertical grounded lightning rod (air terminal) or tall mast.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightningRod {
    /// Horizontal x position in metres.
    pub x: f64,
    /// Horizontal z position in metres.
    pub z: f64,
    /// Base elevation (ground level beneath the rod) in metres.
    pub base_y: f64,
    /// Height of the rod tip above `base_y`, in metres.
    pub height: f64,
}

impl LightningRod {
    /// Creates a new lightning rod at `(x, base_y, z)` of height `height` metres.
    pub fn new(x: f64, z: f64, base_y: f64, height: f64) -> Result<Self, LightningError> {
        if !height.is_finite() || height < 0.0 {
            return Err(LightningError::InvalidRodHeight { height });
        }
        Ok(Self {
            x,
            z,
            base_y,
            height,
        })
    }

    /// World position of the rod tip.
    #[inline]
    pub fn tip(&self) -> Vec3 {
        Vec3::new(self.x, self.base_y + self.height, self.z)
    }
}

/// A grounded structure (building, church spire, mast) in a 2D cross-section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Structure {
    /// Caller-chosen identifier for matching hit structures.
    pub id: u32,
    /// Left horizontal coordinate in metres.
    pub x_min: f64,
    /// Right horizontal coordinate in metres.
    pub x_max: f64,
    /// Top elevation of the grounded structure in metres (above `y = 0`).
    pub top_y: f64,
}

/// Outcome of a cloud-to-ground strike simulation over terrain and structures.
#[derive(Debug, Clone)]
pub struct StrikeOutcome {
    /// World-space strike coordinate in metres.
    pub point: Vec3,
    /// Index into the caller's `structures` slice if a structure was struck, or `None` for open terrain.
    pub structure_index: Option<usize>,
    /// Complete discharge tree containing all branch segments and potential field.
    pub discharge: Discharge,
}

/// Simulates a cloud-to-ground lightning strike over a 2D terrain profile and grounded structures.
///
/// The leader starts from cloud height at the horizontal centre of the domain (`width / 2`)
/// and grows downward using the Dielectric Breakdown Model (`|E|^η`). Grounded structures
/// and terrain carry ground potential (`φ = 1`), so tall spires and masts concentrate the
/// electric field and attract strikes.
pub fn strike_point(
    width: usize,
    height: usize,
    cell_size: f64,
    terrain: &[f64],
    structures: &[Structure],
    eta: f64,
    seed: u64,
) -> Result<StrikeOutcome, LightningError> {
    strike_point_from_x(
        width,
        height,
        cell_size,
        width / 2,
        terrain,
        structures,
        eta,
        seed,
    )
}

/// Like [`strike_point`], with an explicit cloud-leader launch column `launch_x`.
#[allow(clippy::too_many_arguments)]
pub fn strike_point_from_x(
    width: usize,
    height: usize,
    cell_size: f64,
    launch_x: usize,
    terrain: &[f64],
    structures: &[Structure],
    eta: f64,
    seed: u64,
) -> Result<StrikeOutcome, LightningError> {
    if width < 3 || height < 3 {
        return Err(LightningError::InvalidGridDimensions {
            width,
            height,
            depth: 1,
        });
    }
    if !cell_size.is_finite() || cell_size <= 0.0 {
        return Err(LightningError::InvalidCellSize { cell_size });
    }
    if launch_x >= width {
        return Err(LightningError::CellOutOfBounds {
            x: launch_x,
            y: height - 1,
            z: 0,
        });
    }

    let mut cfg = GridConfig::cloud_to_ground_2d(width, height, cell_size).with_seeds(vec![[
        launch_x,
        height - 1,
        0,
    ]]);
    if !terrain.is_empty() {
        cfg.add_terrain_2d(terrain)?;
    }

    let inv = 1.0 / cell_size;
    for s in structures {
        if !s.top_y.is_finite() || s.top_y < 0.0 {
            return Err(LightningError::InvalidRodHeight { height: s.top_y });
        }
        let x0 = (float::floor(s.x_min.max(0.0) * inv) as usize).min(width - 1);
        let x1 = (float::round(s.x_max.max(s.x_min).max(0.0) * inv) as usize).min(width - 1);
        let top_y = (float::round(s.top_y * inv) as usize).min(height.saturating_sub(2));
        cfg.add_grounded_rect_2d(x0, x1, top_y);
    }

    let mut discharge = Discharge::new(cfg, eta, seed)?;
    let point =
        discharge
            .grow_until_contact()
            .unwrap_or(Vec3::new(launch_x as f64 * cell_size, 0.0, 0.0));

    // Match strike point against structures (allowing 1 cell tolerance for discrete boundary contact)
    let tol = cell_size * 1.01;
    let mut structure_index = None;
    for (idx, s) in structures.iter().enumerate() {
        if point.x >= s.x_min - tol
            && point.x <= s.x_max + tol
            && point.y <= s.top_y + tol
            && point.y > 0.5 * cell_size
        {
            structure_index = Some(idx);
            break;
        }
    }

    Ok(StrikeOutcome {
        point,
        structure_index,
        discharge,
    })
}

/// Tests whether `point` lies inside the lightning protection zone defined by the
/// **rolling-sphere method** (IEC 62305-3 / NFPA 780) for `rods` on horizontal ground `ground_y`.
///
/// A sphere of radius `radius` (typically [`ROLLING_SPHERE_RADIUS_M`] = 45 m) rolls over
/// the ground and all grounded rods. Any point beneath the sphere's underside — where no
/// sphere of radius `radius` can touch `point` without first intersecting either the ground
/// or a rod — is **protected** (`true`).
pub fn rolling_sphere_protected(
    point: Vec3,
    rods: &[LightningRod],
    ground_y: f64,
    radius: f64,
) -> Result<bool, LightningError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(LightningError::InvalidSphereRadius { radius });
    }
    for rod in rods {
        if !rod.height.is_finite() || rod.height < 0.0 {
            return Err(LightningError::InvalidRodHeight { height: rod.height });
        }
    }

    let py = point.y;
    if py <= ground_y {
        return Ok(true);
    }

    // 1. Check single-rod protection envelope (sphere resting on ground + rod tip)
    for rod in rods {
        let h_eff = (rod.base_y + rod.height - ground_y).max(0.0);
        if h_eff <= 0.0 {
            continue;
        }
        let h_clamped = h_eff.min(radius);
        // Horizontal distance from rod to centre of ground-touching sphere tangent to rod tip
        let d_max = float::sqrt((2.0 * radius * h_clamped - h_clamped * h_clamped).max(0.0));
        let dx = point.x - rod.x;
        let dz = point.z - rod.z;
        let r = float::sqrt(dx * dx + dz * dz);

        if r < d_max {
            let dr = d_max - r;
            let y_envelope = ground_y + radius - float::sqrt((radius * radius - dr * dr).max(0.0));
            if py <= y_envelope {
                return Ok(true);
            }
        }
    }

    // 2. Check two-rod bridging envelope (sphere resting on two rod tips simultaneously)
    for i in 0..rods.len() {
        for j in (i + 1)..rods.len() {
            let a = rods[i].tip();
            let b = rods[j].tip();
            let ab = b - a;
            let dist = ab.length();
            if dist <= 1e-9 || dist >= 2.0 * radius {
                continue;
            }
            // Project point onto the horizontal segment between rod i and rod j
            let horiz_dx = b.x - a.x;
            let horiz_dz = b.z - a.z;
            let horiz_len2 = horiz_dx * horiz_dx + horiz_dz * horiz_dz;
            if horiz_len2 <= 1e-9 {
                continue;
            }
            let t = ((point.x - a.x) * horiz_dx + (point.z - a.z) * horiz_dz) / horiz_len2;
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            // Perpendicular horizontal distance from the rod-to-rod line
            let proj_x = a.x + t * horiz_dx;
            let proj_z = a.z + t * horiz_dz;
            let perp2 =
                (point.x - proj_x) * (point.x - proj_x) + (point.z - proj_z) * (point.z - proj_z);

            // Centre of the vertical-plane sphere touching both tips a and b
            let mid = (a + b) * 0.5;
            let half = 0.5 * dist;
            let rise = float::sqrt((radius * radius - half * half).max(0.0));
            let horiz_len = float::sqrt(horiz_len2);
            // Unit normal in the vertical plane containing a and b, pointing upward
            let dy = b.y - a.y;
            let nx = -dy / dist * (horiz_dx / horiz_len);
            let nz = -dy / dist * (horiz_dz / horiz_len);
            let ny = horiz_len / dist;
            let center = Vec3::new(mid.x + rise * nx, mid.y + rise * ny, mid.z + rise * nz);

            // Sphere only bridges cleanly if its bottom does not sink below ground
            if center.y >= ground_y + radius {
                let d_horiz2 = (point.x - center.x) * (point.x - center.x)
                    + (point.z - center.z) * (point.z - center.z);
                if d_horiz2 < radius * radius && perp2 < radius * radius {
                    let y_bridge = center.y - float::sqrt((radius * radius - d_horiz2).max(0.0));
                    if py <= y_bridge {
                        return Ok(true);
                    }
                }
            }
        }
    }

    Ok(false)
}

/// Computes the protected-zone envelope height `y` (metres) at horizontal position `x`
/// in the `z = 0` plane under the rolling-sphere method.
pub fn rolling_sphere_height_2d(
    x: f64,
    rods: &[LightningRod],
    ground_y: f64,
    radius: f64,
) -> Result<f64, LightningError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(LightningError::InvalidSphereRadius { radius });
    }
    let mut best_y = ground_y;

    for rod in rods {
        if !rod.height.is_finite() || rod.height < 0.0 {
            return Err(LightningError::InvalidRodHeight { height: rod.height });
        }
        let h_eff = (rod.base_y + rod.height - ground_y).max(0.0);
        if h_eff <= 0.0 {
            continue;
        }
        let h_clamped = h_eff.min(radius);
        let d_max = float::sqrt((2.0 * radius * h_clamped - h_clamped * h_clamped).max(0.0));
        let r = float::abs(x - rod.x);
        if r < d_max {
            let dr = d_max - r;
            let y_env = ground_y + radius - float::sqrt((radius * radius - dr * dr).max(0.0));
            if y_env > best_y {
                best_y = y_env;
            }
        }
    }

    // Two-rod bridging arcs in z = 0 plane
    for i in 0..rods.len() {
        for j in (i + 1)..rods.len() {
            let (ax, ay) = (rods[i].x, rods[i].base_y + rods[i].height);
            let (bx, by) = (rods[j].x, rods[j].base_y + rods[j].height);
            let (lo, hi) = if ax <= bx { (ax, bx) } else { (bx, ax) };
            if x < lo || x > hi {
                continue;
            }
            let dx = bx - ax;
            let dy = by - ay;
            let dist = float::sqrt(dx * dx + dy * dy);
            if dist <= 1e-9 || dist >= 2.0 * radius {
                continue;
            }
            let mx = 0.5 * (ax + bx);
            let my = 0.5 * (ay + by);
            let rise = float::sqrt((radius * radius - 0.25 * dist * dist).max(0.0));
            // Upward normal to segment (a -> b)
            let (nx, ny) = if dx >= 0.0 {
                (-dy / dist, dx / dist)
            } else {
                (dy / dist, -dx / dist)
            };
            let cx = mx + rise * nx;
            let cy = my + rise * ny;
            if cy >= ground_y + radius {
                let rx = x - cx;
                if rx * rx < radius * radius {
                    let y_bridge = cy - float::sqrt((radius * radius - rx * rx).max(0.0));
                    if y_bridge > best_y {
                        best_y = y_bridge;
                    }
                }
            }
        }
    }

    Ok(best_y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::Rng;

    /// Verifies that a tall grounded mast captures more than half of 100 seeded strikes.
    #[test]
    fn tall_mast_attracts_strikes() {
        let mast = Structure {
            id: 1,
            x_min: 46.0,
            x_max: 50.0,
            top_y: 34.0,
        };
        let structures = [mast];
        let mut hits = 0usize;
        let total = 100usize;
        let mut rng = Rng::new(0x51A7_E001);
        for i in 0..total {
            // Launch across a wide storm corridor centred over the mast.
            let launch_x = rng.range_u32(28, 68) as usize;
            let outcome =
                strike_point_from_x(96, 80, 1.0, launch_x, &[], &structures, 2.0, 100 + i as u64)
                    .expect("strike simulation");
            if outcome.structure_index == Some(0) {
                hits += 1;
            }
        }
        let share = hits as f64 / total as f64;
        assert!(
            share > 0.5,
            "expected tall mast to capture > 50% of 100 strikes, got {hits}/{total} ({share:.2})"
        );
    }

    /// Verifies that a 26 m rod protects an 8.5 m house under a 45 m rolling sphere while a 10 m rod does not.
    #[test]
    fn rolling_sphere_protects_house_beneath_envelope() {
        let rod = LightningRod::new(52.0, 0.0, 0.0, 26.0).expect("valid rod");
        let roof_peak = Vec3::new(62.0, 8.5, 0.0);
        assert!(
            rolling_sphere_protected(roof_peak, &[rod], 0.0, ROLLING_SPHERE_RADIUS_M)
                .expect("rolling sphere check"),
            "26 m rod should protect 8.5 m house 10 m away under 45 m rolling sphere"
        );

        let short_rod = LightningRod::new(52.0, 0.0, 0.0, 10.0).expect("short rod");
        assert!(
            !rolling_sphere_protected(roof_peak, &[short_rod], 0.0, ROLLING_SPHERE_RADIUS_M)
                .expect("rolling sphere check"),
            "10 m rod should leave 8.5 m roof peak 10 m away exposed"
        );

        let env_at_rod =
            rolling_sphere_height_2d(52.0, &[rod], 0.0, ROLLING_SPHERE_RADIUS_M).expect("envelope");
        assert!((env_at_rod - 26.0).abs() < 1e-6);
    }

    /// Verifies two-rod rolling-sphere bridging geometry and invalid rod/sphere parameter errors.
    #[test]
    fn rolling_sphere_two_rod_bridging_and_validation() {
        let a = LightningRod::new(0.0, 0.0, 0.0, 20.0).expect("rod a");
        let b = LightningRod::new(30.0, 0.0, 0.0, 20.0).expect("rod b");
        // Midpoint at x=15 sits under the bridging sphere resting on both tips:
        // half-span = 15, R = 45 -> rise = sqrt(45^2 - 15^2) ≈ 42.426, underside = 20 + 42.426 - 45 = 17.426 m
        let expected_mid = 20.0 + float::sqrt(45.0 * 45.0 - 15.0 * 15.0) - 45.0;
        let mid_env =
            rolling_sphere_height_2d(15.0, &[a, b], 0.0, ROLLING_SPHERE_RADIUS_M).expect("env");
        assert!(
            (mid_env - expected_mid).abs() < 1e-6,
            "got mid_env={mid_env}, expected={expected_mid}"
        );
        assert!(rolling_sphere_protected(
            Vec3::new(15.0, 16.0, 0.0),
            &[a, b],
            0.0,
            ROLLING_SPHERE_RADIUS_M
        )
        .expect("bridge protected"));

        assert_eq!(
            LightningRod::new(0.0, 0.0, 0.0, -1.0).unwrap_err(),
            LightningError::InvalidRodHeight { height: -1.0 }
        );
        assert_eq!(
            rolling_sphere_protected(Vec3::new(0.0, 5.0, 0.0), &[a], 0.0, 0.0).unwrap_err(),
            LightningError::InvalidSphereRadius { radius: 0.0 }
        );
    }

    /// Verifies the high-level strike_point wrapper over a non-empty terrain profile.
    #[test]
    fn strike_point_wrapper_runs_over_terrain() {
        let terrain = vec![2.0; 48];
        let out = strike_point(48, 48, 1.0, &terrain, &[], 2.0, 7).expect("strike_point");
        assert!(out.discharge.is_contacted());
        assert!(out.structure_index.is_none());
    }
}
