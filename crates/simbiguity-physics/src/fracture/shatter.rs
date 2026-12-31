//! Fragment generation and momentum conservation when a brittle [`RigidBody`]
//! shatters into convex Voronoi polyhedra.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::rng::Rng;
use simbiguity_math::float::{powf, sqrt};
use simbiguity_math::Vec3;

use crate::joint_rows::solve3;
use crate::rigid::{RigidBody, Shape};

use super::polyhedron::Vec3FloorExt;
use super::{sample_voronoi_seeds, voronoi_cells, Breakable, ConvexPolyhedron, FractureAssessment};

struct FragmentShells {
    frags: Vec<RigidBody>,
    recentered: Vec<ConvexPolyhedron>,
    masses: Vec<f64>,
    rel_pos: Vec<Vec3>,
}

/// Builds recentered fragment [`RigidBody`] shells, masses, and centroid offsets
/// from clipped Voronoi `cells`.
fn build_fragment_bodies(
    body: &RigidBody,
    brk: Breakable,
    cells: Vec<ConvexPolyhedron>,
    parent_cm: Vec3,
) -> FragmentShells {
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

    let mut frags: Vec<RigidBody> = Vec::with_capacity(recentered.len());
    let mut masses: Vec<f64> = Vec::with_capacity(recentered.len());
    let mut rel_pos: Vec<Vec3> = Vec::with_capacity(recentered.len());

    for (k, poly_k) in recentered.iter().enumerate() {
        let m_k = (body.mass * (cell_vols[k] / total_vol)).max(1e-9);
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

    FragmentShells {
        frags,
        recentered,
        masses,
        rel_pos,
    }
}

/// Generates outward separation velocities centred on the impact point and
/// projects them so they carry zero net linear momentum and zero net orbital
/// angular momentum.
fn compute_balanced_kicks(
    masses: &[f64],
    rel_pos: &[Vec3],
    parent_cm: Vec3,
    assessment: &FractureAssessment,
    total_mass: f64,
    voronoi_seed: u64,
) -> (Vec<Vec3>, f64) {
    let excess = (assessment.energy_ratio - 1.0).max(0.0);
    let kick_mag = if excess > 0.0 && assessment.impact_energy > 0.0 {
        (0.28
            * sqrt(assessment.impact_energy / total_mass.max(1e-6))
            * powf(excess.min(16.0), 0.25))
        .clamp(0.15, 2.2)
    } else {
        0.0
    };

    let mut kicks: Vec<Vec3> = Vec::with_capacity(rel_pos.len());
    let mut kick_rng = Rng::new(voronoi_seed ^ 0x517C_C1B7_2722_0A95);
    for &r_k in rel_pos {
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
    for k in 0..rel_pos.len() {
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

    (kicks, kick_mag)
}

/// Assigns linear and angular velocities to `shells.frags` so total linear
/// momentum (`Σ m_k v_k == M V`) and total angular momentum
/// (`Σ [m_k r_k × (v_k − V) + I_k ω_k] == I Ω`) match `parent` to machine
/// precision.
fn apply_conserved_velocities(
    shells: &mut FragmentShells,
    kicks: &[Vec3],
    kick_mag: f64,
    parent: &RigidBody,
    parent_l: Vec3,
) {
    let parent_v = parent.linear_velocity;
    let parent_w = parent.angular_velocity;
    let mut sum_m = 0.0;
    let mut sum_mv = Vec3::ZERO;
    for (k, frag) in shells.frags.iter_mut().enumerate() {
        sum_m += shells.masses[k];
        frag.linear_velocity = parent_v + parent_w.cross(shells.rel_pos[k]) + kicks[k];
        sum_mv += frag.linear_velocity * shells.masses[k];
    }
    let v_err = (sum_mv - parent_v * sum_m) * (1.0 / sum_m.max(1e-18));
    for frag in shells.frags.iter_mut() {
        frag.linear_velocity -= v_err;
    }

    // Give fragments a small tumble and solve Σ I_k · Δω = L_parent - L_current
    // so total angular momentum (orbital + spin) matches L_parent to machine
    // precision.
    let mut l_current = Vec3::ZERO;
    let mut i_spin = [[0.0_f64; 3]; 3];
    for (k, frag) in shells.frags.iter_mut().enumerate() {
        let tumble = if kick_mag > 0.0 {
            let axis = shells.rel_pos[k]
                .cross(kicks[k])
                .normalize()
                .unwrap_or(Vec3::Y);
            axis * (kick_mag * 3.5)
        } else {
            Vec3::ZERO
        };
        frag.angular_velocity = parent_w + tumble;
        l_current += shells.rel_pos[k].cross(frag.linear_velocity - parent_v) * shells.masses[k]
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
        for frag in shells.frags.iter_mut() {
            frag.angular_velocity += dw;
        }
    }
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

    let parent_cm = body.to_world(parent_centroid_local);
    let parent_l = if body.kinematic {
        Vec3::ZERO
    } else {
        body.apply_inertia_world(body.angular_velocity)
    };

    let mut shells = build_fragment_bodies(body, brk, cells, parent_cm);
    let (kicks, kick_mag) = compute_balanced_kicks(
        &shells.masses,
        &shells.rel_pos,
        parent_cm,
        assessment,
        body.mass,
        voronoi_seed,
    );
    apply_conserved_velocities(&mut shells, &kicks, kick_mag, body, parent_l);

    (shells.frags, shells.recentered)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::BodyId;

    fn sample_assessment(energy_ratio: f64, impact_energy: f64) -> FractureAssessment {
        FractureAssessment {
            body: BodyId(0),
            point: Vec3::new(0.0, -0.05, 0.0),
            normal: Vec3::Y,
            peak_stress: 120.0e6,
            strength: 50.0e6,
            impact_energy,
            energy_ratio,
            fragment_count: 6,
        }
    }

    /// `compute_balanced_kicks` produces zero net linear momentum and zero net
    /// orbital angular momentum for positive excess energy, and zero kicks when
    /// excess energy is zero.
    #[test]
    fn balanced_kicks_carry_zero_net_linear_and_orbital_momentum() {
        let masses = [0.25, 0.35, 0.20, 0.20];
        let raw_pos = [
            Vec3::new(0.05, 0.02, -0.01),
            Vec3::new(-0.04, 0.03, 0.02),
            Vec3::new(0.01, -0.05, 0.03),
            Vec3::new(-0.02, -0.01, -0.04),
        ];
        // `rel_pos` is relative to the parent's mass-weighted centroid (Σ m_k r_k == 0).
        let cm: Vec3 = masses
            .iter()
            .zip(&raw_pos)
            .fold(Vec3::ZERO, |acc, (&m, &p)| acc + p * m);
        let rel_pos = raw_pos.map(|p| p - cm);

        let (kicks, mag) = compute_balanced_kicks(
            &masses,
            &rel_pos,
            Vec3::ZERO,
            &sample_assessment(4.0, 2.0),
            1.0,
            42,
        );
        assert!(mag > 0.0);
        let net_p: Vec3 = masses
            .iter()
            .zip(&kicks)
            .fold(Vec3::ZERO, |acc, (&m, &u)| acc + u * m);
        let net_l: Vec3 = masses
            .iter()
            .zip(&rel_pos)
            .zip(&kicks)
            .fold(Vec3::ZERO, |acc, ((&m, &r), &u)| acc + r.cross(u) * m);
        assert!(net_p.length() < 1e-12, "net kick momentum {net_p:?}");
        assert!(
            net_l.length() < 1e-12,
            "net kick angular momentum {net_l:?}"
        );

        let (zero_kicks, zero_mag) = compute_balanced_kicks(
            &masses,
            &rel_pos,
            Vec3::ZERO,
            &sample_assessment(1.0, 0.0),
            1.0,
            42,
        );
        assert_eq!(zero_mag, 0.0);
        assert!(zero_kicks.iter().all(|u| u.length() < 1e-12));
    }

    /// `apply_conserved_velocities` matches both total linear momentum and
    /// total angular momentum of a spinning parent body to machine precision.
    #[test]
    fn apply_conserved_velocities_matches_parent_linear_and_angular_momentum() {
        let mut parent = RigidBody::new_box(0.4, Vec3::new(0.06, 0.06, 0.06), Vec3::Y).unwrap();
        parent.linear_velocity = Vec3::new(1.2, -2.5, 0.4);
        parent.angular_velocity = Vec3::new(1.5, -2.0, 3.0);
        let brk = Breakable::new(17);
        let poly = ConvexPolyhedron::from_shape(&parent.shape);
        let seeds = sample_voronoi_seeds(&poly, Vec3::ZERO, 6, 17);
        let cells = voronoi_cells(&poly, &seeds, 0.02);

        let mut shells = build_fragment_bodies(&parent, brk, cells, Vec3::Y);
        let (kicks, kick_mag) = compute_balanced_kicks(
            &shells.masses,
            &shells.rel_pos,
            Vec3::Y,
            &sample_assessment(5.0, 2.5),
            parent.mass,
            17,
        );
        let parent_l = parent.apply_inertia_world(parent.angular_velocity);
        apply_conserved_velocities(&mut shells, &kicks, kick_mag, &parent, parent_l);

        let (p_before, l_before) = total_momentum(core::slice::from_ref(&parent), Vec3::Y);
        let (p_after, l_after) = total_momentum(&shells.frags, Vec3::Y);
        assert!((p_after - p_before).length() < 1e-12);
        assert!((l_after - l_before).length() < 1e-12);
    }

    /// `build_fragment_bodies` preserves parent material properties, decrements
    /// generation count, and sums fragment masses to parent mass.
    #[test]
    fn build_fragment_bodies_preserves_mass_and_decrements_generation() {
        let mut body = RigidBody::new_box(0.5, Vec3::new(0.06, 0.06, 0.06), Vec3::Y).unwrap();
        body.material = Some("glass");
        body.restitution = 0.25;
        body.ccd = true;
        let brk = Breakable::new(9).with_generation(2);
        let poly = ConvexPolyhedron::from_shape(&body.shape);
        let seeds = sample_voronoi_seeds(&poly, Vec3::ZERO, 6, 99);
        let cells = voronoi_cells(&poly, &seeds, 0.02);

        let shells = build_fragment_bodies(&body, brk, cells, Vec3::Y);
        assert!(shells.frags.len() >= 2);
        let total_m: f64 = shells.masses.iter().sum();
        assert!((total_m - body.mass).abs() < 1e-9);
        for f in &shells.frags {
            assert_eq!(f.material, Some("glass"));
            assert!(f.ccd);
            assert_eq!(f.breakable.unwrap().generation, 1);
        }
    }
}
