//! Olami–Feder–Christensen (1992) cellular spring-block fault model.
//!
//! A 2D lattice of `width × height` fault patches accumulates tectonic shear
//! stress uniformly until the most-stressed patch reaches the failure threshold
//! `F_th`. That patch slips to zero stress and transfers a fraction `alpha` of
//! its released stress to each of its four orthogonal neighbours:
//!
//! - `alpha = 0.25` with [`OfcBoundary::Periodic`] is strictly **conservative**
//!   (all released stress stays inside the lattice).
//! - `0 < alpha < 0.25` with [`OfcBoundary::Open`] is dissipative and exhibits
//!   self-organized criticality (SOC), producing a Gutenberg–Richter power-law
//!   frequency–magnitude distribution spanning more than two decades (at
//!   `alpha ≈ 0.20`, `b ≈ 1.0`).
//!
//! Reference: Z. Olami, H. J. S. Feder & K. Christensen, *Self-Organized
//! Criticality in a Continuous, Nonconservative Cellular Automaton Modeling
//! Earthquakes*, Phys. Rev. Lett. 68, 1244–1247 (1992).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::error::QuakesError;
use crate::magnitude::{moment_magnitude, QuakeEvent};
pub use crate::ofc_types::{OfcBoundary, OfcConfig, OfcInput, OfcState};

/// Saved snapshot of an [`OfcFault`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct OfcSnapshot {
    inner: OfcFault,
}

/// Olami–Feder–Christensen (1992) cellular earthquake fault simulator.
#[derive(Debug, Clone, PartialEq)]
pub struct OfcFault {
    config: OfcConfig,
    state: OfcState,
    rng: Rng,
    next_event_id: u64,
    // Reusable scratch buffers for O(avalanche_size) synchronous relaxation.
    active: Vec<usize>,
    next_active: Vec<usize>,
    wave_topples: Vec<(usize, f64)>,
    in_next: Vec<u8>,
}

impl OfcFault {
    /// Creates a new OFC fault with uniform random stresses in `[0, threshold)`
    /// drawn deterministically from `seed`.
    pub fn new(config: OfcConfig, seed: u64) -> Result<Self, QuakesError> {
        config.validate()?;
        let n = config.width * config.height;
        let mut rng = Rng::new(seed);
        let mut stress = Vec::with_capacity(n);
        for _ in 0..n {
            // Keep initial cells strictly below threshold so initial state is stable.
            stress.push(rng.next_f64() * config.threshold * 0.999_999);
        }
        Ok(Self {
            config,
            state: OfcState {
                width: config.width,
                height: config.height,
                time_s: 0.0,
                stress,
                last_rupture_counts: vec![0u32; n],
                total_events: 0,
                cumulative_drive_stress: 0.0,
                events: Vec::new(),
            },
            rng,
            next_event_id: 1,
            active: Vec::with_capacity(64),
            next_active: Vec::with_capacity(64),
            wave_topples: Vec::with_capacity(64),
            in_next: vec![0u8; n],
        })
    }

    /// Creates an OFC fault from an explicit row-major initial stress slice
    /// (`stresses.len() == config.width * config.height`).
    pub fn from_stresses(config: OfcConfig, stresses: &[f64]) -> Result<Self, QuakesError> {
        config.validate()?;
        let n = config.width * config.height;
        if stresses.len() != n {
            return Err(QuakesError::InvalidGrid {
                reason: "stresses slice length does not match width * height",
            });
        }
        for &s in stresses {
            if !s.is_finite() {
                return Err(QuakesError::NonFiniteParameter { name: "stresses" });
            }
        }
        Ok(Self {
            config,
            state: OfcState {
                width: config.width,
                height: config.height,
                time_s: 0.0,
                stress: stresses.to_vec(),
                last_rupture_counts: vec![0u32; n],
                total_events: 0,
                cumulative_drive_stress: 0.0,
                events: Vec::new(),
            },
            rng: Rng::new(0),
            next_event_id: 1,
            active: Vec::with_capacity(64),
            next_active: Vec::with_capacity(64),
            wave_topples: Vec::with_capacity(64),
            in_next: vec![0u8; n],
        })
    }

    /// Returns the active configuration.
    pub fn config(&self) -> OfcConfig {
        self.config
    }

    /// Returns the seismic event catalogue.
    pub fn events(&self) -> &[QuakeEvent] {
        &self.state.events
    }

    /// Computes the total stress summed over every cell using Kahan compensated summation.
    pub fn total_stress(&self) -> f64 {
        let mut sum = 0.0;
        let mut comp = 0.0;
        for &s in &self.state.stress {
            let y = s - comp;
            let t = sum + y;
            comp = (t - sum) - y;
            sum = t;
        }
        sum
    }

    /// Cheap O(1) point query for patch shear stress at `(x_km, y_km)` on the fault plane.
    pub fn stress_at(&self, x_km: f64, y_km: f64) -> f64 {
        if !x_km.is_finite() || !y_km.is_finite() {
            return 0.0;
        }
        let gx = float::floor(x_km / self.config.cell_size_km) as isize;
        let gy = float::floor(y_km / self.config.cell_size_km) as isize;
        let w = self.config.width as isize;
        let h = self.config.height as isize;
        let (ix, iy) = match self.config.boundary {
            OfcBoundary::Periodic => (gx.rem_euclid(w) as usize, gy.rem_euclid(h) as usize),
            OfcBoundary::Open => {
                if gx < 0 || gy < 0 || gx >= w || gy >= h {
                    return 0.0;
                }
                (gx as usize, gy as usize)
            }
        };
        self.state.stress[iy * self.config.width + ix]
    }

    /// Clears the retained catalogue while keeping the current fault stress field intact.
    pub fn clear_catalog(&mut self) {
        self.state.events.clear();
    }

    /// Relaxes all cells currently at or above `threshold` in synchronous parallel
    /// waves, returning the resulting [`QuakeEvent`] if at least one cell slipped.
    pub fn relax_avalanche(&mut self) -> Option<QuakeEvent> {
        let thr = self.config.threshold;
        self.active.clear();
        for (idx, &s) in self.state.stress.iter().enumerate() {
            if s >= thr {
                self.active.push(idx);
            }
        }
        if self.active.is_empty() {
            return None;
        }
        self.relax_active_queue()
    }

    /// Drives the fault just enough for the highest-stress patch to reach `threshold`,
    /// advances `time_s` accordingly, relaxes the resulting avalanche, and returns the event.
    pub fn next_event(&mut self) -> Option<QuakeEvent> {
        let mut max_s = f64::NEG_INFINITY;
        let mut max_idx = 0usize;
        for (idx, &s) in self.state.stress.iter().enumerate() {
            if s > max_s {
                max_s = s;
                max_idx = idx;
            }
        }

        let deficit = (self.config.threshold - max_s).max(0.0);
        if deficit > 0.0 {
            let dt = deficit / self.config.loading_rate;
            self.state.time_s += dt;
            for s in &mut self.state.stress {
                *s += deficit;
            }
            self.state.cumulative_drive_stress += deficit * (self.state.stress.len() as f64);
            // Snap the triggering cell to exact threshold so rounding never leaves it short.
            if self.state.stress[max_idx] < self.config.threshold {
                self.state.stress[max_idx] = self.config.threshold;
            }
        }

        self.active.clear();
        for (idx, &s) in self.state.stress.iter().enumerate() {
            if s >= self.config.threshold {
                self.active.push(idx);
            }
        }
        self.relax_active_queue()
    }

    fn relax_active_queue(&mut self) -> Option<QuakeEvent> {
        if self.active.is_empty() {
            return None;
        }

        let w = self.config.width;
        let h = self.config.height;
        let thr = self.config.threshold;
        let alpha = self.config.alpha;
        let boundary = self.config.boundary;

        self.state.last_rupture_counts.fill(0);

        let mut total_topplings = 0u32;
        let mut total_slip = 0.0;
        let mut weighted_x = 0.0;
        let mut weighted_y = 0.0;
        let mut waves = 0usize;

        while !self.active.is_empty() && waves < self.config.max_relaxation_waves {
            waves += 1;
            self.wave_topples.clear();
            self.next_active.clear();

            for &idx in &self.active {
                let f = self.state.stress[idx];
                if f >= thr {
                    self.state.stress[idx] = 0.0;
                    self.wave_topples.push((idx, f));
                }
            }

            if self.wave_topples.is_empty() {
                break;
            }

            for &(idx, f) in &self.wave_topples {
                total_topplings = total_topplings.saturating_add(1);
                total_slip += f;
                self.state.last_rupture_counts[idx] =
                    self.state.last_rupture_counts[idx].saturating_add(1);

                let x = idx % w;
                let y = idx / w;
                weighted_x += ((x as f64) + 0.5) * f;
                weighted_y += ((y as f64) + 0.5) * f;

                let share = alpha * f;
                if share <= 0.0 {
                    continue;
                }

                // Four orthogonal neighbours.
                let mut push_neighbor = |nb: usize| {
                    self.state.stress[nb] += share;
                    if self.state.stress[nb] >= thr && self.in_next[nb] == 0 {
                        self.in_next[nb] = 1;
                        self.next_active.push(nb);
                    }
                };

                match boundary {
                    OfcBoundary::Open => {
                        if x > 0 {
                            push_neighbor(idx - 1);
                        }
                        if x + 1 < w {
                            push_neighbor(idx + 1);
                        }
                        if y > 0 {
                            push_neighbor(idx - w);
                        }
                        if y + 1 < h {
                            push_neighbor(idx + w);
                        }
                    }
                    OfcBoundary::Periodic => {
                        let xl = if x == 0 { w - 1 } else { x - 1 };
                        let xr = if x + 1 == w { 0 } else { x + 1 };
                        let yu = if y == 0 { h - 1 } else { y - 1 };
                        let yd = if y + 1 == h { 0 } else { y + 1 };
                        push_neighbor(y * w + xl);
                        push_neighbor(y * w + xr);
                        push_neighbor(yu * w + x);
                        push_neighbor(yd * w + x);
                    }
                }
            }

            for &nb in &self.next_active {
                self.in_next[nb] = 0;
            }
            core::mem::swap(&mut self.active, &mut self.next_active);
        }

        if total_topplings == 0 {
            return None;
        }

        let cx = (weighted_x / total_slip) * self.config.cell_size_km;
        let cy = (weighted_y / total_slip) * self.config.cell_size_km;
        let moment = (total_slip * self.config.moment_per_unit_slip_nm).max(1.0);
        let mag = moment_magnitude(moment).unwrap_or(0.0);

        let ev = QuakeEvent {
            id: self.next_event_id,
            time_s: self.state.time_s,
            epicentre_km: Vec3::new(cx, cy, self.config.fault_depth_km),
            seismic_moment_nm: moment,
            magnitude: mag,
            rupture_cells: total_topplings,
            total_slip_m: total_slip,
        };
        self.next_event_id += 1;
        self.state.total_events += 1;

        if self.config.max_catalog_events > 0 {
            if self.state.events.len() >= self.config.max_catalog_events {
                self.state.events.remove(0);
            }
            self.state.events.push(ev);
        }
        Some(ev)
    }
}

impl Simulation for OfcFault {
    type State = OfcState;
    type Input = OfcInput;

    fn step(&mut self, dt: Seconds) {
        let total_dt = dt.get();
        if !total_dt.is_finite() || total_dt <= 0.0 {
            return;
        }

        let mut remaining = total_dt;
        let mut events_in_step = 0u32;
        const MAX_EVENTS_PER_STEP: u32 = 10_000;

        while remaining > 0.0 && events_in_step < MAX_EVENTS_PER_STEP {
            let mut max_s = f64::NEG_INFINITY;
            let mut max_idx = 0usize;
            for (idx, &s) in self.state.stress.iter().enumerate() {
                if s > max_s {
                    max_s = s;
                    max_idx = idx;
                }
            }

            let deficit = (self.config.threshold - max_s).max(0.0);
            let dt_to_fail = deficit / self.config.loading_rate;

            if dt_to_fail > remaining {
                let df = self.config.loading_rate * remaining;
                for s in &mut self.state.stress {
                    *s += df;
                }
                self.state.cumulative_drive_stress += df * (self.state.stress.len() as f64);
                self.state.time_s += remaining;
                remaining = 0.0;
            } else {
                if deficit > 0.0 {
                    for s in &mut self.state.stress {
                        *s += deficit;
                    }
                    self.state.cumulative_drive_stress +=
                        deficit * (self.state.stress.len() as f64);
                    self.state.time_s += dt_to_fail;
                    remaining -= dt_to_fail;
                    if self.state.stress[max_idx] < self.config.threshold {
                        self.state.stress[max_idx] = self.config.threshold;
                    }
                }
                self.active.clear();
                for (idx, &s) in self.state.stress.iter().enumerate() {
                    if s >= self.config.threshold {
                        self.active.push(idx);
                    }
                }
                let _ = self.relax_active_queue();
                events_in_step += 1;
                // If the avalanche hit `max_relaxation_waves` (e.g. supercritical conservative torus),
                // cells remain above threshold with zero deficit; break to avoid spinning with dt = 0.
                if !self.active.is_empty() {
                    self.state.time_s += remaining;
                    break;
                }
            }
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            OfcInput::SetAlpha(alpha) => {
                if alpha.is_finite() && (0.0..=0.25).contains(&alpha) {
                    self.config.alpha = alpha;
                }
            }
            OfcInput::SetLoadingRate(rate) => {
                if rate.is_finite() && rate > 0.0 {
                    self.config.loading_rate = rate;
                }
            }
            OfcInput::AddCellStress { x, y, delta } => {
                if x < self.config.width && y < self.config.height && delta.is_finite() {
                    let idx = y * self.config.width + x;
                    self.state.stress[idx] += delta;
                    self.state.cumulative_drive_stress += delta;
                    if self.state.stress[idx] >= self.config.threshold {
                        let _ = self.relax_avalanche();
                    }
                }
            }
            OfcInput::TriggerNextEvent => {
                let _ = self.next_event();
            }
            OfcInput::ClearCatalog => {
                self.clear_catalog();
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for OfcFault {
    type Snapshot = OfcSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        OfcSnapshot {
            inner: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.inner.clone();
    }
}
