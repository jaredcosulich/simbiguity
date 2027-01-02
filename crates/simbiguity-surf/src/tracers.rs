//! Passive coastal tracer advection (aerated whitewater foam and Rhodamine WT
//! rip-current dye) with positive-preserving upwind transport, diffusion, and
//! exponential decay.

use simbiguity_math::float::exp;
use simbiguity_math::simd::F64x2;

#[derive(Clone, Copy)]
struct TracerParams {
    width: usize,
    inv_dx: f64,
    dt: f64,
    diff_c: f64,
    decay: f64,
    stokes_x_scale: f64,
    source_rate: f64,
}

#[derive(Clone, Copy)]
struct TracerRow<'a> {
    bed_r: &'a [f64],
    vx_r: &'a [f64],
    vz_r: &'a [f64],
    wh_r: &'a [f64],
    sc_r: &'a [f64],
    sc_m: &'a [f64],
    sc_p: &'a [f64],
    src_r: Option<&'a [f64]>,
}

#[derive(Clone, Copy)]
struct TracerSimdConsts {
    zero: F64x2,
    four: F64x2,
    max_c: F64x2,
    stokes_thresh: F64x2,
    inv_dx_v: F64x2,
    dt_v: F64x2,
    diff_c_v: F64x2,
    decay_v: F64x2,
    stokes_v: F64x2,
    src_rate_v: F64x2,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn advect_tracer_cell(ix: usize, p: &TracerParams, r: &TracerRow<'_>) -> f64 {
    let still_h = -r.bed_r[ix];
    if still_h <= -0.45 {
        return r.sc_r[ix] * p.decay;
    }
    let c0 = r.sc_r[ix];
    let stokes_x = if still_h > 0.05 {
        p.stokes_x_scale * r.wh_r[ix]
    } else {
        0.0
    };
    let ux = r.vx_r[ix] + stokes_x;
    let uz = r.vz_r[ix];

    let c_l = if ix > 0 { r.sc_r[ix - 1] } else { 0.0 };
    let c_r = if ix + 1 < p.width { r.sc_r[ix + 1] } else { c0 };
    let c_m = r.sc_m[ix];
    let c_p = r.sc_p[ix];

    let adv_x = if ux >= 0.0 {
        ux * (c0 - c_l) * p.inv_dx
    } else {
        ux * (c_r - c0) * p.inv_dx
    };
    let adv_z = if uz >= 0.0 {
        uz * (c0 - c_m) * p.inv_dx
    } else {
        uz * (c_p - c0) * p.inv_dx
    };

    let lap = (c_l + c_r + c_m + c_p - 4.0 * c0) * p.diff_c;
    let src = r.src_r.map_or(0.0, |s| s[ix] * p.source_rate * p.dt);
    ((c0 - p.dt * (adv_x + adv_z) + lap) * p.decay + src).clamp(0.0, 1.5)
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn advect_tracer_interior_row(
    simd_len: usize,
    p: &TracerParams,
    c: &TracerSimdConsts,
    r: &TracerRow<'_>,
    dst_r: &mut [f64],
) {
    #[cfg(not(target_arch = "wasm32"))]
    let n = simd_len + 2;
    #[cfg(not(target_arch = "wasm32"))]
    if simd_len < 2
        || r.bed_r.len() < n
        || r.vx_r.len() < n
        || r.vz_r.len() < n
        || r.wh_r.len() < n
        || r.sc_r.len() < n
        || r.sc_m.len() < n
        || r.sc_p.len() < n
        || dst_r.len() < n
    {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let src_opt = match r.src_r {
        Some(s) if s.len() >= n => Some(&s[..n]),
        Some(_) => return,
        None => None,
    };
    #[cfg(target_arch = "wasm32")]
    let src_opt = r.src_r;
    #[cfg(not(target_arch = "wasm32"))]
    let (bed_r, vx_r, vz_r, wh_r, sc_r, sc_m, sc_p, dst_o) = (
        &r.bed_r[..n],
        &r.vx_r[..n],
        &r.vz_r[..n],
        &r.wh_r[..n],
        &r.sc_r[..n],
        &r.sc_m[..n],
        &r.sc_p[..n],
        &mut dst_r[..n],
    );
    #[cfg(target_arch = "wasm32")]
    let (bed_r, vx_r, vz_r, wh_r, sc_r, sc_m, sc_p, dst_o) = (
        r.bed_r, r.vx_r, r.vz_r, r.wh_r, r.sc_r, r.sc_m, r.sc_p, dst_r,
    );

    let pairs = simd_len >> 1;
    for pair in 0..pairs {
        let k = pair << 1;
        let ix = k + 1;
        let ix1 = k + 2;
        let ix2 = k + 3;
        let sh0 = -bed_r[ix];
        let sh1 = -bed_r[ix1];
        if sh0 <= -0.45 && sh1 <= -0.45 {
            let c0 = F64x2::new(sc_r[ix], sc_r[ix1]);
            let [o0, o1] = (c0 * c.decay_v).to_array();
            dst_o[ix] = o0;
            dst_o[ix1] = o1;
        } else if sh0 > -0.45 && sh1 > -0.45 {
            let sh = F64x2::new(sh0, sh1);
            let c0 = F64x2::new(sc_r[ix], sc_r[ix1]);
            let wh = F64x2::new(wh_r[ix], wh_r[ix1]);
            let stokes_x = F64x2::select(sh.gt(c.stokes_thresh), c.stokes_v * wh, c.zero);
            let ux = F64x2::new(vx_r[ix], vx_r[ix1]) + stokes_x;
            let uz = F64x2::new(vz_r[ix], vz_r[ix1]);

            let c_l = F64x2::new(sc_r[k], sc_r[ix]);
            let c_r = F64x2::new(sc_r[ix1], sc_r[ix2]);
            let c_m = F64x2::new(sc_m[ix], sc_m[ix1]);
            let c_p = F64x2::new(sc_p[ix], sc_p[ix1]);

            let adv_x = F64x2::select(
                ux.ge(c.zero),
                (ux * (c0 - c_l)) * c.inv_dx_v,
                (ux * (c_r - c0)) * c.inv_dx_v,
            );
            let adv_z = F64x2::select(
                uz.ge(c.zero),
                (uz * (c0 - c_m)) * c.inv_dx_v,
                (uz * (c_p - c0)) * c.inv_dx_v,
            );

            let lap = (c_l + c_r + c_m + c_p - c.four * c0) * c.diff_c_v;
            let src = match src_opt {
                Some(s) => F64x2::new(s[ix], s[ix1]) * c.src_rate_v * c.dt_v,
                None => c.zero,
            };
            let next =
                ((c0 - c.dt_v * (adv_x + adv_z) + lap) * c.decay_v + src).clamp(c.zero, c.max_c);
            let [o0, o1] = next.to_array();
            dst_o[ix] = o0;
            dst_o[ix1] = o1;
        } else {
            dst_o[ix] = advect_tracer_cell(ix, p, r);
            dst_o[ix1] = advect_tracer_cell(ix1, p, r);
        }
    }
}

/// First-order positive-preserving upwind advection + gentle decay + source
/// injection for passive coastal tracers (`foam` and `dye`).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn advect_tracer(
    width: usize,
    height: usize,
    cell_size: f64,
    dt: f64,
    decay_rate: f64,
    diffusivity: f64,
    stokes_x_scale: f64,
    bed: &[f64],
    vel_x: &[f64],
    vel_z: &[f64],
    wave_height: &[f64],
    source: Option<&[f64]>,
    source_rate: f64,
    field: &mut [f64],
    scratch: &mut [f64],
) {
    scratch.copy_from_slice(field);
    let inv_dx = 1.0 / cell_size;
    let diff_c = (diffusivity * dt * inv_dx * inv_dx).min(0.16);
    let decay = exp(-decay_rate * dt);

    let p = TracerParams {
        width,
        inv_dx,
        dt,
        diff_c,
        decay,
        stokes_x_scale,
        source_rate,
    };
    let c = TracerSimdConsts {
        zero: F64x2::splat(0.0),
        four: F64x2::splat(4.0),
        max_c: F64x2::splat(1.5),
        stokes_thresh: F64x2::splat(0.05),
        inv_dx_v: F64x2::splat(inv_dx),
        dt_v: F64x2::splat(dt),
        diff_c_v: F64x2::splat(diff_c),
        decay_v: F64x2::splat(decay),
        stokes_v: F64x2::splat(stokes_x_scale),
        src_rate_v: F64x2::splat(source_rate),
    };

    let simd_len = width.saturating_sub(2) & !1;
    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        let r = TracerRow {
            bed_r: &bed[row..row + width],
            vx_r: &vel_x[row..row + width],
            vz_r: &vel_z[row..row + width],
            wh_r: &wave_height[row..row + width],
            sc_r: &scratch[row..row + width],
            sc_m: &scratch[row_m..row_m + width],
            sc_p: &scratch[row_p..row_p + width],
            src_r: source.map(|s| &s[row..row + width]),
        };
        let dst_r = &mut field[row..row + width];
        if width == 0 {
            continue;
        }
        dst_r[0] = advect_tracer_cell(0, &p, &r);
        advect_tracer_interior_row(simd_len, &p, &c, &r, dst_r);

        for (ix, slot) in dst_r.iter_mut().enumerate().take(width).skip(1 + simd_len) {
            *slot = advect_tracer_cell(ix, &p, &r);
        }
    }
}

/// Scalar reference twin of [`advect_tracer`].
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn advect_tracer_scalar(
    width: usize,
    height: usize,
    cell_size: f64,
    dt: f64,
    decay_rate: f64,
    diffusivity: f64,
    stokes_x_scale: f64,
    bed: &[f64],
    vel_x: &[f64],
    vel_z: &[f64],
    wave_height: &[f64],
    source: Option<&[f64]>,
    source_rate: f64,
    field: &mut [f64],
    scratch: &mut [f64],
) {
    scratch.copy_from_slice(field);
    let inv_dx = 1.0 / cell_size;
    let p = TracerParams {
        width,
        inv_dx,
        dt,
        diff_c: (diffusivity * dt * inv_dx * inv_dx).min(0.16),
        decay: exp(-decay_rate * dt),
        stokes_x_scale,
        source_rate,
    };

    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        let r = TracerRow {
            bed_r: &bed[row..row + width],
            vx_r: &vel_x[row..row + width],
            vz_r: &vel_z[row..row + width],
            wh_r: &wave_height[row..row + width],
            sc_r: &scratch[row..row + width],
            sc_m: &scratch[row_m..row_m + width],
            sc_p: &scratch[row_p..row_p + width],
            src_r: source.map(|s| &s[row..row + width]),
        };
        let dst_r = &mut field[row..row + width];
        for (ix, slot) in dst_r.iter_mut().enumerate().take(width) {
            *slot = advect_tracer_cell(ix, &p, &r);
        }
    }
}
