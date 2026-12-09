//! Canopy growth helpers: shadow-voxel evaluation, space colonisation
//! sub-steps, shade self-pruning, pipe-model branch building, and phyllotaxis
//! leaf placement.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::leaf_optics::{LeafOptics, SeasonState};
use crate::light::{NeighbourCanopy, ShadowGrid};
use crate::phyllotaxis::{arrange_shoot_leaves, golden_angle_rad};
use crate::pipe_model::compute_tree_radii;
use crate::species::Species;
use crate::types::{BranchSegment, GrowthNode, Leaf};

/// Maximum nodes kept in a single tree so 50-year stands stay responsive in WASM.
pub(crate) const MAX_NODES: usize = 340;

/// Target crown envelope dimensions for one growing season.
pub(crate) struct CrownTargets {
    pub(crate) target_h: f64,
    pub(crate) crown_base: f64,
    pub(crate) crown_r: f64,
}

/// Computes horizontal crowding factor in `[0, 1]` from neighbouring canopies.
pub(crate) fn crowding_factor(species: &Species, neighbours: &[NeighbourCanopy]) -> f64 {
    if neighbours.is_empty() {
        return 0.0;
    }
    let mut sum = 0.0;
    let scale_r = species.crown.mature_height_m * 0.55;
    for nb in neighbours {
        let d = float::sqrt(nb.position.x * nb.position.x + nb.position.z * nb.position.z);
        let reach = (nb.crown_radius_m + scale_r * 0.65).max(1.0);
        if d < reach * 1.4 {
            let prox = (1.0 - d / (reach * 1.4)).clamp(0.0, 1.0);
            sum += prox * nb.density.clamp(0.0, 2.0);
        }
    }
    (sum * 0.55).clamp(0.0, 1.0)
}

/// Computes target crown height, base, and radius for `age_years` and `crowd`.
pub(crate) fn crown_targets(species: &Species, age_years: u32, crowd: f64) -> CrownTargets {
    let age_f = f64::from(age_years);
    let growth_curve = 1.0 - float::exp(-0.068 * age_f);
    // Shade-avoidance etiolation: crowded trees invest height over width.
    let target_h = (0.65 + species.crown.mature_height_m * growth_curve) * (1.0 + 0.24 * crowd);
    let crown_base = target_h * (species.crown.base_fraction + 0.18 * crowd).min(0.68);
    let crown_h = (target_h - crown_base).max(0.45);
    let crown_r = (0.5 * crown_h * species.crown.spread_ratio * (1.0 - 0.36 * crowd)).max(0.35);
    CrownTargets {
        target_h,
        crown_base,
        crown_r,
    }
}

/// Builds and populates the 3D shadow-voxel grid for existing nodes and neighbours.
pub(crate) fn build_shadow_grid(
    nodes: &[GrowthNode],
    neighbours: &[NeighbourCanopy],
    targets: &CrownTargets,
    light_dir: Vec3,
) -> ShadowGrid {
    let grid_r = (targets.crown_r * 1.45 + 1.5).max(3.0);
    let grid_h = (targets.target_h + 2.0).max(4.0);
    let voxel_size = (grid_h / 12.0).clamp(0.45, 1.35);
    let nx = (float::floor((2.0 * grid_r) / voxel_size) as usize + 2).clamp(6, 16);
    let ny = (float::floor(grid_h / voxel_size) as usize + 2).clamp(6, 16);
    let nz = nx;
    let origin = Vec3::new(-grid_r, 0.0, -grid_r);
    let mut shadow = ShadowGrid::new(origin, voxel_size, nx, ny, nz);

    for node in nodes {
        if node.position.y > 0.25 {
            shadow.deposit_point(node.position, 0.32, light_dir);
        }
    }
    for nb in neighbours {
        shadow.deposit_neighbour(nb, light_dir);
    }
    shadow
}

/// Updates light exposure and shade-year counters on every skeleton node.
pub(crate) fn evaluate_node_exposure(
    nodes: &mut [GrowthNode],
    shadow: &ShadowGrid,
    species: &Species,
    target_h: f64,
) {
    for node in nodes {
        let exp = shadow.exposure_at(node.position);
        node.exposure = exp;
        if exp < species.shade_tolerance && node.position.y < target_h * 0.72 {
            node.shade_years = node.shade_years.saturating_add(1);
        } else {
            node.shade_years = 0;
        }
    }
}

/// Samples deterministic sunlit attraction points inside the crown envelope.
pub(crate) fn sample_attractors(
    rng: &mut Rng,
    species: &Species,
    targets: &CrownTargets,
    horiz_light: Vec3,
    shadow: &ShadowGrid,
    crowd: f64,
) -> Vec<Vec3> {
    let count = 64usize;
    let mut out = Vec::with_capacity(count);
    let crown_h = (targets.target_h - targets.crown_base).max(0.4);
    let exp_shape = species.crown.shape_exponent.max(0.2);
    // Phototropic crown shift toward horizontal sunlight direction.
    let sun_shift = horiz_light * (targets.crown_r * 0.45 * species.phototropism);

    let mut attempts = 0usize;
    while out.len() < count && attempts < count * 5 {
        attempts += 1;
        let u = rng.next_f64();
        let y = targets.crown_base + u * crown_h;
        let profile = if exp_shape > 1.25 {
            float::powf((1.0 - u).clamp(0.0, 1.0), 0.75) * 1.05
        } else {
            let s = (4.0 * u * (1.0 - u)).clamp(0.0, 1.0);
            float::powf(s, 0.5 * exp_shape)
        };
        let r_max = targets.crown_r * profile.max(0.08);
        let r = r_max * float::sqrt(rng.next_f64());
        let theta = rng.next_f64() * TAU;
        let (st, ct) = float::sin_cos(theta);
        let p = Vec3::new(
            r * ct + sun_shift.x * (0.35 + 0.65 * u),
            y,
            r * st + sun_shift.z * (0.35 + 0.65 * u),
        );
        let exp = shadow.exposure_at(p);
        let min_exp = species.shade_tolerance * (0.65 + 0.6 * crowd);
        if exp >= min_exp || (u > 0.72 && exp >= min_exp * 0.4) {
            out.push(p);
        }
    }
    out
}

/// Parameters for one Runions space-colonisation sub-step.
pub(crate) struct StepParams<'a> {
    pub(crate) species: &'a Species,
    pub(crate) age_years: u32,
    pub(crate) light_dir: Vec3,
    pub(crate) crowd: f64,
    pub(crate) seg_len: f64,
    pub(crate) infl_r2: f64,
    pub(crate) kill_r2: f64,
}

/// Runs one space-colonisation sub-step, spawning buds and retiring reached attractors.
pub(crate) fn colonisation_step(
    nodes: &mut Vec<GrowthNode>,
    active_attractors: &mut Vec<Vec3>,
    shadow: &mut ShadowGrid,
    params: &StepParams<'_>,
) {
    let node_count = nodes.len();
    let mut pull_sum = vec![Vec3::ZERO; node_count];
    let mut pull_count = vec![0u32; node_count];

    for &ap in active_attractors.iter() {
        let mut best_idx = None;
        let mut best_d2 = params.infl_r2;
        for (i, node) in nodes.iter().enumerate() {
            if i == 0 {
                continue;
            }
            let d2 = (ap - node.position).length_squared();
            if d2 < best_d2 && d2 > 1e-10 {
                best_d2 = d2;
                best_idx = Some(i);
            }
        }
        if let Some(idx) = best_idx {
            if let Some(dir) = (ap - nodes[idx].position).normalize() {
                pull_sum[idx] += dir;
                pull_count[idx] += 1;
            }
        }
    }

    let mut candidates: Vec<(usize, f64)> = Vec::new();
    for i in 1..node_count {
        if pull_count[i] == 0 {
            continue;
        }
        let exp = nodes[i].exposure;
        if exp < params.species.shade_tolerance * 0.55 && i + 1 < node_count {
            continue;
        }
        let score = f64::from(pull_count[i]) * (0.25 + exp);
        candidates.push((i, score));
    }
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let max_spawn = (MAX_NODES - nodes.len()).min(12);
    let mut spawned =
        spawn_candidate_buds(nodes, shadow, &pull_sum, &candidates, max_spawn, params);

    if spawned.is_empty() && nodes.len() < MAX_NODES {
        spawned.push(extend_apical_leader(nodes, shadow, params));
    }

    for s in &spawned {
        shadow.deposit_point(s.position, 0.25, params.light_dir);
    }
    nodes.extend(spawned);

    active_attractors.retain(|&ap| {
        !nodes
            .iter()
            .any(|n| (ap - n.position).length_squared() < params.kill_r2)
    });
}

fn spawn_candidate_buds(
    nodes: &[GrowthNode],
    shadow: &ShadowGrid,
    pull_sum: &[Vec3],
    candidates: &[(usize, f64)],
    max_spawn: usize,
    params: &StepParams<'_>,
) -> Vec<GrowthNode> {
    let sp = params.species;
    let ld = params.light_dir;
    let horiz_ld = Vec3::new(ld.x, 0.0, ld.z);
    let up_bias = sp.apical_dominance * (1.0 + 1.6 * params.crowd);
    let photo_vec = horiz_ld * (sp.phototropism * 1.15)
        + Vec3::new(0.0, ld.y, 0.0) * (sp.phototropism * (0.22 + 0.55 * params.crowd));

    let mut spawned: Vec<GrowthNode> = Vec::new();
    for &(parent_idx, _) in candidates.iter().take(max_spawn) {
        let parent = nodes[parent_idx];
        let Some(attr_dir) = pull_sum[parent_idx].normalize() else {
            continue;
        };
        let grad = shadow.light_gradient_at(parent.position);
        let raw_dir =
            attr_dir * 1.35 + photo_vec + Vec3::Y * up_bias + grad * 0.60 + parent.direction * 0.22;
        let Some(grow_dir) = raw_dir.normalize() else {
            continue;
        };
        let vigour = (0.55 + 0.45 * parent.exposure).clamp(0.45, 1.0);
        let new_pos = parent.position + grow_dir * (params.seg_len * vigour);
        if new_pos.y <= 0.05 {
            continue;
        }
        let min_sep = params.seg_len * 0.38;
        let min_sep2 = min_sep * min_sep;
        let too_close = nodes
            .iter()
            .chain(spawned.iter())
            .any(|n| (n.position - new_pos).length_squared() < min_sep2);
        if too_close {
            continue;
        }
        let order = if parent.direction.dot(grow_dir) > 0.86 {
            parent.order
        } else {
            parent.order.saturating_add(1)
        };
        spawned.push(GrowthNode {
            parent: Some(parent_idx),
            position: new_pos,
            direction: grow_dir,
            order,
            age_grown: params.age_years,
            exposure: shadow.exposure_at(new_pos),
            shade_years: 0,
        });
    }
    spawned
}

fn extend_apical_leader(
    nodes: &[GrowthNode],
    shadow: &ShadowGrid,
    params: &StepParams<'_>,
) -> GrowthNode {
    let top_idx = nodes
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.position.y.total_cmp(&b.1.position.y))
        .map_or(0, |(i, _)| i);
    let top = nodes[top_idx];
    let dir = (Vec3::Y * (1.0 + params.species.apical_dominance)
        + params.light_dir * params.species.phototropism)
        .normalize()
        .unwrap_or(Vec3::Y);
    let new_pos = top.position + dir * params.seg_len;
    GrowthNode {
        parent: Some(top_idx),
        position: new_pos,
        direction: dir,
        order: top.order,
        age_grown: params.age_years,
        exposure: shadow.exposure_at(new_pos),
        shade_years: 0,
    }
}

/// Removes lower branches that have remained deeply shaded with no sunlit descendants.
pub(crate) fn self_prune_shaded(nodes: &mut Vec<GrowthNode>, crowd: f64) {
    let n = nodes.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, node) in nodes.iter().enumerate() {
        if let Some(p) = node.parent {
            if p < n {
                children[p].push(i);
            }
        }
    }
    let mut keep = vec![false; n];
    let shade_limit = if crowd > 0.25 { 2 } else { 4 };
    for i in (0..n).rev() {
        let has_live_child = children[i].iter().any(|&c| keep[c]);
        let is_trunk = i <= 2 || nodes[i].order == 0;
        let sunlit = nodes[i].shade_years < shade_limit;
        keep[i] = is_trunk || has_live_child || sunlit;
    }
    if keep.iter().all(|&k| k) {
        return;
    }
    let mut remap = vec![None; n];
    let mut new_nodes = Vec::with_capacity(n);
    for (i, &k) in keep.iter().enumerate() {
        if k {
            let new_idx = new_nodes.len();
            remap[i] = Some(new_idx);
            let mut node = nodes[i];
            node.parent = node.parent.and_then(|p| remap[p]);
            new_nodes.push(node);
        }
    }
    if new_nodes.len() >= 2 {
        *nodes = new_nodes;
    }
}

/// Rebuilds pipe-model tapered [`BranchSegment`]s from skeleton `nodes`.
pub(crate) fn build_branches(nodes: &[GrowthNode], species: &Species) -> Vec<BranchSegment> {
    if nodes.len() < 2 {
        return Vec::new();
    }
    let seg_count = nodes.len() - 1;
    let mut seg_parents: Vec<Option<usize>> = Vec::with_capacity(seg_count);
    for node in nodes.iter().skip(1) {
        let p_node = node.parent.unwrap_or(0);
        seg_parents.push(if p_node == 0 { None } else { Some(p_node - 1) });
    }
    let radii = compute_tree_radii(&seg_parents, species.pipe_exponent, species.tip_radius_m);

    let mut child_counts = vec![0usize; seg_count];
    for &sp in &seg_parents {
        if let Some(p) = sp {
            if p < seg_count {
                child_counts[p] += 1;
            }
        }
    }

    let mut branches = Vec::with_capacity(seg_count);
    for (seg_idx, &seg_parent) in seg_parents.iter().enumerate() {
        let node = nodes[seg_idx + 1];
        let start = node
            .parent
            .and_then(|p| nodes.get(p))
            .map_or(Vec3::ZERO, |p| p.position);
        let r = radii[seg_idx];
        let r_start = match seg_parent {
            None => r * 1.12,
            Some(p) if child_counts[p] == 1 => radii[p],
            Some(p) => (r * 1.18).min(radii[p]),
        };
        branches.push(BranchSegment {
            id: seg_idx,
            parent: seg_parent,
            start,
            end: node.position,
            radius: r,
            radius_start: r_start,
            order: node.order,
            age_grown: node.age_grown,
            exposure: node.exposure,
        });
    }
    branches
}

/// Rebuilds golden-angle spiral [`Leaf`] placements tinted by `optics` and `season`.
pub(crate) fn build_leaves(
    branches: &[BranchSegment],
    species: &Species,
    season: &SeasonState,
    optics: &LeafOptics,
    max_height: f64,
    seed: u64,
) -> Vec<Leaf> {
    if season.leaf_fraction <= 0.01 || branches.is_empty() {
        return Vec::new();
    }
    let seg_count = branches.len();
    let mut child_counts = vec![0usize; seg_count];
    for b in branches {
        if let Some(p) = b.parent {
            if p < seg_count {
                child_counts[p] += 1;
            }
        }
    }
    let min_leaf_y = max_height.max(0.5) * (species.crown.base_fraction * 0.72);
    let leaf_size = species.leaf_size_m * season.leaf_scale_factor;
    let base_count = species.leaves_per_shoot;
    let golden = golden_angle_rad();

    let mut leaves = Vec::new();
    let mut leaf_serial = 0u64;
    for (i, b) in branches.iter().enumerate() {
        let is_tip = child_counts[i] == 0;
        let is_outer_twig = b.radius <= species.tip_radius_m * 1.85;
        if (!is_tip && !is_outer_twig) || (b.end.y < min_leaf_y && seg_count > 6) {
            continue;
        }
        let count = if is_tip {
            base_count
        } else {
            (base_count / 2).max(2)
        };
        let placements = arrange_shoot_leaves(
            b.start,
            b.end,
            b.radius,
            count,
            (i as f64) * golden,
            leaf_size,
            0.95,
        );
        for p in placements {
            leaf_serial += 1;
            let h = leaf_serial
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(seed);
            let frac = ((h >> 40) as f64) / ((1u64 << 24) as f64);
            if frac > season.leaf_fraction {
                continue;
            }
            let shade = (0.72 + 0.34 * b.exposure + 0.10 * (frac - 0.5)).clamp(0.55, 1.15) as f32;
            leaves.push(Leaf {
                position: p.position,
                rotation: p.rotation,
                scale: p.scale,
                color: optics.reflectance_rgb.map(|c| (c * shade).clamp(0.0, 1.0)),
                transmitted_color: optics
                    .transmittance_rgb
                    .map(|c| (c * shade).clamp(0.0, 1.0)),
                exposure: b.exposure,
                branch_id: b.id,
            });
        }
    }
    leaves
}
