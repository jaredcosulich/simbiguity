//! Deterministic symmetry-breaking seeding routines for [`Pattern`].

use core::f64::consts::TAU;

use simbiguity_math::float;

use crate::models::Model;
use crate::pattern::Pattern;

impl Pattern {
    /// Adds deterministic uniform noise in `[-amplitude, +amplitude]` to every
    /// cell using the pattern's seeded [`simbiguity_core::Rng`].
    ///
    /// For Gray–Scott initialized at `(1, 0)`, perturbs `u` downward and `v`
    /// upward so concentrations remain physically non-negative.
    pub fn seed_noise(&mut self, amplitude: f64) {
        if !amplitude.is_finite() || amplitude <= 0.0 {
            return;
        }
        match self.model {
            Model::GrayScott(_) => {
                for i in 0..self.u.len() {
                    let r = self.rng.next_f64() * amplitude;
                    let u_new = self.u[i] - r;
                    let v_new = self.v[i] + r;
                    self.u[i] = if u_new > 0.0 { u_new } else { 0.0 };
                    self.v[i] = if v_new > 0.0 { v_new } else { 0.0 };
                }
            }
            Model::Schnakenberg(_) | Model::GiererMeinhardt(_) => {
                for i in 0..self.u.len() {
                    let du = (2.0 * self.rng.next_f64() - 1.0) * amplitude;
                    let dv = (2.0 * self.rng.next_f64() - 1.0) * amplitude;
                    let u_new = self.u[i] + du;
                    let v_new = self.v[i] + dv;
                    self.u[i] = if u_new > 1e-6 { u_new } else { 1e-6 };
                    self.v[i] = if v_new > 1e-6 { v_new } else { 1e-6 };
                }
            }
        }
        self.refresh_state();
    }

    /// Paints a localized activator spot at normalized coordinates
    /// `(u_norm, v_norm) ∈ [0, 1]²` with normalized radius `radius`.
    pub fn seed_spot(&mut self, u_norm: f64, v_norm: f64, radius: f64) {
        if !u_norm.is_finite() || !v_norm.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return;
        }
        let w = self.domain.width;
        let h = self.domain.height;
        let cx = u_norm * (w as f64);
        let cy = v_norm * (h as f64);
        let min_dim = if w < h { w } else { h } as f64;
        let r_cells = (radius * min_dim).max(1.5);
        let r2 = r_cells * r_cells;
        let periodic_x = self.domain.periodic_x();

        for y in 0..h {
            let mut dy = (y as f64 + 0.5) - cy;
            let hf = h as f64;
            if dy > 0.5 * hf {
                dy -= hf;
            } else if dy < -0.5 * hf {
                dy += hf;
            }
            let row = y * w;
            for x in 0..w {
                let mut dx = (x as f64 + 0.5) - cx;
                if periodic_x {
                    let wf = w as f64;
                    if dx > 0.5 * wf {
                        dx -= wf;
                    } else if dx < -0.5 * wf {
                        dx += wf;
                    }
                }
                if dx * dx + dy * dy <= r2 {
                    let idx = row + x;
                    let jitter = 0.02 * (2.0 * self.rng.next_f64() - 1.0);
                    match self.model {
                        Model::GrayScott(_) => {
                            self.u[idx] = clamp01(0.50 + jitter);
                            self.v[idx] = clamp01(0.25 + jitter);
                        }
                        Model::Schnakenberg(_) | Model::GiererMeinhardt(_) => {
                            let (u0, v0) = self.model.steady_state();
                            let u_val = u0 * 1.45 + jitter;
                            let v_val = v0 * 0.75 + jitter;
                            self.u[idx] = if u_val > 1e-6 { u_val } else { 1e-6 };
                            self.v[idx] = if v_val > 1e-6 { v_val } else { 1e-6 };
                        }
                    }
                }
            }
        }
        self.refresh_state();
    }

    /// Seeds `count` deterministic Gray–Scott nucleation patches of half-size
    /// `half_size` cells across the grid.
    pub fn seed_gray_scott_scattered(&mut self, count: usize, half_size: usize) {
        let w = self.domain.width;
        let h = self.domain.height;
        let hs = half_size.max(1);
        for _ in 0..count {
            let cx = self.rng.range_u32(0, w as u32) as usize;
            let cy = self.rng.range_u32(0, h as u32) as usize;
            for dy in 0..(2 * hs + 1) {
                let y = (cy + dy + h - hs) % h;
                let row = y * w;
                for dx in 0..(2 * hs + 1) {
                    let x = if self.domain.periodic_x() {
                        (cx + dx + w - hs) % w
                    } else {
                        let xi = (cx + dx).saturating_sub(hs);
                        if xi >= w {
                            w - 1
                        } else {
                            xi
                        }
                    };
                    let idx = row + x;
                    let j1 = 0.04 * (2.0 * self.rng.next_f64() - 1.0);
                    let j2 = 0.04 * (2.0 * self.rng.next_f64() - 1.0);
                    self.u[idx] = clamp01(0.50 + j1);
                    self.v[idx] = clamp01(0.25 + j2);
                }
            }
        }
        self.refresh_state();
    }

    /// Seeds parallel perturbed bands suited to initializing zebra-stripe
    /// Gray–Scott patterns.
    pub fn seed_gray_scott_stripes(&mut self) {
        let w = self.domain.width;
        let h = self.domain.height;
        let bands = (w / 14).max(3);
        for b in 0..bands {
            let cx = ((b as f64 + 0.5) * (w as f64) / (bands as f64)) as usize;
            for y in 0..h {
                let wiggle =
                    (2.0 * float::sin(TAU * (y as f64) / (h as f64) * 2.0 + (b as f64))) as isize;
                for dx in -1_isize..=1_isize {
                    let xi = (cx as isize + dx + wiggle).rem_euclid(w as isize) as usize;
                    let idx = y * w + xi;
                    let j = 0.03 * (2.0 * self.rng.next_f64() - 1.0);
                    self.u[idx] = clamp01(0.50 + j);
                    self.v[idx] = clamp01(0.25 + j);
                }
            }
        }
        self.refresh_state();
    }
}

#[inline]
fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}
