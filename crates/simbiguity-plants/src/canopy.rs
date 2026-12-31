//! Canopy growth helpers: shadow-voxel evaluation, space colonisation
//! sub-steps, and shade self-pruning.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::light::{NeighbourCanopy, ShadowGrid};
use crate::species::Species;
use crate::types::GrowthNode;

/// Maximum nodes kept in a single tree so 50-year stands stay responsive in WASM.
pub(crate) const MAX_NODES: usize = 340;

/// Number of consecutive deeply shaded seasons before a lower branch self-prunes.
const SHADE_PRUNE_YEARS: u32 = 3;

/// Target crown envelope dimensions for one growing season (species + age only;
/// light competition and shade avoidance emerge exclusively from `ShadowGrid`).
pub(crate) struct CrownTargets {
    pub(crate) target_h: f64,
    pub(crate) crown_base: f64,
    pub(crate) crown_r: f64,
}

/// Computes species-intrinsic crown height, base, and radius for `age_years`.
pub(crate) fn crown_targets(species: &Species, age_years: u32) -> CrownTargets {
    let age_f = f64::from(age_years);
    let growth_curve = 1.0 - float::exp(-0.068 * age_f);
    let target_h = 0.65 + species.crown.mature_height_m * growth_curve;
    let crown_base = target_h * species.crown.base_fraction;
    let crown_h = (target_h - crown_base).max(0.45);
    let crown_r = (0.5 * crown_h * species.crown.spread_ratio).max(0.35);
    CrownTargets {
        target_h,
        crown_base,
        crown_r,
    }
}

/// Estimates the local shade-avoidance cue (phytochrome lateral-vs-zenith light
/// contrast) at `pos` purely from the [`ShadowGrid`].
///
/// Near `0.0` in open sky or on an unobstructed crown perimeter; increases
/// toward `1.0` when surrounding lateral voxels are deeply occluded while
/// overhead sky remains brighter.
pub(crate) fn shade_avoidance_cue(shadow: &ShadowGrid, pos: Vec3, probe: f64) -> f64 {
    let d = probe.max(0.5);
    let e_px = shadow.exposure_at(pos + Vec3::new(d, 0.0, 0.0));
    let e_nx = shadow.exposure_at(pos - Vec3::new(d, 0.0, 0.0));
    let e_pz = shadow.exposure_at(pos + Vec3::new(0.0, 0.0, d));
    let e_nz = shadow.exposure_at(pos - Vec3::new(0.0, 0.0, d));
    let lateral_mean = 0.25 * (e_px + e_nx + e_pz + e_nz);
    let lateral_max = e_px.max(e_nx).max(e_pz).max(e_nz);
    let overhead = shadow
        .exposure_at(pos + Vec3::new(0.0, d, 0.0))
        .max(shadow.exposure_at(pos + Vec3::new(0.0, 2.0 * d, 0.0)));
    // Require deep multi-sided lateral occlusion below open-crown self-shade
    // levels so unobstructed open-field trees do not trigger spurious etiolation.
    let lateral_enclosure = ((0.35 - lateral_mean) / 0.35).clamp(0.0, 1.0);
    let no_escape = ((0.85 - lateral_max) / 0.85).clamp(0.0, 1.0);
    let vertical_contrast = (overhead - lateral_mean).clamp(0.0, 1.0);
    (lateral_enclosure * (0.90 * no_escape + 0.70 * vertical_contrast)).clamp(0.0, 1.0)
}

/// Builds and populates the 3D shadow-voxel grid for existing nodes and neighbours.
pub(crate) fn build_shadow_grid(
    nodes: &[GrowthNode],
    neighbours: &[NeighbourCanopy],
    targets: &CrownTargets,
    light_dir: Vec3,
) -> ShadowGrid {
    let max_node_y = nodes.iter().map(|n| n.position.y).fold(0.0_f64, f64::max);
    let grid_r = (targets.crown_r * 1.45 + 1.5).max(3.0);
    let grid_h = (targets.target_h + 2.0).max(max_node_y + 2.0).max(4.0);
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

/// Samples deterministic sunlit attraction points inside the crown envelope,
/// filtering purely by shadow-voxel exposure against `species.shade_tolerance`
/// and extending vertical reach proportionally to the [`ShadowGrid`]
/// shade-avoidance cue.
pub(crate) fn sample_attractors(
    rng: &mut Rng,
    species: &Species,
    targets: &CrownTargets,
    horiz_light: Vec3,
    shadow: &ShadowGrid,
) -> Vec<Vec3> {
    let count = 64usize;
    let mut out = Vec::with_capacity(count);
    let mid_y = targets.crown_base + 0.5 * (targets.target_h - targets.crown_base);
    let probe = species.influence_radius_m.clamp(1.2, 3.0);
    let canopy_cue = shade_avoidance_cue(shadow, Vec3::new(0.0, mid_y, 0.0), probe);
    let envelope_top = targets.target_h * (1.0 + 0.30 * canopy_cue);
    let eff_crown_base =
        (targets.crown_base + targets.target_h * 0.14 * canopy_cue).min(envelope_top - 0.45);
    let eff_crown_r = (targets.crown_r * (1.0 - 0.38 * canopy_cue)).max(0.35);
    let crown_h = (envelope_top - eff_crown_base).max(0.4);
    let exp_shape = species.crown.shape_exponent.max(0.2);
    // Phototropic crown shift toward horizontal sunlight direction.
    let sun_shift = horiz_light * (eff_crown_r * 0.45 * species.phototropism);

    let mut attempts = 0usize;
    while out.len() < count && attempts < count * 5 {
        attempts += 1;
        let u = rng.next_f64();
        let y = eff_crown_base + u * crown_h;
        let profile = if exp_shape > 1.25 {
            float::powf((1.0 - u).clamp(0.0, 1.0), 0.75) * 1.05
        } else {
            let s = (4.0 * u * (1.0 - u)).clamp(0.0, 1.0);
            float::powf(s, 0.5 * exp_shape)
        };
        let r_max = eff_crown_r * profile.max(0.08);
        let r = r_max * float::sqrt(rng.next_f64());
        let theta = rng.next_f64() * TAU;
        let (st, ct) = float::sin_cos(theta);
        let p = Vec3::new(
            r * ct + sun_shift.x * (0.35 + 0.65 * u),
            y,
            r * st + sun_shift.z * (0.35 + 0.65 * u),
        );
        let exp = shadow.exposure_at(p);
        let min_exp = species.shade_tolerance * (0.65 + 0.85 * canopy_cue);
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
    pub(crate) seg_len: f64,
    pub(crate) infl_r2: f64,
    pub(crate) kill_r2: f64,
    pub(crate) probe_dist: f64,
}

/// Assigns each active attractor to its nearest skeleton node within `infl_r2`
/// and returns summed unit pull vectors and counts per node.
fn accumulate_attractor_pulls(
    nodes: &[GrowthNode],
    active_attractors: &[Vec3],
    infl_r2: f64,
) -> (Vec<Vec3>, Vec<u32>) {
    let node_count = nodes.len();
    let mut pull_sum = vec![Vec3::ZERO; node_count];
    let mut pull_count = vec![0u32; node_count];

    for &ap in active_attractors {
        let mut best_idx = None;
        let mut best_d2 = infl_r2;
        for (i, node) in nodes.iter().enumerate().skip(1) {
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
    (pull_sum, pull_count)
}

/// Runs one space-colonisation sub-step, spawning buds and retiring reached attractors.
pub(crate) fn colonisation_step(
    nodes: &mut Vec<GrowthNode>,
    active_attractors: &mut Vec<Vec3>,
    shadow: &mut ShadowGrid,
    params: &StepParams<'_>,
) {
    let node_count = nodes.len();
    let (pull_sum, pull_count) =
        accumulate_attractor_pulls(nodes, active_attractors, params.infl_r2);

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

/// Computes a single bud's growth direction and next position from attractor
/// pull, phototropism, light gradient, and the `ShadowGrid` shade-avoidance cue.
/// Returns `None` if the shoot would drop below ground or extend laterally into
/// deep shade.
fn compute_bud_step(
    parent: GrowthNode,
    attr_dir: Vec3,
    shadow: &ShadowGrid,
    params: &StepParams<'_>,
) -> Option<(Vec3, Vec3, f64)> {
    let sp = params.species;
    let ld = params.light_dir;
    let horiz_ld = Vec3::new(ld.x, 0.0, ld.z);
    let grad = shadow.light_gradient_at(parent.position);
    let cue = shade_avoidance_cue(shadow, parent.position, params.probe_dist);
    // Shade-avoidance syndrome suppresses lateral spreading and reinforces
    // upward apical elongation toward overhead sky.
    let horiz_scale = (1.0 - 0.80 * cue).clamp(0.15, 1.0);
    let eff_attr = Vec3::new(
        attr_dir.x * horiz_scale,
        attr_dir.y,
        attr_dir.z * horiz_scale,
    );
    let up_bias = sp.apical_dominance + 2.25 * cue;
    let photo_vec = horiz_ld * (sp.phototropism * 1.15 * horiz_scale)
        + Vec3::new(0.0, ld.y, 0.0) * (sp.phototropism * (0.22 + 0.55 * cue));
    let raw_dir =
        eff_attr * 1.35 + photo_vec + Vec3::Y * up_bias + grad * 1.05 + parent.direction * 0.22;
    let grow_dir = raw_dir.normalize()?;
    // Under lateral shade, plants reallocate vigour toward upward elongation
    // rather than stalling apical growth; open-sky buds scale with exposure.
    let vigour = (0.55 + 0.45 * parent.exposure.max(cue)).clamp(0.45, 1.0);
    let etiolation = 1.0 + 0.55 * cue * grow_dir.y.max(0.0);
    let new_pos = parent.position + grow_dir * (params.seg_len * vigour * etiolation);
    if new_pos.y <= 0.05 {
        return None;
    }
    let new_exp = shadow.exposure_at(new_pos);
    // Abort non-vertical buds that would push into deep lateral shade instead
    // of climbing toward overhead light.
    if cue > 0.02 && new_exp < sp.shade_tolerance * 0.95 && grow_dir.y < 0.88 {
        return None;
    }
    Some((grow_dir, new_pos, new_exp))
}

fn spawn_candidate_buds(
    nodes: &[GrowthNode],
    shadow: &ShadowGrid,
    pull_sum: &[Vec3],
    candidates: &[(usize, f64)],
    max_spawn: usize,
    params: &StepParams<'_>,
) -> Vec<GrowthNode> {
    let min_sep = params.seg_len * 0.38;
    let min_sep2 = min_sep * min_sep;

    let mut spawned: Vec<GrowthNode> = Vec::new();
    for &(parent_idx, _) in candidates.iter().take(max_spawn) {
        let parent = nodes[parent_idx];
        let Some(attr_dir) = pull_sum[parent_idx].normalize() else {
            continue;
        };
        let Some((grow_dir, new_pos, new_exp)) = compute_bud_step(parent, attr_dir, shadow, params)
        else {
            continue;
        };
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
            exposure: new_exp,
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
    let cue = shade_avoidance_cue(shadow, top.position, params.probe_dist);
    let grad = shadow.light_gradient_at(top.position);
    let dir = (Vec3::Y * (1.0 + params.species.apical_dominance + 1.35 * cue)
        + params.light_dir * params.species.phototropism
        + grad * 0.80)
        .normalize()
        .unwrap_or(Vec3::Y);
    let new_pos = top.position + dir * (params.seg_len * (1.0 + 0.50 * cue));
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
pub(crate) fn self_prune_shaded(nodes: &mut Vec<GrowthNode>) {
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
    for i in (0..n).rev() {
        let has_live_child = children[i].iter().any(|&c| keep[c]);
        let is_trunk = i <= 2 || nodes[i].order == 0;
        let sunlit = nodes[i].shade_years < SHADE_PRUNE_YEARS;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `shade_avoidance_cue` stays near zero in open sky, reacts
    /// strongly to a surrounding ring of shading neighbours, ignores
    /// zero-density neighbours, and clamps small probe distances safely.
    #[test]
    fn shade_avoidance_cue_responds_to_lateral_shade() {
        let open = ShadowGrid::new(Vec3::new(-8.0, 0.0, -8.0), 1.0, 16, 16, 16);
        let pos = Vec3::new(0.0, 5.0, 0.0);
        assert_eq!(shade_avoidance_cue(&open, pos, 2.5), 0.0);
        assert_eq!(shade_avoidance_cue(&open, pos, 0.0), 0.0);

        let mut transparent = open.clone();
        let mut ghost = NeighbourCanopy::new(Vec3::new(3.5, 0.0, 0.0), 12.0, 4.0);
        ghost.density = 0.0;
        transparent.deposit_neighbour(&ghost, Vec3::Y);
        assert_eq!(shade_avoidance_cue(&transparent, pos, 2.5), 0.0);

        let mut surrounded = open.clone();
        for (x, z) in [(3.5, 0.3), (-3.5, -0.4), (0.3, 3.5), (-0.3, -3.5)] {
            surrounded.deposit_neighbour(
                &NeighbourCanopy::new(Vec3::new(x, 0.0, z), 12.0, 4.0),
                Vec3::Y,
            );
        }
        let crowded_cue = shade_avoidance_cue(&surrounded, pos, 2.5);
        assert!(
            crowded_cue > 0.35,
            "surrounded shade_avoidance_cue {crowded_cue} should exceed 0.35"
        );
        assert!(crowded_cue <= 1.0);

        let mut one_sided = open;
        one_sided.deposit_neighbour(
            &NeighbourCanopy::new(Vec3::new(3.5, 0.0, 0.0), 12.0, 4.0),
            Vec3::Y,
        );
        let one_side_cue = shade_avoidance_cue(&one_sided, pos, 2.5);
        assert!(
            one_side_cue < crowded_cue,
            "one-sided cue {one_side_cue} must be smaller than surrounded cue {crowded_cue}"
        );
    }

    /// Verifies `accumulate_attractor_pulls` skips the root node, ignores out-of-range
    /// attractors, and averages direction vectors on the closest eligible node.
    #[test]
    fn accumulate_attractor_pulls_assigns_nearest_non_root_node() {
        let nodes = vec![
            GrowthNode {
                parent: None,
                position: Vec3::ZERO,
                direction: Vec3::Y,
                order: 0,
                age_grown: 0,
                exposure: 1.0,
                shade_years: 0,
            },
            GrowthNode {
                parent: Some(0),
                position: Vec3::new(0.0, 1.0, 0.0),
                direction: Vec3::Y,
                order: 0,
                age_grown: 0,
                exposure: 1.0,
                shade_years: 0,
            },
        ];
        let attractors = [
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(20.0, 20.0, 0.0),
        ];
        let (pulls, counts) = accumulate_attractor_pulls(&nodes, &attractors, 4.0);
        assert_eq!(counts, vec![0, 2]);
        assert!((pulls[1].x - 1.0).abs() <= 1e-12);
        assert!((pulls[1].y - 1.0).abs() <= 1e-12);
    }
}
