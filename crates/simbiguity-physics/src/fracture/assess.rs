//! Impact stress evaluation for brittle fracture: Weibull strength scatter,
//! effective Hertz contact curvature radius, and Hertzian ring tensile stress
//! checks against Griffith–Irwin fracture thresholds.

use alloc::vec::Vec;

use simbiguity_core::rng::Rng;
use simbiguity_materials::derived::{
    effective_modulus, hertz_peak_force, hertz_peak_pressure, hertz_ring_tensile_stress,
    irwin_strength,
};
use simbiguity_materials::Strength;
use simbiguity_math::float::{ln, powf, round};
use simbiguity_math::Vec3;

use crate::id::BodyId;
use crate::rigid::{RigidBody, Shape};
use crate::solver::{ImpactContact, RESTITUTION_THRESHOLD};
use crate::surface::StaticBody;

use super::{FractureAssessment, SURFACE_FLAW_GEOMETRY_FACTOR};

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
/// body's shape when [`super::Breakable::contact_radius`] is `None`.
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
/// and bodies without a [`super::Breakable`] component never break.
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
        (Some(ia), _) => bodies.get(ia.index()).and_then(|b| b.material),
        (None, Some(si)) => statics.get(si.index()).and_then(|s| s.material),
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
            .get(contact.body_b.index())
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
    body_id: BodyId,
    other_body: Option<BodyId>,
    partner_material_id: &str,
    normal_into_body: Vec3,
    contact: &ImpactContact,
    bodies: &[RigidBody],
) -> Option<FractureAssessment> {
    let body = bodies.get(body_id.index())?;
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
            .get(i.index())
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
        body: body_id,
        point: contact.point,
        normal: normal_into_body,
        peak_stress: sigma_r,
        strength: sigma_f,
        impact_energy,
        energy_ratio,
        fragment_count,
    })
}
