//! Scene assembly for [`crate::weather_scene::WeatherRoom`]: furnished
//! sitting room from `simbiguity-props`, outdoor stonework, sky slab, cloth
//! curtain, rain-on-glass pane, and outdoor meadow mesh.

use std::string::String;
use std::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_props::RoomPreset;
use simbiguity_render::rain::{Pane, RainOnGlass};
use simbiguity_render::{catalog_material, Finish, Look, Material, Mesh, Scene};

use crate::room_kit::place_room_preset;
use crate::sun_scene::SUNNY_EV100;
use crate::weather_scene::{curtain, WeatherRoom};

/// Fabric and outdoor meadow colours.
const COTTON_TINT: [f32; 3] = [0.25, 0.45, 0.52];
const MEADOW_TINT: [f32; 3] = [0.20, 0.34, 0.14];

/// Sitting room [`RoomPreset`] for the Weather demo, keeping the cloth curtain
/// swing volume and interior camera sightline clear of kit geometry.
#[inline(always)]
pub(crate) fn sitting_room_preset(seed: u32) -> RoomPreset {
    RoomPreset::sitting_room(u64::from(seed).max(1))
        .with_keep_out(Aabb {
            min: Vec3::new(1.15, 0.02, -1.15),
            max: Vec3::new(1.80, 2.45, -0.15),
        })
        .with_keep_out(Aabb {
            min: Vec3::new(-0.95, 0.90, 0.25),
            max: Vec3::new(0.25, 2.00, 1.35),
        })
}

pub(crate) fn meadow_grid(cx: f64, y: f64, cz: f64, span: f64, cells: u32) -> Mesh {
    let verts_per_side = cells + 1;
    let step = span / f64::from(cells);
    let half = 0.5 * span;
    let mut mesh = Mesh::default();
    for iz in 0..verts_per_side {
        let z = (cz - half + f64::from(iz) * step) as f32;
        for ix in 0..verts_per_side {
            let x = (cx - half + f64::from(ix) * step) as f32;
            mesh.vertices
                .extend_from_slice(&[x, y as f32, z, 0.0, 1.0, 0.0]);
        }
    }
    for iz in 0..cells {
        for ix in 0..cells {
            let i00 = iz * verts_per_side + ix;
            let i10 = i00 + 1;
            let i01 = i00 + verts_per_side;
            let i11 = i01 + 1;
            mesh.indices
                .extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
        }
    }
    mesh
}

/// Builds the furnished sitting room with a framed window, cloth curtain,
/// outdoor sill, paving and garden wall, rain-on-glass pane and meadow.
pub(crate) fn build_weather_room(seed: u32) -> Result<WeatherRoom, String> {
    let mut scene = Scene::new();
    scene.clear = [0.0, 0.0, 0.0, 1.0];
    scene.ev100 = SUNNY_EV100;

    let sitting = sitting_room_preset(seed);
    let mut cache = place_room_preset(&mut scene, &sitting);

    let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let sky_mat = Material::emissive(
        crate::camera_scene::SKY,
        1.0,
        crate::camera_scene::SKY_NITS as f32,
    );
    let sky_node = Some(crate::surface_weather_scenes::add_block(
        &mut scene,
        slab,
        Vec3::new(3.5, 1.4, 0.0),
        Vec3::new(0.02, 3.0, 4.0),
        sky_mat,
    ));
    let stone = cache
        .material_triplanar(&mut scene, "sandstone", Finish::Raw, 0.0, 1)
        .unwrap_or_else(|_| catalog_material("sandstone", Finish::Raw, 0.0, 1))
        .with_roughness(0.85);
    const OUTDOOR: &[([f32; 3], [f32; 3])] = &[
        ([2.2, 0.77, 0.0], [0.3, 0.06, 1.6]),
        ([2.75, -0.03, 0.0], [1.4, 0.06, 4.0]),
        ([3.2, 0.45, 0.0], [0.25, 0.9, 4.0]),
    ];
    for &(c, sz) in OUTDOOR {
        let id = crate::surface_weather_scenes::add_block(
            &mut scene,
            slab,
            Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2])),
            Vec3::new(f64::from(sz[0]), f64::from(sz[1]), f64::from(sz[2])),
            stone,
        );
        scene.mark_outdoor(id);
    }

    let cloth = curtain()?;
    let n = cloth.positions.len() as u32;
    let mut mesh = Mesh::default();
    for t in &cloth.triangles {
        mesh.indices.extend_from_slice(t);
    }
    for t in &cloth.triangles {
        mesh.indices
            .extend_from_slice(&[t[0] + n, t[2] + n, t[1] + n]);
    }
    let cloth_mesh = scene.add_mesh(mesh);
    scene.dynamic_meshes.push(cloth_mesh);
    scene.add_node(
        cloth_mesh,
        Mat4::IDENTITY,
        catalog_material("cotton", Finish::Raw, 0.0, 2)
            .with_tint(COTTON_TINT)
            .with_roughness(0.95),
    );

    let rain = RainOnGlass::new(
        Pane {
            origin: Vec3::new(2.0, 0.8, -0.7),
            right: Vec3::Z,
            up: Vec3::Y,
            width: 1.4,
            height: 1.2,
            lift: 0.035,
        },
        120,
        seed,
    );
    let rain_mesh = scene.add_mesh(rain.mesh());
    scene.dynamic_meshes.push(rain_mesh);
    scene.add_node(
        rain_mesh,
        Mat4::IDENTITY,
        catalog_material("water", Finish::Raw, 0.0, 3)
            .with_transmission(0.0)
            .with_tint([0.3, 0.34, 0.38])
            .with_roughness(0.05)
            .with_alpha(0.7),
    );

    let meadow = catalog_material("linen", Finish::Raw, 0.0, 4)
        .with_tint(MEADOW_TINT)
        .with_roughness(0.96);
    let meadow_mesh = scene.add_mesh(meadow_grid(1500.0, -0.1, 0.0, 28_000.0, 32));
    let meadow_node = scene.add_node(meadow_mesh, Mat4::IDENTITY, meadow);
    scene.node_mut(meadow_node).visible = false;
    let landscape_nodes = std::vec![meadow_node];
    Look::realistic().apply_to_scene(&mut scene);

    let mut room = WeatherRoom {
        scene,
        sky_node,
        landscape_nodes,
        cloth,
        cloth_mesh,
        rain,
        rain_mesh,
        vertex_buf: Vec::new(),
    };
    room.write_cloth();
    Ok(room)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Weather sitting-room preset builds without intruding into the
    /// curtain swing volume or camera sightline, and `meadow_grid` emits the
    /// expected subdivided quad count.
    #[test]
    fn sitting_room_preset_keeps_curtain_and_camera_clear() {
        let preset = sitting_room_preset(216);
        let built = preset.build().expect("sitting room preset");
        assert_eq!(built.intrusions(&preset.keep_out), 0);
        assert!(!built.prop.parts.is_empty());

        let grid = meadow_grid(0.0, 0.0, 0.0, 10.0, 4);
        assert_eq!(grid.vertex_count(), 25);
        assert_eq!(grid.indices.len(), 4 * 4 * 6);
    }
}
