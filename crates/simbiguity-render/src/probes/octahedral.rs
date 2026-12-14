//! The octahedral map: a whole sphere of directions stored in one small
//! square, plus the ray directions the probes fire.
//!
//! Fold the sphere onto an octahedron (|x| + |y| + |z| = 1), then unfold
//! the lower half outward into the square's corners. Every direction lands
//! somewhere in `[-1, 1]²`, neighbouring directions land near each other,
//! and texels cover nearly equal solid angles — which is why the probes
//! use it rather than a latitude–longitude map with crowded poles.

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

/// Texels across the inside of one probe's octahedral square.
pub const INNER: usize = 6;
/// Texels across one probe's tile in the atlas: the inside plus a one
/// texel border copied from the opposite edge, so the GPU's bilinear
/// filter wraps correctly around the octahedron's seams.
pub const TILE: usize = INNER + 2;

/// Folds the unit direction `d` onto the square `[-1, 1]²`: the octahedral
/// map. The upper half (z ≥ 0) is the diamond in the middle; the lower
/// half folds out into the four corners.
pub fn oct_encode(d: Vec3) -> [f64; 2] {
    let l1 = float::abs(d.x) + float::abs(d.y) + float::abs(d.z);
    if l1 <= 0.0 {
        return [0.0, 0.0];
    }
    let (u, v) = (d.x / l1, d.y / l1);
    if d.z >= 0.0 {
        [u, v]
    } else {
        [
            (1.0 - float::abs(v)) * sign(u),
            (1.0 - float::abs(u)) * sign(v),
        ]
    }
}

/// The unit direction at point `[u, v]` of the octahedral square: the
/// inverse of [`oct_encode`].
pub fn oct_decode(p: [f64; 2]) -> Vec3 {
    let [mut u, mut v] = p;
    let z = 1.0 - float::abs(u) - float::abs(v);
    if z < 0.0 {
        let (a, b) = (u, v);
        u = (1.0 - float::abs(b)) * sign(a);
        v = (1.0 - float::abs(a)) * sign(b);
    }
    Vec3::new(u, v, z).normalize().unwrap_or(Vec3::Z)
}

fn sign(x: f64) -> f64 {
    if x < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// The direction through the middle of interior texel `(i, j)` of a
/// probe's square.
pub fn texel_direction(i: usize, j: usize) -> Vec3 {
    let n = INNER as f64;
    oct_decode([
        (i as f64 + 0.5) / n * 2.0 - 1.0,
        (j as f64 + 0.5) / n * 2.0 - 1.0,
    ])
}

/// Direction `k` of `n` spread evenly over the sphere: the spherical
/// Fibonacci lattice. Successive points step around by the golden angle
/// while z falls evenly from +1 to −1, so no two crowd together.
pub fn fibonacci_direction(k: usize, n: usize) -> Vec3 {
    let n = n.max(1) as f64;
    let z = 1.0 - (2.0 * k as f64 + 1.0) / n;
    let r = float::sqrt((1.0 - z * z).max(0.0));
    // π (3 − √5): the golden angle.
    let golden = core::f64::consts::PI * (3.0 - float::sqrt(5.0));
    let (s, c) = float::sin_cos(golden * k as f64);
    Vec3::new(r * c, r * s, z)
}

/// A uniformly random rotation (Shoemake's method: three uniform numbers
/// make a uniformly random unit quaternion), as `[x, y, z, w]`.
pub(super) fn random_rotation(rng: &mut Rng) -> [f64; 4] {
    let (u1, u2, u3) = (rng.next_f64(), rng.next_f64(), rng.next_f64());
    let tau = 2.0 * core::f64::consts::PI;
    let (a, b) = (float::sqrt(1.0 - u1), float::sqrt(u1));
    let (s2, c2) = float::sin_cos(tau * u2);
    let (s3, c3) = float::sin_cos(tau * u3);
    [a * s2, a * c2, b * s3, b * c3]
}

/// `v` turned by unit quaternion `q`.
pub(super) fn rotate(q: [f64; 4], v: Vec3) -> Vec3 {
    let u = Vec3::new(q[0], q[1], q[2]);
    let t = u.cross(v) * 2.0;
    v + t * q[3] + u.cross(t)
}

/// The four texels (of an [`INNER`]² square) around octahedral point `uv`
/// and their bilinear weights, clamped at the edges.
pub(super) fn bilinear_taps(uv: [f64; 2]) -> ([usize; 4], [f64; 4]) {
    let n = INNER as f64;
    let fx = simbiguity_math::clamp_f64((uv[0] * 0.5 + 0.5) * n - 0.5, 0.0, n - 1.0);
    let fy = simbiguity_math::clamp_f64((uv[1] * 0.5 + 0.5) * n - 0.5, 0.0, n - 1.0);
    let (x0, y0) = (float::floor(fx) as usize, float::floor(fy) as usize);
    let (x1, y1) = ((x0 + 1).min(INNER - 1), (y0 + 1).min(INNER - 1));
    let (ax, ay) = (fx - x0 as f64, fy - y0 as f64);
    (
        [
            y0 * INNER + x0,
            y0 * INNER + x1,
            y1 * INNER + x0,
            y1 * INNER + x1,
        ],
        [
            (1.0 - ax) * (1.0 - ay),
            ax * (1.0 - ay),
            (1.0 - ax) * ay,
            ax * ay,
        ],
    )
}

/// Bilinear lookup at octahedral point `uv` in an [`INNER`]² square of
/// values read by `at(texel)`, clamped at the edges.
pub(super) fn bilinear<const N: usize>(uv: [f64; 2], at: impl Fn(usize) -> [f64; N]) -> [f64; N] {
    let (texels, taps) = bilinear_taps(uv);
    let mut out = [0.0; N];
    for (t, w) in texels.into_iter().zip(taps) {
        let v = at(t);
        for k in 0..N {
            out[k] += w * v[k];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-9
    }

    /// Straight up (+z) lands in the very middle of the square, and the
    /// four horizontal axes land on the midpoints of the diamond's edges:
    /// the upper half of the sphere is the diamond `|u| + |v| ≤ 1`.
    #[test]
    fn oct_encode_puts_the_upper_half_in_the_diamond() {
        assert_eq!(oct_encode(Vec3::Z), [0.0, 0.0]);
        assert_eq!(oct_encode(Vec3::X), [1.0, 0.0]);
        assert_eq!(oct_encode(-Vec3::Y), [0.0, -1.0]);
        let up = oct_encode(Vec3::new(1.0, 1.0, 1.0).normalize().unwrap());
        assert!(float::abs(up[0]) + float::abs(up[1]) <= 1.0 + 1e-12);
    }

    /// Straight down (−z) folds out to the corners of the square: the lower
    /// half of the sphere is unfolded outward around the diamond.
    #[test]
    fn oct_encode_folds_the_lower_half_into_the_corners() {
        let down = oct_encode(-Vec3::Z);
        assert_eq!([float::abs(down[0]), float::abs(down[1])], [1.0, 1.0]);
        let low = oct_encode(Vec3::new(0.3, 0.2, -0.9).normalize().unwrap());
        assert!(float::abs(low[0]) + float::abs(low[1]) >= 1.0);
    }

    /// Decoding what was encoded gives back the same direction, for
    /// directions all over the sphere (upper half, lower half and the
    /// seams between them). The map loses nothing.
    #[test]
    fn oct_decode_inverts_oct_encode_everywhere() {
        for k in 0..200 {
            let d = fibonacci_direction(k, 200);
            assert!(close(oct_decode(oct_encode(d)), d), "direction {k}");
        }
        for d in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
            assert!(close(oct_decode(oct_encode(d)), d));
        }
    }

    /// The zero vector has no direction; encoding it gives the middle of
    /// the square rather than dividing by zero.
    #[test]
    fn oct_encode_of_zero_is_the_middle() {
        assert_eq!(oct_encode(Vec3::new(0.0, 0.0, 0.0)), [0.0, 0.0]);
    }

    /// Every texel direction is a unit vector, the 36 of them are all
    /// different, and both hemispheres get plenty of them (some sit right
    /// on the equator, the diamond's edge) — the map spends its texels
    /// over the whole sphere.
    #[test]
    fn texel_directions_cover_the_sphere_evenly() {
        let mut up = 0;
        let mut down = 0;
        let mut dirs = alloc::vec::Vec::new();
        for j in 0..INNER {
            for i in 0..INNER {
                let d = texel_direction(i, j);
                assert!(float::abs(d.length() - 1.0) < 1e-12);
                if d.z > 1e-9 {
                    up += 1;
                }
                if d.z < -1e-9 {
                    down += 1;
                }
                dirs.push(d);
            }
        }
        assert!(up >= 10 && down >= 10, "{up} up, {down} down");
        for (a, da) in dirs.iter().enumerate() {
            for db in &dirs[a + 1..] {
                assert!((*da - *db).length() > 1e-3);
            }
        }
    }

    /// The Fibonacci lattice gives unit directions whose average is
    /// (nearly) zero: evenly spread points on a sphere balance out, which
    /// is what lets a probe's rays see every side of the room equally.
    #[test]
    fn fibonacci_directions_are_unit_and_balanced() {
        let n = 128;
        let mut sum = Vec3::new(0.0, 0.0, 0.0);
        for k in 0..n {
            let d = fibonacci_direction(k, n);
            assert!(float::abs(d.length() - 1.0) < 1e-12);
            sum += d;
        }
        assert!(sum.length() / (n as f64) < 0.01, "mean {:?}", sum);
        // z falls from near +1 to near −1.
        assert!(fibonacci_direction(0, n).z > 0.99);
        assert!(fibonacci_direction(n - 1, n).z < -0.99);
    }

    /// A rotation turns vectors without stretching them, and a random
    /// rotation is a unit quaternion — so the rotated ray set is still
    /// evenly spread, just turned.
    #[test]
    fn random_rotations_keep_lengths() {
        let mut rng = Rng::new(7);
        for _ in 0..20 {
            let q = random_rotation(&mut rng);
            let norm = q.iter().map(|x| x * x).sum::<f64>();
            assert!(float::abs(norm - 1.0) < 1e-12);
            let v = Vec3::new(0.3, -1.2, 2.0);
            assert!(float::abs(rotate(q, v).length() - v.length()) < 1e-12);
        }
        // The identity quaternion leaves a vector alone.
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert!(close(rotate([0.0, 0.0, 0.0, 1.0], v), v));
    }

    /// A quarter turn about z (quaternion `[0, 0, sin 45°, cos 45°]`) turns
    /// x into y: the textbook check that `rotate` spins the right way.
    #[test]
    fn rotate_quarter_turn_about_z_takes_x_to_y() {
        let h = core::f64::consts::FRAC_1_SQRT_2;
        assert!(close(rotate([0.0, 0.0, h, h], Vec3::X), Vec3::Y));
    }

    /// The four bilinear weights always add up to 1, and at a texel's
    /// exact centre all the weight falls on that texel.
    #[test]
    fn bilinear_taps_weights_sum_to_one() {
        for k in 0..50 {
            let (_, w) = bilinear_taps(oct_encode(fibonacci_direction(k, 50)));
            assert!(float::abs(w.iter().sum::<f64>() - 1.0) < 1e-12);
        }
        let (t, w) = bilinear_taps(oct_encode(texel_direction(2, 3)));
        assert_eq!(t[0], 3 * INNER + 2);
        assert!(float::abs(w[0] - 1.0) < 1e-9);
    }

    /// Reading a square where every texel holds the same value gives that
    /// value back in any direction; reading one that rises by one per
    /// column gives the column at a texel's centre.
    #[test]
    fn bilinear_reads_back_constant_and_ramp() {
        for k in 0..20 {
            let v = bilinear(oct_encode(fibonacci_direction(k, 20)), |_| [2.5, -1.0]);
            assert!(float::abs(v[0] - 2.5) < 1e-12 && float::abs(v[1] + 1.0) < 1e-12);
        }
        let v = bilinear(oct_encode(texel_direction(4, 1)), |t| [(t % INNER) as f64]);
        assert!(float::abs(v[0] - 4.0) < 1e-9);
    }
}
