//! Centripetal Catmull-Rom splines (`α = 0.5`) and arc-length re-timing tables.
//!
//! Centripetal parameterisation (Yuksel et al., 2011) guarantees no cusps or
//! self-intersections even when consecutive control points are unevenly spaced.
//! Re-timing by [`ArcLength`] yields constant spatial speed along the curve.

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;

/// Euclidean distance between two `N`-dimensional points.
fn dist_n<const N: usize>(a: &[f64; N], b: &[f64; N]) -> f64 {
    let mut sum = 0.0;
    let mut i = 0;
    while i < N {
        let d = b[i] - a[i];
        sum += d * d;
        i += 1;
    }
    sqrt(sum)
}

/// Safe affine interpolation between `a` (at `ta`) and `b` (at `tb`) evaluated at `t`.
fn blend_n<const N: usize>(a: &[f64; N], b: &[f64; N], ta: f64, tb: f64, t: f64) -> [f64; N] {
    let denom = tb - ta;
    if denom.abs() <= 1e-15 {
        return *a;
    }
    let w1 = (tb - t) / denom;
    let w2 = (t - ta) / denom;
    let mut out = [0.0; N];
    let mut i = 0;
    while i < N {
        out[i] = w1 * a[i] + w2 * b[i];
        i += 1;
    }
    out
}

/// A centripetal Catmull-Rom spline (`α = 0.5`) interpolating a sequence of
/// `N`-dimensional control points with phantom endpoint neighbours.
///
/// The first and last control points serve as their own phantom neighbours,
/// and the curve is parameterised over `u ∈ [0.0, 1.0]` with normalised
/// centripetal knots `u_i = key_u(i)` where `sample(u_i) == points[i]`.
#[derive(Debug, Clone, PartialEq)]
pub struct CatmullRom<const N: usize> {
    points: Vec<[f64; N]>,
    knots: Vec<f64>,
}

impl<const N: usize> CatmullRom<N> {
    /// Builds a centripetal (`α = 0.5`) Catmull-Rom spline passing through `points`.
    pub fn centripetal(points: &[[f64; N]]) -> Self {
        let pts: Vec<[f64; N]> = points.to_vec();
        let m = pts.len();
        if m == 0 {
            return Self {
                points: pts,
                knots: Vec::new(),
            };
        }
        if m == 1 {
            return Self {
                points: pts,
                knots: alloc::vec![0.0],
            };
        }

        let mut raw = Vec::with_capacity(m);
        raw.push(0.0);
        for i in 0..(m - 1) {
            let d = dist_n(&pts[i], &pts[i + 1]);
            // Centripetal exponent α = 0.5 ⇒ dt = d^0.5. Guard coincident points.
            let dt = if d > 1e-15 { sqrt(d) } else { 1e-6 };
            raw.push(raw[i] + dt);
        }
        let total = raw[m - 1];
        let mut knots = Vec::with_capacity(m);
        if total > 1e-15 {
            for (i, &t) in raw.iter().enumerate() {
                if i == 0 {
                    knots.push(0.0);
                } else if i + 1 == m {
                    knots.push(1.0);
                } else {
                    knots.push(t / total);
                }
            }
        } else {
            let denom = (m - 1) as f64;
            for i in 0..m {
                knots.push(i as f64 / denom);
            }
        }

        Self { points: pts, knots }
    }

    /// Builds a Catmull-Rom spline through `points` using an explicit strictly
    /// increasing knot vector (for example sharing a spatial spline's knots
    /// across companion orientation channels).
    pub fn with_knots(points: &[[f64; N]], knots: &[f64]) -> Self {
        if points.len() != knots.len() || points.len() < 2 {
            return Self::centripetal(points);
        }
        Self {
            points: points.to_vec(),
            knots: knots.to_vec(),
        }
    }

    /// Number of control points.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Whether the spline has no control points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Number of segments (`len().saturating_sub(1)`).
    pub fn segment_count(&self) -> usize {
        self.points.len().saturating_sub(1)
    }

    /// Normalised knot parameter `u_i ∈ [0.0, 1.0]` for control point `index`.
    pub fn key_u(&self, index: usize) -> f64 {
        if self.knots.is_empty() {
            return 0.0;
        }
        let idx = index.min(self.knots.len() - 1);
        self.knots[idx]
    }

    /// Slice of normalised knots.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }

    /// Returns control point `index`, if in bounds.
    pub fn point(&self, index: usize) -> Option<[f64; N]> {
        self.points.get(index).copied()
    }

    /// Evaluates the spline at normalised parameter `u ∈ [0.0, 1.0]`.
    pub fn sample(&self, u: f64) -> [f64; N] {
        let m = self.points.len();
        if m == 0 {
            return [0.0; N];
        }
        if m == 1 || !u.is_finite() || u <= 0.0 {
            return self.points[0];
        }
        if u >= 1.0 {
            return self.points[m - 1];
        }

        // Locate segment i such that knots[i] <= u <= knots[i + 1].
        let seg = self.find_segment(u);
        let t1 = self.knots[seg];
        let t2 = self.knots[seg + 1];
        let p1 = &self.points[seg];
        let p2 = &self.points[seg + 1];

        if (u - t1).abs() <= 1e-15 {
            return *p1;
        }
        if (u - t2).abs() <= 1e-15 {
            return *p2;
        }

        let dt = t2 - t1;
        let (p0, t0) = if seg == 0 {
            (p1, t1 - dt)
        } else {
            (&self.points[seg - 1], self.knots[seg - 1])
        };
        let (p3, t3) = if seg + 2 >= m {
            (p2, t2 + dt)
        } else {
            (&self.points[seg + 2], self.knots[seg + 2])
        };

        let a1 = blend_n(p0, p1, t0, t1, u);
        let a2 = blend_n(p1, p2, t1, t2, u);
        let a3 = blend_n(p2, p3, t2, t3, u);
        let b1 = blend_n(&a1, &a2, t0, t2, u);
        let b2 = blend_n(&a2, &a3, t1, t3, u);
        blend_n(&b1, &b2, t1, t2, u)
    }

    fn find_segment(&self, u: f64) -> usize {
        let last_seg = self.points.len().saturating_sub(2);
        let mut lo = 0usize;
        let mut hi = last_seg;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.knots[mid + 1] < u {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
}

/// Piecewise-linear arc-length lookup table over a [`CatmullRom`] spline,
/// mapping arc-length distance `s` back to spline parameter `u` via bisection.
#[derive(Debug, Clone, PartialEq)]
pub struct ArcLength {
    u: Vec<f64>,
    s: Vec<f64>,
}

impl ArcLength {
    /// Builds an arc-length table for `spline` with `samples_per_segment`
    /// uniform parameter subdivisions per segment.
    pub fn build<const N: usize>(spline: &CatmullRom<N>, samples_per_segment: usize) -> Self {
        let segs = spline.segment_count();
        if segs == 0 {
            return Self {
                u: alloc::vec![0.0],
                s: alloc::vec![0.0],
            };
        }
        let steps = samples_per_segment.max(1);
        let total_samples = segs * steps + 1;
        let mut u_tbl = Vec::with_capacity(total_samples);
        let mut s_tbl = Vec::with_capacity(total_samples);

        let mut prev_pt = spline.sample(0.0);
        let mut acc = 0.0;
        u_tbl.push(0.0);
        s_tbl.push(0.0);

        for seg in 0..segs {
            let ua = spline.key_u(seg);
            let ub = spline.key_u(seg + 1);
            let du = (ub - ua) / (steps as f64);
            for step in 1..=steps {
                let u = if step == steps {
                    ub
                } else {
                    ua + du * (step as f64)
                };
                let pt = spline.sample(u);
                acc += dist_n(&prev_pt, &pt);
                u_tbl.push(u);
                s_tbl.push(acc);
                prev_pt = pt;
            }
        }

        Self { u: u_tbl, s: s_tbl }
    }

    /// Total accumulated arc length of the spline.
    pub fn total_length(&self) -> f64 {
        self.s.last().copied().unwrap_or(0.0)
    }

    /// Forward lookup: cumulative arc length at spline parameter `u ∈ [0.0, 1.0]`.
    pub fn distance_at_u(&self, u: f64) -> f64 {
        let n = self.u.len();
        if n <= 1 || !u.is_finite() || u <= 0.0 {
            return 0.0;
        }
        if u >= 1.0 {
            return self.s[n - 1];
        }
        let mut lo = 0usize;
        let mut hi = n - 1;
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if self.u[mid] <= u {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let du = self.u[hi] - self.u[lo];
        if du <= 1e-15 {
            return self.s[lo];
        }
        let frac = (u - self.u[lo]) / du;
        self.s[lo] + frac * (self.s[hi] - self.s[lo])
    }

    /// Inverse lookup: spline parameter `u ∈ [0.0, 1.0]` at arc-length distance `s`,
    /// found by bisection on the cumulative distance table.
    pub fn u_at_distance(&self, s: f64) -> f64 {
        let n = self.s.len();
        if n <= 1 || !s.is_finite() || s <= 0.0 {
            return 0.0;
        }
        let total = self.s[n - 1];
        if s >= total || total <= 1e-15 {
            return 1.0;
        }
        let mut lo = 0usize;
        let mut hi = n - 1;
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if self.s[mid] <= s {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let ds = self.s[hi] - self.s[lo];
        if ds <= 1e-15 {
            return self.u[lo];
        }
        let frac = (s - self.s[lo]) / ds;
        self.u[lo] + frac * (self.u[hi] - self.u[lo])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every control point lies on the centripetal Catmull-Rom curve at its knot `u_i`.
    #[test]
    fn catmull_rom_passes_through_every_key() {
        let pts = [
            [0.0, 1.5, 0.0],
            [2.4, 1.6, -1.2],
            [4.8, 1.55, 0.7],
            [3.1, 1.65, 3.2],
            [-0.5, 1.5, 2.0],
        ];
        let spline = CatmullRom::centripetal(&pts);
        let mut max_err = 0.0_f64;
        for (i, expected) in pts.iter().enumerate() {
            let got = spline.sample(spline.key_u(i));
            let err = dist_n(&got, expected);
            if err > max_err {
                max_err = err;
            }
        }
        assert!(
            max_err <= 1e-12,
            "expected spline(u_i) == key_i within 1e-12, got max_err={max_err}"
        );
    }

    /// Unevenly spaced keys (0.1 m then 10 m) produce no cusp or tangent reversal.
    #[test]
    fn centripetal_spline_has_no_cusp_on_uneven_keys() {
        let pts = [
            [0.0, 0.0, 0.0],
            [0.1, 0.0, 0.0],
            [10.1, 0.0, 0.0],
            [10.2, 0.0, 0.0],
        ];
        let spline = CatmullRom::centripetal(&pts);
        let samples = 400usize;
        let mut reversals = 0usize;
        let mut prev = spline.sample(0.0);
        for step in 1..=samples {
            let u = step as f64 / samples as f64;
            let cur = spline.sample(u);
            if cur[0] < prev[0] - 1e-12 {
                reversals += 1;
            }
            prev = cur;
        }
        assert_eq!(
            reversals, 0,
            "centripetal spline reversed tangent direction"
        );
    }

    /// ArcLength table maps distances back to parameters monotonically and covers degenerate splines.
    #[test]
    fn arc_length_table_inverts_distance_and_handles_edge_cases() {
        let empty: CatmullRom<3> = CatmullRom::centripetal(&[]);
        assert!(empty.is_empty());
        assert_eq!(empty.segment_count(), 0);
        assert_eq!(empty.sample(0.5), [0.0, 0.0, 0.0]);

        let single = CatmullRom::centripetal(&[[1.0, 2.0]]);
        assert_eq!(single.len(), 1);
        assert_eq!(single.point(0), Some([1.0, 2.0]));
        assert_eq!(single.sample(0.5), [1.0, 2.0]);
        let single_arc = ArcLength::build(&single, 16);
        assert_eq!(single_arc.total_length(), 0.0);
        assert_eq!(single_arc.u_at_distance(1.0), 0.0);

        let line = CatmullRom::centripetal(&[[0.0, 0.0], [3.0, 4.0], [6.0, 8.0]]);
        let arc = ArcLength::build(&line, 64);
        assert!((arc.total_length() - 10.0).abs() < 1e-9);
        let u_mid = arc.u_at_distance(5.0);
        let p_mid = line.sample(u_mid);
        assert!((p_mid[0] - 3.0).abs() < 1e-6);
        assert!((p_mid[1] - 4.0).abs() < 1e-6);
        assert!((arc.distance_at_u(u_mid) - 5.0).abs() < 1e-6);
        assert_eq!(arc.u_at_distance(-1.0), 0.0);
        assert_eq!(arc.u_at_distance(100.0), 1.0);
    }

    /// `CatmullRom::with_knots` interpolates companion channels along an explicit knot vector.
    #[test]
    fn with_knots_interpolates_companion_channel_at_shared_knots() {
        let spatial = CatmullRom::centripetal(&[[0.0, 0.0], [1.0, 0.0], [5.0, 0.0]]);
        let angles = [[0.0], [45.0], [90.0]];
        let orient = CatmullRom::with_knots(&angles, spatial.knots());
        assert_eq!(orient.knots(), spatial.knots());
        for (i, expected) in angles.iter().enumerate() {
            let got = orient.sample(orient.key_u(i));
            assert!((got[0] - expected[0]).abs() <= 1e-12);
        }
        // Mismatched knot lengths fall back to centripetal knots cleanly.
        let fallback = CatmullRom::with_knots(&angles, &[0.0, 1.0]);
        assert_eq!(fallback.len(), 3);
    }
}
