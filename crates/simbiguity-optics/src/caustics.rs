//! Pool-floor caustics: sunlight refracted through a wavy water surface.
//!
//! Each wave crest acts as a small curved lens that bends sunlight inward via
//! Snell's law (`n₁ sin θ₁ = n₂ sin θ₂`), focusing energy into bright filaments
//! on the floor while troughs spread light thin. Because the refractive index
//! of water is `n ≈ 1.333`, a small spherical bump of radius `R` focuses
//! parallel overhead sunlight at a focal depth of
//!
//! ```text
//! f = n · R / (n − 1)
//! ```
//!
//! (`f ≈ 1.00 m` for `R = 0.25 m`).
//!
//! ## Method
//!
//! [`caustic_irradiance`] refracts each vertex of the surface height grid onto
//! the horizontal floor at `y = −depth` (y-up coordinates, matching
//! `simbiguity-math` and `simbiguity-sky`), computes Fresnel transmission loss
//! at every surface quad, and scatters each quad's transmitted power into the
//! floor grid with adaptive bilinear subdivision. Because every quad's weights
//! sum to unity and rays wrap seamlessly at the tile boundary, total floor
//! power equals total transmitted power to machine precision.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, simd::F64x2, Vec3};

use crate::error::{positive, OpticsError};

/// Refractive index of fresh water at 20 °C for visible light.
pub const WATER_REFRACTIVE_INDEX: f64 = 1.333;

pub use crate::spectral::{
    caustic_irradiance_grid_rgb, caustic_irradiance_rgb, water_dispersion_indices,
    SpectralCausticMap, WATER_DISPERSION_RGB,
};

/// Irradiance map on a horizontal floor lit by sunlight refracted through a
/// water surface.
#[derive(Debug, Clone, PartialEq)]
pub struct CausticMap {
    /// Columns along +x.
    pub width: usize,
    /// Rows along +z.
    pub height: usize,
    /// Horizontal grid spacing in metres.
    pub cell_size: f64,
    /// Floor irradiance per cell (row-major, `j * width + i`), relative to
    /// unit incident beam irradiance (`I₀ = 1`) above the water.
    pub irradiance: Vec<f64>,
    /// Floor irradiance a completely flat surface would produce under the same
    /// sun direction and refractive index (`sun_dir.y * T(sun_dir.y)`).
    pub flat_irradiance: f64,
    /// Total sunlight power intercepted by the surface grid (`I₀ = 1`), in
    /// watts per unit beam irradiance (m²).
    pub incident_power: f64,
    /// Total sunlight power transmitted across the air–water surface after
    /// Fresnel reflection loss, in watts per unit beam irradiance (m²).
    pub transmitted_power: f64,
}

impl CausticMap {
    /// Floor irradiance at grid cell `(i, j)`, or `0.0` if out of bounds.
    pub fn irradiance_at(&self, i: usize, j: usize) -> f64 {
        if i >= self.width || j >= self.height {
            return 0.0;
        }
        self.irradiance[j * self.width + i]
    }

    /// Irradiance ratio at `(i, j)` relative to a flat still surface: `1.0`
    /// everywhere when the water is still, `> 1.0` on bright caustic bands,
    /// and `< 1.0` in dark troughs.
    pub fn ratio(&self, i: usize, j: usize) -> f64 {
        if self.flat_irradiance <= 0.0 {
            return 0.0;
        }
        self.irradiance_at(i, j) / self.flat_irradiance
    }

    /// Mean irradiance ratio across the floor (`1.0` for a flat surface).
    pub fn mean_ratio(&self) -> f64 {
        if self.irradiance.is_empty() || self.flat_irradiance <= 0.0 {
            return 0.0;
        }
        let sum: f64 = self.irradiance.iter().copied().sum();
        (sum / self.irradiance.len() as f64) / self.flat_irradiance
    }

    /// Maximum irradiance ratio anywhere on the floor.
    pub fn peak_ratio(&self) -> f64 {
        if self.flat_irradiance <= 0.0 {
            return 0.0;
        }
        let peak = self.irradiance.iter().copied().fold(0.0_f64, f64::max);
        peak / self.flat_irradiance
    }

    /// Total light power landing on the floor (`Σ irradiance · cell_size²`).
    /// By energy conservation this equals [`Self::transmitted_power`].
    pub fn total_floor_power(&self) -> f64 {
        let sum: f64 = self.irradiance.iter().copied().sum();
        sum * self.cell_size * self.cell_size
    }
}

/// Unpolarised Fresnel transmittance `T = 1 − R` across a smooth dielectric
/// boundary from medium `n1` into medium `n2` at incidence angle cosine
/// `cos_i = cos θᵢ`.
///
/// Returns `0.0` at grazing or negative incidence (`cos_i ≤ 0`), under total
/// internal reflection, or if any input is non-positive / non-finite.
pub fn fresnel_transmittance(cos_i: f64, n1: f64, n2: f64) -> f64 {
    if !cos_i.is_finite() || !n1.is_finite() || !n2.is_finite() {
        return 0.0;
    }
    if cos_i <= 0.0 || n1 <= 0.0 || n2 <= 0.0 {
        return 0.0;
    }
    let cos_i = float::clamp_f64(cos_i, 0.0, 1.0);
    fresnel_transmittance_unchecked(cos_i, n1, n2)
}

#[inline]
fn fresnel_transmittance_unchecked(cos_i: f64, n1: f64, n2: f64) -> f64 {
    let eta = n1 / n2;
    let sin_t2 = eta * eta * (1.0 - cos_i * cos_i).max(0.0);
    if sin_t2 >= 1.0 {
        return 0.0;
    }
    let cos_t = float::sqrt((1.0 - sin_t2).max(0.0));
    let rs_den = n1 * cos_i + n2 * cos_t;
    let rp_den = n2 * cos_i + n1 * cos_t;
    if rs_den == 0.0 || rp_den == 0.0 {
        return 0.0;
    }
    let rs = (n1 * cos_i - n2 * cos_t) / rs_den;
    let rp = (n2 * cos_i - n1 * cos_t) / rp_den;
    let reflectance = 0.5 * (rs * rs + rp * rp);
    float::clamp_f64(1.0 - reflectance, 0.0, 1.0)
}

/// Paraxial focal depth below a convex spherical air–water bump of radius of
/// curvature `radius` metres and refractive index `n_water`:
/// `f = n_water · radius / (n_water − 1)`.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if `radius ≤ 0`, `n_water ≤ 1`, or either
/// is non-finite.
pub fn water_lens_focal_depth(radius: f64, n_water: f64) -> Result<f64, OpticsError> {
    let r = positive(radius, "lens radius")?;
    if !n_water.is_finite() || n_water <= 1.0 {
        return Err(OpticsError::InvalidParameter("water refractive index"));
    }
    Ok(n_water * r / (n_water - 1.0))
}

/// Builds a smooth single-bump spherical-cap water lens height field on a
/// `width × height` grid (`cell_size` metres per cell) with radius of curvature
/// `radius` metres and half-width `aperture` metres (`aperture < radius`).
///
/// Outside the circular aperture the surface is flat (`0.0`); inside it rises
/// as a spherical cap `√(R² − r²) − √(R² − a²)`.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if grid dimensions are `< 2` or geometric
/// parameters are invalid.
pub fn water_lens_heights(
    width: usize,
    height: usize,
    cell_size: f64,
    radius: f64,
    aperture: f64,
) -> Result<Vec<f64>, OpticsError> {
    if width < 2 || height < 2 {
        return Err(OpticsError::InvalidParameter("grid dimensions"));
    }
    let cell = positive(cell_size, "cell size")?;
    let r = positive(radius, "lens radius")?;
    let a = positive(aperture, "lens aperture")?;
    if a >= r {
        return Err(OpticsError::InvalidParameter("lens aperture"));
    }
    let count = width
        .checked_mul(height)
        .ok_or(OpticsError::InvalidParameter("grid dimensions"))?;
    let mut out = vec![0.0; count];
    let cx = 0.5 * (width as f64 - 1.0) * cell;
    let cz = 0.5 * (height as f64 - 1.0) * cell;
    let r2 = r * r;
    let a2 = a * a;
    let base = float::sqrt(r2 - a2);
    for j in 0..height {
        let dz = j as f64 * cell - cz;
        let row = j * width;
        for i in 0..width {
            let dx = i as f64 * cell - cx;
            let d2 = dx * dx + dz * dz;
            if d2 < a2 {
                out[row + i] = float::sqrt(r2 - d2) - base;
            }
        }
    }
    Ok(out)
}

/// Computes the pool-floor caustic irradiance map for a **square** `N × N`
/// water height field (`heights.len() == N * N`, `N >= 2`).
///
/// `sun_dir` points **toward** the sun in simbiguity's y-up convention
/// (the same convention as `simbiguity_sky::SolarPosition::toward`, so
/// `sun_dir.y > 0` for a sun above the horizon). `depth` is the floor depth
/// below `y = 0` in metres; `n_water` is the water's refractive index
/// (typically [`WATER_REFRACTIVE_INDEX`] = `1.333`).
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if `heights` is not a square grid of at
/// least `2 × 2` finite values, `cell_size ≤ 0`, `depth ≤ 0`, `n_water < 1`,
/// or `sun_dir` is zero or at/below the horizon.
pub fn caustic_irradiance(
    heights: &[f64],
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_water: f64,
) -> Result<CausticMap, OpticsError> {
    let n = float::round(float::sqrt(heights.len() as f64)) as usize;
    if n < 2 || n.checked_mul(n) != Some(heights.len()) {
        return Err(OpticsError::InvalidParameter("square height grid"));
    }
    caustic_irradiance_grid(heights, n, n, cell_size, sun_dir, depth, n_water)
}

/// Computes the pool-floor caustic irradiance map for a rectangular
/// `width × height` water height field (row-major, `j * width + i`).
///
/// See [`caustic_irradiance`] for conventions and units.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] for invalid dimensions, non-finite
/// heights, non-positive spacing/depth, `n_water < 1`, or invalid sun
/// direction.
pub fn caustic_irradiance_grid(
    heights: &[f64],
    width: usize,
    height: usize,
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_water: f64,
) -> Result<CausticMap, OpticsError> {
    if width < 2 || height < 2 || width.checked_mul(height) != Some(heights.len()) {
        return Err(OpticsError::InvalidParameter("grid dimensions"));
    }
    let cell = positive(cell_size, "cell size")?;
    let depth = positive(depth, "depth")?;
    if !n_water.is_finite() || n_water < 1.0 {
        return Err(OpticsError::InvalidParameter("water refractive index"));
    }
    let sun = sun_dir
        .normalize()
        .ok_or(OpticsError::InvalidParameter("sun direction"))?;
    if !sun.is_finite() || sun.y <= 0.0 {
        return Err(OpticsError::InvalidParameter("sun direction"));
    }

    let mut scratch = vec![0.0_f64; width * 8];
    caustic_channel_with_scratch(
        heights,
        width,
        height,
        cell,
        sun,
        depth,
        n_water,
        &mut scratch,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn caustic_channel_with_scratch(
    heights: &[f64],
    width: usize,
    height: usize,
    cell: f64,
    sun: Vec3,
    depth: f64,
    n_water: f64,
    scratch: &mut [f64],
) -> Result<CausticMap, OpticsError> {
    let count = heights.len();
    let inv_cell = 1.0 / cell;
    let half_inv_cell = 0.5 * inv_cell;
    let eta = 1.0 / n_water;
    let eta2 = eta * eta;

    let mut irradiance = vec![0.0_f64; count];
    let (row0_dx, rest) = scratch.split_at_mut(width);
    let (row0_dz, rest) = rest.split_at_mut(width);
    let (mut cur_dx, rest) = rest.split_at_mut(width);
    let (mut cur_dz, rest) = rest.split_at_mut(width);
    let (mut cur_e, rest) = rest.split_at_mut(width);
    let (mut next_dx, rest) = rest.split_at_mut(width);
    let (mut next_dz, mut next_e) = rest.split_at_mut(width);

    let mut incident_sum = 0.0_f64;
    let mut transmitted_sum = 0.0_f64;

    let ctx = RowRefractCtx {
        width,
        height,
        inv_cell,
        half_inv_cell,
        sun,
        depth,
        n_water,
        eta,
        eta2,
    };

    // Compute row 0 into cur_* and keep a copy of its displacements for the
    // periodic wrap on the final row.
    let (inc0, tr0) = refract_row(heights, 0, &ctx, cur_dx, cur_dz, cur_e)?;
    incident_sum += inc0;
    transmitted_sum += tr0;
    row0_dx.copy_from_slice(cur_dx);
    row0_dz.copy_from_slice(cur_dz);

    let pow2_wrap = width.is_power_of_two() && height.is_power_of_two();
    let w_mask = width.wrapping_sub(1);
    let h_mask = height.wrapping_sub(1);
    let w_isize = width as isize;
    let h_isize = height as isize;

    for j in 0..height {
        let (nd_x, nd_z): (&[f64], &[f64]) = if j + 1 < height {
            let (inc, tr) = refract_row(heights, j + 1, &ctx, next_dx, next_dz, next_e)?;
            incident_sum += inc;
            transmitted_sum += tr;
            (&*next_dx, &*next_dz)
        } else {
            (&*row0_dx, &*row0_dz)
        };

        if pow2_wrap {
            splat_row_pow2(
                &mut irradiance,
                width,
                w_mask,
                h_mask,
                j as f64,
                cur_dx,
                cur_dz,
                cur_e,
                nd_x,
                nd_z,
            );
        } else {
            splat_row_general(
                &mut irradiance,
                width,
                w_isize,
                h_isize,
                j as f64,
                cur_dx,
                cur_dz,
                cur_e,
                nd_x,
                nd_z,
            );
        }

        if j + 1 < height {
            core::mem::swap(&mut cur_dx, &mut next_dx);
            core::mem::swap(&mut cur_dz, &mut next_dz);
            core::mem::swap(&mut cur_e, &mut next_e);
        }
    }

    let flat_t = fresnel_transmittance_unchecked(sun.y.min(1.0), 1.0, n_water);
    let flat_irradiance = sun.y * flat_t;
    let cell_area = cell * cell;

    Ok(CausticMap {
        width,
        height,
        cell_size: cell,
        irradiance,
        flat_irradiance,
        incident_power: incident_sum * cell_area,
        transmitted_power: transmitted_sum * cell_area,
    })
}

#[allow(clippy::too_many_arguments)]
fn splat_row_pow2(
    irradiance: &mut [f64],
    width: usize,
    w_mask: usize,
    h_mask: usize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    let shift = width.trailing_zeros();
    let total_len = (h_mask + 1) << shift;
    if total_len == 0
        || !total_len.is_power_of_two()
        || irradiance.len() < total_len
        || cur_dx.len() < width
        || cur_dz.len() < width
        || cur_e.len() < width
        || nd_x.len() < width
        || nd_z.len() < width
    {
        return;
    }
    let buf = &mut irradiance[..total_len];
    let cur_dx = &cur_dx[..width];
    let cur_dz = &cur_dz[..width];
    let cur_e = &cur_e[..width];
    let nd_x = &nd_x[..width];
    let nd_z = &nd_z[..width];
    let total_mask = total_len - 1;
    let last = width - 1;

    let v_zero = F64x2::splat(0.0);
    let v_half = F64x2::splat(0.5);
    let v_quarter = F64x2::splat(0.25);
    let v_fj = F64x2::splat(fj);
    let mut carry_active = false;
    let mut carry_ix: usize = 0;
    let mut carry_iz: usize = 0;
    let mut carry_r0: f64 = 0.0;
    let mut carry_r1: f64 = 0.0;

    let mut i = 0;
    while i + 1 < last {
        let e_v = F64x2::new(cur_e[i], cur_e[i + 1]);
        let dx00 = F64x2::new(cur_dx[i], cur_dx[i + 1]);
        let dx10 = F64x2::new(cur_dx[i + 1], cur_dx[i + 2]);
        let dx01 = F64x2::new(nd_x[i], nd_x[i + 1]);
        let dx11 = F64x2::new(nd_x[i + 1], nd_x[i + 2]);
        let dz00 = F64x2::new(cur_dz[i], cur_dz[i + 1]);
        let dz10 = F64x2::new(cur_dz[i + 1], cur_dz[i + 2]);
        let dz01 = F64x2::new(nd_z[i], nd_z[i + 1]);
        let dz11 = F64x2::new(nd_z[i + 1], nd_z[i + 2]);

        let bx = (dx10 - dx00).abs() + (dx01 - dx00).abs() + (dx11 - dx10).abs();
        let bz = (dz10 - dz00).abs() + (dz01 - dz00).abs() + (dz11 - dz10).abs();

        if (e_v.gt(v_zero) & bx.le(v_half) & bz.le(v_half)).all() {
            let fi_v = F64x2::new(i as f64, (i + 1) as f64);
            let cx = fi_v + v_quarter * (dx00 + dx10 + dx01 + dx11);
            let cz = v_fj + v_quarter * (dz00 + dz10 + dz01 + dz11);

            let cxa = cx.to_array();
            let cza = cz.to_array();
            let (ix0_0, iz0_0, ix0_1, iz0_1, u, v) = if (cx.ge(v_zero) & cz.ge(v_zero)).all() {
                let fx0 = cxa[0] as usize;
                let fx1 = cxa[1] as usize;
                let fz0 = cza[0] as usize;
                let fz1 = cza[1] as usize;
                (
                    fx0 & w_mask,
                    fz0 & h_mask,
                    fx1 & w_mask,
                    fz1 & h_mask,
                    cx - F64x2::new(fx0 as f64, fx1 as f64),
                    cz - F64x2::new(fz0 as f64, fz1 as f64),
                )
            } else {
                let fx0 = floor_isize(cxa[0]);
                let fx1 = floor_isize(cxa[1]);
                let fz0 = floor_isize(cza[0]);
                let fz1 = floor_isize(cza[1]);
                (
                    (fx0 as usize) & w_mask,
                    (fz0 as usize) & h_mask,
                    (fx1 as usize) & w_mask,
                    (fz1 as usize) & h_mask,
                    cx - F64x2::new(fx0 as f64, fx1 as f64),
                    cz - F64x2::new(fz0 as f64, fz1 as f64),
                )
            };

            let e_vv = e_v * v;
            let e_omv = e_v - e_vv;
            let w01_v = e_omv * u;
            let w11_v = e_vv * u;
            let w00 = (e_omv - w01_v).to_array();
            let w01 = w01_v.to_array();
            let w10 = (e_vv - w11_v).to_array();
            let w11 = w11_v.to_array();

            let ix1_0 = ix0_0.wrapping_add(1) & w_mask;
            let iz1_0 = iz0_0.wrapping_add(1) & h_mask;
            let r0_0 = iz0_0 << shift;
            let r1_0 = iz1_0 << shift;

            if iz0_1 == iz0_0 && ix0_1 == ix1_0 {
                let ix1_1 = ix0_1.wrapping_add(1) & w_mask;
                let (a0, a1) = if carry_active && carry_iz == iz0_0 && carry_ix == ix0_0 {
                    (carry_r0 + w00[0], carry_r1 + w10[0])
                } else {
                    if carry_active {
                        buf[((carry_iz << shift) | carry_ix) & total_mask] += carry_r0;
                        buf[(((carry_iz.wrapping_add(1) & h_mask) << shift) | carry_ix)
                            & total_mask] += carry_r1;
                    }
                    (w00[0], w10[0])
                };
                buf[(r0_0 | ix0_0) & total_mask] += a0;
                buf[(r1_0 | ix0_0) & total_mask] += a1;
                buf[(r0_0 | ix1_0) & total_mask] += w01[0] + w00[1];
                buf[(r1_0 | ix1_0) & total_mask] += w11[0] + w10[1];
                carry_active = true;
                carry_ix = ix1_1;
                carry_iz = iz0_0;
                carry_r0 = w01[1];
                carry_r1 = w11[1];
            } else {
                if carry_active {
                    buf[((carry_iz << shift) | carry_ix) & total_mask] += carry_r0;
                    buf[(((carry_iz.wrapping_add(1) & h_mask) << shift) | carry_ix)
                        & total_mask] += carry_r1;
                    carry_active = false;
                }
                for (ix0, iz0, a00, a01, a10, a11) in [
                    (ix0_0, iz0_0, w00[0], w01[0], w10[0], w11[0]),
                    (ix0_1, iz0_1, w00[1], w01[1], w10[1], w11[1]),
                ] {
                    let ix1 = ix0.wrapping_add(1) & w_mask;
                    let iz1 = iz0.wrapping_add(1) & h_mask;
                    let r0 = iz0 << shift;
                    let r1 = iz1 << shift;
                    buf[(r0 | ix0) & total_mask] += a00;
                    buf[(r0 | ix1) & total_mask] += a01;
                    buf[(r1 | ix0) & total_mask] += a10;
                    buf[(r1 | ix1) & total_mask] += a11;
                }
            }
        } else {
            if carry_active {
                let cr0 = carry_iz << shift;
                let cr1 = (carry_iz.wrapping_add(1) & h_mask) << shift;
                buf[(cr0 | carry_ix) & total_mask] += carry_r0;
                buf[(cr1 | carry_ix) & total_mask] += carry_r1;
                carry_active = false;
            }
            for k in i..i + 2 {
                splat_quad_pow2(
                    buf,
                    width,
                    shift,
                    w_mask,
                    h_mask,
                    total_mask,
                    k as f64,
                    fj,
                    cur_e[k],
                    cur_dx[k],
                    cur_dz[k],
                    cur_dx[k + 1],
                    cur_dz[k + 1],
                    nd_x[k],
                    nd_z[k],
                    nd_x[k + 1],
                    nd_z[k + 1],
                );
            }
        }
        i += 2;
    }
    if carry_active {
        let cr0 = carry_iz << shift;
        let cr1 = (carry_iz.wrapping_add(1) & h_mask) << shift;
        buf[(cr0 | carry_ix) & total_mask] += carry_r0;
        buf[(cr1 | carry_ix) & total_mask] += carry_r1;
    }
    if i < last {
        splat_quad_pow2(
            buf,
            width,
            shift,
            w_mask,
            h_mask,
            total_mask,
            i as f64,
            fj,
            cur_e[i],
            cur_dx[i],
            cur_dz[i],
            cur_dx[i + 1],
            cur_dz[i + 1],
            nd_x[i],
            nd_z[i],
            nd_x[i + 1],
            nd_z[i + 1],
        );
    }
    splat_quad_pow2(
        buf,
        width,
        shift,
        w_mask,
        h_mask,
        total_mask,
        last as f64,
        fj,
        cur_e[last],
        cur_dx[last],
        cur_dz[last],
        cur_dx[0],
        cur_dz[0],
        nd_x[last],
        nd_z[last],
        nd_x[0],
        nd_z[0],
    );
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline)]
#[allow(clippy::too_many_arguments)]
fn splat_quad_pow2(
    irradiance: &mut [f64],
    width: usize,
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    fi: f64,
    fj: f64,
    e_cell: f64,
    dx00: f64,
    dz00: f64,
    dx10: f64,
    dz10: f64,
    dx01: f64,
    dz01: f64,
    dx11: f64,
    dz11: f64,
) {
    if e_cell <= 0.0 {
        return;
    }
    let bx = (dx10 - dx00).abs() + (dx01 - dx00).abs() + (dx11 - dx10).abs();
    let bz = (dz10 - dz00).abs() + (dz01 - dz00).abs() + (dz11 - dz10).abs();
    if bx <= 0.5 && bz <= 0.5 {
        let cx = fi + 0.25 * (dx00 + dx10 + dx01 + dx11);
        let cz = fj + 0.25 * (dz00 + dz10 + dz01 + dz11);
        splat_bilinear_pow2(
            irradiance, shift, w_mask, h_mask, total_mask, cx, cz, e_cell,
        );
        return;
    }
    splat_quad_slow(
        irradiance,
        width,
        w_mask,
        h_mask,
        true,
        width as isize,
        (h_mask + 1) as isize,
        fi,
        fj,
        e_cell,
        dx00,
        dz00,
        dx10,
        dz10,
        dx01,
        dz01,
        dx11,
        dz11,
    );
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn splat_quad_slow(
    irradiance: &mut [f64],
    width: usize,
    w_mask: usize,
    h_mask: usize,
    pow2: bool,
    w_isize: isize,
    h_isize: isize,
    fi: f64,
    fj: f64,
    e_cell: f64,
    dx00: f64,
    dz00: f64,
    dx10: f64,
    dz10: f64,
    dx01: f64,
    dz01: f64,
    dx11: f64,
    dz11: f64,
) {
    let x00 = fi - 0.5 + dx00;
    let z00 = fj - 0.5 + dz00;
    let x10 = fi + 0.5 + dx10;
    let z10 = fj - 0.5 + dz10;
    let x01 = fi - 0.5 + dx01;
    let z01 = fj + 0.5 + dz01;
    let x11 = fi + 0.5 + dx11;
    let z11 = fj + 0.5 + dz11;

    let min_x = x00.min(x10).min(x01).min(x11);
    let max_x = x00.max(x10).max(x01).max(x11);
    let min_z = z00.min(z10).min(z01).min(z11);
    let max_z = z00.max(z10).max(z01).max(z11);
    let span_x = max_x - min_x;
    let span_z = max_z - min_z;

    if span_x <= 1.5 && span_z <= 1.5 {
        let cx = 0.25 * (x00 + x10 + x01 + x11);
        let cz = 0.25 * (z00 + z10 + z01 + z11);
        if pow2 {
            let shift = width.trailing_zeros();
            let total_mask = ((h_mask + 1) << shift) - 1;
            splat_bilinear_pow2(
                irradiance, shift, w_mask, h_mask, total_mask, cx, cz, e_cell,
            );
        } else {
            splat_bilinear(irradiance, width, w_isize, h_isize, cx, cz, e_cell);
        }
    } else {
        let kx = ((floor_isize(span_x) as usize) + 1).clamp(1, 4);
        let kz = ((floor_isize(span_z) as usize) + 1).clamp(1, 4);
        let sub_e = e_cell / (kx * kz) as f64;
        let inv_kx = 1.0 / kx as f64;
        let inv_kz = 1.0 / kz as f64;
        let shift = width.trailing_zeros();
        let total_mask = ((h_mask + 1) << shift).saturating_sub(1);
        for b in 0..kz {
            let v = (b as f64 + 0.5) * inv_kz;
            let omv = 1.0 - v;
            let lx = omv * x00 + v * x01;
            let rx = omv * x10 + v * x11;
            let lz = omv * z00 + v * z01;
            let rz = omv * z10 + v * z11;
            for a in 0..kx {
                let u = (a as f64 + 0.5) * inv_kx;
                let px = (1.0 - u) * lx + u * rx;
                let pz = (1.0 - u) * lz + u * rz;
                if pow2 {
                    splat_bilinear_pow2(
                        irradiance, shift, w_mask, h_mask, total_mask, px, pz, sub_e,
                    );
                } else {
                    splat_bilinear(irradiance, width, w_isize, h_isize, px, pz, sub_e);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn splat_row_general(
    irradiance: &mut [f64],
    width: usize,
    w_isize: isize,
    h_isize: isize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    for i in 0..width {
        let e_cell = cur_e[i];
        if e_cell <= 0.0 {
            continue;
        }
        let i1 = if i + 1 == width { 0 } else { i + 1 };
        splat_quad_slow(
            irradiance, width, 0, 0, false, w_isize, h_isize, i as f64, fj, e_cell, cur_dx[i],
            cur_dz[i], cur_dx[i1], cur_dz[i1], nd_x[i], nd_z[i], nd_x[i1], nd_z[i1],
        );
    }
}

struct RowRefractCtx {
    width: usize,
    height: usize,
    inv_cell: f64,
    half_inv_cell: f64,
    sun: Vec3,
    depth: f64,
    n_water: f64,
    eta: f64,
    eta2: f64,
}

struct RowRefractVecs {
    zero: F64x2,
    one: F64x2,
    half: F64x2,
    half_inv_cell: F64x2,
    inv_cell: F64x2,
    sun_x: F64x2,
    sun_y: F64x2,
    sun_z: F64x2,
    eta: F64x2,
    eta2: F64x2,
    one_minus_eta2: F64x2,
    n: F64x2,
    depth: F64x2,
    neg_eta_sx: F64x2,
    neg_eta_sy: F64x2,
    neg_eta_sz: F64x2,
    eps: F64x2,
    neg_eps: F64x2,
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn refract_pair_unnorm(
    h_prev: f64,
    h0: f64,
    h1: f64,
    h_next: f64,
    rp0: f64,
    rp1: f64,
    rn0: f64,
    rn1: f64,
    v: &RowRefractVecs,
) -> (F64x2, F64x2, F64x2, F64x2, F64x2, F64x2, bool) {
    let h_v = F64x2::new(h0, h1);
    let dhx = (F64x2::new(h1, h_next) - F64x2::new(h_prev, h0)) * v.half_inv_cell;
    let dhz = (F64x2::new(rn0, rn1) - F64x2::new(rp0, rp1)) * v.half_inv_cell;

    // Exact unnormalised-normal formulation: len = sqrt(1 + dhx^2 + dhz^2) cancels out of
    // Fresnel reflectance and out of refracted floor displacement (tx/(-ty)), reducing the
    // hot loop to 1 sqrtpd + 1 divpd per pair of vertices.
    let len2 = dhx * dhx + v.one + dhz * dhz;
    let proj = v.sun_y - dhx * v.sun_x - dhz * v.sun_z;
    let ct_l = (v.one_minus_eta2 * len2 + v.eta2 * (proj * proj)).sqrt();

    let n_ct = v.n * ct_l;
    let n_ci = v.n * proj;
    let rs_den = proj + n_ct;
    let rp_den = n_ci + ct_l;
    let den_prod = rs_den * rp_den;
    let rs_num = (proj - n_ct) * rp_den;
    let rp_num = (n_ci - ct_l) * rs_den;
    let r2_num = rs_num * rs_num + rp_num * rp_num;

    let c_num = v.eta * proj - ct_l;
    let tx_l2 = v.neg_eta_sx * len2 - c_num * dhx;
    let ty_l2 = v.neg_eta_sy * len2 + c_num;
    let tz_l2 = v.neg_eta_sz * len2 - c_num * dhz;
    let drop = v.depth + h_v;

    let neg_ty = (-ty_l2).max(v.eps);
    let inv_both = v.one / (den_prod * neg_ty);
    let inv_den = neg_ty * inv_both;
    let inv_neg_ty = den_prod * inv_both;

    let t_fres = v.one - (v.half * r2_num) * (inv_den * inv_den);
    let e_v = proj * t_fres;

    let s = (drop * v.inv_cell) * inv_neg_ty;
    let dx_v = tx_l2 * s;
    let dz_v = tz_l2 * s;

    let all_ok = (proj.gt(v.eps) & drop.gt(v.zero) & ty_l2.lt(v.neg_eps)).all();
    (dx_v, dz_v, e_v, proj, drop, ty_l2, all_ok)
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn store_pair_slow(
    i: usize,
    out_dx: &mut [f64],
    out_dz: &mut [f64],
    out_e: &mut [f64],
    dx_v: F64x2,
    dz_v: F64x2,
    e_v: F64x2,
    proj: F64x2,
    drop: F64x2,
    ty_l2: F64x2,
    inc_sum: &mut f64,
    tr_sum: &mut f64,
) {
    let pa = proj.to_array();
    let ea = e_v.to_array();
    let tya = ty_l2.to_array();
    let dropa = drop.to_array();
    let dxa = dx_v.to_array();
    let dza = dz_v.to_array();
    if pa[0] > 1e-12 {
        let ok0 = dropa[0] > 0.0 && tya[0] < -1e-12;
        out_dx[i] = if ok0 { dxa[0] } else { 0.0 };
        out_dz[i] = if ok0 { dza[0] } else { 0.0 };
        out_e[i] = ea[0];
        *inc_sum += pa[0];
        *tr_sum += ea[0];
    } else {
        out_dx[i] = 0.0;
        out_dz[i] = 0.0;
        out_e[i] = 0.0;
    }
    if pa[1] > 1e-12 {
        let ok1 = dropa[1] > 0.0 && tya[1] < -1e-12;
        out_dx[i + 1] = if ok1 { dxa[1] } else { 0.0 };
        out_dz[i + 1] = if ok1 { dza[1] } else { 0.0 };
        out_e[i + 1] = ea[1];
        *inc_sum += pa[1];
        *tr_sum += ea[1];
    } else {
        out_dx[i + 1] = 0.0;
        out_dz[i + 1] = 0.0;
        out_e[i + 1] = 0.0;
    }
}

#[inline]
fn refract_row(
    heights: &[f64],
    j: usize,
    ctx: &RowRefractCtx,
    out_dx: &mut [f64],
    out_dz: &mut [f64],
    out_e: &mut [f64],
) -> Result<(f64, f64), OpticsError> {
    let w = ctx.width;
    let j_prev = if j == 0 { ctx.height - 1 } else { j - 1 };
    let j_next = if j + 1 == ctx.height { 0 } else { j + 1 };
    let row = &heights[j * w..(j + 1) * w];
    let row_prev = &heights[j_prev * w..(j_prev + 1) * w];
    let row_next = &heights[j_next * w..(j_next + 1) * w];
    let out_dx = &mut out_dx[..w];
    let out_dz = &mut out_dz[..w];
    let out_e = &mut out_e[..w];

    let v = RowRefractVecs {
        zero: F64x2::splat(0.0),
        one: F64x2::splat(1.0),
        half: F64x2::splat(0.5),
        half_inv_cell: F64x2::splat(ctx.half_inv_cell),
        inv_cell: F64x2::splat(ctx.inv_cell),
        sun_x: F64x2::splat(ctx.sun.x),
        sun_y: F64x2::splat(ctx.sun.y),
        sun_z: F64x2::splat(ctx.sun.z),
        eta: F64x2::splat(ctx.eta),
        eta2: F64x2::splat(ctx.eta2),
        one_minus_eta2: F64x2::splat(1.0 - ctx.eta2),
        n: F64x2::splat(ctx.n_water),
        depth: F64x2::splat(ctx.depth),
        neg_eta_sx: F64x2::splat(-ctx.eta * ctx.sun.x),
        neg_eta_sy: F64x2::splat(-ctx.eta * ctx.sun.y),
        neg_eta_sz: F64x2::splat(-ctx.eta * ctx.sun.z),
        eps: F64x2::splat(1e-12),
        neg_eps: F64x2::splat(-1e-12),
    };

    let mut v_finite_acc = F64x2::splat(0.0);
    let mut v_inc_sum = F64x2::splat(0.0);
    let mut v_tr_sum = F64x2::splat(0.0);
    let mut inc_sum = 0.0_f64;
    let mut tr_sum = 0.0_f64;
    let mut row_finite_acc = 0.0_f64;

    let mut i = 0;
    #[cfg(not(target_arch = "wasm32"))]
    if w >= 8 {
        // Peel first pair (wraps i - 1 -> w - 1).
        let (dx_v, dz_v, e_v, proj, drop, ty_l2, all_ok) = refract_pair_unnorm(
            row[w - 1],
            row[0],
            row[1],
            row[2],
            row_prev[0],
            row_prev[1],
            row_next[0],
            row_next[1],
            &v,
        );
        v_finite_acc += F64x2::new(row[0], row[1]);
        if all_ok {
            let dxa = dx_v.to_array();
            let dza = dz_v.to_array();
            let ea = e_v.to_array();
            out_dx[0] = dxa[0];
            out_dz[0] = dza[0];
            out_e[0] = ea[0];
            out_dx[1] = dxa[1];
            out_dz[1] = dza[1];
            out_e[1] = ea[1];
            v_inc_sum += proj;
            v_tr_sum += e_v;
        } else {
            store_pair_slow(
                0,
                out_dx,
                out_dz,
                out_e,
                dx_v,
                dz_v,
                e_v,
                proj,
                drop,
                ty_l2,
                &mut inc_sum,
                &mut tr_sum,
            );
        }
        i = 2;

        // 4-wide interior loop with compact r2_num and Montgomery batch inversion (1 divpd / 4 vertices).
        let end4 = w - 2;
        while i + 3 < end4 {
            let h_v0 = F64x2::new(row[i], row[i + 1]);
            let h_v1 = F64x2::new(row[i + 2], row[i + 3]);
            v_finite_acc += h_v0 + h_v1;
            let dhx0 = (F64x2::new(row[i + 1], row[i + 2]) - F64x2::new(row[i - 1], row[i]))
                * v.half_inv_cell;
            let dhx1 = (F64x2::new(row[i + 3], row[i + 4]) - F64x2::new(row[i + 1], row[i + 2]))
                * v.half_inv_cell;
            let dhz0 = (F64x2::new(row_next[i], row_next[i + 1])
                - F64x2::new(row_prev[i], row_prev[i + 1]))
                * v.half_inv_cell;
            let dhz1 = (F64x2::new(row_next[i + 2], row_next[i + 3])
                - F64x2::new(row_prev[i + 2], row_prev[i + 3]))
                * v.half_inv_cell;

            let len2_0 = dhx0 * dhx0 + v.one + dhz0 * dhz0;
            let len2_1 = dhx1 * dhx1 + v.one + dhz1 * dhz1;
            let proj0 = v.sun_y - dhx0 * v.sun_x - dhz0 * v.sun_z;
            let proj1 = v.sun_y - dhx1 * v.sun_x - dhz1 * v.sun_z;
            let ct_l0 = (v.one_minus_eta2 * len2_0 + v.eta2 * (proj0 * proj0)).sqrt();
            let ct_l1 = (v.one_minus_eta2 * len2_1 + v.eta2 * (proj1 * proj1)).sqrt();

            let (den_prod0, r2_num0) = {
                let n_ct = v.n * ct_l0;
                let n_ci = v.n * proj0;
                let rs_den = proj0 + n_ct;
                let rp_den = n_ci + ct_l0;
                let rs_n = (proj0 - n_ct) * rp_den;
                let rp_n = (n_ci - ct_l0) * rs_den;
                (rs_den * rp_den, rs_n * rs_n + rp_n * rp_n)
            };
            let (den_prod1, r2_num1) = {
                let n_ct = v.n * ct_l1;
                let n_ci = v.n * proj1;
                let rs_den = proj1 + n_ct;
                let rp_den = n_ci + ct_l1;
                let rs_n = (proj1 - n_ct) * rp_den;
                let rp_n = (n_ci - ct_l1) * rs_den;
                (rs_den * rp_den, rs_n * rs_n + rp_n * rp_n)
            };

            let c_num0 = v.eta * proj0 - ct_l0;
            let c_num1 = v.eta * proj1 - ct_l1;
            let tx_l2_0 = v.neg_eta_sx * len2_0 - c_num0 * dhx0;
            let tx_l2_1 = v.neg_eta_sx * len2_1 - c_num1 * dhx1;
            let ty_l2_0 = v.neg_eta_sy * len2_0 + c_num0;
            let ty_l2_1 = v.neg_eta_sy * len2_1 + c_num1;
            let tz_l2_0 = v.neg_eta_sz * len2_0 - c_num0 * dhz0;
            let tz_l2_1 = v.neg_eta_sz * len2_1 - c_num1 * dhz1;
            let drop0 = v.depth + h_v0;
            let drop1 = v.depth + h_v1;

            let neg_ty0 = (-ty_l2_0).max(v.eps);
            let neg_ty1 = (-ty_l2_1).max(v.eps);
            let d0 = den_prod0 * neg_ty0;
            let d1 = den_prod1 * neg_ty1;
            let inv_both0 = v.one / d0;
            let inv_both1 = v.one / d1;

            let inv_den0 = neg_ty0 * inv_both0;
            let inv_den1 = neg_ty1 * inv_both1;
            let inv_neg_ty0 = den_prod0 * inv_both0;
            let inv_neg_ty1 = den_prod1 * inv_both1;

            let e0 = proj0 * (v.one - (v.half * r2_num0) * (inv_den0 * inv_den0));
            let e1 = proj1 * (v.one - (v.half * r2_num1) * (inv_den1 * inv_den1));

            let s0 = (drop0 * v.inv_cell) * inv_neg_ty0;
            let s1 = (drop1 * v.inv_cell) * inv_neg_ty1;
            let dx0 = tx_l2_0 * s0;
            let dx1 = tx_l2_1 * s1;
            let dz0 = tz_l2_0 * s0;
            let dz1 = tz_l2_1 * s1;

            let ok0 = (proj0.gt(v.eps) & drop0.gt(v.zero) & ty_l2_0.lt(v.neg_eps)).all();
            let ok1 = (proj1.gt(v.eps) & drop1.gt(v.zero) & ty_l2_1.lt(v.neg_eps)).all();
            if ok0 && ok1 {
                let dxa0 = dx0.to_array();
                let dza0 = dz0.to_array();
                let ea0 = e0.to_array();
                let dxa1 = dx1.to_array();
                let dza1 = dz1.to_array();
                let ea1 = e1.to_array();
                out_dx[i] = dxa0[0];
                out_dz[i] = dza0[0];
                out_e[i] = ea0[0];
                out_dx[i + 1] = dxa0[1];
                out_dz[i + 1] = dza0[1];
                out_e[i + 1] = ea0[1];
                out_dx[i + 2] = dxa1[0];
                out_dz[i + 2] = dza1[0];
                out_e[i + 2] = ea1[0];
                out_dx[i + 3] = dxa1[1];
                out_dz[i + 3] = dza1[1];
                out_e[i + 3] = ea1[1];
                v_inc_sum += proj0;
                v_inc_sum += proj1;
                v_tr_sum += e0;
                v_tr_sum += e1;
            } else {
                store_pair_slow(
                    i,
                    out_dx,
                    out_dz,
                    out_e,
                    dx0,
                    dz0,
                    e0,
                    proj0,
                    drop0,
                    ty_l2_0,
                    &mut inc_sum,
                    &mut tr_sum,
                );
                store_pair_slow(
                    i + 2,
                    out_dx,
                    out_dz,
                    out_e,
                    dx1,
                    dz1,
                    e1,
                    proj1,
                    drop1,
                    ty_l2_1,
                    &mut inc_sum,
                    &mut tr_sum,
                );
            }
            i += 4;
        }
    }

    while i + 1 < w {
        let i0_prev = if i == 0 { w - 1 } else { i - 1 };
        let i1_next = if i + 2 == w { 0 } else { i + 2 };
        let (dx_v, dz_v, e_v, proj, drop, ty_l2, all_ok) = refract_pair_unnorm(
            row[i0_prev],
            row[i],
            row[i + 1],
            row[i1_next],
            row_prev[i],
            row_prev[i + 1],
            row_next[i],
            row_next[i + 1],
            &v,
        );
        v_finite_acc += F64x2::new(row[i], row[i + 1]);
        if all_ok {
            let dxa = dx_v.to_array();
            let dza = dz_v.to_array();
            let ea = e_v.to_array();
            out_dx[i] = dxa[0];
            out_dz[i] = dza[0];
            out_e[i] = ea[0];
            out_dx[i + 1] = dxa[1];
            out_dz[i + 1] = dza[1];
            out_e[i + 1] = ea[1];
            v_inc_sum += proj;
            v_tr_sum += e_v;
        } else {
            store_pair_slow(
                i,
                out_dx,
                out_dz,
                out_e,
                dx_v,
                dz_v,
                e_v,
                proj,
                drop,
                ty_l2,
                &mut inc_sum,
                &mut tr_sum,
            );
        }
        i = i.wrapping_add(2);
    }

    let fa = v_finite_acc.to_array();
    row_finite_acc += fa[0] + fa[1];
    let ia = v_inc_sum.to_array();
    inc_sum += ia[0] + ia[1];
    let ta = v_tr_sum.to_array();
    tr_sum += ta[0] + ta[1];

    if i < w {
        let h = row[i];
        row_finite_acc += h;
        let i_prev = i - 1;
        let dhx = (row[0] - row[i_prev]) * ctx.half_inv_cell;
        let dhz = (row_next[i] - row_prev[i]) * ctx.half_inv_cell;
        let proj = ctx.sun.y - dhx * ctx.sun.x - dhz * ctx.sun.z;
        let inv_len = 1.0
            / F64x2::new(dhx * dhx + 1.0 + dhz * dhz, 1.0)
                .sqrt()
                .to_array()[0];
        let ci = float::clamp_f64(proj * inv_len, 0.0, 1.0);
        let ct2 = (1.0 - ctx.eta2 * (1.0 - ci * ci).max(0.0)).max(0.0);
        let ct = F64x2::new(ct2, 1.0).sqrt().to_array()[0];
        let (dx, dz, e, p) = finish_vertex(h, dhx, dhz, proj, inv_len, ci, ct, ctx);
        out_dx[i] = dx;
        out_dz[i] = dz;
        out_e[i] = e;
        inc_sum += p;
        tr_sum += e;
    }

    if !row_finite_acc.is_finite() {
        return Err(OpticsError::InvalidParameter("surface height"));
    }

    Ok((inc_sum, tr_sum))
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn finish_vertex(
    h: f64,
    dh_dx: f64,
    dh_dz: f64,
    proj: f64,
    inv_len: f64,
    cos_i: f64,
    cos_t: f64,
    ctx: &RowRefractCtx,
) -> (f64, f64, f64, f64) {
    if proj <= 1e-12 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let n_ct = ctx.n_water * cos_t;
    let n_ci = ctx.n_water * cos_i;
    let rs_den = cos_i + n_ct;
    let rp_den = n_ci + cos_t;
    let inv_den = 1.0 / (rs_den * rp_den);
    let rs = (cos_i - n_ct) * rp_den * inv_den;
    let rp = (n_ci - cos_t) * rs_den * inv_den;
    let t_fresnel = float::clamp_f64(1.0 - 0.5 * (rs * rs + rp * rp), 0.0, 1.0);
    let e_cell = proj * t_fresnel;

    let c = (ctx.eta * cos_i - cos_t) * inv_len;
    let tx = -ctx.eta * ctx.sun.x - c * dh_dx;
    let ty = -ctx.eta * ctx.sun.y + c;
    let tz = -ctx.eta * ctx.sun.z - c * dh_dz;

    let drop = ctx.depth + h;
    if drop > 0.0 && ty < -1e-12 {
        let s = (drop * ctx.inv_cell) / (-ty);
        (tx * s, tz * s, e_cell, proj)
    } else {
        (0.0, 0.0, e_cell, proj)
    }
}

#[inline(always)]
fn floor_isize(x: f64) -> isize {
    let i = x as isize;
    i - ((i as f64 > x) as isize)
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline)]
#[allow(clippy::too_many_arguments)]
fn splat_bilinear_pow2(
    buf: &mut [f64],
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    x: f64,
    z: f64,
    energy: f64,
) {
    let fx = floor_isize(x);
    let fz = floor_isize(z);
    let u = x - fx as f64;
    let v = z - fz as f64;
    let ix0 = (fx as usize) & w_mask;
    let iz0 = (fz as usize) & h_mask;
    let ix1 = ix0.wrapping_add(1) & w_mask;
    let iz1 = iz0.wrapping_add(1) & h_mask;

    let e_v = energy * v;
    let e_omv = energy - e_v;
    let w01 = e_omv * u;
    let w00 = e_omv - w01;
    let w11 = e_v * u;
    let w10 = e_v - w11;
    let row0 = iz0 << shift;
    let row1 = iz1 << shift;

    buf[(row0 | ix0) & total_mask] += w00;
    buf[(row0 | ix1) & total_mask] += w01;
    buf[(row1 | ix0) & total_mask] += w10;
    buf[(row1 | ix1) & total_mask] += w11;
}

#[inline]
fn wrap_index(idx: isize, len: isize) -> usize {
    if idx >= 0 && idx < len {
        idx as usize
    } else {
        idx.rem_euclid(len) as usize
    }
}

#[inline]
fn splat_bilinear(
    buf: &mut [f64],
    width: usize,
    w_isize: isize,
    h_isize: isize,
    x: f64,
    z: f64,
    energy: f64,
) {
    let fx = floor_isize(x);
    let fz = floor_isize(z);
    let u = x - fx as f64;
    let v = z - fz as f64;
    let ix0 = wrap_index(fx, w_isize);
    let iz0 = wrap_index(fz, h_isize);
    let ix1 = if ix0 + 1 == width { 0 } else { ix0 + 1 };
    let iz1 = if iz0 + 1 == h_isize as usize {
        0
    } else {
        iz0 + 1
    };

    let omu = 1.0 - u;
    let omv = 1.0 - v;
    let row0 = iz0 * width;
    let row1 = iz1 * width;

    buf[row0 + ix0] += energy * (omu * omv);
    buf[row0 + ix1] += energy * (u * omv);
    buf[row1 + ix0] += energy * (omu * v);
    buf[row1 + ix1] += energy * (u * v);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    /// A completely flat water surface bends every sunlight ray by the same
    /// angle, so floor irradiance ratio must equal `1.0 ± 1e-12` at every cell
    /// for both overhead and oblique sunlight.
    #[test]
    fn flat_surface_gives_uniform_light() {
        let n = 32;
        let heights = vec![0.0; n * n];
        for sun in [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.35, 0.85, -0.25),
            Vec3::new(-0.6, 0.5, 0.4),
        ] {
            let map = caustic_irradiance(&heights, 0.02, sun, 1.0, WATER_REFRACTIVE_INDEX)
                .unwrap_or_else(|e| panic!("{e}"));
            for j in 0..n {
                for i in 0..n {
                    let r = map.ratio(i, j);
                    assert!(
                        (r - 1.0).abs() <= 1e-12,
                        "expected ratio 1.0 at ({i},{j}) for sun {sun:?}, got {r}"
                    );
                }
            }
            assert!((map.mean_ratio() - 1.0).abs() <= 1e-12);
            assert!((map.peak_ratio() - 1.0).abs() <= 1e-12);
        }
    }

    /// At normal incidence (`cos_i = 1.0`) from air (`n1 = 1.0`) into water
    /// (`n2 = 1.333`), unpolarised Fresnel transmittance is
    /// `1 - ((n - 1)/(n + 1))² ≈ 0.9796` within `±1e-3`, decreases toward
    /// grazing angles, and returns `0.0` for TIR or invalid inputs.
    #[test]
    fn normal_incidence_transmittance() {
        let t0 = fresnel_transmittance(1.0, 1.0, WATER_REFRACTIVE_INDEX);
        assert!(
            (t0 - 0.9796).abs() <= 1e-3,
            "expected normal incidence transmittance ~0.9796, got {t0}"
        );
        let t_exact =
            1.0 - ((WATER_REFRACTIVE_INDEX - 1.0) / (WATER_REFRACTIVE_INDEX + 1.0)).powi(2);
        assert!((t0 - t_exact).abs() <= 1e-12);

        let t_oblique = fresnel_transmittance(0.5, 1.0, WATER_REFRACTIVE_INDEX);
        let t_grazing = fresnel_transmittance(0.05, 1.0, WATER_REFRACTIVE_INDEX);
        assert!(t_oblique < t0 && t_grazing < t_oblique && t_grazing > 0.0);

        // Total internal reflection (water to air past critical angle ~48.6 deg)
        assert_eq!(fresnel_transmittance(0.2, WATER_REFRACTIVE_INDEX, 1.0), 0.0);
        // Invalid inputs
        assert_eq!(fresnel_transmittance(0.0, 1.0, WATER_REFRACTIVE_INDEX), 0.0);
        assert_eq!(
            fresnel_transmittance(-0.5, 1.0, WATER_REFRACTIVE_INDEX),
            0.0
        );
        assert_eq!(fresnel_transmittance(1.0, 0.0, WATER_REFRACTIVE_INDEX), 0.0);
        assert_eq!(
            fresnel_transmittance(f64::NAN, 1.0, WATER_REFRACTIVE_INDEX),
            0.0
        );
    }

    /// Waves only redistribute refracted sunlight: total floor power must match
    /// total Fresnel-transmitted power within `<= 1e-9` relative error for
    /// wavy surfaces under overhead and oblique sun and on rectangular grids.
    #[test]
    fn caustic_energy_conserved() {
        let width = 64;
        let height = 48;
        let cell = 0.015;
        let mut heights = vec![0.0; width * height];
        for j in 0..height {
            let v = j as f64 / height as f64;
            for i in 0..width {
                let u = i as f64 / width as f64;
                heights[j * width + i] =
                    0.008 * float::sin(TAU * 3.0 * u) * float::cos(TAU * 2.0 * v)
                        + 0.005 * float::sin(TAU * (2.0 * u + 4.0 * v));
            }
        }

        for sun in [Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.3, 0.9, 0.25)] {
            let map = caustic_irradiance_grid(
                &heights,
                width,
                height,
                cell,
                sun,
                1.0,
                WATER_REFRACTIVE_INDEX,
            )
            .unwrap_or_else(|e| panic!("{e}"));
            let floor_power = map.total_floor_power();
            let rel_err = (floor_power - map.transmitted_power).abs() / map.transmitted_power;
            assert!(
                rel_err <= 1e-9,
                "energy conservation error {rel_err} exceeded 1e-9 (sun {sun:?})"
            );
            assert!(
                map.peak_ratio() > 1.2,
                "expected bright caustic peak, got {}",
                map.peak_ratio()
            );
        }
    }

    /// A spherical-cap water lens of radius `R = 0.25 m` (`n = 1.333`) focuses
    /// parallel overhead sunlight at `f = n·R / (n − 1) ≈ 1.00 m ± 5%`: both
    /// the analytic focal depth and the simulated peak-irradiance depth match
    /// within tolerance, and brightness drops off shallower and deeper.
    #[test]
    fn water_lens_focal_depth() {
        let r = 0.25;
        let analytic_f = super::water_lens_focal_depth(r, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            (analytic_f - 1.0).abs() <= 0.01,
            "expected analytic focal depth ~1.00 m, got {analytic_f}"
        );

        let n = 128;
        let cell = 0.004;
        let aperture = 0.06;
        let heights = water_lens_heights(n, n, cell, r, aperture).unwrap_or_else(|e| panic!("{e}"));
        let sun = Vec3::Y;

        let mut best_depth = 0.0;
        let mut best_peak = 0.0;
        for k in 0..=40 {
            let depth = 0.40 + (k as f64) * 0.03;
            let map = caustic_irradiance(&heights, cell, sun, depth, WATER_REFRACTIVE_INDEX)
                .unwrap_or_else(|e| panic!("{e}"));
            let peak = map.peak_ratio();
            if peak > best_peak {
                best_peak = peak;
                best_depth = depth;
            }
        }

        assert!(
            (best_depth - 1.0).abs() <= 0.05,
            "expected simulated focal peak at 1.00 m ± 5%, got {best_depth:.3} m (peak {best_peak:.2}x)"
        );

        let shallow = caustic_irradiance(&heights, cell, sun, 0.40, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        let deep = caustic_irradiance(&heights, cell, sun, 2.00, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            best_peak > shallow.peak_ratio() * 2.0 && best_peak > deep.peak_ratio() * 2.0,
            "expected sharper focus at {best_depth} m ({best_peak:.2}x) than at 0.4 m ({:.2}x) and 2.0 m ({:.2}x)",
            shallow.peak_ratio(),
            deep.peak_ratio()
        );
    }

    /// Invalid grids, non-finite heights, non-positive spacing/depth, bad
    /// refractive index, and below-horizon sun vectors are all rejected with
    /// `OpticsError::InvalidParameter`.
    #[test]
    fn caustic_irradiance_rejects_invalid_inputs() {
        let flat = vec![0.0; 16];
        assert!(matches!(
            caustic_irradiance(&[0.0; 10], 0.02, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&[0.0], 0.02, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&flat, 0.0, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&flat, 0.02, Vec3::Y, -0.5, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&flat, 0.02, Vec3::Y, 1.0, 0.8),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(
                &flat,
                0.02,
                Vec3::new(1.0, 0.0, 0.0),
                1.0,
                WATER_REFRACTIVE_INDEX
            ),
            Err(OpticsError::InvalidParameter(_))
        ));
        let mut bad = flat.clone();
        bad[3] = f64::NAN;
        assert!(matches!(
            caustic_irradiance(&bad, 0.02, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            water_lens_heights(1, 4, 0.01, 0.25, 0.05),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            water_lens_heights(8, 8, 0.01, 0.25, 0.25),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            super::water_lens_focal_depth(0.25, 1.0),
            Err(OpticsError::InvalidParameter(_))
        ));
    }

    /// `CausticMap` accessors safely return `0.0` for out-of-bounds indices
    /// and degenerate `flat_irradiance`, and an oblique sun shifts a centred
    /// water lens's brightest spot laterally away from the sun.
    #[test]
    fn caustic_map_accessors_and_oblique_sun_shift() {
        let n = 64;
        let cell = 0.01;
        let heights = water_lens_heights(n, n, cell, 0.25, 0.06).unwrap_or_else(|e| panic!("{e}"));
        // Sun at +x (sin θ_i ≈ 0.25): refracted shift at depth 0.9 m is ~-17 cells
        // (well inside the 64-cell tile without wrapping), so the focus moves left of centre.
        let map = caustic_irradiance(
            &heights,
            cell,
            Vec3::new(0.25, 0.968, 0.0),
            0.9,
            WATER_REFRACTIVE_INDEX,
        )
        .unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(map.irradiance_at(n, 0), 0.0);
        assert_eq!(map.irradiance_at(0, n), 0.0);

        let (peak_idx, _) = map
            .irradiance
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap_or((0, &0.0));
        let peak_i = peak_idx % n;
        // Sun is at +x, so refracted light travels toward -x: peak lies left of centre.
        assert!(
            peak_i < n / 2,
            "expected oblique sun peak left of centre, got col {peak_i}"
        );

        let zero_map = CausticMap {
            width: 0,
            height: 0,
            cell_size: 0.01,
            irradiance: Vec::new(),
            flat_irradiance: 0.0,
            incident_power: 0.0,
            transmitted_power: 0.0,
        };
        assert_eq!(zero_map.ratio(0, 0), 0.0);
        assert_eq!(zero_map.mean_ratio(), 0.0);
        assert_eq!(zero_map.peak_ratio(), 0.0);
    }

    /// Exercises `finish_vertex` directly for both grazing-zero and normal-incidence cases.
    #[test]
    fn finish_vertex_handles_normal_incidence_and_grazing() {
        type FinishFn =
            fn(f64, f64, f64, f64, f64, f64, f64, &RowRefractCtx) -> (f64, f64, f64, f64);
        let f: FinishFn = finish_vertex;
        let n_water = 1.333;
        let eta = 1.0 / n_water;
        let ctx = RowRefractCtx {
            width: 8,
            height: 8,
            inv_cell: 10.0,
            half_inv_cell: 5.0,
            sun: Vec3::new(0.0, 1.0, 0.0),
            depth: 1.0,
            n_water,
            eta,
            eta2: eta * eta,
        };
        assert_eq!(
            core::hint::black_box(f)(0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, &ctx),
            (0.0, 0.0, 0.0, 0.0)
        );
        let (dx, dz, e, p) = core::hint::black_box(f)(0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, &ctx);
        assert!(dx.abs() < 1e-12 && dz.abs() < 1e-12);
        assert!(e > 0.95 && p > 0.95);
    }
}
