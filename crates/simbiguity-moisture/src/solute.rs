//! Dissolved solute transport (advection with capillary flow) and evaporative
//! stain deposition (the coffee-ring effect).
//!
//! A solute (tea, coffee, ink) is tracked in two pools per cell:
//! - **Mobile solute** (`mobile`), dissolved in the liquid pore water;
//! - **Deposited stain** (`stain`), precipitated onto the solid fibres where
//!   water has evaporated away.
//!
//! During each step, conservative face water fluxes advect mobile solute
//! upwind, carrying dissolved pigment from the wet interior toward the
//! faster-evaporating perimeter. When evaporation raises the local solute
//! concentration above [`JAMMING_CONCENTRATION`] (or when a cell dries out),
//! the excess precipitates permanently into `stain`, forming a dark ring along
//! the drying edge (Deegan et al., *Nature* 389, 1997). Total solute
//! (`mobile + stain`) is conserved to floating-point precision.

/// Concentration threshold (in dimensionless solute-mass-per-water-volume
/// units, relative to a nominal unit-concentration drop) at which dissolved
/// solute jams and precipitates onto the substrate during evaporation.
pub const JAMMING_CONCENTRATION: f64 = 6.0;

/// Advects `mobile` solute conservatively across interior cell faces using the
/// upwind water fluxes `flux_x` (eastward across `(x, y) -> (x+1, y)`) and
/// `flux_y` (southward across `(x, y) -> (x, y+1)`), both in `θ`-units
/// transferred over the step, reusing `out_sum` and `old_mobile` scratch
/// slices without heap allocation.
///
/// `theta_before` is each cell's volumetric moisture content *before* the
/// diffusion fluxes were applied. When total outflow from a cell exceeds
/// `theta_before` (e.g. under a very large `dt`), outflows are scaled down
/// proportionally so `mobile` never goes negative while total solute mass
/// remains conserved to machine precision.
#[allow(clippy::too_many_arguments)]
pub(crate) fn advect_solute(
    mobile: &mut [f64],
    theta_before: &[f64],
    flux_x: &[f64],
    flux_y: &[f64],
    out_sum: &mut [f64],
    old_mobile: &mut [f64],
    width: usize,
    height: usize,
) {
    let n = width * height;
    if mobile.len() < n || theta_before.len() < n || out_sum.len() < n || old_mobile.len() < n {
        return;
    }

    out_sum[..n].fill(0.0);
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let i = row + x;
            if x + 1 < width {
                let f = flux_x[i];
                if f > 0.0 {
                    out_sum[i] += f;
                } else {
                    out_sum[i + 1] -= f;
                }
            }
            if y + 1 < height {
                let f = flux_y[i];
                if f > 0.0 {
                    out_sum[i] += f;
                } else {
                    out_sum[i + width] -= f;
                }
            }
        }
    }

    old_mobile[..n].copy_from_slice(&mobile[..n]);
    let mut advect = |a: usize, b: usize, f: f64| {
        let (src, dst, mag) = if f > 0.0 {
            (a, b, f)
        } else if f < 0.0 {
            (b, a, -f)
        } else {
            return;
        };
        if theta_before[src] > 1e-12 {
            let denom = theta_before[src].max(out_sum[src]);
            let dm = old_mobile[src] * (mag / denom);
            mobile[src] -= dm;
            mobile[dst] += dm;
        }
    };
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let i = row + x;
            if x + 1 < width {
                advect(i, i + 1, flux_x[i]);
            }
            if y + 1 < height {
                advect(i, i + width, flux_y[i]);
            }
        }
    }
}

/// Deposits solute onto `stain` when evaporation reduces moisture to
/// `theta_after` so that the remaining mobile solute never exceeds
/// `jamming_concentration * theta_after`. When `theta_after <= 1e-9`, all
/// remaining mobile solute precipitates completely.
#[inline]
pub(crate) fn precipitate_cell(
    theta_after: f64,
    mobile: &mut f64,
    stain: &mut f64,
    jamming_concentration: f64,
) {
    if theta_after <= 1e-9 {
        *stain += *mobile;
        *mobile = 0.0;
        return;
    }
    let cap = jamming_concentration.max(0.0) * theta_after;
    if *mobile > cap {
        let deposited = *mobile - cap;
        *mobile = cap;
        *stain += deposited;
    }
}
