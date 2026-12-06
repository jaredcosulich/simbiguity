//! Smooth seeded noise, and the gusts built from it.
//!
//! Real weather does not flicker: a sky clouds over in an hour, not in a
//! second. [`SmoothNoise`] gives a value in `−1..=1` that wanders like
//! that. It draws a fresh random *knot* every `period` seconds and glides
//! from one knot to the next along a smoothstep curve (`3t² − 2t³`), which
//! starts and ends level so there are no corners. [`Gusts`] layers two of
//! them, a few seconds apart, into bursts and lulls of wind.

use simbiguity_core::Rng;

/// A value in `−1..=1` that wanders smoothly over time. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct SmoothNoise {
    period: f64,
    phase: f64,
    from: f64,
    to: f64,
    rng: Rng,
}

impl SmoothNoise {
    /// Noise drawing a knot every `period` seconds from `rng`.
    pub fn new(period: f64, mut rng: Rng) -> SmoothNoise {
        let from = rng.range(-1.0, 1.0);
        let to = rng.range(-1.0, 1.0);
        SmoothNoise {
            period: period.max(1e-9),
            phase: 0.0,
            from,
            to,
            rng,
        }
    }

    /// Moves `dt` seconds along, drawing new knots as they are passed.
    /// Knots fall at the same times whatever `dt` is, so the noise does not
    /// depend on the step size, only on where the steps land.
    pub fn advance(&mut self, dt: f64) {
        self.phase += dt.max(0.0);
        while self.phase >= self.period {
            self.phase -= self.period;
            self.from = self.to;
            self.to = self.rng.range(-1.0, 1.0);
        }
    }

    /// The current value, `−1..=1`.
    pub fn value(&self) -> f64 {
        let t = self.phase / self.period;
        let s = t * t * (3.0 - 2.0 * t);
        self.from + (self.to - self.from) * s
    }
}

/// Gusts and lulls: a multiplier on the mean wind speed that changes every
/// few seconds. `1.3` is a gust 30% above the mean, `0.7` a lull.
///
/// Kept separate from [`crate::WeatherSim`] so a demo can run a day of
/// weather fast (an hour a second) while a curtain feels gusts in real time.
#[derive(Debug, Clone, PartialEq)]
pub struct Gusts {
    noise: SmoothNoise,
    fast: SmoothNoise,
}

impl Gusts {
    /// Gusts from `seed`. Bursts last about six seconds, with flutter
    /// of about a second and a half on top.
    pub fn new(seed: u64) -> Gusts {
        Gusts {
            noise: SmoothNoise::new(6.0, Rng::with_stream(seed, 101)),
            fast: SmoothNoise::new(1.5, Rng::with_stream(seed, 102)),
        }
    }

    /// Moves `dt` seconds along.
    pub fn advance(&mut self, dt: f64) {
        self.noise.advance(dt);
        self.fast.advance(dt);
    }

    /// The speed multiplier now for a wind of the given `gustiness`
    /// (`0` steady, `0.5` very gusty). Never negative.
    pub fn factor(&self, gustiness: f64) -> f64 {
        (1.0 + gustiness * (0.75 * self.noise.value() + 0.25 * self.fast.value())).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smooth noise stays in −1..=1, passes through its knots, and never
    /// jumps: a minute's step moves it only a little.
    #[test]
    fn smooth_noise_wanders_without_jumping() {
        let mut n = SmoothNoise::new(3600.0, Rng::new(9));
        let mut last = n.value();
        for _ in 0..(10 * 60) {
            n.advance(60.0);
            let v = n.value();
            assert!((-1.0..=1.0).contains(&v));
            assert!((v - last).abs() < 0.1);
            last = v;
        }
    }

    /// The knots fall at fixed times whatever the step size: an hour taken
    /// as one step or as sixty one-minute steps lands on the same value, so
    /// a demo can step at any rate and still replay the same weather.
    #[test]
    fn smooth_noise_does_not_depend_on_the_step_size() {
        let mut big = SmoothNoise::new(900.0, Rng::new(4));
        let mut small = big.clone();
        big.advance(3600.0);
        for _ in 0..60 {
            small.advance(60.0);
        }
        assert!((big.value() - small.value()).abs() < 1e-9);
    }

    /// Time cannot run backwards: a negative step leaves the noise where it
    /// was instead of rewinding it into a different past.
    #[test]
    fn smooth_noise_ignores_negative_steps() {
        let mut n = SmoothNoise::new(60.0, Rng::new(2));
        n.advance(20.0);
        let before = n.value();
        n.advance(-50.0);
        assert_eq!(n.value(), before);
    }

    /// Gusts swing the wind both above and below its mean, and never make
    /// it blow backwards.
    #[test]
    fn gusts_rise_and_lull() {
        let mut g = Gusts::new(11);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for _ in 0..600 {
            g.advance(0.1);
            let f = g.factor(0.4);
            assert!(f >= 0.0);
            lo = lo.min(f);
            hi = hi.max(f);
        }
        assert!(lo < 0.9 && hi > 1.1, "lo {lo}, hi {hi}");
    }

    /// A steady wind (gustiness 0) is exactly its mean: the factor is 1
    /// however the noise underneath is moving.
    #[test]
    fn a_steady_wind_has_no_gusts() {
        let mut g = Gusts::new(3);
        for _ in 0..50 {
            g.advance(0.37);
            assert_eq!(g.factor(0.0), 1.0);
        }
    }

    /// The same seed gives the same gusts, so a curtain replays exactly.
    #[test]
    fn gusts_replay_from_their_seed() {
        let (mut a, mut b) = (Gusts::new(8), Gusts::new(8));
        for _ in 0..100 {
            a.advance(0.1);
            b.advance(0.1);
            assert_eq!(a.factor(0.5).to_bits(), b.factor(0.5).to_bits());
        }
    }
}
