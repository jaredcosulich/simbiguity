//! GPU-skinned rig posing driven directly by `Animal::bone_local_transforms_with_ground`
//! and chase camera focus calculation.

use simbiguity_core::Simulation;
use simbiguity_locomotion::{Animal, BodyPlan, Species};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{BonePalette, OrbitCamera, Scene};

use crate::body_meshes::AnimalRig;
use crate::paddock_terrain::paddock_ground_at;

/// Computes the world-space camera focus target above the ground at `com`.
pub(crate) fn camera_focus_point(
    plan: &BodyPlan,
    com: Vec3,
    terrain_kind: u32,
    lateral_on: bool,
) -> Vec3 {
    let gy = paddock_ground_at(terrain_kind, lateral_on, com.x, com.z);
    let lift = match plan.species {
        Species::Human => 0.96,
        Species::Horse => 1.12,
        Species::Dog => 0.42,
        Species::Cat => 0.24,
    };
    Vec3::new(com.x, gy + lift, com.z)
}

/// Builds the default side 3/4 `OrbitCamera` framed for `species`.
pub(crate) fn default_camera_for(species: Species, target: Vec3) -> OrbitCamera {
    let distance = match species {
        Species::Horse => 4.8,
        Species::Human => 3.3,
        Species::Dog => 2.1,
        Species::Cat => 1.5,
    };
    OrbitCamera {
        target,
        yaw: 0.32,
        pitch: 0.16,
        distance,
        fov_y: 44f64.to_radians(),
        near: 0.08,
        far: 120.0,
        ..OrbitCamera::default()
    }
}

/// Updates the GPU skinning [`BonePalette`] and COM root transform on every
/// skinned mesh node of `rig` directly from `animal`'s authoritative physics
/// segment transforms.
pub(crate) fn pose_animal_rig(
    scene: &mut Scene,
    rig: &mut AnimalRig,
    animal: &Animal,
    terrain_kind: u32,
    lateral_on: bool,
) {
    let com = <Animal as Simulation>::state(animal).position;
    let live_local = animal.bone_local_transforms_with_ground(|x, z| {
        paddock_ground_at(terrain_kind, lateral_on, x, z)
    });
    let palette = BonePalette::from_world_and_inv_bind(&live_local, &rig.inv_bind_transforms);
    scene.set_bone_palette(rig.palette_id, palette);

    let root_xform = Mat4::translation(com);
    for &nid in &rig.nodes {
        scene.nodes[nid.0].transform = root_xform;
    }
    rig.live_local_transforms = live_local;
}
