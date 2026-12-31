//! Fixed-step physically based soundscape for walkable 3D scenes: footsteps
//! driven by Hertz contact on the floor material underfoot, ticking clocks
//! heard through rooms and doors, rustling cloth curtains driven by cloth
//! speed, room impulse responses, and per-ear binaural cues.
//!
//! All physics and bookkeeping live here in Rust; JavaScript only uploads the
//! pre-built sample banks and room impulse responses once and schedules the
//! [`SoundEvent`] command buffer emitted each 1/60 s step.

pub(crate) mod scene_build;
mod step;
mod synth;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_geometry::{material_id, AcousticLayout};

use crate::binaural::Ears;
use crate::error::AudioError;
use crate::impulse::impulse_response;
use crate::scene::Scene;
use crate::spatial::{PortalId, RoomId};
use crate::SAMPLE_RATE;

use scene_build::build_scene;
use synth::{synth_clock_tick, synth_curtain_rustle, synth_footstep};

/// Fixed simulation step duration, seconds (60 Hz).
pub const STEP_DT: f64 = 1.0 / 60.0;

/// Horizontal walking distance between consecutive footfalls, metres.
pub const STRIDE_M: f64 = 0.70;

/// Clock escapement beat rate, ticks per second (a 2 Hz mantel/alarm clock).
pub const TICKS_PER_S: f64 = 2.0;

/// Curtain mean cloth speed below which rustling is completely silent, m/s.
pub const RUSTLE_THRESHOLD_M_S: f64 = 0.02;

/// Maximum simultaneously active voices per step (quietest dropped first).
pub const MAX_VOICES: usize = 16;

/// Number of deterministic footstep timbre variants synthesized per floor material.
pub const FOOTSTEP_VARIANTS: usize = 4;

const MAX_IR_SECONDS: f64 = 2.0;

/// What kind of physical source produced a [`SoundEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SoundEventKind {
    /// A footstep heel strike on the floor material underfoot.
    Footstep = 0,
    /// One tick of a mechanical clock escapement.
    Clock = 1,
    /// One short grain of cloth curtain rustle.
    Curtain = 2,
}

/// One sound playback command emitted by [`Soundscape::step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundEvent {
    /// Source category.
    pub kind: SoundEventKind,
    /// Index into [`Soundscape::banks`].
    pub bank: usize,
    /// Sub-step start offset in samples within this `1/60 s` step.
    pub offset_samples: f64,
    /// Linear broadband amplitude gain.
    pub gain: f64,
    /// Dry-path linear gain (`√direct_fraction`).
    pub dry: f64,
    /// Reverb-send linear gain (`√(1 − direct_fraction)`).
    pub wet: f64,
    /// Listener's room identifier selecting the room impulse response convolver.
    pub room: RoomId,
    /// Low-pass occlusion cutoff in Hz (`20_000.0` when unmuffled).
    pub cutoff_hz: f64,
    /// Per-ear binaural delay and head-shadow IIR filters.
    pub ears: Ears,
}

/// Per-step listener pose and scene telemetry fed into [`Soundscape::step`].
#[derive(Debug, Clone, PartialEq)]
pub struct WorldInput {
    /// Listener eye position `[x, y, z]` in world metres.
    pub eye: [f64; 3],
    /// Listener heading yaw in radians (`0` faces `−Z`, positive turns left).
    pub yaw: f64,
    /// Whether the walker is currently on the ground (`false` while falling).
    pub grounded: bool,
    /// Optional portal opening overrides (`0.0..=1.0`); empty leaves portals unchanged.
    pub door_open: Vec<f64>,
    /// Mean cloth curtain particle speed in m/s (`0.0` when still or absent).
    pub curtain_speed: f64,
}

impl Default for WorldInput {
    fn default() -> WorldInput {
        WorldInput {
            eye: [0.0, 1.6, 0.0],
            yaw: 0.0,
            grounded: true,
            door_open: Vec::new(),
            curtain_speed: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ActiveVoice {
    pub(super) remaining_s: f64,
    pub(super) gain: f64,
}

/// Exact restorable snapshot of [`Soundscape`]'s mutable simulation state
/// (excluding immutable pre-built sample banks and room IRs).
#[derive(Debug, Clone, PartialEq)]
pub struct SoundscapeSnapshot {
    step_count: u64,
    last_eye: Option<[f64; 3]>,
    stride_accum: f64,
    footstep_count: u64,
    clock_phase: f64,
    curtain_phase: f64,
    portal_openings: Vec<f64>,
    active_voices: Vec<ActiveVoice>,
    pending_input: WorldInput,
    events: Vec<SoundEvent>,
}

/// Physically based fixed-step soundscape built from an [`AcousticLayout`].
#[derive(Debug, Clone)]
pub struct Soundscape {
    pub(super) layout: AcousticLayout,
    pub(super) scene: Scene,
    pub(super) portal_map: Vec<Option<PortalId>>,
    pub(super) portal_openings: Vec<f64>,
    pub(super) banks: Vec<Vec<f32>>,
    pub(super) bank_durations_s: Vec<f64>,
    pub(super) footstep_banks: Vec<(u16, usize)>,
    pub(super) clock_bank: usize,
    pub(super) curtain_bank: usize,
    pub(super) irs: Vec<Vec<f32>>,
    pub(super) seed: u64,
    pub(super) step_count: u64,
    pub(super) last_eye: Option<[f64; 3]>,
    pub(super) stride_accum: f64,
    pub(super) footstep_count: u64,
    pub(super) clock_phase: f64,
    pub(super) curtain_phase: f64,
    pub(super) active_voices: Vec<ActiveVoice>,
    pub(super) pending_input: WorldInput,
    pub(super) events: Vec<SoundEvent>,
}

impl Soundscape {
    /// Builds a [`Soundscape`] from a validated [`AcousticLayout`]: constructs
    /// the acoustic [`Scene`], computes each room's Eyring impulse response,
    /// and pre-synthesizes all footstep, clock-tick and curtain-rustle sample
    /// banks deterministically from `seed`.
    #[inline(never)]
    pub fn from_layout(layout: &AcousticLayout, seed: u64) -> Result<Soundscape, AudioError> {
        layout
            .validate()
            .map_err(|_| AudioError::InvalidParameter("acoustic layout"))?;
        if layout.rooms.is_empty() {
            return Err(AudioError::InvalidParameter("at least one room required"));
        }

        let (scene, portal_map) = build_scene(layout)?;
        let mut irs = Vec::with_capacity(scene.rooms().len());
        for (idx, placed) in scene.rooms().iter().enumerate() {
            let mut rt60 = placed.room.rt60_eyring()?;
            for t in &mut rt60 {
                if *t < 0.05 {
                    *t = 0.05;
                }
            }
            let room_seed = seed ^ ((idx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            irs.push(impulse_response(
                &rt60,
                SAMPLE_RATE,
                MAX_IR_SECONDS,
                room_seed,
            )?);
        }

        let mut floor_mats: Vec<u16> = Vec::new();
        for r in &layout.rooms {
            if !floor_mats.contains(&r.floor) {
                floor_mats.push(r.floor);
            }
        }
        for p in &layout.patches {
            if !floor_mats.contains(&p.material) {
                floor_mats.push(p.material);
            }
        }
        // Small insertion sort (typically 1–4 materials) avoids pulling std's
        // driftsort machinery into WASM bridges.
        for i in 1..floor_mats.len() {
            let mut j = i;
            while j > 0 && floor_mats[j - 1] > floor_mats[j] {
                floor_mats.swap(j - 1, j);
                j -= 1;
            }
        }

        let mut banks: Vec<Vec<f32>> = Vec::with_capacity(floor_mats.len() * FOOTSTEP_VARIANTS + 2);
        let mut bank_durations_s: Vec<f64> = Vec::with_capacity(banks.capacity());
        let mut footstep_banks: Vec<(u16, usize)> = Vec::with_capacity(floor_mats.len());

        for mat_idx in floor_mats {
            let mat_name =
                material_id(mat_idx).ok_or(AudioError::Material("unknown material id"))?;
            let base = banks.len();
            for variant in 0..FOOTSTEP_VARIANTS {
                let samples = synth_footstep(mat_name, seed, mat_idx, variant)?;
                bank_durations_s.push(samples.len() as f64 / SAMPLE_RATE);
                banks.push(samples);
            }
            footstep_banks.push((mat_idx, base));
        }

        let clock_bank = banks.len();
        let clock_samples = synth_clock_tick()?;
        bank_durations_s.push(clock_samples.len() as f64 / SAMPLE_RATE);
        banks.push(clock_samples);

        let curtain_bank = banks.len();
        let curtain_samples = synth_curtain_rustle(seed);
        bank_durations_s.push(curtain_samples.len() as f64 / SAMPLE_RATE);
        banks.push(curtain_samples);

        let portal_openings: Vec<f64> = layout.portals.iter().map(|p| p.open).collect();

        Ok(Soundscape {
            layout: layout.clone(),
            scene,
            portal_map,
            portal_openings,
            banks,
            bank_durations_s,
            footstep_banks,
            clock_bank,
            curtain_bank,
            irs,
            seed,
            step_count: 0,
            last_eye: None,
            stride_accum: 0.0,
            footstep_count: 0,
            clock_phase: 0.0,
            curtain_phase: 0.0,
            active_voices: Vec::with_capacity(MAX_VOICES),
            pending_input: WorldInput::default(),
            events: Vec::with_capacity(MAX_VOICES),
        })
    }

    /// The acoustic [`Scene`] built from the layout.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Pre-synthesized mono sample banks (`f32` at [`SAMPLE_RATE`]).
    pub fn banks(&self) -> &[Vec<f32>] {
        &self.banks
    }

    /// Pre-synthesized per-room impulse responses (`f32` at [`SAMPLE_RATE`]).
    pub fn impulse_responses(&self) -> &[Vec<f32>] {
        &self.irs
    }

    /// Pre-synthesized impulse response for `room`, if it exists.
    pub fn impulse_response(&self, room: RoomId) -> Option<&[f32]> {
        self.irs.get(room.index()).map(Vec::as_slice)
    }

    /// First sample bank index for footsteps on catalog material `mat_idx`
    /// (`FOOTSTEP_VARIANTS` consecutive entries start here).
    pub fn footstep_bank_for(&self, mat_idx: u16) -> Option<usize> {
        self.footstep_banks
            .binary_search_by_key(&mat_idx, |&(m, _)| m)
            .ok()
            .map(|k| self.footstep_banks[k].1)
    }

    /// Sample bank index for the clock escapement tick.
    pub fn clock_bank(&self) -> usize {
        self.clock_bank
    }

    /// Sample bank index for the curtain rustle grain.
    pub fn curtain_bank(&self) -> usize {
        self.curtain_bank
    }

    /// Events emitted during the most recent step.
    pub fn last_events(&self) -> &[SoundEvent] {
        &self.events
    }

    /// Updates layout portal `index`'s opening fraction (`0.0` shut to `1.0`
    /// open). Exterior portals (such as windows) accept and store the opening;
    /// interior portals update the underlying [`Scene`] immediately.
    pub fn set_portal(&mut self, index: usize, open: f64) -> Result<(), AudioError> {
        if !(open.is_finite() && (0.0..=1.0).contains(&open)) {
            return Err(AudioError::InvalidParameter("portal opening"));
        }
        let slot = self
            .portal_openings
            .get_mut(index)
            .ok_or(AudioError::InvalidParameter("portal index"))?;
        *slot = open;
        if let Some(Some(scene_idx)) = self.portal_map.get(index) {
            if let Some(p) = self.scene.portal_mut(*scene_idx) {
                p.set_open(open)?;
            }
        }
        Ok(())
    }

    /// Number of currently live voices tracked by the voice-cap governor.
    pub fn active_voice_count(&self) -> usize {
        self.active_voices.len()
    }
}

impl Simulation for Soundscape {
    type State = Vec<SoundEvent>;
    type Input = WorldInput;

    fn step(&mut self, _dt: Seconds) {
        let input = self.pending_input.clone();
        let _ = Soundscape::step(self, &input);
    }

    fn apply(&mut self, input: WorldInput) {
        self.pending_input = input;
    }

    fn state(&self) -> &Vec<SoundEvent> {
        &self.events
    }
}

impl Snapshot for Soundscape {
    type Snapshot = SoundscapeSnapshot;

    fn snapshot(&self) -> SoundscapeSnapshot {
        SoundscapeSnapshot {
            step_count: self.step_count,
            last_eye: self.last_eye,
            stride_accum: self.stride_accum,
            footstep_count: self.footstep_count,
            clock_phase: self.clock_phase,
            curtain_phase: self.curtain_phase,
            portal_openings: self.portal_openings.clone(),
            active_voices: self.active_voices.clone(),
            pending_input: self.pending_input.clone(),
            events: self.events.clone(),
        }
    }

    fn restore(&mut self, snapshot: &SoundscapeSnapshot) {
        self.step_count = snapshot.step_count;
        self.last_eye = snapshot.last_eye;
        self.stride_accum = snapshot.stride_accum;
        self.footstep_count = snapshot.footstep_count;
        self.clock_phase = snapshot.clock_phase;
        self.curtain_phase = snapshot.curtain_phase;
        self.active_voices = snapshot.active_voices.clone();
        self.pending_input = snapshot.pending_input.clone();
        self.events = snapshot.events.clone();
        for (i, &open) in snapshot.portal_openings.iter().enumerate() {
            let _ = self.set_portal(i, open);
        }
    }
}
