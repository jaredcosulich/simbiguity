//! Live engineering readouts and geometric measurement helpers for the
//! Soft Bodies demo.

use simbiguity_physics::SoftBody;

/// Live measurements reported to the demo's readout panel.
#[derive(Debug, Clone, Copy, Default)]
pub struct SoftBodyReadouts {
    /// Elapsed simulation time, seconds.
    pub time: f64,
    /// Current vertical squash/compression of the primary soft body, percent.
    pub squash_pct: f64,
    /// Current volume drift `|V - V₀| / V₀`, percent.
    pub volume_error_pct: f64,
    /// Primary soft body tip deflection (or cushion dent depth), millimetres.
    pub primary_deflection_mm: f64,
    /// Secondary soft body tip deflection (steel rod in wire scene), millimetres.
    pub secondary_deflection_mm: f64,
    /// Peak equivalent plastic strain across all soft bodies, percent.
    pub plastic_strain_pct: f64,
    /// Total tetrahedron count in the active scene.
    pub tet_count: f64,
    /// Whether the presser / lever is currently pressing (`1.0` or `0.0`).
    pub pressing: f64,
}

impl SoftBodyReadouts {
    /// Indexed readout value for the WASM bridge (`0..=7`), or `None`.
    pub fn slot(&self, i: u32) -> Option<f64> {
        match i {
            0 => Some(self.time),
            1 => Some(self.squash_pct),
            2 => Some(self.volume_error_pct),
            3 => Some(self.primary_deflection_mm),
            4 => Some(self.secondary_deflection_mm),
            5 => Some(self.plastic_strain_pct),
            6 => Some(self.tet_count),
            7 => Some(self.pressing),
            _ => None,
        }
    }
}

/// Vertical bounding span `max_y − min_y` of `sb`, metres.
pub(crate) fn y_span(sb: &SoftBody) -> f64 {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in &sb.positions {
        lo = lo.min(p.y);
        hi = hi.max(p.y);
    }
    if hi >= lo {
        hi - lo
    } else {
        0.0
    }
}

/// Lowest current Y among vertices on the central top patch of a cushion.
pub(crate) fn center_top_y(sb: &SoftBody, rest_top: f64) -> f64 {
    let mut lowest = f64::INFINITY;
    for (p, r) in sb.positions.iter().zip(&sb.rest_positions) {
        if r.y >= rest_top - 0.015 && r.x.abs() < 0.065 && r.z.abs() < 0.065 {
            lowest = lowest.min(p.y);
        }
    }
    if lowest.is_finite() {
        lowest
    } else {
        rest_top
    }
}

/// Mean current Y of vertices at the free (`+X`) tip of a cantilevered rod.
pub(crate) fn tip_mean_y(sb: &SoftBody) -> f64 {
    let mut max_x = f64::NEG_INFINITY;
    for p in &sb.rest_positions {
        max_x = max_x.max(p.x);
    }
    let mut sum = 0.0;
    let mut count = 0usize;
    for (p, r) in sb.positions.iter().zip(&sb.rest_positions) {
        if r.x >= max_x - 0.015 {
            sum += p.y;
            count += 1;
        }
    }
    if count > 0 {
        sum / count as f64
    } else {
        0.0
    }
}
