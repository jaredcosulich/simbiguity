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

mod polyhedron;
mod voronoi;

pub use polyhedron::ConvexPolyhedron;
pub use voronoi::{sample_voronoi_seeds, voronoi_cells, voronoi_fragments};

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::rng::Rng;
use simbiguity_materials::derived::{
    effective_modulus, hertz_peak_force, hertz_peak_pressure, hertz_ring_tensile_stress,
    irwin_strength,
};
use simbiguity_materials::Strength;
use simbiguity_math::float::{ln, powf, round, sqrt};
use simbiguity_math::Vec3;

use crate::joint_rows::solve3;
use crate::rigid::{RigidBody, Shape};
use crate::solver::{ImpactContact, RESTITUTION_THRESHOLD};
use crate::surface::StaticBody;

use polyhedron::Vec3FloorExt;

/// Dimensionless geometry factor `Y` for a surface edge crack in a brittle
/// solid (Irwin / Anderson eq. 2.48).
pub const SURFACE_FLAW_GEOMETRY_FACTOR: f64 = 1.12;

/// Default maximum fragment count produced in a single break, bounding frame
/// budget even for high-energy impacts.
pub const DEFAULT_MAX_FRAGMENTS: usize = 18;

/// Default minimum fragment volume as a fraction of the parent solid's volume.
pub const DEFAULT_MIN_FRAGMENT_FRACTION: f64 = 0.02;

/// Opt-in brittle fracture configuration attached to a [`RigidBody`].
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
    /// Index of the breaking body in `World::bodies`.
    pub body: usize,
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
    /// Index of the original body in [`crate::World::bodies`] (reused by the
    /// first fragment so other body indices do not shift).
    pub body: usize,
    /// Indices of all spawned fragment bodies in [`crate::World::bodies`].
    pub fragments: Vec<usize>,
    /// World-space impact point where the break started (m).
    pub point: Vec3,
    /// Impact energy that drove the fracture (J).
    pub energy: f64,
    /// Peak Hertzian ring tensile stress `σ_r` (Pa).
    pub peak_stress: f64,
    /// Sampled fracture strength `σ_f` of the object (Pa).
    pub strength: f64,
}

/// Samples a deterministic Weibull fracture strength `σ_f` (Pa) for an object
/// made of a material with strength block `strength`, using `seed`.
///
/// The characteristic strength comes from Irwin's law
/// `σ₀ = K_IC / (Y·√(π·a))` (`Y = 1.12`), and the Weibull inverse CDF
/// `σ_f = σ₀ · (−ln(1 − u))^(1/m)` captures real sample-to-sample scatter.
pub fn sample_weibull_strength(strength: &Strength, seed: u64) -> f64 {
    let sigma_0 = irwin_strength(
        strength.fracture_toughness.value,
        strength.flaw_size.value,
        SURFACE_FLAW_GEOMETRY_FACTOR,
    )
    .unwrap_or(strength.tensile_strength.value);
    let m = strength.weibull_modulus.value.max(1.0);
    let mut rng = Rng::new(seed);
    let u = rng.next_f64().clamp(1e-6, 1.0 - 1e-6);
    sigma_0 * powf(-ln(1.0 - u), 1.0 / m)
}

/// Default effective Hertz contact curvature radius `R` (m) inferred from a
/// body's shape when [`Breakable::contact_radius`] is `None`.
pub fn default_contact_radius(shape: &Shape) -> f64 {
    match shape {
        Shape::Sphere { r } => *r,
        Shape::Capsule { r, .. } => *r,
        Shape::Box { half_extents } => {
            let avg = (half_extents.x + half_extents.y + half_extents.z) / 3.0;
            avg.clamp(0.015, 0.06)
        }
        Shape::Hull { .. } => {
            let h = shape.half_extents();
            let avg = (h.x + h.y + h.z) / 3.0;
            avg.clamp(0.015, 0.06)
        }
    }
}

/// Evaluates whether either body participating in `contact` exceeds its
/// brittle fracture strength under Hertzian contact stress.
///
/// Non-brittle materials (`Strength::brittle == false`, such as brass or oak)
/// and bodies without a [`Breakable`] component never break.
pub fn fracture_check(
    contact: &ImpactContact,
    bodies: &[RigidBody],
    statics: &[StaticBody],
    ground_material: Option<&str>,
) -> Vec<FractureAssessment> {
    let mut out = Vec::new();
    if contact.impulse <= 0.0 || !contact.impulse.is_finite() {
        return out;
    }

    let partner_a_mat = match (contact.body_a, contact.static_index) {
        (Some(ia), _) => bodies.get(ia).and_then(|b| b.material),
        (None, Some(si)) => statics.get(si).and_then(|s| s.material),
        (None, None) => ground_material,
    };

    // Check body_b (struck by body_a, static mesh, or ground).
    if let Some(a) = check_one_body(
        contact.body_b,
        contact.body_a,
        partner_a_mat.unwrap_or("concrete"),
        contact.normal,
        contact,
        bodies,
    ) {
        out.push(a);
    }

    // Check body_a if this is a body-body collision.
    if let Some(ia) = contact.body_a {
        let partner_b_mat = bodies
            .get(contact.body_b)
            .and_then(|b| b.material)
            .unwrap_or("concrete");
        if let Some(a) = check_one_body(
            ia,
            Some(contact.body_b),
            partner_b_mat,
            -contact.normal,
            contact,
            bodies,
        ) {
            out.push(a);
        }
    }

    out
}

fn check_one_body(
    body_idx: usize,
    other_body: Option<usize>,
    partner_material_id: &str,
    normal_into_body: Vec3,
    contact: &ImpactContact,
    bodies: &[RigidBody],
) -> Option<FractureAssessment> {
    let body = bodies.get(body_idx)?;
    let brk = body.breakable?;
    if brk.generation == 0 {
        return None;
    }

    let mat = simbiguity_materials::find(body.material?).ok()?;
    let strength = mat.mechanics.strength?;
    if !strength.brittle {
        return None;
    }
    let el_body = mat.mechanics.elastic?;

    let partner_mat = simbiguity_materials::find(partner_material_id).ok()?;
    let el_partner = partner_mat.mechanics.elastic?;

    let e_star = effective_modulus(
        el_body.youngs_modulus.value,
        el_body.poisson_ratio.value,
        el_partner.youngs_modulus.value,
        el_partner.poisson_ratio.value,
    )
    .ok()?;

    // Effective collision mass m_eff.
    let other_mass = other_body.and_then(|i| {
        bodies
            .get(i)
            .and_then(|b| if b.kinematic { None } else { Some(b.mass) })
    });
    let m_eff = if body.kinematic {
        other_mass?
    } else if let Some(m2) = other_mass {
        (body.mass * m2) / (body.mass + m2)
    } else {
        body.mass
    };
    if !(m_eff > 0.0 && m_eff.is_finite()) {
        return None;
    }

    let radius = brk
        .contact_radius
        .unwrap_or_else(|| default_contact_radius(&body.shape));

    // Effective closing speed: use the solver's pre-contact approach speed
    // when above the resting-contact threshold; below that threshold treat
    // the load as quasi-static F = J / dt so resting objects do not shatter
    // from single-step gravity impulses.
    let v_approach = contact.approach_speed.max(0.0);
    let f_static = if contact.dt > 0.0 {
        contact.impulse / contact.dt
    } else {
        0.0
    };
    let (peak_force, impact_energy) = if v_approach > RESTITUTION_THRESHOLD {
        let f_hertz = hertz_peak_force(m_eff, radius, v_approach, e_star).ok()?;
        let energy = 0.5 * m_eff * v_approach * v_approach;
        (f_hertz.max(f_static), energy)
    } else if f_static > 0.0 {
        (f_static, 0.5 * m_eff * v_approach * v_approach)
    } else {
        return None;
    };

    let p0 = hertz_peak_pressure(peak_force, radius, e_star).ok()?;
    let sigma_r = hertz_ring_tensile_stress(p0, el_body.poisson_ratio.value).ok()?;

    let sigma_f = brk
        .strength_override
        .unwrap_or_else(|| sample_weibull_strength(strength, brk.seed));
    if sigma_r <= sigma_f {
        return None;
    }

    // Because Hertzian tensile stress scales as E_impact^(1/5), the exact
    // impact-to-threshold energy ratio is (σ_r / σ_f)^5.
    let stress_ratio = sigma_r / sigma_f;
    let energy_ratio = powf(stress_ratio, 5.0);
    let raw_count = 2.0 + 3.0 * powf((energy_ratio - 1.0).max(0.0), 0.65);
    let fragment_count = (round(raw_count) as usize).clamp(2, brk.max_fragments.max(2));

    Some(FractureAssessment {
        body: body_idx,
        point: contact.point,
        normal: normal_into_body,
        peak_stress: sigma_r,
        strength: sigma_f,
        impact_energy,
        energy_ratio,
        fragment_count,
    })
}

/// Splits `body` into dynamic convex [`RigidBody`] fragments (along with
/// their exact local [`ConvexPolyhedron`] meshes) for `assessment`.
///
/// Volume, mass, linear momentum (`Σ m_k v_k == M V`), and angular momentum
/// (`Σ [m_k r_k × (v_k − V) + I_k ω_k] == I Ω`) are conserved to floating-point
/// precision while fragments receive a balanced outward separation velocity
/// centred on the impact point.
pub fn fracture_body(
    body: &RigidBody,
    assessment: &FractureAssessment,
) -> (Vec<RigidBody>, Vec<ConvexPolyhedron>) {
    let brk = body.breakable.unwrap_or_else(|| Breakable::new(1));
    let poly = ConvexPolyhedron::from_shape(&body.shape);
    let (parent_vol, parent_centroid_local) = poly.volume_and_centroid();
    let local_impact = body.to_local(assessment.point);
    let voronoi_seed = brk.seed ^ 0x9E37_79B9_7F4A_7C15;
    let seeds = sample_voronoi_seeds(&poly, local_impact, assessment.fragment_count, voronoi_seed);
    let cells = voronoi_cells(&poly, &seeds, brk.min_fragment_fraction);

    if cells.len() < 2 || parent_vol <= 1e-18 {
        return (vec![body.clone()], vec![poly]);
    }

    // Recenter each cell on its exact centroid and collect masses & offsets.
    let mut recentered: Vec<ConvexPolyhedron> = Vec::with_capacity(cells.len());
    let mut cell_vols: Vec<f64> = Vec::with_capacity(cells.len());
    let mut world_centroids: Vec<Vec3> = Vec::with_capacity(cells.len());
    let mut total_vol = 0.0;

    for cell in cells {
        let (v, _) = cell.volume_and_centroid();
        let (local_poly, c_local) = cell.recentered();
        total_vol += v;
        cell_vols.push(v);
        world_centroids.push(body.to_world(c_local));
        recentered.push(local_poly);
    }

    let parent_cm = body.to_world(parent_centroid_local);
    let total_mass = body.mass;
    let parent_v = body.linear_velocity;
    let parent_w = body.angular_velocity;
    let parent_l = if body.kinematic {
        Vec3::ZERO
    } else {
        body.apply_inertia_world(parent_w)
    };

    // Build fragment RigidBody shells first so we know each fragment's exact
    // inertia tensor for angular momentum conservation.
    let mut frags: Vec<RigidBody> = Vec::with_capacity(recentered.len());
    let mut masses: Vec<f64> = Vec::with_capacity(recentered.len());
    let mut rel_pos: Vec<Vec3> = Vec::with_capacity(recentered.len());

    for (k, poly_k) in recentered.iter().enumerate() {
        let m_k = (total_mass * (cell_vols[k] / total_vol)).max(1e-9);
        masses.push(m_k);
        rel_pos.push(world_centroids[k] - parent_cm);

        let shape = poly_k.to_shape();
        let mut frag = RigidBody::new(m_k, shape, world_centroids[k]).unwrap_or_else(|_| {
            let h = poly_k.to_shape().half_extents().max_component_floor(1e-3);
            RigidBody::new(m_k, Shape::Box { half_extents: h }, world_centroids[k])
                .unwrap_or_else(|_| body.clone())
        });
        frag.orientation = body.orientation;
        frag.restitution = body.restitution;
        frag.friction = body.friction;
        frag.friction_kinetic = body.friction_kinetic;
        frag.material = body.material;
        frag.friction_scale = body.friction_scale;
        frag.ccd = body.ccd;
        frag.sleeping = false;
        frag.still_time = 0.0;
        let next_gen = brk.generation.saturating_sub(1);
        if next_gen > 0 {
            frag.breakable = Some(Breakable {
                seed: brk
                    .seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(k as u64 + 1),
                generation: next_gen,
                ..brk
            });
        }
        frags.push(frag);
    }

    // Outward separation kick from the impact point, projected to carry zero
    // net linear momentum and zero net orbital angular momentum.
    let excess = (assessment.energy_ratio - 1.0).max(0.0);
    let kick_mag = if excess > 0.0 && assessment.impact_energy > 0.0 {
        (0.28
            * sqrt(assessment.impact_energy / total_mass.max(1e-6))
            * powf(excess.min(16.0), 0.25))
        .clamp(0.15, 2.2)
    } else {
        0.0
    };

    let mut kicks: Vec<Vec3> = Vec::with_capacity(frags.len());
    let mut kick_rng = Rng::new(voronoi_seed ^ 0x517C_C1B7_2722_0A95);
    for &r_k in &rel_pos {
        let from_hit = (parent_cm + r_k) - assessment.point;
        let dir = from_hit
            .normalize()
            .or_else(|| r_k.normalize())
            .unwrap_or(Vec3::Y);
        let jitter = Vec3::new(
            kick_rng.next_f64() - 0.5,
            kick_rng.next_f64() - 0.5,
            kick_rng.next_f64() - 0.5,
        ) * 0.25;
        let kick_dir = (dir + jitter).normalize().unwrap_or(dir);
        kicks.push(kick_dir * kick_mag);
    }

    // 1. Subtract mass-weighted mean kick -> Σ m_k u'_k = 0.
    let mut sum_m = 0.0;
    let mut sum_mu = Vec3::ZERO;
    for (k, &u) in kicks.iter().enumerate() {
        sum_m += masses[k];
        sum_mu += u * masses[k];
    }
    let u_mean = sum_mu * (1.0 / sum_m.max(1e-18));
    for u in &mut kicks {
        *u -= u_mean;
    }

    // 2. Remove any net orbital angular momentum from kicks: solve J_orb · dw = L_kick.
    let mut l_kick = Vec3::ZERO;
    let mut j_orb = [[0.0_f64; 3]; 3];
    for k in 0..frags.len() {
        let m = masses[k];
        let r = rel_pos[k];
        l_kick += r.cross(kicks[k]) * m;
        let r2 = r.length_squared();
        j_orb[0][0] += m * (r2 - r.x * r.x);
        j_orb[1][1] += m * (r2 - r.y * r.y);
        j_orb[2][2] += m * (r2 - r.z * r.z);
        j_orb[0][1] -= m * r.x * r.y;
        j_orb[0][2] -= m * r.x * r.z;
        j_orb[1][2] -= m * r.y * r.z;
    }
    j_orb[1][0] = j_orb[0][1];
    j_orb[2][0] = j_orb[0][2];
    j_orb[2][1] = j_orb[1][2];

    let cols = [
        Vec3::new(j_orb[0][0], j_orb[1][0], j_orb[2][0]),
        Vec3::new(j_orb[0][1], j_orb[1][1], j_orb[2][1]),
        Vec3::new(j_orb[0][2], j_orb[1][2], j_orb[2][2]),
    ];
    if let Some(dw_orb) = solve3(cols, l_kick) {
        for (k, u) in kicks.iter_mut().enumerate() {
            *u -= dw_orb.cross(rel_pos[k]);
        }
        // Re-zero tiny linear momentum drift from numerical centroid rounding.
        let mut drift = Vec3::ZERO;
        for (k, &u) in kicks.iter().enumerate() {
            drift += u * masses[k];
        }
        let u_corr = drift * (1.0 / sum_m.max(1e-18));
        for u in &mut kicks {
            *u -= u_corr;
        }
    }

    // 3. Assign linear velocities: v_k = V + Ω × r_k + u_k, and subtract any
    //    exact centroid residual so Σ m_k v_k == M V to machine precision.
    let mut sum_mv = Vec3::ZERO;
    for (k, frag) in frags.iter_mut().enumerate() {
        frag.linear_velocity = parent_v + parent_w.cross(rel_pos[k]) + kicks[k];
        sum_mv += frag.linear_velocity * masses[k];
    }
    let v_err = (sum_mv - parent_v * sum_m) * (1.0 / sum_m.max(1e-18));
    for frag in &mut frags {
        frag.linear_velocity -= v_err;
    }

    // 4. Give fragments a small tumble and solve Σ I_k · Δω = L_parent - L_current
    //    so total angular momentum (orbital + spin) matches L_parent to machine
    //    precision.
    let mut l_current = Vec3::ZERO;
    let mut i_spin = [[0.0_f64; 3]; 3];
    for (k, frag) in frags.iter_mut().enumerate() {
        let tumble = if kick_mag > 0.0 {
            let axis = rel_pos[k].cross(kicks[k]).normalize().unwrap_or(Vec3::Y);
            axis * (kick_mag * 3.5)
        } else {
            Vec3::ZERO
        };
        frag.angular_velocity = parent_w + tumble;
        l_current += rel_pos[k].cross(frag.linear_velocity - parent_v) * masses[k]
            + frag.apply_inertia_world(frag.angular_velocity);

        // Accumulate world-frame inertia matrix I_k = Σ_a (1 / inv_i_a) c_a c_aᵀ.
        let axes = [
            frag.orientation.rotate(Vec3::X),
            frag.orientation.rotate(Vec3::Y),
            frag.orientation.rotate(Vec3::Z),
        ];
        let principals = [
            1.0 / frag.inv_inertia_body.x,
            1.0 / frag.inv_inertia_body.y,
            1.0 / frag.inv_inertia_body.z,
        ];
        for a in 0..3 {
            let c = axes[a];
            let p = principals[a];
            i_spin[0][0] += p * c.x * c.x;
            i_spin[0][1] += p * c.x * c.y;
            i_spin[0][2] += p * c.x * c.z;
            i_spin[1][1] += p * c.y * c.y;
            i_spin[1][2] += p * c.y * c.z;
            i_spin[2][2] += p * c.z * c.z;
        }
    }
    i_spin[1][0] = i_spin[0][1];
    i_spin[2][0] = i_spin[0][2];
    i_spin[2][1] = i_spin[1][2];

    let spin_cols = [
        Vec3::new(i_spin[0][0], i_spin[1][0], i_spin[2][0]),
        Vec3::new(i_spin[0][1], i_spin[1][1], i_spin[2][1]),
        Vec3::new(i_spin[0][2], i_spin[1][2], i_spin[2][2]),
    ];
    if let Some(dw) = solve3(spin_cols, parent_l - l_current) {
        for frag in &mut frags {
            frag.angular_velocity += dw;
        }
    }

    (frags, recentered)
}

/// Computes the total linear momentum `Σ m_k v_k` (kg·m/s) and total angular
/// momentum about `origin` `Σ (m_k (x_k − origin) × v_k + I_k ω_k)` (kg·m²/s)
/// of a set of rigid bodies.
pub fn total_momentum(bodies: &[RigidBody], origin: Vec3) -> (Vec3, Vec3) {
    let mut linear = Vec3::ZERO;
    let mut angular = Vec3::ZERO;
    for b in bodies {
        if b.kinematic {
            continue;
        }
        linear += b.linear_velocity * b.mass;
        angular += (b.position - origin).cross(b.linear_velocity) * b.mass
            + b.apply_inertia_world(b.angular_velocity);
    }
    (linear, angular)
}
