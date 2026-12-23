//! Scene assembly for [`crate::weather_scene::WeatherRoom`]: furnished
//! sitting room from `simbiguity-props`, outdoor stonework, sky slab, cloth
//! curtain, rain-on-glass pane, and outdoor meadow mesh.

use std::string::String;
use std::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_props::RoomPreset;
use simbiguity_render::meadow::{build_blade_clump_mesh, scatter_meadow, MeadowSpec};
use simbiguity_render::rain::{Pane, RainOnGlass};
use simbiguity_render::{
    catalog_material, Finish, GrassLayer, Look, Maps, Material, MaterialWeather, Mesh, MeshId,
    Scene,
};

use crate::room_kit::place_room_preset;
use crate::sun_scene::SUNNY_EV100;
use crate::surface_weather_scenes::{add_block, add_unit_cube, cat_raw, cat_raw_tinted};
use crate::weather_coupling::{
    GARDEN_GRID_COLS, GARDEN_GRID_ROWS, GARDEN_GROUND_Y, GARDEN_ORIGIN_XZ, GARDEN_SPAN_XZ,
};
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
#[inline(never)]
pub(crate) fn build_weather_room(seed: u32) -> Result<WeatherRoom, String> {
    let mut scene = Scene::new();
    scene.clear = [0.0, 0.0, 0.0, 1.0];
    scene.ev100 = SUNNY_EV100;

    let sitting = sitting_room_preset(seed);
    let mut cache = place_room_preset(&mut scene, &sitting);

    let slab = add_unit_cube(&mut scene);
    let sky_mat = Material::emissive(
        crate::camera_scene::SKY,
        1.0,
        crate::camera_scene::SKY_NITS as f32,
    );
    let sky_node = Some(add_block(
        &mut scene,
        slab,
        Vec3::new(3.5, 1.4, 0.0),
        Vec3::new(0.02, 3.0, 4.0),
        sky_mat,
    ));
    let stone_base = cache
        .material_triplanar(&mut scene, "sandstone", Finish::Raw, 0.0, 1)
        .unwrap_or_else(|_| catalog_material("sandstone", Finish::Raw, 0.0, 1))
        .with_roughness(0.85);
    let stone_flat = stone_base
        .with_weather(MaterialWeather::for_catalog("sandstone", 1.0).with_puddle_capacity(0.65));
    let stone_wall = stone_base.with_weather(MaterialWeather::for_catalog("sandstone", 1.0));
    const OUTDOOR: &[([f32; 3], [f32; 3], bool)] = &[
        ([2.2, 0.77, 0.0], [0.3, 0.06, 1.6], true),
        ([2.75, -0.03, 0.0], [1.4, 0.06, 4.0], true),
        ([3.2, 0.45, 0.0], [0.25, 0.9, 4.0], false),
    ];
    let mut outdoor_nodes = Vec::with_capacity(OUTDOOR.len());
    for &(c, sz, horizontal) in OUTDOOR {
        let id = add_block(
            &mut scene,
            slab,
            Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2])),
            Vec3::new(f64::from(sz[0]), f64::from(sz[1]), f64::from(sz[2])),
            if horizontal { stone_flat } else { stone_wall },
        );
        outdoor_nodes.push(id);
    }

    let cloth = curtain()?;
    let cloth_mesh = crate::flagship_scene::layout::add_cloth_mesh(
        &mut scene,
        &cloth,
        cat_raw_tinted("cotton", 0.95, COTTON_TINT),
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
        cat_raw_tinted("water", 0.05, [0.3, 0.34, 0.38])
            .with_transmission(0.0)
            .with_alpha(0.7),
    );

    let meadow = cat_raw_tinted("linen", 0.96, MEADOW_TINT);
    let meadow_mesh = scene.add_mesh(meadow_grid(1500.0, -0.1, 0.0, 28_000.0, 32));
    let meadow_node = scene.add_node(meadow_mesh, Mat4::IDENTITY, meadow);
    scene.node_mut(meadow_node).visible = false;
    let landscape_nodes = std::vec![meadow_node];

    // Bake indoor irradiance probes against the room + sill volume while
    // `sky_node` is within probe ray reach, then push `sky_node` behind the
    // garden strip and add the outdoor earth bed and grass layer.
    Look::realistic().apply_to_scene(&mut scene);
    if let Some(id) = sky_node {
        scene.node_mut(id).transform =
            Mat4::translation(Vec3::new(12.5, 4.5, 0.0)) * Mat4::scale(Vec3::new(0.02, 16.0, 24.0));
    }
    attach_garden_strip(&mut scene, slab, seed);

    let mut room = WeatherRoom {
        scene,
        sky_node,
        outdoor_nodes,
        landscape_nodes,
        day_probes: None,
        cloth,
        cloth_mesh,
        rain,
        rain_mesh,
        vertex_buf: Vec::new(),
    };
    room.write_cloth();
    Ok(room)
}

/// Attaches the raised garden soil bed and Beer-Lambert meadow grass strip
/// (`x ∈ [3.4, 11.4] m`, `z ∈ [-4, 4] m`) outside the retaining wall.
fn attach_garden_strip(scene: &mut Scene, slab: MeshId, seed: u32) {
    let garden_soil = cat_raw("soil", 0.94).with_weather(MaterialWeather::for_catalog("soil", 1.0));
    let _soil_node = add_block(
        scene,
        slab,
        Vec3::new(
            GARDEN_ORIGIN_XZ[0] + 0.5 * GARDEN_SPAN_XZ[0],
            GARDEN_GROUND_Y - 0.31,
            0.0,
        ),
        Vec3::new(GARDEN_SPAN_XZ[0] + 0.2, 0.62, GARDEN_SPAN_XZ[1] + 0.4),
        garden_soil,
    );

    let grass_mesh = scene.add_mesh(build_blade_clump_mesh(5, 3));
    let meadow_spec = MeadowSpec {
        origin_xz: GARDEN_ORIGIN_XZ,
        span_xz: GARDEN_SPAN_XZ,
        target_cover: 0.88,
        view_elevation_rad: 18f64.to_radians(),
        blade_width_m: [0.036, 0.056],
        blade_height_m: [0.46, 0.74],
        blades_per_clump: 5,
        clump_radius_m: 0.28,
        children_per_parent: 6,
        max_instances: 3200,
        base_tint: [0.18, 0.40, 0.12],
        dry_tip_fraction: 0.18,
        seed: u64::from(seed) ^ 0x6A55_5EED,
    };
    let grass_transforms = scatter_meadow(&meadow_spec, |_, _| GARDEN_GROUND_Y, &[]);
    let initial_bend =
        std::vec![128u32 | (128u32 << 8) | (255u32 << 24); GARDEN_GRID_COLS * GARDEN_GRID_ROWS];
    scene.grass = Some(GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(Maps::NONE, 0.58, 0.0).with_transmission_diffuse(0.32),
        origin_xz: GARDEN_ORIGIN_XZ,
        span_xz: GARDEN_SPAN_XZ,
        max_bend: 0.85,
        thin_start: 28.0,
        grid_width: GARDEN_GRID_COLS as u32,
        grid_height: GARDEN_GRID_ROWS as u32,
        bend_texels: initial_bend,
        transforms: grass_transforms,
    });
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
