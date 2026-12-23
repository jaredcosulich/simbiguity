//! The weather demo's browser bridge: the window room with a day of
//! weather outside ([`crate::weather_scene`]).
//!
//! Exports (`render_weather_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.
//! `render_weather_set` moves the clock or changes the sky (the day is re-run from
//! midnight, so the same settings always give the same weather), and
//! `render_weather_tick` moves the curtain and the drops on the glass in real time.

use std::boxed::Box;

use simbiguity_render::OrbitCamera;

#[cfg(test)]
use crate::status::ERR_HANDLE;
use crate::status::{fail, BridgeSlot, ViewTable, ERR_INDEX, OK};
use crate::weather_scene::WeatherSettings;
pub use crate::weather_sky::{
    build_weather_sky_ibl, cloud_layer_from_weather, cloud_type_for_weather, outdoor_ev100,
    CLEAR_SKY_THRESHOLD,
};
pub use crate::weather_view::{
    WeatherView, WeatherViewMode, WX_CLOUD_INFO_COUNT, WX_READOUT_COUNT,
};
#[cfg(test)]
use simbiguity_render::clouds::CloudType;

type Slot = (
    WeatherView,
    [f64; WX_READOUT_COUNT],
    [f64; WX_CLOUD_INFO_COUNT],
);

impl BridgeSlot for Slot {
    fn scene(&self) -> &simbiguity_render::Scene {
        &self.0.room.scene
    }
    fn camera_mut(&mut self) -> Option<&mut OrbitCamera> {
        Some(&mut self.0.camera)
    }
    fn encode_len(&mut self, width: u32, height: u32) -> i32 {
        self.0.encode(width, height).len() as i32
    }
    fn commands_ptr(&self) -> *const u32 {
        self.0.out.words().as_ptr()
    }
    fn fill_readouts(&mut self) -> i32 {
        self.1 = self.0.readouts();
        WX_READOUT_COUNT as i32
    }
    fn readouts_ptr(&self) -> *const f64 {
        self.1.as_ptr()
    }
    fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
        self
    }
}

thread_local! {
    static VIEWS: ViewTable = const { ViewTable::new("weather") };
}

fn with_slot(h: u32, f: &mut dyn FnMut(&mut Slot) -> i32) -> i32 {
    VIEWS.with(|t| {
        t.with_slot(
            h,
            &mut |slot| match slot.as_any_mut().downcast_mut::<Slot>() {
                Some(s) => f(s),
                None => OK,
            },
        )
    })
}

fn settings(place: u32, date: u32, hour: f64, facing: u32, sky: u32, seed: u32) -> WeatherSettings {
    WeatherSettings {
        place: place as usize,
        date: date as usize,
        hour,
        facing: facing as usize,
        sky: sky as usize,
        seed,
    }
}

/// A new weather view: place, date, local mean time in hours, window
/// facing, sky (an index into [`crate::weather_scene::SKIES`]) and seed.
/// Out-of-range indices are clamped. Returns its handle (never `0`).
#[no_mangle]
pub extern "C" fn render_weather_new(
    place: u32,
    date: u32,
    hour: f64,
    facing: u32,
    sky: u32,
    seed: u32,
) -> i32 {
    match WeatherView::new(settings(place, date, hour, facing, sky, seed)) {
        Ok(v) => VIEWS.with(|t| {
            t.push(Box::new((
                v,
                [0.0; WX_READOUT_COUNT],
                [0.0; WX_CLOUD_INFO_COUNT],
            )))
        }),
        Err(e) => fail(ERR_INDEX, e),
    }
}

/// Re-runs view `h`'s day for new settings (as [`render_weather_new`]).
#[no_mangle]
pub extern "C" fn render_weather_set(
    h: u32,
    place: u32,
    date: u32,
    hour: f64,
    facing: u32,
    sky: u32,
    seed: u32,
) -> i32 {
    let s = settings(place, date, hour, facing, sky, seed);
    with_slot(h, &mut |slot| match slot.0.set(s) {
        Ok(()) => OK,
        Err(e) => fail(ERR_INDEX, e),
    })
}

/// Moves the curtain and drops on by `dt` seconds of real time.
#[no_mangle]
pub extern "C" fn render_weather_tick(h: u32, dt: f64) -> i32 {
    with_slot(h, &mut |slot| {
        slot.0.tick(dt);
        OK
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_weather_free(h: u32) -> i32 {
    VIEWS.with(|t| t.free(h))
}

/// Encodes a frame; returns its word count (words at `render_weather_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_weather_encode(h: u32, width: u32, height: u32) -> i32 {
    VIEWS.with(|t| t.encode(h, width, height))
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_weather_commands_ptr(h: u32) -> *const u32 {
    VIEWS.with(|t| t.commands_ptr(h))
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_weather_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    VIEWS.with(|t| t.orbit(h, d_yaw_deg, d_pitch_deg))
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_weather_zoom(h: u32, factor: f64) -> i32 {
    VIEWS.with(|t| t.zoom(h, factor))
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_weather_readouts(h: u32) -> i32 {
    VIEWS.with(|t| t.readouts(h))
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_weather_readouts_ptr(h: u32) -> *const f64 {
    VIEWS.with(|t| t.readouts_ptr(h))
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_count(h: u32) -> i32 {
    VIEWS.with(|t| t.mesh_count(h))
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_weather_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 0)).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_vertices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 0))
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_weather_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 2)).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_indices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 2))
}

/// Switches view `h` between Room (`0`), Sky (`1`), and In cloud (`2`).
#[no_mangle]
pub extern "C" fn render_weather_set_view(h: u32, view: u32) -> i32 {
    with_slot(h, &mut |slot| {
        slot.0.set_view(WeatherViewMode::from_u32(view));
        OK
    })
}

/// Moves the outdoor camera of view `h` to `altitude_m` metres (for flying
/// up through the LCL cloud base into a cloud).
#[no_mangle]
pub extern "C" fn render_weather_set_altitude(h: u32, altitude_m: f64) -> i32 {
    with_slot(h, &mut |slot| {
        slot.0.set_altitude(altitude_m);
        OK
    })
}

/// Side length (voxels per axis) of view `h`'s 3D cloud noise volume.
#[no_mangle]
pub extern "C" fn render_weather_cloud_volume_size(h: u32) -> i32 {
    with_slot(h, &mut |slot| slot.0.cloud_volume.size as i32)
}

/// Pointer to view `h`'s 3D R8 cloud noise volume bytes (`size³` bytes).
#[no_mangle]
pub extern "C" fn render_weather_cloud_volume_ptr(h: u32) -> *const u8 {
    VIEWS
        .with(|t| {
            t.with_any_ptr(h, &mut |any| match any.downcast_mut::<Slot>() {
                Some(slot) => slot.0.cloud_volume.data.as_ptr().cast(),
                None => core::ptr::null(),
            })
        })
        .cast()
}

/// Byte length of view `h`'s 3D cloud noise volume (`size³`).
#[no_mangle]
pub extern "C" fn render_weather_cloud_volume_len(h: u32) -> i32 {
    with_slot(h, &mut |slot| slot.0.cloud_volume.data.len() as i32)
}

/// Fills view `h`'s cloud-info buffer (`[base_m, top_m, cover, kind, exact_lcl_m]`);
/// returns its length.
#[no_mangle]
pub extern "C" fn render_weather_cloud_info(h: u32) -> i32 {
    with_slot(h, &mut |slot| {
        slot.2 = slot.0.cloud_info();
        WX_CLOUD_INFO_COUNT as i32
    })
}

/// Pointer to view `h`'s cloud-info buffer.
#[no_mangle]
pub extern "C" fn render_weather_cloud_info_ptr(h: u32) -> *const f64 {
    VIEWS
        .with(|t| {
            t.with_any_ptr(h, &mut |any| match any.downcast_mut::<Slot>() {
                Some(slot) => slot.2.as_ptr().cast(),
                None => core::ptr::null(),
            })
        })
        .cast()
}

#[cfg(test)]
mod tests {
    use simbiguity_math::Vec3;
    use simbiguity_render::clouds::{CloudLayer, CLOUD_VOLUME_SIZE};

    use crate::weather_scene::outdoors;

    use super::*;

    fn readouts(h: u32) -> [f64; WX_READOUT_COUNT] {
        assert_eq!(render_weather_readouts(h), WX_READOUT_COUNT as i32);
        let mut r = [0.0; WX_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is WX_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_weather_readouts_ptr(h), WX_READOUT_COUNT)
        });
        r
    }

    /// In the 9 pm storm's westerly the wind pours in through a west window
    /// and pushes the curtain into the room (−x); the same moment with the
    /// window facing east is far calmer inside, because it is on the
    /// sheltered side.
    #[test]
    fn the_storm_blows_in_through_a_west_window() {
        let storm = |facing: usize| {
            WeatherView::new(WeatherSettings {
                sky: 3,
                hour: 21.0,
                facing,
                ..WeatherSettings::default()
            })
            .unwrap()
            .room_wind_now()
        };
        let west = storm(3);
        let east = storm(1);
        assert!(west.x < -1.0, "west window wind {west:?}");
        assert!(west.x.abs() > east.x.abs());
    }

    /// The page's whole life through the exports: make the room, tick the
    /// curtain, draw, move the clock, orbit and zoom, free it, and find
    /// the handle gone after.
    #[test]
    fn a_view_ticks_draws_and_frees() {
        let h = render_weather_new(0, 1, 9.0, 3, 0, 7);
        assert!(h > 0);
        let h = h as u32;
        assert_eq!(render_weather_tick(h, 0.05), OK);
        assert!(render_weather_encode(h, 320, 200) > 0);
        assert!(!render_weather_commands_ptr(h).is_null());
        assert_eq!(render_weather_set(h, 0, 1, 21.0, 3, 3, 7), OK);
        assert_eq!(render_weather_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_weather_zoom(h, 0.9), OK);
        assert!(render_weather_mesh_count(h) > 0);
        assert_eq!(render_weather_mesh_indices_len(h, 9999), ERR_INDEX);
        assert_eq!(render_weather_free(h), OK);
        assert_eq!(render_weather_free(h), ERR_HANDLE);
        assert_eq!(render_weather_tick(h, 0.05), ERR_HANDLE);
    }

    /// The storm script read through the exports at 9 pm: overcast, 12
    /// mm/h of rain, a westerly, the daylight a quarter of clear, and
    /// drops of about 1.5 mm falling at about 5.5 m/s.
    #[test]
    fn readouts_report_the_storm() {
        let h = render_weather_new(0, 1, 21.0, 3, 3, 7) as u32;
        let r = readouts(h);
        assert!((r[0] - 1.0).abs() < 1e-9, "{r:?}");
        assert!((r[1] - 12.0).abs() < 1e-9);
        assert!((r[3] - 270.0).abs() < 1e-6);
        assert!((r[12] - 0.25).abs() < 1e-9);
        assert!(r[15] > 1.3 && r[15] < 1.8);
        assert!(r[16] > 5.0 && r[16] < 6.5);
        assert_eq!(render_weather_free(h), OK);
    }

    /// The same settings give the same weather however the page got there:
    /// jumping straight to 4 pm matches going via 9 am.
    #[test]
    fn the_day_is_the_same_however_you_reach_the_hour() {
        let a = render_weather_new(0, 1, 16.0, 3, 0, 7) as u32;
        let b = render_weather_new(0, 1, 9.0, 3, 0, 7) as u32;
        assert_eq!(render_weather_set(b, 0, 1, 16.0, 3, 0, 7), OK);
        let (ra, rb) = (readouts(a), readouts(b));
        // Every reading but the live gust (which runs in real time).
        for i in (0..WX_READOUT_COUNT).filter(|i| *i != 4) {
            assert_eq!(ra[i].to_bits(), rb[i].to_bits(), "reading {i}");
        }
        assert_eq!(render_weather_free(a), OK);
        assert_eq!(render_weather_free(b), OK);
    }

    /// The page uploads the room's meshes (walls, curtain, rain on the
    /// glass) by reading them straight out of WASM linear memory. After a
    /// tick has moved the curtain and drops, each mesh read through the
    /// pointer and length exports must be exactly the mesh the view holds
    /// now, its floats must come in whole vertices (six: position and
    /// normal), and every index must name a vertex that exists. A mesh or
    /// view that is not there gives `ERR_INDEX`/`ERR_HANDLE` and a null
    /// pointer instead of an address.
    #[test]
    fn mesh_buffers_read_through_linear_memory_match_the_scene() {
        let h = render_weather_new(0, 1, 21.0, 3, 3, 7) as u32;
        assert_eq!(render_weather_tick(h, 0.05), OK);
        let count = render_weather_mesh_count(h);
        assert!(count > 0);
        for i in 0..count as u32 {
            let nv = render_weather_mesh_vertices_len(h, i) as usize;
            let ni = render_weather_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `nv` floats and
            // `ni` indices, as the length exports just reported.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_weather_mesh_vertices_ptr(h, i), nv),
                    core::slice::from_raw_parts(render_weather_mesh_indices_ptr(h, i), ni),
                )
            };
            let stride = simbiguity_render::mesh::VERTEX_STRIDE;
            assert_eq!(nv % stride, 0, "mesh {i}");
            assert_eq!(ni % 3, 0, "mesh {i}");
            assert!(idx.iter().all(|&k| (k as usize) < nv / stride), "mesh {i}");
            VIEWS.with(|t| {
                t.with_slot(h, &mut |s| {
                    let m = &s.scene().meshes[i as usize];
                    assert_eq!(verts, m.vertices.as_slice(), "mesh {i}");
                    assert_eq!(idx, m.indices.as_slice(), "mesh {i}");
                    OK
                })
            });
        }
        assert_eq!(render_weather_mesh_vertices_len(h, 9999), ERR_INDEX);
        assert!(render_weather_mesh_vertices_ptr(h, 9999).is_null());
        assert!(render_weather_mesh_indices_ptr(h, 9999).is_null());
        assert_eq!(render_weather_free(h), OK);
        assert_eq!(render_weather_mesh_vertices_len(h, 0), ERR_HANDLE);
        assert!(render_weather_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_weather_mesh_indices_ptr(h, 0).is_null());
    }

    /// Weather state picks the expected Schneider–Vos cloud type: clear/scattered
    /// afternoons produce cumulus, humid full overcast produces stratus, broken
    /// decks produce stratocumulus, and windy/rainy storms produce cumulonimbus.
    #[test]
    fn cloud_type_and_layer_map_from_weather() {
        let out_clear = outdoors(WeatherSettings {
            sky: 1,
            hour: 15.0,
            ..WeatherSettings::default()
        })
        .unwrap();
        let clear_layer = cloud_layer_from_weather(&out_clear.weather, &out_clear.sky, 270.0, 0.0);
        assert_eq!(clear_layer.cover, 0.0);
        assert!(!clear_layer.is_active());

        let out_overcast = outdoors(WeatherSettings {
            sky: 2,
            hour: 15.0,
            ..WeatherSettings::default()
        })
        .unwrap();
        let ov_layer =
            cloud_layer_from_weather(&out_overcast.weather, &out_overcast.sky, 270.0, 0.0);
        assert!(ov_layer.is_active());
        assert!(matches!(
            ov_layer.kind,
            CloudType::Stratus | CloudType::Stratocumulus
        ));

        let out_storm = outdoors(WeatherSettings {
            sky: 3,
            hour: 21.0,
            ..WeatherSettings::default()
        })
        .unwrap();
        assert_eq!(
            cloud_type_for_weather(&out_storm.weather),
            CloudType::Cumulonimbus
        );

        let mut dry_afternoon = out_clear.weather;
        dry_afternoon.cloud_cover = 0.45;
        dry_afternoon.temperature_c = 25.0;
        dry_afternoon.dew_point_c = 15.0;
        dry_afternoon.rain_mm_per_h = 0.0;
        let cu_layer = cloud_layer_from_weather(&dry_afternoon, &out_clear.sky, 270.0, 0.0);
        assert_eq!(cu_layer.kind, CloudType::Cumulus);
        assert!((cu_layer.base_m - 1250.0).abs() < 1e-6);
        assert!(cu_layer.top_m > cu_layer.base_m);
    }

    /// Outdoor metering stays bounded across night and bright noon sunlight.
    #[test]
    fn outdoor_ev100_meters_night_and_noon() {
        let night = outdoor_ev100(0.0);
        let noon = outdoor_ev100(90_000.0);
        assert!((-2.0..=15.0).contains(&night));
        assert!(noon > 13.0 && noon <= 15.0);
    }

    /// View switching, altitude flight, 3D cloud volume exports, and cloud-info
    /// readouts work end-to-end through the WASM bridge exports.
    #[test]
    fn cloud_view_altitude_volume_and_info_exports_work() {
        assert_eq!(WeatherViewMode::from_u32(0), WeatherViewMode::Room);
        assert_eq!(WeatherViewMode::from_u32(1), WeatherViewMode::Sky);
        assert_eq!(WeatherViewMode::from_u32(2), WeatherViewMode::Cloud);
        assert_eq!(WeatherViewMode::from_u32(99), WeatherViewMode::Room);

        let h = render_weather_new(0, 1, 13.5, 3, 0, 216) as u32;
        assert_eq!(render_weather_set_view(h, 1), OK);
        assert_eq!(render_weather_set_altitude(h, 1500.0), OK);
        assert_eq!(render_weather_set_view(h, 2), OK);
        assert_eq!(render_weather_set_view(h, 0), OK);

        let size = render_weather_cloud_volume_size(h) as usize;
        let len = render_weather_cloud_volume_len(h) as usize;
        assert_eq!(size, CLOUD_VOLUME_SIZE as usize);
        assert_eq!(len, size * size * size);
        assert!(!render_weather_cloud_volume_ptr(h).is_null());

        assert_eq!(render_weather_cloud_info(h), WX_CLOUD_INFO_COUNT as i32);
        let info = unsafe {
            core::slice::from_raw_parts(render_weather_cloud_info_ptr(h), WX_CLOUD_INFO_COUNT)
        };
        assert!(info[0] >= 150.0 && info[1] > info[0]);
        assert!((0.0..=1.0).contains(&info[2]));
        assert!(info[4] >= 0.0);

        assert_eq!(render_weather_free(h), OK);
        assert_eq!(render_weather_set_view(h, 1), ERR_HANDLE);
        assert_eq!(render_weather_cloud_info(h), ERR_HANDLE);
    }

    /// Direct Rust API check on `WeatherView::set_view`, `set_altitude`, and
    /// `cloud_info`: switching into Sky/Cloud reveals the outdoor meadow,
    /// places the camera inside the LCL layer, and moves vertically on demand.
    #[test]
    fn weather_view_switches_view_altitude_and_reports_cloud_info() {
        let mut view = WeatherView::new(WeatherSettings {
            sky: 0,
            hour: 13.5,
            ..WeatherSettings::default()
        })
        .unwrap();
        let info = view.cloud_info();
        assert!(info[0] >= 150.0 && info[1] > info[0]);
        assert!(info[2] > 0.0);

        view.set_view(WeatherViewMode::Sky);
        assert_eq!(view.view_mode, WeatherViewMode::Sky);
        assert!(view.room.scene.node(view.room.landscape_nodes[0]).visible);

        view.set_altitude(1600.0);
        assert!((view.altitude_m - 1600.0).abs() < 1e-6);
        assert!((view.camera.eye().y - 1600.0).abs() < 1e-4);

        view.set_view(WeatherViewMode::Cloud);
        assert_eq!(view.view_mode, WeatherViewMode::Cloud);
        assert!(view.altitude_m > info[0] && view.altitude_m < info[1]);

        view.set_view(WeatherViewMode::Room);
        assert!(!view.room.scene.node(view.room.landscape_nodes[0]).visible);
    }

    /// Prefiltered sky IBL tracks midday vs sunset vs overcast lighting and
    /// `WeatherView::set_view` / `set` reset temporal cloud history cleanly.
    #[test]
    fn weather_sky_ibl_and_cloud_history_reset_on_mode_change() {
        let mut noon = CloudLayer::cumulus(1250.0, 0.45);
        noon.sun_direction = Vec3::new(0.2, 0.85, 0.48).normalize().unwrap();
        noon.sky_color = [0.14, 0.38, 0.94];
        noon.sky_nits = 4200.0;
        let ibl_noon = crate::weather_sky::build_weather_sky_ibl(&noon, 7);
        assert_eq!(ibl_noon.version, 7);
        let up_noon = ibl_noon.sh.irradiance(Vec3::Y);
        let down_noon = ibl_noon.sh.irradiance(-Vec3::Y);
        assert!(
            up_noon[2] > up_noon[0],
            "noon zenith sky should be bluer than red"
        );
        assert!(
            up_noon[1] > down_noon[1],
            "sky dome should outshine ground bounce"
        );

        let mut sunset = noon;
        sunset.sun_direction = Vec3::new(0.99, 0.04, 0.0).normalize().unwrap();
        sunset.sun_color = [1.0, 0.42, 0.14];
        let ibl_sunset = crate::weather_sky::build_weather_sky_ibl(&sunset, 8);
        let horiz_sunset = ibl_sunset.sh.irradiance(Vec3::X);
        assert!(
            horiz_sunset[0] > horiz_sunset[2],
            "sunset horizon IBL should warm toward orange-red: {horiz_sunset:?}"
        );

        let mut overcast = noon;
        overcast.cover = 1.0;
        let ibl_ov = crate::weather_sky::build_weather_sky_ibl(&overcast, 9);
        let up_ov = ibl_ov.sh.irradiance(Vec3::Y);
        let ov_ratio = up_ov[0] / up_ov[2].max(1e-6);
        let noon_ratio = up_noon[0] / up_noon[2].max(1e-6);
        assert!(
            ov_ratio > noon_ratio,
            "overcast sky IBL should desaturate toward neutral grey: ov={ov_ratio}, noon={noon_ratio}"
        );

        let mut view = WeatherView::new(WeatherSettings {
            sky: 0,
            hour: 13.5,
            ..WeatherSettings::default()
        })
        .unwrap();
        view.set_view(WeatherViewMode::Sky);
        assert!(view.room.scene.sky_ibl.is_some());
        let _ = view.encode(320, 200);
        assert_eq!(view.buf.cloud_history.frame(), 1);
        view.set_view(WeatherViewMode::Cloud);
        assert_eq!(view.buf.cloud_history.frame(), 0);
    }
}
