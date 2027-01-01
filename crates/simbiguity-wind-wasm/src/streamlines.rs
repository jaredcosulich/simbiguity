//! Dynamic 3D wind streamline ribbon integration and in-place [`Mesh`]
//! generation for `simbiguity-wind-wasm`.

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;
use simbiguity_wind::WindField;

use crate::presets::{world_to_render, WORLD_SPAN_M};

const STREAMLINE_STEPS: usize = 20;
const STREAMLINE_MAX_PTS: usize = STREAMLINE_STEPS + 1;
const STREAMLINE_COUNT: usize = 2 * 5 * 2;
const MAX_STREAMLINE_VERTS: usize = STREAMLINE_COUNT * STREAMLINE_MAX_PTS * 2 * 6;
const MAX_STREAMLINE_INDICES: usize = STREAMLINE_COUNT * STREAMLINE_STEPS * 12;

/// Pre-allocates an empty streamline ribbon [`Mesh`] with enough capacity to
/// hold all 20 streamlines without reallocating as ribbons shift between
/// ambient and fast buckets.
pub(crate) fn create_streamline_mesh() -> Mesh {
    Mesh {
        vertices: Vec::with_capacity(MAX_STREAMLINE_VERTS),
        surface: Vec::with_capacity(MAX_STREAMLINE_VERTS),
        indices: Vec::with_capacity(MAX_STREAMLINE_INDICES),
    }
}

/// Rebuilds 3D tapered wind streamline ribbons integrated through [`WindField`]
/// across multiple heights above ground directly into existing `ambient` and
/// `fast` [`Mesh`] buffers with zero heap allocations.
pub(crate) fn build_streamline_meshes(
    wf: &WindField,
    phase_s: f64,
    ambient: &mut Mesh,
    fast: &mut Mesh,
) {
    ambient.vertices.clear();
    ambient.surface.clear();
    ambient.indices.clear();
    fast.vertices.clear();
    fast.surface.clear();
    fast.indices.clear();

    let mean_speed = wf.state().mean_speed_m_s;
    if mean_speed <= 0.15 {
        return;
    }

    // Seed streamlines on a regular 5 × 2 grid in the upwind/central landscape.
    let z_fracs = [0.16, 0.33, 0.50, 0.67, 0.84];
    let agl_layers = [12.0, 32.0];
    let x_starts = [0.06, 0.42];
    let ds_m = 14.0;
    // Animated pulse offset slides ribbon dash window gently downwind.
    let dash_shift = (phase_s * mean_speed * 0.45) % 80.0;

    let mut pts = [Vec3::ZERO; STREAMLINE_MAX_PTS];

    for &agl in &agl_layers {
        for &zf in &z_fracs {
            for &xf in &x_starts {
                let mut start = Vec3::new(
                    xf * WORLD_SPAN_M + (dash_shift * 0.35),
                    0.0,
                    zf * WORLD_SPAN_M,
                );
                if start.x >= WORLD_SPAN_M - 10.0 {
                    start.x -= WORLD_SPAN_M * 0.75;
                }
                start.y = wf.terrain_height_at(start.x, start.z) + agl;

                let (count, speed_sum) = trace_streamline(wf, start, ds_m, &mut pts);
                if count < 3 {
                    continue;
                }
                let avg_speed = speed_sum / count as f64;
                let target = if avg_speed > mean_speed * 1.18 {
                    &mut *fast
                } else {
                    &mut *ambient
                };
                append_ribbon(target, &pts[..count], 0.18);
            }
        }
    }
}

/// Integrates one streamline polyline from world position `start` using
/// midpoint (RK2) steps of length `ds_m`, writing render-space points into
/// `pts` and returning `(point_count, speed_sum)`.
pub(crate) fn trace_streamline(
    wf: &WindField,
    start: Vec3,
    ds_m: f64,
    pts: &mut [Vec3; STREAMLINE_MAX_PTS],
) -> (usize, f64) {
    let (count, speed_sum) = wf.trace_streamline_rk2(start, 2.5, ds_m, 4.0, pts);
    for p in &mut pts[..count] {
        *p = world_to_render(*p);
    }
    (count, speed_sum)
}

/// Appends a double-sided tapered 3D ribbon along polyline `pts` into `out`.
fn append_ribbon(out: &mut Mesh, pts: &[Vec3], half_width: f64) {
    let count = pts.len();
    if count < 2 {
        return;
    }
    let base = (out.vertices.len() / 6) as u32;
    for (i, &p) in pts.iter().enumerate() {
        let tang = if i == 0 {
            pts[1] - pts[0]
        } else if i + 1 == count {
            pts[i] - pts[i - 1]
        } else {
            pts[i + 1] - pts[i - 1]
        };
        let t_dir = tang.normalize().unwrap_or(Vec3::X);
        let side = t_dir.cross(Vec3::Y).normalize().unwrap_or(Vec3::Z);
        let normal = side.cross(t_dir).normalize().unwrap_or(Vec3::Y);
        // Taper sharply at tail and form an arrowhead flare near the leading tip.
        let frac = i as f64 / (count - 1) as f64;
        let width_scale = if frac > 0.84 {
            (1.0 - frac) / 0.16 * 1.9
        } else {
            0.35 + 0.65 * frac
        };
        let hw = half_width * width_scale;
        let left = p - side * hw;
        let right = p + side * hw;
        out.vertices.extend_from_slice(&[
            left.x as f32,
            left.y as f32,
            left.z as f32,
            normal.x as f32,
            normal.y as f32,
            normal.z as f32,
        ]);
        out.vertices.extend_from_slice(&[
            right.x as f32,
            right.y as f32,
            right.z as f32,
            normal.x as f32,
            normal.y as f32,
            normal.z as f32,
        ]);
        out.surface.extend_from_slice(&[
            frac as f32,
            0.0,
            t_dir.x as f32,
            t_dir.y as f32,
            t_dir.z as f32,
            1.0,
        ]);
        out.surface.extend_from_slice(&[
            frac as f32,
            1.0,
            t_dir.x as f32,
            t_dir.y as f32,
            t_dir.z as f32,
            1.0,
        ]);
    }
    for i in 0..(count - 1) {
        let a = base + (i * 2) as u32;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        // Double-sided so ribbons stay visible from any orbit angle.
        out.indices
            .extend_from_slice(&[a, b, c, b, d, c, a, c, b, b, c, d]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_terrain, build_wind_field, SceneKind};

    /// Verifies `create_streamline_mesh` pre-reserves worst-case ribbon buffer
    /// capacity and `build_streamline_meshes` refills both buckets in place
    /// without growing capacity, while clearing both in still air.
    #[test]
    fn build_streamline_meshes_reuses_buffers_and_handles_still_air() {
        let terrain = build_preset_terrain(SceneKind::WindOverRidge, 0.03);
        let mut wf =
            build_wind_field(SceneKind::WindOverRidge, &terrain, 11.0, 270.0).expect("ridge field");

        let mut amb = create_streamline_mesh();
        let mut fast = create_streamline_mesh();
        let amb_cap = (
            amb.vertices.capacity(),
            amb.surface.capacity(),
            amb.indices.capacity(),
        );
        let fast_cap = (
            fast.vertices.capacity(),
            fast.surface.capacity(),
            fast.indices.capacity(),
        );

        build_streamline_meshes(&wf, 0.25, &mut amb, &mut fast);
        assert!(!amb.vertices.is_empty() || !fast.vertices.is_empty());
        assert!(
            !fast.indices.is_empty(),
            "ridge should produce fast crest ribbons"
        );
        assert_eq!(
            (
                amb.vertices.capacity(),
                amb.surface.capacity(),
                amb.indices.capacity()
            ),
            amb_cap
        );
        assert_eq!(
            (
                fast.vertices.capacity(),
                fast.surface.capacity(),
                fast.indices.capacity()
            ),
            fast_cap
        );

        // Still air clears both meshes cleanly without panic.
        wf.set_mean_wind(0.0, 270.0, 10.0).expect("still air");
        build_streamline_meshes(&wf, 1.0, &mut amb, &mut fast);
        assert!(amb.vertices.is_empty() && amb.indices.is_empty());
        assert!(fast.vertices.is_empty() && fast.indices.is_empty());
    }

    /// Verifies `trace_streamline` stops immediately outside domain bounds and
    /// integrates a multi-point ridge-hugging path inside the domain, and
    /// `append_ribbon` ignores degenerate polylines while emitting valid quads.
    #[test]
    fn trace_streamline_and_append_ribbon_handle_bounds_and_short_polylines() {
        let terrain = build_preset_terrain(SceneKind::WindOverRidge, 0.03);
        let wf =
            build_wind_field(SceneKind::WindOverRidge, &terrain, 11.0, 270.0).expect("ridge field");

        let mut pts = [Vec3::ZERO; STREAMLINE_MAX_PTS];
        let (oob_count, _) = trace_streamline(&wf, Vec3::new(1.0, 20.0, 240.0), 14.0, &mut pts);
        assert_eq!(oob_count, 0);

        let start = Vec3::new(60.0, wf.terrain_height_at(60.0, 240.0) + 12.0, 240.0);
        let (count, speed_sum) = trace_streamline(&wf, start, 14.0, &mut pts);
        assert!(count >= 5, "expected >= 5 points, got {count}");
        assert!(speed_sum > 0.0);

        let mut mesh = Mesh::default();
        append_ribbon(&mut mesh, &pts[..1], 0.18);
        assert!(mesh.vertices.is_empty());

        append_ribbon(&mut mesh, &pts[..count], 0.18);
        assert_eq!(mesh.vertices.len(), count * 2 * 6);
        assert_eq!(mesh.surface.len(), count * 2 * 6);
        assert_eq!(mesh.indices.len(), (count - 1) * 12);
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
    }
}
