//! 3D preset stage populators for the four lightning scenes (storm village, rod, eta, Lichtenberg).

use simbiguity_math::float::sqrt;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::rain::wet_material;
use simbiguity_render::{Maps, Material, Mesh, NodeId, Scene, TextureId};

use crate::geometry::{
    append_transformed, build_copper_ring_mesh, build_field_curtain_mesh, build_gable_roof_mesh,
    build_pine_foliage_mesh, build_protection_cone_mesh, build_spire_cone_mesh, build_terrain_mesh,
    valley_elevation,
};
use crate::scenes::LightningScene;
use crate::textures::{build_storm_terrain_texture, build_wood_texture};

/// Batched static meshes for the storm village (7 PBR material groups).
struct VillageBatches {
    stone: Mesh,
    plaster: Mesh,
    slate: Mesh,
    tile: Mesh,
    window: Mesh,
    trunk: Mesh,
    foliage: Mesh,
}

fn add_field_curtain(
    scene: &mut Scene,
    field_tex: TextureId,
    width: f64,
    height: f64,
    z_pos: f64,
    alpha: f32,
    emissive: f32,
) -> NodeId {
    let curtain = scene.add_mesh(build_field_curtain_mesh(width, height, z_pos));
    scene.add_node(
        curtain,
        Mat4::IDENTITY,
        Material::textured(
            Maps {
                albedo: Some(field_tex),
                ..Maps::NONE
            },
            0.9,
            0.0,
        )
        .with_alpha(alpha)
        .with_emissive(emissive),
    )
}

/// Builds the 7 material-batched meshes for the Gothic church, 6 cottages, and 11 alpine trees.
fn build_village_batches() -> VillageBatches {
    let mut b = VillageBatches {
        stone: Mesh::default(),
        plaster: Mesh::default(),
        slate: Mesh::default(),
        tile: Mesh::default(),
        window: Mesh::default(),
        trunk: Mesh::default(),
        foliage: Mesh::default(),
    };
    let one = Vec3::new(1.0, 1.0, 1.0);

    // Gothic village church tower (spire tip at y = 40.5 m) and nave.
    append_transformed(
        &mut b.stone,
        &Mesh::cuboid(Vec3::new(7.4, 23.0, 7.4)),
        Vec3::new(0.0, 11.5, 0.0),
        one,
    );
    append_transformed(
        &mut b.slate,
        &build_spire_cone_mesh(4.2, 16.5, 8),
        Vec3::new(0.0, 23.0, 0.0),
        one,
    );
    append_transformed(
        &mut b.stone,
        &Mesh::cuboid(Vec3::new(15.0, 10.0, 11.5)),
        Vec3::new(-10.5, 5.0, 0.0),
        one,
    );
    append_transformed(
        &mut b.slate,
        &build_gable_roof_mesh(16.0, 12.8, 6.2),
        Vec3::new(-10.5, 10.0, 0.0),
        one,
    );
    let church_win = Mesh::cuboid(Vec3::new(1.5, 4.2, 0.3));
    for wx in [-15.2, -11.5, -7.8] {
        append_transformed(&mut b.window, &church_win, Vec3::new(wx, 5.2, 5.8), one);
        append_transformed(&mut b.window, &church_win, Vec3::new(wx, 5.2, -5.8), one);
    }
    append_transformed(
        &mut b.window,
        &Mesh::cuboid(Vec3::new(2.2, 2.8, 0.3)),
        Vec3::new(0.0, 14.5, 3.75),
        one,
    );

    // Six rain-slicked village cottages flanking the cobblestone square.
    let cottage_specs: [(f64, f64, f64, f64, f64, bool); 6] = [
        (-36.0, 8.0, 13.0, 9.0, 6.2, false),
        (-26.0, -18.0, 11.0, 8.5, 5.6, true),
        (28.0, 10.0, 14.0, 9.5, 6.8, true),
        (22.0, -16.0, 11.5, 8.0, 5.8, false),
        (-14.0, 24.0, 10.5, 8.0, 5.4, false),
        (42.0, -6.0, 12.0, 8.5, 6.0, true),
    ];
    let win_small = Mesh::cuboid(Vec3::new(1.4, 1.8, 0.3));
    for (cx, cz, cw, cd, ch, use_tile) in cottage_specs {
        let gy = valley_elevation(cx, cz);
        append_transformed(
            &mut b.plaster,
            &Mesh::cuboid(Vec3::new(cw, ch, cd)),
            Vec3::new(cx, gy + ch * 0.5, cz),
            one,
        );
        let roof = build_gable_roof_mesh(cw + 1.4, cd + 1.4, ch * 0.72);
        let dst = if use_tile { &mut b.tile } else { &mut b.slate };
        append_transformed(dst, &roof, Vec3::new(cx, gy + ch, cz), one);
        for side in [-0.26, 0.26] {
            append_transformed(
                &mut b.window,
                &win_small,
                Vec3::new(cx + cw * side, gy + ch * 0.52, cz + cd * 0.5 + 0.12),
                one,
            );
        }
    }

    // Eleven storm-swept alpine conifers & hilltop oak east of the village.
    let tree_trunk = Mesh::cylinder(0.45, 4.2, 7);
    let pine_crown = build_pine_foliage_mesh();
    let trees: [(f64, f64, f64); 11] = [
        (52.0, -8.0, 1.25),
        (-48.0, -12.0, 1.10),
        (-44.0, 22.0, 0.95),
        (38.0, 24.0, 1.00),
        (-18.0, -32.0, 1.15),
        (14.0, -34.0, 1.10),
        (58.0, 14.0, 1.05),
        (-58.0, 4.0, 1.20),
        (4.0, -44.0, 1.30),
        (-30.0, 26.0, 0.88),
        (30.0, -28.0, 1.08),
    ];
    for (tx, tz, sc) in trees {
        let gy = valley_elevation(tx, tz);
        let sv = Vec3::new(sc, sc, sc);
        append_transformed(
            &mut b.trunk,
            &tree_trunk,
            Vec3::new(tx, gy + 2.1 * sc, tz),
            sv,
        );
        append_transformed(
            &mut b.foliage,
            &pine_crown,
            Vec3::new(tx, gy + 3.2 * sc, tz),
            sv,
        );
    }

    b
}

/// Populates the rain-drenched nocturnal storm village around the 40.5 m church spire.
pub(crate) fn populate_storm_village(
    scene: &mut Scene,
    ls: &LightningScene,
    storm_wet: f64,
    show_sphere: bool,
    show_field: bool,
    field_tex: TextureId,
) -> Option<NodeId> {
    let terrain_tex = scene.add_texture(build_storm_terrain_texture(180.0));
    let terrain_mesh = scene.add_mesh(build_terrain_mesh(180.0, 56, false));
    let wet_ground = wet_material(
        Material::textured(
            Maps {
                albedo: Some(terrain_tex),
                ..Maps::NONE
            },
            0.88,
            0.0,
        ),
        storm_wet,
    );
    let ground_node = scene.add_node(terrain_mesh, Mat4::IDENTITY, wet_ground);
    scene.mark_outdoor(ground_node);

    let wet_stone = wet_material(
        Material::textured(Maps::NONE, 0.85, 0.0).with_tint([0.46, 0.44, 0.42]),
        storm_wet,
    );
    let wet_plaster = wet_material(
        Material::textured(Maps::NONE, 0.80, 0.0).with_tint([0.62, 0.57, 0.50]),
        storm_wet,
    );
    let wet_slate = wet_material(
        Material::textured(Maps::NONE, 0.72, 0.0).with_tint([0.22, 0.25, 0.30]),
        storm_wet,
    );
    let wet_terracotta = wet_material(
        Material::textured(Maps::NONE, 0.74, 0.0).with_tint([0.46, 0.24, 0.18]),
        storm_wet,
    );
    let wet_copper = wet_material(
        Material::textured(Maps::NONE, 0.25, 0.92).with_tint([0.74, 0.52, 0.32]),
        storm_wet,
    );
    let warm_window = Material::emissive([1.0, 0.62, 0.18], 0.25, 2.2);
    let wet_foliage = wet_material(
        Material::textured(Maps::NONE, 0.78, 0.0).with_tint([0.08, 0.16, 0.09]),
        storm_wet,
    );
    let wet_bark = wet_material(
        Material::textured(Maps::NONE, 0.88, 0.0).with_tint([0.20, 0.14, 0.10]),
        storm_wet,
    );

    let finial_mesh = scene.add_mesh(Mesh::cylinder(0.18, 2.0, 8));
    scene.add_node(
        finial_mesh,
        Mat4::translation(Vec3::new(0.0, 39.5, 0.0)),
        wet_copper,
    );

    let batches = build_village_batches();
    for (mesh, mat) in [
        (batches.stone, wet_stone),
        (batches.plaster, wet_plaster),
        (batches.slate, wet_slate),
        (batches.tile, wet_terracotta),
        (batches.window, warm_window),
        (batches.trunk, wet_bark),
        (batches.foliage, wet_foliage),
    ] {
        let id = scene.add_mesh(mesh);
        scene.add_node(id, Mat4::IDENTITY, mat);
    }

    if show_sphere {
        let cone = scene.add_mesh(build_protection_cone_mesh(0.0, 0.0, 40.5, ls.sphere_radius));
        scene.add_node(
            cone,
            Mat4::IDENTITY,
            Material::textured(Maps::NONE, 0.18, 0.0)
                .with_tint([0.24, 0.85, 0.68])
                .with_alpha(0.20)
                .with_emissive(0.35),
        );
    }

    if show_field {
        Some(add_field_curtain(
            scene, field_tex, 115.0, 128.0, -28.0, 0.42, 0.85,
        ))
    } else {
        None
    }
}

/// Populates the IEC 62305 rolling-sphere lightning rod and residential house stage.
pub(crate) fn populate_rod_scene(
    scene: &mut Scene,
    ls: &LightningScene,
    storm_wet: f64,
    show_sphere: bool,
    show_field: bool,
    field_tex: TextureId,
) -> Option<NodeId> {
    let terrain_tex = scene.add_texture(build_storm_terrain_texture(130.0));
    let terrain_mesh = scene.add_mesh(build_terrain_mesh(130.0, 44, true));
    let wet_ground = wet_material(
        Material::textured(
            Maps {
                albedo: Some(terrain_tex),
                ..Maps::NONE
            },
            0.86,
            0.0,
        ),
        storm_wet,
    );
    scene.add_node(terrain_mesh, Mat4::IDENTITY, wet_ground);

    let wet_plaster = wet_material(
        Material::textured(Maps::NONE, 0.80, 0.0).with_tint([0.66, 0.62, 0.56]),
        storm_wet,
    );
    let wet_slate = wet_material(
        Material::textured(Maps::NONE, 0.70, 0.0).with_tint([0.24, 0.28, 0.34]),
        storm_wet,
    );
    let steel_mast = wet_material(
        Material::textured(Maps::NONE, 0.22, 0.94).with_tint([0.78, 0.82, 0.88]),
        storm_wet,
    );
    let copper_tip = wet_material(
        Material::textured(Maps::NONE, 0.18, 0.96).with_tint([0.85, 0.54, 0.30]),
        storm_wet,
    );
    let warm_window = Material::emissive([1.0, 0.68, 0.25], 0.25, 1.5);

    let rod_x = -6.0;
    let rod_h = ls.rod_height;
    let mast_mesh = scene.add_mesh(Mesh::cylinder(0.32, rod_h, 10));
    scene.add_node(
        mast_mesh,
        Mat4::translation(Vec3::new(rod_x, rod_h * 0.5, 0.0)),
        steel_mast,
    );
    let finial = scene.add_mesh(Mesh::sphere(0.55, 8, 10));
    scene.add_node(
        finial,
        Mat4::translation(Vec3::new(rod_x, rod_h + 0.3, 0.0)),
        copper_tip,
    );
    let base_plinth = scene.add_mesh(Mesh::cuboid(Vec3::new(2.4, 0.9, 2.4)));
    scene.add_node(
        base_plinth,
        Mat4::translation(Vec3::new(rod_x, 0.45, 0.0)),
        wet_slate,
    );

    let house_x = 6.0;
    let wall_h = 5.5;
    let house_body = scene.add_mesh(Mesh::cuboid(Vec3::new(12.0, wall_h, 10.0)));
    scene.add_node(
        house_body,
        Mat4::translation(Vec3::new(house_x, wall_h * 0.5, 0.0)),
        wet_plaster,
    );
    let house_roof = scene.add_mesh(build_gable_roof_mesh(13.2, 11.2, 3.0));
    scene.add_node(
        house_roof,
        Mat4::translation(Vec3::new(house_x, wall_h, 0.0)),
        wet_slate,
    );
    let win = scene.add_mesh(Mesh::cuboid(Vec3::new(1.8, 2.0, 0.3)));
    for dx in [-3.0, 3.0] {
        scene.add_node(
            win,
            Mat4::translation(Vec3::new(house_x + dx, 2.8, 5.1)),
            warm_window,
        );
        scene.add_node(
            win,
            Mat4::translation(Vec3::new(house_x + dx, 2.8, -5.1)),
            warm_window,
        );
    }

    if show_sphere {
        let protected = ls.readouts[11] > 0.5;
        let cone_color = if protected {
            [0.20, 0.88, 0.58]
        } else {
            [1.0, 0.44, 0.22]
        };
        let cone = scene.add_mesh(build_protection_cone_mesh(
            rod_x,
            0.0,
            rod_h,
            ls.sphere_radius,
        ));
        scene.add_node(
            cone,
            Mat4::IDENTITY,
            Material::textured(Maps::NONE, 0.16, 0.0)
                .with_tint(cone_color)
                .with_alpha(0.22)
                .with_emissive(0.45),
        );
        let r = ls.sphere_radius;
        let dx = if rod_h >= r {
            r
        } else {
            sqrt((2.0 * r * rod_h - rod_h * rod_h).max(0.0))
        };
        let sphere = scene.add_mesh(Mesh::sphere(r, 18, 28));
        scene.add_node(
            sphere,
            Mat4::translation(Vec3::new(rod_x + dx, r, 0.0)),
            Material::textured(Maps::NONE, 0.12, 0.0)
                .with_tint([0.36, 0.72, 1.0])
                .with_alpha(0.14)
                .with_emissive(0.28),
        );
    }

    if show_field {
        Some(add_field_curtain(
            scene, field_tex, 86.0, 96.0, -18.0, 0.42, 0.85,
        ))
    } else {
        None
    }
}

/// Populates the dark wet-slate grounding stage for the 3D `η` branching sweep.
pub(crate) fn populate_eta_stage(
    scene: &mut Scene,
    storm_wet: f64,
    show_field: bool,
    field_tex: TextureId,
) -> Option<NodeId> {
    let floor = scene.add_mesh(Mesh::cylinder(68.0, 1.2, 36));
    let wet_floor = wet_material(
        Material::textured(Maps::NONE, 0.65, 0.08).with_tint([0.16, 0.19, 0.24]),
        storm_wet,
    );
    scene.add_node(
        floor,
        Mat4::translation(Vec3::new(0.0, -0.6, 0.0)),
        wet_floor,
    );

    let pad = scene.add_mesh(Mesh::cylinder(4.5, 0.35, 20));
    scene.add_node(
        pad,
        Mat4::translation(Vec3::new(0.0, 0.18, 0.0)),
        Material::textured(Maps::NONE, 0.24, 0.90).with_tint([0.74, 0.62, 0.42]),
    );

    if show_field {
        Some(add_field_curtain(
            scene, field_tex, 82.0, 96.0, -24.0, 0.45, 0.90,
        ))
    } else {
        None
    }
}

/// Populates the workshop bench, damp oak slab, central HV nail, and copper ring for Lichtenberg.
pub(crate) fn populate_lichtenberg_table(
    scene: &mut Scene,
    show_field: bool,
    field_tex: TextureId,
) -> Option<NodeId> {
    let bench = scene.add_mesh(Mesh::cuboid(Vec3::new(2.2, 0.04, 2.2)));
    scene.add_node(
        bench,
        Mat4::translation(Vec3::new(0.0, -0.042, 0.0)),
        Material::textured(Maps::NONE, 0.68, 0.05).with_tint([0.10, 0.11, 0.13]),
    );

    let wood_tex = scene.add_texture(build_wood_texture());
    let plank = scene.add_mesh(Mesh::cuboid(Vec3::new(0.60, 0.044, 0.60)));
    let damp_wood = wet_material(
        Material::textured(
            Maps {
                albedo: Some(wood_tex),
                ..Maps::NONE
            },
            0.76,
            0.0,
        ),
        0.38,
    );
    scene.add_node(plank, Mat4::IDENTITY, damp_wood);

    let ring = scene.add_mesh(build_copper_ring_mesh(0.265, 0.0055, 0.025));
    scene.add_node(
        ring,
        Mat4::IDENTITY,
        Material::textured(Maps::NONE, 0.22, 0.96).with_tint([0.86, 0.50, 0.26]),
    );

    let nail = scene.add_mesh(Mesh::cylinder(0.008, 0.055, 12));
    scene.add_node(
        nail,
        Mat4::translation(Vec3::new(0.0, 0.046, 0.0)),
        Material::textured(Maps::NONE, 0.20, 0.95).with_tint([0.80, 0.82, 0.86]),
    );
    let nail_cap = scene.add_mesh(Mesh::cylinder(0.015, 0.006, 12));
    scene.add_node(
        nail_cap,
        Mat4::translation(Vec3::new(0.0, 0.075, 0.0)),
        Material::textured(Maps::NONE, 0.18, 0.96).with_tint([0.85, 0.87, 0.90]),
    );

    if show_field {
        let overlay = scene.add_mesh(Mesh::cuboid(Vec3::new(0.56, 0.001, 0.56)));
        Some(
            scene.add_node(
                overlay,
                Mat4::translation(Vec3::new(0.0, 0.023, 0.0)),
                Material::textured(
                    Maps {
                        albedo: Some(field_tex),
                        ..Maps::NONE
                    },
                    0.9,
                    0.0,
                )
                .with_alpha(0.36)
                .with_emissive(0.55),
            ),
        )
    } else {
        None
    }
}
