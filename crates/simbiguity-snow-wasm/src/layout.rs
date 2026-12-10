//! 3D winter-garden scene layout (cottage, steep shed, fence, pond, ice gauge)
//! and material-catalog colour lookup.

use std::vec::Vec;

use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_render::{catalog_material, Finish, Maps, Material, Mesh, NodeId, Scene};

use crate::bake::MaskTextures;
use crate::geometry::{gable_prism_mesh, pond_disc_mesh, sloped_panel_mesh};
use crate::presets::{GENTLE_ROOF_DEG, STEEP_ROOF_DEG};

/// Node handles inside [`Scene`] that update dynamically with snow & ice state.
pub(crate) struct SceneNodes {
    pub(crate) ground: NodeId,
    pub(crate) roof_south: NodeId,
    pub(crate) roof_north: NodeId,
    pub(crate) wall_cottage: NodeId,
    pub(crate) gable_cottage: NodeId,
    pub(crate) fence_top: NodeId,
    pub(crate) fence_posts: Vec<NodeId>,
    pub(crate) steep_south: NodeId,
    pub(crate) steep_north: NodeId,
    pub(crate) shed_walls: NodeId,
    pub(crate) eave_drift: NodeId,
    pub(crate) pond_surface: NodeId,
    pub(crate) pond_ice_bar: NodeId,
}

/// Catalog-backed base PBR materials fetched once from `simbiguity-materials`.
pub(crate) struct BaseColors {
    pub(crate) soil: Material,
    pub(crate) slate: Material,
    pub(crate) brick: Material,
    pub(crate) pine: Material,
}

impl BaseColors {
    /// Looks up soil, slate, brick and pine base materials from the catalog.
    pub(crate) fn from_catalog() -> Self {
        Self {
            soil: catalog_material("soil", Finish::Raw, 0.0, 0).with_roughness(0.92),
            slate: catalog_material("slate", Finish::Raw, 0.0, 0).with_roughness(0.62),
            brick: catalog_material("brick", Finish::Raw, 0.0, 0).with_roughness(0.85),
            pine: catalog_material("pine", Finish::Raw, 0.0, 0).with_roughness(0.65),
        }
    }
}

/// Populates `scene` with all winter-garden meshes and nodes.
pub(crate) fn build_scene_geometry(
    scene: &mut Scene,
    masks: &MaskTextures,
    colors: &BaseColors,
) -> SceneNodes {
    let unit_box = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ground_mesh = scene.add_mesh(sloped_panel_mesh(16.0, 14.0, 0.12));

    // Ground slab
    let ground = scene.add_node(
        ground_mesh,
        Mat4::translation(Vec3::new(0.0, -0.06, 0.0)),
        colors.soil.with_maps(Maps {
            metal_rough: Some(masks.ground_mr),
            ..Maps::NONE
        }),
    );

    // ── Cottage (gentle 28° south & north pitched roof) ──────────────────
    let cottage_x = -2.1;
    let cottage_z = -1.2;
    let wall_w = 3.6;
    let wall_h = 1.9;
    let wall_d = 2.8;

    let wall_cottage = scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(cottage_x, wall_h * 0.5, cottage_z))
            * Mat4::scale(Vec3::new(wall_w, wall_h, wall_d)),
        colors.brick,
    );
    // Warm glowing cottage window on the south wall
    scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(
            cottage_x - 0.65,
            1.05,
            cottage_z + wall_d * 0.5 + 0.02,
        )) * Mat4::scale(Vec3::new(0.75, 0.68, 0.04)),
        Material::emissive([1.0, 0.82, 0.44], 0.18, 0.45),
    );
    // Oak cottage door on the south wall
    scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(
            cottage_x + 0.72,
            0.82,
            cottage_z + wall_d * 0.5 + 0.02,
        )) * Mat4::scale(Vec3::new(0.68, 1.62, 0.05)),
        catalog_material("oak", Finish::Raw, 0.0, 1).with_roughness(0.6),
    );

    let gentle_rad = GENTLE_ROOF_DEG.to_radians();
    let (sg, cg) = float::sin_cos(gentle_rad);
    let ridge_h = (wall_d * 0.5) * (sg / cg);
    let gable_mesh = scene.add_mesh(gable_prism_mesh(wall_w, wall_d, ridge_h));
    let gable_cottage = scene.add_node(
        gable_mesh,
        Mat4::translation(Vec3::new(cottage_x, wall_h, cottage_z)),
        colors.brick,
    );

    let roof_slope_len = (wall_d * 0.5 + 0.28) / cg;
    let roof_mesh = scene.add_mesh(sloped_panel_mesh(wall_w + 0.45, roof_slope_len, 0.11));
    let half_z = 0.5 * roof_slope_len * cg;
    let mid_y = wall_h + ridge_h - 0.5 * roof_slope_len * sg + 0.04;

    // South roof (+Z facing, normal tilted toward +Z -> rotation around +X by +gentle_rad)
    let roof_south = scene.add_node(
        roof_mesh,
        Mat4::translation(Vec3::new(cottage_x, mid_y, cottage_z + half_z))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, gentle_rad)),
        colors.slate,
    );
    // North roof (-Z facing, normal tilted toward -Z -> rotation around +X by -gentle_rad)
    let roof_north = scene.add_node(
        roof_mesh,
        Mat4::translation(Vec3::new(cottage_x, mid_y, cottage_z - half_z))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, -gentle_rad)),
        colors.slate,
    );

    // ── Steep Alpine Shed (60° roof > 50° critical shedding angle) ───────
    let shed_x = 2.9;
    let shed_z = -1.4;
    let shed_w = 2.3;
    let shed_h = 1.45;
    let shed_d = 1.85;

    let shed_walls = scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(shed_x, shed_h * 0.5, shed_z))
            * Mat4::scale(Vec3::new(shed_w, shed_h, shed_d)),
        colors.pine.with_roughness(0.68),
    );
    let steep_rad = STEEP_ROOF_DEG.to_radians();
    let (ss, cs) = float::sin_cos(steep_rad);
    let steep_ridge = (shed_d * 0.5) * (ss / cs);
    let steep_gable_mesh = scene.add_mesh(gable_prism_mesh(shed_w, shed_d, steep_ridge));
    scene.add_node(
        steep_gable_mesh,
        Mat4::translation(Vec3::new(shed_x, shed_h, shed_z)),
        colors.pine.with_roughness(0.68),
    );

    let steep_len = (shed_d * 0.5 + 0.16) / cs;
    let steep_roof_mesh = scene.add_mesh(sloped_panel_mesh(shed_w + 0.34, steep_len, 0.09));
    let steep_half_z = 0.5 * steep_len * cs;
    let steep_mid_y = shed_h + steep_ridge - 0.5 * steep_len * ss + 0.04;

    let steep_south = scene.add_node(
        steep_roof_mesh,
        Mat4::translation(Vec3::new(shed_x, steep_mid_y, shed_z + steep_half_z))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, steep_rad)),
        colors.slate,
    );
    let steep_north = scene.add_node(
        steep_roof_mesh,
        Mat4::translation(Vec3::new(shed_x, steep_mid_y, shed_z - steep_half_z))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, -steep_rad)),
        colors.slate,
    );

    let eave_drift = scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(shed_x, 0.05, shed_z + shed_d * 0.5 + 0.30))
            * Mat4::scale(Vec3::new(2.7, 0.1, 0.7)),
        catalog_material("fresh-snow", Finish::Raw, 0.0, 2).with_roughness(0.82),
    );

    // ── Garden Fence (vertical posts bare, horizontal top rail snow-capped) ──
    let mut fence_posts = Vec::new();
    let fence_z = 2.65;
    for i in 0..7 {
        let px = -5.2 + i as f64 * 0.85;
        let post = scene.add_node(
            unit_box,
            Mat4::translation(Vec3::new(px, 0.52, fence_z))
                * Mat4::scale(Vec3::new(0.11, 1.04, 0.11)),
            colors.pine,
        );
        fence_posts.push(post);
    }
    let rail_lower = scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(-2.65, 0.42, fence_z))
            * Mat4::scale(Vec3::new(5.2, 0.10, 0.06)),
        colors.pine,
    );
    fence_posts.push(rail_lower);

    let fence_top_mesh = scene.add_mesh(sloped_panel_mesh(5.28, 0.16, 0.09));
    let fence_top = scene.add_node(
        fence_top_mesh,
        Mat4::translation(Vec3::new(-2.65, 1.03, fence_z)),
        colors.pine,
    );

    // ── Garden Pond (elliptical stone rim + dynamic water/Stefan ice surface) ─
    let pond_x = 2.1;
    let pond_z = 2.1;
    let rim_mesh = scene.add_mesh(pond_disc_mesh(2.35, 1.72, 32));
    scene.add_node(
        rim_mesh,
        Mat4::translation(Vec3::new(pond_x, 0.012, pond_z)),
        simbiguity_render::catalog_material("granite", simbiguity_render::Finish::Raw, 0.0, 3)
            .with_roughness(0.82),
    );
    let pond_mesh = scene.add_mesh(pond_disc_mesh(2.08, 1.48, 32));
    let pond_surface = scene.add_node(
        pond_mesh,
        Mat4::translation(Vec3::new(pond_x, 0.032, pond_z)),
        Material::textured(simbiguity_render::Maps::NONE, 0.08, 0.0),
    );

    // Ice-thickness gauge post at pond edge (dark timber post + cyan ice level column)
    scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(0.45, 0.42, 2.55)) * Mat4::scale(Vec3::new(0.08, 0.84, 0.08)),
        simbiguity_render::catalog_material("walnut", simbiguity_render::Finish::Raw, 0.0, 4)
            .with_roughness(0.7),
    );
    let pond_ice_bar = scene.add_node(
        unit_box,
        Mat4::translation(Vec3::new(0.45, 0.12, 2.55)) * Mat4::scale(Vec3::new(0.14, 0.14, 0.14)),
        simbiguity_render::catalog_material("ice", simbiguity_render::Finish::Raw, 0.0, 5)
            .with_transmission(0.0)
            .with_tint([0.46, 0.85, 1.0])
            .with_roughness(0.22),
    );

    SceneNodes {
        ground,
        roof_south,
        roof_north,
        wall_cottage,
        gable_cottage,
        fence_top,
        fence_posts,
        steep_south,
        steep_north,
        shed_walls,
        eave_drift,
        pond_surface,
        pond_ice_bar,
    }
}
