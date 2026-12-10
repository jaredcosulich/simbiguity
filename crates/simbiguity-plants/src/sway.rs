//! Modal branch dynamics: tapered cantilevers swaying under aerodynamic wind drag.
//!
//! Each branch segment is modelled as a damped modal oscillator at its first
//! Euler–Bernoulli cantilever bending mode (Stam 1997; Habel et al. 2009):
//!
//! ```text
//! f₁ = (β₁L)² / (2π) · √(E·I / (ρ·A·L⁴)),   β₁L = 1.875104069
//! ```
//!
//! with Young's modulus `E` and density `ρ` from [`simbiguity_materials`],
//! circular cross-section `A = π r²`, `I = π r⁴ / 4`, driven by aerodynamic
//! drag `½ ρ_air C_d A v²`, stepped via an exact analytic damped-oscillator
//! update that is unconditionally stable at any time step and conserves energy
//! to machine precision when undamped. Parent-to-child hierarchical coupling
//! carries every child branch's base with its parent's deformed tip and
//! transfers base acceleration during gusts.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float::{powf, sin_cos, sqrt, tanh};
use simbiguity_math::{Quat, Vec3};

use crate::colonisation::{BranchSegment, Leaf, Plant};
use crate::error::PlantError;
pub use crate::oscillator::{
    cantilever_first_mode_hz, euler_bernoulli_drag_deflection_m, ModalOscillator, WoodProperties,
    AIR_DENSITY_KG_M3, BRANCH_DRAG_COEFF, CANTILEVER_BETA1_L, LEAF_DRAG_COEFF,
};

/// Generalized mass fraction of the tip-normalized first cantilever mode:
/// `∫₀¹ φ₁(ξ)² dξ = 0.25`.
const MODE_MASS_FRACTION: f64 = 0.25;

/// Generalized uniform-load projection of the tip-normalized first cantilever
/// mode: `∫₀¹ φ₁(ξ) dξ ≈ 0.391494`.
const UNIFORM_LOAD_INTEGRAL: f64 = 0.391_493_977_465_327;

/// Maximum per-segment bend angle clamp for extreme storm loads, radians (~75°).
const MAX_SEGMENT_BEND_RAD: f64 = 1.30;

/// Deformed world-space frame of one woody [`BranchSegment`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BranchTransform {
    /// Deformed start point of the segment (attached to its parent's deformed tip), m.
    pub start: Vec3,
    /// Deformed end point of the segment, m.
    pub end: Vec3,
    /// Accumulated world rotation from rest pose to deformed pose.
    pub rotation: Quat,
    /// Magnitude of this segment's local bend angle, radians.
    pub local_bend_rad: f64,
}

#[derive(Debug, Clone)]
struct BranchNodeMode {
    parent: Option<usize>,
    rest_start: Vec3,
    rest_vec: Vec3,
    rest_dir: Vec3,
    basis_u: Vec3,
    basis_v: Vec3,
    seg_len: f64,
    subtree_len: f64,
    order: u32,
    freq_hz: f64,
    effective_mass: f64,
    subtree_rod_area: f64,
    subtree_leaf_area: f64,
    osc_u: ModalOscillator,
    osc_v: ModalOscillator,
    prev_tip_vel: Vec3,
    tip_accel: Vec3,
}

/// Hierarchical modal sway solver for all branches of a [`Plant`].
#[derive(Debug, Clone)]
pub struct BranchModes {
    nodes: Vec<BranchNodeMode>,
    transforms: Vec<BranchTransform>,
    elapsed_s: f64,
}

impl BranchModes {
    /// Builds modal oscillators for every branch segment of `plant` using `wood`.
    ///
    /// Mature trunks (`radius > tip_radius`) include secondary heartwood radial
    /// thickening `(r / r_tip)^0.55` and dense-crown aerodynamic sheltering so a
    /// 50-year oak resists storms while a young sapling bends sharply over.
    pub fn from_plant(plant: &Plant, wood: WoodProperties) -> Result<Self, PlantError> {
        Self::build(
            plant.branches(),
            plant.leaves(),
            wood,
            Some(plant.species().tip_radius_m),
        )
    }

    /// Builds modal oscillators directly from `segments`, `leaves`, and `wood`
    /// with unscaled bare-beam cross-sections (exact Euler–Bernoulli cantilever
    /// geometry for bare rods and custom assemblies).
    pub fn from_segments(
        segments: &[BranchSegment],
        leaves: &[Leaf],
        wood: WoodProperties,
    ) -> Result<Self, PlantError> {
        Self::build(segments, leaves, wood, None)
    }

    fn build(
        segments: &[BranchSegment],
        leaves: &[Leaf],
        wood: WoodProperties,
        tip_radius_m: Option<f64>,
    ) -> Result<Self, PlantError> {
        let wood = WoodProperties::new(
            wood.youngs_modulus_pa,
            wood.density_kg_m3,
            wood.damping_ratio,
        )?;
        let n = segments.len();
        if n == 0 {
            return Ok(Self {
                nodes: Vec::new(),
                transforms: Vec::new(),
                elapsed_s: 0.0,
            });
        }

        let sub = accumulate_subtrees(segments, leaves);
        let mut nodes = Vec::with_capacity(n);
        let mut transforms = Vec::with_capacity(n);

        for (i, seg) in segments.iter().enumerate() {
            let rest_vec = seg.end - seg.start;
            let l = sub.seg_len[i];
            let rest_dir = rest_vec.normalize().unwrap_or(Vec3::Y);
            let (basis_u, basis_v) = orthonormal_basis(rest_dir);

            let r_raw = 0.5 * (seg.radius_start + seg.radius).max(1e-4);
            // Secondary heartwood thickening on mature trunks/boughs (`r > tip_r`)
            // while keeping terminal twigs and bare rods at their exact radius.
            let r_eff = match tip_radius_m {
                Some(tip_r) if r_raw > tip_r && tip_r > 1e-5 => r_raw * powf(r_raw / tip_r, 0.58),
                _ => r_raw,
            };
            let l_sub = sub.subtree_len[i].max(l);

            // Bare Euler-Bernoulli cantilever first mode frequency.
            let bare_freq =
                cantilever_first_mode_hz(l_sub, r_eff, wood.youngs_modulus_pa, wood.density_kg_m3);

            // Aerodynamic crown sheltering: interior leaves sit in the wind shadow
            // of windward foliage, saturating effective drag area for dense crowns.
            let raw_leaf = sub.subtree_leaf_area[i];
            let eff_leaf_area = if raw_leaf > 0.0 {
                raw_leaf / (1.0 + 0.09 * raw_leaf)
            } else {
                0.0
            };

            // Modal mass of the equivalent cantilever of radius r_eff, length l_sub,
            // plus carried foliage mass (~0.18 kg/m² of leaf area).
            let bare_beam_mass = wood.density_kg_m3 * PI * r_eff * r_eff * l_sub;
            let bare_m_eff = MODE_MASS_FRACTION * bare_beam_mass;
            let leaf_mass = 0.18 * eff_leaf_area;
            let m_eff = (bare_m_eff + leaf_mass).max(1e-6);

            // Leaf inertia lowers natural frequency slightly while preserving exact
            // bare cantilever frequency when leaf_area == 0.
            let mass_ratio = bare_m_eff / m_eff;
            let freq_hz = bare_freq * sqrt(mass_ratio);

            // Higher-order twigs carry proportionally more aerodynamic damping.
            let damp = if wood.damping_ratio == 0.0 {
                0.0
            } else {
                (wood.damping_ratio + 0.015 * f64::from(seg.order).min(4.0)).min(0.45)
            };

            nodes.push(BranchNodeMode {
                parent: seg.parent.filter(|&p| p < n),
                rest_start: seg.start,
                rest_vec,
                rest_dir,
                basis_u,
                basis_v,
                seg_len: l,
                subtree_len: l_sub,
                order: seg.order,
                freq_hz,
                effective_mass: m_eff,
                subtree_rod_area: sub.subtree_rod_area[i],
                subtree_leaf_area: eff_leaf_area,
                osc_u: ModalOscillator::new(freq_hz, damp),
                osc_v: ModalOscillator::new(freq_hz, damp),
                prev_tip_vel: Vec3::ZERO,
                tip_accel: Vec3::ZERO,
            });
            transforms.push(BranchTransform {
                start: seg.start,
                end: seg.end,
                rotation: Quat::IDENTITY,
                local_bend_rad: 0.0,
            });
        }

        Ok(Self {
            nodes,
            transforms,
            elapsed_s: 0.0,
        })
    }

    /// Number of branch segments tracked.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// `true` when there are no branch segments.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// First-mode natural frequency (Hz) of branch segment `idx`.
    pub fn frequency_hz(&self, idx: usize) -> f64 {
        self.nodes.get(idx).map_or(0.0, |n| n.freq_hz)
    }

    /// Trunk base (segment `0`) first bending-mode natural frequency, Hz.
    pub fn trunk_frequency_hz(&self) -> f64 {
        self.frequency_hz(0)
    }

    /// Representative outer-twig natural frequency (median of highest-order segments), Hz.
    pub fn twig_frequency_hz(&self) -> f64 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let max_order = self.nodes.iter().map(|n| n.order).max().unwrap_or(0);
        let mut sum = 0.0;
        let mut count = 0usize;
        for n in &self.nodes {
            if n.order == max_order {
                sum += n.freq_hz;
                count += 1;
            }
        }
        if count > 0 {
            sum / count as f64
        } else {
            self.trunk_frequency_hz()
        }
    }

    /// Current physical modal tip deflection vector (m) of segment `idx` in its
    /// local rest-perpendicular plane.
    pub fn tip_deflection(&self, idx: usize) -> Vec3 {
        match self.nodes.get(idx) {
            Some(n) => n.basis_u * n.osc_u.x + n.basis_v * n.osc_v.x,
            None => Vec3::ZERO,
        }
    }

    /// Deformed world-space transforms of every branch segment.
    pub fn transforms(&self) -> &[BranchTransform] {
        &self.transforms
    }

    /// Maximum total angular deflection of any branch from its rest direction, degrees.
    pub fn max_bend_deg(&self) -> f64 {
        self.max_bend_deg_where(|_| true)
    }

    /// Maximum angular deflection of the main stem (`order == 0` trunk segments), degrees.
    pub fn trunk_bend_deg(&self) -> f64 {
        self.max_bend_deg_where(|n| n.order == 0)
    }

    fn max_bend_deg_where(&self, pred: impl Fn(&BranchNodeMode) -> bool) -> f64 {
        let mut max_rad = 0.0_f64;
        for (node, xf) in self.nodes.iter().zip(&self.transforms) {
            if !pred(node) || xf.rotation == Quat::IDENTITY {
                continue;
            }
            let cur_dir = xf.rotation.rotate(node.rest_dir);
            let dot = cur_dir.dot(node.rest_dir).clamp(-1.0, 1.0);
            if dot >= 1.0 - 1e-15 {
                continue;
            }
            let angle = simbiguity_math::float::acos(dot);
            if angle > max_rad {
                max_rad = angle;
            }
        }
        max_rad.to_degrees()
    }

    /// Resets every branch oscillator and deformed transform to rest.
    pub fn reset(&mut self) {
        self.elapsed_s = 0.0;
        for (node, xf) in self.nodes.iter_mut().zip(&mut self.transforms) {
            node.osc_u.reset();
            node.osc_v.reset();
            node.prev_tip_vel = Vec3::ZERO;
            node.tip_accel = Vec3::ZERO;
            *xf = BranchTransform {
                start: node.rest_start,
                end: node.rest_start + node.rest_vec,
                rotation: Quat::IDENTITY,
                local_bend_rad: 0.0,
            };
        }
    }

    /// Advances all branch modal oscillators by `dt` seconds under `wind_at(world_pos)`
    /// (wind velocity vector in m/s), propagating parent tip motion to children.
    pub fn step(&mut self, dt: f64, wind_at: impl Fn(Vec3) -> Vec3) {
        if !(dt.is_finite() && dt > 0.0) || self.nodes.is_empty() {
            return;
        }
        self.elapsed_s += dt;
        let inv_dt = 1.0 / dt;

        for i in 0..self.nodes.len() {
            let parent = self.nodes[i].parent;
            let (parent_end, parent_rot, parent_accel) = match parent {
                Some(p) => (
                    self.transforms[p].end,
                    self.transforms[p].rotation,
                    self.nodes[p].tip_accel,
                ),
                None => (self.nodes[i].rest_start, Quat::IDENTITY, Vec3::ZERO),
            };

            let node = &mut self.nodes[i];
            let sample_pos = parent_end + parent_rot.rotate(node.rest_vec * 0.5);
            let wind = wind_at(sample_pos);

            // Transform wind and parent base acceleration into this segment's rest frame.
            let inv_parent = parent_rot.conjugate();
            let wind_local = inv_parent.rotate(wind);
            let wind_perp = wind_local - node.rest_dir * wind_local.dot(node.rest_dir);
            let speed = wind_perp.length();

            // Aerodynamic drag: ½ ρ_air C_d A v² projected onto the first cantilever mode.
            // Bare rod drag uses the analytical mode-1 integral ∫₀¹ φ₁(ξ) dξ; leaf drag
            // acts near the outer crown (φ₁ ≈ 1).
            let f_rod = UNIFORM_LOAD_INTEGRAL
                * 0.5
                * AIR_DENSITY_KG_M3
                * BRANCH_DRAG_COEFF
                * node.subtree_rod_area
                * speed;
            let f_leaf = 0.5 * AIR_DENSITY_KG_M3 * LEAF_DRAG_COEFF * node.subtree_leaf_area * speed;
            let force_vec = wind_perp * (f_rod + f_leaf);

            // Inertial base-excitation coupling from parent tip acceleration gives
            // realistic whip transfer during sudden gusts while remaining zero in steady wind.
            let base_accel_local = inv_parent.rotate(parent_accel);
            let coupled_accel = force_vec * (1.0 / node.effective_mass) - base_accel_local * 0.30;

            let a_u = coupled_accel.dot(node.basis_u);
            let a_v = coupled_accel.dot(node.basis_v);
            node.osc_u.step(dt, a_u);
            node.osc_v.step(dt, a_v);

            // Convert modal tip deflection into segment curvature angle.
            // For a single segment (seg_len == subtree_len), Δθ = δ / L_sub;
            // for a chain of segments, each contributes its share seg_len / subtree_len
            // so total curvature integrates smoothly along the limb.
            let disp_local = node.basis_u * node.osc_u.x + node.basis_v * node.osc_v.x;
            let disp_mag = disp_local.length();
            let raw_angle = (disp_mag / node.subtree_len.max(1e-4))
                * (node.seg_len / node.subtree_len.max(1e-4));
            let bend_rad = if raw_angle > 1e-9 {
                MAX_SEGMENT_BEND_RAD * tanh(raw_angle / MAX_SEGMENT_BEND_RAD)
            } else {
                0.0
            };

            let local_rot = if bend_rad > 1e-12 && disp_mag > 1e-12 {
                let axis = node
                    .rest_dir
                    .cross(disp_local * (1.0 / disp_mag))
                    .normalize()
                    .unwrap_or(node.basis_u);
                Quat::from_axis_angle(axis, bend_rad)
            } else {
                Quat::IDENTITY
            };

            let world_rot = (parent_rot * local_rot).normalize();
            let new_end = parent_end + world_rot.rotate(node.rest_vec);

            // Track tip linear acceleration for child whip coupling on the next step.
            let tip_vel_local = node.basis_u * node.osc_u.v + node.basis_v * node.osc_v.v;
            let tip_vel_world = parent_rot.rotate(tip_vel_local);
            let raw_accel = (tip_vel_world - node.prev_tip_vel) * inv_dt;
            let acc_mag = raw_accel.length();
            node.tip_accel = if acc_mag > 40.0 {
                raw_accel * (40.0 / acc_mag)
            } else {
                raw_accel
            };
            node.prev_tip_vel = tip_vel_world;

            self.transforms[i] = BranchTransform {
                start: parent_end,
                end: new_end,
                rotation: world_rot,
                local_bend_rad: bend_rad,
            };
        }
    }

    /// Computes the deformed world position and orientation of `leaf` carried by
    /// its parent branch, plus subtle high-frequency leaf flutter proportional to
    /// local twig excitation.
    pub fn deformed_leaf_transform(&self, leaf: &Leaf, time_s: f64) -> (Vec3, Quat) {
        let Some(node) = self.nodes.get(leaf.branch_id) else {
            return (leaf.position, leaf.rotation);
        };
        let xf = self.transforms[leaf.branch_id];
        let rel = leaf.position - node.rest_start;
        let pos = xf.start + xf.rotation.rotate(rel);

        // High-frequency twig/leaf flutter scales with local twig motion so still
        // air has strictly zero flutter.
        let disp = sqrt(node.osc_u.x * node.osc_u.x + node.osc_v.x * node.osc_v.x);
        let vel = sqrt(node.osc_u.v * node.osc_u.v + node.osc_v.v * node.osc_v.v);
        let activity = (disp * 4.0 + vel * 0.45).min(1.0);
        let flutter = if activity > 1e-6 {
            let phase = time_s * (11.0 + 3.0 * (leaf.branch_id % 5) as f64)
                + leaf.position.x * 7.3
                + leaf.position.z * 5.1;
            let (s, _) = sin_cos(phase);
            let amp = 0.24 * activity;
            Quat::from_axis_angle(Vec3::Z, amp * s)
        } else {
            Quat::IDENTITY
        };
        let rot = (xf.rotation * leaf.rotation * flutter).normalize();
        (pos, rot)
    }

    /// Elapsed sway simulation time, seconds.
    pub fn elapsed_s(&self) -> f64 {
        self.elapsed_s
    }
}

/// Bottom-up subtree reach and carried drag-area totals per segment.
struct SubtreeTotals {
    seg_len: Vec<f64>,
    subtree_len: Vec<f64>,
    subtree_leaf_area: Vec<f64>,
    subtree_rod_area: Vec<f64>,
}

fn accumulate_subtrees(segments: &[BranchSegment], leaves: &[Leaf]) -> SubtreeTotals {
    let n = segments.len();
    let mut subtree_leaf_area = vec![0.0_f64; n];
    for leaf in leaves {
        if leaf.branch_id < n {
            subtree_leaf_area[leaf.branch_id] += 0.024 * leaf.scale * leaf.scale;
        }
    }
    let mut seg_len = vec![0.0_f64; n];
    let mut subtree_len = vec![0.0_f64; n];
    let mut subtree_rod_area = vec![0.0_f64; n];

    for (i, seg) in segments.iter().enumerate() {
        let l = seg.start.distance(seg.end).max(1e-4);
        let r = 0.5 * (seg.radius_start + seg.radius).max(1e-4);
        seg_len[i] = l;
        subtree_len[i] = l;
        subtree_rod_area[i] = 2.0 * r * l;
    }

    for i in (0..n).rev() {
        if let Some(p) = segments[i].parent {
            if p < n {
                let reach = seg_len[p] + subtree_len[i];
                if reach > subtree_len[p] {
                    subtree_len[p] = reach;
                }
                subtree_leaf_area[p] += subtree_leaf_area[i];
                subtree_rod_area[p] += subtree_rod_area[i];
            }
        }
    }

    SubtreeTotals {
        seg_len,
        subtree_len,
        subtree_leaf_area,
        subtree_rod_area,
    }
}

/// Deterministic orthonormal basis `(u, v)` in the plane perpendicular to unit `axis`.
fn orthonormal_basis(axis: Vec3) -> (Vec3, Vec3) {
    let helper = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = axis.cross(helper).normalize().unwrap_or(Vec3::X);
    let v = axis.cross(u).normalize().unwrap_or(Vec3::Z);
    (u, v)
}
