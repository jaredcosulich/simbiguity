//! 3D Cartesian electrostatic Laplace grid with red-black SOR relaxation.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::{float, Vec3};

use crate::error::LightningError;

use super::SolveResult;

/// 3D Cartesian electrostatic potential grid (`y` vertical up, `x` right, `z` depth).
#[derive(Debug, Clone)]
pub struct LaplaceGrid3d {
    width: usize,
    height: usize,
    depth: usize,
    potential: Vec<f64>,
    fixed: Vec<u8>,
}

impl LaplaceGrid3d {
    /// Creates a zero-initialised 3D Laplace grid of size `width × height × depth`.
    pub fn new(width: usize, height: usize, depth: usize) -> Result<Self, LightningError> {
        if width < 3 || height < 3 || depth < 3 {
            return Err(LightningError::InvalidGridDimensions {
                width,
                height,
                depth,
            });
        }
        let len = width * height * depth;
        Ok(Self {
            width,
            height,
            depth,
            potential: vec![0.0; len],
            fixed: vec![0; len],
        })
    }

    /// Grid width (`x` axis).
    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Grid height (`y` axis, vertical up).
    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Grid depth (`z` axis).
    #[inline]
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Flat potential buffer indexed by `(z * height + y) * width + x`.
    #[inline]
    pub fn potentials(&self) -> &[f64] {
        &self.potential
    }

    /// Flat Dirichlet mask (`1` = fixed, `0` = free).
    #[inline]
    pub fn fixed_mask(&self) -> &[u8] {
        &self.fixed
    }

    #[inline]
    fn idx(&self, x: usize, y: usize, z: usize) -> usize {
        (z * self.height + y) * self.width + x
    }

    /// Marks cell `(x, y, z)` as a fixed Dirichlet electrode at `potential`.
    pub fn set_fixed(
        &mut self,
        x: usize,
        y: usize,
        z: usize,
        potential: f64,
    ) -> Result<(), LightningError> {
        if x >= self.width || y >= self.height || z >= self.depth {
            return Err(LightningError::CellOutOfBounds { x, y, z });
        }
        let i = self.idx(x, y, z);
        self.fixed[i] = 1;
        self.potential[i] = potential;
        Ok(())
    }

    /// Returns `true` if cell `(x, y, z)` is a fixed Dirichlet cell.
    #[inline]
    pub fn is_fixed(&self, x: usize, y: usize, z: usize) -> bool {
        x < self.width && y < self.height && z < self.depth && self.fixed[self.idx(x, y, z)] != 0
    }

    /// Returns the potential at cell `(x, y, z)` (clamped to bounds).
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> f64 {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        let cz = z.min(self.depth - 1);
        self.potential[self.idx(cx, cy, cz)]
    }

    /// Initialises free cells with a linear vertical ramp from `bottom_potential`
    /// (`y = 0`) to `top_potential` (`y = height - 1`).
    pub fn init_vertical_ramp(&mut self, bottom_potential: f64, top_potential: f64) {
        let denom = (self.height - 1) as f64;
        for z in 0..self.depth {
            for y in 0..self.height {
                let t = y as f64 / denom;
                let val = bottom_potential + t * (top_potential - bottom_potential);
                let base = (z * self.height + y) * self.width;
                for x in 0..self.width {
                    let i = base + x;
                    if self.fixed[i] == 0 {
                        self.potential[i] = val;
                    }
                }
            }
        }
    }

    /// Near-optimal 3D SOR relaxation parameter.
    pub fn optimal_sor_omega(&self) -> f64 {
        let n = self.width.max(self.height).max(self.depth) as f64;
        let omega = 2.0 / (1.0 + float::sin(PI / n));
        float::clamp_f64(omega, 1.0, 1.92)
    }

    /// Runs one full 3D red-black SOR sweep with factor `omega`, returning max update magnitude.
    pub fn red_black_sor_sweep(&mut self, omega: f64) -> f64 {
        self.red_black_sor_box_inner(0, 0, 0, self.width, self.height, self.depth, omega)
    }

    /// Runs `sweeps` local 3D red-black SOR sweeps inside `[x0, x1) × [y0, y1) × [z0, z1)`.
    #[allow(clippy::too_many_arguments)]
    pub fn red_black_sor_box(
        &mut self,
        x0: usize,
        y0: usize,
        z0: usize,
        x1: usize,
        y1: usize,
        z1: usize,
        omega: f64,
        sweeps: usize,
    ) {
        let bx0 = x0.min(self.width);
        let by0 = y0.min(self.height);
        let bz0 = z0.min(self.depth);
        let bx1 = x1.min(self.width);
        let by1 = y1.min(self.height);
        let bz1 = z1.min(self.depth);
        if bx0 >= bx1 || by0 >= by1 || bz0 >= bz1 {
            return;
        }
        for _ in 0..sweeps {
            self.red_black_sor_box_inner(bx0, by0, bz0, bx1, by1, bz1, omega);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn red_black_sor_box_inner(
        &mut self,
        x0: usize,
        y0: usize,
        z0: usize,
        x1: usize,
        y1: usize,
        z1: usize,
        omega: f64,
    ) -> f64 {
        let w = self.width;
        let h = self.height;
        let d = self.depth;
        let stride_z = w * h;
        let mut max_delta = 0.0_f64;

        for colour in 0..2usize {
            for z in z0..z1 {
                let z_off = z * stride_z;
                for y in y0..y1 {
                    let row = z_off + y * w;
                    let start_x = x0 + ((x0 + y + z + colour) & 1);
                    let mut x = start_x;
                    while x < x1 {
                        let i = row + x;
                        if self.fixed[i] == 0 {
                            let mut sum = 0.0;
                            let mut count = 0.0;
                            if x > 0 {
                                sum += self.potential[i - 1];
                                count += 1.0;
                            }
                            if x + 1 < w {
                                sum += self.potential[i + 1];
                                count += 1.0;
                            }
                            if y > 0 {
                                sum += self.potential[i - w];
                                count += 1.0;
                            }
                            if y + 1 < h {
                                sum += self.potential[i + w];
                                count += 1.0;
                            }
                            if z > 0 {
                                sum += self.potential[i - stride_z];
                                count += 1.0;
                            }
                            if z + 1 < d {
                                sum += self.potential[i + stride_z];
                                count += 1.0;
                            }
                            let target = sum / count;
                            let old = self.potential[i];
                            let next = old + omega * (target - old);
                            let delta = float::abs(next - old);
                            if delta > max_delta {
                                max_delta = delta;
                            }
                            self.potential[i] = next;
                        }
                        x += 2;
                    }
                }
            }
        }
        max_delta
    }

    /// Maximum discrete 3D Laplacian residual across all free cells.
    pub fn max_residual(&self) -> f64 {
        let w = self.width;
        let h = self.height;
        let d = self.depth;
        let stride_z = w * h;
        let mut max_r = 0.0_f64;

        for z in 0..d {
            let z_off = z * stride_z;
            for y in 0..h {
                let row = z_off + y * w;
                for x in 0..w {
                    let i = row + x;
                    if self.fixed[i] != 0 {
                        continue;
                    }
                    let mut sum = 0.0;
                    let mut count = 0.0;
                    if x > 0 {
                        sum += self.potential[i - 1];
                        count += 1.0;
                    }
                    if x + 1 < w {
                        sum += self.potential[i + 1];
                        count += 1.0;
                    }
                    if y > 0 {
                        sum += self.potential[i - w];
                        count += 1.0;
                    }
                    if y + 1 < h {
                        sum += self.potential[i + w];
                        count += 1.0;
                    }
                    if z > 0 {
                        sum += self.potential[i - stride_z];
                        count += 1.0;
                    }
                    if z + 1 < d {
                        sum += self.potential[i + stride_z];
                        count += 1.0;
                    }
                    let r = float::abs(self.potential[i] - sum / count);
                    if r > max_r {
                        max_r = r;
                    }
                }
            }
        }
        max_r
    }

    /// Solves the 3D Laplace equation with optimal red-black SOR until `max_residual <= tolerance`.
    pub fn solve(
        &mut self,
        tolerance: f64,
        max_iters: usize,
    ) -> Result<SolveResult, LightningError> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(LightningError::InvalidTolerance { tolerance });
        }
        let omega = self.optimal_sor_omega();
        let mut iterations = 0usize;
        let mut residual = self.max_residual();

        while residual > tolerance && iterations < max_iters {
            self.red_black_sor_sweep(omega);
            iterations += 1;
            if iterations % 5 == 0 || iterations == max_iters {
                residual = self.max_residual();
            }
        }
        residual = self.max_residual();
        Ok(SolveResult {
            iterations,
            max_residual: residual,
            converged: residual <= tolerance,
        })
    }

    /// Local 3D electric field `E = -∇φ` at cell `(x, y, z)`.
    pub fn field_at_cell(&self, x: usize, y: usize, z: usize, cell_size: f64) -> Vec3 {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        let cz = z.min(self.depth - 1);
        let inv = if cell_size > 0.0 {
            1.0 / cell_size
        } else {
            1.0
        };

        let dx = if cx == 0 {
            (self.get(1, cy, cz) - self.get(0, cy, cz)) * inv
        } else if cx == self.width - 1 {
            (self.get(cx, cy, cz) - self.get(cx - 1, cy, cz)) * inv
        } else {
            (self.get(cx + 1, cy, cz) - self.get(cx - 1, cy, cz)) * (0.5 * inv)
        };

        let dy = if cy == 0 {
            (self.get(cx, 1, cz) - self.get(cx, 0, cz)) * inv
        } else if cy == self.height - 1 {
            (self.get(cx, cy, cz) - self.get(cx, cy - 1, cz)) * inv
        } else {
            (self.get(cx, cy + 1, cz) - self.get(cx, cy - 1, cz)) * (0.5 * inv)
        };

        let dz = if cz == 0 {
            (self.get(cx, cy, 1) - self.get(cx, cy, 0)) * inv
        } else if cz == self.depth - 1 {
            (self.get(cx, cy, cz) - self.get(cx, cy, cz - 1)) * inv
        } else {
            (self.get(cx, cy, cz + 1) - self.get(cx, cy, cz - 1)) * (0.5 * inv)
        };

        Vec3::new(-dx, -dy, -dz)
    }

    /// Trilinearly interpolated potential at world position `pos` (metres).
    pub fn sample_potential(&self, pos: Vec3, cell_size: f64) -> f64 {
        let inv = if cell_size > 0.0 {
            1.0 / cell_size
        } else {
            1.0
        };
        let fx = float::clamp_f64(pos.x * inv, 0.0, (self.width - 1) as f64);
        let fy = float::clamp_f64(pos.y * inv, 0.0, (self.height - 1) as f64);
        let fz = float::clamp_f64(pos.z * inv, 0.0, (self.depth - 1) as f64);
        let x0 = (float::floor(fx) as usize).min(self.width - 1);
        let y0 = (float::floor(fy) as usize).min(self.height - 1);
        let z0 = (float::floor(fz) as usize).min(self.depth - 1);
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let tz = fz - z0 as f64;

        let lerp = |a: f64, b: f64, t: f64| a + t * (b - a);
        let c00 = lerp(self.get(x0, y0, z0), self.get(x1, y0, z0), tx);
        let c10 = lerp(self.get(x0, y1, z0), self.get(x1, y1, z0), tx);
        let c01 = lerp(self.get(x0, y0, z1), self.get(x1, y0, z1), tx);
        let c11 = lerp(self.get(x0, y1, z1), self.get(x1, y1, z1), tx);
        lerp(lerp(c00, c10, ty), lerp(c01, c11, ty), tz)
    }
}
