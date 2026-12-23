//! Lighting fixtures, switches, tabletop clutter and framed artwork placement
//! for the flagship period room.

use std::vec::Vec;

use simbiguity_geometry::{Absorber, Transform};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_props::dimensions::{CHEST_HEIGHT, SOCKET_HEIGHT, SWITCH_HEIGHT, TABLE_HEIGHT};
use simbiguity_props::{clutter, fixtures, Prop};
use simbiguity_render::{Luminaire, Material, MaterialCache, Mesh, NodeId, Scene};

use super::acoustic::accumulate_prop_absorbers;
use super::layout::{resolve_prop_material, Placer};
use super::{FlagshipPreset, ROOM_SIZE};

/// Camera exposure of the flagship Evening Lamplight preset (`apply_lamplight`).
const LAMPLIGHT_EV100: f64 = 3.8;

/// Scene node references whose material or visibility toggles when switching
/// between day/moonlight and evening lamplight presets in-place.
#[derive(Debug, Clone, Default)]
pub(super) struct PresetFixtures {
    /// `(node, unlit_material, lit_material)` for the pendant and desk-lamp parts.
    pub(super) lit_overrides: Vec<(NodeId, Material, Material)>,
    /// Scene node of the pendant's linen shade (whose emission changes in GI probes).
    pub(super) pendant_shade_node: Option<NodeId>,
    /// `(unlit_emissive, lit_emissive)` resolved from the pendant linen shade material.
    pub(super) pendant_shade_emissive: (f32, f32),
    /// Scene node of the candlestick's glowing flame teardrop (visible only when lit).
    pub(super) flame_node: Option<NodeId>,
    /// `(node, rest_transform)` for the movable walnut writing box (carried
    /// across the room in baked-volume demos; never baked into the static atlas).
    pub(super) writing_box_nodes: Vec<(NodeId, Mat4)>,
}

impl PresetFixtures {
    /// Applies lamp shade/bulb material swaps and candlestick flame visibility
    /// in-place on `scene` for `lit` (`true` in Evening Lamplight, `false` otherwise).
    pub(super) fn apply_lit_state(&self, scene: &mut Scene, lit: bool) {
        for &(node_id, unlit_mat, lit_mat) in &self.lit_overrides {
            if let Some(node) = scene.nodes.get_mut(node_id.0) {
                node.material = if lit { lit_mat } else { unlit_mat };
            }
        }
        if let Some(flame_id) = self.flame_node {
            if let Some(node) = scene.nodes.get_mut(flame_id.0) {
                node.visible = lit;
            }
        }
    }

    /// Copies wear targets (`wear_bare`, `wear_tint`, `wear_family`) baked onto
    /// `scene` into matching PBR `unlit_mat` / `lit_mat` override templates so
    /// in-place preset switches match a freshly built room bit-for-bit.
    pub(super) fn sync_wear_targets(&mut self, scene: &Scene) {
        for (node_id, unlit_mat, lit_mat) in &mut self.lit_overrides {
            let Some(node) = scene.nodes.get(node_id.0) else {
                continue;
            };
            for tmpl in [unlit_mat, lit_mat] {
                if tmpl.shading == simbiguity_render::Shading::Pbr
                    && tmpl.emissive <= 0.0
                    && !tmpl.is_blended()
                    && !tmpl.is_transmissive()
                {
                    tmpl.wear_bare = node.material.wear_bare;
                    tmpl.wear_tint = node.material.wear_tint;
                    tmpl.wear_family = node.material.wear_family;
                }
            }
        }
    }
}

/// Uploads a prop whose material varies between `unlit` and `lit` presets once,
/// recording any part whose material differs so `apply_preset` can toggle it
/// in-place without rebuilding meshes or textures.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn place_lit_pair(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    unlit_prop: &Prop,
    lit_prop: &Prop,
    tf: &Transform,
    lit: bool,
    shade_override: Option<([f32; 3], f32)>,
    bulb_override: Option<([f32; 3], f32)>,
    overrides: &mut Vec<(NodeId, Material, Material)>,
) -> Option<(NodeId, f32, f32)> {
    let placed_unlit = unlit_prop.transformed(tf);
    let placed_lit = lit_prop.transformed(tf);
    let mut second = None;
    for (part_idx, (unlit_part, lit_part)) in placed_unlit
        .parts
        .iter()
        .zip(placed_lit.parts.iter())
        .enumerate()
    {
        if unlit_part.mesh.triangle_count() == 0 {
            continue;
        }
        let mesh_id = scene.add_mesh(Mesh::from_trimesh(&unlit_part.mesh));
        let resolve = |cache: &mut MaterialCache,
                       scene: &mut Scene,
                       part: &simbiguity_props::PropPart,
                       tint: [f32; 3],
                       em: f32| {
            resolve_prop_material(
                cache,
                scene,
                part.material,
                part.finish,
                tint,
                part.seed,
                em,
                false,
                false,
            )
        };
        let unlit_mat = resolve(
            cache,
            scene,
            unlit_part,
            unlit_part.tint,
            unlit_part.emissive,
        );
        let (lit_tint, lit_emissive, replaced) = match (part_idx, shade_override, bulb_override) {
            (1, Some((t, e)), _) if lit_part.emissive > 0.0 => (t, e, true),
            (2, _, Some((t, e))) if lit_part.emissive > 0.0 => (t, e, true),
            _ => (lit_part.tint, lit_part.emissive, false),
        };
        let lit_mat = if replaced && lit_emissive > 0.0 {
            Material::unlit(lit_tint).with_emissive(lit_emissive)
        } else {
            resolve(cache, scene, lit_part, lit_tint, lit_emissive)
        };
        let active_mat = if lit { lit_mat } else { unlit_mat };
        let node_id = scene.add_node(mesh_id, Mat4::IDENTITY, active_mat);
        if unlit_mat != lit_mat {
            overrides.push((node_id, unlit_mat, lit_mat));
        }
        if part_idx == 1 {
            second = Some((node_id, unlit_mat.emissive, lit_mat.emissive));
        }
    }
    second
}

/// Places radiator, pendant, desk lamp, switch, socket, tabletop clutter and paintings.
#[inline(never)]
pub(super) fn place_fixtures_and_clutter(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    absorbers: &mut Vec<Absorber>,
    preset: FlagshipPreset,
    seed: u64,
) -> (usize, PresetFixtures) {
    let mut prop_count = 0usize;
    let mut preset_fixtures = PresetFixtures::default();
    let (hx, hy, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.y, ROOM_SIZE.z * 0.5);

    if let Ok(rad) = fixtures::radiator(10, 0.66, seed + 47) {
        let mut p = Placer {
            scene,
            cache,
            colliders,
            count: 0,
            absorbers: Some(absorbers),
        };
        p.add(
            &rad,
            [hx - 0.11, 0.0, -0.15],
            -core::f64::consts::FRAC_PI_2,
            2,
        );
        prop_count += p.count;
    }

    let lit = preset.lamps_on();
    if let (Ok(pend_off), Ok(pend_on)) = (
        fixtures::pendant(0.58, false, seed + 53),
        fixtures::pendant(0.58, true, seed + 53),
    ) {
        accumulate_prop_absorbers(absorbers, &pend_off);
        let tf = Transform::from_position(Vec3::new(0.0, hy, -0.10));
        let pend_lum = Luminaire::tapered_linen_pendant();
        if let Some((node_id, unlit_em, lit_em)) = place_lit_pair(
            scene,
            cache,
            &pend_off,
            &pend_on,
            &tf,
            lit,
            Some(pend_lum.shade_emissive_pair(LAMPLIGHT_EV100)),
            Some(pend_lum.bulb_emissive_pair(0.038, LAMPLIGHT_EV100)),
            &mut preset_fixtures.lit_overrides,
        ) {
            preset_fixtures.pendant_shade_node = Some(node_id);
            preset_fixtures.pendant_shade_emissive = (unlit_em, lit_em);
        }
        prop_count += 1;
    }
    let lamp_off = fixtures::desk_lamp_with(
        fixtures::DeskLampSpec {
            shade: fixtures::DeskLampShade::GreenCasedGlass,
            lit: false,
        },
        seed + 59,
    );
    let lamp_on = fixtures::desk_lamp_with(
        fixtures::DeskLampSpec {
            shade: fixtures::DeskLampShade::GreenCasedGlass,
            lit: true,
        },
        seed + 59,
    );
    let bankers_lum = Luminaire::bankers_lamp();
    let _ = place_lit_pair(
        scene,
        cache,
        &lamp_off,
        &lamp_on,
        &Transform::from_position(Vec3::new(1.38, TABLE_HEIGHT, -0.58)),
        lit,
        Some(bankers_lum.shade_emissive_pair(LAMPLIGHT_EV100)),
        Some(bankers_lum.bulb_emissive_pair(0.028, LAMPLIGHT_EV100)),
        &mut preset_fixtures.lit_overrides,
    );
    prop_count += 1;

    prop_count += place_desk_and_wall_clutter(
        scene,
        cache,
        colliders,
        absorbers,
        &mut preset_fixtures,
        hx,
        hz,
        lit,
        seed,
    );
    (prop_count, preset_fixtures)
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn place_desk_and_wall_clutter(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    absorbers: &mut Vec<Absorber>,
    preset_fixtures: &mut PresetFixtures,
    hx: f64,
    hz: f64,
    lit: bool,
    seed: u64,
) -> usize {
    let mut p = Placer {
        scene,
        cache,
        colliders,
        count: 0,
        absorbers: Some(absorbers),
    };
    p.add(
        &fixtures::light_switch(seed + 61),
        [-0.74, SWITCH_HEIGHT, -hz],
        0.0,
        0,
    );
    p.add(
        &fixtures::power_socket(seed + 67),
        [1.48, SOCKET_HEIGHT, -hz],
        0.0,
        0,
    );
    p.add(&clutter::cup(seed + 71), [1.08, TABLE_HEIGHT, 0.16], 0.0, 0);
    p.add(
        &clutter::bottle(seed + 73),
        [1.42, TABLE_HEIGHT, 0.28],
        0.0,
        0,
    );
    p.add(
        &clutter::tumbler(seed + 75, 0.78),
        [1.22, TABLE_HEIGHT, 0.40],
        0.0,
        0,
    );
    p.add_res(
        clutter::book_stack(3, seed + 79),
        [1.04, TABLE_HEIGHT, -0.44],
        0.0,
        0,
    );
    p.add_res(
        clutter::picture_frame(0.76, 0.54, seed + 83),
        [0.42, 1.66, -hz],
        0.0,
        0,
    );
    p.add_res(
        clutter::picture_frame(0.56, 0.70, seed + 89),
        [-hx, 1.64, 0.88],
        core::f64::consts::FRAC_PI_2,
        0,
    );
    let before = p.scene.nodes.len();
    p.add_res(
        clutter::candlestick(seed + 104).map(|cs| cs.to_prop_lit()),
        [1.64, CHEST_HEIGHT, -hz + 0.26],
        0.0,
        0,
    );
    if p.scene.nodes.len() > before {
        let flame_idx = p.scene.nodes.len() - 1;
        p.scene.nodes[flame_idx].visible = lit;
        preset_fixtures.flame_node = Some(NodeId(flame_idx));
    }
    let before = p.scene.nodes.len();
    p.add_res(
        clutter::writing_box(seed + 105).map(|wb| wb.to_prop()),
        [1.24, TABLE_HEIGHT, -0.10],
        -core::f64::consts::FRAC_PI_2,
        0,
    );
    for idx in before..p.scene.nodes.len() {
        p.scene.nodes[idx].baked_lightmap = false;
        preset_fixtures
            .writing_box_nodes
            .push((NodeId(idx), p.scene.nodes[idx].transform));
    }
    p.add_res(
        clutter::pocket_watch(seed + 106).map(|pw| pw.to_prop()),
        [1.98, CHEST_HEIGHT, -hz + 0.30],
        0.0,
        0,
    );
    p.count
}
