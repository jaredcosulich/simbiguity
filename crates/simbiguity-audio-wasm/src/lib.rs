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
//! # simbiguity-audio-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_audio`]: plain
//! `extern "C"` functions over numbers, in the same style as the other
//! bridges.
//!
//! **The scene.** Two rooms side by side on a floor plan: a hall (room 0)
//! from `x = 0` and a library (room 1) beyond it, joined by a brick wall
//! with an oak door in the middle. A sound source (a ticking clock) stands
//! somewhere, and a listener walks between the rooms.
//!
//! **The contract.**
//! - Materials are passed as indices into the list `audio_material_id_*`
//!   publishes (every catalog material with sound absorption data).
//! - Calls that can fail return `i32`: `>= 0` is the answer, `< 0` a code
//!   from [`status`], with the reason at `audio_last_error_ptr/len`.
//! - `audio_hear` fills [`HEARD_LEN`] `f64`s at `audio_heard_ptr` (see [`heard`]
//!   for the layout): the level, pan, low-pass cutoff and reverb mix a
//!   WebAudio graph needs. The page only sets node parameters from them.
//! - `audio_impulse` and `audio_impact` write `f32` samples at 44.1 kHz to
//!   `audio_samples_ptr`: a room's impulse response for a `ConvolverNode`, or
//!   the dry click of a book hitting the floor.
//! - `audio_render_*` draw RGBA pixels (the `ImageData` layout) at
//!   `audio_image_ptr`.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively.

pub mod catalog;
mod clockwork;
pub mod contact;
mod determinism;
mod plan;
pub mod raster;
pub mod render;
pub mod state;
pub mod status;
mod strike;
pub mod world;

pub use world::{
    audio_world_bank_count, audio_world_bank_len, audio_world_bank_ptr, audio_world_events_ptr,
    audio_world_ir_count, audio_world_ir_len, audio_world_ir_ptr, audio_world_layout_buf,
    audio_world_load, audio_world_set_portal, audio_world_step, world_event, WORLD_EVENT_STRIDE,
};

use std::cell::RefCell;

use simbiguity_audio::{impact_sound, impulse_response, AudioError, Impact, SAMPLE_RATE};
use status::{fail, ERR_PARAM, OK};

pub use catalog::{floor_stiffness, material_index, materials, DOOR, WALL};
pub use state::{heard, RoomSpec, State, DOOR_HEIGHT, DOOR_WIDTH, HEARD_LEN};

/// Longest impulse response handed to the page, seconds.
pub const MAX_IMPULSE_SECONDS: f64 = 5.0;
/// Gravity, m/s², for turning a drop height into an impact speed: the
/// engine's own [`simbiguity_audio::contact::GRAVITY`], so there is one 9.81.
pub const G: f64 = simbiguity_audio::contact::GRAVITY;

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

#[inline(never)]
fn refuse(e: AudioError) -> i32 {
    let mut msg = std::string::String::new();
    match e {
        AudioError::InvalidParameter(what) => {
            msg.push_str("invalid parameter: ");
            msg.push_str(what);
        }
        AudioError::Material(what) => {
            msg.push_str("material problem: ");
            msg.push_str(what);
        }
        AudioError::NoSuchRoom => msg.push_str("there is no room with that index"),
        AudioError::NoAbsorption => msg.push_str(
            "the room absorbs no sound, so it would ring forever: give a surface some absorption",
        ),
    }
    fail(ERR_PARAM, msg)
}

#[inline(never)]
fn result(r: Result<(), AudioError>) -> i32 {
    match r {
        Ok(()) => OK,
        Err(e) => refuse(e),
    }
}

/// Puts the demo back to its starting hall, library, door and clock.
#[no_mangle]
pub extern "C" fn audio_reset() {
    with(|s| *s = State::default());
}

/// How many materials a surface can be made of.
#[no_mangle]
pub extern "C" fn audio_material_count() -> u32 {
    materials().len() as u32
}

/// Address of material `i`'s id (UTF-8), or null.
#[no_mangle]
pub extern "C" fn audio_material_id_ptr(i: u32) -> *const u8 {
    materials()
        .get(i as usize)
        .map_or(std::ptr::null(), |m| m.as_ptr())
}

/// Length in bytes of material `i`'s id (0 if there is none).
#[no_mangle]
pub extern "C" fn audio_material_id_len(i: u32) -> u32 {
    materials().get(i as usize).map_or(0, |m| m.len() as u32)
}

/// Loads an encoded [`simbiguity_geometry::AcousticLayout`] (staged in
/// [`audio_world_layout_buf`]) into the interactive floor plan, converting its
/// rooms and portals directly from the whole-house scene.
#[no_mangle]
pub extern "C" fn audio_load_layout(len: u32) -> i32 {
    let Some(res) =
        world::with_layout_buf(len as usize, |encoded| with(|s| s.load_layout(encoded)))
    else {
        return refuse(AudioError::InvalidParameter(
            "acoustic layout length exceeds staging buffer",
        ));
    };
    result(res)
}

/// Number of rooms in the active floor plan (`2` by default, or the converted
/// layout's room count after [`audio_load_layout`]).
#[no_mangle]
pub extern "C" fn audio_room_count() -> u32 {
    with(|s| s.room_count() as u32)
}

/// Number of interior doorway portals in the active floor plan.
#[no_mangle]
pub extern "C" fn audio_portal_count() -> u32 {
    with(|s| s.portal_count() as u32)
}

/// Opens or closes interior doorway portal `portal` (`0` shut to `1` wide open).
#[no_mangle]
pub extern "C" fn audio_set_portal(portal: u32, open: f64) -> i32 {
    with(|s| result(s.set_portal_open(portal as usize, open)))
}

/// Chooses the two rooms (`a`, `b`) compared in the RT60 bar chart.
#[no_mangle]
pub extern "C" fn audio_set_compare_rooms(a: u32, b: u32) -> i32 {
    with(|s| result(s.set_compare_rooms(a as usize, b as usize)))
}

/// Sets room `room`: its size in metres and the material index of its floor,
/// walls and ceiling.
#[no_mangle]
pub extern "C" fn audio_set_room(
    room: u32,
    length: f64,
    width: f64,
    height: f64,
    floor: u32,
    walls: u32,
    ceiling: u32,
) -> i32 {
    let count = materials().len();
    if [floor, walls, ceiling].iter().any(|&m| m as usize >= count) {
        return refuse(AudioError::InvalidParameter("room or material index"));
    }
    with(|s| {
        let spec = RoomSpec {
            length,
            width,
            height,
            floor: floor as usize,
            walls: walls as usize,
            ceiling: ceiling as usize,
        };
        result(s.set_room_spec(room as usize, spec))
    })
}

/// Opens every interior door `0` (shut) to `1` (wide open).
#[no_mangle]
pub extern "C" fn audio_set_door(open: f64) -> i32 {
    with(|s| result(s.set_door_open(open)))
}

/// Puts the listener at plan point `(x, y)` facing `facing` radians from
/// +x. Returns the room they are in, or an error if they are outside both.
#[no_mangle]
pub extern "C" fn audio_set_listener(x: f64, y: f64, facing: f64) -> i32 {
    with(|s| match s.room_of([x, y]) {
        Some(room) if facing.is_finite() => {
            s.listener = [x, y];
            s.facing = facing;
            room as i32
        }
        _ => refuse(AudioError::InvalidParameter("listener position")),
    })
}

/// Puts the clock at plan point `(x, y)` with sound power `power_db` dB.
/// Returns the room it is in.
#[no_mangle]
pub extern "C" fn audio_set_source(x: f64, y: f64, power_db: f64) -> i32 {
    with(|s| match s.room_of([x, y]) {
        Some(room) if power_db.is_finite() => {
            s.source = [x, y];
            s.source_power = power_db;
            room as i32
        }
        _ => refuse(AudioError::InvalidParameter("source position")),
    })
}

/// Works out what the listener hears of the clock; read it at
/// `audio_heard_ptr` (layout in [`heard`]).
#[no_mangle]
pub extern "C" fn audio_hear() -> i32 {
    with(|s| result(s.hear()))
}

/// Address of the [`HEARD_LEN`] `f64`s `audio_hear` wrote.
#[no_mangle]
pub extern "C" fn audio_heard_ptr() -> *const f64 {
    with(|s| s.heard.as_ptr())
}

/// Reverberation time in seconds of room `room` at octave band `band`
/// (0 = 125 Hz … 5 = 4 kHz), by Sabine, or by Eyring if `eyring` is 1.
/// NaN if the room or band does not exist.
#[no_mangle]
pub extern "C" fn audio_rt60(room: u32, band: u32, eyring: u32) -> f64 {
    with(|s| {
        s.rt60(room as usize, band as usize, eyring == 1)
            .unwrap_or(f64::NAN)
    })
}

/// The sample rate of every buffer, samples per second.
#[no_mangle]
pub extern "C" fn audio_sample_rate() -> f64 {
    SAMPLE_RATE
}

/// Builds room `room`'s impulse response from its band reverberation
/// times, noise seeded by `seed`. Returns the number of samples written at
/// `audio_samples_ptr`.
#[no_mangle]
pub extern "C" fn audio_impulse(room: u32, seed: u32) -> i32 {
    with(|s| {
        let built = (|| {
            let mut t = [0.0; 6];
            for (band, t) in t.iter_mut().enumerate() {
                *t = s.rt60(room as usize, band, false)?;
            }
            impulse_response(&t, SAMPLE_RATE, MAX_IMPULSE_SECONDS, u64::from(seed))
        })();
        store(s, built)
    })
}

#[inline(never)]
fn impact_at_speed(room: u32, mass: f64, speed: Result<f64, AudioError>) -> i32 {
    with(|s| {
        let Some(floor_id) = s.room_floor_material(room as usize) else {
            return refuse(AudioError::NoSuchRoom);
        };
        let sound = speed.and_then(|speed| {
            impact_sound(
                &Impact {
                    mass,
                    speed,
                    stiffness: floor_stiffness(floor_id),
                },
                SAMPLE_RATE,
            )
        });
        store(s, sound)
    })
}

/// The dry click of a `mass` kg object dropped from `height` m onto room
/// `room`'s floor. Returns the number of samples at `audio_samples_ptr`.
#[no_mangle]
pub extern "C" fn audio_impact(room: u32, mass: f64, height: f64) -> i32 {
    impact_at_speed(room, mass, contact::fall_speed(height))
}

/// The dry click of a `mass` kg rigid body striking room `room`'s floor with
/// normal contact impulse `impulse` N·s (e.g. measured from a rigid-body
/// physics step). Returns the number of samples at `audio_samples_ptr`.
#[no_mangle]
pub extern "C" fn audio_impact_impulse(room: u32, mass: f64, impulse: f64) -> i32 {
    let speed = if mass.is_finite() && mass > 0.0 && impulse.is_finite() && impulse > 0.0 {
        Ok(impulse / mass)
    } else {
        Err(AudioError::InvalidParameter("impact impulse"))
    };
    impact_at_speed(room, mass, speed)
}

/// Address of the last samples written by `audio_impulse` or `audio_impact`.
#[no_mangle]
pub extern "C" fn audio_samples_ptr() -> *const f32 {
    with(|s| s.samples.as_ptr())
}

/// Address of the last rendered image's RGBA bytes.
#[no_mangle]
pub extern "C" fn audio_image_ptr() -> *const u8 {
    with(|s| s.canvas.pixels.as_ptr())
}

/// Width of the last rendered image, pixels.
#[no_mangle]
pub extern "C" fn audio_image_width() -> u32 {
    with(|s| s.canvas.width as u32)
}

/// Height of the last rendered image, pixels.
#[no_mangle]
pub extern "C" fn audio_image_height() -> u32 {
    with(|s| s.canvas.height as u32)
}

/// Draws the floor plan from above into the image at `audio_image_ptr` (see
/// [`render::draw_plan`]).
#[no_mangle]
pub extern "C" fn audio_render_plan(width: u32, height: u32) -> i32 {
    with(|s| {
        render::draw_plan(s, width, height);
        OK
    })
}

/// Draws the two rooms' reverberation-time chart into the image at
/// `audio_image_ptr` (see [`render::draw_rt60`]). Returns the chart's top, in
/// whole seconds.
#[no_mangle]
pub extern "C" fn audio_render_rt60(width: u32, height: u32) -> i32 {
    with(|s| match render::draw_rt60(s, width, height) {
        Ok(top) => top,
        Err(e) => refuse(e),
    })
}

/// Keeps a generated sound as the shared samples and returns its length, or
/// refuses the error: the one place every sample-producing export ends.
#[inline(never)]
fn store(s: &mut State, r: Result<Vec<f32>, AudioError>) -> i32 {
    match r {
        Ok(samples) => {
            s.samples = samples;
            s.samples.len() as i32
        }
        Err(e) => refuse(e),
    }
}

/// Object `object` (see [`contact::OBJECTS`]) dropped from `height` m onto
/// surface `surface` (see [`contact::SURFACES`]). Returns the number of
/// samples at `audio_samples_ptr`.
#[no_mangle]
pub extern "C" fn audio_contact_drop(object: u32, surface: u32, height: f64) -> i32 {
    with(|s| store(s, contact::drop_sound(object, surface, height)))
}

/// A door latch clicking shut (or a ratchet pawl clicking over a tooth).
/// Returns the number of samples.
#[no_mangle]
pub extern "C" fn audio_contact_latch() -> i32 {
    with(|s| store(s, contact::latch_sound()))
}

/// An anchor escapement ticking: a steel pallet striking a brass escape-wheel
/// tooth, followed by the softer opposite-pallet catch. Returns the number of
/// samples.
#[no_mangle]
pub extern "C" fn audio_contact_tick() -> i32 {
    with(|s| store(s, contact::tick_sound()))
}

/// Hertz-contact strike of `striker_material` hitting `struck_material`
/// (material indices from `audio_material_id_*`) with effective `mass` kg,
/// contact `radius` m and closing `speed` m/s. Returns the number of samples
/// at `audio_samples_ptr`.
#[no_mangle]
pub extern "C" fn audio_contact_strike(
    striker_material: u32,
    struck_material: u32,
    mass: f64,
    radius: f64,
    speed: f64,
) -> i32 {
    let mats = materials();
    let (Some(&striker), Some(&struck)) = (
        mats.get(striker_material as usize),
        mats.get(struck_material as usize),
    ) else {
        return refuse(AudioError::InvalidParameter("material index"));
    };
    with(|s| {
        store(
            s,
            contact::strike_sound(striker, struck, mass, radius, speed),
        )
    })
}

/// A book pushed across the oak table at `speed` m/s until friction stops
/// it; the table's grain is seeded by `seed`. Returns the number of samples.
#[no_mangle]
pub extern "C" fn audio_contact_slide(speed: f64, seed: u32) -> i32 {
    with(|s| store(s, contact::book_slide_sound(speed, seed)))
}

/// A steel ball let go in the middle of a walnut box tilted `tilt_deg`
/// degrees, for 2 s. Returns the number of samples; where the ball ended is
/// at [`audio_contact_roll_end`].
#[no_mangle]
pub extern "C" fn audio_contact_roll(tilt_deg: f64, seed: u32) -> i32 {
    with(|s| match contact::roll_sound(tilt_deg, seed) {
        Ok(roll) => {
            s.roll_end = roll.end;
            store(s, Ok(roll.samples))
        }
        Err(e) => refuse(e),
    })
}

/// Where the last rolled ball came to rest, `0..=1` from the box's left end.
#[no_mangle]
pub extern "C" fn audio_contact_roll_end() -> f64 {
    with(|s| s.roll_end)
}

/// Runs a deterministic acoustics probe for `(scenario, seed, steps)` and
/// returns its 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn audio_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Re-runs the deterministic acoustics probe for `steps + k` steps twice and
/// returns the fingerprint when both runs match bit-for-bit, or `0` on
/// mismatch.
#[no_mangle]
pub extern "C" fn audio_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns a 64-bit FNV-1a fingerprint of the last audio output buffer
/// (samples, heard metrics, or rendered pixels), falling back to a default
/// determinism probe when no output has been produced yet.
#[no_mangle]
pub extern "C" fn audio_fingerprint() -> u64 {
    with(|s| {
        let has_samples = !s.samples.is_empty();
        let has_heard = s.heard.iter().any(|&v| v != 0.0);
        let has_pixels = !s.canvas.pixels.is_empty();
        if !has_samples && !has_heard && !has_pixels {
            return determinism::probe(0, 1, 1);
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        if has_samples {
            fp.usize(s.samples.len());
            fp.f32s(&s.samples);
        }
        if has_heard {
            fp.f64s(&s.heard);
        }
        if has_pixels {
            fp.usize(s.canvas.pixels.len());
            fp.bytes(&s.canvas.pixels);
        }
        fp.finish()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `audio_hear` last wrote: the array the page reads at `audio_heard_ptr`.
    fn heard_now() -> [f64; HEARD_LEN] {
        assert_eq!(audio_heard_ptr(), with(|s| s.heard.as_ptr()));
        with(|s| s.heard)
    }

    /// The demo's opening numbers, through the same exports the page calls:
    /// standing in the library with the door shut, the hall's 60 dB clock is
    /// a muffled ~22 dB; open the door and it jumps to ~51 dB.
    #[test]
    fn opening_the_door_lets_the_clock_through() {
        audio_reset();
        assert_eq!(audio_set_source(1.5, 5.5, 60.0), 0);
        assert_eq!(audio_set_listener(13.0, 3.4, 0.0), 1);
        assert_eq!(audio_hear(), OK);
        let shut = heard_now();
        assert_eq!(audio_set_door(1.0), OK);
        assert_eq!(audio_hear(), OK);
        let open = heard_now();
        assert!(open[heard::BROADBAND_DB] > shut[heard::BROADBAND_DB] + 20.0);
        assert!(shut[heard::CUTOFF] < 20_000.0);
        assert_eq!(open[heard::ROOM], 1.0);
    }

    /// The material list is published as id strings through pointer and
    /// length pairs; past the end there is a null pointer and length 0.
    #[test]
    fn materials_are_published_by_index() {
        let n = audio_material_count();
        assert!(n > 3);
        assert_eq!(audio_material_id_len(0) as usize, materials()[0].len());
        assert!(audio_material_id_ptr(n).is_null());
        assert_eq!(audio_material_id_len(n), 0);
    }

    /// A bad room index, material index, zero size or door past fully open
    /// are refused with a negative code and the room keeps its old settings.
    #[test]
    fn bad_settings_are_refused_and_change_nothing() {
        audio_reset();
        let before = with(|s| s.rooms[0]);
        assert!(audio_set_room(2, 5.0, 5.0, 3.0, 0, 0, 0) < 0);
        assert!(audio_set_room(0, 5.0, 5.0, 3.0, 9999, 0, 0) < 0);
        assert!(audio_set_room(0, 0.0, 5.0, 3.0, 0, 0, 0) < 0);
        assert_eq!(with(|s| s.rooms[0]), before);
        assert!(audio_set_door(1.5) < 0);
        assert!(audio_set_listener(99.0, 0.0, 0.0) < 0);
        assert!(audio_set_source(5.0, 5.0, f64::NAN) < 0);
    }

    /// Making the hall bigger makes it ring longer, as Sabine says: the
    /// exported T60 at 500 Hz goes up. A room or band that does not exist
    /// gives NaN.
    #[test]
    fn a_bigger_hall_rings_longer_through_the_exports() {
        audio_reset();
        let before = audio_rt60(0, 2, 0);
        let slate = material_index("slate") as u32;
        let brick = material_index("brick") as u32;
        let oak = material_index("oak") as u32;
        assert_eq!(audio_set_room(0, 20.0, 15.0, 10.0, slate, brick, oak), OK);
        assert!(audio_rt60(0, 2, 0) > before);
        assert!(audio_rt60(0, 2, 1) < audio_rt60(0, 2, 0));
        assert!(audio_rt60(5, 2, 0).is_nan());
        audio_reset();
    }

    /// The impulse response is as long as the room's slowest band rings
    /// (capped at 5 s), and the same seed gives the same samples.
    #[test]
    fn impulse_response_through_the_exports() {
        audio_reset();
        let n = audio_impulse(1, 7);
        assert!(n > 0 && (n as f64) <= MAX_IMPULSE_SECONDS * SAMPLE_RATE);
        let first = with(|s| s.samples.clone());
        assert_eq!(audio_impulse(1, 7), n);
        assert_eq!(with(|s| s.samples.clone()), first);
        assert!(audio_impulse(4, 7) < 0);
    }

    /// A book dropped on the hall's slate makes a shorter, sharper click
    /// than the same book on the library's carpet.
    #[test]
    fn a_book_cracks_on_slate_and_thuds_on_carpet() {
        audio_reset();
        let peak = || with(|s| s.samples.iter().fold(0.0_f32, |m, x| m.max(x.abs())));
        let on_slate = audio_impact(0, 1.0, 1.0);
        let slate_peak = peak();
        let on_carpet = audio_impact(1, 1.0, 1.0);
        assert!(on_carpet > on_slate);
        assert!(slate_peak > peak());
        assert!(audio_impact(0, 1.0, 0.0) < 0);
        assert!(audio_impact(3, 1.0, 1.0) < 0);
    }

    /// `audio_impact_impulse` converts a rigid-body normal impulse `J = m v`
    /// into the exact same floor click as `audio_impact` at height `v² / 2g`,
    /// distinguishes slate from carpet, and refuses non-positive or bad inputs.
    #[test]
    fn impact_impulse_matches_equivalent_drop_and_refuses_bad_inputs() {
        audio_reset();
        let mass = 1.0_f64;
        let height = 1.0_f64;
        let impulse = mass * (2.0 * G * height).sqrt();

        let n_drop = audio_impact(0, mass, height);
        let drop_samples = with(|s| s.samples.clone());
        let n_imp = audio_impact_impulse(0, mass, impulse);
        let imp_samples = with(|s| s.samples.clone());
        assert_eq!(n_imp, n_drop);
        assert_eq!(imp_samples, drop_samples);

        let slate_peak = imp_samples.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        let n_carpet = audio_impact_impulse(1, mass, impulse);
        let carpet_peak = with(|s| s.samples.iter().fold(0.0_f32, |m, x| m.max(x.abs())));
        assert!(n_carpet > n_imp);
        assert!(slate_peak > carpet_peak);

        assert!(audio_impact_impulse(0, 0.0, impulse) < 0);
        assert!(audio_impact_impulse(0, mass, 0.0) < 0);
        assert!(audio_impact_impulse(0, mass, -1.0) < 0);
        assert!(audio_impact_impulse(0, mass, f64::NAN) < 0);
        assert!(audio_impact_impulse(99, mass, impulse) < 0);
    }

    /// Rendering fills the shared image at the size asked for, and the
    /// chart reports its top in whole seconds.
    #[test]
    fn renders_fill_the_shared_image() {
        audio_reset();
        assert_eq!(audio_render_plan(300, 120), OK);
        assert_eq!((audio_image_width(), audio_image_height()), (300, 120));
        assert!(!audio_image_ptr().is_null());
        assert!(audio_render_rt60(200, 80) >= 1);
        assert_eq!(audio_sample_rate(), 44_100.0);
    }

    /// `store` keeps a good sound and returns its length; an error leaves
    /// the previous samples alone and returns a negative code, so the page
    /// never plays half a failed buffer.
    #[test]
    fn store_keeps_good_sounds_and_refuses_errors() {
        let mut s = State::default();
        assert_eq!(store(&mut s, Ok(vec![0.5, -0.5])), 2);
        assert!(store(&mut s, Err(AudioError::InvalidParameter("x"))) < 0);
        assert_eq!(s.samples, [0.5, -0.5]);
    }

    /// Dropping the key on oak (1.5 s of sound) through the export fills
    /// the shared samples; an object, surface or height that does not exist
    /// is refused.
    #[test]
    fn contact_drop_through_the_export() {
        let n = audio_contact_drop(0, 0, 0.5);
        assert_eq!(n as usize, (1.5 * SAMPLE_RATE) as usize);
        assert_eq!(with(|s| s.samples.len()), n as usize);
        assert!(audio_contact_drop(9, 0, 0.5) < 0);
        assert!(audio_contact_drop(0, 9, 0.5) < 0);
        assert!(audio_contact_drop(0, 0, 0.0) < 0);
    }

    /// The page plays a sound by reading `n` floats starting at
    /// `audio_samples_ptr`, where `n` is what the generating export
    /// returned. Read that way, the latch click is exactly the sound
    /// `contact::latch_sound` makes, sample for sample, and stays within
    /// the speaker's -1..1 range. A refused request (a 90° roll) leaves
    /// the same buffer in place, so the page can never play a half-built
    /// sound.
    #[test]
    fn samples_read_through_the_pointer_are_the_generated_sound() {
        let n = audio_contact_latch();
        assert!(n > 0);
        let want = contact::latch_sound().unwrap_or_default();
        // SAFETY: the samples are alive in this thread's state and nothing
        // replaces them while we read; `n` is their length.
        let got = unsafe { core::slice::from_raw_parts(audio_samples_ptr(), n as usize) };
        assert_eq!(got, want.as_slice());
        assert!(got.iter().all(|x| (-1.0..=1.0).contains(x)));
        assert!(audio_contact_roll(90.0, 11) < 0);
        assert_eq!(audio_samples_ptr(), with(|s| s.samples.as_ptr()));
        assert_eq!(with(|s| s.samples.clone()), want);
    }

    /// The latch click is 0.8 s long, the length of its tongue's ring.
    #[test]
    fn contact_latch_through_the_export() {
        assert_eq!(audio_contact_latch() as usize, (0.8 * SAMPLE_RATE) as usize);
    }

    /// The escapement tick export writes 0.15 s of samples matching `tick_sound`.
    #[test]
    fn contact_tick_through_the_export() {
        let n = audio_contact_tick();
        assert_eq!(n as usize, (0.15 * SAMPLE_RATE) as usize);
        let want = contact::tick_sound().unwrap_or_default();
        assert_eq!(with(|s| s.samples.clone()), want);
    }

    /// A book slid at 1 m/s stops after `v/(μg)` = 1/(0.4 × 9.81) = 0.255 s,
    /// plus 0.3 s of the table ringing out; a 50 m/s shove is refused.
    #[test]
    fn contact_slide_through_the_export() {
        let n = audio_contact_slide(1.0, 11);
        let want = (1.0 / (0.4 * G) + 0.3) * SAMPLE_RATE;
        assert!((f64::from(n) - want).abs() <= 1.0, "{n}");
        assert!(audio_contact_slide(50.0, 11) < 0);
    }

    /// Rolling the ball gives 2 s of sound and records where it stopped:
    /// tilted down to the right it ends at the right end. A 90° tilt is
    /// refused.
    #[test]
    fn contact_roll_through_the_export() {
        assert_eq!(
            audio_contact_roll(10.0, 11) as usize,
            (2.0 * SAMPLE_RATE) as usize
        );
        assert!(audio_contact_roll_end() > 0.9);
        assert!(audio_contact_roll(-10.0, 11) > 0);
        assert!(audio_contact_roll_end() < 0.1);
        assert!(audio_contact_roll(90.0, 11) < 0);
    }

    /// `audio_contact_strike` resolves material indices, writes the same
    /// samples as `contact::strike_sound`, and refuses bad indices or speeds.
    #[test]
    fn contact_strike_through_the_export() {
        let steel = material_index("steel") as u32;
        let oak = material_index("oak") as u32;

        let n_ball = audio_contact_strike(steel, steel, 0.5, 0.1, 2.0);
        assert_eq!(n_ball as usize, (0.35 * SAMPLE_RATE) as usize);
        let want_ball = contact::strike_sound("steel", "steel", 0.5, 0.1, 2.0).unwrap();
        assert_eq!(with(|s| s.samples.clone()), want_ball);

        let n_floor = audio_contact_strike(steel, oak, 1.0, 0.1, 3.0);
        assert_eq!(n_floor as usize, (0.35 * SAMPLE_RATE) as usize);
        let want_floor = contact::strike_sound("steel", "oak", 1.0, 0.1, 3.0).unwrap();
        assert_eq!(with(|s| s.samples.clone()), want_floor);

        assert!(audio_contact_strike(9999, oak, 1.0, 0.1, 2.0) < 0);
        assert!(audio_contact_strike(steel, 9999, 1.0, 0.1, 2.0) < 0);
        assert!(audio_contact_strike(steel, oak, 1.0, 0.1, 0.0) < 0);
        assert!(audio_contact_strike(steel, oak, 1.0, 0.1, -1.0) < 0);
    }

    /// The whole-house layout C-ABI exports load an encoded 10-room, 11-doorway
    /// plan via the shared staging buffer, report counts, switch compared rooms,
    /// toggle individual portals, and restore the 2-room default on `audio_reset`.
    #[test]
    fn whole_house_layout_exports_drive_multi_room_acoustics() {
        audio_reset();
        assert_eq!(audio_room_count(), 2);
        assert_eq!(audio_portal_count(), 1);

        let encoded = plan::test_fixtures::ten_room_house_layout().encode();
        let ptr = audio_world_layout_buf(encoded.len() as u32);
        assert!(!ptr.is_null());
        unsafe {
            core::ptr::copy_nonoverlapping(encoded.as_ptr(), ptr, encoded.len());
        }
        // Length past the staged buffer is refused.
        assert!(audio_load_layout((encoded.len() + 4) as u32) < 0);
        assert_eq!(audio_load_layout(encoded.len() as u32), OK);
        assert_eq!(audio_room_count(), 10);
        assert_eq!(audio_portal_count(), 11);

        assert_eq!(audio_set_compare_rooms(0, 3), OK);
        assert!(audio_set_compare_rooms(0, 10) < 0);

        // Standing in room 3 (library) with all doors shut vs open.
        assert_eq!(audio_set_listener(13.0, -2.5, 0.0), 3);
        assert_eq!(audio_hear(), OK);
        let shut = heard_now();
        assert_eq!(shut[heard::ROOM], 3.0);

        assert_eq!(audio_set_door(1.0), OK);
        assert_eq!(audio_hear(), OK);
        let open = heard_now();
        assert!(open[heard::BROADBAND_DB] > shut[heard::BROADBAND_DB] + 20.0);

        // Individual portal control and out-of-range check.
        assert_eq!(audio_set_portal(0, 0.0), OK);
        assert!(audio_set_portal(99, 0.0) < 0);

        // Impact and impulse work on room 3 in the converted plan.
        assert!(audio_impact(3, 1.0, 1.0) > 0);
        assert!(audio_impulse(3, 7) > 0);
        assert!(audio_render_plan(400, 180) == OK);
        assert!(audio_render_rt60(260, 100) >= 1);

        audio_reset();
        assert_eq!(audio_room_count(), 2);
        assert_eq!(audio_portal_count(), 1);
    }
}
