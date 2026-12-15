//! 3D scene setup (lighting, sky/seabed meshes, instanced agent sets and orbit
//! cameras) for each [`crate::SceneKind`].

use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Daylight, InstanceSet, Material, NodeId, OrbitCamera, Scene};

use crate::meshes;

/// Which collective-motion scene to build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SceneKind {
    /// 5 000 starlings wheeling at dusk with a diving/steerable falcon and weather wind.
    Murmuration = 0,
    /// 1 500 sardines schooling underwater, splitting around a predator and reef boulders.
    Sardines = 1,
    /// 400 Vicsek (1995) self-propelled particles with interactive noise η and live φ plot.
    Vicsek = 2,
    /// A single starling with 0 neighbours flying straight in a dusk sky.
    Single = 3,
}

impl SceneKind {
    /// Decodes a bridge integer into a [`SceneKind`].
    pub fn from_code(code: u32) -> Option<SceneKind> {
        match code {
            0 => Some(SceneKind::Murmuration),
            1 => Some(SceneKind::Sardines),
            2 => Some(SceneKind::Vicsek),
            3 => Some(SceneKind::Single),
            _ => None,
        }
    }

    /// URL slug for this scene.
    pub fn slug(self) -> &'static str {
        match self {
            SceneKind::Murmuration => "murmuration",
            SceneKind::Sardines => "sardines",
            SceneKind::Vicsek => "vicsek",
            SceneKind::Single => "single",
        }
    }

    /// Default agent count when the caller passes `0`.
    pub fn default_count(self) -> usize {
        match self {
            SceneKind::Murmuration => 5_000,
            SceneKind::Sardines => 1_500,
            SceneKind::Vicsek => 400,
            SceneKind::Single => 1,
        }
    }
}

/// Half-width of the rendered Vicsek square arena in world units.
pub(crate) const VICSEK_ARENA_HALF: f64 = 12.0;

/// Converts a Vicsek heading angle `[-π, π]` into a bright saturated RGB tint
/// so aligned flocks share one colour while disordered swarms form confetti.
pub(crate) fn angle_to_rgb(theta: f64) -> [f32; 4] {
    let h = ((theta + core::f64::consts::PI) / core::f64::consts::TAU).rem_euclid(1.0) * 6.0;
    let sector = h as i32;
    let f = (h - f64::from(sector)) as f32;
    let q = 1.0 - f;
    let (r, g, b) = match sector % 6 {
        0 => (1.0, 0.25 + 0.75 * f, 0.25),
        1 => (0.25 + 0.75 * q, 1.0, 0.25),
        2 => (0.25, 1.0, 0.25 + 0.75 * f),
        3 => (0.25, 0.25 + 0.75 * q, 1.0),
        4 => (0.25 + 0.75 * f, 0.25, 1.0),
        _ => (1.0, 0.25, 0.25 + 0.75 * q),
    };
    [r, g, b, 1.0]
}

/// Configures the dusk starling murmuration (or single starling) scene.
pub(crate) fn setup_dusk_scene(
    scene: &mut Scene,
    with_falcon: bool,
) -> (Option<NodeId>, OrbitCamera) {
    scene.clear = [0.14, 0.13, 0.28, 1.0];
    scene.set_daylight(&Daylight {
        sun_toward: Vec3::new(-0.55, 0.18, -0.82).normalize().unwrap_or(Vec3::Y),
        sun_lux: 16_000.0,
        sun_color: [1.0, 0.58, 0.26],
        ambient_lux: 4_500.0,
    });
    scene.ev100 = 13.3;

    let ground_mesh = scene.add_mesh(meshes::ground_quad_mesh(240.0, 0.0));
    scene.add_node(
        ground_mesh,
        Mat4::IDENTITY,
        simbiguity_render::catalog_material("soil", simbiguity_render::Finish::Raw, 0.5, 1)
            .with_tint([0.35, 0.55, 0.35])
            .with_roughness(0.96),
    );

    let low_band = scene.add_mesh(meshes::horizon_band_mesh(210.0, -4.0, 44.0, 40));
    scene.add_node(
        low_band,
        Mat4::IDENTITY,
        Material::unlit([0.92, 0.45, 0.20]),
    );
    let mid_band = scene.add_mesh(meshes::horizon_band_mesh(208.0, 43.0, 102.0, 40));
    scene.add_node(
        mid_band,
        Mat4::IDENTITY,
        Material::unlit([0.46, 0.24, 0.40]),
    );

    let bird_mesh = scene.add_mesh(meshes::bird_mesh());
    scene.add_instance_set(InstanceSet {
        mesh: bird_mesh,
        material: simbiguity_render::catalog_material(
            "linen",
            simbiguity_render::Finish::Raw,
            0.0,
            2,
        )
        .with_roughness(0.45)
        .with_metallic(0.12),
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    let pred_node = if with_falcon {
        let falcon_mesh = scene.add_mesh(meshes::falcon_mesh());
        Some(
            scene.add_node(
                falcon_mesh,
                Mat4::IDENTITY,
                simbiguity_render::catalog_material(
                    "lacquer",
                    simbiguity_render::Finish::Raw,
                    0.0,
                    3,
                )
                .with_tint([1.0, 0.32, 0.12])
                .with_roughness(0.35)
                .with_metallic(0.10),
            ),
        )
    } else {
        None
    };

    let camera = OrbitCamera {
        target: Vec3::new(0.0, 27.0, 0.0),
        yaw: 0.35,
        pitch: -0.05,
        distance: 78.0,
        fov_y: 48f64.to_radians(),
        near: 0.5,
        far: 600.0,
        min_pitch: -0.25,
        max_pitch: 1.35,
        min_distance: 8.0,
        max_distance: 190.0,
    };
    (pred_node, camera)
}

/// Configures the sunlit pelagic underwater scene for the sardine school.
pub(crate) fn setup_underwater_scene(scene: &mut Scene) -> (Option<NodeId>, OrbitCamera) {
    scene.clear = [0.02, 0.11, 0.22, 1.0];
    scene.set_daylight(&Daylight {
        sun_toward: Vec3::new(0.18, 0.94, 0.28).normalize().unwrap_or(Vec3::Y),
        sun_lux: 28_000.0,
        sun_color: [0.68, 0.92, 1.0],
        ambient_lux: 7_500.0,
    });
    scene.ev100 = 14.2;

    let seabed = scene.add_mesh(meshes::ground_quad_mesh(80.0, -10.0));
    scene.add_node(
        seabed,
        Mat4::IDENTITY,
        simbiguity_render::catalog_material("wet-sand", simbiguity_render::Finish::Raw, 1.0, 4)
            .with_tint([0.30, 0.65, 0.85])
            .with_roughness(0.92),
    );

    let rock = scene.add_mesh(meshes::boulder_mesh());
    for (idx, (pos, rad)) in [
        (Vec3::new(-6.0, -6.2, -3.0), 2.6),
        (Vec3::new(7.5, -6.5, 4.0), 2.3),
    ]
    .into_iter()
    .enumerate()
    {
        scene.add_node(
            rock,
            Mat4::translation(pos) * Mat4::scale(Vec3::new(rad, rad, rad)),
            simbiguity_render::catalog_material(
                "slate",
                simbiguity_render::Finish::Raw,
                1.0,
                5 + idx as u64,
            )
            .with_roughness(0.85),
        );
    }

    let fish_mesh = scene.add_mesh(meshes::fish_mesh());
    scene.add_instance_set(InstanceSet {
        mesh: fish_mesh,
        material: simbiguity_render::catalog_material(
            "silver",
            simbiguity_render::Finish::Polished,
            0.0,
            7,
        )
        .with_tint([0.84, 0.94, 1.0])
        .with_roughness(0.22)
        .with_metallic(0.55),
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    let shark_mesh = scene.add_mesh(meshes::shark_mesh());
    let pred_node = Some(
        scene.add_node(
            shark_mesh,
            Mat4::IDENTITY,
            simbiguity_render::catalog_material("lacquer", simbiguity_render::Finish::Raw, 0.0, 8)
                .with_tint([1.0, 0.32, 0.22])
                .with_roughness(0.28)
                .with_metallic(0.20),
        ),
    );

    let camera = OrbitCamera {
        target: Vec3::new(0.0, -1.0, 0.0),
        yaw: 0.42,
        pitch: 0.16,
        distance: 27.0,
        fov_y: 48f64.to_radians(),
        near: 0.2,
        far: 260.0,
        min_pitch: -0.35,
        max_pitch: 1.4,
        min_distance: 8.0,
        max_distance: 80.0,
    };
    (pred_node, camera)
}

/// Configures the top-down square periodic arena for the Vicsek phase-transition scene.
pub(crate) fn setup_vicsek_scene(scene: &mut Scene) -> OrbitCamera {
    scene.clear = [0.05, 0.07, 0.11, 1.0];
    scene.set_daylight(&Daylight {
        sun_toward: Vec3::new(0.0, 1.0, 0.12).normalize().unwrap_or(Vec3::Y),
        sun_lux: 24_000.0,
        sun_color: [1.0, 1.0, 1.0],
        ambient_lux: 10_000.0,
    });
    scene.ev100 = 14.3;

    let floor = scene.add_mesh(meshes::ground_quad_mesh(VICSEK_ARENA_HALF, 0.0));
    scene.add_node(
        floor,
        Mat4::IDENTITY,
        simbiguity_render::catalog_material("slate", simbiguity_render::Finish::Raw, 0.0, 9)
            .with_roughness(0.95),
    );

    let border = scene.add_mesh(meshes::arena_border_mesh(VICSEK_ARENA_HALF, 0.25));
    scene.add_node(border, Mat4::IDENTITY, Material::unlit([0.36, 0.42, 0.54]));

    let arrow = scene.add_mesh(meshes::chevron_mesh());
    scene.add_instance_set(InstanceSet {
        mesh: arrow,
        material: Material::textured(simbiguity_render::Maps::NONE, 0.4, 0.0),
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    OrbitCamera {
        target: Vec3::ZERO,
        yaw: 0.0,
        pitch: 1.46,
        distance: 33.5,
        fov_y: 44f64.to_radians(),
        near: 0.2,
        far: 200.0,
        min_pitch: 0.35,
        max_pitch: 1.54,
        min_distance: 12.0,
        max_distance: 70.0,
    }
}
