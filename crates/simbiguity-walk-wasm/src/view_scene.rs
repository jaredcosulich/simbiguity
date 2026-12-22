//! Scene assembly, triplanar catalog material resolution and body-pose helpers
//! for [`crate::view::WalkView`].

use std::vec::Vec;

use simbiguity_materials::Finish;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::{
    CharacterController, CharacterSettings, MeshCollider, PhysicsError, RigidBody, Shape,
    StaticBody, World,
};
use simbiguity_render::{
    AutoExposure, LightSource, Look, Material, MaterialCache, Mesh, NodeId, Scene,
};

use crate::props::{piece_material, props};
use crate::view::GRAVITY;
use crate::walk_level::{level, START};

/// Initialized render scene, physics world and handles returned by
/// [`build_walk_scene`].
pub(crate) struct WalkSceneParts {
    pub colliders: Vec<MeshCollider>,
    pub labels: Vec<&'static str>,
    pub player: CharacterController,
    pub world: World,
    pub prop_labels: Vec<&'static str>,
    pub ramp: usize,
    pub scene: Scene,
    pub materials: MaterialCache,
    pub nodes: Vec<NodeId>,
    pub colors: Vec<[f32; 3]>,
    pub prop_nodes: Vec<NodeId>,
    pub prop_colors: Vec<[f32; 3]>,
    pub look: Look,
}

/// Textured, world-space triplanar catalog material for a level piece.
/// Floor and perimeter walls render as dressed sandstone courtyard stone
/// while keeping the underlying physics friction table unchanged.
pub(crate) fn piece_catalog_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    label: &str,
    wetness: f64,
    seed: u64,
) -> Material {
    let mat = if label == "Floor" || label == "Wall" {
        cache.material_triplanar(scene, "sandstone", Finish::Raw, wetness, seed)
    } else {
        let id = piece_material(label);
        cache.material_triplanar(scene, id, Finish::Raw, wetness, seed)
    };
    let mat = mat.unwrap_or_else(|_| {
        simbiguity_render::catalog_material("concrete", Finish::Raw, wetness, seed)
    });
    if wetness <= 0.0 {
        mat.with_clearcoat(0.0, 0.0)
    } else {
        mat
    }
}

/// Textured catalog material for a loose prop (pine/oak crates, linen/leather books).
pub(crate) fn prop_catalog_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    id: &str,
    tint: [f32; 3],
    seed: u64,
) -> Material {
    let base = cache
        .material(scene, id, Finish::Raw, 0.0, seed)
        .unwrap_or_else(|_| simbiguity_render::catalog_material("pine", Finish::Raw, 0.0, seed));
    base.with_tint(tint)
}

/// Builds the complete sandstone courtyard + study-alcove scene and matching
/// physics world for [`crate::view::WalkView`].
pub(crate) fn build_walk_scene() -> Result<WalkSceneParts, PhysicsError> {
    let mut scene = Scene::new();
    scene.clear = [0.35, 0.52, 0.82, 1.0];
    scene.ev100 = 9.0;
    scene.ambient_lux = 350.0;
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.45, 0.78, 0.43).normalize().unwrap_or(Vec3::Y),
        lux: 4_500.0,
        color: [1.0, 0.96, 0.88],
    });
    scene.lights.push(LightSource::Point {
        position: Vec3::new(-2.0, 2.8, 3.0),
        lumens: 2_200.0,
        range: 14.0,
        color: [1.0, 0.88, 0.70],
    });
    let mut materials = MaterialCache::new(simbiguity_render::PREVIEW_TEXTURE_SIZE);
    let mut colliders = Vec::new();
    let mut labels = Vec::new();
    let mut nodes = Vec::new();
    let mut colors = Vec::new();
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -GRAVITY, 0.0);
    let mut ramp = 0;
    for (idx, piece) in level().into_iter().enumerate() {
        let draw_mesh = if piece.label.starts_with("Crate (") {
            let b = piece.mesh.bounds();
            let size = b.max - b.min;
            let centre = (b.min + b.max) * 0.5;
            let rounded = simbiguity_geometry::TriMesh::rounded_cuboid(size, 0.008, 4)
                .transformed(&simbiguity_geometry::Transform::from_position(centre));
            Mesh::from_trimesh(&rounded)
        } else {
            Mesh::from_trimesh(&piece.mesh)
        };
        let mesh = scene.add_mesh(draw_mesh);
        let mat =
            piece_catalog_material(&mut materials, &mut scene, piece.label, 0.0, idx as u64 + 1);
        let base_color = mat.color;
        nodes.push(scene.add_node(mesh, Mat4::IDENTITY, mat));
        colors.push(base_color);
        labels.push(piece.label);
        let collider = MeshCollider::new(piece.mesh)?;
        if piece.label.starts_with("Ramp (") {
            ramp = colliders.len();
        }
        world
            .statics
            .push(StaticBody::new(collider.clone()).made_of(
                piece_material(piece.label),
                Finish::Raw,
                0.0,
            )?);
        colliders.push(collider);
    }
    let player = CharacterController::new(START, CharacterSettings::default())?;
    world.bodies.push(RigidBody::new_kinematic(
        player_shape(&player),
        player_centre(&player),
    )?);

    let cube = scene.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.012, 4));
    let mut prop_labels = Vec::new();
    let mut prop_nodes = Vec::new();
    let mut prop_colors = Vec::new();
    for p in props()? {
        prop_labels.push(p.label);
        let mat = prop_catalog_material(&mut materials, &mut scene, p.material, p.color, p.seed);
        prop_colors.push(mat.color);
        prop_nodes.push(scene.add_node(
            cube,
            body_transform(&p.body, p.body.position, p.body.orientation),
            mat,
        ));
        world.bodies.push(p.body);
    }
    let look = Look::realistic().with_auto_exposure(AutoExposure::from_ev100(scene.ev100));
    look.apply_to_scene(&mut scene);

    Ok(WalkSceneParts {
        colliders,
        labels,
        player,
        world,
        prop_labels,
        ramp,
        scene,
        materials,
        nodes,
        colors,
        prop_nodes,
        prop_colors,
        look,
    })
}

/// The walker's capsule as a rigid-body shape.
pub(crate) fn player_shape(p: &CharacterController) -> Shape {
    let c = p.capsule();
    Shape::Capsule {
        half_height: (c.b - c.a).length() * 0.5,
        r: c.radius,
    }
}

/// The middle of the walker's capsule.
pub(crate) fn player_centre(p: &CharacterController) -> Vec3 {
    let c = p.capsule();
    (c.a + c.b) * 0.5
}

/// Every body's position and orientation.
pub(crate) fn poses(world: &World) -> Vec<(Vec3, Quat)> {
    world
        .bodies
        .iter()
        .map(|b| (b.position, b.orientation))
        .collect()
}

/// The unit cube's transform to draw `b` at `pos`, turned `rot`.
pub(crate) fn body_transform(b: &RigidBody, pos: Vec3, rot: Quat) -> Mat4 {
    Mat4::translation(pos) * Mat4::rotation(rot) * Mat4::scale(b.shape.half_extents() * 2.0)
}
