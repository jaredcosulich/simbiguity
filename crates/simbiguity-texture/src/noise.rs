//! Tileable noise: smooth randomness that repeats exactly over a tile.
//!
//! **Lattice noise** puts a random number (value noise) or a random slope
//! (gradient noise, Ken Perlin's 1985 idea) at every integer grid point and
//! blends smoothly in between. To make it **tile**, the grid wraps: point
//! `(x + period, y)` reads the same random numbers as `(x, y)`. Sample a
//! tile at `x = u · period` for `u` in `0..1` and the right edge meets the
//! left edge exactly.
//!
//! **fBm** (fractional Brownian motion) adds octaves: each one twice the
//! frequency (and twice the period, so it still tiles) and `gain` times the
//! amplitude. Large shapes with smaller detail on top, like clouds or
//! plaster. **Domain warping** feeds noise into the coordinates of more
//! noise, which bends straight features into the swirls of wood grain.
//!
//! The random numbers come from a permutation table shuffled by a seeded
//! [`Rng`], so the same seed always gives the same noise.

use simbiguity_core::Rng;
use simbiguity_math::float;

const SIZE: usize = 256;
const MASK: usize = SIZE - 1;
const S: f64 = core::f64::consts::FRAC_1_SQRT_2;
/// Eight unit gradient directions, every 45°.
const GRADIENTS: [(f64, f64); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (S, S),
    (-S, S),
    (S, -S),
    (-S, -S),
];

/// A seeded source of tileable noise.
#[derive(Debug, Clone, PartialEq)]
pub struct Noise {
    perm: [u8; SIZE],
}

/// Ken Perlin's quintic fade, `6t⁵ − 15t⁴ + 10t³`: flat at both ends so
/// neither the noise nor its slope jumps at a grid line.
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The wrapped lattice indices `[i, i + 1]` of the cell whose lower corner
/// is `floor` (already floored), in `0..period`. One division, not two.
fn cell(floor: f64, period: u32) -> [usize; 2] {
    let p = period.max(1) as usize;
    let a = (floor as i64).rem_euclid(p as i64) as usize;
    [a, if a + 1 == p { 0 } else { a + 1 }]
}

impl Noise {
    /// Noise for `seed`: a Fisher–Yates shuffle of `0..=255` drawn from
    /// [`Rng::new`]`(seed)`.
    pub fn new(seed: u64) -> Noise {
        let mut rng = Rng::new(seed);
        let mut perm = [0u8; SIZE];
        for (i, p) in perm.iter_mut().enumerate() {
            *p = i as u8;
        }
        for i in (1..SIZE).rev() {
            let j = rng.range_u32(0, i as u32 + 1) as usize;
            perm.swap(i, j);
        }
        Noise { perm }
    }

    /// The lattice hash of wrapped grid point `(ix, iy)`, `0..=255`.
    fn hash(&self, ix: usize, iy: usize) -> u8 {
        self.perm[(usize::from(self.perm[ix & MASK]) + iy) & MASK]
    }

    /// Value noise in `0..=1`, repeating every `px` along x and `py` along y.
    pub fn value(&self, x: f64, y: f64, px: u32, py: u32) -> f64 {
        let (fx, fy) = (float::floor(x), float::floor(y));
        let (tx, ty) = (fade(x - fx), fade(y - fy));
        let xs = cell(fx, px);
        let ys = cell(fy, py);
        let corner = |dx: usize, dy: usize| f64::from(self.hash(xs[dx], ys[dy])) / 255.0;
        lerp(
            lerp(corner(0, 0), corner(1, 0), tx),
            lerp(corner(0, 1), corner(1, 1), tx),
            ty,
        )
    }

    /// Gradient (Perlin) noise, roughly `-1..=1` and `0` at every grid
    /// point, repeating every `px` along x and `py` along y.
    pub fn gradient(&self, x: f64, y: f64, px: u32, py: u32) -> f64 {
        let (fx, fy) = (float::floor(x), float::floor(y));
        let (rx, ry) = (x - fx, y - fy);
        let xs = cell(fx, px);
        let ys = cell(fy, py);
        let corner = |dx: usize, dy: usize| {
            let h = self.hash(xs[dx], ys[dy]);
            let (gx, gy) = GRADIENTS[usize::from(h) & 7];
            gx * (rx - dx as f64) + gy * (ry - dy as f64)
        };
        let (tx, ty) = (fade(rx), fade(ry));
        // The largest a 2D gradient dot can reach is √2 / 2; scale to ±1.
        core::f64::consts::SQRT_2
            * lerp(
                lerp(corner(0, 0), corner(1, 0), tx),
                lerp(corner(0, 1), corner(1, 1), tx),
                ty,
            )
    }

    /// Tileable fBm of gradient noise over the unit tile: `u, v` in `0..1`,
    /// `fx × fy` noise cells across the first octave, `octaves` octaves each
    /// twice as fine and `gain` times as strong. Normalised to roughly
    /// `-1..=1`.
    pub fn fbm(&self, u: f64, v: f64, fx: u32, fy: u32, octaves: u32, gain: f64) -> f64 {
        let (mut sum, mut amp, mut norm) = (0.0, 1.0, 0.0);
        let (mut px, mut py) = (fx.max(1), fy.max(1));
        for _ in 0..octaves.max(1) {
            sum += amp * self.gradient(u * f64::from(px), v * f64::from(py), px, py);
            norm += amp;
            amp *= gain;
            px = px.saturating_mul(2);
            py = py.saturating_mul(2);
        }
        sum / norm
    }

    /// fBm with its coordinates pushed around by two more fBm fields
    /// (Inigo Quilez's domain warping), `strength` in tile units. Still
    /// tileable: the push is itself periodic.
    #[allow(clippy::too_many_arguments)]
    pub fn warped(
        &self,
        u: f64,
        v: f64,
        fx: u32,
        fy: u32,
        octaves: u32,
        gain: f64,
        strength: f64,
    ) -> f64 {
        // Offsetting the sample point decorrelates the two warp fields.
        let wu = self.fbm(u + 0.37, v + 0.11, fx, fy, octaves, gain);
        let wv = self.fbm(u + 0.73, v + 0.59, fx, fy, octaves, gain);
        self.fbm(u + strength * wu, v + strength * wv, fx, fy, octaves, gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tileable noise must match itself one period along: the plan's
    /// `noise_tiles_seamlessly` acceptance value is a largest difference of
    /// 0 (±1e-12) between the left edge and the left edge plus one period,
    /// for value noise, gradient noise and fBm. Sample points are multiples
    /// of 1/8, so adding the period is exact and any difference would be a
    /// real seam.
    #[test]
    fn noise_tiles_seamlessly() {
        let n = Noise::new(42);
        let mut worst: f64 = 0.0;
        for i in 0..=64 {
            let y = f64::from(i) / 8.0;
            worst = worst.max((n.value(0.0, y, 5, 8) - n.value(5.0, y, 5, 8)).abs());
            worst = worst.max((n.gradient(0.0, y, 5, 8) - n.gradient(5.0, y, 5, 8)).abs());
            worst = worst.max((n.gradient(y, 0.0, 8, 3) - n.gradient(y, 3.0, 8, 3)).abs());
            let v = f64::from(i) / 64.0;
            worst = worst.max((n.fbm(0.0, v, 3, 3, 5, 0.5) - n.fbm(1.0, v, 3, 3, 5, 0.5)).abs());
        }
        assert!(worst <= 1e-12, "seam of {worst}");
    }

    /// Domain warping pushes the sample point around with more noise, but
    /// that push is periodic too, so warped noise still tiles: its value at
    /// u = 0 equals its value at u = 1 to within rounding.
    #[test]
    fn warped_noise_still_tiles() {
        let n = Noise::new(7);
        for i in 0..=32 {
            let v = f64::from(i) / 32.0;
            let a = n.warped(0.0, v, 2, 3, 3, 0.5, 0.3);
            let b = n.warped(1.0, v, 2, 3, 3, 0.5, 0.3);
            assert!((a - b).abs() < 1e-9, "v = {v}: {a} vs {b}");
        }
    }

    /// Gradient (Perlin) noise is a sum of slopes, each zero at its own
    /// grid point, so at every integer lattice point the noise is exactly 0.
    /// That is what makes it look smooth rather than blotchy.
    #[test]
    fn gradient_noise_is_zero_at_grid_points() {
        let n = Noise::new(3);
        for x in 0..6 {
            for y in 0..6 {
                assert_eq!(n.gradient(f64::from(x), f64::from(y), 6, 6), 0.0);
            }
        }
    }

    /// Value noise blends random numbers between 0 and 1, so however it is
    /// blended it can never leave that range.
    #[test]
    fn value_noise_stays_between_zero_and_one() {
        let n = Noise::new(11);
        for i in 0..400 {
            let (x, y) = (f64::from(i) * 0.173, f64::from(i) * 0.291);
            let v = n.value(x, y, 16, 16);
            assert!((0.0..=1.0).contains(&v), "{v} at ({x}, {y})");
        }
    }

    /// The same seed gives the same shuffle and so the same noise; a
    /// different seed gives a different shuffle. Determinism is what lets
    /// tests pin texture hashes.
    #[test]
    fn seed_chooses_the_noise() {
        assert_eq!(Noise::new(5), Noise::new(5));
        assert_ne!(Noise::new(5), Noise::new(6));
        let (a, b) = (Noise::new(5), Noise::new(6));
        let differs = (0..50).any(|i| {
            let x = f64::from(i) * 0.37;
            a.gradient(x, 0.5, 32, 32) != b.gradient(x, 0.5, 32, 32)
        });
        assert!(differs);
    }

    /// The permutation is a shuffle of 0..=255: every byte appears exactly
    /// once, so every lattice point gets a fair random gradient.
    #[test]
    fn permutation_is_a_shuffle() {
        let n = Noise::new(99);
        let mut seen = [false; SIZE];
        for &p in &n.perm {
            assert!(!seen[usize::from(p)], "{p} twice");
            seen[usize::from(p)] = true;
        }
    }

    /// Perlin's fade curve is 0 at 0, 1 at 1 and ½ in the middle, with zero
    /// slope at both ends (checked numerically), so cells join smoothly.
    #[test]
    fn fade_is_flat_at_both_ends() {
        assert_eq!(fade(0.0), 0.0);
        assert_eq!(fade(1.0), 1.0);
        assert_eq!(fade(0.5), 0.5);
        let h = 1e-6;
        assert!((fade(h) - fade(0.0)) / h < 1e-9);
        assert!((fade(1.0) - fade(1.0 - h)) / h < 1e-9);
    }
}
