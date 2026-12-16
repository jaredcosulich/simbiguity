//! Per-scene studio builders (`Bubble`, `Catenoid`, `Plateau`, `Foam`) and
//! shared studio lighting setup for [`crate::scene::FilmsView`].

use std::string::String;
use std::vec;
use std::vec::Vec;

use simbiguity_colour::metals::SOAP_FILM_IOR;
use simbiguity_films::{DrainageParams, DrainingFilm, FilmsError, Foam2d, SoapMesh};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::catalog_material::{catalog_material, Finish};
use simbiguity_render::{
    Instances, LightSource, Look, Maps, Material, Mesh, MeshId, NodeId, Scene, TextureId,
};
use simbiguity_texture::noise::Noise;

use crate::geometry::{
    build_catenoid_apparatus_mesh, build_hele_shaw_plate_mesh, build_plateau_borders_mesh,
    build_soap_mesh_render, build_tetra_wire_mesh, build_wire_ring_mesh,
};
use crate::presets::{
    SceneKind, BUBBLE_CENTER_Y, BUBBLE_MAX_THICKNESS_NM, BUBBLE_RADIUS_M, BUBBLE_VISUAL_RADIUS,
    CATENOID_CENTER_Y, CATENOID_DEFAULT_RATIO, CATENOID_RING_RADIUS, FOAM_INITIAL_CELLS,
    TETRA_CENTER_Y, TETRA_EDGE_LEN,
};
use crate::readouts::build_newton_strip_json;
use crate::textures::{
    bake_bubble_thickness_map, bake_foam_texture, bake_soap_lut, create_foam_texture,
    create_thickness_texture,
};

/// Bundle of initialised simulation models and dynamic render handles for one
/// [`SceneKind`].
#[derive(Default)]
pub(crate) struct SceneAssets {
    pub film: Option<DrainingFilm>,
    pub catenoid: Option<SoapMesh>,
    pub plateau: Option<SoapMesh>,
    pub foam: Option<Foam2d>,
    pub foam_history: Vec<(f64, f64)>,
    pub newton_strip_json: String,
    pub thickness_tex: Option<TextureId>,
    pub foam_tex: Option<TextureId>,
    pub bubble_node: Option<NodeId>,
    pub droplet_inst_idx: Option<usize>,
    pub catenoid_film_mesh: Option<MeshId>,
    pub catenoid_rings_mesh: Option<MeshId>,
    pub plateau_film_mesh: Option<MeshId>,
    pub plateau_borders_mesh: Option<MeshId>,
}

/// Constructs the dark studio backdrop, slate floor, and three-point softbox
/// lighting shared across all four soap-film scenes.
pub(crate) fn build_studio_base(ev100: f64, ambient_lux: f64) -> Scene {
    let mut s = Scene::new();
    Look::realistic().apply_to_scene(&mut s);
    s.ev100 = ev100;
    s.ambient_lux = ambient_lux;
    s.clear = [0.012, 0.016, 0.024, 1.0];

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let floor = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.10, 0.12, 0.16])
        .with_roughness(0.78);
    let wall = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.04, 0.05, 0.08])
        .with_roughness(0.95);

    let place = |p: Vec3, sz: Vec3| Mat4::translation(p) * Mat4::scale(sz);
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.02, 0.0), Vec3::new(6.0, 0.04, 6.0)),
        floor,
    );
    s.add_node(
        slab,
        place(Vec3::new(0.0, 1.8, -1.8), Vec3::new(7.0, 3.6, 0.04)),
        wall,
    );

    let key_dir = Vec3::new(-0.55, 0.72, 0.42).normalize().unwrap_or(Vec3::Y);
    let fill_dir = Vec3::new(0.62, 0.56, 0.55).normalize().unwrap_or(Vec3::Y);
    let rim_dir = Vec3::new(0.05, 0.48, -0.88).normalize().unwrap_or(Vec3::Y);
    s.lights.push(LightSource::Sun {
        direction: key_dir,
        color: [1.0, 0.99, 0.97],
        lux: 520.0,
    });
    s.lights.push(LightSource::Sun {
        direction: fill_dir,
        color: [0.95, 0.98, 1.0],
        lux: 340.0,
    });
    s.lights.push(LightSource::Sun {
        direction: rim_dir,
        color: [0.98, 0.96, 1.0],
        lux: 260.0,
    });
    s
}

/// Populates `scene` with only the active [`SceneKind`]'s physics model,
/// meshes, materials, and procedural textures.
pub(crate) fn init_scene_assets(
    kind: SceneKind,
    seed: u64,
    noise: &Noise,
    scene: &mut Scene,
) -> Result<SceneAssets, FilmsError> {
    match kind {
        SceneKind::Bubble => init_bubble_scene(seed, noise, scene),
        SceneKind::Catenoid => init_catenoid_scene(scene),
        SceneKind::Plateau => init_plateau_scene(scene),
        SceneKind::Foam => init_foam_scene(seed, scene),
    }
}

fn init_bubble_scene(
    seed: u64,
    noise: &Noise,
    scene: &mut Scene,
) -> Result<SceneAssets, FilmsError> {
    let f = DrainingFilm::new(DrainageParams::studio_bubble(BUBBLE_RADIUS_M), seed)?;
    let soap_lut = scene.add_texture(bake_soap_lut());
    let mut t_tex = create_thickness_texture();
    bake_bubble_thickness_map(&f, noise, 0.0, &mut t_tex);
    let t_id = scene.add_texture(t_tex);
    let newton_strip_json = build_newton_strip_json();

    let wand_mesh = scene.add_mesh(build_wire_ring_mesh(0.18, 0.04, 0.009));
    let chrome = catalog_material("chromium", Finish::Polished, 0.0, 0).with_roughness(0.16);
    scene.add_node(wand_mesh, Mat4::IDENTITY, chrome);

    let bubble_mesh = scene.add_mesh(Mesh::sphere(BUBBLE_VISUAL_RADIUS, 32, 48));
    let soap_mat = catalog_material("soap", Finish::Raw, 0.0, 2)
        .with_tint([0.0, 0.0, 0.0])
        .with_roughness(0.035)
        .with_metallic(1.0)
        .with_ior(1.0)
        .with_alpha(0.76)
        .with_thin_film(
            soap_lut,
            400.0,
            SOAP_FILM_IOR as f32,
            BUBBLE_MAX_THICKNESS_NM as f32,
        )
        .with_film_thickness_map(t_id);
    let node = scene.add_node(
        bubble_mesh,
        Mat4::translation(Vec3::new(0.0, BUBBLE_CENTER_Y, 0.0)),
        soap_mat,
    );

    let drop_mesh = scene.add_mesh(Mesh::sphere(0.011, 8, 10));
    let drop_mat = catalog_material("soap", Finish::Raw, 0.0, 0)
        .with_tint([0.85, 0.92, 1.0])
        .with_roughness(0.08)
        .with_emissive(0.35);
    let idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: drop_mesh,
        material: drop_mat,
        scale: 1.0,
        offsets: Vec::new(),
    });

    Ok(SceneAssets {
        film: Some(f),
        newton_strip_json,
        thickness_tex: Some(t_id),
        bubble_node: Some(node),
        droplet_inst_idx: Some(idx),
        ..SceneAssets::default()
    })
}

fn init_catenoid_scene(scene: &mut Scene) -> Result<SceneAssets, FilmsError> {
    let sep = CATENOID_RING_RADIUS * CATENOID_DEFAULT_RATIO;
    let mut cat = SoapMesh::catenoid_between_rings(CATENOID_RING_RADIUS, sep, (48, 24))?;
    cat.relax(360);

    let soap_lut = scene.add_texture(bake_soap_lut());
    let rings_mesh = scene.add_mesh(build_catenoid_apparatus_mesh(
        CATENOID_RING_RADIUS,
        sep,
        CATENOID_CENTER_Y,
    ));
    let film_mesh = scene.add_mesh(build_soap_mesh_render(
        &cat,
        CATENOID_CENTER_Y,
        true,
        CATENOID_RING_RADIUS * 1.4,
    ));
    scene.dynamic_meshes.push(rings_mesh);
    scene.dynamic_meshes.push(film_mesh);

    let chrome = catalog_material("chromium", Finish::Polished, 0.0, 0).with_roughness(0.16);
    scene.add_node(rings_mesh, Mat4::IDENTITY, chrome);

    let film_mat = catalog_material("soap", Finish::Raw, 0.0, 2)
        .with_tint([0.0, 0.0, 0.0])
        .with_roughness(0.04)
        .with_metallic(1.0)
        .with_ior(1.0)
        .with_alpha(0.74)
        .with_thin_film(
            soap_lut,
            360.0,
            SOAP_FILM_IOR as f32,
            BUBBLE_MAX_THICKNESS_NM as f32,
        )
        .with_film_variation(220.0);
    scene.add_node(film_mesh, Mat4::IDENTITY, film_mat);

    Ok(SceneAssets {
        catenoid: Some(cat),
        catenoid_film_mesh: Some(film_mesh),
        catenoid_rings_mesh: Some(rings_mesh),
        ..SceneAssets::default()
    })
}

fn init_plateau_scene(scene: &mut Scene) -> Result<SceneAssets, FilmsError> {
    let mut plat = SoapMesh::tetrahedral_frame(TETRA_EDGE_LEN)?;
    plat.relax(480);

    let soap_lut = scene.add_texture(bake_soap_lut());
    let mut plateau_borders_mesh = None;
    if let Some((corners, center, lines)) = plat.tetrahedral_frame_geometry() {
        let wire_mesh = scene.add_mesh(build_tetra_wire_mesh(corners, TETRA_CENTER_Y, 0.011));
        let chrome = catalog_material("chromium", Finish::Polished, 0.0, 0).with_roughness(0.18);
        scene.add_node(wire_mesh, Mat4::IDENTITY, chrome);

        let border_mesh =
            scene.add_mesh(build_plateau_borders_mesh(&lines, TETRA_CENTER_Y, 0.0055));
        scene.dynamic_meshes.push(border_mesh);
        let border_mat = catalog_material("soap", Finish::Raw, 0.0, 0)
            .with_tint([0.82, 0.95, 1.0])
            .with_roughness(0.12)
            .with_emissive(0.45);
        scene.add_node(border_mesh, Mat4::IDENTITY, border_mat);
        plateau_borders_mesh = Some(border_mesh);

        let bead = scene.add_mesh(Mesh::sphere(0.015, 12, 16));
        let bead_mat = Material::unlit([0.96, 0.98, 1.0]).with_emissive(1.2);
        scene.add_node(
            bead,
            Mat4::translation(Vec3::new(center.x, center.y + TETRA_CENTER_Y, center.z)),
            bead_mat,
        );
    }

    let film_mesh = scene.add_mesh(build_soap_mesh_render(
        &plat,
        TETRA_CENTER_Y,
        false,
        TETRA_EDGE_LEN,
    ));
    scene.dynamic_meshes.push(film_mesh);
    let film_mat = catalog_material("soap", Finish::Raw, 0.0, 2)
        .with_tint([0.0, 0.0, 0.0])
        .with_roughness(0.045)
        .with_metallic(1.0)
        .with_ior(1.0)
        .with_alpha(0.68)
        .with_thin_film(
            soap_lut,
            290.0,
            SOAP_FILM_IOR as f32,
            BUBBLE_MAX_THICKNESS_NM as f32,
        )
        .with_film_variation(180.0);
    scene.add_node(film_mesh, Mat4::IDENTITY, film_mat);

    Ok(SceneAssets {
        plateau: Some(plat),
        plateau_film_mesh: Some(film_mesh),
        plateau_borders_mesh,
        ..SceneAssets::default()
    })
}

fn init_foam_scene(seed: u64, scene: &mut Scene) -> Result<SceneAssets, FilmsError> {
    let fm = Foam2d::voronoi(FOAM_INITIAL_CELLS, seed)?;
    let foam_history = vec![(0.0, fm.mean_area())];
    let mut f_tex = create_foam_texture();
    bake_foam_texture(&fm, &mut f_tex);
    let f_id = scene.add_texture(f_tex);

    let bezel = scene.add_mesh(Mesh::cuboid(Vec3::new(1.04, 0.035, 1.04)));
    let bezel_mat = catalog_material("brushed-steel", Finish::Raw, 0.0, 0)
        .with_tint([0.14, 0.16, 0.20])
        .with_roughness(0.32);
    scene.add_node(
        bezel,
        Mat4::translation(Vec3::new(0.0, 0.018, 0.0)),
        bezel_mat,
    );

    let plate = scene.add_mesh(build_hele_shaw_plate_mesh(0.49, 0.038));
    let maps = Maps {
        albedo: Some(f_id),
        ..Maps::NONE
    };
    let plate_mat = Material::textured(maps, 0.58, 0.0).with_emissive(0.24);
    scene.add_node(plate, Mat4::IDENTITY, plate_mat);

    Ok(SceneAssets {
        foam: Some(fm),
        foam_history,
        foam_tex: Some(f_id),
        ..SceneAssets::default()
    })
}
