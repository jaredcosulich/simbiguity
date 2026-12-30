//! Granular materials (sand, gravel, soil, sugar) simulated as position-based
//! particles with Coulomb static/kinetic friction, moisture-scaled capillary
//! cohesion, deterministic spatial hashing, and two-way rigid-body coupling.
//!
//! ## Method
//!
//! Follows Macklin, Müller, Chentanez & Kim (2014), *Unified Particle Physics
//! for Real-Time Applications* (§6):
//!
//! 1. **Predict** grain positions under gravity `x* = x + h·v`.
//! 2. **Spatial hash** grains into a deterministic O(N) counting-sort grid and
//!    collect candidate neighbour pairs within contact + capillary-bridge range.
//! 3. **Bottom-up XPBD projection**: iterate pairs sorted ascending in height
//!    (shock propagation) so tall piles stay incompressible:
//!    - Contact separation removes overlap `r_i + r_j − |x_i − x_j|` and
//!      accumulates the normal Lagrange multiplier `λ_n`.
//!    - Static/kinetic Coulomb friction clamps relative tangential displacement
//!      against `μ_s · d_n` (stick) and `μ_k · d_n` (slide), using
//!      [`crate::surface::pair_friction`].
//!    - Damp cohesion (`moisture > 0`) adds a tension-only compliant XPBD link
//!      via [`crate::xpbd::DistanceConstraint`] plus Mohr–Coulomb shear
//!      cohesion so damp sand holds steeper walls and slumps when dry.
//! 4. **Container & rigid-body coupling**: enforces analytic containers
//!    (floors, boxes, silos with Beverloo orifices, hourglasses, funnels),
//!    world static meshes, and two-way rigid-body contacts accelerated by
//!    [`simbiguity_geometry::Bvh`].
//! 5. **Velocity update & sleep damping**: `v = (x − x_prev) / h`, zeroing
//!    sub-threshold numerical creep so settled cones remain motionless.

mod contacts;
mod spatial_hash;

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_geometry::{Aabb, Bvh};
use simbiguity_materials::{beverloo_mass_flow_rate, Finish};
use simbiguity_math::float::{atan, sqrt, tan};
use simbiguity_math::vec::Vec3;

use crate::constraints::Ground;
use crate::energy::Energy;
use crate::error::PhysicsError;
use crate::rigid::RigidBody;
use crate::solver::StaticBody;
use crate::surface::{material_surface, pair_friction, SurfaceFriction};
use crate::xpbd::{ConstraintKind, DistanceConstraint};

use contacts::{
    apply_coulomb_wall_friction_acc, container_support_flags, couple_rigid_bodies,
    deterministic_fallback_normal, project_grain_container, shock_weights,
};
use spatial_hash::SpatialHash;

/// Default static friction coefficient for dry quartz sand (`atan(0.67) ≈ 33.8°`).
pub const DEFAULT_SAND_FRICTION: f64 = 0.67;

/// Default kinetic friction coefficient for dry quartz sand.
pub const DEFAULT_SAND_KINETIC_FRICTION: f64 = 0.55;

/// Default solid grain density of quartz sand, kg/m³.
pub const DEFAULT_GRAIN_DENSITY: f64 = 2650.0;

/// Default bulk density of dry quartz sand, kg/m³.
pub const DEFAULT_BULK_DENSITY: f64 = 1500.0;

/// Capillary liquid bridge reach as a fraction of the combined grain radii.
const COHESION_BRIDGE_FRACTION: f64 = 0.35;

/// Analytic vessel or boundary that contains or guides grains.
#[derive(Debug, Clone, PartialEq)]
pub enum GrainContainer {
    /// Horizontal floor plane `y >= y_floor`.
    Floor {
        /// Floor elevation, metres.
        y: f64,
        /// Wall static friction coefficient.
        friction: f64,
    },
    /// Axis-aligned box `[min, max]` with optional open top.
    Box {
        /// Minimum corner, metres.
        min: Vec3,
        /// Maximum corner, metres.
        max: Vec3,
        /// Wall static friction coefficient.
        friction: f64,
        /// When `true`, grains may enter and leave freely through `y = max.y`.
        open_top: bool,
    },
    /// Flat-bottom cylindrical silo with an optional circular discharge orifice
    /// of radius `orifice_radius` centred at `(center_x, y_min, center_z)`.
    Silo {
        /// Cylinder axis X coordinate, metres.
        center_x: f64,
        /// Cylinder axis Z coordinate, metres.
        center_z: f64,
        /// Inner cylinder radius, metres.
        radius: f64,
        /// Bottom plate elevation (orifice plane), metres.
        y_min: f64,
        /// Top elevation, metres.
        y_max: f64,
        /// Circular discharge orifice radius (`0` = closed bottom), metres.
        orifice_radius: f64,
        /// Plate thickness around the orifice lip, metres.
        lip_thickness: f64,
        /// Wall static friction coefficient.
        friction: f64,
        /// When `true`, the top at `y_max` is open.
        open_top: bool,
    },
    /// Symmetric double-cone hourglass centred at `(center_x, neck_y, center_z)`.
    ///
    /// Upper bulb tapers smoothly from `bulb_radius` at `neck_y + cone_height`
    /// down to `neck_radius` at `neck_y`, with a cylindrical top chamber up to
    /// `neck_y + half_height`; lower bulb mirrors it down to a flat base at
    /// `neck_y - half_height`.
    Hourglass {
        /// Symmetry axis X coordinate, metres.
        center_x: f64,
        /// Symmetry axis Z coordinate, metres.
        center_z: f64,
        /// Elevation of the narrowest neck cross-section, metres.
        neck_y: f64,
        /// Neck aperture radius (`D / 2`), metres.
        neck_radius: f64,
        /// Maximum outer bulb radius, metres.
        bulb_radius: f64,
        /// Vertical half-height of each bulb above and below `neck_y`, metres.
        half_height: f64,
        /// Vertical height of the conical taper adjacent to the neck, metres.
        cone_height: f64,
        /// Glass-wall static friction coefficient.
        friction: f64,
    },
    /// Open conical pouring funnel guiding grains down toward `(center_x, bottom_y, center_z)`.
    Funnel {
        /// Axis X coordinate, metres.
        center_x: f64,
        /// Axis Z coordinate, metres.
        center_z: f64,
        /// Top rim elevation, metres.
        top_y: f64,
        /// Bottom spout elevation, metres.
        bottom_y: f64,
        /// Radius at `top_y`, metres.
        top_radius: f64,
        /// Radius at `bottom_y`, metres.
        bottom_radius: f64,
        /// Wall static friction coefficient.
        friction: f64,
    },
}

/// Measurements collected as grains cross a horizontal orifice plane downward.
#[derive(Debug, Clone, PartialEq)]
pub struct OrificeFlowMeter {
    /// Horizontal orifice plane elevation, metres.
    pub plane_y: f64,
    /// Orifice axis X coordinate, metres.
    pub center_x: f64,
    /// Orifice axis Z coordinate, metres.
    pub center_z: f64,
    /// Orifice aperture diameter `D`, metres.
    pub orifice_diameter: f64,
    /// Cumulative number of grains that have crossed downward past `plane_y`.
    pub grains_passed: u64,
    /// Cumulative mass discharged past `plane_y`, kilograms.
    pub mass_passed_kg: f64,
    /// Elapsed simulation time tracked by this meter, seconds.
    pub elapsed_s: f64,
    /// Recent `(time_s, cumulative_mass_kg)` history for windowed flow rate.
    history: Vec<(f64, f64)>,
    /// Per-grain flag indicating whether grain `i` has already crossed downward.
    counted: Vec<bool>,
}

impl OrificeFlowMeter {
    /// Creates a flow meter at horizontal plane `plane_y` for an orifice of
    /// diameter `orifice_diameter` centred at `(center_x, center_z)`.
    pub fn new(plane_y: f64, center_x: f64, center_z: f64, orifice_diameter: f64) -> Self {
        Self {
            plane_y,
            center_x,
            center_z,
            orifice_diameter,
            grains_passed: 0,
            mass_passed_kg: 0.0,
            elapsed_s: 0.0,
            history: Vec::new(),
            counted: Vec::new(),
        }
    }

    /// Resets cumulative counts and history.
    pub fn reset(&mut self) {
        self.grains_passed = 0;
        self.mass_passed_kg = 0.0;
        self.elapsed_s = 0.0;
        self.history.clear();
        self.counted.clear();
    }

    /// Average mass discharge rate over the trailing `window_s` seconds, kg/s.
    pub fn recent_mass_flow_rate(&self, window_s: f64) -> f64 {
        if self.history.len() < 2 || !window_s.is_finite() || window_s <= 0.0 {
            return if self.elapsed_s > 0.0 {
                self.mass_passed_kg / self.elapsed_s
            } else {
                0.0
            };
        }
        let &(t_now, m_now) = match self.history.last() {
            Some(v) => v,
            None => return 0.0,
        };
        let target_t = (t_now - window_s).max(0.0);
        let mut ref_sample = self.history[0];
        for &(t, m) in &self.history {
            if t <= target_t {
                ref_sample = (t, m);
            } else {
                break;
            }
        }
        let dt = t_now - ref_sample.0;
        if dt > 1e-9 {
            (m_now - ref_sample.1) / dt
        } else {
            0.0
        }
    }
}

/// A deterministic collection of position-based granular particles.
#[derive(Debug, Clone, PartialEq)]
pub struct GrainSet {
    /// Current grain centre positions, metres.
    pub positions: Vec<Vec3>,
    /// Previous substep positions for velocity derivation and friction slip, metres.
    pub prev_positions: Vec<Vec3>,
    /// Grain velocities, m/s.
    pub velocities: Vec<Vec3>,
    /// Grain radii, metres.
    pub radii: Vec<f64>,
    /// Inverse grain masses `1 / m`, 1/kg (`0` = pinned grain).
    pub inv_masses: Vec<f64>,
    /// Catalog material id (e.g. `"dry-sand"`, `"wet-sand"`, `"gravel"`, `"sugar"`, `"soil"`).
    pub material: Option<&'static str>,
    /// Static Coulomb friction coefficient `μ_s` between grains.
    pub friction: f64,
    /// Kinetic Coulomb friction coefficient `μ_k` between grains.
    pub friction_kinetic: f64,
    /// Finish/wetness friction scale (1.0 = as catalogued).
    pub friction_scale: f64,
    /// Moisture fraction `0..=1`: scales capillary cohesion between damp grains.
    pub moisture: f64,
    /// Bulk density `ρ_b`, kg/m³ (used for Beverloo reference and mass scaling).
    pub bulk_density: f64,
    /// Solid grain mineral density `ρ_s`, kg/m³.
    pub grain_density: f64,
    /// Representative grain diameter `d`, metres.
    pub grain_diameter: f64,
    /// Beverloo discharge coefficient `C`.
    pub beverloo_c: f64,
    /// Beverloo empty-annulus factor `k`.
    pub beverloo_k: f64,
    /// XPBD substeps per call to [`GrainSet::step`].
    pub substeps: usize,
    /// Constraint projection iterations per substep.
    pub iterations: usize,
    /// Displacement threshold below which a contacting grain sleeps to eliminate
    /// numerical creep, expressed as a fraction of grain radius.
    pub sleep_ratio: f64,
    /// Analytic containers (floors, boxes, silos, hourglasses, funnels).
    pub containers: Vec<GrainContainer>,
    /// Optional orifice flow meter measuring mass discharge through an aperture.
    pub flow_meter: Option<OrificeFlowMeter>,
    /// Reusable deterministic O(N) spatial hash table.
    spatial_hash: SpatialHash,
    /// Reusable candidate neighbour pairs `(i, j)` with `i < j`.
    pair_buf: Vec<(u32, u32)>,
    /// Reusable accumulated normal multipliers `λ_n` per pair per substep.
    lambda_buf: Vec<f64>,
    /// Reusable accumulated 3D tangential friction displacement per pair per substep.
    tan_vec_buf: Vec<Vec3>,
    /// Reusable cohesive tensile multipliers per pair per substep.
    coh_lambda_buf: Vec<f64>,
    /// Reusable per-grain accumulated boundary normal separation per substep.
    wall_dn_buf: Vec<f64>,
    /// Reusable per-grain accumulated boundary 3D tangential friction per substep.
    wall_t_buf: Vec<Vec3>,
    /// Reusable per-grain flag marking grains that had normal contact this substep.
    contact_buf: Vec<bool>,
    /// Reusable per-grain overburden normal load (displacement units `g·h²`).
    load_buf: Vec<f64>,
    /// Reusable per-grain downward support normal sum for overburden splitting.
    support_buf: Vec<f64>,
    /// Reusable per-grain wall Janssen shedding factor `K·μ_w`.
    wall_shed_buf: Vec<f64>,
    /// Reusable bottom-up grain order for shock propagation.
    order_buf: Vec<u32>,
}

impl Default for GrainSet {
    fn default() -> Self {
        Self::new()
    }
}

impl GrainSet {
    /// Creates an empty dry-sand grain set with standard quartz sand defaults.
    pub fn new() -> Self {
        Self {
            positions: Vec::new(),
            prev_positions: Vec::new(),
            velocities: Vec::new(),
            radii: Vec::new(),
            inv_masses: Vec::new(),
            material: Some("dry-sand"),
            friction: DEFAULT_SAND_FRICTION,
            friction_kinetic: DEFAULT_SAND_KINETIC_FRICTION,
            friction_scale: 1.0,
            moisture: 0.0,
            bulk_density: DEFAULT_BULK_DENSITY,
            grain_density: DEFAULT_GRAIN_DENSITY,
            grain_diameter: 1.0e-3,
            beverloo_c: 0.58,
            beverloo_k: 1.5,
            substeps: 4,
            iterations: 4,
            sleep_ratio: 0.008,
            containers: Vec::new(),
            flow_meter: None,
            spatial_hash: SpatialHash::new(),
            pair_buf: Vec::new(),
            lambda_buf: Vec::new(),
            tan_vec_buf: Vec::new(),
            coh_lambda_buf: Vec::new(),
            wall_dn_buf: Vec::new(),
            wall_t_buf: Vec::new(),
            contact_buf: Vec::new(),
            load_buf: Vec::new(),
            support_buf: Vec::new(),
            wall_shed_buf: Vec::new(),
            order_buf: Vec::new(),
        }
    }

    /// Creates an empty grain set configured from a catalog material id
    /// (`"dry-sand"`, `"wet-sand"`, `"gravel"`, `"sugar"`, `"soil"`, or any
    /// solid in `simbiguity-materials`).
    pub fn made_of(id: &str) -> Result<Self, PhysicsError> {
        let (m, dry, dry_k, scale) = material_surface(id, Finish::Raw, 0.0)?;
        let mut set = Self::new();
        set.material = Some(m.id);
        set.friction = dry;
        set.friction_kinetic = dry_k;
        set.friction_scale = scale;
        set.grain_density = m.mechanics.density.value;
        if let Some(g) = m.mechanics.granular {
            set.bulk_density = g.bulk_density.value;
            set.grain_diameter = g.grain_diameter.value;
            set.beverloo_c = g.beverloo_c.value;
            set.beverloo_k = g.beverloo_k.value;
            set.moisture = g.moisture.value;
        } else {
            set.bulk_density = m.mechanics.density.value * 0.58;
        }
        Ok(set)
    }

    /// Changes the moisture fraction (`0..=1`), updating capillary cohesion.
    pub fn set_moisture(&mut self, moisture: f64) -> Result<(), PhysicsError> {
        if !(moisture.is_finite() && (0.0..=1.0).contains(&moisture)) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.moisture = moisture;
        Ok(())
    }

    /// Adds a single grain of radius `radius` at `position` with initial
    /// `velocity` and returns its [`crate::GrainId`]. Its mass is computed
    /// from `grain_density * (4/3) π r³`.
    pub fn add_grain(
        &mut self,
        position: Vec3,
        velocity: Vec3,
        radius: f64,
    ) -> Result<crate::id::GrainId, PhysicsError> {
        if !position.is_finite() || !velocity.is_finite() || !(radius.is_finite() && radius > 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        let vol = (4.0 / 3.0) * PI * radius * radius * radius;
        let mass = self.grain_density * vol;
        let inv_m = if mass > 0.0 { 1.0 / mass } else { 0.0 };
        let id = crate::id::GrainId(self.positions.len());
        self.positions.push(position);
        self.prev_positions.push(position);
        self.velocities.push(velocity);
        self.radii.push(radius);
        self.inv_masses.push(inv_m);
        Ok(id)
    }

    /// Number of grains in this set.
    pub fn len(&self) -> usize {
        self.positions.len()
    }

    /// `true` when the set holds no grains.
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Total mass of all free grains, kilograms.
    pub fn total_mass(&self) -> f64 {
        self.inv_masses
            .iter()
            .map(|&w| if w > 0.0 { 1.0 / w } else { 0.0 })
            .sum()
    }

    /// Analytic Beverloo reference discharge rate (kg/s) for a circular
    /// orifice of diameter `orifice_diameter` under gravity `g` (m/s²).
    pub fn beverloo_reference_rate(&self, orifice_diameter: f64, g: f64) -> f64 {
        beverloo_mass_flow_rate(
            self.beverloo_c,
            self.bulk_density,
            g,
            orifice_diameter,
            self.beverloo_k,
            self.grain_diameter,
        )
        .unwrap_or(0.0)
    }

    /// Surface friction descriptor for [`pair_friction`].
    pub fn surface_friction(&self) -> SurfaceFriction<'_> {
        (
            self.material,
            self.friction,
            self.friction_kinetic,
            self.friction_scale,
        )
    }

    /// Kinetic and gravitational potential energy of all grains.
    pub fn energy(&self, gravity: Vec3) -> Energy {
        let mut kinetic = 0.0;
        let mut potential_gravity = 0.0;
        for i in 0..self.positions.len() {
            let w = self.inv_masses[i];
            if w <= 0.0 {
                continue;
            }
            let m = 1.0 / w;
            kinetic += 0.5 * m * self.velocities[i].length_squared();
            potential_gravity -= m * gravity.dot(self.positions[i]);
        }
        Energy {
            kinetic,
            potential_gravity,
            potential_spring: 0.0,
        }
    }

    /// Advances the grain set by `dt` seconds without external world bodies.
    pub fn step(&mut self, dt: f64, gravity: Vec3) -> Result<(), PhysicsError> {
        self.step_in_world(dt, gravity, None, &[], &mut [])
    }

    /// Advances the grain set by `dt` seconds inside a [`crate::World`],
    /// coupling two-way with `bodies` via a [`Bvh`] and colliding against
    /// `ground`, `statics`, and `self.containers`.
    pub fn step_in_world(
        &mut self,
        dt: f64,
        gravity: Vec3,
        ground: Option<&Ground>,
        statics: &[StaticBody],
        bodies: &mut [RigidBody],
    ) -> Result<(), PhysicsError> {
        if !(dt.is_finite() && dt > 0.0) {
            return Err(PhysicsError::InvalidTimeStep);
        }
        let n = self.positions.len();
        if n == 0 {
            if let Some(fm) = self.flow_meter.as_mut() {
                fm.elapsed_s += dt;
            }
            return Ok(());
        }

        let substeps = self.substeps.max(1);
        let iters = self.iterations.max(1);
        let h = dt / (substeps as f64);
        let inv_h = 1.0 / h;

        let max_r = self.radii.iter().copied().fold(0.0_f64, f64::max);
        let has_cohesion = self.moisture > 1e-6;
        // Always collect a broadphase margin (> 1.0) so touching resting pairs and
        // neighbours pushed together during constraint iterations are never missed.
        let search_factor = if has_cohesion {
            1.0 + COHESION_BRIDGE_FRACTION
        } else {
            1.08
        };
        let bridge_factor = 1.0 + COHESION_BRIDGE_FRACTION;
        let cell_size = (2.0 * max_r * search_factor).max(1e-6);

        let grain_sf: SurfaceFriction<'_> = (
            self.material,
            self.friction,
            self.friction_kinetic,
            self.friction_scale,
        );
        let (mu_s_gg, mu_k_gg) = pair_friction(grain_sf, grain_sf);
        // Jaky's at-rest lateral earth-pressure ratio K₀ = 1 - sin(φ) where tan(φ) = μ_s
        // (≈ 0.44 for dry sand μ_s = 0.67): governs Janssen wall friction σ_rr = K₀·σ_zz.
        let sin_phi = mu_s_gg / sqrt(1.0 + mu_s_gg * mu_s_gg);
        let k_janssen = (1.0 - sin_phi).clamp(0.15, 0.75);
        let g_mag = gravity.length().max(1e-6);
        // Flowing kinetic friction between non-rotating PBD spheres is below
        // flat-block μ_k because real grains roll past neighbours during rapid
        // shear flow (Beverloo orifice discharge).
        let mu_k_base = (mu_k_gg * 0.44).min(mu_s_gg);
        // Capillary cohesion parameters scaled by moisture (Mohr-Coulomb c + μ·σ_n).
        // Peaks cleanly in damp sand (moisture ~0.25-0.5) so walls stand steeply and
        // collapse back to atan(μ) when moisture drops to 0.
        let coh_factor = self.moisture.clamp(0.0, 1.0);
        let coh_shear_shift = if has_cohesion {
            coh_factor * 2.8 * max_r
        } else {
            0.0
        };
        // Compliance for XPBD tension-only capillary bridge (smaller = stronger bond).
        let coh_compliance = if has_cohesion {
            let avg_m = self.grain_density * (4.0 / 3.0) * PI * max_r * max_r * max_r;
            let stiffness =
                (140.0 * coh_factor * avg_m * gravity.length().max(9.81) / max_r).max(1e-12);
            1.0 / stiffness
        } else {
            0.0
        };

        // Precompute rigid-body BVH boxes (expanded by max_r) when rigid bodies exist.
        let mut body_boxes: Vec<Aabb> = Vec::with_capacity(bodies.len());
        let mut body_bvh = Bvh::default();
        if !bodies.is_empty() {
            for b in bodies.iter() {
                let he = b.shape.half_extents();
                let rad = he.length() + max_r * 2.0;
                let ext = Vec3::new(rad, rad, rad);
                body_boxes.push(Aabb {
                    min: b.position - ext,
                    max: b.position + ext,
                });
            }
            body_bvh = Bvh::build(&body_boxes);
        }

        // Track pre-step y for orifice flow metering.
        if let Some(fm) = self.flow_meter.as_mut() {
            if fm.counted.len() < n {
                fm.counted.resize(n, false);
            }
        }

        // Pre-predict Macklin et al. (2014 §6.2) contact stabilization pass:
        // resolves residual geometric overlap directly in `positions` without
        // injecting spurious separation velocity `Δx / h` into resting piles.
        {
            self.spatial_hash.build(&self.positions, cell_size);
            self.spatial_hash
                .collect_pairs(&self.positions, &self.radii, 1.02, &mut self.pair_buf);
            sort_pairs_bottom_up(&self.positions, &mut self.pair_buf);
            for _stab in 0..2 {
                for &(ia, ib) in &self.pair_buf {
                    let a = ia as usize;
                    let b = ib as usize;
                    let wa = self.inv_masses[a];
                    let wb = self.inv_masses[b];
                    if wa + wb <= 0.0 {
                        continue;
                    }
                    let d = self.positions[a] - self.positions[b];
                    let dist_sq = d.length_squared();
                    let r_sum = self.radii[a] + self.radii[b];
                    if dist_sq < r_sum * r_sum {
                        let dist = sqrt(dist_sq);
                        let pen = r_sum - dist;
                        // Only stabilize substantial geometric overlap (> 2% of diameter);
                        // tiny resting overlaps belong to the friction-coupled solver so
                        // frictionless separation never creeps a settled cone outward.
                        if pen > 0.02 * r_sum {
                            let n_vec = if dist > 1e-12 {
                                d * (1.0 / dist)
                            } else {
                                deterministic_fallback_normal(ia, ib)
                            };
                            let (eff_wa, eff_wb) = shock_weights(
                                self.positions[a].y,
                                self.positions[b].y,
                                wa,
                                wb,
                                n_vec.y,
                                self.velocities[a].y,
                                self.velocities[b].y,
                            );
                            let eff_sum = eff_wa + eff_wb;
                            self.positions[a] += n_vec * (pen * (eff_wa / eff_sum));
                            self.positions[b] -= n_vec * (pen * (eff_wb / eff_sum));
                        }
                    }
                }
                for i in 0..n {
                    if self.inv_masses[i] <= 0.0 {
                        continue;
                    }
                    let r = self.radii[i];
                    let p0 = self.positions[i];
                    let (mut wdn, mut wt) = (0.0, Vec3::ZERO);
                    for c in &self.containers {
                        project_grain_container(
                            &mut self.positions[i],
                            p0,
                            r,
                            c,
                            grain_sf,
                            0.0,
                            0.0,
                            0.0,
                            &mut wdn,
                            &mut wt,
                        );
                    }
                    if let Some(g) = ground {
                        let floor_y = g.y + r;
                        if self.positions[i].y < floor_y {
                            self.positions[i].y = floor_y;
                        }
                    }
                }
            }
        }

        for _sub in 0..substeps {
            // 1. Predict under gravity, applying Janssen dynamic wall-friction
            //    support above the free-fall arch inside cylindrical silos and
            //    hourglasses (Nedderman 1992 Ch. 5-6: σ_zz saturates with length
            //    λ_J = R / (2·K_d·μ_w) so orifice discharge is fill-height invariant).
            let mut janssen_silo: Option<(f64, f64, f64, f64, f64)> = None;
            for c in &self.containers {
                if let GrainContainer::Silo {
                    center_x,
                    center_z,
                    radius,
                    y_min,
                    orifice_radius,
                    friction,
                    ..
                } = *c
                {
                    if friction > 0.0 && radius > 0.0 {
                        let (mu_w, _) =
                            pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
                        // Free-fall arch & Janssen cross-sectional wall support during
                        // silo discharge (Beverloo 1961; Nedderman 1992 Ch. 5 & 10):
                        // inside the free-fall arch (y <= y_min + D) grains accelerate
                        // under full gravity g; above the arch, rough silo walls carry
                        // excess overburden with decay length λ_J so orifice flow is
                        // independent of fill height while keeping steady plug feed.
                        let lambda_j = (radius / (5.0 * mu_w.max(1e-6))).max(max_r * 3.0);
                        let arch_y = y_min + (2.5 * orifice_radius).max(0.0);
                        janssen_silo = Some((center_x, center_z, radius, arch_y, lambda_j));
                        break;
                    }
                }
            }
            for i in 0..n {
                self.prev_positions[i] = self.positions[i];
                if self.inv_masses[i] > 0.0 {
                    let mut g_eff = gravity;
                    if let Some((cx, cz, rad, arch_y, lambda_j)) = janssen_silo {
                        let p = self.positions[i];
                        if p.y > arch_y {
                            let dx = p.x - cx;
                            let dz = p.z - cz;
                            if dx * dx + dz * dz <= rad * rad {
                                let z_up = (p.y - arch_y).max(0.0);
                                let factor =
                                    simbiguity_math::float::exp(-z_up / lambda_j).max(0.08);
                                g_eff = gravity * factor;
                            }
                        }
                    }
                    self.velocities[i] += g_eff * h;
                    self.positions[i] += self.velocities[i] * h;
                }
            }

            // 2. Rebuild deterministic O(N) spatial hash and collect candidate pairs.
            self.spatial_hash.build(&self.positions, cell_size);
            self.spatial_hash.collect_pairs(
                &self.positions,
                &self.radii,
                search_factor,
                &mut self.pair_buf,
            );

            // Sort pairs bottom-up by lower particle y (shock propagation, Macklin §6.2).
            sort_pairs_bottom_up(&self.positions, &mut self.pair_buf);

            self.lambda_buf.clear();
            self.lambda_buf.resize(self.pair_buf.len(), 0.0);
            self.tan_vec_buf.clear();
            self.tan_vec_buf.resize(self.pair_buf.len(), Vec3::ZERO);
            self.coh_lambda_buf.clear();
            if has_cohesion {
                self.coh_lambda_buf.resize(self.pair_buf.len(), 0.0);
            }
            self.wall_dn_buf.clear();
            self.wall_dn_buf.resize(n, 0.0);
            self.wall_t_buf.clear();
            self.wall_t_buf.resize(n, Vec3::ZERO);
            self.contact_buf.clear();
            self.contact_buf.resize(n, false);

            // Bottom-up grain order for container/boundary projection.
            self.order_buf.clear();
            self.order_buf.extend(0..n as u32);
            let pos_order = &self.positions;
            simbiguity_core::sort::heapsort_by(&mut self.order_buf, |&a, &b| {
                pos_order[a as usize]
                    .y
                    .total_cmp(&pos_order[b as usize].y)
                    .then(a.cmp(&b))
            });

            // 2b. Top-down overburden load propagation with Janssen wall shedding.
            //     Computes realistic multi-layer overburden normal stress σ_zz (in
            //     XPBD displacement units g·h²) in O(N + P) so deep piles keep
            //     full base friction and tall silos saturate via wall friction.
            let g_step = gravity.length() * h * h;
            self.load_buf.clear();
            self.load_buf.resize(n, g_step);
            self.support_buf.clear();
            self.support_buf.resize(n, 0.0);
            self.wall_shed_buf.clear();
            self.wall_shed_buf.resize(n, 0.0);
            for i in 0..n {
                if self.inv_masses[i] <= 0.0 {
                    self.load_buf[i] = 0.0;
                    continue;
                }
                let p = self.positions[i];
                let r = self.radii[i];
                let mut on_floor = false;
                let mut shed = 0.0_f64;
                for c in &self.containers {
                    let (fl, ws) = container_support_flags(p, r, c, grain_sf, k_janssen);
                    on_floor |= fl;
                    if ws > shed {
                        shed = ws;
                    }
                }
                if let Some(g) = ground {
                    if p.y <= g.y + r * 1.35 {
                        on_floor = true;
                    }
                }
                if on_floor {
                    self.support_buf[i] += 1.0;
                }
                self.wall_shed_buf[i] = shed;
            }
            for &(ia, ib) in &self.pair_buf {
                let a = ia as usize;
                let b = ib as usize;
                let d = self.positions[a] - self.positions[b];
                let r_sum = self.radii[a] + self.radii[b];
                let dist_sq = d.length_squared();
                if dist_sq < (r_sum * 1.05) * (r_sum * 1.05) && dist_sq > 1e-18 {
                    let ny = d.y / sqrt(dist_sq);
                    if ny > 0.2 {
                        self.support_buf[a] += ny;
                    } else if ny < -0.2 {
                        self.support_buf[b] += -ny;
                    }
                }
            }
            // Sweep pairs top-down (reverse of bottom-up sorted pair_buf).
            for &(ia, ib) in self.pair_buf.iter().rev() {
                let a = ia as usize;
                let b = ib as usize;
                let d = self.positions[a] - self.positions[b];
                let r_sum = self.radii[a] + self.radii[b];
                let dist_sq = d.length_squared();
                if dist_sq >= (r_sum * 1.05) * (r_sum * 1.05) || dist_sq <= 1e-18 {
                    continue;
                }
                let ny = d.y / sqrt(dist_sq);
                if ny > 0.2 {
                    let sup = self.support_buf[a];
                    if sup > 0.0 {
                        let shed_frac = 1.0 / (1.0 + self.wall_shed_buf[a]);
                        self.load_buf[b] += self.load_buf[a] * shed_frac * (ny / sup);
                    }
                } else if ny < -0.2 {
                    let sup = self.support_buf[b];
                    if sup > 0.0 {
                        let shed_frac = 1.0 / (1.0 + self.wall_shed_buf[b]);
                        self.load_buf[a] += self.load_buf[b] * shed_frac * (-ny / sup);
                    }
                }
            }
            // Cap overburden load smoothly at 20 grain-layers to prevent numerical runaways
            // in very dense transient clusters.
            let max_load = 20.0 * g_step;
            for l in &mut self.load_buf {
                if *l > max_load {
                    *l = max_load;
                }
            }

            // 3. Constraint projection iterations:
            //    Project boundaries FIRST so floor/wall support propagates upward
            //    through the entire bottom-up grain sweep on iteration 0.
            for _iter in 0..iters {
                // 3a. Analytic containers, world ground, static meshes.
                for idx_i in 0..self.order_buf.len() {
                    let i = self.order_buf[idx_i] as usize;
                    if self.inv_masses[i] <= 0.0 {
                        continue;
                    }
                    let r = self.radii[i];
                    let prev_p = self.prev_positions[i];
                    let load_i = self.load_buf[i];

                    for c in &self.containers {
                        project_grain_container(
                            &mut self.positions[i],
                            prev_p,
                            r,
                            c,
                            grain_sf,
                            load_i,
                            k_janssen,
                            coh_shear_shift,
                            &mut self.wall_dn_buf[i],
                            &mut self.wall_t_buf[i],
                        );
                    }

                    if let Some(g) = ground {
                        let floor_y = g.y + r;
                        if self.positions[i].y <= floor_y + 1e-7 {
                            let pen = (floor_y - self.positions[i].y).max(0.0);
                            if self.positions[i].y < floor_y {
                                self.positions[i].y = floor_y;
                            }
                            if pen > 0.0 || self.wall_dn_buf[i] > 0.0 {
                                let (mu_s, mu_k) = pair_friction(
                                    grain_sf,
                                    (None, g.friction, g.friction * 0.75, 1.0),
                                );
                                apply_coulomb_wall_friction_acc(
                                    &mut self.positions[i],
                                    prev_p,
                                    Vec3::Y,
                                    pen,
                                    load_i,
                                    coh_shear_shift,
                                    mu_s,
                                    mu_k,
                                    &mut self.wall_dn_buf[i],
                                    &mut self.wall_t_buf[i],
                                );
                            }
                        }
                    }

                    for st in statics {
                        if let Some(c) = st.collider.closest_point(self.positions[i], r * 3.0) {
                            let n_vec = c.face_normal;
                            let signed = (self.positions[i] - c.point).dot(n_vec);
                            let prev_signed = (prev_p - c.point).dot(n_vec);
                            if prev_signed >= -r && signed < r {
                                let pen = r - signed;
                                self.positions[i] += n_vec * pen;
                                let (mu_s, mu_k) = pair_friction(
                                    grain_sf,
                                    (
                                        st.material,
                                        st.friction,
                                        st.friction_kinetic,
                                        st.friction_scale,
                                    ),
                                );
                                apply_coulomb_wall_friction_acc(
                                    &mut self.positions[i],
                                    prev_p,
                                    n_vec,
                                    pen,
                                    load_i * n_vec.y.abs().max(k_janssen),
                                    coh_shear_shift,
                                    mu_s,
                                    mu_k,
                                    &mut self.wall_dn_buf[i],
                                    &mut self.wall_t_buf[i],
                                );
                            }
                        }
                    }
                }

                // 3b. Grain-grain contact + exact 3D vector Coulomb friction + capillary cohesion.
                for p_idx in 0..self.pair_buf.len() {
                    let (ia, ib) = self.pair_buf[p_idx];
                    let a = ia as usize;
                    let b = ib as usize;
                    let wa = self.inv_masses[a];
                    let wb = self.inv_masses[b];
                    let w_sum = wa + wb;
                    if w_sum <= 0.0 {
                        continue;
                    }
                    let d = self.positions[a] - self.positions[b];
                    let dist_sq = d.length_squared();
                    let r_sum = self.radii[a] + self.radii[b];
                    let active_contact = dist_sq < r_sum * r_sum
                        || (self.lambda_buf[p_idx] > 0.0
                            && dist_sq < (r_sum * 1.02) * (r_sum * 1.02));

                    if active_contact {
                        let dist = sqrt(dist_sq);
                        let n_vec = if dist > 1e-12 {
                            d * (1.0 / dist)
                        } else {
                            deterministic_fallback_normal(ia, ib)
                        };
                        let (eff_wa, eff_wb) = shock_weights(
                            self.positions[a].y,
                            self.positions[b].y,
                            wa,
                            wb,
                            n_vec.y,
                            self.velocities[a].y,
                            self.velocities[b].y,
                        );
                        let eff_sum = eff_wa + eff_wb;
                        if dist < r_sum {
                            let pen = r_sum - dist;
                            let dl = pen / w_sum;
                            self.lambda_buf[p_idx] += dl;
                            self.contact_buf[a] = true;
                            self.contact_buf[b] = true;
                            let corr_a = pen * (eff_wa / eff_sum);
                            let corr_b = pen * (eff_wb / eff_sum);
                            self.positions[a] += n_vec * corr_a;
                            self.positions[b] -= n_vec * corr_b;
                        }

                        // Exact 3D vector iteration-invariant XPBD Coulomb friction with
                        // vertical overburden normal load and dimensionless Froude-gated
                        // angular interlocking (Zhou et al. 1999; MiDi 2004 μ(I) rheology):
                        // at low Froude number (Fr = max(|v_a|, |v_b|) / √(g·d) < 0.75,
                        // settling piles), angular facets interlock on sloped contacts so
                        // spherical grains reproduce macroscopic repose atan(μ_s); in
                        // rapid shear flow (Fr >= 0.75, Beverloo orifice discharge where
                        // Fr ~ √(D/d) ~ 3), grains dilate and roll freely at μ_k_base.
                        let upper_load = if self.positions[a].y >= self.positions[b].y {
                            self.load_buf[a]
                        } else {
                            self.load_buf[b]
                        };
                        let vert = n_vec.y.abs();
                        let overburden_n = upper_load * vert;
                        let d_n_total =
                            (self.lambda_buf[p_idx] * w_sum).max(overburden_n) + coh_shear_shift;
                        let v_g = sqrt(g_mag * r_sum);
                        let v_max = self.velocities[a].length().max(self.velocities[b].length());
                        let quasi_static = (1.0 - v_max / (0.75 * v_g)).clamp(0.0, 1.0);
                        let mu_s_pair = mu_s_gg * (1.0 + 2.45 * quasi_static * vert);
                        let mu_k_pair = (mu_k_base
                            + (mu_k_gg * 1.95 - mu_k_base).max(0.0) * quasi_static * vert)
                            .min(mu_s_pair);
                        let dx = (self.positions[a] - self.prev_positions[a])
                            - (self.positions[b] - self.prev_positions[b]);
                        let dx_t = dx - n_vec * dx.dot(n_vec);
                        let t_prev = self.tan_vec_buf[p_idx];
                        let t_prev_t = t_prev - n_vec * t_prev.dot(n_vec);
                        let t_trial = t_prev_t + dx_t;
                        let len_trial = t_trial.length();
                        let t_new = if len_trial <= mu_s_pair * d_n_total {
                            t_trial
                        } else if len_trial > 1e-15 {
                            t_trial * ((mu_k_pair * d_n_total) / len_trial)
                        } else {
                            Vec3::ZERO
                        };
                        let df = t_new - t_prev_t;
                        self.tan_vec_buf[p_idx] = t_new;
                        self.positions[a] -= df * (eff_wa / eff_sum);
                        self.positions[b] += df * (eff_wb / eff_sum);
                    } else if has_cohesion {
                        let max_bridge = r_sum * bridge_factor;
                        if dist_sq < max_bridge * max_bridge {
                            // Tension-only XPBD capillary bridge reusing crate::xpbd.
                            if let Ok(dc) = DistanceConstraint::new(
                                a,
                                b,
                                r_sum,
                                coh_compliance,
                                ConstraintKind::Stretch,
                            ) {
                                let prev_a = self.positions[a];
                                let prev_b = self.positions[b];
                                dc.project(
                                    &mut self.positions,
                                    &self.inv_masses,
                                    h,
                                    &mut self.coh_lambda_buf[p_idx],
                                );
                                // Cap per-iteration capillary pull to prevent explosive snapping.
                                let max_pull = 0.28 * coh_factor * r_sum;
                                let da = self.positions[a] - prev_a;
                                if da.length() > max_pull {
                                    self.positions[a] = prev_a + da * (max_pull / da.length());
                                }
                                let db = self.positions[b] - prev_b;
                                if db.length() > max_pull {
                                    self.positions[b] = prev_b + db * (max_pull / db.length());
                                }
                            }
                        }
                    }
                }

                // 3c. Two-way rigid-body coupling accelerated by Bvh.
                couple_rigid_bodies(
                    &mut self.positions,
                    &self.prev_positions,
                    &self.radii,
                    &self.inv_masses,
                    bodies,
                    &mut body_boxes,
                    &mut body_bvh,
                    grain_sf,
                    coh_shear_shift,
                    max_r,
                    h,
                    inv_h,
                );
            }

            // Final boundary clamp so no grain rests outside its container or below floor.
            for idx_i in 0..self.order_buf.len() {
                let i = self.order_buf[idx_i] as usize;
                if self.inv_masses[i] <= 0.0 {
                    continue;
                }
                let r = self.radii[i];
                let prev_p = self.prev_positions[i];
                let load_i = self.load_buf[i];
                for c in &self.containers {
                    project_grain_container(
                        &mut self.positions[i],
                        prev_p,
                        r,
                        c,
                        grain_sf,
                        load_i,
                        k_janssen,
                        coh_shear_shift,
                        &mut self.wall_dn_buf[i],
                        &mut self.wall_t_buf[i],
                    );
                }
                if let Some(g) = ground {
                    let floor_y = g.y + r;
                    if self.positions[i].y < floor_y {
                        let pen = floor_y - self.positions[i].y;
                        self.positions[i].y = floor_y;
                        let (mu_s, mu_k) =
                            pair_friction(grain_sf, (None, g.friction, g.friction * 0.75, 1.0));
                        apply_coulomb_wall_friction_acc(
                            &mut self.positions[i],
                            prev_p,
                            Vec3::Y,
                            pen,
                            load_i,
                            coh_shear_shift,
                            mu_s,
                            mu_k,
                            &mut self.wall_dn_buf[i],
                            &mut self.wall_t_buf[i],
                        );
                    }
                }
            }

            // 4. Derive velocities from actual displacement; damp sub-threshold creep
            //    ONLY on contacting grains so free-falling/orifice grains never freeze.
            let vel_damp = (1.0 - 0.12 * h).clamp(0.95, 1.0);
            for i in 0..n {
                if self.inv_masses[i] <= 0.0 {
                    self.velocities[i] = Vec3::ZERO;
                    continue;
                }
                let disp = self.positions[i] - self.prev_positions[i];
                let in_contact = self.contact_buf[i] || self.wall_dn_buf[i] > 0.0;
                // Macklin et al. (2014 §6.3) scale-invariant contact sleeping:
                // velocity threshold proportional to μ_s·√(g·d) stops numerical
                // micro-creep on settled cones at atan(μ_s) while leaving
                // frictionless grains (μ_s = 0), avalanches, and orifice flow free.
                let sleep_eps = if in_contact && mu_s_gg > 0.0 && self.sleep_ratio > 0.0 {
                    let v_g = sqrt(g_mag * 2.0 * self.radii[i]);
                    let v_sleep = (self.sleep_ratio / 0.008) * 0.244 * mu_s_gg * v_g;
                    v_sleep * h
                } else {
                    0.0
                };
                if disp.length_squared() < sleep_eps * sleep_eps {
                    self.positions[i] = self.prev_positions[i];
                    self.velocities[i] = Vec3::ZERO;
                } else {
                    self.velocities[i] = disp * (inv_h * vel_damp);
                }
            }

            // 5. Record orifice crossings if a flow meter is attached.
            if let Some(fm) = self.flow_meter.as_mut() {
                fm.elapsed_s += h;
                let max_r_sq = (fm.orifice_diameter * 0.75) * (fm.orifice_diameter * 0.75);
                for i in 0..n {
                    if !fm.counted[i] && self.positions[i].y < fm.plane_y {
                        let dx = self.positions[i].x - fm.center_x;
                        let dz = self.positions[i].z - fm.center_z;
                        if dx * dx + dz * dz <= max_r_sq {
                            fm.counted[i] = true;
                            fm.grains_passed += 1;
                            if self.inv_masses[i] > 0.0 {
                                fm.mass_passed_kg += 1.0 / self.inv_masses[i];
                            }
                        }
                    }
                }
            }
        }

        if let Some(fm) = self.flow_meter.as_mut() {
            fm.history.push((fm.elapsed_s, fm.mass_passed_kg));
            if fm.history.len() > 240 {
                fm.history.remove(0);
            }
        }

        Ok(())
    }

    /// Measures the static angle of repose (radians) of a conical pile centred
    /// near `(center_x, center_z)` by fitting the radial upper envelope
    /// `y_max(r) = a − s·r` across the flank of the cone (`0.15·R .. 0.85·R`).
    ///
    /// Returns `0.0` if fewer than 16 grains are present or the pile has no
    /// measurable radial spread.
    pub fn measure_angle_of_repose(&self, center_x: f64, center_z: f64) -> f64 {
        let n = self.positions.len();
        if n < 16 {
            return 0.0;
        }
        let mut radii_xz: Vec<f64> = Vec::with_capacity(n);
        let mut y_min = f64::INFINITY;
        for (i, p) in self.positions.iter().enumerate() {
            let dx = p.x - center_x;
            let dz = p.z - center_z;
            let r = sqrt(dx * dx + dz * dz);
            radii_xz.push(r);
            let base = p.y - self.radii[i];
            if base < y_min {
                y_min = base;
            }
        }
        simbiguity_core::sort::heapsort_by(&mut radii_xz, f64::total_cmp);
        // Use the 95th-percentile radius so a few stray rolled grains never stretch the bins.
        let r_cone = radii_xz[(n * 95 / 100).min(n - 1)];
        if !(r_cone > 1e-6 && y_min.is_finite()) {
            return 0.0;
        }

        const BINS: usize = 16;
        let mut bin_y = [f64::NEG_INFINITY; BINS];
        let mut bin_r_sum = [0.0_f64; BINS];
        let mut bin_count = [0usize; BINS];

        for (i, p) in self.positions.iter().enumerate() {
            let dx = p.x - center_x;
            let dz = p.z - center_z;
            let r = sqrt(dx * dx + dz * dz);
            if r > r_cone {
                continue;
            }
            let frac = (r / r_cone).clamp(0.0, 0.999_999);
            let b = (frac * (BINS as f64)) as usize;
            let top = p.y + self.radii[i] - y_min;
            if top > bin_y[b] {
                bin_y[b] = top;
            }
            bin_r_sum[b] += r;
            bin_count[b] += 1;
        }

        // Linear least squares on the middle flank (skipping rounded apex and toe).
        let mut sx = 0.0;
        let mut sy = 0.0;
        let mut sxx = 0.0;
        let mut sxy = 0.0;
        let mut m = 0.0;
        for b in 2..(BINS - 2) {
            if bin_count[b] >= 3 && bin_y[b] > 0.0 {
                let x = bin_r_sum[b] / (bin_count[b] as f64);
                let y = bin_y[b];
                sx += x;
                sy += y;
                sxx += x * x;
                sxy += x * y;
                m += 1.0;
            }
        }
        if m < 3.0 {
            return 0.0;
        }
        let denom = m * sxx - sx * sx;
        if denom.abs() < 1e-18 {
            return 0.0;
        }
        let slope = -(m * sxy - sx * sy) / denom;
        if slope <= 0.0 {
            0.0
        } else {
            atan(slope)
        }
    }

    /// Deterministic 64-bit FNV-1a hash of grain positions and velocities for
    /// cross-platform (native vs WASM) bit-identity verification.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: f64| {
            // Canonicalize -0.0 to +0.0 before hashing raw IEEE-754 bits.
            let bits = if v == 0.0 {
                0.0_f64.to_bits()
            } else {
                v.to_bits()
            };
            for byte in bits.to_le_bytes() {
                *h ^= u64::from(byte);
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for p in &self.positions {
            mix(&mut h, p.x);
            mix(&mut h, p.y);
            mix(&mut h, p.z);
        }
        for v in &self.velocities {
            mix(&mut h, v.x);
            mix(&mut h, v.y);
            mix(&mut h, v.z);
        }
        h
    }
}

/// Sorts grain contact pairs bottom-up by the lower grain's `y` coordinate,
/// breaking ties by `(a, b)` for deterministic shock propagation.
pub(crate) fn sort_pairs_bottom_up(positions: &[Vec3], pairs: &mut [(u32, u32)]) {
    simbiguity_core::sort::heapsort_by(pairs, |&(a0, b0), &(a1, b1)| {
        let y0 = positions[a0 as usize].y.min(positions[b0 as usize].y);
        let y1 = positions[a1 as usize].y.min(positions[b1 as usize].y);
        y0.total_cmp(&y1).then(a0.cmp(&a1)).then(b0.cmp(&b1))
    });
}

/// Helper: computes the tangent of an angle in radians, clamped safely below
/// vertical so heightfield/talus math never divides by zero.
pub(crate) fn clamped_talus_slope(angle_rad: f64) -> f64 {
    tan(angle_rad.clamp(0.05, 1.45))
}

/// Returns `(angle_of_repose_rad, default_moisture, linear_albedo_rgb)` for a
/// catalog material id, letting view crates read material defaults without a
/// direct dependency on `simbiguity-materials`.
pub fn granular_material_info(id: &str) -> Option<(f64, f64, [f32; 3])> {
    let m = simbiguity_materials::find(id).ok()?;
    let (angle, moisture) = match m.mechanics.granular {
        Some(g) => (g.angle_of_repose.value, g.moisture.value),
        None => (34.0 * PI / 180.0, 0.0),
    };
    let albedo = m.look.map_or([0.72, 0.59, 0.40], |l| l.albedo.value);
    Some((
        angle,
        moisture,
        [albedo[0] as f32, albedo[1] as f32, albedo[2] as f32],
    ))
}
