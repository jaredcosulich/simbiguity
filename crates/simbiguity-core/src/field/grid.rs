//! Borrowed row-major, cell-centred 2D grid field adapters with clamped
//! bilinear interpolation.

use simbiguity_math::Vec2;

use super::{cell_centre_pos, FieldError, ScalarField2, VectorField2};

/// A borrowed row-major, cell-centred 2D scalar grid with clamped bilinear interpolation.
///
/// Value `values[row * width + col]` sits at world coordinates
/// `((col + 0.5) * cell_size_m, (row + 0.5) * cell_size_m)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridField2<'a> {
    width: usize,
    height: usize,
    cell_size_m: f64,
    values: &'a [f64],
}

impl<'a> GridField2<'a> {
    /// Wraps a row-major `width × height` slice with cell spacing `cell_size_m` (metres).
    pub fn new(
        width: usize,
        height: usize,
        cell_size_m: f64,
        values: &'a [f64],
    ) -> Result<Self, FieldError> {
        let expected = validate_grid_dims(width, height, cell_size_m)?;
        check_slice_len(values, expected)?;
        Ok(Self {
            width,
            height,
            cell_size_m,
            values,
        })
    }

    /// Number of grid columns along `+X`.
    #[inline]
    pub const fn width(&self) -> usize {
        self.width
    }

    /// Number of grid rows along `+Z`.
    #[inline]
    pub const fn height(&self) -> usize {
        self.height
    }

    /// Horizontal cell spacing in metres.
    #[inline]
    pub const fn cell_size_m(&self) -> f64 {
        self.cell_size_m
    }

    /// Backing row-major scalar slice (`row * width + col`).
    #[inline]
    pub const fn values(&self) -> &'a [f64] {
        self.values
    }

    /// World coordinates `(x_m, z_m)` of the centre of cell `(col, row)`.
    #[inline]
    pub fn cell_centre(&self, col: usize, row: usize) -> Vec2 {
        cell_centre_pos(col, row, self.cell_size_m)
    }
}

impl ScalarField2 for GridField2<'_> {
    #[inline]
    fn sample(&self, x_m: f64, z_m: f64) -> f64 {
        sample_bilinear_slice(
            self.values,
            self.width,
            self.height,
            self.cell_size_m,
            x_m,
            z_m,
        )
    }
}

/// A borrowed row-major, cell-centred 2D vector grid over separate `(x, z)` component slices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VectorGrid2<'a> {
    width: usize,
    height: usize,
    cell_size_m: f64,
    x_values: &'a [f64],
    z_values: &'a [f64],
}

impl<'a> VectorGrid2<'a> {
    /// Wraps two row-major `width × height` component slices `(x_values, z_values)`
    /// with cell spacing `cell_size_m` (metres).
    pub fn new(
        width: usize,
        height: usize,
        cell_size_m: f64,
        x_values: &'a [f64],
        z_values: &'a [f64],
    ) -> Result<Self, FieldError> {
        let expected = validate_grid_dims(width, height, cell_size_m)?;
        check_slice_len(x_values, expected)?;
        check_slice_len(z_values, expected)?;
        Ok(Self {
            width,
            height,
            cell_size_m,
            x_values,
            z_values,
        })
    }

    /// Number of grid columns along `+X`.
    #[inline]
    pub const fn width(&self) -> usize {
        self.width
    }

    /// Number of grid rows along `+Z`.
    #[inline]
    pub const fn height(&self) -> usize {
        self.height
    }

    /// Horizontal cell spacing in metres.
    #[inline]
    pub const fn cell_size_m(&self) -> f64 {
        self.cell_size_m
    }

    /// Backing row-major `+X` (East) component slice.
    #[inline]
    pub const fn x_values(&self) -> &'a [f64] {
        self.x_values
    }

    /// Backing row-major `+Z` (South) component slice.
    #[inline]
    pub const fn z_values(&self) -> &'a [f64] {
        self.z_values
    }

    /// World coordinates `(x_m, z_m)` of the centre of cell `(col, row)`.
    #[inline]
    pub fn cell_centre(&self, col: usize, row: usize) -> Vec2 {
        cell_centre_pos(col, row, self.cell_size_m)
    }
}

impl VectorField2 for VectorGrid2<'_> {
    #[inline]
    fn sample(&self, x_m: f64, z_m: f64) -> Vec2 {
        let vx = sample_bilinear_slice(
            self.x_values,
            self.width,
            self.height,
            self.cell_size_m,
            x_m,
            z_m,
        );
        let vz = sample_bilinear_slice(
            self.z_values,
            self.width,
            self.height,
            self.cell_size_m,
            x_m,
            z_m,
        );
        Vec2::new(vx, vz)
    }
}

#[inline]
fn validate_grid_dims(width: usize, height: usize, cell_size_m: f64) -> Result<usize, FieldError> {
    if width < 1 || height < 1 {
        return Err(FieldError::InvalidDimensions { width, height });
    }
    if !cell_size_m.is_finite() || cell_size_m <= 0.0 {
        return Err(FieldError::InvalidCellSize { value: cell_size_m });
    }
    width
        .checked_mul(height)
        .ok_or(FieldError::InvalidDimensions { width, height })
}

#[inline]
fn check_slice_len(values: &[f64], expected: usize) -> Result<(), FieldError> {
    if values.len() != expected {
        return Err(FieldError::LengthMismatch {
            expected,
            actual: values.len(),
        });
    }
    Ok(())
}

/// Bilinear lookup matching the shared cell-centred convention bit-for-bit.
#[inline]
fn sample_bilinear_slice(
    values: &[f64],
    width: usize,
    height: usize,
    cell_size_m: f64,
    x_m: f64,
    z_m: f64,
) -> f64 {
    let fx = (x_m / cell_size_m - 0.5).clamp(0.0, (width - 1) as f64);
    let fz = (z_m / cell_size_m - 0.5).clamp(0.0, (height - 1) as f64);
    let ix0 = (fx as usize).min(width - 1);
    let iz0 = (fz as usize).min(height - 1);
    let ix1 = (ix0 + 1).min(width - 1);
    let iz1 = (iz0 + 1).min(height - 1);
    let tx = fx - ix0 as f64;
    let tz = fz - iz0 as f64;
    let v00 = values[iz0 * width + ix0];
    let v10 = values[iz0 * width + ix1];
    let v01 = values[iz1 * width + ix0];
    let v11 = values[iz1 * width + ix1];
    let v0 = v00 + (v10 - v00) * tx;
    let v1 = v01 + (v11 - v01) * tx;
    v0 + (v1 - v0) * tz
}
