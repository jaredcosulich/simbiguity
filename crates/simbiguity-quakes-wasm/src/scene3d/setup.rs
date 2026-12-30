//! Scene graph construction helpers for [`crate::scene3d::QuakesView3d`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_quakes::BuildingRow;
use simbiguity_render::{
    Daylight, Heightfield, Maps, Material, Mesh, MeshId, NodeId, Scene, SkyIbl, Texture, TextureId,
};

use crate::scene3d::buildings::{build_building_mesh, building_dims};
use crate::scene3d::geometry::CUT_Z;
use crate::scene3d::textures::{
    bake_building_texture, bake_strata_texture, bake_terrain_texture, sky_radiance, FAULT_TEX_SIZE,
};

pub(crate) struct SceneTextures {
    pub(crate) terrain: TextureId,
    pub(crate) strata: TextureId,
    pub(crate) bldg_low: TextureId,
    pub(crate) bldg_mid: TextureId,
    pub(crate) bldg_high: TextureId,
    pub(crate) fault: TextureId,
}

pub(crate) struct WaveProps {
    pub(crate) p_ring_mesh: MeshId,
    pub(crate) p_ring_node: NodeId,
    pub(crate) s_ring_mesh: MeshId,
    pub(crate) s_ring_node: NodeId,
    pub(crate) p_arc_mesh: MeshId,
    pub(crate) p_arc_node: NodeId,
    pub(crate) s_arc_mesh: MeshId,
    pub(crate) s_arc_node: NodeId,
    pub(crate) hypo_node: NodeId,
}

pub(crate) fn setup_outdoor_lighting(scene: &mut Scene) {
    scene.clear = [0.46, 0.65, 0.87, 1.0];
    let sun_toward = Vec3::new(-0.52, 0.48, 0.71).normalize().unwrap_or(Vec3::Y);
    scene.set_daylight(&Daylight {
        sun_toward,
        sun_lux: 64_000.0,
        sun_color: [1.0, 0.95, 0.86],
        ambient_lux: 15_000.0,
    });
    scene.ev100 = 13.7;

    let mut sky_ibl = SkyIbl::from_radiance(16, |d| sky_radiance(d, sun_toward), 1);
    sky_ibl.outdoor = true;
    scene.sky_ibl = Some(sky_ibl);
}

pub(crate) fn add_scene_textures(scene: &mut Scene, hf: &impl Heightfield) -> SceneTextures {
    SceneTextures {
        terrain: scene.add_texture(bake_terrain_texture(hf)),
        strata: scene.add_texture(bake_strata_texture()),
        bldg_low: scene.add_texture(bake_building_texture(0)),
        bldg_mid: scene.add_texture(bake_building_texture(1)),
        bldg_high: scene.add_texture(bake_building_texture(2)),
        fault: scene.add_texture(Texture {
            width: FAULT_TEX_SIZE,
            height: FAULT_TEX_SIZE,
            pixels: vec![28u8; (FAULT_TEX_SIZE * FAULT_TEX_SIZE * 4) as usize],
            srgb: true,
        }),
    }
}

pub(crate) fn add_town_buildings(
    scene: &mut Scene,
    hf: &impl Heightfield,
    tex: &SceneTextures,
) -> Vec<(MeshId, NodeId, u32, f64, f64)> {
    let default_row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0))
        .expect("default valley town layout is valid");
    let mut building_meshes = Vec::with_capacity(default_row.buildings().len());
    for (idx, b) in default_row.buildings().iter().enumerate() {
        let (bw, bh, bd) = building_dims(b.storeys);
        let mid = scene.add_mesh(build_building_mesh(bw, bh, bd, 0.0, 0.0));
        let (tid, rough, metal) = if b.storeys <= 3 {
            (tex.bldg_low, 0.85, 0.0)
        } else if b.storeys <= 10 {
            (tex.bldg_mid, 0.72, 0.02)
        } else {
            (tex.bldg_high, 0.28, 0.25)
        };
        let mat = Material::textured(
            Maps {
                albedo: Some(tid),
                ..Maps::NONE
            },
            rough,
            metal,
        );
        let gx = b.position_km.x;
        let gz = b.position_km.y;
        let gy = hf.height_at(gx, gz) - 0.25;
        let nid = scene.add_node(mid, Mat4::translation(Vec3::new(gx, gy, gz)), mat);
        scene.nodes[nid.0].pick = Some(100 + idx as u32);
        building_meshes.push((mid, nid, b.storeys, gx, gz));
    }
    building_meshes
}

pub(crate) fn add_wave_props(scene: &mut Scene) -> WaveProps {
    let p_mat = Material::emissive([0.20, 0.82, 1.0], 0.30, 3.4).with_alpha(0.84);
    let s_mat = Material::emissive([1.0, 0.48, 0.12], 0.30, 4.0).with_alpha(0.90);
    let p_ring_mesh = scene.add_mesh(Mesh::default());
    let p_ring_node = scene.add_node(p_ring_mesh, Mat4::IDENTITY, p_mat);
    scene.nodes[p_ring_node.0].visible = false;
    let s_ring_mesh = scene.add_mesh(Mesh::default());
    let s_ring_node = scene.add_node(s_ring_mesh, Mat4::IDENTITY, s_mat);
    scene.nodes[s_ring_node.0].visible = false;
    let p_arc_mesh = scene.add_mesh(Mesh::default());
    let p_arc_node = scene.add_node(p_arc_mesh, Mat4::IDENTITY, p_mat);
    scene.nodes[p_arc_node.0].visible = false;
    let s_arc_mesh = scene.add_mesh(Mesh::default());
    let s_arc_node = scene.add_node(s_arc_mesh, Mat4::IDENTITY, s_mat);
    scene.nodes[s_arc_node.0].visible = false;

    let hypo_mesh = scene.add_mesh(Mesh::sphere(0.65, 16, 12));
    let hypo_mat = Material::emissive([1.0, 0.35, 0.10], 0.3, 4.5);
    let hypo_node = scene.add_node(
        hypo_mesh,
        Mat4::translation(Vec3::new(-10.0, -8.5, CUT_Z + 0.15)),
        hypo_mat,
    );
    scene.nodes[hypo_node.0].visible = false;

    WaveProps {
        p_ring_mesh,
        p_ring_node,
        s_ring_mesh,
        s_ring_node,
        p_arc_mesh,
        p_arc_node,
        s_arc_mesh,
        s_arc_node,
        hypo_node,
    }
}

pub(crate) fn add_triangulate_props(
    scene: &mut Scene,
    bldg_tex_mid: TextureId,
) -> (Vec<NodeId>, Vec<(MeshId, NodeId)>) {
    let hut_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.2, 1.1, 1.2)));
    let hut_colors: [[f32; 3]; 3] = [[0.22, 0.74, 0.97], [0.65, 0.55, 0.98], [0.20, 0.83, 0.60]];
    let mut hut_nodes = Vec::with_capacity(3);
    let mut sp_circle_meshes = Vec::with_capacity(3);
    for &col in &hut_colors {
        let hmat = Material::textured(
            Maps {
                albedo: Some(bldg_tex_mid),
                ..Maps::NONE
            },
            0.65,
            0.05,
        );
        let hn = scene.add_node(hut_mesh, Mat4::IDENTITY, hmat);
        scene.nodes[hn.0].visible = false;
        hut_nodes.push(hn);

        let cm = scene.add_mesh(Mesh::default());
        let cmat = Material::emissive(col, 0.4, 1.8).with_alpha(0.65);
        let cn = scene.add_node(cm, Mat4::IDENTITY, cmat);
        scene.nodes[cn.0].visible = false;
        sp_circle_meshes.push((cm, cn));
    }
    (hut_nodes, sp_circle_meshes)
}

pub(crate) fn add_block_props(
    scene: &mut Scene,
    strata_tex: TextureId,
    bldg_tex_high: TextureId,
) -> (Vec<NodeId>, NodeId) {
    let block_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(2.2, 1.4, 2.2)));
    let mut block_nodes = Vec::with_capacity(12);
    for _ in 0..12 {
        let bmat = Material::textured(
            Maps {
                albedo: Some(strata_tex),
                ..Maps::NONE
            },
            0.82,
            0.05,
        );
        let bn = scene.add_node(block_mesh, Mat4::IDENTITY, bmat);
        scene.nodes[bn.0].visible = false;
        block_nodes.push(bn);
    }
    let driver_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(24.0, 0.55, 0.7)));
    let driver_mat = Material::textured(
        Maps {
            albedo: Some(bldg_tex_high),
            ..Maps::NONE
        },
        0.38,
        0.72,
    );
    let driver_node = scene.add_node(driver_mesh, Mat4::IDENTITY, driver_mat);
    scene.nodes[driver_node.0].visible = false;
    (block_nodes, driver_node)
}
