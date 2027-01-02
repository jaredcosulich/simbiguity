//! Shared deterministic 2D SIMD stencil kernels built on [`crate::simd::F64x2`].
//!
//! Provides row-slice, bounds-check-free kernels for the grid simulation
//! engines:
//!
//! - **Row-wise `map` / `zip`**: [`map_slice`], [`zip2_slice`], [`zip3_slice`],
//!   and halo-aware 5-point row visitors [`for_each_stencil5_rows`] and
//!   [`for_each_zip2_stencil5_rows`].
//! - **5- and 9-point Laplacians**: [`laplacian_5pt`], [`laplacian_5pt_aniso`],
//!   [`step_diffusion_5pt`], [`weighted_5pt`], [`laplacian_9pt`], and
//!   [`stencil_9pt`].
//! - **Central-difference gradient**: [`gradient_2d`].
//! - **First-order upwind advection**: [`upwind_grad_2d_x2`],
//!   [`upwind_advect_2d`], and [`upwind_advect_diffuse_2d`].
//! - **D8 row-pair slope reduction and deterministic SIMD cosine**:
//!   [`max_d8_row_pair`] and [`cos_x2`].
//!
//! Every SIMD kernel keeps the exact IEEE-754 operation order of its
//! `*_scalar` twin so native x86/ARM, SIMD WebAssembly, and scalar WebAssembly
//! agree bit for bit.

mod advect;
#[cfg(test)]
mod heat_kernel_tests;
mod laplacian;
mod ops;
mod powerlaw_avx2;
mod rows;
mod zip_stencil;

pub use advect::{
    gradient_2d, gradient_2d_scalar, upwind_advect_2d, upwind_advect_2d_scalar,
    upwind_advect_diffuse_2d, upwind_advect_diffuse_2d_scalar, upwind_grad_2d_x2,
};
pub use laplacian::{
    laplacian_5pt, laplacian_5pt_aniso, laplacian_5pt_aniso_scalar, laplacian_5pt_scalar,
    laplacian_9pt, laplacian_9pt_scalar, stencil_9pt, stencil_9pt_scalar, step_diffusion_5pt,
    step_diffusion_5pt_scalar, weighted_5pt, weighted_5pt_scalar,
};
pub use ops::{cos_x2, max_d8_row_pair, max_d8_row_pair_scalar};
pub use powerlaw_avx2::{
    staggered_powerlaw_diffusion_step_avx2, StaggeredPowerLawParams, StaggeredStepResult,
};
pub use rows::{
    for_each_stencil5_rows, for_each_stencil5_rows_scalar, map_slice, map_slice_scalar, zip2_slice,
    zip2_slice_scalar, zip3_slice, zip3_slice_scalar,
};
pub use zip_stencil::{for_each_zip2_stencil5_rows, for_each_zip2_stencil5_rows_scalar};

/// `true` whenever hardware SIMD lanes are available at compile time (native
/// targets and `wasm32` with `+simd128`), and `false` on scalar `wasm32`
/// (`-simd128`) so non-SIMD WebAssembly builds emit only the compact,
/// bit-identical scalar path.
pub const HAS_HW_SIMD: bool = !cfg!(all(target_arch = "wasm32", not(target_feature = "simd128")));

/// 1D boundary-extension policy along a single grid axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeMode {
    /// Zero-flux / replicate edge (`-1 -> 0`, `n -> n - 1`).
    Clamp,
    /// Periodic wrap-around (`-1 -> n - 1`, `n -> 0`).
    Periodic,
}

/// 2D halo policy for a row-major `width × height` grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Halo {
    /// Boundary extension along columns (`x`).
    pub x: EdgeMode,
    /// Boundary extension along rows (`y`).
    pub y: EdgeMode,
}

impl Halo {
    /// Zero-flux clamped boundaries on both axes.
    pub const CLAMP: Self = Self {
        x: EdgeMode::Clamp,
        y: EdgeMode::Clamp,
    };

    /// Doubly periodic wrap-around boundaries on both axes.
    pub const PERIODIC: Self = Self {
        x: EdgeMode::Periodic,
        y: EdgeMode::Periodic,
    };

    /// Constructs a halo policy with independent horizontal and vertical modes.
    #[inline]
    pub const fn new(x: EdgeMode, y: EdgeMode) -> Self {
        Self { x, y }
    }
}

#[inline(always)]
pub(crate) fn row_neighbors(y: usize, height: usize, mode: EdgeMode) -> (usize, usize) {
    let y_up = if y > 0 {
        y - 1
    } else {
        match mode {
            EdgeMode::Clamp => 0,
            EdgeMode::Periodic => height - 1,
        }
    };
    let y_dn = if y + 1 < height {
        y + 1
    } else {
        match mode {
            EdgeMode::Clamp => height - 1,
            EdgeMode::Periodic => 0,
        }
    };
    (y_up, y_dn)
}

#[inline(always)]
pub(crate) fn edge_left(row: &[f64], width: usize, mode: EdgeMode) -> f64 {
    match mode {
        EdgeMode::Clamp => row[0],
        EdgeMode::Periodic => row[width - 1],
    }
}

#[inline(always)]
pub(crate) fn edge_right(row: &[f64], width: usize, mode: EdgeMode) -> f64 {
    match mode {
        EdgeMode::Clamp => row[width - 1],
        EdgeMode::Periodic => row[0],
    }
}

#[inline(always)]
pub(crate) fn checked_grid_len(width: usize, height: usize) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    width.checked_mul(height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `Halo::new` and the `CLAMP`/`PERIODIC` presets construct the
    /// requested axis edge policies and that halo index helpers wrap or clamp
    /// at row/column boundaries.
    #[test]
    fn halo_modes_and_edge_helpers_match_policy() {
        let mixed = Halo::new(EdgeMode::Periodic, EdgeMode::Clamp);
        assert_eq!(mixed.x, EdgeMode::Periodic);
        assert_eq!(mixed.y, EdgeMode::Clamp);
        assert_eq!(Halo::CLAMP, Halo::new(EdgeMode::Clamp, EdgeMode::Clamp));
        assert_eq!(
            Halo::PERIODIC,
            Halo::new(EdgeMode::Periodic, EdgeMode::Periodic)
        );

        assert_eq!(row_neighbors(0, 4, EdgeMode::Clamp), (0, 1));
        assert_eq!(row_neighbors(3, 4, EdgeMode::Clamp), (2, 3));
        assert_eq!(row_neighbors(0, 4, EdgeMode::Periodic), (3, 1));
        assert_eq!(row_neighbors(3, 4, EdgeMode::Periodic), (2, 0));
        assert_eq!(row_neighbors(0, 1, EdgeMode::Periodic), (0, 0));

        let row = [10.0, 20.0, 30.0];
        assert_eq!(edge_left(&row, 3, EdgeMode::Clamp), 10.0);
        assert_eq!(edge_left(&row, 3, EdgeMode::Periodic), 30.0);
        assert_eq!(edge_right(&row, 3, EdgeMode::Clamp), 30.0);
        assert_eq!(edge_right(&row, 3, EdgeMode::Periodic), 10.0);

        assert_eq!(checked_grid_len(0, 4), None);
        assert_eq!(checked_grid_len(4, 0), None);
        assert_eq!(checked_grid_len(usize::MAX, 2), None);
        assert_eq!(checked_grid_len(4, 5), Some(20));
    }
}
