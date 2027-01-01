//! 3D studio scene, basin/tank enclosures, and camera framing for
//! [`crate::surface_view::LiquidSurfaceView`].

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Mesh, MeshId, OrbitCamera, Scene,
};

use crate::pool::PoolKind;
use crate::surface_view::{DRAIN_HOLE_CELLS, DRAIN_WALL_FRAC, POND_DEPTH_FRAC, SURFACE_CELL};

/// Adds an axis-aligned box in liquid coordinates (`[0..size]`) shifted into the
/// centred world frame (`water_origin`).
#[inline(never)]
fn add_tank_box(
    scene: &mut Scene,
    water_origin: Vec3,
    lo: [f64; 3],
    hi: [f64; 3],
    material: Material,
) {
    let ext = Vec3::new(
        (hi[0] - lo[0]).max(1e-4),
        (hi[1] - lo[1]).max(1e-4),
        (hi[2] - lo[2]).max(1e-4),
    );
    let mid = Vec3::new(
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    );
    let mesh = scene.add_mesh(Mesh::cuboid(ext));
    scene.add_node(mesh, Mat4::translation(water_origin + mid), material);
}

/// Adds the static studio table, basin/tank enclosure walls, and spout geometry
/// matching `kind`.
#[inline(never)]
fn add_enclosure(scene: &mut Scene, kind: PoolKind, size: [f64; 3], water_origin: Vec3) {
    let table = scene.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.15, 0.04, 0.9), 0.004, 2));
    scene.add_node(
        table,
        Mat4::translation(Vec3::new(0.0, -0.02, 0.0)),
        catalog_material("oak", Finish::Raw, 0.0, 1).with_roughness(0.65),
    );

    let mut floor_stone = catalog_material("slate", Finish::Raw, 0.0, 3).with_roughness(0.8);
    floor_stone.color = [0.48, 0.50, 0.52];
    let wall_stone = catalog_material("slate", Finish::Raw, 0.0, 4).with_roughness(0.68);
    let floor = SURFACE_CELL;
    let rim = 0.018;

    match kind {
        PoolKind::Fill => {
            add_tank_box(
                scene,
                water_origin,
                [0.0, 0.0, 0.0],
                [size[0], floor, size[2]],
                floor_stone,
            );
            let h = size[1] * 0.55;
            add_tank_box(
                scene,
                water_origin,
                [-rim, 0.0, -rim],
                [size[0] + rim, h, 0.0],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [-rim, 0.0, 0.0],
                [0.0, h, size[2] + rim],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [size[0], 0.0, 0.0],
                [size[0] + rim, h * 0.55, size[2] + rim],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [-rim, 0.0, size[2]],
                [size[0] + rim, floor + 0.045, size[2] + rim],
                wall_stone,
            );
            let steel = catalog_material("steel", Finish::Polished, 0.0, 5).with_roughness(0.28);
            let pipe = scene.add_mesh(Mesh::bevelled_cylinder(0.022, 0.11, 0.003, 20, 2));
            scene.add_node(
                pipe,
                Mat4::translation(Vec3::new(0.0, size[1] * 0.91, 0.0)),
                steel,
            );
            add_tank_box(
                scene,
                water_origin,
                [size[0] * 0.5 - 0.018, size[1] * 0.94, -rim],
                [size[0] * 0.5 + 0.018, size[1] * 1.0, size[2] * 0.5 + 0.018],
                steel,
            );
        }
        PoolKind::Drain => {
            let wall_x = size[0] * DRAIN_WALL_FRAC;
            let hole_h = SURFACE_CELL * DRAIN_HOLE_CELLS;
            add_tank_box(
                scene,
                water_origin,
                [0.0, 0.0, 0.0],
                [wall_x + SURFACE_CELL, floor, size[2]],
                floor_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [wall_x + SURFACE_CELL, 0.0, 0.0],
                [size[0], 0.016, size[2]],
                floor_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [wall_x, floor + hole_h, 0.0],
                [wall_x + SURFACE_CELL, size[1] * 0.95, size[2]],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [-rim, 0.0, -rim],
                [size[0] + rim, size[1] * 0.95, 0.0],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [-rim, 0.0, 0.0],
                [0.0, size[1] * 0.95, size[2] + rim],
                wall_stone,
            );
        }
        PoolKind::Ripple => {
            add_tank_box(
                scene,
                water_origin,
                [0.0, -0.012, 0.0],
                [size[0], 0.0, size[2]],
                floor_stone,
            );
            let h = size[1] * 0.62;
            let front_h = size[1] * (POND_DEPTH_FRAC + 0.09);
            add_tank_box(
                scene,
                water_origin,
                [-rim, -0.012, -rim],
                [size[0] + rim, h, 0.0],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [-rim, -0.012, 0.0],
                [0.0, h, size[2] + rim],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [size[0], -0.012, 0.0],
                [size[0] + rim, front_h, size[2] + rim],
                wall_stone,
            );
            add_tank_box(
                scene,
                water_origin,
                [-rim, -0.012, size[2]],
                [size[0] + rim, front_h, size[2] + rim],
                wall_stone,
            );
        }
    }
}

/// Builds the 3D render scene with studio lighting, enclosure meshes, and the
/// variable-topology water mesh.
#[inline(never)]
pub(crate) fn build_surface_scene(kind: PoolKind, size: [f64; 3]) -> (Scene, MeshId) {
    let mut scene = Scene::new();
    scene.clear = [0.09, 0.12, 0.16, 1.0];
    scene.ev100 = 4.2;
    scene.ambient_lux = 32.0;
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.55, 1.15, 0.65),
        lumens: 1700.0,
        range: 8.0,
        color: [1.0, 0.97, 0.92],
    });
    scene.lights.push(LightSource::Point {
        position: Vec3::new(-0.6, 0.95, -0.45),
        lumens: 800.0,
        range: 8.0,
        color: [0.76, 0.9, 1.0],
    });

    let water_origin = Vec3::new(-size[0] * 0.5, 0.0, -size[2] * 0.5);
    add_enclosure(&mut scene, kind, size, water_origin);

    let water_mesh = scene.add_mesh(Mesh::default());
    scene.variable_meshes.push(water_mesh);
    // `simbiguity-fluids-wasm` builds `simbiguity-render` without the heavy
    // screen-space transmission pass, so shade the water as glossy translucent
    // PBR with dielectric Fresnel specular and clear ocean-blue tint.
    let mut water_mat = catalog_material("water", Finish::Polished, 0.0, 2);
    water_mat.transmission = 0.0;
    water_mat.color = [0.11, 0.52, 0.82];
    water_mat.roughness = 0.12;
    water_mat.alpha = 0.88;
    water_mat.metallic = 0.0;
    scene.add_node(water_mesh, Mat4::translation(water_origin), water_mat);
    Look::realistic().apply_to_scene(&mut scene);
    (scene, water_mesh)
}

/// Constructs the default orbiting camera framing a tank of `height` metres.
#[inline(never)]
pub(crate) fn default_surface_camera(kind: PoolKind, height: f64) -> OrbitCamera {
    let (yaw, pitch, distance) = match kind {
        PoolKind::Drain => (0.40, 0.48, 1.14),
        PoolKind::Ripple => (0.55, 0.62, 1.02),
        PoolKind::Fill => (0.52, 0.44, 1.08),
    };
    OrbitCamera {
        target: Vec3::new(0.0, height * 0.35, 0.0),
        yaw,
        pitch,
        distance,
        min_distance: 0.5,
        max_distance: 3.0,
        min_pitch: 0.05,
        max_pitch: 1.35,
        ..OrbitCamera::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each liquid scene kind builds studio lights, enclosure meshes, a
    /// registered variable-topology water mesh, and a framing orbit camera.
    #[test]
    fn surface_scene_builds_enclosure_and_water_mesh_for_every_kind() {
        let size = [0.48, 0.40, 0.48];
        for kind in [PoolKind::Fill, PoolKind::Drain, PoolKind::Ripple] {
            let (scene, water_id) = build_surface_scene(kind, size);
            assert!(scene.meshes.len() >= 6, "{kind:?} enclosure + water meshes");
            assert!(scene.variable_meshes.contains(&water_id));
            assert_eq!(scene.lights.len(), 2);
            let cam = default_surface_camera(kind, size[1]);
            assert!(cam.distance >= cam.min_distance && cam.distance <= cam.max_distance);
        }
    }
}
