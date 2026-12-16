//! Scene assembly and per-frame visual synchronization for the 3D nocturnal
//! arctic fjord & HDR spectral aurora curtain presets.

use std::vec::Vec;

use simbiguity_aurora::AuroraCurtainSim;
use simbiguity_core::Simulation;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Instances, Maps, Material, MeshId, NodeId, Scene, Texture, TextureId};

use crate::curtain_mesh::{
    bake_curtain_texture, build_curtain_mesh, CurtainPlacement, CURTAIN_TEX_H, CURTAIN_TEX_W,
};
use crate::dipole_mesh::build_uv_sphere;
use crate::fjord::{
    bake_fjord_terrain_texture, build_fjord_terrain_mesh, build_starfield_positions,
};
use crate::presets::{apply_fjord_lighting, preset_curtain_placements, PresetKind};
use crate::spectral::SpectralPrimaries;
use crate::water::{
    bake_water_normal_map, bake_water_reflection_texture, build_fjord_water_mesh, WATER_TEX_SIZE,
};

/// Dynamic scene handles owned by a fjord preset.
#[derive(Default)]
pub(crate) struct FjordHandles {
    pub curtain_meshes: Vec<(MeshId, CurtainPlacement)>,
    pub curtain_nodes: Vec<NodeId>,
    pub curtain_tex: Option<TextureId>,
    pub water_tex: Option<TextureId>,
}

/// Populates `scene` with snowy fjord terrain, icy reflective water, nocturnal
/// starfield, and translucent HDR spectral aurora curtains.
pub(crate) fn build_fjord_scene(
    scene: &mut Scene,
    kind: PresetKind,
    sim: &AuroraCurtainSim,
) -> FjordHandles {
    // 1. Snow-capped nocturnal arctic fjord mountains.
    let terrain_tex = scene.add_texture(bake_fjord_terrain_texture());
    let terrain_mesh = scene.add_mesh(build_fjord_terrain_mesh());
    let mut terrain_mat = Material::textured(
        Maps {
            albedo: Some(terrain_tex),
            ..Maps::NONE
        },
        0.84,
        0.0,
    );
    terrain_mat.snow = [0.55, 0.85, 0.03, 0.0];
    scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

    // 2. Calm icy fjord water with ripple normal map + live Fresnel aurora reflection.
    let water_tex = scene.add_texture(Texture {
        width: WATER_TEX_SIZE,
        height: WATER_TEX_SIZE,
        pixels: std::vec![12u8; (WATER_TEX_SIZE * WATER_TEX_SIZE * 4) as usize],
        srgb: true,
    });
    let water_norm = scene.add_texture(bake_water_normal_map());
    let water_mesh = scene.add_mesh(build_fjord_water_mesh());
    let mut water_maps = Maps {
        albedo: Some(water_tex),
        normal: Some(water_norm),
        ..Maps::NONE
    };
    water_maps.uv_scale = [1.0, 1.0];
    water_maps.normal_strength = 0.32;
    let mut water_mat = Material::textured(water_maps, 0.045, 0.0);
    water_mat.clearcoat = 0.95;
    water_mat.clearcoat_roughness = 0.025;
    water_mat.emissive = 2.85;
    scene.add_node(water_mesh, Mat4::IDENTITY, water_mat);

    // 3. Starry arctic night sky dome (additive instanced stars).
    add_fjord_starfield(scene);

    // 4. Layered translucent HDR spectral aurora curtains overhead.
    let curtain_tex = scene.add_texture(Texture {
        width: CURTAIN_TEX_W,
        height: CURTAIN_TEX_H,
        pixels: std::vec![0u8; (CURTAIN_TEX_W * CURTAIN_TEX_H * 4) as usize],
        srgb: true,
    });

    let mut curtain_meshes = Vec::new();
    let mut curtain_nodes = Vec::new();
    for (idx, placement) in preset_curtain_placements(kind).into_iter().enumerate() {
        let mesh = scene.add_mesh(build_curtain_mesh(sim, placement));
        scene.dynamic_meshes.push(mesh);
        let mut mat = Material::textured(
            Maps {
                albedo: Some(curtain_tex),
                ..Maps::NONE
            },
            0.95,
            0.0,
        );
        mat.alpha = if idx == 0 { 0.24 } else { 0.18 };
        mat.emissive = if idx == 0 { 26.0 } else { 19.0 };
        let node = scene.add_node(mesh, Mat4::IDENTITY, mat);
        curtain_meshes.push((mesh, placement));
        curtain_nodes.push(node);
    }

    FjordHandles {
        curtain_meshes,
        curtain_nodes,
        curtain_tex: Some(curtain_tex),
        water_tex: Some(water_tex),
    }
}

fn add_fjord_starfield(scene: &mut Scene) {
    let star_mesh = scene.add_mesh(build_uv_sphere(1.0, 6, 4));
    let mut star_mat = Material::glow([0.85, 0.92, 1.0], 2.8);
    star_mat.emissive = 2.8;
    scene.instances.push(Instances {
        mesh: star_mesh,
        material: star_mat,
        scale: 0.32,
        offsets: build_starfield_positions(0x57A8_F1E1, 360, 195.0),
    });
    let mut bright_mat = Material::glow([1.0, 0.96, 0.88], 5.5);
    bright_mat.emissive = 5.5;
    scene.instances.push(Instances {
        mesh: star_mesh,
        material: bright_mat,
        scale: 0.48,
        offsets: build_starfield_positions(0x57A8_B817, 65, 190.0),
    });
}

/// Re-bakes curtain meshes, spectral emission texture, water reflection, and
/// nocturnal fjord lighting from the live simulation state.
pub(crate) fn refresh_fjord_visuals(
    scene: &mut Scene,
    handles: &FjordHandles,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
) {
    let mut aurora_tint = [0.22_f32, 0.96, 0.34];
    if let Some(tex_id) = handles.curtain_tex {
        if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
            aurora_tint = bake_curtain_texture(tex, sim, primaries);
        }
    }
    for &(mesh_id, placement) in &handles.curtain_meshes {
        let mesh = build_curtain_mesh(sim, placement);
        if let Some(slot) = scene.meshes.get_mut(mesh_id.0 as usize) {
            *slot = mesh;
        }
    }
    let kp = sim.state().kp_index;
    let pulse = sim.state().substorm_pulse;
    let base_emissive = (16.0 + 2.8 * kp + 9.0 * pulse).min(46.0) as f32;
    for (idx, &node_id) in handles.curtain_nodes.iter().enumerate() {
        if let Some(node) = scene.nodes.get_mut(node_id.0) {
            node.material.emissive = if idx == 0 {
                base_emissive
            } else {
                base_emissive * 0.72
            };
        }
    }
    refresh_fjord_water(scene, handles, sim, primaries, eye);
    apply_fjord_lighting(scene, aurora_tint, kp, pulse);
}

/// Re-bakes only the view-dependent Fresnel water reflection texture.
pub(crate) fn refresh_fjord_water(
    scene: &mut Scene,
    handles: &FjordHandles,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
) -> bool {
    let Some(tex_id) = handles.water_tex else {
        return false;
    };
    if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
        bake_water_reflection_texture(tex, sim, primaries, eye);
        return true;
    }
    false
}
