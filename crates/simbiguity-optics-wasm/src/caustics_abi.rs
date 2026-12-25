//! C-ABI exports for the 3D sunlit pool & pebble creek scene in
//! `simbiguity-optics-wasm`.

use simbiguity_math::float;
use simbiguity_optics::{
    caustic_irradiance_grid_rgb, fresnel_transmittance, water_dispersion_indices,
    water_lens_focal_depth,
};

use crate::caustics_scene::{BasinKind, CausticsScene};
pub use crate::caustics_scene::{BasinKind as CausticsBasinKind, CausticsScene as CausticsView};
use crate::{
    clear_err, fail_i32, optics_err_msg, sun_vector, wave_err_msg, with_pool, PoolSession, OUT_F64,
    POOLS,
};

/// Switches the 3D basin preset (`0 = sunlit ceramic pool`, `1 = pebble creek`).
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_set_basin(handle: u32, basin: u32) -> i32 {
    clear_err();
    let Some(kind) = BasinKind::from_u32(basin) else {
        return fail_i32(-2, "invalid basin preset (expected 0=pool or 1=creek)");
    };
    with_pool(handle, |pool| {
        pool.scene_mut().set_basin(kind);
        0
    })
}

/// Sets the chromatic dispersion exaggeration multiplier (`0.0..=3.0`, where
/// `1.0` matches physical water dispersion).
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_set_dispersion(handle: u32, scale: f64) -> i32 {
    clear_err();
    if !scale.is_finite() || !(0.0..=3.0).contains(&scale) {
        return fail_i32(-2, "dispersion scale must be in 0..=3");
    }
    with_pool(handle, |pool| {
        pool.scene_mut().set_dispersion(scale);
        0
    })
}

/// Sets the 3D orbit camera coordinates (`yaw`, `pitch` in radians, `distance`
/// in metres).
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_set_camera(
    handle: u32,
    yaw: f64,
    pitch: f64,
    distance: f64,
) -> i32 {
    clear_err();
    if !yaw.is_finite() || !pitch.is_finite() || !distance.is_finite() || distance <= 0.0 {
        return fail_i32(-2, "invalid camera parameters");
    }
    with_pool(handle, |pool| {
        pool.scene_mut().set_camera(yaw, pitch, distance);
        0
    })
}

/// Sets the physical 35 mm-equivalent lens focal length and fixed `EV₁₀₀` on
/// the 3D caustics scene, disabling auto-exposure.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_set_lens(handle: u32, focal_35mm: f64, ev100: f64) -> i32 {
    clear_err();
    if !focal_35mm.is_finite() || focal_35mm <= 0.0 || !ev100.is_finite() {
        return fail_i32(-2, "invalid lens focal length or ev100");
    }
    with_pool(handle, |pool| {
        pool.scene_mut().set_lens(focal_35mm, ev100);
        0
    })
}

/// Orbits the 3D camera by `(d_yaw_deg, d_pitch_deg)` degrees.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_orbit(
    handle: u32,
    d_yaw_deg: f64,
    d_pitch_deg: f64,
) -> i32 {
    clear_err();
    if !d_yaw_deg.is_finite() || !d_pitch_deg.is_finite() {
        return fail_i32(-2, "invalid orbit delta");
    }
    with_pool(handle, |pool| {
        pool.scene_mut().orbit_deg(d_yaw_deg, d_pitch_deg);
        0
    })
}

/// Zooms the 3D orbit camera by multiplicative `factor`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_zoom(handle: u32, factor: f64) -> i32 {
    clear_err();
    if !factor.is_finite() || factor <= 0.0 {
        return fail_i32(-2, "invalid zoom factor");
    }
    with_pool(handle, |pool| {
        pool.scene_mut().zoom(factor);
        0
    })
}

/// Casts a camera ray through pixel `(px, py)` on a `width × height` viewport
/// onto the 3D water surface and injects a circular ripple impulse on hit.
/// Returns `1` on hit, `0` if the ray missed the water surface, or `< 0` on error.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_poke_at(
    handle: u32,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
    radius: f64,
    amplitude: f64,
) -> i32 {
    clear_err();
    if !radius.is_finite() || radius <= 0.0 || !amplitude.is_finite() {
        return fail_i32(-2, "invalid ripple impulse parameters");
    }
    with_pool(handle, |pool| {
        let hit = pool.scene_mut().pick_water_surface(px, py, width, height);
        let Some((x, y)) = hit else {
            return 0;
        };
        pool.lens_heights = None;
        match pool.tank.drop_impulse(x, y, radius, amplitude) {
            Ok(()) => 1,
            Err(e) => fail_i32(-2, wave_err_msg(e)),
        }
    })
}

/// Evaluates dispersive RGB spectral caustics, updates the 3D pool/creek
/// scene's caustic textures, water heightfield mesh, and sunlight, and writes
/// 20 spectral metrics to `OUT_F64`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_eval_spectral(
    handle: u32,
    sun_alt_deg: f64,
    sun_az_deg: f64,
    depth: f64,
    dispersion: f64,
) -> i32 {
    clear_err();
    let Some(sun) = sun_vector(sun_alt_deg, sun_az_deg) else {
        return fail_i32(-2, "invalid sun direction");
    };
    let n_rgb = match water_dispersion_indices(dispersion) {
        Ok(n) => n,
        Err(e) => return fail_i32(-2, optics_err_msg(e)),
    };
    with_pool(handle, |pool| {
        let nx = pool.tank.nx();
        let ny = pool.tank.ny();
        let cell_size = pool.cell_size;
        let lens_radius = pool.lens_radius;
        let is_lens = pool.lens_heights.is_some();
        let tank_time = pool.tank.time();
        let spectral = {
            let heights = pool.heights();
            match caustic_irradiance_grid_rgb(heights, nx, ny, cell_size, sun, depth, n_rgb) {
                Ok(m) => m,
                Err(e) => return fail_i32(-2, optics_err_msg(e)),
            }
        };

        let mut max_h = 0.0_f64;
        for &h in pool.heights() {
            let a = float::abs(h);
            if a > max_h {
                max_h = a;
            }
        }

        let t_flat_g = fresnel_transmittance(sun.y, 1.0, n_rgb[1]);
        let means = spectral.mean_ratio_rgb();
        let peaks = spectral.peak_ratio_rgb();
        let floors = spectral.total_floor_power_rgb();
        let mut max_rel_err = 0.0_f64;
        for (c, &floor_power) in floors.iter().enumerate() {
            let tr = spectral.transmitted_power[c];
            if tr > 0.0 {
                let err = float::abs(floor_power - tr) / tr;
                if err > max_rel_err {
                    max_rel_err = err;
                }
            }
        }
        let f_r = water_lens_focal_depth(lens_radius, n_rgb[0]).unwrap_or(0.0);
        let f_g = water_lens_focal_depth(lens_radius, n_rgb[1]).unwrap_or(0.0);
        let f_b = water_lens_focal_depth(lens_radius, n_rgb[2]).unwrap_or(0.0);
        let lens_focus = if is_lens { f_g } else { 0.0 };
        let focal_sep = (f_r - f_b).max(0.0);

        OUT_F64.clear();
        OUT_F64.reserve(20);
        OUT_F64.push(nx as f64);
        OUT_F64.push(ny as f64);
        OUT_F64.push(spectral.flat_irradiance[1]);
        OUT_F64.push(t_flat_g);
        OUT_F64.push(means[1]);
        OUT_F64.push(peaks[1]);
        OUT_F64.push(spectral.incident_power[1]);
        OUT_F64.push(spectral.transmitted_power[1]);
        OUT_F64.push(floors[1]);
        OUT_F64.push(tank_time);
        OUT_F64.push(lens_focus);
        OUT_F64.push(max_h);
        OUT_F64.push(n_rgb[0]);
        OUT_F64.push(n_rgb[1]);
        OUT_F64.push(n_rgb[2]);
        OUT_F64.push(peaks[0]);
        OUT_F64.push(peaks[1]);
        OUT_F64.push(peaks[2]);
        OUT_F64.push(max_rel_err);
        OUT_F64.push(focal_sep);

        let PoolSession {
            tank,
            lens_heights,
            scene_3d,
            ..
        } = pool;
        let span = (nx - 1) as f64 * cell_size;
        let scene = scene_3d.get_or_insert_with(|| CausticsScene::new(nx, ny, span));
        let heights: &[f64] = match lens_heights {
            Some(h) => h.as_slice(),
            None => tank.field(),
        };
        scene.update_from_caustics(
            heights,
            nx,
            ny,
            cell_size,
            &spectral,
            sun_alt_deg,
            sun_az_deg,
            depth,
            dispersion,
        );
        0
    })
}

/// Encodes one 3D `simbiguity-render` frame for the pool/creek scene at
/// `width × height` pixels into its command buffer; returns the word count.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_render_frame(handle: u32, width: u32, height: u32) -> i32 {
    clear_err();
    with_pool(handle, |pool| pool.scene_mut().encode(width, height) as i32)
}

unsafe fn with_scene_ref<R>(handle: u32, default: R, f: impl FnOnce(&CausticsScene) -> R) -> R {
    let idx = (handle as usize).wrapping_sub(1);
    match POOLS.get(idx) {
        Some(Some(pool)) => pool.scene_ref().map_or(default, f),
        _ => default,
    }
}

/// Pointer to the latest encoded 3D draw-command buffer words.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_cmd_ptr(handle: u32) -> *const u32 {
    with_scene_ref(handle, core::ptr::null(), |s| s.cmd_words().as_ptr())
}

/// Word length of the latest encoded 3D draw-command buffer.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_cmd_len(handle: u32) -> u32 {
    with_scene_ref(handle, 0, |s| s.cmd_words().len() as u32)
}

/// Number of 3D meshes in the caustics scene.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_count(handle: u32) -> u32 {
    let idx = (handle as usize).wrapping_sub(1);
    match POOLS.get_mut(idx) {
        Some(Some(pool)) => pool.scene_mut().mesh_count() as u32,
        _ => 0,
    }
}

/// Pointer to interleaved position + normal `f32` vertices of mesh `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_vertices_ptr(handle: u32, i: u32) -> *const f32 {
    with_scene_ref(handle, core::ptr::null(), |s| {
        s.mesh(i as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Number of `f32` floats in mesh `i`'s vertex buffer.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_vertices_len(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| {
        s.mesh(i as usize).map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to `u32` triangle indices of mesh `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_indices_ptr(handle: u32, i: u32) -> *const u32 {
    with_scene_ref(handle, core::ptr::null(), |s| {
        s.mesh(i as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Number of `u32` indices in mesh `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_indices_len(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| {
        s.mesh(i as usize).map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to UV + tangent `f32` surface stream of mesh `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_surface_ptr(handle: u32, i: u32) -> *const f32 {
    with_scene_ref(handle, core::ptr::null(), |s| {
        s.mesh(i as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
}

/// Number of `f32` floats in mesh `i`'s surface stream.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_mesh_surface_len(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| {
        s.mesh(i as usize).map_or(0, |m| m.surface.len() as u32)
    })
}

/// Number of 2D RGBA8 textures in the 3D caustics scene.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_texture_count(handle: u32) -> u32 {
    let idx = (handle as usize).wrapping_sub(1);
    match POOLS.get_mut(idx) {
        Some(Some(pool)) => pool.scene_mut().texture_count() as u32,
        _ => 0,
    }
}

/// Width in texels of texture `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_texture_width(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| s.texture(i as usize).map_or(0, |t| t.width))
}

/// Height in texels of texture `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_texture_height(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| s.texture(i as usize).map_or(0, |t| t.height))
}

/// Returns `1` if texture `i` is sRGB-encoded colour, `0` if linear data.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_texture_srgb(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| {
        s.texture(i as usize).map_or(0, |t| u32::from(t.srgb))
    })
}

/// Pointer to RGBA8 texel bytes of texture `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_texture_ptr(handle: u32, i: u32) -> *const u8 {
    with_scene_ref(handle, core::ptr::null(), |s| {
        s.texture(i as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
}

/// Byte length of RGBA8 texels of texture `i`.
#[no_mangle]
pub unsafe extern "C" fn optics_caustics_texture_len(handle: u32, i: u32) -> u32 {
    with_scene_ref(handle, 0, |s| {
        s.texture(i as usize).map_or(0, |t| t.pixels.len() as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{optics_out_len, optics_out_ptr, optics_pool_free, optics_pool_new};

    /// Exercises all 3D caustics C-ABI exports: basin, dispersion, camera,
    /// ray-pick poke, spectral evaluation, mesh/texture accessors, and frame encoding.
    #[test]
    fn optics_caustics_abi_round_trips_3d_scene_and_spectral_metrics() {
        let _guard = crate::ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        unsafe {
            let h = optics_pool_new(16, 16, 0.12);
            assert!(h > 0);
            assert_eq!(optics_caustics_set_basin(h, 0), 0);
            assert_eq!(optics_caustics_set_basin(h, 1), 0);
            assert!(optics_caustics_set_basin(h, 9) < 0);

            assert_eq!(optics_caustics_set_dispersion(h, 1.5), 0);
            assert!(optics_caustics_set_dispersion(h, -1.0) < 0);
            assert!(optics_caustics_set_dispersion(h, 4.0) < 0);

            assert_eq!(optics_caustics_set_camera(h, 0.5, 0.7, 2.5), 0);
            assert!(optics_caustics_set_camera(h, 0.5, 0.7, -1.0) < 0);
            assert_eq!(optics_caustics_set_lens(h, 50.0, 12.0), 0);
            assert!(optics_caustics_set_lens(h, 0.0, 12.0) < 0);
            assert_eq!(optics_caustics_orbit(h, 5.0, -3.0), 0);
            assert!(optics_caustics_orbit(h, f64::NAN, 0.0) < 0);
            assert_eq!(optics_caustics_zoom(h, 1.05), 0);
            assert!(optics_caustics_zoom(h, 0.0) < 0);

            let hit = optics_caustics_poke_at(h, 320.0, 200.0, 640.0, 400.0, 0.13, 0.02);
            assert_eq!(hit, 1);
            assert!(optics_caustics_poke_at(h, 0.0, 0.0, 640.0, 400.0, -0.1, 0.02) < 0);

            assert_eq!(optics_caustics_eval_spectral(h, 75.0, 28.0, 1.0, 1.0), 0);
            assert_eq!(optics_out_len(), 20);
            let metrics = core::slice::from_raw_parts(optics_out_ptr(), optics_out_len());
            assert!(
                metrics[18] < 1e-10,
                "channel energy error must be near zero"
            );
            assert!(
                metrics[19] > 0.015,
                "chromatic focal shift must be positive"
            );

            let mc = optics_caustics_mesh_count(h);
            assert!(mc >= 6);
            assert!(!optics_caustics_mesh_vertices_ptr(h, 0).is_null());
            assert!(optics_caustics_mesh_vertices_len(h, 0) > 0);
            assert!(!optics_caustics_mesh_indices_ptr(h, 0).is_null());
            assert!(optics_caustics_mesh_indices_len(h, 0) > 0);
            assert!(!optics_caustics_mesh_surface_ptr(h, 0).is_null());
            assert!(optics_caustics_mesh_surface_len(h, 0) > 0);

            let tc = optics_caustics_texture_count(h);
            assert!(tc >= 6);
            assert!(optics_caustics_texture_width(h, 0) > 0);
            assert!(optics_caustics_texture_height(h, 0) > 0);
            assert_eq!(optics_caustics_texture_srgb(h, 0), 1);
            assert!(!optics_caustics_texture_ptr(h, 0).is_null());
            assert!(optics_caustics_texture_len(h, 0) > 0);

            let words = optics_caustics_render_frame(h, 320, 200);
            assert!(words > 0);
            assert!(!optics_caustics_cmd_ptr(h).is_null());
            assert_eq!(optics_caustics_cmd_len(h) as i32, words);

            assert_eq!(optics_pool_free(h), 0);
        }
    }
}
