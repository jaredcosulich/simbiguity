//! Session handle storage and typed dispatch for 1D instruments (strings and
//! pipes) and 2D ripple tanks inside the waves WASM bridge.

#[cfg(not(target_os = "wasi"))]
use std::cell::RefCell;
use std::string::ToString;
#[cfg(target_os = "wasi")]
use std::sync::Mutex;
use std::vec::Vec;

use simbiguity_waves::{DoubleSlit, Pipe, Tank, WaveString};

use crate::raster::Canvas;
use crate::status::{fail, ERR_HANDLE, OK};

/// Where a string's pickup sits, as a fraction of its length from one end
/// (near the bridge, like an electric guitar's, so it hears every harmonic).
const PICKUP: f64 = 0.13;

/// A string or a pipe: something 1D that sounds.
pub(crate) enum Instrument {
    String(WaveString),
    Pipe(Pipe),
}

impl Instrument {
    pub(crate) fn advance(&mut self) {
        match self {
            Instrument::String(s) => s.advance(),
            Instrument::Pipe(p) => p.advance(),
        }
    }

    /// The sound at this instant.
    pub(crate) fn listen(&self) -> f64 {
        match self {
            Instrument::String(s) => {
                let line = s.line();
                line.sample(PICKUP * line.params().length).unwrap_or(0.0)
            }
            Instrument::Pipe(p) => p.listen(),
        }
    }

    pub(crate) fn displacement(&self) -> &[f64] {
        match self {
            Instrument::String(s) => s.line().displacement(),
            Instrument::Pipe(p) => p.line().displacement(),
        }
    }

    /// The first `count` resonances the textbook predicts.
    pub(crate) fn resonance(&self, n: u32) -> f64 {
        match self {
            Instrument::String(s) => s.harmonic(n),
            Instrument::Pipe(p) => p.params().resonance(n),
        }
    }
}

pub(crate) struct LineSession {
    pub(crate) instrument: Instrument,
    /// The height a full-scale picture is drawn at (the excitation size).
    pub(crate) scale: f64,
    pub(crate) recorded: Vec<f64>,
    pub(crate) audio: Vec<f32>,
    pub(crate) spectrum: Vec<f64>,
    pub(crate) spectrum_max_frequency: f64,
    pub(crate) image: Canvas,
}

pub(crate) struct ResonantTank {
    /// Grid index of the probe cell whose displacement is sampled.
    pub(crate) probe_idx: usize,
    /// Subsampled probe displacement history for spectral peak estimation.
    pub(crate) samples: Vec<f64>,
    /// Number of simulation steps between consecutive recorded samples.
    pub(crate) sample_stride: u32,
    /// Sample count at which `cached_ratio` was last computed.
    pub(crate) cached_at_samples: usize,
    /// Cached overtone frequency ratio (`f_high / f_low`), if measured.
    pub(crate) cached_ratio: Option<f64>,
    /// Expected textbook overtone ratio (`f_high / f_low`).
    pub(crate) expected_ratio: f64,
    /// Expected fundamental frequency in Hz.
    pub(crate) f_low_expected: f64,
    /// Expected overtone frequency in Hz.
    pub(crate) f_high_expected: f64,
}

pub(crate) enum TankKind {
    DoubleSlit {
        setup: DoubleSlit,
        /// Whether the start-up transient has passed and the intensity on the
        /// screen is being averaged.
        settled: bool,
    },
    Resonant(ResonantTank),
}

pub(crate) struct TankSession {
    pub(crate) tank: Tank,
    pub(crate) kind: TankKind,
    pub(crate) image: Canvas,
}

pub(crate) enum Session {
    Line(LineSession),
    Tank(TankSession),
}

#[cfg(not(target_os = "wasi"))]
thread_local! {
    static SLOTS: RefCell<Vec<Option<Session>>> = const { RefCell::new(Vec::new()) };
}

#[cfg(target_os = "wasi")]
static SLOTS: Mutex<Vec<Option<Session>>> = Mutex::new(Vec::new());

#[cold]
#[inline(never)]
fn handle_err(msg: &str) -> i32 {
    fail(ERR_HANDLE, msg.to_string())
}

#[inline(never)]
fn with_slots_dyn(f: &mut dyn FnMut(&mut Vec<Option<Session>>)) {
    #[cfg(not(target_os = "wasi"))]
    {
        SLOTS.with(|slots| f(&mut slots.borrow_mut()));
    }
    #[cfg(target_os = "wasi")]
    {
        let mut guard = match SLOTS.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard);
    }
}

#[inline(never)]
pub(crate) fn insert(session: Session) -> u32 {
    let mut session = Some(session);
    let mut handle = 0;
    with_slots_dyn(&mut |slots| {
        let Some(s) = session.take() else { return };
        if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some(s);
            handle = i as u32 + 1;
            return;
        }
        slots.push(Some(s));
        handle = slots.len() as u32;
    });
    handle
}

/// Runs `f` on session `h`, or returns `missing()` if there is none.
pub(crate) fn with_session<R>(
    h: u32,
    missing: impl FnOnce() -> R,
    f: impl FnOnce(&mut Session) -> R,
) -> R {
    let mut f = Some(f);
    let mut out = None;
    with_slots_dyn(&mut |slots| {
        if let Some(Some(s)) = slots.get_mut((h as usize).wrapping_sub(1)) {
            if let Some(func) = f.take() {
                out = Some(func(s));
            }
        }
    });
    match out {
        Some(v) => v,
        None => missing(),
    }
}

#[inline(never)]
fn with_line_dyn(h: u32, f: &mut dyn FnMut(&mut LineSession) -> i32) -> i32 {
    let mut res = ERR_HANDLE;
    with_slots_dyn(&mut |slots| {
        res = match slots.get_mut((h as usize).wrapping_sub(1)) {
            Some(Some(Session::Line(l))) => f(l),
            Some(Some(Session::Tank(_))) => {
                handle_err("that handle is a tank, not a string or pipe")
            }
            _ => handle_err("no such string or pipe"),
        };
    });
    res
}

pub(crate) fn with_line(h: u32, f: impl FnOnce(&mut LineSession) -> i32) -> i32 {
    let mut f = Some(f);
    with_line_dyn(h, &mut |l| match f.take() {
        Some(func) => func(l),
        None => OK,
    })
}

#[inline(never)]
fn with_tank_dyn(h: u32, f: &mut dyn FnMut(&mut TankSession) -> i32) -> i32 {
    let mut res = ERR_HANDLE;
    with_slots_dyn(&mut |slots| {
        res = match slots.get_mut((h as usize).wrapping_sub(1)) {
            Some(Some(Session::Tank(t))) => f(t),
            Some(Some(Session::Line(_))) => {
                handle_err("that handle is a string or pipe, not a tank")
            }
            _ => handle_err("no such tank"),
        };
    });
    res
}

pub(crate) fn with_tank(h: u32, f: impl FnOnce(&mut TankSession) -> i32) -> i32 {
    let mut f = Some(f);
    with_tank_dyn(h, &mut |t| match f.take() {
        Some(func) => func(t),
        None => OK,
    })
}

#[inline(never)]
pub(crate) fn new_line(instrument: Instrument) -> u32 {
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

pub(crate) fn image_of(s: &Session) -> &Canvas {
    match s {
        Session::Line(l) => &l.image,
        Session::Tank(t) => &t.image,
    }
}

#[inline(never)]
pub(crate) fn free_session(h: u32) -> i32 {
    let mut res = ERR_HANDLE;
    with_slots_dyn(&mut |slots| {
        res = match slots.get_mut((h as usize).wrapping_sub(1)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => handle_err("no such handle"),
        };
    });
    res
}
