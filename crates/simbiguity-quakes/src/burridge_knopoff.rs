//! Burridge–Knopoff (1967) / Carlson–Langer (1989) 1D spring-block chain with
//! velocity-weakening friction.
//!
//! `N` blocks of mass `m` rest on a rough fault surface, each coupled to a
//! moving tectonic loader plate by a leaf spring `k_p` and to its immediate
//! neighbours by coil springs `k_c`. While a block's velocity is zero and its
//! elastic force stays below its static threshold `F_s`, it remains stuck. Once
//! force exceeds `F_s`, the block slides forward against velocity-weakening
//! friction:
//!
//! `F_fric(v) = F_d + (F_s - F_d) / (1 + v / v_c)`
//!
//! transferring stress through coil springs to adjacent blocks and triggering
//! multi-block rupture cascades of varying sizes.
//!
//! References:
//! - R. Burridge & L. Knopoff, *Model and Theoretical Seismicity*, BSSA 57(3), 341–371 (1967).
//! - J. M. Carlson & J. S. Langer, *Mechanical Model of an Earthquake Fault*, Phys. Rev. A 40, 6470 (1989).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::error::{require_non_negative, require_positive, require_range, QuakesError};
use crate::magnitude::{moment_magnitude, QuakeEvent};

/// End boundary condition for the 1D Burridge–Knopoff spring chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BkBoundary {
    /// End blocks have no outer coil spring (free ends).
    Free,
    /// End blocks are coupled by an additional coil spring to the moving loader plate.
    Fixed,
}

/// Configuration for a [`BurridgeKnopoff`] spring-block fault chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BkConfig {
    /// Number of blocks in the chain (`>= 1`).
    pub count: usize,
    /// Mass `m` of each block in kg (`> 0`).
    pub mass: f64,
    /// Leaf spring stiffness `k_p` linking each block to the tectonic loader (N/m, `> 0`).
    pub leaf_stiffness: f64,
    /// Coil spring stiffness `k_c` linking neighbouring blocks (N/m, `>= 0`).
    pub coil_stiffness: f64,
    /// Mean static friction threshold `F_s` in N (`> dynamic_friction`).
    pub static_friction: f64,
    /// High-velocity asymptotic dynamic friction floor `F_d` in N (`>= 0`).
    pub dynamic_friction: f64,
    /// Characteristic weakening speed `v_c` in m/s (`> 0`).
    pub weakening_velocity: f64,
    /// Fractional random heterogeneity in per-block `F_s` (`[0.0, 0.5]`).
    pub friction_heterogeneity: f64,
    /// Steady tectonic loader speed `v_plate` in m/s (`>= 0`).
    pub driver_velocity: f64,
    /// Physical distance between adjacent blocks along strike in km (`> 0`).
    pub block_spacing_km: f64,
    /// Fault depth in km reported in emitted [`QuakeEvent`]s (`>= 0`).
    pub fault_depth_km: f64,
    /// Seismic moment in N·m per unit of summed block slip.
    pub moment_per_unit_slip_nm: f64,
    /// Chain end boundary condition.
    pub boundary: BkBoundary,
    /// Maximum catalogue events retained.
    pub max_catalog_events: usize,
}

impl Default for BkConfig {
    fn default() -> Self {
        Self {
            count: 16,
            mass: 0.4,
            leaf_stiffness: 1.8,
            coil_stiffness: 6.0,
            static_friction: 2.2,
            dynamic_friction: 0.85,
            weakening_velocity: 0.45,
            friction_heterogeneity: 0.08,
            driver_velocity: 0.16,
            block_spacing_km: 2.5,
            fault_depth_km: 7.0,
            moment_per_unit_slip_nm: 4.0e15,
            boundary: BkBoundary::Free,
            max_catalog_events: 4_096,
        }
    }
}

impl BkConfig {
    /// Validates all configuration parameters.
    pub fn validate(&self) -> Result<(), QuakesError> {
        if self.count == 0 {
            return Err(QuakesError::InvalidGrid {
                reason: "Burridge-Knopoff chain requires at least 1 block",
            });
        }
        require_positive("mass", self.mass)?;
        require_positive("leaf_stiffness", self.leaf_stiffness)?;
        require_non_negative("coil_stiffness", self.coil_stiffness)?;
        let fs = require_positive("static_friction", self.static_friction)?;
        let fd = require_non_negative("dynamic_friction", self.dynamic_friction)?;
        if fs <= fd {
            return Err(QuakesError::InvalidFrictionOrder);
        }
        require_positive("weakening_velocity", self.weakening_velocity)?;
        require_range(
            "friction_heterogeneity",
            self.friction_heterogeneity,
            0.0,
            0.5,
        )?;
        require_non_negative("driver_velocity", self.driver_velocity)?;
        require_positive("block_spacing_km", self.block_spacing_km)?;
        require_non_negative("fault_depth_km", self.fault_depth_km)?;
        require_positive("moment_per_unit_slip_nm", self.moment_per_unit_slip_nm)?;
        Ok(())
    }
}

/// Evaluates Carlson–Langer velocity-weakening kinetic friction for speed `v >= 0`:
///
/// `F_fric(v) = F_d + (F_s - F_d) / (1 + v / v_c)`.
#[inline]
pub fn velocity_weakening_friction(v: f64, f_s: f64, f_d: f64, v_c: f64) -> f64 {
    let speed = v.max(0.0);
    f_d + (f_s - f_d) / (1.0 + speed / v_c)
}

/// Observable state of a [`BurridgeKnopoff`] spring-block chain.
#[derive(Debug, Clone, PartialEq)]
pub struct BkState {
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// Current tectonic loader bar position in metres.
    pub driver_pos: f64,
    /// Position `u_i` of each block along the fault in metres.
    pub positions: Vec<f64>,
    /// Forward slip velocity `v_i >= 0` of each block in m/s.
    pub velocities: Vec<f64>,
    /// Net elastic spring force (leaf + coil) acting on each block in N.
    pub elastic_forces: Vec<f64>,
    /// Per-block static friction threshold `F_s,i` in N.
    pub static_thresholds: Vec<f64>,
    /// Whether each block is currently slipping (`true`) or stuck (`false`).
    pub slipping: Vec<bool>,
    /// Total completed rupture events recorded.
    pub total_events: u64,
    /// Seismic event catalogue.
    pub events: Vec<QuakeEvent>,
}

/// External inputs that can be applied to a [`BurridgeKnopoff`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BkInput {
    /// Updates the steady tectonic loader speed (`>= 0`).
    SetDriverVelocity(f64),
    /// Moves the tectonic loader bar directly to `pos` (interactive drag).
    SetDriverPosition(f64),
    /// Advances the tectonic loader bar by `delta` metres (interactive drag).
    PullDriver(f64),
    /// Updates inter-block coil spring stiffness `k_c >= 0`.
    SetCoilStiffness(f64),
    /// Updates dynamic friction floor `F_d` (`0 <= F_d < F_s`).
    SetDynamicFriction(f64),
    /// Displaces a single block slightly to nucleate a slip test.
    PerturbBlock {
        /// Zero-based block index.
        index: usize,
        /// Position increment in metres.
        delta_pos: f64,
    },
}

/// Saved snapshot of a [`BurridgeKnopoff`] chain.
#[derive(Debug, Clone, PartialEq)]
pub struct BkSnapshot {
    inner: BurridgeKnopoff,
}

/// Active multi-block rupture cascade accumulator.
#[derive(Debug, Clone, PartialEq)]
struct ActiveCascade {
    onset_time_s: f64,
    start_positions: Vec<f64>,
    participated: Vec<u8>,
}

/// Burridge–Knopoff / Carlson–Langer velocity-weakening spring-block chain simulator.
#[derive(Debug, Clone, PartialEq)]
pub struct BurridgeKnopoff {
    config: BkConfig,
    state: BkState,
    rng: Rng,
    cascade: Option<ActiveCascade>,
    next_event_id: u64,
}

impl BurridgeKnopoff {
    /// Creates a new Burridge–Knopoff chain with seeded friction heterogeneity
    /// and tiny initial position jitter so blocks break symmetry organically.
    pub fn new(config: BkConfig, seed: u64) -> Result<Self, QuakesError> {
        config.validate()?;
        let n = config.count;
        let mut rng = Rng::new(seed);
        let mut positions = Vec::with_capacity(n);
        let mut static_thresholds = Vec::with_capacity(n);

        for _ in 0..n {
            let jitter = (rng.next_f64() - 0.5) * 2.0 * config.friction_heterogeneity;
            let fs_i =
                (config.static_friction * (1.0 + jitter)).max(config.dynamic_friction + 1e-3);
            static_thresholds.push(fs_i);
            positions.push((rng.next_f64() - 0.5) * 0.02);
        }

        let mut sim = Self {
            config,
            state: BkState {
                time_s: 0.0,
                driver_pos: 0.0,
                positions,
                velocities: vec![0.0; n],
                elastic_forces: vec![0.0; n],
                static_thresholds,
                slipping: vec![false; n],
                total_events: 0,
                events: Vec::new(),
            },
            rng,
            cascade: None,
            next_event_id: 1,
        };
        sim.recompute_elastic_forces();
        Ok(sim)
    }

    /// Returns the active configuration.
    pub fn config(&self) -> BkConfig {
        self.config
    }

    /// Returns the seismic event catalogue.
    pub fn events(&self) -> &[QuakeEvent] {
        &self.state.events
    }

    /// Cheap O(1) point query for the nearest block's slip velocity at `x_km` along strike.
    pub fn slip_velocity_at(&self, x_km: f64) -> f64 {
        if !x_km.is_finite() || self.state.velocities.is_empty() {
            return 0.0;
        }
        let idx = float::round(x_km / self.config.block_spacing_km) as isize;
        let clamped = idx.clamp(0, (self.state.velocities.len() - 1) as isize) as usize;
        self.state.velocities[clamped]
    }

    fn recompute_elastic_forces(&mut self) {
        let n = self.config.count;
        let kp = self.config.leaf_stiffness;
        let kc = self.config.coil_stiffness;
        let dpos = self.state.driver_pos;

        for i in 0..n {
            let u = self.state.positions[i];
            let mut f = kp * (dpos - u);
            if kc > 0.0 {
                if i > 0 {
                    f += kc * (self.state.positions[i - 1] - u);
                } else if self.config.boundary == BkBoundary::Fixed {
                    f += kc * (dpos - u);
                }
                if i + 1 < n {
                    f += kc * (self.state.positions[i + 1] - u);
                } else if self.config.boundary == BkBoundary::Fixed {
                    f += kc * (dpos - u);
                }
            }
            self.state.elastic_forces[i] = f;
        }
    }

    fn finish_cascade(&mut self, cascade: ActiveCascade) {
        let n = self.config.count;
        let mut cells = 0u32;
        let mut total_slip = 0.0;
        let mut weighted_x = 0.0;

        for i in 0..n {
            if cascade.participated[i] != 0 {
                cells += 1;
                let slip = (self.state.positions[i] - cascade.start_positions[i]).max(0.0);
                total_slip += slip;
                weighted_x += (i as f64) * self.config.block_spacing_km * slip;
            }
        }

        if cells == 0 || total_slip <= 1e-12 {
            return;
        }

        let cx = weighted_x / total_slip;
        let moment = (total_slip * self.config.moment_per_unit_slip_nm).max(1.0);
        let mag = moment_magnitude(moment).unwrap_or(0.0);

        let ev = QuakeEvent {
            id: self.next_event_id,
            time_s: cascade.onset_time_s,
            epicentre_km: Vec3::new(cx, 0.0, self.config.fault_depth_km),
            seismic_moment_nm: moment,
            magnitude: mag,
            rupture_cells: cells,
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
    }

    fn substep(&mut self, h: f64) {
        let n = self.config.count;
        let inv_m = 1.0 / self.config.mass;
        let fd = self.config.dynamic_friction;
        let vc = self.config.weakening_velocity;

        self.state.time_s += h;
        self.state.driver_pos += self.config.driver_velocity * h;
        self.recompute_elastic_forces();

        let mut any_slipping = false;

        // Check static failure onset and integrate slipping blocks with semi-implicit Euler.
        for i in 0..n {
            let f_el = self.state.elastic_forces[i];
            let fs_i = self.state.static_thresholds[i];

            if !self.state.slipping[i] {
                if f_el > fs_i {
                    self.state.slipping[i] = true;
                } else {
                    continue;
                }
            }

            let v = self.state.velocities[i];
            let fric = velocity_weakening_friction(v, fs_i, fd, vc);
            let acc = (f_el - fric) * inv_m;
            let v_next = v + acc * h;

            if v_next <= 0.0 {
                // Arrest block at zero velocity (no back-slip).
                self.state.velocities[i] = 0.0;
                self.state.slipping[i] = false;
            } else {
                self.state.velocities[i] = v_next;
                self.state.positions[i] += v_next * h;
                any_slipping = true;
            }
        }

        self.recompute_elastic_forces();

        if any_slipping {
            let cascade = self.cascade.get_or_insert_with(|| ActiveCascade {
                onset_time_s: self.state.time_s - h,
                start_positions: self.state.positions.clone(),
                participated: vec![0u8; n],
            });
            for i in 0..n {
                if self.state.slipping[i] {
                    cascade.participated[i] = 1;
                }
            }
        } else if let Some(cascade) = self.cascade.take() {
            self.finish_cascade(cascade);
        }
    }
}

impl Simulation for BurridgeKnopoff {
    type State = BkState;
    type Input = BkInput;

    fn step(&mut self, dt: Seconds) {
        let total_dt = dt.get();
        if !total_dt.is_finite() || total_dt <= 0.0 {
            return;
        }

        // Choose a stable internal substep from the highest chain eigenfrequency.
        let k_max = self.config.leaf_stiffness + 4.0 * self.config.coil_stiffness;
        let omega_max = float::sqrt(k_max / self.config.mass);
        let max_h = (0.04 / omega_max.max(1e-6)).min(0.01);
        let substeps = (float::floor(total_dt / max_h) as usize + 1).min(4_096);
        let h = total_dt / (substeps as f64);

        for _ in 0..substeps {
            self.substep(h);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            BkInput::SetDriverVelocity(v) => {
                if v.is_finite() && v >= 0.0 {
                    self.config.driver_velocity = v;
                }
            }
            BkInput::SetDriverPosition(pos) => {
                if pos.is_finite() {
                    self.state.driver_pos = pos;
                    self.recompute_elastic_forces();
                }
            }
            BkInput::PullDriver(delta) => {
                if delta.is_finite() {
                    self.state.driver_pos += delta;
                    self.recompute_elastic_forces();
                }
            }
            BkInput::SetCoilStiffness(kc) => {
                if kc.is_finite() && kc >= 0.0 {
                    self.config.coil_stiffness = kc;
                    self.recompute_elastic_forces();
                }
            }
            BkInput::SetDynamicFriction(fd) => {
                if fd.is_finite() && fd >= 0.0 && fd < self.config.static_friction {
                    self.config.dynamic_friction = fd;
                }
            }
            BkInput::PerturbBlock { index, delta_pos } => {
                if index < self.config.count && delta_pos.is_finite() {
                    self.state.positions[index] += delta_pos;
                    self.recompute_elastic_forces();
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for BurridgeKnopoff {
    type Snapshot = BkSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        BkSnapshot {
            inner: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.inner.clone();
    }
}
