//! Interactive preset scenes for `simbiguity-lightning-wasm`.

use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_lightning::{
    box_counting_dimension_2d, rolling_sphere_height_2d, rolling_sphere_protected, thunder_delay,
    thunder_profile, Discharge, LightningError, LightningRod, Structure, ROLLING_SPHERE_RADIUS_M,
};
use simbiguity_math::{float, Vec3};

use crate::presets::{
    build_discharge_for_scene, build_initial_discharge_for_scene, is_primary_hit,
    match_struck_structure_id,
};

/// Preset scenes exposed by the lightning browser demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Night storm over a village with church spire, cottages, and delayed thunder.
    Storm = 0,
    /// Lightning rod protecting a house with rolling-sphere envelope visualization.
    Rod = 1,
    /// Branching exponent `η` swept from compact Eden cluster to stringy lightning bolt.
    Eta = 2,
    /// Radial Lichtenberg figure spreading across a wooden plank.
    Lichtenberg = 3,
}

impl SceneKind {
    /// Decodes a WASM integer scene code (`0..=3`).
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Storm),
            1 => Some(Self::Rod),
            2 => Some(Self::Eta),
            3 => Some(Self::Lichtenberg),
            _ => None,
        }
    }
}

/// Self-contained active lightning scene holding the discharge, structures, and flat WASM buffers.
pub struct LightningScene {
    /// Active preset kind.
    pub kind: SceneKind,
    /// Active DBM discharge.
    pub discharge: Discharge,
    /// Grounded structures in the cross-section (`id`, `x_min`, `x_max`, `top_y`).
    pub structures: Vec<Structure>,
    /// Air-terminal rods for rolling-sphere calculations.
    pub rods: Vec<LightningRod>,
    /// Branching exponent `η`.
    pub eta: f64,
    /// Current RNG seed for bolts.
    pub seed: u64,
    /// Lightning rod height (m) for the `Rod` scene.
    pub rod_height: f64,
    /// Rolling-sphere radius (m).
    pub sphere_radius: f64,
    /// Listener horizontal distance from strike x = 0 (m) for thunder delay readout.
    pub listener_dist: f64,
    /// Total completed strikes recorded in this scene.
    pub total_strikes: u32,
    /// Hits on the primary tall target (church spire in `Storm`, lightning rod in `Rod`).
    pub primary_target_hits: u32,
    /// Struck structure id (`-1.0` if open ground).
    pub struck_structure_id: f64,
    /// Per-scene growth step cap for incremental leader stepping (`usize::MAX` = until contact).
    pub growth_max_steps: usize,
    /// Whether the active 2D discharge has completed growth.
    pub growth_done: bool,
    /// Packed segment array: `[x0, y0, x1, y1, current, is_main]` per segment.
    pub segments_buf: Vec<f64>,
    /// Rolling-sphere protection height `y(x)` per grid column `0..width`.
    pub envelope_buf: Vec<f64>,
    /// Packed structure array: `[id, x_min, x_max, top_y]` per structure.
    pub structures_buf: Vec<f64>,
    /// Flat 16-element summary readouts buffer.
    pub readouts: [f64; 16],
}

impl LightningScene {
    /// Constructs a scene preset and grows an initial complete discharge.
    pub fn build(
        kind: SceneKind,
        eta: f64,
        seed: u64,
        rod_height: f64,
        sphere_radius: f64,
        listener_dist: f64,
    ) -> Result<Self, LightningError> {
        let eta_clamped = float::clamp_f64(eta, 0.0, 4.0);
        let rod_h = float::clamp_f64(rod_height, 2.0, 32.0);
        let sphere_r = if sphere_radius.is_finite() && sphere_radius > 5.0 {
            float::clamp_f64(sphere_radius, 15.0, 90.0)
        } else {
            ROLLING_SPHERE_RADIUS_M
        };
        let dist_m = if listener_dist.is_finite() && listener_dist >= 0.0 {
            listener_dist
        } else {
            1029.0
        };

        let (structures, rods, discharge, struck_id) =
            build_discharge_for_scene(kind, eta_clamped, seed, rod_h)?;

        let mut scene = Self {
            kind,
            discharge,
            structures,
            rods,
            eta: eta_clamped,
            seed,
            rod_height: rod_h,
            sphere_radius: sphere_r,
            listener_dist: dist_m,
            total_strikes: 0,
            primary_target_hits: 0,
            struck_structure_id: struck_id,
            growth_max_steps: usize::MAX,
            growth_done: true,
            segments_buf: Vec::new(),
            envelope_buf: Vec::new(),
            structures_buf: Vec::new(),
            readouts: [0.0; 16],
        };

        if scene.discharge.is_contacted() {
            scene.total_strikes = 1;
            if is_primary_hit(kind, struck_id) {
                scene.primary_target_hits = 1;
            }
        }
        scene.sync_buffers()?;
        Ok(scene)
    }

    /// Constructs a scene preset at step 0 for incremental per-frame leader growth.
    pub fn build_incremental(
        kind: SceneKind,
        eta: f64,
        seed: u64,
        rod_height: f64,
        sphere_radius: f64,
        listener_dist: f64,
    ) -> Result<Self, LightningError> {
        let eta_clamped = float::clamp_f64(eta, 0.0, 4.0);
        let rod_h = float::clamp_f64(rod_height, 2.0, 32.0);
        let sphere_r = if sphere_radius.is_finite() && sphere_radius > 5.0 {
            float::clamp_f64(sphere_radius, 15.0, 90.0)
        } else {
            ROLLING_SPHERE_RADIUS_M
        };
        let dist_m = if listener_dist.is_finite() && listener_dist >= 0.0 {
            listener_dist
        } else {
            1029.0
        };

        let (structures, rods, discharge, max_steps) =
            build_initial_discharge_for_scene(kind, eta_clamped, seed, rod_h)?;

        let mut scene = Self {
            kind,
            discharge,
            structures,
            rods,
            eta: eta_clamped,
            seed,
            rod_height: rod_h,
            sphere_radius: sphere_r,
            listener_dist: dist_m,
            total_strikes: 0,
            primary_target_hits: 0,
            struck_structure_id: -1.0,
            growth_max_steps: max_steps,
            growth_done: false,
            segments_buf: Vec::new(),
            envelope_buf: Vec::new(),
            structures_buf: Vec::new(),
            readouts: [0.0; 16],
        };
        scene.sync_buffers()?;
        Ok(scene)
    }

    /// Starts a fresh incremental strike with `seed` at step 0 without blocking on full growth.
    pub fn begin_strike(&mut self, seed: u64) -> Result<(), LightningError> {
        self.seed = seed;
        let (structures, rods, discharge, max_steps) =
            build_initial_discharge_for_scene(self.kind, self.eta, seed, self.rod_height)?;
        self.structures = structures;
        self.rods = rods;
        self.discharge = discharge;
        self.struck_structure_id = -1.0;
        self.growth_max_steps = max_steps;
        self.growth_done = false;
        self.sync_buffers()
    }

    /// Advances incremental leader growth by up to `steps` breakdown cells,
    /// returning `true` once the 2D discharge has reached contact or its step cap.
    pub fn step_growth(&mut self, steps: u32) -> Result<bool, LightningError> {
        if !self.growth_done && steps > 0 {
            let grown = self.discharge.state().steps_grown;
            let rem = self.growth_max_steps.saturating_sub(grown);
            let n = (steps as usize).min(rem);
            let added = if n > 0 {
                self.discharge.step_growth(n)
            } else {
                0
            };
            let reached = self.discharge.is_contacted()
                || self.discharge.state().steps_grown >= self.growth_max_steps
                || added == 0;
            if reached {
                self.growth_done = true;
                self.struck_structure_id =
                    match_struck_structure_id(self.kind, &self.structures, &self.discharge);
                if self.discharge.is_contacted() {
                    self.total_strikes = self.total_strikes.saturating_add(1);
                    if is_primary_hit(self.kind, self.struck_structure_id) {
                        self.primary_target_hits = self.primary_target_hits.saturating_add(1);
                    }
                }
            }
            self.sync_buffers()?;
        }
        Ok(self.growth_done)
    }

    /// Fires a fresh bolt with `seed`, incrementing the cumulative strike counters.
    pub fn strike(&mut self, seed: u64) -> Result<(), LightningError> {
        self.seed = seed;
        let (structures, rods, discharge, struck_id) =
            build_discharge_for_scene(self.kind, self.eta, seed, self.rod_height)?;
        self.structures = structures;
        self.rods = rods;
        self.discharge = discharge;
        self.struck_structure_id = struck_id;
        self.growth_max_steps = usize::MAX;
        self.growth_done = true;
        if self.discharge.is_contacted() {
            self.total_strikes = self.total_strikes.saturating_add(1);
            if is_primary_hit(self.kind, struck_id) {
                self.primary_target_hits = self.primary_target_hits.saturating_add(1);
            }
        }
        self.sync_buffers()
    }

    /// Runs `count` seeded strikes (capped at 40 per call) to accumulate empirical strike statistics.
    pub fn run_batch(&mut self, count: u32) -> Result<(), LightningError> {
        let n = count.clamp(1, 40);
        for i in 0..n {
            let next_seed = self.seed.wrapping_add(u64::from(i) + 1);
            self.strike(next_seed)?;
        }
        Ok(())
    }

    /// Advances progressive growth by `steps` cells (for step-by-step leader animation).
    pub fn grow_steps(&mut self, steps: u32) -> Result<(), LightningError> {
        self.discharge.grow_steps(steps as usize);
        self.sync_buffers()
    }

    /// Updates tunable parameters and rebuilds the active discharge.
    pub fn update_params(
        &mut self,
        eta: f64,
        rod_height: f64,
        sphere_radius: f64,
        listener_dist: f64,
    ) -> Result<(), LightningError> {
        let new_eta = float::clamp_f64(eta, 0.0, 4.0);
        let new_rod = float::clamp_f64(rod_height, 2.0, 32.0);
        let new_radius = if sphere_radius.is_finite() && sphere_radius > 5.0 {
            float::clamp_f64(sphere_radius, 15.0, 90.0)
        } else {
            ROLLING_SPHERE_RADIUS_M
        };
        let new_dist = if listener_dist.is_finite() && listener_dist >= 0.0 {
            listener_dist
        } else {
            self.listener_dist
        };

        let rebuild = (new_eta - self.eta).abs() > 1e-9 || (new_rod - self.rod_height).abs() > 1e-9;
        self.eta = new_eta;
        self.rod_height = new_rod;
        self.sphere_radius = new_radius;
        self.listener_dist = new_dist;

        if rebuild {
            self.total_strikes = 0;
            self.primary_target_hits = 0;
            self.strike(self.seed)?;
        } else {
            self.sync_buffers()?;
        }
        Ok(())
    }

    /// Refreshes flat segment, envelope, structure, and readout arrays for JS inspection.
    pub fn sync_buffers(&mut self) -> Result<(), LightningError> {
        let st = self.discharge.state();
        let w = st.width;
        let cell_size = st.cell_size;

        // 1. Segments buffer (6 f64s per segment)
        self.segments_buf.clear();
        self.segments_buf.reserve(st.segments.len() * 6);
        let mut main_count = 0usize;
        for seg in &st.segments {
            if seg.is_main_channel {
                main_count += 1;
            }
            self.segments_buf.push(seg.from.x);
            self.segments_buf.push(seg.from.y);
            self.segments_buf.push(seg.to.x);
            self.segments_buf.push(seg.to.y);
            self.segments_buf.push(seg.current);
            self.segments_buf
                .push(if seg.is_main_channel { 1.0 } else { 0.0 });
        }

        // 2. Structures buffer (4 f64s per structure)
        self.structures_buf.clear();
        self.structures_buf.reserve(self.structures.len() * 4);
        for s in &self.structures {
            self.structures_buf.push(f64::from(s.id));
            self.structures_buf.push(s.x_min);
            self.structures_buf.push(s.x_max);
            self.structures_buf.push(s.top_y);
        }

        // 3. Rolling-sphere protection envelope across columns 0..width
        self.envelope_buf.clear();
        self.envelope_buf.resize(w, 0.0);
        if !self.rods.is_empty() {
            for x in 0..w {
                let wx = x as f64 * cell_size;
                self.envelope_buf[x] =
                    rolling_sphere_height_2d(wx, &self.rods, 0.0, self.sphere_radius)?;
            }
        }

        // 4. Check house protection in `Rod` scene (roof eaves + peak at x = 56..68, y = 6..8.5)
        let house_protected = if self.kind == SceneKind::Rod {
            let test_pts = [
                Vec3::new(56.0, 6.0, 0.0),
                Vec3::new(62.0, 8.5, 0.0),
                Vec3::new(68.0, 6.0, 0.0),
            ];
            let mut all_ok = true;
            for pt in test_pts {
                if !rolling_sphere_protected(pt, &self.rods, 0.0, self.sphere_radius)? {
                    all_ok = false;
                    break;
                }
            }
            if all_ok {
                1.0
            } else {
                0.0
            }
        } else {
            0.0
        };

        // 5. Box-counting fractal dimension
        let cells = self.discharge.discharge_cells_2d();
        let (fractal_dim, fractal_r2) = match box_counting_dimension_2d(&cells) {
            Ok(res) => (res.dimension, res.r_squared),
            Err(_) => (1.0, 0.0),
        };

        // 6. Thunder timing at listener distance along +Z from the strike point
        let strike = st
            .strike_point
            .unwrap_or(Vec3::new((w as f64 * 0.5) * cell_size, 0.0, 0.0));
        let listener = Vec3::new(strike.x, 1.7, self.listener_dist);
        let delay_s = thunder_delay(strike, listener);
        let profile = thunder_profile(&st.segments, listener);

        self.readouts = [
            self.eta,
            st.segments.len() as f64,
            main_count as f64,
            strike.x,
            strike.y,
            if st.contacted { 1.0 } else { 0.0 },
            self.struck_structure_id,
            fractal_dim,
            fractal_r2,
            delay_s,
            profile.duration_s,
            house_protected,
            f64::from(self.total_strikes),
            f64::from(self.primary_target_hits),
            self.rod_height,
            self.sphere_radius,
        ];
        Ok(())
    }
}
