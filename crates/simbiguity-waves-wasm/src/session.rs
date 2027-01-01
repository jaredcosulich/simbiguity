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

pub(crate) struct TankSession {
    pub(crate) tank: Tank,
    pub(crate) setup: DoubleSlit,
    pub(crate) image: Canvas,
    /// Whether the start-up transient has passed and the intensity on the
    /// screen is being averaged.
    pub(crate) settled: bool,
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

fn with_slots_mut<R>(f: impl FnOnce(&mut Vec<Option<Session>>) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        SLOTS.with(|slots| f(&mut slots.borrow_mut()))
    }
    #[cfg(target_os = "wasi")]
    {
        let mut guard = match SLOTS.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard)
    }
}

pub(crate) fn insert(session: Session) -> u32 {
    with_slots_mut(|slots| {
        if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some(session);
            return i as u32 + 1;
        }
        slots.push(Some(session));
        slots.len() as u32
    })
}

/// Runs `f` on session `h`, or returns `missing()` if there is none.
pub(crate) fn with_session<R>(
    h: u32,
    missing: impl FnOnce() -> R,
    f: impl FnOnce(&mut Session) -> R,
) -> R {
    with_slots_mut(|slots| match slots.get_mut((h as usize).wrapping_sub(1)) {
        Some(Some(s)) => f(s),
        _ => missing(),
    })
}

pub(crate) fn with_line(h: u32, f: impl FnOnce(&mut LineSession) -> i32) -> i32 {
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

pub(crate) fn with_tank(h: u32, f: impl FnOnce(&mut TankSession) -> i32) -> i32 {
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

pub(crate) fn free_session(h: u32) -> i32 {
    with_slots_mut(|slots| match slots.get_mut((h as usize).wrapping_sub(1)) {
        Some(slot @ Some(_)) => {
            *slot = None;
            OK
        }
        _ => fail(ERR_HANDLE, "no such handle".to_string()),
    })
}
