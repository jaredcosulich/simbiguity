//! Rotational (`lathe`) and path-following (`sweep`) surface-of-revolution and
//! profile extrusion builders on [`TriMesh`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::{float, Vec3};

use crate::shapes::{dedup_path, path_tangent};
use crate::TriMesh;

impl TriMesh {
    /// Revolves a 2D `(radius, y)` profile around the `+Y` axis over `segments`
    /// steps, producing turned legs, lamp bases, cups and bottles with outward
    /// normals and smooth UVs.
    ///
    /// `profile` is ordered bottom-to-top so that each segment's outward 2D
    /// normal is `(dy, -dr)`. Consecutive profile segments meeting at more
    /// than 45° are split into crisp creases so flat caps and sharp shoulders
    /// keep flat normals while smooth curves share averaged normals. Profiles
    /// starting and ending on the axis (`r == 0`) close into watertight solids.
    /// Fewer than two distinct points give an empty mesh.
    #[inline(never)]
    pub fn lathe(profile: &[[f64; 2]], segments: u32) -> TriMesh {
        let mut pts: Vec<[f64; 2]> = Vec::with_capacity(profile.len());
        for &[r, y] in profile {
            let r = r.max(0.0);
            if pts.last().map_or(true, |&[pr, py]| {
                let (dr, dy) = (r - pr, y - py);
                dr * dr + dy * dy > 1e-24
            }) {
                pts.push([r, y]);
            }
        }
        if pts.len() < 2 {
            return TriMesh::default();
        }
        let segments = segments.max(3);
        let spans = lathe_smooth_spans(&pts);

        let mut m = TriMesh::default();
        let cols = segments + 1;
        for span in spans {
            if span.len() < 2 {
                continue;
            }
            let base = m.vertex_count() as u32;
            for &[r, y, nr, ny, v] in &span {
                for i in 0..=segments {
                    let u = f64::from(i) / f64::from(segments);
                    let (s, c) = float::sin_cos(TAU * u);
                    let n = Vec3::new(nr * s, ny, nr * c).normalize().unwrap_or(Vec3::Y);
                    m.push(
                        Vec3::new(r * s, y, r * c),
                        n,
                        [u, v],
                        Vec3::new(c, 0.0, -s),
                        1.0,
                    );
                }
            }
            for row in 0..span.len() - 1 {
                let r0 = span[row][0];
                let r1 = span[row + 1][0];
                let row_a = base + (row as u32) * cols;
                let row_b = row_a + cols;
                for c in 0..segments {
                    let a0 = row_a + c;
                    let a1 = a0 + 1;
                    let b0 = row_b + c;
                    let b1 = b0 + 1;
                    if r0 <= 1e-12 && r1 <= 1e-12 {
                        continue;
                    } else if r0 <= 1e-12 {
                        m.tri(a0, b1, b0);
                    } else if r1 <= 1e-12 {
                        m.tri(a0, a1, b1);
                    } else {
                        m.quad(a0, a1, b1, b0);
                    }
                }
            }
        }
        m
    }

    /// Sweeps a closed 2D cross-section `profile` along a 3D `path`, producing
    /// a watertight solid for mouldings, picture frames, architraves and rails.
    ///
    /// Each profile point `[u, v]` lies in the path frame's `(left, up)` plane
    /// (`left × up = tangent`, with `up ≈ +Y` for horizontal runs). Winding is
    /// normalized to counter-clockwise so normals always point outward.
    ///
    /// If `path` ends where it began (`first.distance(last) <= 1e-9` with at
    /// least 3 distinct points), the sweep closes seamlessly into a loop with
    /// mitred corners. Otherwise both ends are closed with ear-clipped caps.
    /// Fewer than three distinct profile points or two distinct path points
    /// give an empty mesh.
    #[inline(never)]
    pub fn sweep(profile: &[[f64; 2]], path: &[Vec3]) -> TriMesh {
        let prof = clean_closed_profile(profile);
        if prof.len() < 3 {
            return TriMesh::default();
        }
        let mut pts = dedup_path(path);
        let closed_path = pts.len() >= 4 && pts[0].distance(*pts.last().unwrap_or(&pts[0])) <= 1e-9;
        if closed_path {
            pts.pop();
        }
        if pts.len() < 2 || (closed_path && pts.len() < 3) {
            return TriMesh::default();
        }

        let frames = compute_sweep_frames(&pts, closed_path);
        let rings = build_sweep_rings(&pts, &prof, &frames, closed_path);

        let mut m = TriMesh::default();
        emit_sweep_sides(&mut m, &pts, &prof, &rings, closed_path);
        if !closed_path {
            emit_sweep_caps(&mut m, &prof, &frames, &rings);
        }
        m
    }
}

/// Splits a lathe profile into smooth spans at creases steeper than 45°,
/// emitting `[r, y, nr, ny, v]` rows with arc-length `v` in `[0, 1]`.
fn lathe_smooth_spans(pts: &[[f64; 2]]) -> Vec<Vec<[f64; 5]>> {
    let n_seg = pts.len() - 1;
    let mut arc = Vec::with_capacity(pts.len());
    arc.push(0.0);
    let mut seg_normals: Vec<[f64; 2]> = Vec::with_capacity(n_seg);
    let mut total_len = 0.0;
    for k in 0..n_seg {
        let dr = pts[k + 1][0] - pts[k][0];
        let dy = pts[k + 1][1] - pts[k][1];
        let len = float::sqrt(dr * dr + dy * dy).max(1e-15);
        total_len += len;
        arc.push(total_len);
        seg_normals.push([dy / len, -dr / len]);
    }
    let inv_len = if total_len > 1e-15 {
        1.0 / total_len
    } else {
        1.0
    };

    const CREASE_COS: f64 = core::f64::consts::FRAC_1_SQRT_2;
    let mut spans: Vec<Vec<[f64; 5]>> = Vec::new();
    let mut current: Vec<[f64; 5]> = alloc::vec![[
        pts[0][0],
        pts[0][1],
        seg_normals[0][0],
        seg_normals[0][1],
        0.0,
    ]];
    for k in 1..pts.len() {
        let v = arc[k] * inv_len;
        if k == pts.len() - 1 {
            let n = seg_normals[k - 1];
            current.push([pts[k][0], pts[k][1], n[0], n[1], v]);
            spans.push(current);
            current = Vec::new();
        } else {
            let n0 = seg_normals[k - 1];
            let n1 = seg_normals[k];
            let dot = n0[0] * n1[0] + n0[1] * n1[1];
            if dot >= CREASE_COS {
                let nx = n0[0] + n1[0];
                let ny = n0[1] + n1[1];
                let nl = float::sqrt(nx * nx + ny * ny).max(1e-15);
                current.push([pts[k][0], pts[k][1], nx / nl, ny / nl, v]);
            } else {
                current.push([pts[k][0], pts[k][1], n0[0], n0[1], v]);
                spans.push(current);
                current = alloc::vec![[pts[k][0], pts[k][1], n1[0], n1[1], v]];
            }
        }
    }
    spans
}

/// Computes parallel-transport `(left, up, tangent)` frames along `pts`,
/// distributing any closed-loop holonomy twist evenly around the loop.
fn compute_sweep_frames(pts: &[Vec3], closed_path: bool) -> Vec<(Vec3, Vec3, Vec3)> {
    let n = pts.len();
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        tangents.push(sweep_tangent(pts, i, closed_path));
    }

    let t0 = tangents[0];
    let v_seed = if t0.y.abs() < 0.95 { Vec3::Y } else { Vec3::Z };
    let u0 = v_seed.cross(t0).normalize().unwrap_or(Vec3::X);
    let v0 = t0.cross(u0).normalize().unwrap_or(Vec3::Y);

    let mut frames: Vec<(Vec3, Vec3, Vec3)> = Vec::with_capacity(n);
    frames.push((u0, v0, t0));
    let mut cur_u = u0;
    let mut prev_t = t0;
    for &t in tangents.iter().skip(1) {
        cur_u = transport_axis(cur_u, prev_t, t);
        let cur_v = t.cross(cur_u).normalize().unwrap_or(Vec3::Y);
        frames.push((cur_u, cur_v, t));
        prev_t = t;
    }

    if closed_path {
        let end_u = transport_axis(cur_u, prev_t, t0);
        let cos_a = end_u.dot(u0).clamp(-1.0, 1.0);
        let sin_a = t0.dot(end_u.cross(u0));
        let twist = float::atan2(sin_a, cos_a);
        if twist.abs() > 1e-9 {
            for (i, frame) in frames.iter_mut().enumerate().skip(1) {
                let frac = (i as f64) / (n as f64);
                let (sa, ca) = float::sin_cos(twist * frac);
                let (u, v, _) = *frame;
                frame.0 = (u * ca + v * sa).normalize().unwrap_or(u);
                frame.1 = (v * ca - u * sa).normalize().unwrap_or(v);
            }
        }
    }
    frames
}

/// Evaluates mitre-stretched 3D cross-section rings at every path station.
fn build_sweep_rings(
    pts: &[Vec3],
    prof: &[[f64; 2]],
    frames: &[(Vec3, Vec3, Vec3)],
    closed_path: bool,
) -> Vec<Vec<Vec3>> {
    let n = pts.len();
    let p_len = prof.len();
    let mut rings: Vec<Vec<Vec3>> = Vec::with_capacity(n);
    for i in 0..n {
        let (u_ax, v_ax, t) = frames[i];
        let (bend, stretch) = sweep_mitre(pts, i, t, closed_path);
        let mut ring = Vec::with_capacity(p_len);
        for &[px, py] in prof {
            let local = u_ax * px + v_ax * py;
            let off = local + bend * (local.dot(bend) * (stretch - 1.0));
            ring.push(pts[i] + off);
        }
        rings.push(ring);
    }
    rings
}

/// Emits side quads with metric path/profile UVs for every segment of the sweep.
fn emit_sweep_sides(
    m: &mut TriMesh,
    pts: &[Vec3],
    prof: &[[f64; 2]],
    rings: &[Vec<Vec3>],
    closed_path: bool,
) {
    let n = pts.len();
    let p_len = prof.len();
    let seg_count = if closed_path { n } else { n - 1 };

    let mut path_s = Vec::with_capacity(n + 1);
    path_s.push(0.0);
    for i in 0..seg_count {
        let next = (i + 1) % n;
        let prev_val = *path_s.last().unwrap_or(&0.0);
        path_s.push(prev_val + pts[i].distance(pts[next]));
    }
    let mut prof_s = Vec::with_capacity(p_len + 1);
    prof_s.push(0.0);
    for k in 0..p_len {
        let kn = (k + 1) % p_len;
        let dx = prof[kn][0] - prof[k][0];
        let dy = prof[kn][1] - prof[k][1];
        let prev_val = *prof_s.last().unwrap_or(&0.0);
        prof_s.push(prev_val + float::sqrt(dx * dx + dy * dy));
    }

    for i in 0..seg_count {
        let i_next = (i + 1) % n;
        let u_a = path_s[i];
        let u_b = path_s[i + 1];
        for k in 0..p_len {
            let kn = (k + 1) % p_len;
            let p00 = rings[i][k];
            let p01 = rings[i][kn];
            let p11 = rings[i_next][kn];
            let p10 = rings[i_next][k];
            let normal = (p01 - p00).cross(p10 - p00).normalize().unwrap_or(Vec3::Y);
            let tangent = (p10 - p00).normalize().unwrap_or(Vec3::X);
            let v_a = prof_s[k];
            let v_b = prof_s[kn];
            let a = m.push(p00, normal, [u_a, v_a], tangent, -1.0);
            let b = m.push(p01, normal, [u_a, v_b], tangent, -1.0);
            let c = m.push(p11, normal, [u_b, v_b], tangent, -1.0);
            let d = m.push(p10, normal, [u_b, v_a], tangent, -1.0);
            m.quad(a, b, c, d);
        }
    }
}

/// Emits ear-clipped start and end caps for open sweep paths.
fn emit_sweep_caps(
    m: &mut TriMesh,
    prof: &[[f64; 2]],
    frames: &[(Vec3, Vec3, Vec3)],
    rings: &[Vec<Vec3>],
) {
    let p_len = prof.len();
    let cap_tris = ear_clip_2d(prof);
    let (u_start, _, t_start) = frames[0];
    let start_base = m.vertex_count() as u32;
    for k in 0..p_len {
        m.push(
            rings[0][k],
            -t_start,
            [prof[k][0], prof[k][1]],
            -u_start,
            1.0,
        );
    }
    for [a, b, c] in &cap_tris {
        m.tri(
            start_base + *a as u32,
            start_base + *c as u32,
            start_base + *b as u32,
        );
    }

    let last = rings.len() - 1;
    let (u_end, _, t_end) = frames[last];
    let end_base = m.vertex_count() as u32;
    for k in 0..p_len {
        m.push(rings[last][k], t_end, [prof[k][0], prof[k][1]], u_end, 1.0);
    }
    for [a, b, c] in &cap_tris {
        m.tri(
            end_base + *a as u32,
            end_base + *b as u32,
            end_base + *c as u32,
        );
    }
}

/// Deduplicates a 2D closed profile and ensures counter-clockwise winding
/// (positive signed area).
fn clean_closed_profile(profile: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(profile.len());
    for &[x, y] in profile {
        if pts.last().map_or(true, |&[px, py]| {
            let (dx, dy) = (x - px, y - py);
            dx * dx + dy * dy > 1e-18
        }) {
            pts.push([x, y]);
        }
    }
    if pts.len() >= 2 {
        let [fx, fy] = pts[0];
        let [lx, ly] = pts[pts.len() - 1];
        if (fx - lx) * (fx - lx) + (fy - ly) * (fy - ly) <= 1e-18 {
            pts.pop();
        }
    }
    if pts.len() < 3 {
        return Vec::new();
    }
    let mut area2 = 0.0;
    for k in 0..pts.len() {
        let kn = (k + 1) % pts.len();
        area2 += pts[k][0] * pts[kn][1] - pts[kn][0] * pts[k][1];
    }
    if area2.abs() < 1e-18 {
        return Vec::new();
    }
    if area2 < 0.0 {
        pts.reverse();
    }
    pts
}

/// Parallel-transports `axis` (orthogonal to `from_t`) onto the plane
/// orthogonal to `to_t` via minimal rotation.
fn transport_axis(axis: Vec3, from_t: Vec3, to_t: Vec3) -> Vec3 {
    let cross = from_t.cross(to_t);
    let sin_a = cross.length();
    if sin_a < 1e-12 {
        return (axis - to_t * axis.dot(to_t)).normalize().unwrap_or(axis);
    }
    let rot_axis = cross * (1.0 / sin_a);
    let cos_a = from_t.dot(to_t).clamp(-1.0, 1.0);
    let rotated = axis * cos_a
        + rot_axis.cross(axis) * sin_a
        + rot_axis * (rot_axis.dot(axis) * (1.0 - cos_a));
    (rotated - to_t * rotated.dot(to_t))
        .normalize()
        .unwrap_or(axis)
}

fn sweep_tangent(pts: &[Vec3], i: usize, closed: bool) -> Vec3 {
    let n = pts.len();
    if !closed {
        return path_tangent(pts, i);
    }
    let prev = pts[(i + n - 1) % n];
    let next = pts[(i + 1) % n];
    let a = (pts[i] - prev).normalize().unwrap_or(Vec3::X);
    let b = (next - pts[i]).normalize().unwrap_or(a);
    (a + b).normalize().unwrap_or(a)
}

fn sweep_mitre(pts: &[Vec3], i: usize, t: Vec3, closed: bool) -> (Vec3, f64) {
    let n = pts.len();
    if !closed && (i == 0 || i == n - 1) {
        return (Vec3::ZERO, 1.0);
    }
    let prev = pts[(i + n - 1) % n];
    let a = (pts[i] - prev).normalize().unwrap_or(t);
    let bend = (a - t * a.dot(t)).normalize().unwrap_or(Vec3::ZERO);
    (bend, 1.0 / a.dot(t).max(0.35))
}

/// Triangulates a simple CCW 2D polygon via ear clipping.
fn ear_clip_2d(poly: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let mut tris = Vec::with_capacity(poly.len().saturating_sub(2));
    let mut guard = poly.len() * poly.len() + 4;
    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let a = idx[(i + m - 1) % m];
            let b = idx[i];
            let c = idx[(i + 1) % m];
            let pa = poly[a];
            let pb = poly[b];
            let pc = poly[c];
            if cross2(pa, pb, pc) <= 1e-15 {
                continue;
            }
            let has_inside = idx
                .iter()
                .any(|&q| q != a && q != b && q != c && point_in_tri_2d(poly[q], pa, pb, pc));
            if !has_inside {
                tris.push([a, b, c]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    tris
}

fn cross2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn point_in_tri_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    cross2(a, b, p) >= -1e-15 && cross2(b, c, p) >= -1e-15 && cross2(c, a, p) >= -1e-15
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use core::f64::consts::PI;

    use super::*;
    use crate::bvh::face_normal;

    /// Counts open boundary half-edges in `mesh` by welding vertices to 1e-6 m.
    /// Every edge of a watertight closed solid appears once in each direction.
    fn open_edge_count(mesh: &TriMesh) -> usize {
        type VertexKey = (i64, i64, i64);
        let key = |p: Vec3| -> VertexKey {
            (
                (p.x * 1e6).round() as i64,
                (p.y * 1e6).round() as i64,
                (p.z * 1e6).round() as i64,
            )
        };
        let mut counts: BTreeMap<(VertexKey, VertexKey), i32> = BTreeMap::new();
        for i in 0..mesh.triangle_count() {
            let [a, b, c] = mesh.triangle(i);
            let ka = key(a);
            let kb = key(b);
            let kc = key(c);
            for (u, v) in [(ka, kb), (kb, kc), (kc, ka)] {
                if u == v {
                    continue;
                }
                if u < v {
                    *counts.entry((u, v)).or_insert(0) += 1;
                } else {
                    *counts.entry((v, u)).or_insert(0) -= 1;
                }
            }
        }
        counts.values().filter(|&&delta| delta != 0).count()
    }

    /// Required acceptance test: a 64-segment lathed cylinder of radius 0.1 m
    /// and height 1.0 m encloses πr²h ≈ 0.031416 m³ within ±0.5%.
    #[test]
    fn lathe_cylinder_volume() {
        let profile = [[0.0, 0.0], [0.1, 0.0], [0.1, 1.0], [0.0, 1.0]];
        let cyl = TriMesh::lathe(&profile, 64);
        assert_eq!(cyl.validate(), Ok(()));
        assert!(cyl.has_surface());
        let expected = PI * 0.1 * 0.1 * 1.0;
        let vol = cyl.signed_volume();
        assert!(
            (vol - expected).abs() <= expected * 0.005,
            "lathe cylinder volume {vol} differed from {expected} by more than 0.5%"
        );
        assert!(
            (vol - 0.0314).abs() <= 0.0314 * 0.005,
            "lathe cylinder volume {vol} outside 0.0314 ± 0.5%"
        );
        assert_eq!(open_edge_count(&cyl), 0);
    }

    /// Required acceptance test: sweeping a closed 2D profile produces zero open
    /// edges along both an open mitred path (with ear-clipped end caps) and a
    /// closed picture-frame loop.
    #[test]
    fn sweep_is_watertight() {
        let moulding = [
            [0.0, 0.0],
            [0.02, 0.0],
            [0.02, 0.09],
            [0.012, 0.11],
            [0.0, 0.12],
        ];
        let open_path = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.5, 0.0, 0.0),
            Vec3::new(1.5, 0.0, 1.2),
        ];
        let open_mesh = TriMesh::sweep(&moulding, &open_path);
        assert_eq!(open_mesh.validate(), Ok(()));
        assert!(open_mesh.has_surface());
        assert_eq!(open_edge_count(&open_mesh), 0);
        assert!(open_mesh.signed_volume() > 0.0);

        let closed_loop = [
            Vec3::new(-0.3, -0.2, 0.0),
            Vec3::new(0.3, -0.2, 0.0),
            Vec3::new(0.3, 0.2, 0.0),
            Vec3::new(-0.3, 0.2, 0.0),
            Vec3::new(-0.3, -0.2, 0.0),
        ];
        let loop_mesh = TriMesh::sweep(&moulding, &closed_loop);
        assert_eq!(loop_mesh.validate(), Ok(()));
        assert!(loop_mesh.has_surface());
        assert_eq!(open_edge_count(&loop_mesh), 0);
        assert!(loop_mesh.signed_volume() > 0.0);
    }

    /// Every triangle in lathed and swept solids winds counter-clockwise to
    /// agree with its outward vertex normals, and degenerate inputs return empty.
    #[test]
    fn lathe_and_sweep_normals_and_degenerate_inputs() {
        assert_eq!(TriMesh::lathe(&[[0.1, 0.0]], 16), TriMesh::default());
        assert_eq!(
            TriMesh::sweep(&[[0.0, 0.0], [1.0, 0.0]], &[Vec3::ZERO, Vec3::X]),
            TriMesh::default()
        );
        assert_eq!(
            TriMesh::sweep(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], &[Vec3::ZERO]),
            TriMesh::default()
        );

        let vase = TriMesh::lathe(
            &[
                [0.0, 0.0],
                [0.05, 0.0],
                [0.08, 0.10],
                [0.04, 0.20],
                [0.0, 0.20],
            ],
            16,
        );
        for i in 0..vase.triangle_count() {
            if vase.triangle_area(i) < 1e-12 {
                continue;
            }
            let [a, b, c] = vase.triangle(i);
            let face = face_normal(a, b, c);
            let t = &vase.indices[i * 3..i * 3 + 3];
            let smooth = t
                .iter()
                .fold(Vec3::ZERO, |s, &k| s + vase.normals[k as usize]);
            assert!(face.dot(smooth) > 0.0);
        }
    }
}
