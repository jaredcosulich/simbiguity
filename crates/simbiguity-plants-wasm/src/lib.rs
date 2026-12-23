#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![deny(missing_docs)]
//! # simbiguity-plants-wasm
//!
//! Hand-written browser bridge for [`simbiguity_plants`]: plain `extern "C"`
//! exports driving 3D tree growth, shadow-voxel light competition,
//! `simbiguity-sky` solar angles, instanced translucent leaves, and live
//! `simbiguity-plot` leaf reflectance spectra.
//!
//! Every export is named `plants_<rest>` and paired with
//! `site/js/engines/plants.js` and `site/docs/browser-api.md`.

mod determinism;
pub use determinism::{plants_det_probe, plants_det_replay, plants_fingerprint};
pub mod fall;
mod fall_probe;
pub mod forest;
pub mod forest_abi;
pub mod forest_abi_3d;
mod forest_assets;
mod forest_foliage_meshes;
mod forest_foliage_tex;
mod forest_grass;
mod forest_meshes;
mod forest_readouts;
pub mod forest_scene;
mod forest_sync;
mod forest_terrain;
mod forest_textures;
mod hud;
pub mod meshes;
pub mod presets;
mod rings;
mod roots_pack;
pub mod roots_sim;
mod scene_build;
pub mod status;
pub mod view;
mod view_fall;
mod view_sync;
mod wind;

use std::cell::RefCell;
use std::vec::Vec;

use fall::{FallMode, ProbeKind};
pub use forest::{ForestPreset, ForestView};
pub use forest_abi::*;
pub use forest_abi_3d::*;
use roots_sim::RootMode;
use status::{fail_plant_error, fail_static, ERR_HANDLE, ERR_INDEX, ERR_PARAM, OK};
pub use view::{species_from_code, CompetitionMode, GardenView, SceneKind};

/// Browser API version spoken by this bridge (`plants_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static SLOTS: RefCell<Vec<Option<GardenView>>> = const { RefCell::new(Vec::new()) };
}

fn insert(view: GardenView) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some(pos) = slots.iter().position(Option::is_none) {
            slots[pos] = Some(view);
            (pos + 1) as u32
        } else {
            slots.push(Some(view));
            slots.len() as u32
        }
    })
}

#[inline(never)]
fn bad_handle(zero: bool) -> i32 {
    fail_static(
        ERR_HANDLE,
        if zero {
            "invalid plants handle 0"
        } else {
            "unknown or freed plants handle"
        },
    )
}

#[inline(never)]
fn with_view_u32(h: u32, f: fn(&GardenView) -> u32) -> u32 {
    let mut out = 0;
    dispatch_view(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn with_view_ptr_f32(h: u32, f: fn(&GardenView) -> *const f32) -> *const f32 {
    let mut out = core::ptr::null();
    dispatch_view(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn with_view_ptr_u32(h: u32, f: fn(&GardenView) -> *const u32) -> *const u32 {
    let mut out = core::ptr::null();
    dispatch_view(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn with_view_ptr_u8(h: u32, f: fn(&GardenView) -> *const u8) -> *const u8 {
    let mut out = core::ptr::null();
    dispatch_view(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn with_view_i32(h: u32, f: fn(&mut GardenView) -> i32) -> i32 {
    let mut out = ERR_HANDLE;
    dispatch_view(h, &mut |v| out = f(v));
    out
}

#[inline(never)]
fn with_view_res(
    h: u32,
    f: &mut dyn FnMut(&mut GardenView) -> Result<(), simbiguity_plants::PlantError>,
) -> i32 {
    let mut out = ERR_HANDLE;
    dispatch_view(h, &mut |v| {
        out = match f(v) {
            Ok(()) => OK,
            Err(e) => fail_plant_error(e),
        };
    });
    out
}

#[inline(never)]
fn dispatch_view(h: u32, f: &mut dyn FnMut(&mut GardenView)) {
    if h == 0 {
        bad_handle(true);
        return;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                bad_handle(false);
            }
        }
    });
}

#[inline]
fn with_view<T>(h: u32, mut out: T, f: impl FnOnce(&mut GardenView) -> T) -> T {
    let mut f = Some(f);
    dispatch_view(h, &mut |view| {
        if let Some(cb) = f.take() {
            out = cb(view);
        }
    });
    out
}

/// Reports the browser API version spoken by this WASM bridge.
#[no_mangle]
pub extern "C" fn plants_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 bytes of the last error message.
#[no_mangle]
pub extern "C" fn plants_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last error message.
#[no_mangle]
pub extern "C" fn plants_last_error_len() -> u32 {
    status::last_error_len()
}

/// Builds a botanical garden scene (`0` field-oak, `1` crowded-stand,
/// `2` birch-seasons, `3` autumn-maple, `4` birch-breeze, `5` storm-sapling,
/// `6` meadow-gusts, `7` autumn-fall, `8` samara-dispersal, `9` root-taproot,
/// `10` root-hydrotropism, `11` root-drought, `12` root-competition), with
/// optional `species` (`0..=5`, or `u32::MAX` for scene default), `age` (`0`
/// for scene default), and `seed`. Returns its handle, or `0` on failure.
#[no_mangle]
pub extern "C" fn plants_new(scene: u32, species: u32, age: u32, seed: u32) -> u32 {
    let Some(kind) = SceneKind::from_code(scene) else {
        fail_static(ERR_PARAM, "scene kind must be 0..=12");
        return 0;
    };
    match GardenView::new(kind, species, age, u64::from(seed)) {
        Ok(view) => insert(view),
        Err(e) => {
            fail_plant_error(e);
            0
        }
    }
}

/// Frees garden scene `h`.
#[no_mangle]
pub extern "C" fn plants_free(h: u32) -> i32 {
    if h == 0 {
        return bad_handle(true);
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => bad_handle(false),
        }
    })
}

/// Grows the focal tree (and any competitors) by one additional year.
#[no_mangle]
pub extern "C" fn plants_grow_year(h: u32) -> i32 {
    with_view_res(h, &mut |v| v.grow_year())
}

/// Sets the tree age (`1..=60` years) deterministically from the seed.
#[no_mangle]
pub extern "C" fn plants_set_age(h: u32, age: u32) -> i32 {
    with_view_res(h, &mut |v| v.set_age(age))
}

/// Switches the active species (`0` oak, `1` birch, `2` maple, `3` pine,
/// `4` apple, `5` hedge, `6` beech).
#[no_mangle]
pub extern "C" fn plants_set_species(h: u32, species: u32) -> i32 {
    let Some(sp) = species_from_code(species) else {
        return fail_static(ERR_PARAM, "species code must be 0..=6");
    };
    with_view_res(h, &mut |v| v.set_species(sp))
}

/// Sets light competition mode (`0` alone, `1` second tree beside, `2` crowded stand).
#[no_mangle]
pub extern "C" fn plants_set_competition(h: u32, mode: u32) -> i32 {
    let Some(m) = CompetitionMode::from_code(mode) else {
        return fail_static(ERR_PARAM, "competition mode must be 0, 1 or 2");
    };
    with_view_res(h, &mut |v| v.set_competition(m))
}

/// Sets seasonal day of year (`1..=365`) and air temperature (`temperature_c`, °C).
#[no_mangle]
pub extern "C" fn plants_set_season(h: u32, day_of_year: f64, temperature_c: f64) -> i32 {
    with_view_res(h, &mut |v| v.set_season(day_of_year, temperature_c))
}

/// Sets time of day (`5..=21` hours UTC) driving `simbiguity-sky::solar_position`.
#[no_mangle]
pub extern "C" fn plants_set_sun_hour(h: u32, hour_utc: f64) -> i32 {
    with_view_res(h, &mut |v| v.set_sun_hour(hour_utc))
}

/// Sets mean wind speed (`0..=35` m/s). Zero resets branches and grass to rest.
#[no_mangle]
pub extern "C" fn plants_set_wind(h: u32, speed_m_s: f64) -> i32 {
    with_view_res(h, &mut |v| v.set_wind_speed(speed_m_s))
}

/// Advances weather gusts, modal branch sway, and grass tile oscillators by `dt` seconds.
#[no_mangle]
pub extern "C" fn plants_step_wind(h: u32, dt: f64) -> i32 {
    with_view_res(h, &mut |v| v.step_wind(dt))
}

/// Advances falling leaves, autorotating samaras, and any active wind sway by `dt` seconds.
#[no_mangle]
pub extern "C" fn plants_fall_step(h: u32, dt: f64) -> i32 {
    with_view_res(h, &mut |v| v.step_fall(dt))
}

/// Sets the falling-object batch mode (`0` mixed, `1` leaves, `2` samaras, `3` compare).
#[no_mangle]
pub extern "C" fn plants_fall_set_mode(h: u32, mode: u32) -> i32 {
    let Some(m) = FallMode::from_code(mode) else {
        return fail_static(ERR_PARAM, "fall mode must be 0..=3");
    };
    with_view(h, ERR_HANDLE, |v| {
        v.set_fall_mode(m);
        OK
    })
}

/// Drops one probe specimen (`0` light leaf, `1` heavy leaf, `2` maple samara,
/// `3` compare light vs heavy) and computes its trajectory buffer.
#[no_mangle]
pub extern "C" fn plants_fall_drop_single(h: u32, kind: u32) -> i32 {
    let Some(k) = ProbeKind::from_code(kind) else {
        return fail_static(ERR_PARAM, "probe kind must be 0..=3");
    };
    with_view(h, ERR_HANDLE, |v| {
        v.drop_single(k);
        OK
    })
}

/// Number of falling leaf and samara instances in the packed instance buffer.
#[no_mangle]
pub extern "C" fn plants_fall_instance_count(h: u32) -> u32 {
    with_view_u32(h, |v| v.fall_instance_count() as u32)
}

/// Pointer to the packed falling instance buffer (`[px, py, pz, qx, qy, qz, qw, scale, r, g, b, kind]`).
#[no_mangle]
pub extern "C" fn plants_fall_instances_ptr(h: u32) -> *const f32 {
    with_view_ptr_f32(h, |v| v.fall_instances_ptr())
}

/// Float count (`count * 12`) of the packed falling instance buffer.
#[no_mangle]
pub extern "C" fn plants_fall_instances_len(h: u32) -> u32 {
    with_view_u32(h, |v| v.fall_instances_len() as u32)
}

/// Pointer to the single-drop trajectory buffer (`[x, y, angle_rad, series_id]` per sample).
#[no_mangle]
pub extern "C" fn plants_fall_trajectory_ptr(h: u32) -> *const f32 {
    with_view_ptr_f32(h, |v| v.fall_trajectory_ptr())
}

/// Float count (`samples * 4`) of the single-drop trajectory buffer.
#[no_mangle]
pub extern "C" fn plants_fall_trajectory_len(h: u32) -> u32 {
    with_view_u32(h, |v| v.fall_trajectory_len() as u32)
}

/// Advances coupled Richards soil diffusion, root growth, and water uptake by `dt_days` days.
#[no_mangle]
pub extern "C" fn plants_step_roots(h: u32, dt_days: f64) -> i32 {
    with_view_res(h, &mut |v| v.step_roots(dt_days))
}

/// Pours water from the watering can into the cut-away soil grid at normalized `(x_frac, depth_frac)`.
#[no_mangle]
pub extern "C" fn plants_water_soil(h: u32, x_frac: f64, depth_frac: f64, amount: f64) -> i32 {
    with_view_res(h, &mut |v| v.water_soil(x_frac, depth_frac, amount))
}

/// Sets drought severity (`0..=1`), lowering soil potential past `−1.5 MPa` and wilting leaves.
#[no_mangle]
pub extern "C" fn plants_set_drought(h: u32, drought: f64) -> i32 {
    with_view_res(h, &mut |v| v.set_drought(drought))
}

/// Resets the underground soil and root simulation to `mode` (`0` taproot,
/// `1` hydrotropism, `2` drought, `3` competition).
#[no_mangle]
pub extern "C" fn plants_reset_roots(h: u32, mode: u32) -> i32 {
    let Some(m) = RootMode::from_code(mode) else {
        return fail_static(ERR_PARAM, "root mode must be 0..=3");
    };
    with_view_res(h, &mut |v| v.reset_roots(m))
}

/// Packs `(nx << 16) | ny` dimensions of the cut-away soil-moisture grid.
#[no_mangle]
pub extern "C" fn plants_soil_dims(h: u32) -> u32 {
    with_view_u32(h, |v| v.soil_dims())
}

/// Pointer to `f32` volumetric moisture (`θ`) values for the cut-away soil grid.
#[no_mangle]
pub extern "C" fn plants_soil_moisture_ptr(h: u32) -> *const f32 {
    with_view_ptr_f32(h, |v| v.roots.soil_moisture_f32.as_ptr())
}

/// Float count of the cut-away soil-moisture buffer (`nx * ny`).
#[no_mangle]
pub extern "C" fn plants_soil_moisture_len(h: u32) -> u32 {
    with_view_u32(h, |v| v.roots.soil_moisture_f32.len() as u32)
}

/// Pointer to packed `[x0, y0, x1, y1, r0, r1, order, flags]` root segment floats.
#[no_mangle]
pub extern "C" fn plants_root_segments_ptr(h: u32) -> *const f32 {
    with_view_ptr_f32(h, |v| v.roots.root_segments_f32.as_ptr())
}

/// Float count of the packed root segments buffer (`8 * segment_count`).
#[no_mangle]
pub extern "C" fn plants_root_segments_len(h: u32) -> u32 {
    with_view_u32(h, |v| v.roots.root_segments_f32.len() as u32)
}

/// Orbits the garden camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn plants_orbit(h: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.camera.orbit(d_yaw, d_pitch);
        OK
    })
}

/// Zooms the garden camera by `factor`.
#[no_mangle]
pub extern "C" fn plants_zoom(h: u32, factor: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.camera.zoom(factor);
        OK
    })
}

/// Monotonic revision counter bumped whenever static meshes are rebuilt.
#[no_mangle]
pub extern "C" fn plants_mesh_version(h: u32) -> u32 {
    with_view_u32(h, |v| v.mesh_version)
}

/// Number of static meshes in garden scene `h`.
#[no_mangle]
pub extern "C" fn plants_mesh_count(h: u32) -> i32 {
    with_view_i32(h, |v| v.scene.meshes.len() as i32)
}

/// Pointer to interleaved `[px, py, pz, nx, ny, nz]` vertex floats of mesh `id`.
#[no_mangle]
pub extern "C" fn plants_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| match v.mesh(id) {
        Some(m) => m.vertices.as_ptr(),
        None => {
            fail_static(ERR_INDEX, "mesh index out of range");
            core::ptr::null()
        }
    })
}

/// Float count of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn plants_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| v.mesh(id).map_or(0, |m| m.vertices.len() as u32))
}

/// Pointer to `u32` triangle indices of mesh `id`.
#[no_mangle]
pub extern "C" fn plants_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| match v.mesh(id) {
        Some(m) => m.indices.as_ptr(),
        None => {
            fail_static(ERR_INDEX, "mesh index out of range");
            core::ptr::null()
        }
    })
}

/// Index count of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn plants_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| v.mesh(id).map_or(0, |m| m.indices.len() as u32))
}

/// Encodes one 3D frame of garden scene `h` at `width × height` pixels; returns
/// command word count, or a negative status code on error.
#[no_mangle]
pub extern "C" fn plants_encode(h: u32, width: u32, height: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.encode(width, height) as i32)
}

/// Pointer to the last encoded 3D draw-command buffer.
#[no_mangle]
pub extern "C" fn plants_commands_ptr(h: u32) -> *const u32 {
    with_view_ptr_u32(h, GardenView::commands_ptr)
}

/// Writes live botanical and spectral readouts as JSON and returns byte length.
#[no_mangle]
pub extern "C" fn plants_readouts(h: u32) -> i32 {
    with_view_i32(h, |v| v.write_readouts() as i32)
}

/// Pointer to the UTF-8 JSON readout buffer written by `plants_readouts`.
#[no_mangle]
pub extern "C" fn plants_text_ptr(h: u32) -> *const u8 {
    with_view_ptr_u8(h, GardenView::text_ptr)
}

/// Builds the 380–780 nm leaf reflectance/transmittance `simbiguity-plot` chart.
#[no_mangle]
pub extern "C" fn plants_chart_draw(h: u32, width: f64, height: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.draw_chart(width, height);
        OK
    })
}

/// Number of meshes in the last spectrum chart.
#[no_mangle]
pub extern "C" fn plants_chart_mesh_count(h: u32) -> i32 {
    with_view_i32(h, |v| v.chart_meshes.len() as i32)
}

/// Pointer to vertex floats of spectrum chart mesh `id`.
#[no_mangle]
pub extern "C" fn plants_chart_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Float count of spectrum chart mesh `id`.
#[no_mangle]
pub extern "C" fn plants_chart_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to indices of spectrum chart mesh `id`.
#[no_mangle]
pub extern "C" fn plants_chart_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Index count of spectrum chart mesh `id`.
#[no_mangle]
pub extern "C" fn plants_chart_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to command words of the last spectrum chart.
#[no_mangle]
pub extern "C" fn plants_chart_commands_ptr(h: u32) -> *const u32 {
    with_view_ptr_u32(h, |v| v.chart_commands.as_ptr())
}

/// Word count of the last spectrum chart command buffer.
#[no_mangle]
pub extern "C" fn plants_chart_commands_len(h: u32) -> u32 {
    with_view_u32(h, |v| v.chart_commands.len() as u32)
}

/// Pointer to UTF-8 JSON tick labels of the last spectrum chart.
#[no_mangle]
pub extern "C" fn plants_chart_labels_ptr(h: u32) -> *const u8 {
    with_view_ptr_u8(h, |v| v.chart_labels.as_ptr())
}

/// Byte length of the spectrum chart tick labels JSON.
#[no_mangle]
pub extern "C" fn plants_chart_labels_len(h: u32) -> u32 {
    with_view_u32(h, |v| v.chart_labels.len() as u32)
}

/// Computes climate-driven annual growth rings and cross-dates a companion tree into `plants_text_ptr(h)`.
#[no_mangle]
pub extern "C" fn plants_rings_compute(
    h: u32,
    species: u32,
    years: u32,
    drought_start: u32,
    drought_len: u32,
    drought_severity: f64,
    sample_offset: u32,
    seed: u32,
) -> i32 {
    let Some(sp) = species_from_code(species) else {
        return fail_static(ERR_PARAM, "species code must be 0..=6");
    };
    with_view(h, ERR_HANDLE, |v| {
        v.compute_rings(
            sp,
            years,
            drought_start,
            drought_len,
            drought_severity,
            sample_offset,
            u64::from(seed),
        )
        .map_or_else(fail_plant_error, |len| len as i32)
    })
}

/// Bakes a `size × size` RGBA8 end-grain disc for the latest growth rings into `plants_rings_pixels_ptr(h)`.
#[no_mangle]
pub extern "C" fn plants_rings_bake_end_grain(h: u32, size: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.bake_end_grain(size)
            .map_or_else(fail_plant_error, |len| len as i32)
    })
}

/// Bakes a `size × size` RGBA8 sawn plank texture from the latest growth rings into `plants_rings_pixels_ptr(h)`.
#[no_mangle]
pub extern "C" fn plants_rings_bake_plank(h: u32, size: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.bake_plank(size)
            .map_or_else(fail_plant_error, |len| len as i32)
    })
}

/// Pointer to the latest baked RGBA8 growth-ring image buffer (end grain or plank).
#[no_mangle]
pub extern "C" fn plants_rings_pixels_ptr(h: u32) -> *const u8 {
    with_view_ptr_u8(h, |v| v.rings_pixels_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the WASM ABI version and numeric code decoders for scenes,
    /// competition modes, and all six plant species.
    #[test]
    fn abi_and_preset_codes_round_trip() {
        assert_eq!(plants_abi_version(), ABI_VERSION);
        assert_eq!(SceneKind::from_code(0), Some(SceneKind::FieldOak));
        assert_eq!(SceneKind::from_code(1), Some(SceneKind::CrowdedStand));
        assert_eq!(SceneKind::from_code(2), Some(SceneKind::BirchSeasons));
        assert_eq!(SceneKind::from_code(3), Some(SceneKind::AutumnMaple));
        assert_eq!(SceneKind::from_code(4), Some(SceneKind::BirchBreeze));
        assert_eq!(SceneKind::from_code(5), Some(SceneKind::StormSapling));
        assert_eq!(SceneKind::from_code(6), Some(SceneKind::MeadowGusts));
        assert_eq!(SceneKind::from_code(7), Some(SceneKind::AutumnFall));
        assert_eq!(SceneKind::from_code(8), Some(SceneKind::SamaraDispersal));
        assert_eq!(SceneKind::from_code(9), Some(SceneKind::RootTaproot));
        assert_eq!(SceneKind::from_code(10), Some(SceneKind::RootHydrotropism));
        assert_eq!(SceneKind::from_code(11), Some(SceneKind::RootDrought));
        assert_eq!(SceneKind::from_code(12), Some(SceneKind::RootCompetition));
        assert_eq!(SceneKind::from_code(13), None);

        assert_eq!(FallMode::from_code(0), Some(FallMode::Mixed));
        assert_eq!(FallMode::from_code(1), Some(FallMode::Leaves));
        assert_eq!(FallMode::from_code(2), Some(FallMode::Samaras));
        assert_eq!(FallMode::from_code(3), Some(FallMode::Compare));
        assert_eq!(FallMode::from_code(4), None);

        assert_eq!(ProbeKind::from_code(0), Some(ProbeKind::LightLeaf));
        assert_eq!(ProbeKind::from_code(1), Some(ProbeKind::HeavyLeaf));
        assert_eq!(ProbeKind::from_code(2), Some(ProbeKind::Samara));
        assert_eq!(ProbeKind::from_code(3), Some(ProbeKind::Compare));
        assert_eq!(ProbeKind::from_code(4), None);

        assert_eq!(RootMode::from_code(0), Some(RootMode::Taproot));
        assert_eq!(RootMode::from_code(1), Some(RootMode::Hydrotropism));
        assert_eq!(RootMode::from_code(2), Some(RootMode::Drought));
        assert_eq!(RootMode::from_code(3), Some(RootMode::Competition));
        assert_eq!(RootMode::from_code(4), None);

        assert_eq!(CompetitionMode::from_code(0), Some(CompetitionMode::Alone));
        assert_eq!(CompetitionMode::from_code(1), Some(CompetitionMode::Pair));
        assert_eq!(CompetitionMode::from_code(2), Some(CompetitionMode::Stand));
        assert_eq!(CompetitionMode::from_code(9), None);

        for code in 0..=6 {
            assert!(species_from_code(code).is_some());
        }
        assert!(species_from_code(7).is_none());
    }

    /// Verifies `GardenView` builds 3D meshes, encodes draw commands, plots the
    /// leaf spectrum chart, formats readouts, and preserves wood meshes on
    /// seasonal scrubs.
    #[test]
    fn garden_view_lifecycle_encode_chart_and_readouts() {
        let mut view = GardenView::new(SceneKind::FieldOak, u32::MAX, 12, 42).expect("view");
        assert!(view.scene.meshes.len() >= 4);
        let words = view.encode(640, 400);
        assert!(words > 2);

        view.draw_chart(300.0, 150.0);
        assert!(!view.chart_meshes.is_empty());
        assert!(view.chart_commands.len() > 2);
        assert!(view.chart_labels.starts_with('['));

        let len = view.write_readouts();
        assert!(len > 20);
        let prev_v = view.mesh_version;
        view.set_season(286.0, 8.0).expect("season");
        assert_eq!(view.mesh_version, prev_v, "season scrub keeps wood meshes");
        view.set_sun_hour(16.0).expect("sun hour");
        assert!(view.set_sun_hour(25.0).is_err());

        view.grow_year().expect("grow year");
        assert!(view.mesh_version > prev_v);
        view.set_competition(CompetitionMode::Stand).expect("stand");
        view.set_species(simbiguity_plants::SpeciesKind::Maple)
            .expect("maple");
        view.set_age(8).expect("age");
        assert_eq!(view.plant.age_years(), 8);

        assert!(!meshes::build_tree_wood_mesh(view.plant.branches())
            .vertices
            .is_empty());
        assert!(!meshes::build_leaf_blade_mesh().vertices.is_empty());
        assert!(!meshes::build_ground_mesh(40.0).vertices.is_empty());
        assert!(!meshes::build_sun_marker_mesh().vertices.is_empty());
    }

    /// Verifies the `extern "C"` `plants_*` WASM exports handle valid handles
    /// end-to-end and report structured errors on invalid handles or codes.
    #[test]
    fn extern_c_exports_handle_valid_and_invalid_handles() {
        assert_eq!(plants_new(99, 0, 5, 1), 0);
        assert!(plants_last_error_len() > 0);
        assert!(plants_free(0) < 0);
        assert!(plants_grow_year(9999) < 0);

        let h = plants_new(0, 0, 6, 42);
        assert!(h > 0);
        assert!(plants_mesh_count(h) >= 4);
        assert!(plants_mesh_version(h) >= 1);
        assert!(plants_mesh_vertices_len(h, 0) > 0);
        assert!(plants_mesh_indices_len(h, 0) > 0);
        assert!(plants_encode(h, 320, 200) > 2);
        assert!(plants_readouts(h) > 10);
        assert_eq!(plants_chart_draw(h, 240.0, 120.0), OK);
        assert!(plants_chart_mesh_count(h) > 0);
        assert!(plants_chart_commands_len(h) > 2);
        assert!(plants_chart_labels_len(h) > 2);
        assert_eq!(plants_orbit(h, 0.2, 0.1), OK);
        assert_eq!(plants_zoom(h, 0.9), OK);
        assert_eq!(plants_set_season(h, 185.0, 22.0), OK);
        assert_eq!(plants_set_sun_hour(h, 14.0), OK);
        assert_eq!(plants_set_wind(h, 12.0), OK);
        assert_eq!(plants_step_wind(h, 0.05), OK);
        assert!(plants_set_wind(h, -1.0) < 0);
        assert!(plants_step_wind(h, 5.0) < 0);
        assert_eq!(plants_set_wind(h, 0.0), OK);
        assert!(plants_set_species(h, 99) < 0);
        assert!(plants_set_competition(h, 99) < 0);
        assert_eq!(plants_free(h), OK);
        assert!(plants_free(h) < 0);
    }

    /// Exercises `plants_set_age`, `plants_last_error_ptr`, and all mesh,
    /// command, readout, and chart buffer pointer/length C ABI exports on valid
    /// and out-of-range inputs.
    #[test]
    fn extern_c_buffer_pointers_and_set_age_work() {
        assert_eq!(plants_new(99, 0, 5, 1), 0);
        let err_len = plants_last_error_len() as usize;
        assert!(err_len > 0);
        let err_ptr = plants_last_error_ptr();
        assert!(!err_ptr.is_null());
        let err_msg = unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(err_ptr, err_len)).expect("utf8")
        };
        assert!(err_msg.contains("scene kind"));

        assert_eq!(plants_set_age(0, 5), ERR_HANDLE);
        assert!(plants_commands_ptr(0).is_null());
        assert!(plants_text_ptr(0).is_null());
        assert!(plants_chart_commands_ptr(0).is_null());
        assert!(plants_chart_labels_ptr(0).is_null());

        let h = plants_new(0, 0, 4, 42);
        assert!(h > 0);
        assert_eq!(plants_set_age(h, 5), OK);
        assert_eq!(plants_set_age(h, 0), OK);

        assert!(!plants_mesh_vertices_ptr(h, 0).is_null());
        assert!(plants_mesh_vertices_ptr(h, 999).is_null());
        assert!(!plants_mesh_indices_ptr(h, 0).is_null());
        assert!(plants_mesh_indices_ptr(h, 999).is_null());

        assert!(plants_encode(h, 160, 100) > 2);
        assert!(!plants_commands_ptr(h).is_null());

        let readout_len = plants_readouts(h);
        assert!(readout_len > 10);
        let text_ptr = plants_text_ptr(h);
        assert!(!text_ptr.is_null());
        let json = unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(text_ptr, readout_len as usize))
                .expect("utf8")
        };
        assert!(json.contains("\"scene\""));

        assert_eq!(plants_chart_draw(h, 240.0, 120.0), OK);
        assert!(!plants_chart_mesh_vertices_ptr(h, 0).is_null());
        assert!(plants_chart_mesh_vertices_ptr(h, 999).is_null());
        assert!(plants_chart_mesh_vertices_len(h, 0) > 0);
        assert_eq!(plants_chart_mesh_vertices_len(h, 999), 0);
        assert!(!plants_chart_mesh_indices_ptr(h, 0).is_null());
        assert!(plants_chart_mesh_indices_ptr(h, 999).is_null());
        assert!(plants_chart_mesh_indices_len(h, 0) > 0);
        assert_eq!(plants_chart_mesh_indices_len(h, 999), 0);
        assert!(!plants_chart_commands_ptr(h).is_null());
        let labels_len = plants_chart_labels_len(h) as usize;
        assert!(labels_len > 2);
        let labels_ptr = plants_chart_labels_ptr(h);
        assert!(!labels_ptr.is_null());
        let labels = unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(labels_ptr, labels_len)).expect("utf8")
        };
        assert!(labels.starts_with('['));

        assert_eq!(plants_free(h), OK);
    }

    /// Verifies wind scenes (`BirchBreeze`, `StormSapling`, `MeadowGusts`),
    /// storm oak-vs-sapling bending contrast, grass tuft mesh generation,
    /// `WoodRig` deformation, and still-air zero-bend reset.
    #[test]
    fn wind_scenes_storm_contrast_and_still_air_reset() {
        let mut storm =
            GardenView::new(SceneKind::StormSapling, u32::MAX, 0, 42).expect("storm view");
        storm.step_wind(0.25).expect("step storm");
        let len = storm.write_readouts();
        let json = unsafe {
            let bytes = core::slice::from_raw_parts(storm.text_ptr(), len);
            std::str::from_utf8(bytes).expect("utf8").to_string()
        };
        assert!(json.contains("\"scene\":\"storm-sapling\""));
        assert!(json.contains("\"windSpeedMs\":24.0"));
        assert!(!json.contains("\"saplingBendDeg\":null"));
        assert!(storm.scene.grass.is_some());

        // Still air resets branch and grass bend to zero immediately.
        storm.set_wind_speed(0.0).expect("calm");
        let len2 = storm.write_readouts();
        let calm_json = unsafe {
            let bytes = core::slice::from_raw_parts(storm.text_ptr(), len2);
            std::str::from_utf8(bytes).expect("utf8").to_string()
        };
        assert!(calm_json.contains("\"windSpeedMs\":0.0"));
        assert!(calm_json.contains("\"maxBendDeg\":0.0"));
        assert!(calm_json.contains("\"grassMeanBend\":0.00"));

        let mut meadow =
            GardenView::new(SceneKind::MeadowGusts, u32::MAX, 0, 42).expect("meadow view");
        assert!(meadow.encode(320, 200) > 2);
        let mut breeze =
            GardenView::new(SceneKind::BirchBreeze, u32::MAX, 0, 42).expect("breeze view");
        assert!(breeze.encode(320, 200) > 2);
        assert!(!simbiguity_render::meadow::build_blade_clump_mesh(9, 3)
            .vertices
            .is_empty());

        // Exercise WoodRig::deform_into directly via build_tree_wood_rig.
        let (mut wood_mesh, rig) = meshes::build_tree_wood_rig(breeze.plant.branches());
        let mut modes = simbiguity_plants::BranchModes::from_plant(
            &breeze.plant,
            simbiguity_plants::WoodProperties::for_species(simbiguity_plants::SpeciesKind::Birch),
        )
        .expect("birch modes");
        modes.step(0.1, |_| simbiguity_math::Vec3::new(12.0, 0.0, 0.0));
        let before = wood_mesh.vertices.clone();
        rig.deform_into(modes.transforms(), &mut wood_mesh.vertices);
        assert_ne!(wood_mesh.vertices, before);
    }

    /// Verifies autumn-fall (7) and samara-dispersal (8) C ABI exports, batch
    /// instance buffers, single-drop trajectory probes, and non-fall isolation.
    #[test]
    fn fall_scenes_c_abi_and_probe_trajectories() {
        // Non-fall scene 0 keeps fall subsystem completely inactive.
        let h0 = plants_new(0, u32::MAX, 10, 42);
        assert!(h0 > 0);
        assert_eq!(plants_fall_instance_count(h0), 0);
        assert_eq!(plants_fall_instances_len(h0), 0);
        assert_eq!(plants_fall_trajectory_len(h0), 0);
        assert_eq!(plants_free(h0), OK);

        // Scene 7 (autumn-fall): mixed leaves + samaras, compare probe.
        let h7 = plants_new(7, u32::MAX, 12, 42);
        assert!(h7 > 0);
        assert!(plants_fall_instance_count(h7) > 50);
        assert_eq!(
            plants_fall_instances_len(h7),
            plants_fall_instance_count(h7) * 12
        );
        assert!(!plants_fall_instances_ptr(h7).is_null());
        assert!(plants_fall_trajectory_len(h7) >= 8);
        assert!(!plants_fall_trajectory_ptr(h7).is_null());

        assert_eq!(plants_fall_step(h7, 0.1), OK);
        assert!(plants_fall_step(h7, -1.0) < 0);
        assert_eq!(plants_fall_set_mode(h7, 3), OK);
        assert!(plants_fall_set_mode(h7, 99) < 0);
        assert_eq!(plants_fall_drop_single(h7, 0), OK);
        assert_eq!(plants_fall_drop_single(h7, 1), OK);
        assert_eq!(plants_fall_drop_single(h7, 2), OK);
        assert!(plants_fall_drop_single(h7, 99) < 0);

        let rlen = plants_readouts(h7) as usize;
        assert!(rlen > 0);
        let rjson = unsafe {
            let bytes = core::slice::from_raw_parts(plants_text_ptr(h7), rlen);
            std::str::from_utf8(bytes).expect("utf8").to_string()
        };
        assert!(rjson.contains("\"scene\":\"autumn-fall\""));
        assert!(rjson.contains("\"fallActive\":true"));
        assert!(rjson.contains("\"fallMode\":\"compare\""));
        assert!(rjson.contains("\"probeKind\":\"samara\""));
        assert!(plants_encode(h7, 320, 200) > 2);
        assert_eq!(plants_free(h7), OK);

        // Scene 8 (samara-dispersal): spinning samaras only, positive wind drift.
        let h8 = plants_new(8, u32::MAX, 12, 42);
        assert!(h8 > 0);
        assert!(plants_fall_instance_count(h8) > 50);
        assert_eq!(plants_fall_step(h8, 0.25), OK);
        assert!(plants_encode(h8, 320, 200) > 2);
        assert_eq!(plants_free(h8), OK);

        // Exercise GardenView fall methods and sculpted single-leaf / samara meshes directly.
        assert!(!meshes::build_single_leaf_mesh().vertices.is_empty());
        assert!(!meshes::build_samara_mesh().vertices.is_empty());
        let mut view = GardenView::new(SceneKind::AutumnFall, u32::MAX, 12, 42).expect("fall view");
        view.step_fall(0.1).expect("step fall");
        view.set_fall_mode(FallMode::Compare);
        view.drop_single(ProbeKind::Samara);
        assert!(view.fall_instance_count() > 0);
        assert_eq!(view.fall_instances_len(), view.fall_instance_count() * 12);
        assert!(!view.fall_instances_ptr().is_null());
        assert!(view.fall_trajectory_len() >= 8);
        assert!(!view.fall_trajectory_ptr().is_null());
    }

    /// Exercises the 4 root scenes (`RootTaproot`, `RootHydrotropism`,
    /// `RootDrought`, `RootCompetition`) and all 9 `plants_*` root/soil C ABI exports.
    #[test]
    fn root_scenes_and_extern_c_soil_exports_work() {
        let h_tap = plants_new(9, u32::MAX, 0, 42);
        assert!(h_tap > 0);
        let dims = plants_soil_dims(h_tap);
        let nx = (dims >> 16) as usize;
        let ny = (dims & 0xffff) as usize;
        assert_eq!(nx, roots_sim::SOIL_NX);
        assert_eq!(ny, roots_sim::SOIL_NY);
        assert_eq!(plants_soil_moisture_len(h_tap) as usize, nx * ny);
        assert!(!plants_soil_moisture_ptr(h_tap).is_null());
        assert!(plants_root_segments_len(h_tap) >= 8);
        assert!(!plants_root_segments_ptr(h_tap).is_null());

        assert_eq!(plants_step_roots(h_tap, 5.0), OK);
        assert!(plants_step_roots(h_tap, -1.0) < 0);
        assert_eq!(plants_water_soil(h_tap, 0.75, 0.35, 1.2), OK);
        assert!(plants_water_soil(h_tap, f64::NAN, 0.3, 1.0) < 0);
        assert_eq!(plants_set_drought(h_tap, 0.95), OK);
        assert!(plants_set_drought(h_tap, 1.5) < 0);
        assert_eq!(plants_reset_roots(h_tap, 1), OK);
        assert!(plants_reset_roots(h_tap, 99) < 0);
        assert_eq!(plants_free(h_tap), OK);

        // Verify all 4 coupled root presets produce expected physical readouts.
        let hydro = GardenView::new(SceneKind::RootHydrotropism, u32::MAX, 0, 42).expect("hydro");
        assert!(hydro.roots.readouts().centroid_shift_cm > 0.0);

        let mut drought =
            GardenView::new(SceneKind::RootDrought, u32::MAX, 0, 42).expect("drought");
        assert!(drought.roots.wilting_fraction() > 0.9);
        assert!(drought.roots.readouts().mean_potential_mpa <= -1.4);
        assert_eq!(
            drought.soil_dims(),
            ((roots_sim::SOIL_NX as u32) << 16) | (roots_sim::SOIL_NY as u32)
        );
        drought.water_soil(0.5, 0.3, 2.0).expect("water drought");
        assert!(drought.roots.readouts().drought_level < 0.95);
        drought.roots.set_drought(0.25).expect("roots set_drought");
        drought.roots.step_days(2.0).expect("roots step_days");
        drought.set_drought(0.1).expect("view set_drought");
        drought.step_roots(3.0).expect("view step_roots");
        drought
            .reset_roots(RootMode::Taproot)
            .expect("view reset_roots");
        assert_eq!(drought.roots.readouts().mode_slug, "taproot");

        let comp = GardenView::new(SceneKind::RootCompetition, u32::MAX, 0, 42).expect("comp");
        assert_eq!(comp.roots.readouts().competing_plants, 2);
        assert!(comp.roots.root_segments_f32.len() >= 16);
    }

    /// Exercises the `plants_rings_*` C ABI exports (`compute`, `bake_end_grain`,
    /// `bake_plank`, `pixels_ptr`) across valid inputs, all species, and error
    /// codes for bad handles, species, year counts, and non-finite severity.
    #[test]
    fn extern_c_rings_compute_and_bake_exports_work() {
        assert_eq!(
            plants_rings_compute(0, 0, 100, 40, 10, 0.85, 24, 42),
            ERR_HANDLE
        );
        assert_eq!(plants_rings_bake_end_grain(0, 32), ERR_HANDLE);
        assert_eq!(plants_rings_bake_plank(0, 32), ERR_HANDLE);
        assert!(plants_rings_pixels_ptr(0).is_null());

        let h = plants_new(0, 0, 1, 42);
        assert!(h > 0);
        assert!(plants_rings_compute(h, 99, 100, 40, 10, 0.85, 24, 42) < 0);
        assert!(plants_rings_compute(h, 0, 5, 40, 10, 0.85, 24, 42) < 0);
        assert!(plants_rings_compute(h, 0, 100, 40, 10, f64::NAN, 24, 42) < 0);

        for sp in 0..=5 {
            let len = plants_rings_compute(h, sp, 100, 40, 10, 0.85, 24, 42);
            assert!(len > 100, "species {sp} JSON len {len}");
        }
        let len = plants_rings_compute(h, 0, 100, 40, 10, 0.85, 24, 42);
        let json = unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(
                plants_text_ptr(h),
                len as usize,
            ))
            .expect("utf8")
        };
        assert!(json.contains("\"species\":\"oak\""));
        assert!(json.contains("\"years\":100"));
        assert!(json.contains("\"offsetError\":0"));

        let eg_len = plants_rings_bake_end_grain(h, 32);
        assert_eq!(eg_len, 32 * 32 * 4);
        assert!(!plants_rings_pixels_ptr(h).is_null());

        let pl_len = plants_rings_bake_plank(h, 32);
        assert_eq!(pl_len, 32 * 32 * 4);
        assert!(!plants_rings_pixels_ptr(h).is_null());

        assert_eq!(plants_free(h), OK);

        // Exercise GardenView::compute_rings, bake_end_grain, bake_plank, and rings_pixels_ptr directly.
        let mut view = GardenView::new(SceneKind::FieldOak, 0, 1, 42).expect("view");
        let direct_len = view
            .compute_rings(
                simbiguity_plants::SpeciesKind::Oak,
                100,
                40,
                10,
                0.85,
                24,
                42,
            )
            .expect("compute_rings");
        assert!(direct_len > 100);
        assert_eq!(view.bake_end_grain(32).expect("end grain"), 32 * 32 * 4);
        assert!(!view.rings_pixels_ptr().is_null());
        assert_eq!(view.bake_plank(32).expect("plank"), 32 * 32 * 4);
        assert!(!view.rings_pixels_ptr().is_null());
    }
}

#[cfg(test)]
mod forest_tests;
#[cfg(test)]
mod meadow_tests;
#[cfg(test)]
mod native_wasm_tests;
