//! `extern "C"` browser bridge exports (`waves_ocean_*`) for the 3-cascade FFT
//! ocean, floating buoy, sea-spray and sky-lit 3D renderer.

#[cfg(not(target_os = "wasi"))]
use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use crate::ocean_scene::OceanWorld;
use crate::status::{fail, ERR_HANDLE, ERR_PARAM, OK};

#[cfg(not(target_os = "wasi"))]
thread_local! {
    static OCEAN_SLOTS: RefCell<Vec<Option<OceanWorld>>> = const { RefCell::new(Vec::new()) };
}

#[cfg(target_os = "wasi")]
struct WasiOceanSlots(std::sync::Mutex<Vec<Option<OceanWorld>>>);

#[cfg(target_os = "wasi")]
// SAFETY: On `wasm32-wasip1-threads`, `OceanCascades4F32` holds
// `Option<Arc<dyn Executor>>` populated with `Arc<ThreadPool>` (`Send + Sync`),
// and all `extern "C"` bridge exports run on the main host thread while
// `OCEAN_SLOTS` is synchronized by `Mutex`.
unsafe impl Sync for WasiOceanSlots {}

#[cfg(target_os = "wasi")]
static OCEAN_SLOTS: WasiOceanSlots = WasiOceanSlots(std::sync::Mutex::new(Vec::new()));

pub(crate) fn with_ocean_slots_mut<R>(f: impl FnOnce(&mut Vec<Option<OceanWorld>>) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        OCEAN_SLOTS.with(|slots| f(&mut slots.borrow_mut()))
    }
    #[cfg(target_os = "wasi")]
    {
        let mut guard = match OCEAN_SLOTS.0.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard)
    }
}

fn insert_ocean(mut world: OceanWorld) -> u32 {
    crate::threads::attach_current_pool(&mut world);
    with_ocean_slots_mut(|slots| {
        if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some(world);
            return i as u32 + 1;
        }
        slots.push(Some(world));
        slots.len() as u32
    })
}

fn with_ocean<R>(h: u32, missing: impl FnOnce() -> R, f: impl FnOnce(&mut OceanWorld) -> R) -> R {
    with_ocean_slots_mut(|slots| match slots.get_mut((h as usize).wrapping_sub(1)) {
        Some(Some(w)) => f(w),
        _ => missing(),
    })
}

#[inline(never)]
fn bad_ocean_handle() -> i32 {
    fail(ERR_HANDLE, "no such ocean handle".to_string())
}

fn with_ocean_status(h: u32, f: impl FnOnce(&mut OceanWorld) -> i32) -> i32 {
    with_ocean(h, bad_ocean_handle, f)
}

#[inline(never)]
fn ocean_u32(h: u32, f: fn(&OceanWorld) -> u32) -> u32 {
    with_ocean(h, || 0, |w| f(w))
}

#[inline(never)]
fn ocean_f64(h: u32, f: fn(&OceanWorld) -> f64) -> f64 {
    with_ocean(h, || f64::NAN, |w| f(w))
}

#[inline(never)]
fn ocean_ptr<T>(h: u32, f: fn(&OceanWorld) -> *const T) -> *const T {
    with_ocean(h, core::ptr::null, |w| f(w))
}

/// Creates a 3-cascade spectral ocean with floating buoy and sky lighting.
/// Returns a handle (`> 0`), or `0` on invalid parameters.
#[no_mangle]
pub extern "C" fn waves_ocean_new(
    wind_speed: f64,
    depth: f64,
    fetch: f64,
    hour: f64,
    seed: u32,
) -> u32 {
    match OceanWorld::new(wind_speed, depth, fetch, hour, u64::from(seed)) {
        Ok(w) => insert_ocean(w),
        Err(e) => {
            fail(ERR_PARAM, crate::wave_error_message(e));
            0
        }
    }
}

/// Releases an ocean handle.
#[no_mangle]
pub extern "C" fn waves_ocean_free(h: u32) -> i32 {
    with_ocean_slots_mut(|slots| match slots.get_mut((h as usize).wrapping_sub(1)) {
        Some(slot @ Some(_)) => {
            *slot = None;
            OK
        }
        _ => bad_ocean_handle(),
    })
}

/// Configures the number of worker threads used by the four-cascade ocean
/// stepper (`1..=16`; `0` or `1` runs single-threaded). Returns the number of
/// threads actually started (`1` on non-threads WASM targets).
#[no_mangle]
pub extern "C" fn waves_set_threads(n: u32) -> u32 {
    crate::threads::set_pool_threads(n)
}

/// Returns the active thread count for the four-cascade ocean stepper (`1`
/// when serial or on non-threads targets).
#[no_mangle]
pub extern "C" fn waves_threads() -> u32 {
    crate::threads::active_pool_threads()
}

/// Deterministic 64-bit FNV-1a fingerprint of ocean handle `h`'s four-cascade
/// surface state and buoy pose, or `0` for an invalid handle.
#[no_mangle]
pub extern "C" fn waves_ocean_fingerprint(h: u32) -> u64 {
    with_ocean(h, || 0, |w| w.fingerprint())
}

/// Updates wind speed (m/s), depth (m), fetch (m) and solar time (hours).
#[no_mangle]
pub extern "C" fn waves_ocean_set_params(
    h: u32,
    wind_speed: f64,
    depth: f64,
    fetch: f64,
    hour: f64,
) -> i32 {
    with_ocean_status(h, |w| match w.set_params(wind_speed, depth, fetch, hour) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, crate::wave_error_message(e)),
    })
}

/// Enables (`1`) or disables (`0`) live `WeatherSim` wind coupling.
#[no_mangle]
pub extern "C" fn waves_ocean_set_weather_wind(h: u32, enabled: u32) -> i32 {
    with_ocean_status(h, |w| {
        w.set_weather_wind(enabled != 0);
        OK
    })
}

/// Enables (`slope > 0`) or disables (`slope <= 0`) coastal beach shoaling.
#[no_mangle]
pub extern "C" fn waves_ocean_set_shore(h: u32, slope: f64, shore_z: f64) -> i32 {
    with_ocean_status(h, |w| {
        w.set_shore(slope, shore_z);
        OK
    })
}

/// Sets the orbit camera around the floating buoy.
#[no_mangle]
pub extern "C" fn waves_ocean_set_camera(
    h: u32,
    yaw: f64,
    pitch: f64,
    distance: f64,
    target_y: f64,
) -> i32 {
    with_ocean_status(h, |w| {
        w.set_camera(yaw, pitch, distance, target_y);
        OK
    })
}

/// Steps the ocean waves, floating buoy and spray forward by `dt` seconds.
#[no_mangle]
pub extern "C" fn waves_ocean_step(h: u32, dt: f64) -> i32 {
    with_ocean_status(h, |w| {
        if !(dt.is_finite() && dt >= 0.0) {
            return fail(ERR_PARAM, "dt must be finite and non-negative".to_string());
        }
        w.step(dt);
        OK
    })
}

/// Number of uploaded 3D meshes in the ocean scene.
#[no_mangle]
pub extern "C" fn waves_ocean_mesh_count(h: u32) -> u32 {
    ocean_u32(h, |w| w.mesh_count() as u32)
}

/// Pointer to interleaved position + normal `f32` vertices of mesh `i`.
#[no_mangle]
pub extern "C" fn waves_ocean_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    with_ocean(h, core::ptr::null, |w| {
        w.mesh(i as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Number of `f32` floats in mesh `i`'s vertex buffer.
#[no_mangle]
pub extern "C" fn waves_ocean_mesh_vertices_len(h: u32, i: u32) -> u32 {
    with_ocean(
        h,
        || 0,
        |w| w.mesh(i as usize).map_or(0, |m| m.vertices.len() as u32),
    )
}

/// Pointer to `u32` triangle indices of mesh `i`.
#[no_mangle]
pub extern "C" fn waves_ocean_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    with_ocean(h, core::ptr::null, |w| {
        w.mesh(i as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Number of `u32` indices in mesh `i`.
#[no_mangle]
pub extern "C" fn waves_ocean_mesh_indices_len(h: u32, i: u32) -> u32 {
    with_ocean(
        h,
        || 0,
        |w| w.mesh(i as usize).map_or(0, |m| m.indices.len() as u32),
    )
}

/// Pointer to the packed `4N × 2N` half-float (`RGBA16F`) atlas bytes.
#[no_mangle]
pub extern "C" fn waves_ocean_atlas_ptr(h: u32) -> *const u8 {
    ocean_ptr(h, |w| w.atlas_f16().as_ptr().cast::<u8>())
}

/// Pointer to the packed `4N × 2N` IEEE-754 half-float (`u16`) ocean cascade atlas.
#[no_mangle]
pub extern "C" fn waves_ocean_atlas_f16_ptr(h: u32) -> *const u16 {
    ocean_ptr(h, |w| w.atlas_f16().as_ptr())
}

/// Returns `1` when the ocean cascade atlas uses unquantized half-float (`RGBA16F`) storage.
#[no_mangle]
pub extern "C" fn waves_ocean_is_float_atlas(h: u32) -> u32 {
    ocean_u32(h, |_| 1)
}

/// Scene texture id for the seamless tileable cellular foam texture.
#[no_mangle]
pub extern "C" fn waves_ocean_foam_tex_id(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::foam_texture_id)
}

/// Pointer to the `S × S` RGBA8 seamless tileable cellular foam texture.
#[no_mangle]
pub extern "C" fn waves_ocean_foam_tex_ptr(h: u32) -> *const u8 {
    ocean_ptr(h, |w| w.foam_pixels().as_ptr())
}

/// Side length `S` of the square cellular foam texture.
#[no_mangle]
pub extern "C" fn waves_ocean_foam_tex_size(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::foam_size)
}

/// Width of the ocean cascade atlas in texels (`4N`).
#[no_mangle]
pub extern "C" fn waves_ocean_atlas_width(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::atlas_width)
}

/// Height of the ocean cascade atlas in texels (`2N`).
#[no_mangle]
pub extern "C" fn waves_ocean_atlas_height(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::atlas_height)
}

/// Scene texture id for the ocean cascade atlas.
#[no_mangle]
pub extern "C" fn waves_ocean_atlas_tex_id(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::atlas_texture_id)
}

/// Scene texture id for the detail normal map.
#[no_mangle]
pub extern "C" fn waves_ocean_normal_tex_id(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::normal_texture_id)
}

/// Scene texture id for the detail foam-roughness ORM map.
#[no_mangle]
pub extern "C" fn waves_ocean_roughness_tex_id(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::mr_texture_id)
}

/// Pointer to the `N × N` RGBA8 detail normal map.
#[no_mangle]
pub extern "C" fn waves_ocean_normal_map_ptr(h: u32) -> *const u8 {
    ocean_ptr(h, |w| w.normal_pixels().as_ptr())
}

/// Pointer to the `N × N` RGBA8 detail foam-roughness ORM map.
#[no_mangle]
pub extern "C" fn waves_ocean_roughness_map_ptr(h: u32) -> *const u8 {
    ocean_ptr(h, |w| w.mr_pixels().as_ptr())
}

/// Side length `N` of the square detail maps.
#[no_mangle]
pub extern "C" fn waves_ocean_detail_size(h: u32) -> u32 {
    ocean_u32(h, OceanWorld::detail_size)
}

/// Encodes one 3D frame into the draw-command buffer; returns word count.
#[no_mangle]
pub extern "C" fn waves_ocean_encode(h: u32, width: u32, height: u32) -> i32 {
    with_ocean_status(h, |w| w.encode(width, height) as i32)
}

/// Pointer to the last encoded draw-command buffer words.
#[no_mangle]
pub extern "C" fn waves_ocean_cmd_ptr(h: u32) -> *const u32 {
    ocean_ptr(h, OceanWorld::cmd_ptr)
}

/// Water surface elevation (m) at world `(x, z)` at the current time.
#[no_mangle]
pub extern "C" fn waves_ocean_height_at(h: u32, x: f64, z: f64) -> f64 {
    with_ocean(h, || f64::NAN, |w| w.height_at(x, z))
}

/// Vertical water surface velocity (m/s) at world `(x, z)`.
#[no_mangle]
pub extern "C" fn waves_ocean_velocity_y_at(h: u32, x: f64, z: f64) -> f64 {
    with_ocean(h, || f64::NAN, |w| w.velocity_y_at(x, z))
}

/// Measured significant wave height `H_s` (m).
#[no_mangle]
pub extern "C" fn waves_ocean_significant_height(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::significant_height)
}

/// Dominant spectral peak wavelength (m).
#[no_mangle]
pub extern "C" fn waves_ocean_dominant_wavelength(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::dominant_wavelength)
}

/// Dominant spectral peak phase speed (m/s).
#[no_mangle]
pub extern "C" fn waves_ocean_phase_speed(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::phase_speed)
}

/// Floating buoy elevation (m).
#[no_mangle]
pub extern "C" fn waves_ocean_buoy_height(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::buoy_height)
}

/// Floating buoy tilt from vertical (degrees).
#[no_mangle]
pub extern "C" fn waves_ocean_buoy_tilt_deg(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::buoy_tilt_deg)
}

/// Fraction of ocean surface currently covered by whitecap foam (`0..1`).
#[no_mangle]
pub extern "C" fn waves_ocean_foam_coverage(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::foam_coverage)
}

/// Active wind speed (m/s).
#[no_mangle]
pub extern "C" fn waves_ocean_wind_speed(h: u32) -> f64 {
    ocean_f64(h, OceanWorld::wind_speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fnv1a_f64s(vals: &[f64]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &v in vals {
            for b in v.to_le_bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
        hash
    }

    /// Full lifecycle check of the `waves_ocean_*` C-ABI exports: creation,
    /// parameter updates, weather wind coupling, mesh & atlas upload pointers,
    /// draw-command encoding, buoy readouts, and invalid-handle refusal.
    #[test]
    fn ocean_bridge_lifecycle_and_validation() {
        assert_eq!(waves_ocean_new(-5.0, 80.0, 250_000.0, 12.0, 42), 0);
        let h = waves_ocean_new(9.0, 80.0, 250_000.0, 18.85, 42);
        assert_ne!(h, 0);
        assert_eq!(waves_ocean_set_camera(h, 1.18, 0.14, 12.5, 1.0), OK);
        assert_eq!(waves_ocean_set_weather_wind(h, 1), OK);
        assert_eq!(waves_ocean_step(h, -1.0), ERR_PARAM);
        assert_eq!(waves_ocean_step(h, 0.25), OK);
        assert_eq!(waves_ocean_set_weather_wind(h, 0), OK);
        assert_eq!(waves_ocean_set_params(h, 15.8, 100.0, 300_000.0, 14.5), OK);
        assert_eq!(waves_ocean_step(h, 0.25), OK);

        assert!(waves_ocean_mesh_count(h) >= 7);
        assert!(!waves_ocean_mesh_vertices_ptr(h, 0).is_null());
        assert!(waves_ocean_mesh_vertices_len(h, 0) > 0);
        assert!(!waves_ocean_mesh_indices_ptr(h, 0).is_null());
        assert!(waves_ocean_mesh_indices_len(h, 0) > 0);
        assert!(!waves_ocean_atlas_ptr(h).is_null());
        assert!(!waves_ocean_atlas_f16_ptr(h).is_null());
        assert_eq!(waves_ocean_is_float_atlas(h), 1);
        assert_eq!(waves_ocean_atlas_width(h), 512);
        assert_eq!(waves_ocean_atlas_height(h), 256);
        assert_eq!(waves_ocean_detail_size(h), 128);
        assert_eq!(waves_ocean_set_shore(h, 0.068, -9.5), OK);
        assert_eq!(waves_ocean_set_shore(h, 0.0, -9.5), OK);
        let atlas_tex = waves_ocean_atlas_tex_id(h);
        let normal_tex = waves_ocean_normal_tex_id(h);
        let rough_tex = waves_ocean_roughness_tex_id(h);
        let foam_tex = waves_ocean_foam_tex_id(h);
        assert_ne!(atlas_tex, normal_tex);
        assert_ne!(normal_tex, rough_tex);
        assert_ne!(atlas_tex, rough_tex);
        assert_ne!(foam_tex, rough_tex);
        assert!(!waves_ocean_foam_tex_ptr(h).is_null());
        assert_eq!(waves_ocean_foam_tex_size(h), 256);
        assert!(!waves_ocean_normal_map_ptr(h).is_null());
        assert!(!waves_ocean_roughness_map_ptr(h).is_null());
        assert!(waves_ocean_encode(h, 320, 200) > 0);
        assert!(!waves_ocean_cmd_ptr(h).is_null());

        assert!(waves_ocean_significant_height(h) > 2.0);
        assert!(waves_ocean_dominant_wavelength(h) > 50.0);
        assert!(waves_ocean_phase_speed(h) > 8.0);
        assert!(waves_ocean_buoy_height(h).is_finite());
        assert!(waves_ocean_buoy_tilt_deg(h) >= 0.0);
        assert!(waves_ocean_foam_coverage(h) >= 0.0);
        assert!((waves_ocean_wind_speed(h) - 15.8).abs() < 1e-9);
        assert!(waves_ocean_height_at(h, 1.5, -2.0).is_finite());
        assert!(waves_ocean_velocity_y_at(h, 1.5, -2.0).is_finite());

        assert_eq!(waves_ocean_free(h), OK);
        assert_eq!(waves_ocean_free(h), ERR_HANDLE);
        assert_eq!(waves_ocean_atlas_tex_id(h), 0);
        assert_eq!(waves_ocean_normal_tex_id(h), 0);
        assert_eq!(waves_ocean_roughness_tex_id(h), 0);
        assert!(waves_ocean_height_at(h, 0.0, 0.0).is_nan());
    }

    /// Plan acceptance test (native half): deterministic ocean fixture produces
    /// bit-identical sample hashes across repeated runs (checked against both
    /// scalar and SIMD WASM binaries in `site/integration/waves-wasm.test.js`).
    #[test]
    fn ocean_deterministic() {
        let run = || {
            let h = waves_ocean_new(9.0, 80.0, 250_000.0, 18.85, 42);
            assert_ne!(h, 0);
            for _ in 0..8 {
                assert_eq!(waves_ocean_step(h, 0.25), OK);
            }
            let samples = [
                waves_ocean_height_at(h, 0.0, 0.0),
                waves_ocean_height_at(h, 7.5, -13.25),
                waves_ocean_velocity_y_at(h, 7.5, -13.25),
                waves_ocean_significant_height(h),
                waves_ocean_dominant_wavelength(h),
                waves_ocean_phase_speed(h),
                waves_ocean_buoy_height(h),
                waves_ocean_buoy_tilt_deg(h),
                waves_ocean_foam_coverage(h),
            ];
            assert_eq!(waves_ocean_free(h), OK);
            fnv1a_f64s(&samples)
        };
        let a = run();
        let b = run();
        assert_eq!(a, b, "native ocean must be bit-identical across runs");
        assert_eq!(
            a, 467_032_317_834_247_188_u64,
            "native ocean hash must match scalar and SIMD WASM bit-for-bit"
        );
    }

    /// Verifies `waves_set_threads`, `waves_threads`, and `waves_ocean_fingerprint`:
    /// clamping thread counts to `1..=4`, returning `0` for invalid handles, and
    /// producing bit-identical fingerprints across 1, 2, and 4 threads.
    #[test]
    fn ocean_bridge_threads_and_fingerprint_match_serial() {
        assert_eq!(waves_ocean_fingerprint(999_999), 0);

        let run_with_threads = |requested: u32, expected: u32| {
            assert_eq!(waves_set_threads(requested), expected);
            assert_eq!(waves_threads(), expected);
            let h = waves_ocean_new(9.0, 80.0, 250_000.0, 18.85, 42);
            assert_ne!(h, 0);
            for _ in 0..8 {
                assert_eq!(waves_ocean_step(h, 1.0 / 60.0), OK);
            }
            let fp = waves_ocean_fingerprint(h);
            assert_ne!(fp, 0);
            assert_eq!(waves_ocean_free(h), OK);
            fp
        };

        let fp1 = run_with_threads(0, 1);
        let fp2 = run_with_threads(2, 2);
        let fp4 = run_with_threads(8, 4);
        assert_eq!(fp1, fp2);
        assert_eq!(fp1, fp4);

        // Leave thread-local pool in serial state for sibling tests.
        assert_eq!(waves_set_threads(1), 1);
        assert_eq!(waves_threads(), 1);
    }
}
