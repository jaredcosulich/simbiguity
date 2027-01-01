//! Double-precision (`f64`) per-bin `(cos(ωt), sin(ωt))` phasor recurrence
//! state for [`crate::Ocean`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;
#[cfg(test)]
use simbiguity_math::F64x2;

use crate::ocean_spectrum::is_same_dt;

/// Number of uniform-`dt` phasor recurrence steps between SIMD Newton-Raphson
/// unit-circle renormalisations in `f64`.
const PHASOR_RENORM_INTERVAL: u32 = 64;

/// Per-bin `(cos(ωt), sin(ωt))` phasor recurrence state in `f64`.
#[derive(Debug, Clone)]
pub(crate) struct PhasorStateF64 {
    pub c: Vec<f64>,
    pub s: Vec<f64>,
    pub rotor_c: Vec<f64>,
    pub rotor_s: Vec<f64>,
    cached_dt: Option<f64>,
    steps: u32,
}

impl PhasorStateF64 {
    /// Initializes all phasors to `(1, 0)` at `t = 0`.
    pub(crate) fn new(len: usize) -> Self {
        Self {
            c: vec![1.0_f64; len],
            s: vec![0.0_f64; len],
            rotor_c: vec![1.0_f64; len],
            rotor_s: vec![0.0_f64; len],
            cached_dt: None,
            steps: 0,
        }
    }

    /// Advances all bins to time `t` using SIMD complex rotation when `dt`
    /// matches the cached step, or exact [`float::sin_cos`] otherwise.
    #[cfg(test)]
    pub(crate) fn advance(&mut self, omega: &[f64], t: f64, prev_time: f64, dt: f64) {
        if t == 0.0 {
            self.c.fill(1.0);
            self.s.fill(0.0);
            self.steps = 0;
            return;
        }
        if let Some(cdt) = self.cached_dt {
            if dt.is_finite() && dt != 0.0 && is_same_dt(dt, cdt, t) {
                self.rotate_simd();
                return;
            }
        }
        self.seed_exact(omega, omega.len(), t, prev_time, dt);
    }

    /// Prepares the active prefix `0..active_len` for time `t`.
    ///
    /// Returns `Some(renorm)` when steady-state uniform-`dt` phasor rotation
    /// can be fused directly into the spectrum fill pass, or `None` when
    /// `self.c`/`self.s` are already populated for time `t`.
    pub(crate) fn prepare_fused_step(
        &mut self,
        omega: &[f64],
        active_len: usize,
        t: f64,
        prev_time: f64,
        dt: f64,
    ) -> Option<bool> {
        let len = active_len.min(self.c.len());
        if t == 0.0 {
            self.c[..len].fill(1.0);
            self.s[..len].fill(0.0);
            self.steps = 0;
            return None;
        }
        if let Some(cdt) = self.cached_dt {
            if dt.is_finite() && dt != 0.0 && is_same_dt(dt, cdt, t) {
                self.steps += 1;
                let renorm = self.steps >= PHASOR_RENORM_INTERVAL;
                if renorm {
                    self.steps = 0;
                }
                return Some(renorm);
            }
        }
        self.seed_exact(omega, len, t, prev_time, dt);
        None
    }

    #[cfg(test)]
    fn rotate_simd(&mut self) {
        self.steps += 1;
        let renorm = self.steps >= PHASOR_RENORM_INTERVAL;
        if renorm {
            self.steps = 0;
        }
        let half_v = F64x2::splat(0.5);
        let three_v = F64x2::splat(3.0);
        let len = self.c.len();
        if self.s.len() < len || self.rotor_c.len() < len || self.rotor_s.len() < len {
            return;
        }
        let pairs = len / 2;
        let aligned = pairs * 2;
        for p in 0..pairs {
            let i = p * 2;
            let c = F64x2::new(self.c[i], self.c[i + 1]);
            let s = F64x2::new(self.s[i], self.s[i + 1]);
            let dc = F64x2::new(self.rotor_c[i], self.rotor_c[i + 1]);
            let ds = F64x2::new(self.rotor_s[i], self.rotor_s[i + 1]);
            let mut nc = c * dc - s * ds;
            let mut ns = s * dc + c * ds;
            if renorm {
                let inv = half_v * (three_v - (nc * nc + ns * ns));
                nc *= inv;
                ns *= inv;
            }
            let [c0, c1] = nc.to_array();
            let [s0, s1] = ns.to_array();
            self.c[i] = c0;
            self.c[i + 1] = c1;
            self.s[i] = s0;
            self.s[i + 1] = s1;
        }
        for i in aligned..len {
            let (c, s) = (self.c[i], self.s[i]);
            let (dc, ds) = (self.rotor_c[i], self.rotor_s[i]);
            let mut nc = c * dc - s * ds;
            let mut ns = s * dc + c * ds;
            if renorm {
                let inv = 0.5 * (3.0 - (nc * nc + ns * ns));
                nc *= inv;
                ns *= inv;
            }
            self.c[i] = nc;
            self.s[i] = ns;
        }
    }

    fn seed_exact(&mut self, omega: &[f64], active_len: usize, t: f64, prev_time: f64, dt: f64) {
        let reuse_as_rotor = prev_time == 0.0 && dt.is_finite() && dt != 0.0;
        let compute_rotor = !reuse_as_rotor && dt.is_finite() && dt != 0.0;
        let len = active_len.min(omega.len());
        for (i, &w) in omega[..len].iter().enumerate() {
            if w == 0.0 {
                self.c[i] = 1.0;
                self.s[i] = 0.0;
                if reuse_as_rotor || compute_rotor {
                    self.rotor_c[i] = 1.0;
                    self.rotor_s[i] = 0.0;
                }
            } else {
                let (s, c) = float::sin_cos(w * t);
                self.c[i] = c;
                self.s[i] = s;
                if reuse_as_rotor {
                    self.rotor_c[i] = c;
                    self.rotor_s[i] = s;
                } else if compute_rotor {
                    let (ds, dc) = float::sin_cos(w * dt);
                    self.rotor_c[i] = dc;
                    self.rotor_s[i] = ds;
                }
            }
        }
        self.cached_dt = if reuse_as_rotor || compute_rotor {
            Some(dt)
        } else {
            None
        };
        self.steps = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `PhasorStateF64` tracks exact `sin_cos(ωt)` across multiple
    /// renormalisation intervals (200 steps) while keeping unit magnitude,
    /// resetting cleanly at `t = 0` and falling back accurately on irregular `dt`.
    #[test]
    fn phasor_f64_recurrence_renormalizes_and_tracks_exact_trig() {
        let omega = [0.0, 0.5, 1.7, 4.3];
        let mut st = PhasorStateF64::new(omega.len());
        let dt = 0.05;
        let mut t = 0.0;
        for _ in 0..200 {
            let next = t + dt;
            st.advance(&omega, next, t, dt);
            t = next;
        }
        for (i, &w) in omega.iter().enumerate() {
            let (es, ec) = float::sin_cos(w * t);
            let mag = float::sqrt(st.c[i] * st.c[i] + st.s[i] * st.s[i]);
            assert!((mag - 1.0).abs() <= 1e-12, "unit drift {mag}");
            assert!((st.c[i] - ec).abs() <= 1e-10, "cos drift");
            assert!((st.s[i] - es).abs() <= 1e-10, "sin drift");
        }
        // Irregular dt reseeds exact trig.
        let t_jump = t + 0.37;
        st.advance(&omega, t_jump, t, 0.37);
        for (i, &w) in omega.iter().enumerate() {
            let (es, ec) = float::sin_cos(w * t_jump);
            assert_eq!(st.c[i], ec);
            assert_eq!(st.s[i], es);
        }
        st.advance(&omega, 0.0, t_jump, -t_jump);
        assert_eq!(st.c, vec![1.0; 4]);
        assert_eq!(st.s, vec![0.0; 4]);
    }
}
