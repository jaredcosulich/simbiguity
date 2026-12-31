//! Brittle fracture of rigid solids from Hertzian impact stress,
//! Griffith–Irwin fracture mechanics, Weibull strength scatter, and
//! impact-centred 3D Voronoi cell clipping.
//!
//! ## Physical model
//!
//! 1. **Impact stress (Hertz, 1882):** At contact between two solids with
//!    combined modulus `E*`, effective mass `m_eff`, closing speed `v` and
//!    curvature radius `R`, the peak Hertzian contact force is
//!    `F_max = (4/3)·E*·√R·δ_max^(3/2)` (falling back to quasi-static
//!    `F = J / dt` below [`crate::solver::RESTITUTION_THRESHOLD`]), giving peak
//!    contact pressure `p₀ = (6·F·E*² / (π³·R²))^(1/3)` and radial ring
//!    tensile stress `σ_r = ((1 − 2ν)/3)·p₀` around the contact perimeter.
//! 2. **Fracture criterion (Griffith / Irwin + Weibull):** Each brittle
//!    material (`Strength::brittle == true`) has a characteristic strength
//!    `σ₀ = K_IC / (Y·√(π·a))` (`Y = 1.12` for a surface flaw). An object's
//!    specific strength is drawn once from a seeded Weibull distribution
//!    `σ_f = σ₀ · (−ln(1 − u))^(1/m)` so identical cups show realistic scatter
//!    while replaying bit-identically for the same seed.
//! 3. **Fragmentation (3D Voronoi clipping):** When `σ_r > σ_f`, the excess
//!    impact energy ratio `E_impact / E_fracture = (σ_r / σ_f)^5` selects the
//!    target piece count. Seeds are placed denser near the impact point and the
//!    original convex polyhedron is clipped by exact bisector half-spaces,
//!    conserving total volume, mass, linear momentum and angular momentum.

mod assess;
mod polyhedron;
mod shatter;
mod voronoi;

pub use assess::{default_contact_radius, fracture_check, sample_weibull_strength};
pub use polyhedron::ConvexPolyhedron;
pub use shatter::{fracture_body, total_momentum};
pub use voronoi::{sample_voronoi_seeds, voronoi_cells, voronoi_fragments};

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::id::BodyId;

/// Dimensionless geometry factor `Y` for a surface edge crack in a brittle
/// solid (Irwin / Anderson eq. 2.48).
pub const SURFACE_FLAW_GEOMETRY_FACTOR: f64 = 1.12;

/// Default maximum fragment count produced in a single break, bounding frame
/// budget even for high-energy impacts.
pub const DEFAULT_MAX_FRAGMENTS: usize = 18;

/// Default minimum fragment volume as a fraction of the parent solid's volume.
pub const DEFAULT_MIN_FRAGMENT_FRACTION: f64 = 0.02;

/// Opt-in brittle fracture configuration attached to a [`crate::RigidBody`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakable {
    /// Seed controlling both the object's Weibull strength draw and its
    /// Voronoi fracture pattern.
    pub seed: u64,
    /// Effective contact radius of curvature `R` (m) for Hertz stress.
    /// `None` derives `R` from the body's shape.
    pub contact_radius: Option<f64>,
    /// Minimum cell volume as a fraction of the parent volume (`0..1`).
    /// Smaller cells are pruned so tiny slivers merge back into neighbours.
    pub min_fragment_fraction: f64,
    /// Upper bound on fragments created in one fracture event.
    pub max_fragments: usize,
    /// Remaining fracture generations (`0` prevents further shattering).
    pub generation: u8,
    /// Optional explicit fracture strength `σ_f` (Pa) overriding the Weibull
    /// draw (useful for controlled experiments).
    pub strength_override: Option<f64>,
}

impl Breakable {
    /// Creates a breakable component seeded by `seed` with default fracture
    /// limits (`max_fragments = 18`, `min_fragment_fraction = 0.02`,
    /// `generation = 1`).
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            contact_radius: None,
            min_fragment_fraction: DEFAULT_MIN_FRAGMENT_FRACTION,
            max_fragments: DEFAULT_MAX_FRAGMENTS,
            generation: 1,
            strength_override: None,
        }
    }

    /// Sets an explicit contact radius of curvature `R` (m) for Hertz stress.
    pub fn with_contact_radius(mut self, radius: f64) -> Self {
        self.contact_radius = Some(radius);
        self
    }

    /// Sets the maximum number of fragments produced in a single break.
    pub fn with_max_fragments(mut self, max_fragments: usize) -> Self {
        self.max_fragments = max_fragments.max(2);
        self
    }

    /// Sets the minimum fragment volume fraction (`0..0.5`).
    pub fn with_min_fragment_fraction(mut self, fraction: f64) -> Self {
        self.min_fragment_fraction = fraction.clamp(0.0, 0.45);
        self
    }

    /// Sets how many times spawned fragments may break again (`0` = once only).
    pub fn with_generation(mut self, generation: u8) -> Self {
        self.generation = generation;
        self
    }

    /// Overrides the Weibull strength draw with an explicit fracture strength
    /// `strength_pa` (Pa).
    pub fn with_strength_override(mut self, strength_pa: f64) -> Self {
        self.strength_override = Some(strength_pa);
        self
    }
}

/// Evaluation of one impact on one breakable body that exceeded its fracture
/// strength.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FractureAssessment {
    /// Identifier of the breaking body in `World::bodies`.
    pub body: BodyId,
    /// World-space contact point where fracture initiates (m).
    pub point: Vec3,
    /// Contact normal pointing toward the breaking body (unit vector).
    pub normal: Vec3,
    /// Peak Hertzian ring tensile stress `σ_r` at the contact rim (Pa).
    pub peak_stress: f64,
    /// This body's sampled Weibull / Griffith–Irwin fracture strength `σ_f` (Pa).
    pub strength: f64,
    /// Impact kinetic energy associated with the collision (J).
    pub impact_energy: f64,
    /// Excess energy ratio `E_impact / E_fracture = (σ_r / σ_f)^5` (`>= 1`).
    pub energy_ratio: f64,
    /// Target number of Voronoi fragments (`>= 2`).
    pub fragment_count: usize,
}

/// Event emitted by [`crate::World::step`] whenever a breakable rigid body
/// shatters.
#[derive(Debug, Clone, PartialEq)]
pub struct Fractured {
    /// Identifier of the original body in [`crate::World::bodies`] (reused by
    /// the first fragment so other body handles do not shift).
    pub body: BodyId,
    /// Identifiers of all spawned fragment bodies in [`crate::World::bodies`].
    pub fragments: Vec<BodyId>,
    /// World-space impact point where the break started (m).
    pub point: Vec3,
    /// Impact energy that drove the fracture (J).
    pub energy: f64,
    /// Peak Hertzian ring tensile stress `σ_r` (Pa).
    pub peak_stress: f64,
    /// Sampled fracture strength `σ_f` of the object (Pa).
    pub strength: f64,
}
