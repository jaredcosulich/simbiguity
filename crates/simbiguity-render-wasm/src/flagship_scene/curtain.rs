//! Brass curtain rail, wall brackets and dynamic XPBD linen curtain for the
//! flagship period room.

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::{Cloth, ClothMaterial, Collider};
use simbiguity_render::{MaterialCache, Mesh, MeshId, Scene};

use super::layout::{add_cloth_mesh, resolve_prop_material};
use super::CLOTH_DT;

/// Places the brass curtain rail, wall brackets and dynamic XPBD linen curtain.
#[inline(never)]
pub(super) fn place_curtain_and_rail(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    seed: u64,
) -> (Option<Cloth>, Option<MeshId>) {
    let rail_mesh = scene.add_mesh(Mesh::from_trimesh(
        &TriMesh::cylinder(0.014, 1.92, 12).transformed(&Transform {
            position: Vec3::new(2.24, 2.52, -0.15),
            rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        }),
    ));
    let brass_mat = resolve_prop_material(
        cache,
        scene,
        "brass",
        Finish::Polished,
        [1.0; 3],
        seed + 97,
        0.0,
        false,
        false,
    );
    scene.add_node(rail_mesh, Mat4::IDENTITY, brass_mat);
    for bz in [-1.05, 0.75] {
        let bracket = scene.add_mesh(Mesh::from_trimesh(
            &TriMesh::rounded_cuboid(Vec3::new(0.18, 0.032, 0.032), 0.004, 2)
                .transformed(&Transform::from_position(Vec3::new(2.32, 2.52, bz))),
        ));
        scene.add_node(bracket, Mat4::IDENTITY, brass_mat);
    }

    let cloth = build_curtain();
    let cloth_mesh = cloth.as_ref().map(|c| {
        let curtain_mat = resolve_prop_material(
            cache,
            scene,
            "linen",
            Finish::Raw,
            [0.84, 0.80, 0.72],
            seed + 103,
            0.0,
            true,
            false,
        );
        add_cloth_mesh(scene, c, curtain_mat)
    });
    (cloth, cloth_mesh)
}

/// Builds the cloth curtain hanging beside the window on the east wall (`x = +2.4`).
fn build_curtain() -> Option<Cloth> {
    let (cols, rows) = (14, 22);
    let mut c = Cloth::grid(
        Vec3::new(2.24, 2.52, 0.18),
        Vec3::new(0.0, 0.0, 0.74),
        Vec3::new(0.0, -1.95, 0.0),
        cols,
        rows,
        0.85,
        ClothMaterial::default(),
    )
    .ok()?;
    for i in 0..=cols {
        let p = c.index(i, 0);
        let _ = c.pin(p);
    }
    c.drag_coefficient = 1.25;
    c.damping = 0.35;
    c.colliders.push(Collider::Plane {
        normal: Vec3::new(-1.0, 0.0, 0.0),
        offset: -2.34,
    });
    c.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.01,
    });
    c.wind = Vec3::new(-1.2, 0.0, 0.35);
    for _ in 0..18 {
        let _ = c.step(CLOTH_DT, Vec3::new(0.0, -9.81, 0.0));
    }
    Some(c)
}
