//! Unwrapped angular phase accumulator and ordinary least-squares slope fitter
//! used by precession and free-wobble tests.

use core::f64::consts::PI;

/// Tracks a sampled angle `φ(t)` across `±π` branch cuts and computes its
/// least-squares angular rate `dφ/dt` in rad/s.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PhaseRateFit {
    prev_raw: f64,
    unwrapped: f64,
    count: usize,
    sum_t: f64,
    sum_phi: f64,
    sum_tt: f64,
    sum_tphi: f64,
}

impl PhaseRateFit {
    /// Starts a fit with the initial sample at `t = 0` and raw angle `phi0`
    /// (radians, typically from `atan2`).
    pub(crate) fn new(phi0: f64) -> Self {
        Self {
            prev_raw: phi0,
            unwrapped: 0.0,
            count: 1,
            sum_t: 0.0,
            sum_phi: 0.0,
            sum_tt: 0.0,
            sum_tphi: 0.0,
        }
    }

    /// Records the next sample at time `t` (seconds) and raw wrapped angle
    /// `raw_phi` (radians), unwrapping jumps larger than `π`.
    pub(crate) fn record(&mut self, t: f64, raw_phi: f64) {
        let mut delta = raw_phi - self.prev_raw;
        while delta > PI {
            delta -= 2.0 * PI;
        }
        while delta < -PI {
            delta += 2.0 * PI;
        }
        self.unwrapped += delta;
        self.prev_raw = raw_phi;

        self.count += 1;
        self.sum_t += t;
        self.sum_phi += self.unwrapped;
        self.sum_tt += t * t;
        self.sum_tphi += t * self.unwrapped;
    }

    /// Returns the least-squares slope `dφ/dt` (rad/s), or `0.0` if fewer than
    /// two distinct times were recorded.
    pub(crate) fn slope(&self) -> f64 {
        let n = self.count as f64;
        let denom = n * self.sum_tt - self.sum_t * self.sum_t;
        if denom.abs() <= 1e-30 {
            return 0.0;
        }
        (n * self.sum_tphi - self.sum_t * self.sum_phi) / denom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constant positive phase rate crossing ±π several times is unwrapped
    /// and recovered to machine precision.
    #[test]
    fn phase_rate_fit_recovers_positive_wrapping_rate() {
        let omega = 4.901;
        let dt = 1.0 / 240.0;
        let mut fit = PhaseRateFit::new(0.0);
        for step in 1..=2400 {
            let t = step as f64 * dt;
            let raw = (omega * t).sin().atan2((omega * t).cos());
            fit.record(t, raw);
        }
        assert!(
            (fit.slope() - omega).abs() < 1e-12,
            "slope {} vs {omega}",
            fit.slope()
        );
    }

    /// A negative phase rate crossing −π multiple times is unwrapped cleanly
    /// with the right sign.
    #[test]
    fn phase_rate_fit_recovers_negative_wrapping_rate() {
        let omega = -3.25;
        let dt = 1.0 / 120.0;
        let mut fit = PhaseRateFit::new(0.5);
        for step in 1..=600 {
            let t = step as f64 * dt;
            let angle = 0.5 + omega * t;
            fit.record(t, angle.sin().atan2(angle.cos()));
        }
        assert!(
            (fit.slope() - omega).abs() < 1e-12,
            "slope {} vs {omega}",
            fit.slope()
        );
    }

    /// A constant angle (zero rate) and a single-sample fit both report 0.0
    /// without dividing by zero.
    #[test]
    fn phase_rate_fit_handles_constant_and_single_sample() {
        let single = PhaseRateFit::new(1.2);
        assert_eq!(single.slope(), 0.0);

        let mut constant = PhaseRateFit::new(0.7);
        for step in 1..=10 {
            constant.record(step as f64 * 0.1, 0.7);
        }
        assert!(constant.slope().abs() < 1e-15);
    }
}
