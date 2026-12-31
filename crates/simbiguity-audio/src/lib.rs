#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-audio
//!
//! Room acoustics and spatial audio computed from the room itself.
//!
//! Sound tells you where you are. A stone hall rings for seconds after a
//! footstep; a library full of carpet and books swallows it at once. A clock
//! in the next room is a muffled tick until someone opens the door. None of
//! that needs recorded reverb or hand-tuned effects: it follows from the
//! size of each room and what its surfaces are made of.
//!
//! # Quickstart
//!
//! See `examples/audio_quickstart.rs` for the full 10 × 8 × 4 m classroom
//! reverberation example (`cargo run -p simbiguity-audio --example audio_quickstart`).
//!
//! ```
//! use simbiguity_audio::{eyring_rt60, sabine_rt60};
//!
//! let sabine = sabine_rt60(320.0, 40.6).unwrap();
//! let eyring = eyring_rt60(320.0, 304.0, 40.6 / 304.0).unwrap();
//! assert!((sabine - 1.269).abs() < 1e-3);
//! assert!((eyring - 1.182).abs() < 1e-3);
//! assert!(eyring < sabine);
//! ```
//!
//! ## What this crate computes
//!
//! - [`acoustics`]: how long a room rings. Every surface soaks up a fraction
//!   α of the sound that hits it (its *absorption coefficient*, read from the
//!   shared [`simbiguity_materials`] catalog). Add up area × α over every
//!   surface and you have the room's total absorption `A`. **Sabine's
//!   formula** `T60 = 0.161·V/A` gives the time for a sound to fade by 60 dB;
//!   **Eyring's** refinement is better for rooms that absorb a lot.
//! - [`spatial`]: how loud a source is where you stand. Close up you hear
//!   the *direct* sound, which falls 6 dB every time the distance doubles
//!   (the inverse-square law); further away the room's *reverberant* sound
//!   takes over. Sound reaches the next room through the wall and the
//!   doorway between them; a closed door blocks far more than an open one,
//!   and blocks high notes most, which is why it sounds muffled.
//! - [`impulse`]: a room's *impulse response*, the sound of one clap in it,
//!   built from its reverberation time in each octave band. A browser's
//!   convolution reverb plays any dry sound through it.
//! - [`impact`]: the click of something hitting the floor, from its mass,
//!   speed and how long the contact lasts. A book on oak is a sharp crack; on
//!   carpet the pile stretches the contact out and the sound is a soft thud.
//! - [`modal`]: what a struck object itself sounds like. It rings at its
//!   natural *modes*, whose pitches follow from its shape (a bar, a plate,
//!   a ring) and its material's stiffness and density, and which die away
//!   at a rate set by the material's internal damping: steel rings, oak
//!   knocks.
//! - [`contact`]: how a contact drives those modes. Hertz contact theory
//!   turns the two materials into a contact time, which sets how bright a
//!   hit is; rolling and scraping turn a surface's tiny bumps and the
//!   contact speed into noise that the modes colour.
//! - [`materials`]: lookups into the shared catalog (absorption per octave
//!   band, transmission loss through a wall or door), so a room sounds like
//!   what it looks like.
//!
//! The crate takes plain data (rooms, doorways, sources and a listener) and
//! never depends on a renderer or another engine: a program converts its
//! house plan or physics contacts into these types and passes the numbers on.
//!
//! Everything is deterministic: the noise inside an impulse response comes
//! from an explicitly seeded [`simbiguity_core::rng::Rng`], so the same room
//! and seed always give the same samples.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for
//! `std::error::Error` impls.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod acoustics;
pub mod binaural;
pub mod contact;
pub mod error;
pub mod impact;
pub mod impulse;
pub mod materials;
pub mod modal;
mod modal_synth;
pub mod scene;
pub mod soundscape;
pub mod spatial;

pub use acoustics::{eyring_rt60, sabine_rt60, Room, Surface};
pub use binaural::{
    head_shadow_alpha, head_shadow_gain_db, head_shadow_iir, woodworth_itd, Ears, HEAD_RADIUS,
};
pub use contact::{
    contact_spectrum, effective_modulus, rolling_contact_width, slide, strike, Collision, Hit,
    Slide,
};
pub use error::AudioError;
pub use impact::{contact_time, impact_sound, Impact};
pub use impulse::{impulse_response, measure_rt60, schroeder_decay_db};
pub use modal::{modes, t60, Ends, Mode, Shape, Solid};
pub use scene::Scene;
pub use soundscape::{
    SoundEvent, SoundEventKind, Soundscape, SoundscapeSnapshot, WorldInput, FOOTSTEP_VARIANTS,
    MAX_VOICES, RUSTLE_THRESHOLD_M_S, STEP_DT, STRIDE_M, TICKS_PER_S,
};
pub use spatial::{inverse_square_drop_db, Heard, Listener, Portal, PortalId, RoomId, Source};

/// The six octave-band centre frequencies, in hertz, every per-band array in
/// this crate is indexed by: 125, 250, 500, 1000, 2000 and 4000 Hz.
pub const BANDS_HZ: [f64; 6] = simbiguity_materials::OCTAVE_BANDS_HZ;

/// The speed of sound in air at 20 °C, in metres per second.
pub const SPEED_OF_SOUND: f64 = 343.0;

/// The CD audio sample rate, in samples per second, used for every sound
/// this crate generates.
pub const SAMPLE_RATE: f64 = 44_100.0;
