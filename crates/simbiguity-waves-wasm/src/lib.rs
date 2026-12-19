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
//! # simbiguity-waves-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_waves`]: plain
//! `extern "C"` functions over numbers, in the same style as the circuits
//! and physics bridges.
//!
//! **The contract.**
//! - Each string, pipe or tank lives in a table inside WASM; JS holds a `u32`
//!   **handle** (`0` means creation failed: read the reason from
//!   `waves_last_error_ptr()/waves_last_error_len()`).
//! - Calls that can fail return `i32`: `>= 0` is the answer, `< 0` a code
//!   from [`status`].
//! - **Sound**: `waves_record` steps a string or pipe one audio sample at a time
//!   at 44.1 kHz and keeps the result as `f32`s, ready for WebAudio. The page
//!   only queues them; every sample is computed here.
//! - **Pictures**: `waves_render_*` draw finished RGBA pixels (the `ImageData`
//!   layout) into a buffer; the page copies them to a canvas.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively.

mod determinism;
pub use determinism::{waves_det_probe, waves_det_replay, waves_fingerprint};
pub mod measure;
mod ocean_accessors;
pub mod ocean_bridge;
pub mod ocean_buoy;
pub mod ocean_lighting;
mod ocean_pack;
pub mod ocean_scene;
mod ocean_shore;
pub mod raster;
pub mod render;
pub mod status;

pub use ocean_bridge::*;

use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use raster::Canvas;
use render::Frame;
use simbiguity_waves::audio::{self, SAMPLE_RATE};
use simbiguity_waves::{
    DoubleSlit, Pipe, PipeEnd, PipeParams, StringParams, Tank, WaveError, WaveString,
};
use status::{fail, ERR_HANDLE, ERR_PARAM, OK};

/// Where a string's pickup sits, as a fraction of its length from one end
/// (near the bridge, like an electric guitar's, so it hears every harmonic).
const PICKUP: f64 = 0.13;

/// The loudest sample handed to the sound card (leaves headroom below 1).
const HEADROOM: f64 = 0.8;

/// A string or a pipe: something 1D that sounds.
enum Instrument {
    String(WaveString),
    Pipe(Pipe),
}

impl Instrument {
    fn advance(&mut self) {
        match self {
            Instrument::String(s) => s.advance(),
            Instrument::Pipe(p) => p.advance(),
        }
    }

    /// The sound at this instant.
    fn listen(&self) -> f64 {
        match self {
            Instrument::String(s) => {
                let line = s.line();
                line.sample(PICKUP * line.params().length).unwrap_or(0.0)
            }
            Instrument::Pipe(p) => p.listen(),
        }
    }

    fn displacement(&self) -> &[f64] {
        match self {
            Instrument::String(s) => s.line().displacement(),
            Instrument::Pipe(p) => p.line().displacement(),
        }
    }

    /// The first `count` resonances the textbook predicts.
    fn resonance(&self, n: u32) -> f64 {
        match self {
            Instrument::String(s) => s.harmonic(n),
            Instrument::Pipe(p) => p.params().resonance(n),
        }
    }
}

struct LineSession {
    instrument: Instrument,
    /// The height a full-scale picture is drawn at (the excitation size).
    scale: f64,
    recorded: Vec<f64>,
    audio: Vec<f32>,
    spectrum: Vec<f64>,
    spectrum_max_frequency: f64,
    image: Canvas,
}

struct TankSession {
    tank: Tank,
    setup: DoubleSlit,
    image: Canvas,
    /// Whether the start-up transient has passed and the intensity on the
    /// screen is being averaged.
    settled: bool,
}

enum Session {
    Line(LineSession),
    Tank(TankSession),
}

thread_local! {
    static SLOTS: RefCell<Vec<Option<Session>>> = const { RefCell::new(Vec::new()) };
}

fn insert(session: Session) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some(session);
            return i as u32 + 1;
        }
        slots.push(Some(session));
        slots.len() as u32
    })
}

/// Runs `f` on session `h`, or returns `missing()` if there is none.
fn with_session<R>(h: u32, missing: impl FnOnce() -> R, f: impl FnOnce(&mut Session) -> R) -> R {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h as usize).wrapping_sub(1)) {
            Some(Some(s)) => f(s),
            _ => missing(),
        }
    })
}

fn with_line(h: u32, f: impl FnOnce(&mut LineSession) -> i32) -> i32 {
    with_session(
        h,
        || fail(ERR_HANDLE, "no such string or pipe".to_string()),
        |s| match s {
            Session::Line(l) => f(l),
            Session::Tank(_) => fail(
                ERR_HANDLE,
                "that handle is a tank, not a string or pipe".to_string(),
            ),
        },
    )
}

fn with_tank(h: u32, f: impl FnOnce(&mut TankSession) -> i32) -> i32 {
    with_session(
        h,
        || fail(ERR_HANDLE, "no such tank".to_string()),
        |s| match s {
            Session::Tank(t) => f(t),
            Session::Line(_) => fail(
                ERR_HANDLE,
                "that handle is a string or pipe, not a tank".to_string(),
            ),
        },
    )
}

fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

fn push_fixed3(out: &mut String, value: f64) {
    if !value.is_finite() {
        out.push_str("NaN");
        return;
    }
    let abs = simbiguity_math::float::abs(value);
    let scaled = simbiguity_math::float::round(abs * 1000.0) as u64;
    if value < 0.0 && scaled != 0 {
        out.push('-');
    }
    push_u64(out, scaled / 1000);
    out.push('.');
    let frac = scaled % 1000;
    out.push((b'0' + (frac / 100) as u8) as char);
    out.push((b'0' + ((frac / 10) % 10) as u8) as char);
    out.push((b'0' + (frac % 10) as u8) as char);
}

pub(crate) fn wave_error_message(e: WaveError) -> String {
    match e {
        WaveError::InvalidParameter(what) => {
            let mut s = String::from("invalid parameter: ");
            s.push_str(what);
            s
        }
        WaveError::CflViolated { courant, limit } => {
            let mut s = String::from("time step too large: the wave would cross ");
            push_fixed3(&mut s, courant);
            s.push_str(" grid cells per step, but this scheme is only stable up to ");
            push_fixed3(&mut s, limit);
            s.push_str(". Shrink the time step or use a coarser grid.");
            s
        }
        WaveError::StiffnessNeedsFixedEnds => {
            String::from("stiffness needs both ends of the line to be fixed")
        }
        WaveError::OutOfBounds => String::from("position is outside the medium"),
    }
}

fn refuse(e: WaveError) -> u32 {
    fail(ERR_PARAM, wave_error_message(e));
    0
}

fn new_line(instrument: Instrument) -> u32 {
    insert(Session::Line(LineSession {
        instrument,
        scale: 1.0,
        recorded: Vec::new(),
        audio: Vec::new(),
        spectrum: Vec::new(),
        spectrum_max_frequency: 0.0,
        image: Canvas::default(),
    }))
}

/// A string `length` metres long with wave speed `wave_speed` m/s, damping
/// rate `damping` (1/s) and bending stiffness `stiffness` (m²/s), stepped
/// once per 44.1 kHz sample. Returns a handle, or 0 on a refused parameter.
#[no_mangle]
pub extern "C" fn waves_string_new(
    length: f64,
    wave_speed: f64,
    damping: f64,
    stiffness: f64,
) -> u32 {
    let made = StringParams::for_audio(length, wave_speed, SAMPLE_RATE).and_then(|mut p| {
        p.damping = damping;
        p.stiffness = stiffness;
        WaveString::new(p)
    });
    match made {
        Ok(s) => new_line(Instrument::String(s)),
        Err(e) => refuse(e),
    }
}

/// A pipe `length` metres long and `radius` metres wide inside, open at the
/// right. `closed_left` = 1 stops the left end (a stopped organ pipe); 0
/// leaves it open (an open pipe). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn waves_pipe_new(length: f64, radius: f64, closed_left: u32, damping: f64) -> u32 {
    let left = if closed_left != 0 {
        PipeEnd::Closed
    } else {
        PipeEnd::Open
    };
    let mut params = PipeParams::new(length, radius, left, PipeEnd::Open, SAMPLE_RATE);
    params.damping = damping;
    match Pipe::new(params) {
        Ok(p) => new_line(Instrument::Pipe(p)),
        Err(e) => refuse(e),
    }
}

/// Sets a string or pipe ringing: plucks a string at `position` (a fraction
/// of its length), or puffs a pulse into a pipe (position is ignored).
#[no_mangle]
pub extern "C" fn waves_excite(h: u32, position: f64, amplitude: f64) -> i32 {
    with_line(h, |l| {
        if !(amplitude.is_finite() && amplitude != 0.0) {
            return fail(ERR_PARAM, "amplitude must be a non-zero number".to_string());
        }
        match &mut l.instrument {
            Instrument::String(s) => {
                let length = s.line().params().length;
                s.pluck(position.clamp(0.0, 1.0) * length, amplitude);
            }
            Instrument::Pipe(p) => p.blow(amplitude),
        }
        l.scale = amplitude.abs();
        OK
    })
}

/// Steps `steps` samples without recording (slow-motion animation).
#[no_mangle]
pub extern "C" fn waves_advance(h: u32, steps: u32) -> i32 {
    with_line(h, |l| {
        for _ in 0..steps {
            l.instrument.advance();
        }
        OK
    })
}

/// Steps `samples` samples, recording what a listener hears. The recording
/// is normalised for playback at `waves_audio_ptr`; returns its length.
#[no_mangle]
pub extern "C" fn waves_record(h: u32, samples: u32) -> i32 {
    with_line(h, |l| {
        l.recorded.clear();
        l.recorded.reserve(samples as usize);
        for _ in 0..samples {
            l.instrument.advance();
            l.recorded.push(l.instrument.listen());
        }
        l.audio = audio::normalized(&l.recorded, HEADROOM);
        measure::fade_out(&mut l.audio);
        l.audio.len() as i32
    })
}

/// Address of the normalised `f32` samples from the last `waves_record`.
#[no_mangle]
pub extern "C" fn waves_audio_ptr(h: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_line(h, |l| {
        ptr = l.audio.as_ptr();
        OK
    });
    ptr
}

/// The sample rate the recording is at (44 100).
#[no_mangle]
pub extern "C" fn waves_sample_rate() -> f64 {
    SAMPLE_RATE
}

/// The textbook frequency of resonance `n` (1 = fundamental) in Hz, or a
/// negative status for a bad handle.
#[no_mangle]
pub extern "C" fn waves_resonance(h: u32, n: u32) -> f64 {
    let mut f = f64::from(ERR_HANDLE);
    with_line(h, |l| {
        f = l.instrument.resonance(n.max(1));
        OK
    });
    f
}

/// The fundamental measured from the recording: the loudest frequency within
/// half an octave of the textbook one, using the first half second. NaN if
/// nothing has been recorded.
#[no_mangle]
pub extern "C" fn waves_measured_fundamental(h: u32) -> f64 {
    let mut f = f64::NAN;
    with_line(h, |l| {
        if let Some(peak) = measure::measured_fundamental(&l.recorded, l.instrument.resonance(1)) {
            f = peak;
        }
        OK
    });
    f
}

/// Computes `bins` spectrum amplitudes from 0 to `max_frequency` Hz over the
/// recording. Returns the bin count.
#[no_mangle]
pub extern "C" fn waves_spectrum(h: u32, max_frequency: f64, bins: u32) -> i32 {
    with_line(h, |l| {
        // `> 0.0` is false for NaN, so NaN is refused too.
        let positive = max_frequency > 0.0;
        if !positive || bins == 0 || bins > 4096 {
            return fail(
                ERR_PARAM,
                "spectrum needs a positive top frequency and 1–4096 bins".to_string(),
            );
        }
        let window = measure::spectrum_window(&l.recorded);
        l.spectrum = audio::spectrum(window, SAMPLE_RATE, max_frequency, bins as usize);
        l.spectrum_max_frequency = max_frequency;
        bins as i32
    })
}

/// Draws the string's displacement (or the pipe's pressure) as a trace on a
/// `width × height` image. Returns the byte length at `waves_image_ptr`.
#[no_mangle]
pub extern "C" fn waves_render_line(h: u32, width: u32, height: u32) -> i32 {
    with_line(h, |l| {
        let frame = match &l.instrument {
            Instrument::Pipe(p) => Frame::Pipe {
                closed_left: p.params().left == PipeEnd::Closed,
            },
            Instrument::String(_) => Frame::String,
        };
        render::draw_line(
            &mut l.image,
            width,
            height,
            l.instrument.displacement(),
            l.scale,
            frame,
        );
        l.image.pixels.len() as i32
    })
}

/// Draws the last spectrum as bars, with faint marks where the textbook
/// harmonics fall. Returns the byte length at `waves_image_ptr`.
#[no_mangle]
pub extern "C" fn waves_render_spectrum(h: u32, width: u32, height: u32) -> i32 {
    with_line(h, |l| {
        let instrument = &l.instrument;
        render::draw_spectrum(
            &mut l.image,
            width,
            height,
            &l.spectrum,
            l.spectrum_max_frequency,
            |n| instrument.resonance(n),
        );
        l.image.pixels.len() as i32
    })
}

/// A two-slit ripple tank: wavelength `wavelength` m, slits `separation` m
/// apart, a screen 0.9 m behind them, stepped at Courant number `courant`.
/// A `courant` above √3/2 is refused with the CFL explanation. Returns a
/// handle, or 0.
#[no_mangle]
pub extern "C" fn waves_tank_double_slit(separation: f64, wavelength: f64, courant: f64) -> u32 {
    let setup = DoubleSlit {
        wavelength,
        separation,
        slit_width: wavelength * 0.5,
        screen_distance: 0.9,
        half_height: 0.45,
        cells_per_wavelength: 10.0,
        courant,
    };
    match setup.build() {
        Ok(tank) => insert(Session::Tank(TankSession {
            tank,
            setup,
            image: Canvas::default(),
            settled: false,
        })),
        Err(e) => refuse(e),
    }
}

/// Steps the tank `steps` times.
#[no_mangle]
pub extern "C" fn waves_tank_advance(h: u32, steps: u32) -> i32 {
    with_tank(h, |t| {
        let settle = t.setup.settle_time();
        for _ in 0..steps {
            t.tank.advance();
            if !t.settled && t.tank.time() >= settle {
                // From here on the screen shows the steady pattern only.
                t.tank.reset_intensity();
                t.settled = true;
            }
        }
        OK
    })
}

/// Forgets the averaged intensity (start measuring afresh).
#[no_mangle]
pub extern "C" fn waves_tank_reset_intensity(h: u32) -> i32 {
    with_tank(h, |t| {
        t.tank.reset_intensity();
        OK
    })
}

/// Simulated seconds in the tank.
#[no_mangle]
pub extern "C" fn waves_tank_time(h: u32) -> f64 {
    let mut time = f64::NAN;
    with_tank(h, |t| {
        time = t.tank.time();
        OK
    });
    time
}

/// Seconds for the waves to cross from the source to the screen and settle.
#[no_mangle]
pub extern "C" fn waves_tank_settle_time(h: u32) -> f64 {
    let mut time = f64::NAN;
    with_tank(h, |t| {
        time = t.setup.settle_time();
        OK
    });
    time
}

/// Young's predicted fringe spacing `λL/d` in metres.
#[no_mangle]
pub extern "C" fn waves_tank_predicted_spacing(h: u32) -> f64 {
    let mut s = f64::NAN;
    with_tank(h, |t| {
        s = t.setup.predicted_spacing();
        OK
    });
    s
}

/// The fringe spacing measured on the screen, in metres. NaN until the
/// pattern has settled and been averaged for two periods, or if fewer than
/// three bright fringes are on the screen.
#[no_mangle]
pub extern "C" fn waves_tank_measured_spacing(h: u32) -> f64 {
    let mut s = f64::NAN;
    with_tank(h, |t| {
        if let Some(m) = measure::measured_spacing(&t.tank, &t.setup, t.settled) {
            s = m;
        }
        OK
    });
    s
}

/// Draws the open water of the tank (one pixel per cell, crests light,
/// troughs dark, walls grey; the absorbing sponge round the edge is left
/// out) with the screen's averaged brightness as a strip on the right.
/// Returns the byte length at `waves_image_ptr`; size from `waves_image_width/height`.
#[no_mangle]
pub extern "C" fn waves_render_tank(h: u32) -> i32 {
    with_tank(h, |t| {
        render::draw_tank(&mut t.image, &t.tank, &t.setup);
        t.image.pixels.len() as i32
    })
}

/// Address of the last rendered image's RGBA bytes.
#[no_mangle]
pub extern "C" fn waves_image_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_session(
        h,
        || (),
        |s| {
            ptr = image_of(s).pixels.as_ptr();
        },
    );
    ptr
}

/// Width of the last rendered image in pixels (0 for a bad handle).
#[no_mangle]
pub extern "C" fn waves_image_width(h: u32) -> u32 {
    with_session(h, || 0, |s| image_of(s).width as u32)
}

/// Height of the last rendered image in pixels (0 for a bad handle).
#[no_mangle]
pub extern "C" fn waves_image_height(h: u32) -> u32 {
    with_session(h, || 0, |s| image_of(s).height as u32)
}

fn image_of(s: &Session) -> &Canvas {
    match s {
        Session::Line(l) => &l.image,
        Session::Tank(t) => &t.image,
    }
}

/// Releases a string, pipe or tank. Its handle may be reused.
#[no_mangle]
pub extern "C" fn waves_free(h: u32) -> i32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h as usize).wrapping_sub(1)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "no such handle".to_string()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use status::last_error;

    /// The page's guitar string: 65 cm at 143 m/s, a little damping.
    fn guitar() -> u32 {
        let h = waves_string_new(0.65, 143.0, 1.2, 0.0);
        assert_ne!(h, 0, "{}", last_error());
        h
    }

    /// The whole round trip the demo makes for its string: build it, pluck
    /// it, record half a second, and read back the note. The measured note
    /// is the textbook 110 Hz to within 0.5%, and the recording is ready for
    /// the sound card at 44 100 samples a second.
    #[test]
    fn a_plucked_string_records_110_hz() {
        let h = guitar();
        assert_eq!(waves_excite(h, 0.2, 0.005), OK);
        assert_eq!(waves_record(h, 22_050), 22_050);
        assert_eq!(waves_sample_rate(), 44_100.0);
        assert!((waves_resonance(h, 1) - 110.0).abs() < 1e-9);
        assert!((waves_resonance(h, 2) - 220.0).abs() < 1e-9);
        let f = waves_measured_fundamental(h);
        assert!((f - 110.0).abs() < 0.55, "measured {f}");
        assert!(!waves_audio_ptr(h).is_null());
        assert_eq!(waves_free(h), OK);
    }

    /// Recorded sound is normalised for playback: the loudest sample is 0.8,
    /// leaving headroom so the speaker never clips.
    #[test]
    fn recordings_are_normalised_with_headroom() {
        let h = guitar();
        waves_excite(h, 0.3, 0.005);
        let n = waves_record(h, 4410) as usize;
        // SAFETY: waves_audio_ptr points at the session's `n` recorded samples,
        // which live until the next record or free on this thread.
        let samples = unsafe { std::slice::from_raw_parts(waves_audio_ptr(h), n) };
        let loudest = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!((loudest - 0.8).abs() < 1e-6, "{loudest}");
        waves_free(h);
    }

    /// Before anything is recorded there is no note to measure, so the
    /// bridge answers NaN, which the page shows as a dash.
    #[test]
    fn no_recording_means_no_measured_note() {
        let h = guitar();
        assert!(waves_measured_fundamental(h).is_nan());
        waves_free(h);
    }

    /// A stopped pipe is built with its left end closed and sounds c/4L
    /// (with one end correction); the same pipe open at both ends sounds
    /// c/2L (with two).
    #[test]
    fn pipes_report_their_textbook_resonances() {
        let stopped = waves_pipe_new(0.6, 0.02, 1, 0.0);
        let open = waves_pipe_new(0.6, 0.02, 0, 0.0);
        assert!((waves_resonance(stopped, 1) - 343.0 / (4.0 * 0.6122)).abs() < 1e-9);
        assert!((waves_resonance(open, 1) - 343.0 / (2.0 * 0.6244)).abs() < 1e-9);
        waves_free(stopped);
        waves_free(open);
    }

    /// The tank's CFL refusal reaches the page intact: asking for a Courant
    /// number of 1.0 returns handle 0, and the last error is the engine's
    /// explanation, which the demo shows in its red box.
    #[test]
    fn an_unstable_tank_is_refused_with_the_cfl_explanation() {
        assert_eq!(waves_tank_double_slit(0.2, 0.04, 1.0), 0);
        let message = last_error();
        assert!(message.contains("time step too large"), "{message}");
        assert!(message.contains("0.866"), "{message}");
    }

    /// A stable tank reports Young's prediction λL/d = 0.04 × 0.9 / 0.2 =
    /// 0.18 m straight away, but no measured spacing until the ripples have
    /// had time to reach the screen.
    #[test]
    fn a_tank_predicts_at_once_and_measures_later() {
        let h = waves_tank_double_slit(0.2, 0.04, 0.6);
        assert_ne!(h, 0, "{}", last_error());
        assert!((waves_tank_predicted_spacing(h) - 0.18).abs() < 1e-12);
        assert_eq!(waves_tank_advance(h, 10), OK);
        assert!(waves_tank_time(h) > 0.0);
        assert!(waves_tank_settle_time(h) > waves_tank_time(h));
        assert!(waves_tank_measured_spacing(h).is_nan());
        waves_free(h);
    }

    /// Rendering fills a width × height RGBA buffer the page copies straight
    /// into an `ImageData`: a 720 × 150 picture is 432 000 bytes.
    #[test]
    fn renders_fill_an_rgba_buffer_of_the_asked_size() {
        let h = guitar();
        waves_excite(h, 0.2, 0.005);
        assert_eq!(waves_render_line(h, 720, 150), 720 * 150 * 4);
        assert_eq!((waves_image_width(h), waves_image_height(h)), (720, 150));
        waves_record(h, 4410);
        assert_eq!(waves_spectrum(h, 1500.0, 300), 300);
        assert_eq!(waves_render_spectrum(h, 720, 110), 720 * 110 * 4);
        assert!(!waves_image_ptr(h).is_null());
        waves_free(h);
    }

    /// The ripple tank is drawn one pixel per cell of open water, with the
    /// absorbing sponge round the edge cropped off and a `STRIP`-pixel
    /// brightness strip added on the right. So the picture is narrower
    /// than the tank plus the strip, the returned length is exactly
    /// width × height × 4 RGBA bytes, the bytes the page reads at
    /// `waves_image_ptr` are the same picture `render::draw_tank` paints
    /// for that tank, and the slit barrier shows up as grey wall pixels.
    /// A string handle or an unknown handle is refused with ERR_HANDLE.
    #[test]
    fn rendering_the_tank_crops_the_sponge_and_shows_the_barrier() {
        let h = waves_tank_double_slit(0.2, 0.04, 0.6);
        assert_ne!(h, 0, "{}", last_error());
        assert_eq!(waves_tank_advance(h, 40), OK);
        let len = waves_render_tank(h);
        let (w, ht) = (
            waves_image_width(h) as usize,
            waves_image_height(h) as usize,
        );
        assert_eq!(len as usize, w * ht * 4);
        let mut want = Canvas::default();
        let mut nx = 0;
        with_tank(h, |t| {
            render::draw_tank(&mut want, &t.tank, &t.setup);
            nx = t.tank.nx();
            OK
        });
        assert!(w < nx + render::STRIP, "the sponge is cropped off");
        // SAFETY: the image lives in the session, unchanged while we read
        // its `len` bytes.
        let got = unsafe { core::slice::from_raw_parts(waves_image_ptr(h), len as usize) };
        assert_eq!(got, want.pixels.as_slice());
        assert!(got.chunks_exact(4).any(|p| p[..3] == render::WALL[..]));
        let string = guitar();
        assert_eq!(waves_render_tank(string), ERR_HANDLE);
        assert!(last_error().contains("not a tank"));
        waves_free(string);
        waves_free(h);
        assert_eq!(waves_render_tank(h), ERR_HANDLE);
    }

    /// A spectrum needs a positive top frequency and a sensible bin count;
    /// anything else is a parameter error, not a crash.
    #[test]
    fn a_nonsense_spectrum_is_refused() {
        let h = guitar();
        assert_eq!(waves_spectrum(h, 0.0, 100), ERR_PARAM);
        assert_eq!(waves_spectrum(h, 1000.0, 0), ERR_PARAM);
        assert_eq!(waves_excite(h, 0.2, 0.0), ERR_PARAM);
        waves_free(h);
    }

    /// Handles are checked: a freed handle, a handle never issued, and a tank
    /// handle passed to a string call are all `ERR_HANDLE`, with a message
    /// saying which mistake it was. A freed slot is reused by the next build.
    #[test]
    fn handles_are_checked_and_reused() {
        let tank = waves_tank_double_slit(0.2, 0.04, 0.6);
        assert_eq!(waves_excite(tank, 0.2, 0.005), ERR_HANDLE);
        assert!(last_error().contains("is a tank"));
        let s = guitar();
        assert_eq!(waves_tank_advance(s, 1), ERR_HANDLE);
        assert_eq!(waves_free(s), OK);
        assert_eq!(waves_free(s), ERR_HANDLE);
        assert_eq!(waves_advance(999, 1), ERR_HANDLE);
        assert_eq!(waves_image_width(999), 0);
        assert_eq!(guitar(), s);
        waves_free(tank);
    }
}
