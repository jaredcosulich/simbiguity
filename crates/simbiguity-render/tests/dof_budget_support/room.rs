//! Static room enclosure, multi-depth props, and light rig for the 1080p
//! physical-camera depth of field and motion blur budget scene.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{LightSource, Material, MeshId, Scene};

/// Adds the matte-plaster room enclosure, oak floor, and bright window pane.
pub(super) fn add_room_shell(scene: &mut Scene, slab: MeshId) {
    let oak = Material::pbr([0.45, 0.30, 0.18], 0.55, 0.0);
    let plaster = Material::pbr([0.82, 0.80, 0.75], 0.90, 0.0);
    let sky_pane = Material::emissive([0.82, 0.90, 1.0], 1.0, 6_000.0);

    for (pos, scale, mat) in [
        (Vec3::new(0.0, -0.02, 0.0), Vec3::new(4.0, 0.04, 4.0), oak),
        (
            Vec3::new(0.0, 1.30, -2.0),
            Vec3::new(4.0, 2.60, 0.08),
            plaster,
        ),
        (
            Vec3::new(-2.0, 1.30, 0.0),
            Vec3::new(0.08, 2.60, 4.0),
            plaster,
        ),
        (
            Vec3::new(0.0, 2.62, 0.0),
            Vec3::new(4.0, 0.04, 4.0),
            plaster,
        ),
        (
            Vec3::new(-1.94, 1.45, -0.5),
            Vec3::new(0.04, 1.30, 1.20),
            sky_pane,
        ),
    ] {
        scene.add_node(slab, Mat4::translation(pos) * Mat4::scale(scale), mat);
    }
}

/// Adds foreground, midground, and background depth props so thin-lens DOF
/// exercises both near-field and far-field circle-of-confusion layers.
pub(super) fn add_depth_props(scene: &mut Scene, slab: MeshId, ball: MeshId) {
    let oak = Material::pbr([0.44, 0.28, 0.16], 0.45, 0.0);
    let ceramic_red = Material::pbr([0.76, 0.17, 0.14], 0.18, 0.0);
    let brass = Material::pbr([0.91, 0.78, 0.42], 0.22, 1.0);
    let plaster_ball = Material::pbr([0.84, 0.82, 0.78], 0.80, 0.0);
    let book_green = Material::pbr([0.18, 0.46, 0.32], 0.68, 0.0);
    let book_ochre = Material::pbr([0.78, 0.55, 0.16], 0.68, 0.0);
    let book_blue = Material::pbr([0.22, 0.32, 0.62], 0.68, 0.0);

    for (pos, scale, mat) in [
        (
            Vec3::new(0.32, 0.44, 0.85),
            Vec3::new(0.32, 0.88, 0.32),
            oak,
        ),
        (
            Vec3::new(0.20, 0.40, -1.40),
            Vec3::new(1.10, 0.80, 0.50),
            oak,
        ),
        (
            Vec3::new(-0.85, 1.48, -1.84),
            Vec3::new(0.85, 0.04, 0.24),
            oak,
        ),
        (
            Vec3::new(-1.12, 1.63, -1.84),
            Vec3::new(0.085, 0.26, 0.18),
            book_green,
        ),
        (
            Vec3::new(-0.98, 1.61, -1.84),
            Vec3::new(0.085, 0.22, 0.18),
            book_ochre,
        ),
        (
            Vec3::new(-0.84, 1.64, -1.84),
            Vec3::new(0.085, 0.28, 0.18),
            book_blue,
        ),
    ] {
        scene.add_node(slab, Mat4::translation(pos) * Mat4::scale(scale), mat);
    }

    for (pos, mat) in [
        (Vec3::new(0.32, 1.02, 0.85), ceramic_red),
        (Vec3::new(-0.05, 0.94, -1.40), brass),
        (Vec3::new(0.45, 0.94, -1.40), plaster_ball),
    ] {
        scene.add_node(ball, Mat4::translation(pos), mat);
    }
}

/// Adds the hanging 60 W tungsten bulb and the directional daylight spot light.
pub(super) fn add_room_lights(scene: &mut Scene, bulb_mesh: MeshId) {
    let bulb_pos = Vec3::new(0.3, 2.1, -0.5);
    scene.add_node(
        bulb_mesh,
        Mat4::translation(bulb_pos),
        Material::emissive([1.0, 0.80, 0.58], 0.30, 12_665.0),
    );
    scene.lights.push(LightSource::Point {
        position: bulb_pos,
        lumens: 800.0,
        range: f64::INFINITY,
        color: [1.0, 0.80, 0.58],
    });
    let sun_pos = Vec3::new(-2.6, 2.9, -0.5);
    let sun_dir = (Vec3::new(-0.3, 0.0, -0.2) - sun_pos)
        .normalize()
        .unwrap_or(Vec3::new(0.6, -0.8, 0.0));
    scene.lights.push(LightSource::Spot {
        position: sun_pos,
        direction: sun_dir,
        lumens: 85_000.0,
        inner: 11f64.to_radians(),
        outer: 16f64.to_radians(),
        range: f64::INFINITY,
        color: [1.0, 0.96, 0.90],
    });
}
