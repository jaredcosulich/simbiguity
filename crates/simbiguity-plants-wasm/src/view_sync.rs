//! Dynamic scene synchronization and sway readout helpers extracted from
//! [`crate::view::GardenView`].

use simbiguity_math::{Mat4, Vec3};
use simbiguity_plants::{BranchModes, Plant};
use simbiguity_render::{MeshId, Scene};

use crate::hud::SwayReadouts;
use crate::meshes::WoodRig;
use crate::presets::SceneKind;
use crate::scene_build::{collect_leaf_instances, ground_material, leaf_material};
use crate::wind::{SaplingState, WindSubsystem};

/// Deforms dynamic wood meshes, updates instanced leaf transforms (including
/// drought wilting droop/tint), and uploads fresh grass bend texels into `scene`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_deformed_geometry(
    scene: &mut Scene,
    focal_wood_mesh: MeshId,
    focal_rig: &WoodRig,
    focal_sway: &BranchModes,
    focal_offset: Vec3,
    plant: &Plant,
    sapling: Option<&SaplingState>,
    competitors: &[(Vec3, Plant)],
    wind: &mut WindSubsystem,
    wilting_fraction: f64,
) {
    if let Some(mesh) = scene.meshes.get_mut(focal_wood_mesh.0 as usize) {
        focal_rig.deform_into(focal_sway.transforms(), &mut mesh.vertices);
    }
    if let Some(sap) = sapling {
        if let Some(mesh) = scene.meshes.get_mut(sap.wood_mesh.0 as usize) {
            sap.rig
                .deform_into(sap.sway.transforms(), &mut mesh.vertices);
        }
    }
    let leaf_transforms = collect_leaf_instances(
        plant,
        focal_sway,
        focal_offset,
        sapling,
        competitors,
        wind.wind_time_s,
        wilting_fraction,
    );
    if let Some(set) = scene.instance_sets.first_mut() {
        set.transforms = leaf_transforms;
    }
    wind.pack_bend_texels();
    if let Some(grass) = scene.grass.as_mut() {
        grass.bend_texels.clear();
        grass.bend_texels.extend_from_slice(&wind.grass_bend_texels);
    }
}

/// Updates seasonal materials, sun marker transform, leaf instances, and grass
/// instances on an existing `scene` without rebuilding static wood meshes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_scene_materials_and_instances(
    scene: &mut Scene,
    kind: SceneKind,
    day_of_year: f64,
    sun_dir: Vec3,
    focal_offset: Vec3,
    plant: &Plant,
    focal_sway: &BranchModes,
    sapling: Option<&SaplingState>,
    competitors: &[(Vec3, Plant)],
    wind: &WindSubsystem,
    wilting_fraction: f64,
) {
    let ground_mat = ground_material(day_of_year);
    let leaf_mat = leaf_material(plant);
    let leaf_transforms = collect_leaf_instances(
        plant,
        focal_sway,
        focal_offset,
        sapling,
        competitors,
        wind.wind_time_s,
        wilting_fraction,
    );
    let grass_transforms = wind.collect_grass_instances(kind);
    let sun_pos = Mat4::translation(sun_dir * 34.0);
    if let Some(ground) = scene.nodes.first_mut() {
        ground.material = ground_mat;
    }
    if let Some(sun_node) = scene.nodes.get_mut(2) {
        sun_node.transform = sun_pos;
    }
    if let Some(set) = scene.instance_sets.first_mut() {
        set.material = leaf_mat;
        set.transforms = leaf_transforms;
    }
    if let Some(grass) = scene.grass.as_mut() {
        grass.transforms = grass_transforms;
    }
}

/// Assembles [`SwayReadouts`] from the current wind, focal sway, and optional sapling state.
pub(crate) fn build_sway_readouts(
    wind: &WindSubsystem,
    focal_sway: &BranchModes,
    sapling: Option<&SaplingState>,
) -> SwayReadouts {
    SwayReadouts {
        wind_speed_m_s: wind.wind_speed_m_s,
        gust_speed_m_s: wind.gust_speed_m_s,
        trunk_freq_hz: focal_sway.trunk_frequency_hz(),
        twig_freq_hz: focal_sway.twig_frequency_hz(),
        max_bend_deg: if sapling.is_some() {
            focal_sway.trunk_bend_deg()
        } else {
            focal_sway.max_bend_deg()
        },
        sapling_bend_deg: sapling.map(|s| s.sway.trunk_bend_deg()),
        grass_mean_bend: wind.grass_field.mean_bend(),
        grass_wave_speed_m_s: wind.wind_field.wave_speed(),
    }
}
