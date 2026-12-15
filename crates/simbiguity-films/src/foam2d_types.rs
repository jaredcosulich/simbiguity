//! Types, parameter validation, von Neumann rate helper, and periodic
//! circular-arc geometry helpers for [`crate::foam2d::Foam2d`].

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float;

use crate::error::{check_non_negative, check_positive, FilmsError};

/// Analytic von Neumann area growth rate `dA/dt = (π / 3) κ (n − 6)` for a
/// 2D foam cell with `n` sides and effective gas diffusivity `kappa`.
pub fn von_neumann_rate(sides: usize, kappa: f64) -> f64 {
    if !kappa.is_finite() {
        return 0.0;
    }
    (PI / 3.0) * kappa * (sides as f64 - 6.0)
}

/// Parameters controlling [`crate::foam2d::Foam2d`] gas diffusion and topology
/// transitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Foam2dParams {
    /// Effective gas-permeability / diffusion constant `κ` in von Neumann's
    /// law `dA/dt = (π/3) κ (n − 6)` (default `0.15`).
    pub kappa: f64,
    /// Film line tension `γ` scaling cell pressures `p_i − p_j = γ K_e`
    /// (default `1.0`).
    pub line_tension: f64,
    /// Minimum chord length (in units of `√⟨A₀⟩`) triggering a T1 swap.
    pub t1_length_ratio: f64,
    /// Minimum cell area (in units of `⟨A₀⟩`) triggering T2 removal when
    /// `n <= 3`.
    pub t2_area_ratio: f64,
    /// Number of inner vertex/pressure relaxation passes per simulation step.
    pub relax_iters: usize,
}

impl Default for Foam2dParams {
    fn default() -> Self {
        Self {
            kappa: 0.15,
            line_tension: 1.0,
            t1_length_ratio: 0.065,
            t2_area_ratio: 0.015,
            relax_iters: 12,
        }
    }
}

impl Foam2dParams {
    pub(crate) fn validate(&self) -> Result<(), FilmsError> {
        check_non_negative("kappa", self.kappa)?;
        check_positive("line_tension", self.line_tension)?;
        check_positive("t1_length_ratio", self.t1_length_ratio)?;
        check_positive("t2_area_ratio", self.t2_area_ratio)?;
        if self.relax_iters == 0 {
            return Err(FilmsError::InvalidGeometry {
                name: "relax_iters",
                value: 0,
            });
        }
        Ok(())
    }
}

/// One bubble cell in a [`crate::foam2d::Foam2d`] network.
#[derive(Debug, Clone, PartialEq)]
pub struct FoamCell {
    /// Stable cell identifier.
    pub id: usize,
    /// Number of topological sides `n`.
    pub sides: usize,
    /// Physical bubble area (polygon area plus circular-arc lens corrections).
    pub area: f64,
    /// Excess gas pressure relative to the foam mean.
    pub pressure: f64,
    /// Cell centroid `(x, y)` in `[0, L) × [0, L)`.
    pub centroid: [f64; 2],
    /// Ordered CCW vertex indices around the cell boundary.
    pub vertices: Vec<usize>,
    /// Ordered CCW edge indices around the cell boundary.
    pub edges: Vec<usize>,
    /// Whether the cell is still alive (`false` after T2 disappearance).
    pub alive: bool,
}

/// One circular-arc soap film separating two bubbles in [`crate::foam2d::Foam2d`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoamEdge {
    /// Start vertex index.
    pub v0: usize,
    /// End vertex index.
    pub v1: usize,
    /// Cell on the left of `v0 -> v1` (CCW interior).
    pub left: usize,
    /// Cell on the right of `v0 -> v1`.
    pub right: usize,
    /// Signed arc curvature `K = (p_left − p_right) / γ` (positive bulges into
    /// `right`).
    pub curvature: f64,
    /// Circular-arc half-turning angle `α = ½ K L` in radians (`|α| < π/2`).
    pub half_angle: f64,
    /// Whether this edge is active.
    pub alive: bool,
}

/// Observable state of [`crate::foam2d::Foam2d`].
#[derive(Debug, Clone, PartialEq)]
pub struct Foam2dState {
    /// Periodic box side length `L`.
    pub box_size: f64,
    /// Vertex positions `(x, y)` wrapped in `[0, L)²`.
    pub vertices: Vec<[f64; 2]>,
    /// Whether each vertex is active.
    pub vertex_alive: Vec<bool>,
    /// Circular-arc edges.
    pub edges: Vec<FoamEdge>,
    /// Foam cells.
    pub cells: Vec<FoamCell>,
    /// Elapsed simulation time `t`.
    pub time_s: f64,
    /// Completed simulation steps.
    pub steps: u64,
    /// Cumulative T1 topological neighbour swaps performed.
    pub t1_count: u64,
    /// Cumulative T2 cell disappearances performed.
    pub t2_count: u64,
}

/// External inputs accepted by [`crate::foam2d::Foam2d`] via
/// [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Foam2dInput {
    /// Updates the gas diffusion constant `κ >= 0`.
    SetKappa(f64),
}

/// Complete serialisable snapshot of [`crate::foam2d::Foam2d`].
#[derive(Debug, Clone, PartialEq)]
pub struct Foam2dSnapshot {
    pub(crate) params: Foam2dParams,
    pub(crate) state: Foam2dState,
    pub(crate) target_areas: Vec<f64>,
    pub(crate) initial_mean_area: f64,
}

#[inline]
pub(crate) fn wrap_coord(x: f64, l: f64) -> f64 {
    let mut r = x - float::floor(x / l) * l;
    if r >= l {
        r -= l;
    }
    if r < 0.0 {
        r += l;
    }
    r
}

#[inline]
pub(crate) fn wrap_delta(dx: f64, l: f64) -> f64 {
    let half = 0.5 * l;
    let mut d = dx;
    if d > half {
        d -= l;
    } else if d < -half {
        d += l;
    }
    d
}

#[inline]
pub(crate) fn circular_lens_area(chord: f64, alpha: f64) -> f64 {
    let a = float::abs(alpha);
    let mag = if a < 1e-4 {
        (chord * chord / 6.0) * a * (1.0 + (2.0 / 15.0) * a * a)
    } else {
        let (sa, ca) = float::sin_cos(a);
        (chord * chord * 0.25) * (a - sa * ca) / (sa * sa)
    };
    if alpha < 0.0 {
        -mag
    } else {
        mag
    }
}

pub(crate) fn polygon_area_and_centroid(
    all_vertices: &[[f64; 2]],
    verts: &[usize],
    box_size: f64,
) -> (f64, [f64; 2]) {
    let n = verts.len();
    if n < 3 {
        return (0.0, [0.0, 0.0]);
    }
    let origin = all_vertices[verts[0]];
    let mut pts = Vec::with_capacity(n);
    pts.push([0.0_f64, 0.0_f64]);
    let mut prev = origin;
    let mut acc = [0.0_f64, 0.0_f64];
    for &vid in &verts[1..] {
        let cur = all_vertices[vid];
        acc[0] += wrap_delta(cur[0] - prev[0], box_size);
        acc[1] += wrap_delta(cur[1] - prev[1], box_size);
        pts.push(acc);
        prev = cur;
    }

    let mut area2 = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..n {
        let p0 = pts[i];
        let p1 = pts[(i + 1) % n];
        let cross = p0[0] * p1[1] - p1[0] * p0[1];
        area2 += cross;
        cx += (p0[0] + p1[0]) * cross;
        cy += (p0[1] + p1[1]) * cross;
    }
    let area = 0.5 * float::abs(area2);
    let centroid = if float::abs(area2) > 1e-14 {
        [
            wrap_coord(origin[0] + cx / (3.0 * area2), box_size),
            wrap_coord(origin[1] + cy / (3.0 * area2), box_size),
        ]
    } else {
        let mut sx = 0.0;
        let mut sy = 0.0;
        for p in &pts {
            sx += p[0];
            sy += p[1];
        }
        [
            wrap_coord(origin[0] + sx / n as f64, box_size),
            wrap_coord(origin[1] + sy / n as f64, box_size),
        ]
    };
    (area, centroid)
}
