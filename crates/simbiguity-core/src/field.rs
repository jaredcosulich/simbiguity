//! Shared 2D field-sampling contracts for combining engines without
//! engine-to-engine dependencies.
//!
//! Every horizontal grid in simbiguity follows the same world-coordinate
//! layout (see `CONVENTIONS.md`): `+X` points East, `+Z` points South, and
//! cell `(col, row)` lives at row-major index `row * width + col` with its
//! sample value at the **cell centre** `((col + 0.5) · cell_size_m,
//! (row + 0.5) · cell_size_m)`.
//!
//! ## Worked 3×2 grid (`cell_size_m = 10.0`)
//!
//! | `row` | `col` | `index = row * 3 + col` | Cell centre `(x_m, z_m)` |
//! |---:|---:|---:|---|
//! | 0 | 0 | 0 | `(5.0, 5.0)` |
//! | 0 | 1 | 1 | `(15.0, 5.0)` |
//! | 0 | 2 | 2 | `(25.0, 5.0)` |
//! | 1 | 0 | 3 | `(5.0, 15.0)` |
//! | 1 | 1 | 4 | `(15.0, 15.0)` |
//! | 1 | 2 | 5 | `(25.0, 15.0)` |
//!
//! [`GridField2`] and [`VectorGrid2`] interpolate bilinearly between adjacent
//! cell centres and clamp any coordinate outside `[0.5 · dx, (n - 0.5) · dx]`
//! to the nearest edge cell centre. [`rasterize`] and [`rasterize_vector`]
//! sample any field back onto cell centres to feed slice-based engine setters.

use alloc::vec::Vec;
use core::fmt;

use simbiguity_math::Vec2;

mod grid;
#[cfg(test)]
mod tests;

pub use grid::{GridField2, VectorGrid2};

/// Errors returned when constructing a borrowed grid field adapter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldError {
    /// Either `width` or `height` was zero, or `width * height` overflowed `usize`.
    InvalidDimensions {
        /// Requested grid width in cells.
        width: usize,
        /// Requested grid height in cells.
        height: usize,
    },
    /// `cell_size_m` was not finite or not strictly positive.
    InvalidCellSize {
        /// The rejected cell size in metres.
        value: f64,
    },
    /// A backing value slice did not have length `width * height`.
    LengthMismatch {
        /// Required slice length `width * height`.
        expected: usize,
        /// Provided slice length.
        actual: usize,
    },
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldError::InvalidDimensions { width, height } => {
                write!(
                    f,
                    "field grid dimensions must be at least 1x1 without overflow (got {width}x{height})"
                )
            }
            FieldError::InvalidCellSize { value } => {
                write!(
                    f,
                    "field cell_size_m must be finite and positive (got {value})"
                )
            }
            FieldError::LengthMismatch { expected, actual } => {
                write!(
                    f,
                    "field slice length mismatch: expected {expected}, got {actual}"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for FieldError {}

/// A deterministic 2D scalar quantity sampled at horizontal world metres `(x_m, z_m)`.
///
/// Coordinates use simbiguity's Y-up frame (`+X` East, `+Z` South). Engines
/// accept `&impl ScalarField2` with static dispatch so coupling requires no
/// allocation and no crate dependency between engines.
pub trait ScalarField2 {
    /// Evaluates the scalar field at horizontal world position `(x_m, z_m)` in metres.
    fn sample(&self, x_m: f64, z_m: f64) -> f64;
}

/// A deterministic 2D horizontal vector quantity `(x, z)` sampled at world metres `(x_m, z_m)`.
///
/// Returned [`Vec2`] components follow simbiguity's horizontal axes: `v.x` is
/// East (`+X`) and `v.y` is South (`+Z`).
pub trait VectorField2 {
    /// Evaluates the horizontal vector `(vx, vz)` at world position `(x_m, z_m)` in metres.
    fn sample(&self, x_m: f64, z_m: f64) -> Vec2;
}

/// A uniform scalar field returning the same value everywhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstantField2(pub f64);

impl ScalarField2 for ConstantField2 {
    #[inline]
    fn sample(&self, _x_m: f64, _z_m: f64) -> f64 {
        self.0
    }
}

/// A uniform horizontal vector field returning the same [`Vec2`] everywhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstantVector2(pub Vec2);

impl VectorField2 for ConstantVector2 {
    #[inline]
    fn sample(&self, _x_m: f64, _z_m: f64) -> Vec2 {
        self.0
    }
}

/// Wrapper turning a scalar closure `Fn(f64, f64) -> f64` into a [`ScalarField2`].
///
/// Constructed via [`from_fn`]. Using a named wrapper instead of a blanket
/// impl keeps scalar and vector closure fields unambiguous.
#[derive(Debug, Clone, Copy)]
pub struct FnField<F>(F);

/// Wraps a closure `f(x_m, z_m) -> f64` as a [`ScalarField2`].
#[inline]
pub fn from_fn<F>(f: F) -> FnField<F>
where
    F: Fn(f64, f64) -> f64,
{
    FnField(f)
}

impl<F> ScalarField2 for FnField<F>
where
    F: Fn(f64, f64) -> f64,
{
    #[inline]
    fn sample(&self, x_m: f64, z_m: f64) -> f64 {
        (self.0)(x_m, z_m)
    }
}

/// Wrapper turning a vector closure `Fn(f64, f64) -> Vec2` into a [`VectorField2`].
///
/// Constructed via [`from_vec_fn`].
#[derive(Debug, Clone, Copy)]
pub struct FnVectorField<F>(F);

/// Wraps a closure `f(x_m, z_m) -> Vec2` as a [`VectorField2`].
#[inline]
pub fn from_vec_fn<F>(f: F) -> FnVectorField<F>
where
    F: Fn(f64, f64) -> Vec2,
{
    FnVectorField(f)
}

impl<F> VectorField2 for FnVectorField<F>
where
    F: Fn(f64, f64) -> Vec2,
{
    #[inline]
    fn sample(&self, x_m: f64, z_m: f64) -> Vec2 {
        (self.0)(x_m, z_m)
    }
}

/// Computes the world coordinates `(x_m, z_m)` of the centre of cell `(col, row)`.
#[inline]
pub(crate) fn cell_centre_pos(col: usize, row: usize, cell_size_m: f64) -> Vec2 {
    Vec2::new(
        (col as f64 + 0.5) * cell_size_m,
        (row as f64 + 0.5) * cell_size_m,
    )
}

/// Samples a [`ScalarField2`] at every cell centre of a `width × height` grid
/// with spacing `cell_size_m` (metres), returning a row-major `Vec<f64>`.
pub fn rasterize(
    field: &impl ScalarField2,
    width: usize,
    height: usize,
    cell_size_m: f64,
) -> Vec<f64> {
    let mut out = Vec::with_capacity(width.saturating_mul(height));
    for row in 0..height {
        for col in 0..width {
            let p = cell_centre_pos(col, row, cell_size_m);
            out.push(field.sample(p.x, p.y));
        }
    }
    out
}

/// Samples a [`VectorField2`] at every cell centre of a `width × height` grid
/// with spacing `cell_size_m` (metres), returning row-major `(x_values, z_values)`.
pub fn rasterize_vector(
    field: &impl VectorField2,
    width: usize,
    height: usize,
    cell_size_m: f64,
) -> (Vec<f64>, Vec<f64>) {
    let n = width.saturating_mul(height);
    let mut xs = Vec::with_capacity(n);
    let mut zs = Vec::with_capacity(n);
    for row in 0..height {
        for col in 0..width {
            let p = cell_centre_pos(col, row, cell_size_m);
            let v = field.sample(p.x, p.y);
            xs.push(v.x);
            zs.push(v.y);
        }
    }
    (xs, zs)
}
