//! Bilinear point queries, FFT wavelength measurement, and directional
//! anisotropy diagnostics for [`Pattern`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::fft::{fft2d, Complex};
use simbiguity_math::float;

use crate::pattern::Pattern;
use crate::MorphogenesisError;

impl Pattern {
    /// Bilinear point query returning `(u, v)` at normalized domain coordinates
    /// `(u_norm, v_norm) ∈ [0, 1]²`, with zero allocation.
    pub fn concentration_at(&self, u_norm: f64, v_norm: f64) -> (f64, f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let wf = w as f64;
        let hf = h as f64;

        // Wrap y periodically for all domain kinds.
        let mut gy = v_norm * hf - 0.5;
        gy -= float::floor(gy / hf) * hf;
        let y0 = (float::floor(gy) as isize).rem_euclid(h as isize) as usize;
        let y1 = (y0 + 1) % h;
        let fy = gy - float::floor(gy);

        // Wrap x on planes, clamp on cylinders/tails.
        let (x0, x1, fx) = if self.domain.periodic_x() {
            let mut gx = u_norm * wf - 0.5;
            gx -= float::floor(gx / wf) * wf;
            let x0 = (float::floor(gx) as isize).rem_euclid(w as isize) as usize;
            let x1 = (x0 + 1) % w;
            (x0, x1, gx - float::floor(gx))
        } else {
            let gx_raw = u_norm * (wf - 1.0);
            let gx = if gx_raw < 0.0 {
                0.0
            } else if gx_raw > wf - 1.0 {
                wf - 1.0
            } else {
                gx_raw
            };
            let x0 = (float::floor(gx) as usize).min(w - 1);
            let x1 = (x0 + 1).min(w - 1);
            (x0, x1, gx - (x0 as f64))
        };

        let i00 = y0 * w + x0;
        let i10 = y0 * w + x1;
        let i01 = y1 * w + x0;
        let i11 = y1 * w + x1;

        let u_top = self.u[i00] + (self.u[i10] - self.u[i00]) * fx;
        let u_bot = self.u[i01] + (self.u[i11] - self.u[i01]) * fx;
        let u_val = u_top + (u_bot - u_top) * fy;

        let v_top = self.v[i00] + (self.v[i10] - self.v[i00]) * fx;
        let v_bot = self.v[i01] + (self.v[i11] - self.v[i01]) * fx;
        let v_val = v_top + (v_bot - v_top) * fy;

        (u_val, v_val)
    }

    /// Bilinear point query returning the pattern-forming activator
    /// concentration at normalized coordinates `(u_norm, v_norm)`.
    #[inline]
    pub fn activator_at(&self, u_norm: f64, v_norm: f64) -> f64 {
        let (u, v) = self.concentration_at(u_norm, v_norm);
        if self.model.activator_index() == 0 {
            u
        } else {
            v
        }
    }

    /// Measures the dominant physical pattern wavelength using the deterministic
    /// 2D FFT from [`simbiguity_math::fft::fft2d`].
    ///
    /// Computes the power-weighted mean radial wavenumber across all non-DC
    /// modes carrying at least 20% of the peak spectral power and returns
    /// `2π / k_mean`. Returns `0.0` if the field is completely uniform.
    pub fn dominant_wavelength(&self) -> Result<f64, MorphogenesisError> {
        let w = self.domain.width;
        let h = self.domain.height;
        if !w.is_power_of_two() || !h.is_power_of_two() {
            return Err(MorphogenesisError::NonPowerOfTwoGrid {
                width: w,
                height: h,
            });
        }
        let field = self.activator_field();
        let n = field.len();
        let mean = field.iter().sum::<f64>() / (n as f64);
        let mut buf: Vec<Complex> = field
            .iter()
            .map(|&val| Complex::new(val - mean, 0.0))
            .collect();
        if fft2d(&mut buf, w, h).is_err() {
            return Err(MorphogenesisError::NonPowerOfTwoGrid {
                width: w,
                height: h,
            });
        }

        let lx = self.domain.length_x(self.scale);
        let ly = self.domain.circumference_at_col(w / 2, self.scale);

        let mut max_power = 0.0_f64;
        for ky_i in 0..h {
            for kx_i in 0..w {
                if kx_i == 0 && ky_i == 0 {
                    continue;
                }
                let p = buf[ky_i * w + kx_i].norm_sq();
                if p > max_power {
                    max_power = p;
                }
            }
        }
        if max_power <= 1e-24 {
            return Ok(0.0);
        }

        let threshold = 0.20 * max_power;
        let mut weighted_k = 0.0_f64;
        let mut total_w = 0.0_f64;
        let half_w = w / 2;
        let half_h = h / 2;
        for ky_i in 0..h {
            let my = if ky_i <= half_h {
                ky_i as f64
            } else {
                (ky_i as f64) - (h as f64)
            };
            let ky = TAU * my / ly;
            let row = ky_i * w;
            for kx_i in 0..w {
                if kx_i == 0 && ky_i == 0 {
                    continue;
                }
                let p = buf[row + kx_i].norm_sq();
                if p >= threshold {
                    let mx = if kx_i <= half_w {
                        kx_i as f64
                    } else {
                        (kx_i as f64) - (w as f64)
                    };
                    let kx = TAU * mx / lx;
                    let k = float::sqrt(kx * kx + ky * ky);
                    weighted_k += p * k;
                    total_w += p;
                }
            }
        }
        if total_w <= 0.0 || weighted_k <= 0.0 {
            return Ok(0.0);
        }
        let k_mean = weighted_k / total_w;
        Ok(TAU / k_mean)
    }

    /// Signed directional alignment `(E_x − E_y) / (E_x + E_y) ∈ [−1, 1]`
    /// computed from the physical gradient energies along `x` (axial) and `y`
    /// (circumferential).
    ///
    /// - `+1.0`: pure transverse rings around a tail (varying along `x`,
    ///   uniform around `y`).
    /// - `0.0`: isotropic spots (equal gradient energy along `x` and `y`).
    /// - `-1.0`: pure longitudinal stripes along `x`.
    pub fn stripe_alignment(&self) -> f64 {
        let (ex, ey) = self.gradient_energies(0..self.domain.width);
        let sum = ex + ey;
        if sum <= 1e-24 {
            0.0
        } else {
            (ex - ey) / sum
        }
    }

    /// Unsigned pattern anisotropy `|E_x − E_y| / (E_x + E_y) ∈ [0, 1]`.
    ///
    /// Near `0` for isotropic spots on a body, near `1` for rings on a narrow
    /// tail.
    #[inline]
    pub fn anisotropy(&self) -> f64 {
        self.stripe_alignment().abs()
    }

    /// Unsigned anisotropy restricted to the axial column range `col_start..col_end`
    /// (useful for comparing the wide base against the narrow tip of a
    /// [`crate::DomainKind::TaperedCylinder`]).
    pub fn region_anisotropy(&self, col_start: usize, col_end: usize) -> f64 {
        let start = col_start.min(self.domain.width);
        let end = col_end.min(self.domain.width);
        if start >= end {
            return 0.0;
        }
        let (ex, ey) = self.gradient_energies(start..end);
        let sum = ex + ey;
        if sum <= 1e-24 {
            0.0
        } else {
            ((ex - ey) / sum).abs()
        }
    }

    fn gradient_energies(&self, cols: core::ops::Range<usize>) -> (f64, f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let field = self.activator_field();
        let dx = self.domain.dx(self.scale);
        let inv_dx = 1.0 / dx;
        let periodic_x = self.domain.periodic_x();

        let mut ex = 0.0_f64;
        let mut ey = 0.0_f64;
        for y in 0..h {
            let y_up = if y == 0 { h - 1 } else { y - 1 };
            let y_dn = if y + 1 == h { 0 } else { y + 1 };
            let row = y * w;
            let row_up = y_up * w;
            let row_dn = y_dn * w;
            for x in cols.clone() {
                let (xl, xr, span_x) = if periodic_x {
                    let xl = if x == 0 { w - 1 } else { x - 1 };
                    let xr = if x + 1 == w { 0 } else { x + 1 };
                    (xl, xr, 2.0)
                } else if x == 0 {
                    (0, 1, 1.0)
                } else if x + 1 == w {
                    (w - 2, w - 1, 1.0)
                } else {
                    (x - 1, x + 1, 2.0)
                };
                let gx = (field[row + xr] - field[row + xl]) * (inv_dx / span_x);
                let inv_dy = 1.0 / self.domain.dy_at_col(x, self.scale);
                let gy = (field[row_dn + x] - field[row_up + x]) * (0.5 * inv_dy);
                ex += gx * gx;
                ey += gy * gy;
            }
        }
        (ex, ey)
    }
}
