//! Deterministic staged streaming loader for the walkable world (`WorldStream`).
//!
//! Each atomic sub-step runs a fixed piece of work independent of slice size:
//! 1. `Core` (completed inside `render_world_new`): cottage, pad, inner 3
//!    clipmap rings, sky, probes.
//! 2. `Rings`: outer clipmap rings `3..7`, one ring per sub-step.
//! 3. `Rocks`: 10 000 two-species boulders in 1 000-instance slices, excluding
//!    the cottage pad.
//! 4. `Fields`: `LandscapeSimFields::build` hydrology/moisture/snow followed by
//!    per-ring layered splat re-baking (`0..7`).
//! 5. `Colliders`: local terrain + rock + cottage collider patch.
//! 6. `Done`: canonical clipmap version so streamed and eager builds match bit
//!    for bit.

use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_physics::MeshCollider;
use simbiguity_render::{FrameBuf, Scene};

use crate::landscape_fields::{LandscapeSimFields, DEFAULT_RAIN_WETNESS};
use crate::landscape_rocks::{build_local_colliders_with_rocks, RockScatterState};
use crate::landscape_scene::ROCK_INSTANCE_COUNT;
use crate::world_scene::{
    SitePad, WorldHeightfield, CORE_CLIPMAP_LEVELS, FULL_CLIPMAP_LEVELS, ROCK_PAD_EXCLUDE_XZ,
};

/// Number of boulders scattered per atomic `Rocks` sub-step.
pub const ROCK_SLICE_COUNT: usize = 1_000;

/// Streaming stage reported by `render_world_stream_step` and readouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum StreamStage {
    /// Core cottage + inner rings ready (initial frame).
    Core = 0,
    /// Outer clipmap levels streaming in.
    Rings = 1,
    /// Instanced boulder slices scattering.
    Rocks = 2,
    /// Watershed hydrology, soil moisture, snow and layered clipmap splats.
    Fields = 3,
    /// Local terrain + rock + cottage colliders.
    Colliders = 4,
    /// All stages complete; scene matches eager build bit-for-bit.
    Done = 5,
}

/// Deterministic incremental world-streaming state machine.
pub struct WorldStream {
    stage: StreamStage,
    next_ring: usize,
    rock_species: usize,
    rock_states: [RockScatterState; 2],
    fields_built: bool,
    fields_next_ring: usize,
    completed_steps: usize,
    total_steps: usize,
    /// Per-stage accumulated wall-clock build time in milliseconds:
    /// `[Core, Rings, Rocks, Fields, Colliders]`.
    pub stage_ms: [f64; 5],
}

impl WorldStream {
    /// Creates a new stream positioned immediately after `Core` completes.
    pub fn new(seed: u64, core_ms: f64) -> WorldStream {
        let half = ROCK_INSTANCE_COUNT / 2;
        let ring_steps = FULL_CLIPMAP_LEVELS.saturating_sub(CORE_CLIPMAP_LEVELS);
        let rock_steps = ROCK_INSTANCE_COUNT.div_ceil(ROCK_SLICE_COUNT);
        let field_steps = 1 + FULL_CLIPMAP_LEVELS;
        let total_steps = 1 + ring_steps + rock_steps + field_steps + 1;
        WorldStream {
            stage: StreamStage::Rings,
            next_ring: CORE_CLIPMAP_LEVELS,
            rock_species: 0,
            rock_states: [
                RockScatterState::new(
                    half,
                    2026u64.wrapping_add(seed),
                    0,
                    Some(ROCK_PAD_EXCLUDE_XZ),
                ),
                RockScatterState::new(
                    ROCK_INSTANCE_COUNT - half,
                    4052u64.wrapping_add(seed),
                    1,
                    Some(ROCK_PAD_EXCLUDE_XZ),
                ),
            ],
            fields_built: false,
            fields_next_ring: 0,
            completed_steps: 1,
            total_steps,
            stage_ms: [core_ms, 0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Current streaming stage.
    pub fn stage(&self) -> StreamStage {
        self.stage
    }

    /// `true` once all stages have finished.
    pub fn is_done(&self) -> bool {
        self.stage == StreamStage::Done
    }

    /// Percentage complete in `[0.0, 100.0]`.
    pub fn progress_pct(&self) -> f64 {
        if self.stage == StreamStage::Done {
            100.0
        } else {
            ((self.completed_steps as f64) / (self.total_steps.max(1) as f64) * 100.0)
                .clamp(0.0, 99.9)
        }
    }

    /// Advances deterministic streaming work until `budget_ms` is spent (or
    /// `Done` is reached). Always performs at least one atomic sub-step unless
    /// already `Done`. Time is read only to decide *when to yield*, never
    /// *what* to build, so final state is bit-identical for every budget.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn step(
        &mut self,
        scene: &mut Scene,
        pad: &SitePad,
        fields: &mut Option<LandscapeSimFields>,
        colliders: &mut Vec<MeshCollider>,
        collider_center: &mut (f64, f64),
        static_colliders: &[MeshCollider],
        door_closed_collider: Option<&MeshCollider>,
        door_open: bool,
        rock_colliders: &[Option<TriMesh>; 2],
        cam_xz: (f64, f64),
        buf: &mut FrameBuf,
        budget_ms: f64,
    ) -> StreamStage {
        if self.stage == StreamStage::Done {
            return StreamStage::Done;
        }
        let run_all = budget_ms.is_infinite() || budget_ms >= 1_000.0;
        let limit_ms = if budget_ms.is_finite() {
            budget_ms.max(0.0)
        } else {
            f64::INFINITY
        };

        #[cfg(not(target_arch = "wasm32"))]
        let t_start = std::time::Instant::now();

        loop {
            let stage_idx = (self.stage as usize).min(4);
            #[cfg(not(target_arch = "wasm32"))]
            let t_step = std::time::Instant::now();

            self.run_one_substep(
                scene,
                pad,
                fields,
                colliders,
                collider_center,
                static_colliders,
                door_closed_collider,
                door_open,
                rock_colliders,
                cam_xz,
                buf,
            );

            #[cfg(not(target_arch = "wasm32"))]
            {
                let dt_ms = t_step.elapsed().as_secs_f64() * 1000.0;
                self.stage_ms[stage_idx] += dt_ms;
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = stage_idx;
            }

            if self.stage == StreamStage::Done {
                break;
            }
            if !run_all {
                #[cfg(target_arch = "wasm32")]
                {
                    // On wasm32 (no std::time::Instant), run one bounded atomic
                    // sub-step per call; the JS loop paces slices with
                    // `performance.now()`.
                    let _ = limit_ms;
                    break;
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    if t_start.elapsed().as_secs_f64() * 1000.0 >= limit_ms {
                        break;
                    }
                }
            }
        }
        self.stage
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn run_one_substep(
        &mut self,
        scene: &mut Scene,
        pad: &SitePad,
        fields: &mut Option<LandscapeSimFields>,
        colliders: &mut Vec<MeshCollider>,
        collider_center: &mut (f64, f64),
        static_colliders: &[MeshCollider],
        door_closed_collider: Option<&MeshCollider>,
        door_open: bool,
        rock_colliders: &[Option<TriMesh>; 2],
        cam_xz: (f64, f64),
        buf: &mut FrameBuf,
    ) {
        match self.stage {
            StreamStage::Core => {
                self.stage = StreamStage::Rings;
            }
            StreamStage::Rings => {
                if self.next_ring < FULL_CLIPMAP_LEVELS {
                    let lv = self.next_ring;
                    if let Some(t) = scene.terrain.as_mut() {
                        let hf = WorldHeightfield {
                            pad,
                            fields: fields.as_ref(),
                        };
                        t.clipmap.active_levels = (lv + 1).min(FULL_CLIPMAP_LEVELS);
                        t.clipmap
                            .update_layered_range(cam_xz.0, cam_xz.1, &hf, lv, lv + 1);
                    }
                    self.next_ring += 1;
                    self.completed_steps += 1;
                }
                if self.next_ring >= FULL_CLIPMAP_LEVELS {
                    self.stage = StreamStage::Rocks;
                }
            }
            StreamStage::Rocks => {
                let sp = self.rock_species;
                if sp < 2 {
                    if let Some(set) = scene.instance_sets.get_mut(sp) {
                        self.rock_states[sp].step_slice(pad, ROCK_SLICE_COUNT, &mut set.transforms);
                    }
                    self.completed_steps += 1;
                    if self.rock_states[sp].is_done() {
                        self.rock_species += 1;
                    }
                }
                if self.rock_species >= 2 {
                    self.stage = StreamStage::Fields;
                }
            }
            StreamStage::Fields => {
                if !self.fields_built {
                    *fields = Some(LandscapeSimFields::build(&pad.base, DEFAULT_RAIN_WETNESS));
                    if let Some(t) = scene.terrain.as_mut() {
                        t.clipmap.invalidate();
                    }
                    self.fields_built = true;
                    self.fields_next_ring = 0;
                    self.completed_steps += 1;
                } else if self.fields_next_ring < FULL_CLIPMAP_LEVELS {
                    let lv = self.fields_next_ring;
                    if let Some(t) = scene.terrain.as_mut() {
                        let hf = WorldHeightfield {
                            pad,
                            fields: fields.as_ref(),
                        };
                        t.clipmap
                            .update_layered_range(cam_xz.0, cam_xz.1, &hf, lv, lv + 1);
                    }
                    self.fields_next_ring += 1;
                    self.completed_steps += 1;
                }
                if self.fields_built && self.fields_next_ring >= FULL_CLIPMAP_LEVELS {
                    self.stage = StreamStage::Colliders;
                }
            }
            StreamStage::Colliders => {
                let hf = WorldHeightfield {
                    pad,
                    fields: fields.as_ref(),
                };
                let mut rebuilt = build_local_colliders_with_rocks(
                    &hf,
                    cam_xz.0,
                    cam_xz.1,
                    scene,
                    rock_colliders,
                );
                rebuilt.extend(static_colliders.iter().cloned());
                if !door_open {
                    if let Some(dc) = door_closed_collider {
                        rebuilt.push(dc.clone());
                    }
                }
                *colliders = rebuilt;
                *collider_center = cam_xz;
                // Normalize clipmap version so streamed & eager builds finish
                // with identical atlas upload state and frame words.
                if let Some(t) = scene.terrain.as_mut() {
                    t.clipmap.version = 1;
                }
                buf.terrain_sent = None;
                self.completed_steps = self.total_steps;
                self.stage = StreamStage::Done;
            }
            StreamStage::Done => {}
        }
    }
}
