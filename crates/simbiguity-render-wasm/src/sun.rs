//! The sun demo's browser bridge: one room lit by the real sun for a place,
//! date and time ([`crate::sun_scene`]).
//!
//! Exports (`render_sun_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory. Moving
//! the time slider calls `render_sun_set`, which relights the room without
//! rebuilding its meshes.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, NodeId, OrbitCamera, Scene};
use simbiguity_sky::DayTimes;

use crate::status::{fail, ERR_INDEX, OK};
use crate::sun_scene::{apply, sun_room, sun_sky, SunSettings, SunSky};

/// Values `render_sun_readouts` reports, in order (see [`SunView::readouts`]).
pub const SU_READOUT_COUNT: usize = 22;

/// One sun-demo room and its frame buffers.
#[derive(Debug, Clone)]
pub struct SunView {
    /// The scene.
    pub scene: Scene,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// What the page picked.
    pub settings: SunSettings,
    /// The sun and sky for those settings.
    pub sky: SunSky,
    sky_node: Option<NodeId>,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl SunView {
    /// The room lit for `settings`; an error message if the sky crate
    /// refuses them.
    pub fn new(settings: SunSettings) -> Result<SunView, std::string::String> {
        let settings = settings.clamped();
        let (mut scene, sky_node) = sun_room();
        let sky =
            sun_sky(settings).map_err(|_| std::string::String::from("invalid sky settings"))?;
        apply(&mut scene, sky_node, &sky);
        Ok(SunView {
            scene,
            camera: OrbitCamera {
                // From the middle of the fourth wall with a wide lens,
                // looking down the room, so the window (right) and the far
                // wall (left) are both in view: a low winter sun throws its
                // patch right across the floor and onto that far wall.
                target: Vec3::new(0.0, 0.6, 0.05),
                yaw: 0.0,
                pitch: 24f64.to_radians(),
                distance: 1.85,
                fov_y: 75f64.to_radians(),
                min_distance: 0.8,
                max_distance: 2.0,
                ..OrbitCamera::default()
            },
            settings,
            sky,
            sky_node,
            buf: FrameBuf::with_shadow_cache(),
            out: CommandBuffer::new(),
        })
    }

    /// Relights the room for `settings`, keeping the camera and meshes.
    pub fn set(&mut self, settings: SunSettings) -> Result<(), std::string::String> {
        let settings = settings.clamped();
        let sky =
            sun_sky(settings).map_err(|_| std::string::String::from("invalid sky settings"))?;
        apply(&mut self.scene, self.sky_node, &sky);
        self.settings = settings;
        self.sky = sky;
        Ok(())
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows: `[elevation °, azimuth °, direct sun
    /// lux outdoors, sky lux on level ground, sunrise, solar noon, sunset
    /// (local mean time, hours; NaN when the sun does not rise or set),
    /// day length h, declination °, air mass, sun colour r, g, b (scaled so
    /// the brightest is 1), moon altitude °, moon azimuth °, moon lit
    /// fraction, moon phase name (0 new … 7 waning crescent, as
    /// [`simbiguity_sky::PhaseName`]), moonlight lux facing the moon,
    /// moonlight lux on level ground, moonrise and moonset (local mean
    /// time, NaN if none that day), moonless night-sky glow lux]`.
    pub fn readouts(&self) -> [f64; SU_READOUT_COUNT] {
        let mut out = [0.0; SU_READOUT_COUNT];
        out[..SUN_READOUT_COUNT].copy_from_slice(&sun_readouts(&self.sky));
        out[SUN_READOUT_COUNT..].copy_from_slice(&moon_readouts(&self.sky));
        out
    }
}

/// How many of the readouts are about the sun (they come first).
pub const SUN_READOUT_COUNT: usize = 13;

/// How many of the readouts are about the moon and the night sky.
pub const MOON_READOUT_COUNT: usize = SU_READOUT_COUNT - SUN_READOUT_COUNT;

/// The sun's readouts, in [`SunView::readouts`] order: elevation, azimuth,
/// direct lux, sky lux, sunrise, solar noon, sunset, day length,
/// declination, air mass and the colour scaled so its brightest channel
/// is 1. Times are local mean time; NaN when the sun does not rise or set.
pub fn sun_readouts(k: &SunSky) -> [f64; SUN_READOUT_COUNT] {
    let off = k.offset;
    let (rise, set) = match k.day {
        DayTimes::Normal {
            sunrise, sunset, ..
        } => (sunrise + off, sunset + off),
        _ => (f64::NAN, f64::NAN),
    };
    let c = k.sunlight.color;
    let peak = c[0].max(c[1]).max(c[2]).max(1e-9);
    [
        k.position.elevation,
        k.position.azimuth,
        k.sunlight.lux,
        k.sky_lux,
        rise,
        k.day.solar_noon() + off,
        set,
        k.day.day_length(),
        k.position.declination,
        k.sunlight.air_mass,
        c[0] / peak,
        c[1] / peak,
        c[2] / peak,
    ]
}

/// The moon's and night sky's readouts, in [`SunView::readouts`] order:
/// apparent altitude, azimuth, lit fraction, phase name as a number,
/// moonlight facing the moon and on level ground, moonrise and moonset
/// (already local mean time; NaN if none that day) and the moonless glow.
pub fn moon_readouts(k: &SunSky) -> [f64; MOON_READOUT_COUNT] {
    [
        k.night.moon.apparent_altitude,
        k.night.moon.azimuth,
        k.night.moon.phase.illuminated_fraction,
        k.night.moon.phase.name() as u8 as f64,
        k.night.moonlight.lux,
        k.night.moonlight.lux_horizontal,
        k.moon_times.rise.unwrap_or(f64::NAN),
        k.moon_times.set.unwrap_or(f64::NAN),
        k.night.glow_lux,
    ]
}

type Slot = (SunView, [f64; SU_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

#[inline(never)]
fn with_fn(h: u32, f: fn(&mut SunView, &mut [f64; SU_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut |v, r| f(v, r))
}

#[inline(never)]
fn with_ptr_fn(
    h: u32,
    f: fn(&mut SunView, &mut [f64; SU_READOUT_COUNT]) -> *const (),
) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, r| {
        ptr = f(v, r);
        OK
    });
    ptr
}

#[inline(never)]
fn with_dyn(h: u32, f: &mut dyn FnMut(&mut SunView, &mut [f64; SU_READOUT_COUNT]) -> i32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("sun", h),
        }
    })
}

fn settings(place: u32, date: u32, hour: f64, turbidity: u32, facing: u32) -> SunSettings {
    SunSettings {
        place: place as usize,
        date: date as usize,
        hour,
        turbidity: turbidity as usize,
        facing: facing as usize,
    }
}

/// A new sun view: place, date, local mean time in hours, haze and window
/// facing, each an index into the tables in [`crate::sun_scene`] (out of
/// range ones are clamped). Returns its handle (never `0`).
#[no_mangle]
pub extern "C" fn render_sun_new(
    place: u32,
    date: u32,
    hour: f64,
    turbidity: u32,
    facing: u32,
) -> i32 {
    match SunView::new(settings(place, date, hour, turbidity, facing)) {
        Ok(v) => VIEWS.with(|t| {
            let mut t = t.borrow_mut();
            t.push(Some((v, [0.0; SU_READOUT_COUNT])));
            t.len() as i32
        }),
        Err(e) => fail(ERR_INDEX, e),
    }
}

/// Relights view `h` for new settings (as [`render_sun_new`]).
#[no_mangle]
pub extern "C" fn render_sun_set(
    h: u32,
    place: u32,
    date: u32,
    hour: f64,
    turbidity: u32,
    facing: u32,
) -> i32 {
    with_dyn(
        h,
        &mut |v, _| match v.set(settings(place, date, hour, turbidity, facing)) {
            Ok(()) => OK,
            Err(e) => fail(ERR_INDEX, e),
        },
    )
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_sun_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => crate::status::fail_handle("sun", h),
        }
    })
}

/// Encodes a frame; returns its word count (words at `render_sun_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_sun_encode(h: u32, width: u32, height: u32) -> i32 {
    with_dyn(h, &mut |v, _| v.encode(width, height).len() as i32)
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_sun_commands_ptr(h: u32) -> *const u32 {
    with_ptr_fn(h, |v, _| v.out.words().as_ptr().cast()).cast()
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_sun_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_sun_zoom(h: u32, factor: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_sun_readouts(h: u32) -> i32 {
    with_fn(h, |v, r| {
        *r = v.readouts();
        SU_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_sun_readouts_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |_, r| r.as_ptr().cast()).cast()
}

#[inline(never)]
fn sun_mesh_stat(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(h, &mut |v, _| {
        crate::status::scene_mesh_stat(&v.scene, i, kind)
    })
}

#[inline(never)]
fn sun_mesh_ptr(h: u32, i: u32, kind: u32) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, _| {
        ptr = crate::status::scene_mesh_ptr(&v.scene, i, kind);
        OK
    });
    ptr
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_sun_mesh_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_sun_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    sun_mesh_ptr(h, i, 0).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_sun_mesh_vertices_len(h: u32, i: u32) -> i32 {
    sun_mesh_stat(h, i, 0)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_sun_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    sun_mesh_ptr(h, i, 2).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_sun_mesh_indices_len(h: u32, i: u32) -> i32 {
    sun_mesh_stat(h, i, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ERR_HANDLE;

    fn readouts(h: u32) -> [f64; SU_READOUT_COUNT] {
        assert_eq!(render_sun_readouts(h), SU_READOUT_COUNT as i32);
        let mut r = [0.0; SU_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is SU_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_sun_readouts_ptr(h), SU_READOUT_COUNT)
        });
        r
    }

    /// The page's whole life through the exports: make the room, draw a
    /// frame, move the clock, orbit and zoom, free it, and find the handle
    /// gone after.
    #[test]
    fn a_view_draws_relights_and_frees() {
        let h = render_sun_new(0, 1, 17.0, 1, 3);
        assert!(h > 0);
        let h = h as u32;
        assert!(render_sun_encode(h, 320, 200) > 0);
        assert!(!render_sun_commands_ptr(h).is_null());
        assert_eq!(render_sun_set(h, 0, 1, 9.0, 1, 3), OK);
        assert_eq!(render_sun_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_sun_zoom(h, 0.9), OK);
        assert_eq!(render_sun_free(h), OK);
        assert_eq!(render_sun_free(h), ERR_HANDLE);
        assert_eq!(render_sun_set(h, 0, 1, 9.0, 1, 3), ERR_HANDLE);
    }

    /// Handles and mesh indices from the page are checked: there is no
    /// view 0, and a mesh past the end is an error, never a read of memory
    /// that is not a mesh.
    #[test]
    fn bad_handles_and_meshes_are_refused() {
        assert_eq!(render_sun_readouts(0), ERR_HANDLE);
        assert!(render_sun_readouts_ptr(0).is_null());
        let h = render_sun_new(0, 1, 12.0, 1, 2) as u32;
        let meshes = render_sun_mesh_count(h);
        assert!(meshes > 0);
        assert!(render_sun_mesh_vertices_len(h, 0) > 0);
        assert!(render_sun_mesh_indices_len(h, 0) > 0);
        assert!(!render_sun_mesh_vertices_ptr(h, 0).is_null());
        assert!(!render_sun_mesh_indices_ptr(h, 0).is_null());
        assert_eq!(render_sun_mesh_indices_len(h, meshes as u32), ERR_INDEX);
        assert_eq!(render_sun_free(h), OK);
    }

    /// London on the June solstice: the readouts give the noon sun about
    /// 61.9° up, a 16.4-hour day (no refraction), declination +23.44°, and
    /// sunrise, noon and sunset in local mean time with noon near 12:00.
    /// The sun colour is scaled so its brightest channel is 1.
    #[test]
    fn readouts_report_the_sun_in_local_time() {
        let h = render_sun_new(0, 1, 12.0, 1, 2) as u32;
        let r = readouts(h);
        assert!((r[0] - 61.9).abs() < 0.2, "{r:?}");
        assert!((r[5] - 12.0).abs() < 0.05);
        assert!((r[6] - r[4] - 16.40).abs() < 0.05);
        assert!((r[7] - 16.40).abs() < 0.05);
        assert!((r[8] - 23.44).abs() < 0.01);
        assert_eq!(r[10].max(r[11]).max(r[12]), 1.0);
        assert_eq!(render_sun_free(h), OK);
    }

    /// In Tromsø's polar night the sun neither rises nor sets, so sunrise
    /// and sunset read NaN (the page shows "never rises") and the day is 0
    /// hours long.
    #[test]
    fn polar_night_has_no_sunrise() {
        let v = SunView::new(SunSettings {
            place: 3,
            date: 3,
            ..SunSettings::default()
        })
        .unwrap();
        let r = v.readouts();
        assert!(r[4].is_nan() && r[6].is_nan());
        assert_eq!(r[7], 0.0);
        assert!(r[5].is_finite());
    }

    /// The thirteen sun readouts come first and the nine moon readouts
    /// after, in the order the page reads them.
    #[test]
    fn readouts_are_the_sun_then_the_moon() {
        assert_eq!(SUN_READOUT_COUNT + MOON_READOUT_COUNT, SU_READOUT_COUNT);
        let h = render_sun_new(0, 4, 22.0, 1, 2);
        assert!(h > 0);
        let h = h as u32;
        let r = readouts(h);
        let sky = sun_sky(SunSettings {
            place: 0,
            date: 4,
            hour: 22.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        let (sun, moon) = r.split_at(SUN_READOUT_COUNT);
        assert_eq!(sun[0].to_bits(), sun_readouts(&sky)[0].to_bits());
        assert_eq!(moon, moon_readouts(&sky).as_slice());
        assert_eq!(render_sun_free(h), OK);
    }

    /// Under the December 2025 full moon at 22:00 in London the moon is
    /// high (about 58°) in the south-east, all but fully lit, named full
    /// (phase 4), and lights level ground with about a fifth of a lux; it
    /// rose that afternoon and the moonless glow is a thousandth of a lux.
    #[test]
    fn moon_readouts_describe_the_full_moon() {
        let sky = sun_sky(SunSettings {
            place: 0,
            date: 4,
            hour: 22.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        let m = moon_readouts(&sky);
        assert!((m[0] - 58.2).abs() < 0.5, "{}", m[0]);
        assert!((120.0..140.0).contains(&m[1]), "{}", m[1]);
        assert!(m[2] > 0.98);
        assert_eq!(m[3], 4.0);
        assert!(m[4] > m[5] && m[5] > 0.15);
        assert!((14.0..16.0).contains(&m[6]), "{}", m[6]);
        assert_eq!(m[8], simbiguity_sky::night::NIGHT_GLOW_LUX);
    }
}
