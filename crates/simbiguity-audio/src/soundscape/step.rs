//! Fixed-step soundscape simulation: gait footsteps, clock beats, curtain
//! rustle, binaural event emission, and deterministic voice-cap enforcement.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::LN_10;
use simbiguity_core::Rng;
use simbiguity_geometry::EmitterKind;
use simbiguity_math::float::{exp, ln, sqrt};

use crate::binaural::Ears;
use crate::scene::Scene;
use crate::spatial::{Listener, RoomId, Source};
use crate::SAMPLE_RATE;

use super::{
    ActiveVoice, SoundEvent, SoundEventKind, Soundscape, WorldInput, FOOTSTEP_VARIANTS, MAX_VOICES,
    RUSTLE_THRESHOLD_M_S, STEP_DT, STRIDE_M, TICKS_PER_S,
};

const RUSTLE_GRAIN_RATE_HZ: f64 = 8.0;
const FULL_SCALE_DB: f64 = 62.0;
const FOOTSTEP_POWER_DB: f64 = 58.0;
const CLOCK_POWER_DB: f64 = 56.0;
const CURTAIN_REF_POWER_DB: f64 = 46.0;
const STRIDE_EPS: f64 = 1e-9;

impl Soundscape {
    /// Advances the soundscape by one fixed `1/60 s` step with `input` and
    /// returns the sound playback commands emitted during this step.
    #[inline(never)]
    pub fn step(&mut self, input: &WorldInput) -> &[SoundEvent] {
        self.step_count = self.step_count.wrapping_add(1);
        self.events.clear();

        for v in &mut self.active_voices {
            v.remaining_s -= STEP_DT;
        }
        self.active_voices.retain(|v| v.remaining_s > 0.0);

        if !input.door_open.is_empty() {
            let n = input.door_open.len().min(self.portal_openings.len());
            for i in 0..n {
                let open = input.door_open[i];
                if open.is_finite() && (0.0..=1.0).contains(&open) {
                    let _ = self.set_portal(i, open);
                }
            }
        }

        if !input.eye.iter().all(|v| v.is_finite()) || !input.yaw.is_finite() {
            return &self.events;
        }

        let listener_room = self.room_for_point(input.eye);
        let listener = Listener {
            room: listener_room,
            position: [input.eye[0], input.eye[2]],
            facing: -input.yaw,
        };

        let mut candidates: Vec<SoundEvent> = Vec::new();
        self.step_gait(input, listener_room, &listener, &mut candidates);
        self.step_clocks(input, &listener, &mut candidates);
        self.step_curtain(input, &listener, &mut candidates);
        self.cap_and_commit_voices(candidates);
        &self.events
    }

    fn step_gait(
        &mut self,
        input: &WorldInput,
        listener_room: RoomId,
        listener: &Listener,
        candidates: &mut Vec<SoundEvent>,
    ) {
        let prev_eye = self.last_eye.replace(input.eye);
        let Some(prev) = prev_eye else {
            return;
        };
        let dx = input.eye[0] - prev[0];
        let dz = input.eye[2] - prev[2];
        let dist = sqrt(dx * dx + dz * dz);
        if !input.grounded || dist <= 0.0 {
            return;
        }
        let before = self.stride_accum;
        self.stride_accum += dist;
        while self.stride_accum + STRIDE_EPS >= STRIDE_M {
            let crossed = (STRIDE_M - before).max(0.0);
            let frac = (crossed / dist).clamp(0.0, 1.0);
            let offset_samples = frac * STEP_DT * SAMPLE_RATE;
            self.stride_accum = (self.stride_accum - STRIDE_M).max(0.0);

            let mat_idx = self.floor_material_at(listener_room.index(), input.eye[0], input.eye[2]);
            if let Some(base) = self.footstep_bank_for(mat_idx) {
                let mut rng = Rng::with_stream(self.seed, self.footstep_count);
                let variant = rng.range_u32(0, FOOTSTEP_VARIANTS as u32) as usize;
                self.footstep_count = self.footstep_count.wrapping_add(1);
                let src = Source::new(
                    listener_room,
                    [input.eye[0], input.eye[2]],
                    FOOTSTEP_POWER_DB,
                );
                push_heard_event(
                    candidates,
                    &self.scene,
                    &src,
                    listener,
                    input.yaw,
                    Some([0.0, -1.0, 0.0]),
                    None,
                    input.eye,
                    SoundEventKind::Footstep,
                    base + variant,
                    offset_samples,
                );
            }
        }
    }

    fn step_clocks(
        &mut self,
        input: &WorldInput,
        listener: &Listener,
        candidates: &mut Vec<SoundEvent>,
    ) {
        let clock_before = self.clock_phase;
        let clock_inc = TICKS_PER_S * STEP_DT;
        self.clock_phase += clock_inc;
        while self.clock_phase + 1e-12 >= 1.0 {
            let frac = ((1.0 - clock_before) / clock_inc).clamp(0.0, 1.0);
            let offset_samples = frac * STEP_DT * SAMPLE_RATE;
            self.clock_phase = (self.clock_phase - 1.0).max(0.0);
            for emitter in &self.layout.emitters {
                if emitter.kind != EmitterKind::Clock {
                    continue;
                }
                let src = Source::new(
                    RoomId(usize::from(emitter.room)),
                    [emitter.position[0], emitter.position[2]],
                    CLOCK_POWER_DB,
                );
                push_heard_event(
                    candidates,
                    &self.scene,
                    &src,
                    listener,
                    input.yaw,
                    None,
                    Some(emitter),
                    input.eye,
                    SoundEventKind::Clock,
                    self.clock_bank,
                    offset_samples,
                );
            }
        }
    }

    fn step_curtain(
        &mut self,
        input: &WorldInput,
        listener: &Listener,
        candidates: &mut Vec<SoundEvent>,
    ) {
        let speed = if input.curtain_speed.is_finite() {
            input.curtain_speed
        } else {
            0.0
        };
        if speed < RUSTLE_THRESHOLD_M_S {
            self.curtain_phase = 0.0;
            return;
        }
        let phase_before = self.curtain_phase;
        let inc = RUSTLE_GRAIN_RATE_HZ * STEP_DT;
        self.curtain_phase += inc;
        let trigger = phase_before == 0.0 || self.curtain_phase + 1e-12 >= 1.0;
        if !trigger {
            return;
        }
        let frac = if phase_before == 0.0 {
            0.0
        } else {
            ((1.0 - phase_before) / inc).clamp(0.0, 1.0)
        };
        if self.curtain_phase + 1e-12 >= 1.0 {
            self.curtain_phase = (self.curtain_phase - 1.0).max(0.0);
        }
        let offset_samples = frac * STEP_DT * SAMPLE_RATE;
        // Power ∝ v² ⇒ Lw = CURTAIN_REF_POWER_DB + 20·log10(v).
        let power_db = CURTAIN_REF_POWER_DB + 20.0 * ln(speed) / LN_10;
        for emitter in &self.layout.emitters {
            if emitter.kind != EmitterKind::Curtain {
                continue;
            }
            let src = Source::new(
                RoomId(usize::from(emitter.room)),
                [emitter.position[0], emitter.position[2]],
                power_db,
            );
            push_heard_event(
                candidates,
                &self.scene,
                &src,
                listener,
                input.yaw,
                None,
                Some(emitter),
                input.eye,
                SoundEventKind::Curtain,
                self.curtain_bank,
                offset_samples,
            );
        }
    }

    fn cap_and_commit_voices(&mut self, mut candidates: Vec<SoundEvent>) {
        if candidates.len() > MAX_VOICES {
            sort_events_desc(&mut candidates);
            candidates.truncate(MAX_VOICES);
        }

        if self.active_voices.len() + candidates.len() > MAX_VOICES {
            sort_events_desc(&mut candidates);
            let mut merged: Vec<(f64, bool, usize)> =
                Vec::with_capacity(self.active_voices.len() + candidates.len());
            for (i, v) in self.active_voices.iter().enumerate() {
                merged.push((v.gain, false, i));
            }
            for (i, c) in candidates.iter().enumerate() {
                merged.push((c.gain, true, i));
            }
            for i in 1..merged.len() {
                let mut j = i;
                while j > 0 && merged_precedes(merged[j], merged[j - 1]) {
                    merged.swap(j - 1, j);
                    j -= 1;
                }
            }
            merged.truncate(MAX_VOICES);

            let mut keep_active = vec![false; self.active_voices.len()];
            let mut keep_cand = vec![false; candidates.len()];
            for &(_, is_new, idx) in &merged {
                if is_new {
                    keep_cand[idx] = true;
                } else {
                    keep_active[idx] = true;
                }
            }
            let mut next_active = Vec::with_capacity(MAX_VOICES);
            for (i, v) in self.active_voices.iter().enumerate() {
                if keep_active[i] {
                    next_active.push(*v);
                }
            }
            self.active_voices = next_active;
            let mut kept_cands = Vec::with_capacity(MAX_VOICES);
            for (i, c) in candidates.into_iter().enumerate() {
                if keep_cand[i] {
                    kept_cands.push(c);
                }
            }
            let limit = MAX_VOICES.saturating_sub(self.active_voices.len());
            kept_cands.truncate(limit);
            candidates = kept_cands;
        }

        for ev in &candidates {
            let dur = self
                .bank_durations_s
                .get(ev.bank)
                .copied()
                .unwrap_or(STEP_DT);
            if self.active_voices.len() < MAX_VOICES {
                self.active_voices.push(ActiveVoice {
                    remaining_s: dur,
                    gain: ev.gain,
                });
            }
        }
        self.events = candidates;
    }

    fn room_for_point(&self, eye: [f64; 3]) -> RoomId {
        if let Some(r) = self.scene.room_at([eye[0], eye[2]]) {
            return r;
        }
        let mut best = 0usize;
        let mut best_d2 = f64::INFINITY;
        for (i, r) in self.layout.rooms.iter().enumerate() {
            let cx = eye[0].clamp(r.min[0], r.max[0]);
            let cz = eye[2].clamp(r.min[2], r.max[2]);
            let dx = eye[0] - cx;
            let dz = eye[2] - cz;
            let d2 = dx * dx + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
                best = i;
            }
        }
        RoomId(best)
    }

    fn floor_material_at(&self, room: usize, x: f64, z: f64) -> u16 {
        let mut mat = self.layout.rooms.get(room).map_or(0, |r| r.floor);
        for p in &self.layout.patches {
            if usize::from(p.room) == room && p.contains_xz(x, z) {
                mat = p.material;
            }
        }
        mat
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn push_heard_event(
    out: &mut Vec<SoundEvent>,
    scene: &Scene,
    src: &Source,
    listener: &Listener,
    yaw: f64,
    fixed_dir: Option<[f64; 3]>,
    emitter: Option<&simbiguity_geometry::Emitter>,
    eye: [f64; 3],
    kind: SoundEventKind,
    bank: usize,
    offset_samples: f64,
) {
    let Ok(heard) = scene.hear(src, listener) else {
        return;
    };
    let dir = match (fixed_dir, emitter) {
        (Some(d), _) => d,
        (None, Some(em)) => apparent_dir(listener.room.index(), eye, em, &heard),
        (None, None) => [0.0, -1.0, 0.0],
    };
    out.push(SoundEvent {
        kind,
        bank,
        offset_samples,
        gain: gain_from_db(heard.broadband_db),
        dry: sqrt(heard.direct_fraction.clamp(0.0, 1.0)),
        wet: sqrt((1.0 - heard.direct_fraction).clamp(0.0, 1.0)),
        room: listener.room.index(),
        cutoff_hz: heard.cutoff_hz,
        ears: Ears::for_direction(yaw, dir),
    });
}

fn event_precedes(a: &SoundEvent, b: &SoundEvent) -> bool {
    match b.gain.total_cmp(&a.gain) {
        core::cmp::Ordering::Less => true,
        core::cmp::Ordering::Greater => false,
        core::cmp::Ordering::Equal => {
            (a.kind, a.bank, a.offset_samples.to_bits())
                < (b.kind, b.bank, b.offset_samples.to_bits())
        }
    }
}

fn sort_events_desc(events: &mut [SoundEvent]) {
    for i in 1..events.len() {
        let mut j = i;
        while j > 0 && event_precedes(&events[j], &events[j - 1]) {
            events.swap(j - 1, j);
            j -= 1;
        }
    }
}

fn merged_precedes(a: (f64, bool, usize), b: (f64, bool, usize)) -> bool {
    match b.0.total_cmp(&a.0) {
        core::cmp::Ordering::Less => true,
        core::cmp::Ordering::Greater => false,
        core::cmp::Ordering::Equal => (b.1, a.2) < (a.1, b.2),
    }
}

fn gain_from_db(level_db: f64) -> f64 {
    if !level_db.is_finite() || level_db <= -350.0 {
        return 0.0;
    }
    exp((level_db - FULL_SCALE_DB) * LN_10 / 20.0).clamp(0.0, 2.0)
}

fn apparent_dir(
    listener_room: usize,
    eye: [f64; 3],
    emitter: &simbiguity_geometry::Emitter,
    heard: &crate::spatial::Heard,
) -> [f64; 3] {
    if listener_room == usize::from(emitter.room) {
        [
            emitter.position[0] - eye[0],
            emitter.position[1] - eye[1],
            emitter.position[2] - eye[2],
        ]
    } else {
        [
            heard.apparent_position[0] - eye[0],
            0.0,
            heard.apparent_position[1] - eye[2],
        ]
    }
}
