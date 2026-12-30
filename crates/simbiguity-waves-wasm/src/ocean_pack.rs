//! Four-cascade half-float (`RGBA16F`) ocean texture packing (`4N × 2N`
//! displacement/foam + slope/LEAN-variance atlas and `N × N` detail maps),
//! with bit-identical serial and parallel execution paths.

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use std::vec::Vec;

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use simbiguity_core::parallel::{
    parallel_for_chunks_mut, parallel_for_chunks_pair_mut, Chunks, Executor,
};
use simbiguity_render::{f32_to_f16, OceanFoamField, Scene};
use simbiguity_waves::{OceanCascades4F32, OceanF32, DEFAULT_CASCADE_SIZES_4};

/// Packs row `iz` of cascade `ci` into `top_row` and `bot_row` (each `4*res*4`
/// `u16`s wide) and returns that row's sum of squared slopes `Σ(sx² + sz²)`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn pack_cascade_row_f16(
    cascade: &OceanF32,
    pers_foam: &[f32],
    ci: usize,
    iz: usize,
    res: usize,
    top_row: &mut [u16],
    bot_row: &mut [u16],
) -> f64 {
    let dx = cascade.dx();
    let h = cascade.height();
    let dz = cascade.dz();
    let nx = cascade.norm_x();
    let ny = cascade.norm_y();
    let nz = cascade.norm_z();
    let inst_foam = cascade.foam();
    let row_src = iz * res;
    let x_off = ci * res;
    let mut s2_row = 0.0_f64;

    for ix in 0..res {
        let si = row_src + ix;
        let p = (x_off + ix) * 4;
        top_row[p] = f32_to_f16(dx[si]);
        top_row[p + 1] = f32_to_f16(h[si]);
        top_row[p + 2] = f32_to_f16(dz[si]);
        top_row[p + 3] = f32_to_f16(pers_foam[si]);

        let inv_ny = 1.0_f32 / ny[si].max(0.14_f32);
        let sx = (nx[si] * inv_ny).clamp(-4.0_f32, 4.0_f32);
        let sz = (nz[si] * inv_ny).clamp(-4.0_f32, 4.0_f32);
        let s2 = sx * sx + sz * sz;
        s2_row += f64::from(s2);

        bot_row[p] = f32_to_f16(sx);
        bot_row[p + 1] = f32_to_f16(sz);
        bot_row[p + 2] = f32_to_f16(s2);
        bot_row[p + 3] = f32_to_f16(inst_foam[si]);
    }
    s2_row
}

/// Advances persistent foam and packs one cascade column into the `4N × 2N`
/// half-float (`RGBA16F`) atlas, returning its mean squared slope variance.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn pack_one_cascade_f16(
    cascade: &OceanF32,
    foam_field: &mut OceanFoamField,
    ci: usize,
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    dt: f64,
    atlas_f16: &mut [u16],
) -> f32 {
    foam_field.step(
        cascade.foam(),
        DEFAULT_CASCADE_SIZES_4[ci],
        wind_speed,
        wind_dir,
        dt,
    );
    let pers_foam = foam_field.values();
    let row_u16 = res * 4 * 4;
    let half_u16 = res * row_u16;
    let (top_atlas, bot_atlas) = atlas_f16.split_at_mut(half_u16);
    let mut s2_sum = 0.0_f64;

    for iz in 0..res {
        let lo = iz * row_u16;
        let hi = lo + row_u16;
        s2_sum += pack_cascade_row_f16(
            cascade,
            pers_foam,
            ci,
            iz,
            res,
            &mut top_atlas[lo..hi],
            &mut bot_atlas[lo..hi],
        );
    }
    (s2_sum / ((res * res) as f64)) as f32
}

/// Serial foam stepping and half-float atlas packing across all 4 cascades.
#[allow(clippy::too_many_arguments)]
fn pack_cascades_serial(
    cascades: &[OceanF32; 4],
    foam_fields: &mut [OceanFoamField],
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    dt: f64,
    atlas_f16: &mut [u16],
) -> [f32; 4] {
    let mut slope_var = [0.0_f32; 4];
    for ci in 0..4 {
        slope_var[ci] = pack_one_cascade_f16(
            &cascades[ci],
            &mut foam_fields[ci],
            ci,
            res,
            wind_speed,
            wind_dir,
            dt,
            atlas_f16,
        );
    }
    slope_var
}

/// Advances all four independent persistent foam fields concurrently via `exec`.
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
fn step_foam_fields_parallel(
    exec: &dyn Executor,
    cascades: &[OceanF32; 4],
    foam_fields: &mut [OceanFoamField],
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    dt: f64,
) {
    let foam_chunks = Chunks::new(4, 4);
    let work_units = 4 * res * res * 4;
    parallel_for_chunks_mut(
        exec,
        foam_fields,
        &foam_chunks,
        1,
        work_units,
        |ci, _, slice| {
            if let Some(ff) = slice.first_mut() {
                ff.step(
                    cascades[ci].foam(),
                    DEFAULT_CASCADE_SIZES_4[ci],
                    wind_speed,
                    wind_dir,
                    dt,
                );
            }
        },
    );
}

/// Parallel foam stepping and half-float atlas packing across the 4 cascades
/// and row strips, preserving bit-identical `atlas_f16` and `slope_variance`.
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
#[allow(clippy::too_many_arguments)]
fn pack_cascades_parallel(
    exec: &dyn Executor,
    cascades: &[OceanF32; 4],
    foam_fields: &mut [OceanFoamField],
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    dt: f64,
    atlas_f16: &mut [u16],
) -> [f32; 4] {
    step_foam_fields_parallel(exec, cascades, foam_fields, res, wind_speed, wind_dir, dt);

    let row_u16 = res * 4 * 4;
    let half_u16 = res * row_u16;
    let work_units = 4 * res * res * 4;
    let (top_atlas, bot_atlas) = atlas_f16.split_at_mut(half_u16);
    let row_s2: Vec<AtomicU64> = (0..4 * res).map(|_| AtomicU64::new(0)).collect();
    let row_chunks = Chunks::new(res, 4);
    parallel_for_chunks_pair_mut(
        exec,
        top_atlas,
        bot_atlas,
        &row_chunks,
        row_u16,
        work_units,
        |_, row_range, top_chunk, bot_chunk| {
            for (local_i, iz) in row_range.enumerate() {
                let lo = local_i * row_u16;
                let hi = lo + row_u16;
                let top_row = &mut top_chunk[lo..hi];
                let bot_row = &mut bot_chunk[lo..hi];
                for ci in 0..4 {
                    let s2 = pack_cascade_row_f16(
                        &cascades[ci],
                        foam_fields[ci].values(),
                        ci,
                        iz,
                        res,
                        top_row,
                        bot_row,
                    );
                    row_s2[ci * res + iz].store(s2.to_bits(), Ordering::Relaxed);
                }
            }
        },
    );

    let mut slope_var = [0.0_f32; 4];
    for ci in 0..4 {
        let mut s2_sum = 0.0_f64;
        for iz in 0..res {
            s2_sum += f64::from_bits(row_s2[ci * res + iz].load(Ordering::Relaxed));
        }
        slope_var[ci] = (s2_sum / ((res * res) as f64)) as f32;
    }
    slope_var
}

/// Advances persistent foam fields and packs all four cascades into the
/// `4N × 2N` half-float (`RGBA16F`) atlas plus detail normal/roughness maps,
/// updating per-cascade LEAN slope variances and scales on `scene.ocean`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_ocean_textures(
    ocean: &OceanCascades4F32,
    foam_fields: &mut [OceanFoamField],
    res: usize,
    wind_speed: f64,
    wind_dir: f64,
    sim_time: f64,
    dt: f64,
    scene: &mut Scene,
    atlas_f16: &mut [u16],
    normal_pixels: &mut [u8],
    mr_pixels: &mut [u8],
) {
    let cascades = ocean.cascades();
    let (max_xz, max_y) = compute_displacement_bounds(cascades);
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    let slope_var = if let Some(exec) = ocean.executor().filter(|e| e.threads() > 1) {
        pack_cascades_parallel(
            exec.as_ref(),
            cascades,
            foam_fields,
            res,
            wind_speed,
            wind_dir,
            dt,
            atlas_f16,
        )
    } else {
        pack_cascades_serial(
            cascades,
            foam_fields,
            res,
            wind_speed,
            wind_dir,
            dt,
            atlas_f16,
        )
    };
    #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
    let slope_var = pack_cascades_serial(
        cascades,
        foam_fields,
        res,
        wind_speed,
        wind_dir,
        dt,
        atlas_f16,
    );

    if let Some(ol) = scene.ocean.as_mut() {
        ol.max_disp_xz = max_xz as f32;
        ol.max_height = max_y as f32;
        ol.foam_strength = (1.15 + 0.09 * (wind_speed - 6.5).max(0.0)).clamp(1.0, 2.4) as f32;
        ol.detail.wind_speed = wind_speed as f32;
        ol.detail.wind_dir = wind_dir as f32;
        ol.detail.sim_time = sim_time as f32;
        ol.detail.slope_variance = slope_var;
    }

    // Mirror raw LE half-float atlas into Scene::textures on native targets so
    // `TraceScene` / realism reference rendering traces the exact live surface.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(ol) = scene.ocean.as_ref() {
        if let Some(tex) = scene.textures.get_mut(ol.atlas_texture.0 as usize) {
            tex.pixels.clear();
            tex.pixels.reserve(atlas_f16.len() * 2);
            for &half in atlas_f16.iter() {
                tex.pixels.extend_from_slice(&half.to_le_bytes());
            }
        }
    }

    let detail = &cascades[3];
    write_detail_maps(
        detail.norm_x(),
        detail.norm_y(),
        detail.norm_z(),
        foam_fields[3].values(),
        normal_pixels,
        mr_pixels,
    );
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn write_detail_maps(
    d_nx: &[f32],
    d_ny: &[f32],
    d_nz: &[f32],
    d_foam: &[f32],
    normal_pixels: &mut [u8],
    mr_pixels: &mut [u8],
) {
    let len = d_nx.len().min(d_foam.len());
    for i in 0..len {
        let fm = f64::from(d_foam[i]);
        let p = i * 4;
        normal_pixels[p] = encode_normal_byte(f64::from(d_nx[i]));
        normal_pixels[p + 1] = encode_normal_byte(f64::from(d_nz[i]));
        normal_pixels[p + 2] = encode_normal_byte(f64::from(d_ny[i]).max(0.1));
        normal_pixels[p + 3] = 255;

        let rough_mult = 0.08 + 0.88 * fm.clamp(0.0, 1.0);
        mr_pixels[p] = 255;
        mr_pixels[p + 1] = encode_unit(rough_mult);
        mr_pixels[p + 2] = 0;
        mr_pixels[p + 3] = 255;
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn max_abs_slice(xs: &[f32], mut acc: f32) -> f32 {
    for &v in xs {
        let a = v.abs();
        if a > acc {
            acc = a;
        }
    }
    acc
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn compute_displacement_bounds(cascades: &[OceanF32; 4]) -> (f64, f64) {
    let mut max_xz = 0.5_f32;
    let mut max_y = 0.5_f32;
    for c in cascades.as_slice() {
        max_xz = max_abs_slice(c.dx(), max_xz);
        max_xz = max_abs_slice(c.dz(), max_xz);
        max_y = max_abs_slice(c.height(), max_y);
    }
    (f64::from(max_xz) * 1.05, f64::from(max_y) * 1.05)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn encode_unit(v: f64) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    (clamped * 255.0 + 0.5) as u8
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn encode_normal_byte(v: f64) -> u8 {
    let clamped = v.clamp(-1.0, 1.0);
    (clamped * 127.0 + 128.5).clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use simbiguity_core::parallel::ThreadPool;
    use simbiguity_waves::OceanParams;

    use crate::ocean_layer::attach_ocean_layer;

    /// Verifies unit and tangent-normal byte encoders map endpoints and zero
    /// accurately without overflowing `u8`.
    #[test]
    fn byte_encoders_map_extremes_and_midpoint() {
        assert_eq!(encode_unit(0.0), 0);
        assert_eq!(encode_unit(1.0), 255);
        assert_eq!(encode_normal_byte(0.0), 128);
        assert_eq!(encode_normal_byte(1.0), 255);
    }

    /// Verifies parallel half-float atlas packing and foam stepping produce
    /// bit-identical `atlas_f16`, detail maps, and `slope_variance` compared
    /// with single-threaded serial packing.
    #[test]
    fn parallel_ocean_pack_matches_serial_bit_for_bit() {
        let res = 32usize;
        let params = OceanParams::open_sea(12.0, 80.0, 250_000.0, res, 42);
        let mut serial_ocean =
            OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4).expect("serial ocean");
        let mut parallel_ocean = serial_ocean.clone();
        parallel_ocean.set_executor(Arc::new(ThreadPool::with_min_work(4, 0)) as Arc<dyn Executor>);

        let mut serial_scene = Scene::new();
        let mut serial_tex = attach_ocean_layer(&mut serial_scene, res, 80.0, 12.0, 0.32);
        let mut serial_foam: Vec<OceanFoamField> =
            (0..4).map(|_| OceanFoamField::new(res)).collect();

        let mut parallel_scene = Scene::new();
        let mut parallel_tex = attach_ocean_layer(&mut parallel_scene, res, 80.0, 12.0, 0.32);
        let mut parallel_foam: Vec<OceanFoamField> =
            (0..4).map(|_| OceanFoamField::new(res)).collect();

        for step in 1..=4 {
            let t = step as f64 * 0.25;
            serial_ocean.step(t);
            parallel_ocean.step(t);
            pack_ocean_textures(
                &serial_ocean,
                &mut serial_foam,
                res,
                12.0,
                0.32,
                t,
                0.25,
                &mut serial_scene,
                &mut serial_tex.atlas_f16,
                &mut serial_tex.normal_pixels,
                &mut serial_tex.mr_pixels,
            );
            pack_ocean_textures(
                &parallel_ocean,
                &mut parallel_foam,
                res,
                12.0,
                0.32,
                t,
                0.25,
                &mut parallel_scene,
                &mut parallel_tex.atlas_f16,
                &mut parallel_tex.normal_pixels,
                &mut parallel_tex.mr_pixels,
            );
        }

        assert_eq!(serial_tex.atlas_f16, parallel_tex.atlas_f16);
        assert_eq!(serial_tex.normal_pixels, parallel_tex.normal_pixels);
        assert_eq!(serial_tex.mr_pixels, parallel_tex.mr_pixels);
        let sv_s = serial_scene
            .ocean
            .as_ref()
            .expect("serial ocean layer")
            .detail
            .slope_variance;
        let sv_p = parallel_scene
            .ocean
            .as_ref()
            .expect("parallel ocean layer")
            .detail
            .slope_variance;
        assert_eq!(sv_s.map(f32::to_bits), sv_p.map(f32::to_bits));
    }
}
