//! 2D Cartesian electrostatic Laplace grid with red-black SOR and multigrid V-cycles.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::{float, Vec2};

use crate::error::LightningError;

use super::multigrid2d::{
    build_mg_levels_2d, compute_residual_2d_zero_rhs, mg_solve_coarse_2d, neighbour_avg_2d,
    prolongate_add_2d, rb_sor_2d_fast, restrict_2d, MultigridLevel2d,
};
use super::SolveResult;

/// 2D Cartesian electrostatic potential grid (`y = 0` at ground, `y = height - 1` at cloud).
///
/// Free cells satisfy the discrete Laplace equation `φ(x, y) = avg(neighbours)`
/// with homogeneous Neumann (zero-flux) conditions on outer edges that are not
/// marked fixed. Dirichlet cells (`fixed == 1`) keep their prescribed potential.
#[derive(Debug, Clone)]
pub struct LaplaceGrid2d {
    width: usize,
    height: usize,
    potential: Vec<f64>,
    fixed: Vec<u8>,
    mg_levels: Vec<MultigridLevel2d>,
    mg_residual: Vec<f64>,
}

impl LaplaceGrid2d {
    /// Creates a zero-initialised 2D Laplace grid of size `width × height`.
    pub fn new(width: usize, height: usize) -> Result<Self, LightningError> {
        if width < 3 || height < 3 {
            return Err(LightningError::InvalidGridDimensions {
                width,
                height,
                depth: 1,
            });
        }
        let len = width * height;
        let mg_levels = build_mg_levels_2d(width, height);
        Ok(Self {
            width,
            height,
            potential: vec![0.0; len],
            fixed: vec![0; len],
            mg_levels,
            mg_residual: vec![0.0; len],
        })
    }

    /// Grid width in cells (`x` axis).
    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Grid height in cells (`y` axis).
    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Row-major slice of potentials (`y * width + x`).
    #[inline]
    pub fn potentials(&self) -> &[f64] {
        &self.potential
    }

    /// Row-major Dirichlet mask (`1` = fixed potential, `0` = free).
    #[inline]
    pub fn fixed_mask(&self) -> &[u8] {
        &self.fixed
    }

    #[inline]
    fn idx(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    /// Marks cell `(x, y)` as a fixed Dirichlet electrode at `potential`.
    pub fn set_fixed(&mut self, x: usize, y: usize, potential: f64) -> Result<(), LightningError> {
        if x >= self.width || y >= self.height {
            return Err(LightningError::CellOutOfBounds { x, y, z: 0 });
        }
        let i = self.idx(x, y);
        self.fixed[i] = 1;
        self.potential[i] = potential;
        Ok(())
    }

    /// Marks cell `(x, y)` as a free dielectric cell.
    pub fn set_free(&mut self, x: usize, y: usize) -> Result<(), LightningError> {
        if x >= self.width || y >= self.height {
            return Err(LightningError::CellOutOfBounds { x, y, z: 0 });
        }
        let i = self.idx(x, y);
        self.fixed[i] = 0;
        Ok(())
    }

    /// Sets the potential at `(x, y)` without changing its fixed/free flag.
    pub fn set_potential(
        &mut self,
        x: usize,
        y: usize,
        potential: f64,
    ) -> Result<(), LightningError> {
        if x >= self.width || y >= self.height {
            return Err(LightningError::CellOutOfBounds { x, y, z: 0 });
        }
        let i = self.idx(x, y);
        self.potential[i] = potential;
        Ok(())
    }

    /// Returns `true` if cell `(x, y)` is a fixed Dirichlet cell.
    #[inline]
    pub fn is_fixed(&self, x: usize, y: usize) -> bool {
        x < self.width && y < self.height && self.fixed[self.idx(x, y)] != 0
    }

    /// Returns the potential at cell `(x, y)` (clamped to bounds).
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> f64 {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        self.potential[self.idx(cx, cy)]
    }

    /// Initialises all free cells with a linear vertical ramp from
    /// `bottom_potential` (`y = 0`) to `top_potential` (`y = height - 1`).
    pub fn init_vertical_ramp(&mut self, bottom_potential: f64, top_potential: f64) {
        let denom = (self.height - 1) as f64;
        for y in 0..self.height {
            let t = y as f64 / denom;
            let val = bottom_potential + t * (top_potential - bottom_potential);
            let row = y * self.width;
            for x in 0..self.width {
                let i = row + x;
                if self.fixed[i] == 0 {
                    self.potential[i] = val;
                }
            }
        }
    }

    /// Near-optimal SOR relaxation factor `ω = 2 / (1 + sin(π / N))`.
    pub fn optimal_sor_omega(&self) -> f64 {
        let n = self.width.max(self.height) as f64;
        let omega = 2.0 / (1.0 + float::sin(PI / n));
        float::clamp_f64(omega, 1.0, 1.95)
    }

    /// Runs one full red-black SOR sweep with factor `omega`, returning the max update magnitude.
    pub fn red_black_sor_sweep(&mut self, omega: f64) -> f64 {
        rb_sor_2d_zero_rhs(
            &mut self.potential,
            &self.fixed,
            self.width,
            self.height,
            omega,
        )
    }

    /// Runs `sweeps` local red-black SOR sweeps inside `[x0, x1) × [y0, y1)`.
    pub fn red_black_sor_box(
        &mut self,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        omega: f64,
        sweeps: usize,
    ) {
        let bx0 = x0.min(self.width);
        let by0 = y0.min(self.height);
        let bx1 = x1.min(self.width);
        let by1 = y1.min(self.height);
        if bx0 >= bx1 || by0 >= by1 {
            return;
        }
        for _ in 0..sweeps {
            rb_sor_2d_fast(
                &mut self.potential,
                &self.fixed,
                self.width,
                self.height,
                bx0,
                by0,
                bx1,
                by1,
                omega,
            );
        }
    }

    /// Executes one 2D geometric multigrid V-cycle over the full grid.
    pub fn multigrid_v_cycle(&mut self) {
        let w = self.width;
        let h = self.height;
        if self.mg_levels.is_empty() {
            rb_sor_2d_fast(&mut self.potential, &self.fixed, w, h, 0, 0, w, h, 1.0);
            rb_sor_2d_fast(&mut self.potential, &self.fixed, w, h, 0, 0, w, h, 1.0);
            return;
        }

        rb_sor_2d_fast(&mut self.potential, &self.fixed, w, h, 0, 0, w, h, 1.0);
        rb_sor_2d_fast(&mut self.potential, &self.fixed, w, h, 0, 0, w, h, 1.0);

        compute_residual_2d_zero_rhs(&self.potential, &self.fixed, w, h, &mut self.mg_residual);

        restrict_2d(&self.mg_residual, &self.fixed, w, h, &mut self.mg_levels[0]);

        mg_solve_coarse_2d(&mut self.mg_levels, 0);

        prolongate_add_2d(&self.mg_levels[0], &self.fixed, w, h, &mut self.potential);

        rb_sor_2d_fast(&mut self.potential, &self.fixed, w, h, 0, 0, w, h, 1.0);
        rb_sor_2d_fast(&mut self.potential, &self.fixed, w, h, 0, 0, w, h, 1.0);
    }

    /// Maximum discrete Laplacian residual `|φ - avg(nbrs)|` over all free cells.
    pub fn max_residual(&self) -> f64 {
        let w = self.width;
        let h = self.height;
        let mut max_r = 0.0_f64;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let i = row + x;
                if self.fixed[i] != 0 {
                    continue;
                }
                let avg = neighbour_avg_2d(&self.potential, w, h, x, y);
                let r = float::abs(self.potential[i] - avg);
                if r > max_r {
                    max_r = r;
                }
            }
        }
        max_r
    }

    /// Solves the 2D Laplace equation until `max_residual() <= tolerance` or `max_iters` is reached.
    ///
    /// Uses multigrid V-cycles on grids of size ≥ 8×8 and optimal red-black SOR on
    /// smaller grids, guaranteeing rapid convergence to machine-level residuals.
    pub fn solve(
        &mut self,
        tolerance: f64,
        max_iters: usize,
    ) -> Result<SolveResult, LightningError> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(LightningError::InvalidTolerance { tolerance });
        }

        let use_mg = !self.mg_levels.is_empty();
        let omega = self.optimal_sor_omega();
        let mut iterations = 0usize;
        let mut residual = self.max_residual();

        while residual > tolerance && iterations < max_iters {
            if use_mg {
                self.multigrid_v_cycle();
                self.red_black_sor_sweep(1.25);
            } else {
                self.red_black_sor_sweep(omega);
            }
            iterations += 1;
            residual = self.max_residual();
        }

        Ok(SolveResult {
            iterations,
            max_residual: residual,
            converged: residual <= tolerance,
        })
    }

    /// Local electric field `E = -∇φ` at cell `(x, y)` in units of potential per metre.
    pub fn field_at_cell(&self, x: usize, y: usize, cell_size: f64) -> Vec2 {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        let inv = if cell_size > 0.0 {
            1.0 / cell_size
        } else {
            1.0
        };

        let dphi_dx = if cx == 0 {
            (self.get(1, cy) - self.get(0, cy)) * inv
        } else if cx == self.width - 1 {
            (self.get(cx, cy) - self.get(cx - 1, cy)) * inv
        } else {
            (self.get(cx + 1, cy) - self.get(cx - 1, cy)) * (0.5 * inv)
        };

        let dphi_dy = if cy == 0 {
            (self.get(cx, 1) - self.get(cx, 0)) * inv
        } else if cy == self.height - 1 {
            (self.get(cx, cy) - self.get(cx, cy - 1)) * inv
        } else {
            (self.get(cx, cy + 1) - self.get(cx, cy - 1)) * (0.5 * inv)
        };

        Vec2::new(-dphi_dx, -dphi_dy)
    }

    /// Bilinearly interpolated potential at world position `(x_world, y_world)` (metres).
    pub fn sample_potential(&self, x_world: f64, y_world: f64, cell_size: f64) -> f64 {
        let inv = if cell_size > 0.0 {
            1.0 / cell_size
        } else {
            1.0
        };
        let fx = float::clamp_f64(x_world * inv, 0.0, (self.width - 1) as f64);
        let fy = float::clamp_f64(y_world * inv, 0.0, (self.height - 1) as f64);
        let x0 = (float::floor(fx) as usize).min(self.width - 1);
        let y0 = (float::floor(fy) as usize).min(self.height - 1);
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;

        let p00 = self.get(x0, y0);
        let p10 = self.get(x1, y0);
        let p01 = self.get(x0, y1);
        let p11 = self.get(x1, y1);
        let a = p00 + tx * (p10 - p00);
        let b = p01 + tx * (p11 - p01);
        a + ty * (b - a)
    }
}

#[inline(never)]
fn rb_sor_2d_zero_rhs(u: &mut [f64], fixed: &[u8], w: usize, h: usize, omega: f64) -> f64 {
    let mut max_delta = 0.0_f64;
    for colour in 0..2usize {
        for y in 0..h {
            let row = y * w;
            let mut x = (y + colour) & 1;
            while x < w {
                let i = row + x;
                if fixed[i] == 0 {
                    let target = if x > 0 && x + 1 < w && y > 0 && y + 1 < h {
                        0.25 * (u[i - 1] + u[i + 1] + u[i - w] + u[i + w])
                    } else {
                        neighbour_avg_2d(u, w, h, x, y)
                    };
                    let delta = omega * (target - u[i]);
                    u[i] += delta;
                    let mag = float::abs(delta);
                    if mag > max_delta {
                        max_delta = mag;
                    }
                }
                x += 2;
            }
        }
    }
    max_delta
}
