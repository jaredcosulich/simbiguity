//! Reynolds boids with Ballerini topological k-nearest neighbours, limited
//! field of view, turn-rate and speed limits, banking roll, obstacles, wind
//! drift, and short-range personal-space clearance.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sqrt;
use simbiguity_math::{Quat, Vec3};

use crate::clearance::project_clearance;
pub use crate::environment::{orientation_from_velocity, Bounds, Obstacle};
use crate::neighbours::{cell_coords, resize_buf, CellNbrRanges, SpatialHash, FLAG_CLOSE};
use crate::predator::Predator;
use crate::species::Species;
use crate::steering::{compute_boid_step, StepParams, MAX_K};

/// One animal in a [`crate::Flock`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boid {
    /// World-space position, m.
    pub position: Vec3,
    /// World-space velocity, m/s.
    pub velocity: Vec3,
    /// Smoothed banking roll angle around the velocity axis, rad.
    pub bank_rad: f64,
    /// Current predator alarm / agitation level (`0.0` calm, `1.0` alarmed).
    pub agitation: f64,
}

impl Boid {
    /// Builds a unit orientation quaternion for rendering this animal.
    ///
    /// Local `+Z` aligns with `velocity` (nose forward), `+Y` is dorsal up
    /// tilted by [`Self::bank_rad`], and `+X` points right.
    pub fn orientation(&self) -> Quat {
        orientation_from_velocity(self.velocity, self.bank_rad)
    }
}

/// Reusable scratch buffers for zero-allocation boid stepping.
#[derive(Debug, Default)]
pub(crate) struct BoidScratch {
    pub positions: Vec<Vec3>,
    pub next: Vec<Boid>,
    /// Reused as per-agent wander vector during steering and as clearance
    /// displacement during `project_clearance`.
    pub disp: Vec<Vec3>,
    pub flags: Vec<u8>,
    pub work_indices: Vec<usize>,
    pub sep_buf: Vec<(u64, Vec3)>,
}

const ZERO_BOID: Boid = Boid {
    position: Vec3::ZERO,
    velocity: Vec3::ZERO,
    bank_rad: 0.0,
    agitation: 0.0,
};

/// Copies boid positions into a contiguous `Vec3` buffer.
#[inline(never)]
pub(crate) fn copy_positions(boids: &[Boid], dst: &mut [Vec3]) {
    for (out, b) in dst.iter_mut().zip(boids.iter()) {
        *out = b.position;
    }
}

/// Draws per-agent wander vectors in deterministic `0..n` order.
#[inline(never)]
fn draw_wander(rng: &mut Rng, wander_scale: f64, out: &mut [Vec3]) {
    for w in out {
        let jx = rng.next_f64() * 2.0 - 1.0;
        let jy = (rng.next_f64() * 2.0 - 1.0) * 0.5;
        let jz = rng.next_f64() * 2.0 - 1.0;
        *w = Vec3::new(jx * wander_scale, jy * wander_scale, jz * wander_scale);
    }
}

/// Integrates boid positions and reflects any agent reaching the ground plane.
#[inline(never)]
fn integrate_boids(boids: &mut [Boid], species: &Species, floor_y: f64, dt: f64, next: &[Boid]) {
    for (b, nb) in boids.iter_mut().zip(next.iter()) {
        let mut vel = nb.velocity;
        let mut pos = b.position + vel * dt;
        if pos.y < floor_y {
            pos.y = floor_y;
            if vel.y < 0.0 {
                vel.y = -vel.y * 0.25;
                let s = vel.length().max(1e-6);
                vel =
                    vel * (simbiguity_math::clamp_f64(s, species.min_speed, species.max_speed) / s);
            }
        }
        b.position = pos;
        b.velocity = vel;
        b.bank_rad = nb.bank_rad;
        b.agitation = nb.agitation;
    }
}

/// Advances `boids` by one fixed step `dt` (s).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_boids(
    boids: &mut [Boid],
    species: &Species,
    bounds: &Bounds,
    obstacles: &[Obstacle],
    predator: &Predator,
    wind: Vec3,
    dt: f64,
    rng: &mut Rng,
    hash: &mut SpatialHash,
    scratch: &mut BoidScratch,
) {
    let n = boids.len();
    if n == 0 || dt <= 0.0 {
        return;
    }

    resize_buf(&mut scratch.positions, n, Vec3::ZERO);
    resize_buf(&mut scratch.next, n, ZERO_BOID);
    resize_buf(&mut scratch.flags, n, 0);
    copy_positions(boids, &mut scratch.positions);

    let cell_size = (species.separation_radius * 3.8)
        .max(species.perception_radius * 0.24)
        .max(0.6);
    hash.rebuild(&scratch.positions, cell_size);

    let min_sep = species.separation_radius * 0.985;
    let params = StepParams::build(n, species, bounds, obstacles, predator, wind, dt, min_sep);

    if params.has_wander {
        resize_buf(&mut scratch.disp, n, Vec3::ZERO);
        draw_wander(rng, species.wander_noise * sqrt(dt), &mut scratch.disp);
    }

    if scratch.sep_buf.capacity() < 64 {
        scratch.sep_buf.reserve(64 - scratch.sep_buf.len());
    }

    let mut any_close = false;
    let mut nearest = [(0usize, 0.0f64); MAX_K];
    let mut cursor = 0usize;
    let mut nbr = CellNbrRanges::default();
    let use_dense_cells = hash.is_dense() && !params.single_agent;
    let sorted_idx = hash.sorted_indices();

    loop {
        let (slot_start, slot_end) = if use_dense_cells {
            match hash.next_dense_cell(&mut cursor, &mut nbr) {
                Some(range) => range,
                None => break,
            }
        } else if cursor == 0 {
            cursor = 1;
            (0, n)
        } else {
            break;
        };

        for slot in slot_start..slot_end {
            let i = if use_dense_cells {
                sorted_idx[slot] as usize
            } else {
                if !params.single_agent {
                    let (cx, cy, cz) = cell_coords(boids[slot].position, hash.inv_cell());
                    hash.fill_cell_nbr_ranges(cx, cy, cz, &mut nbr);
                }
                slot
            };
            let w = if params.has_wander {
                scratch.disp[i]
            } else {
                Vec3::ZERO
            };
            let (nb, is_close) = compute_boid_step(
                i,
                use_dense_cells.then_some(slot),
                &nbr,
                boids,
                &params,
                hash,
                w,
                &mut nearest,
                &mut scratch.sep_buf,
            );
            scratch.next[i] = nb;
            scratch.flags[i] = if is_close { FLAG_CLOSE } else { 0 };
            any_close |= is_close;
        }
    }

    let floor_y = bounds.ground_y + 0.1;
    integrate_boids(boids, species, floor_y, dt, &scratch.next);

    if n > 1 && species.separation_weight > 0.0 && any_close {
        project_clearance(boids, min_sep, cell_size, floor_y, hash, scratch);
    }
}
