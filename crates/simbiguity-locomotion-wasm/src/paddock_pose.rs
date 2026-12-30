//! GPU-skinned rig posing driven directly by `Animal::bone_local_transforms_with_ground`
//! and chase camera focus calculation.

use simbiguity_anim::Spring;
use simbiguity_core::Simulation;
use simbiguity_locomotion::{Animal, BodyPlan, Species};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{OrbitCamera, Scene};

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
    animal.write_bone_local_transforms_with_ground(
        |x, z| paddock_ground_at(terrain_kind, lateral_on, x, z),
        &mut rig.live_local_transforms,
    );
    if let Some(palette) = scene.bone_palette_mut(rig.palette_id) {
        palette
            .update_from_world_and_inv_bind(&rig.live_local_transforms, &rig.inv_bind_transforms);
    }

    let root_xform = Mat4::translation(com);
    for &nid in &rig.nodes {
        scene.nodes[nid.0].transform = root_xform;
    }
}

/// Applies a curated camera preset (`0` = side 3/4, `1` = low hoof-level, `2` = rear chase)
/// to `camera` and snaps `cam_y` to hoof height on preset `1`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_camera_preset(
    species: Species,
    leg_length_m: f64,
    terrain_kind: u32,
    lateral_on: bool,
    preset: u32,
    camera: &mut OrbitCamera,
    cam_x: f64,
    cam_y: &mut Spring,
) {
    let base_dist = match species {
        Species::Horse => 4.8,
        Species::Human => 3.3,
        Species::Dog => 2.1,
        Species::Cat => 1.5,
    };
    match preset {
        1 => {
            camera.yaw = 0.28;
            camera.pitch = 0.05;
            camera.distance = base_dist * 1.05;
            cam_y.snap(
                paddock_ground_at(terrain_kind, lateral_on, cam_x, 0.0) + 0.68 * leg_length_m,
            );
            camera.target.y = cam_y.value();
        }
        2 => {
            camera.yaw = -core::f64::consts::FRAC_PI_2 + 0.14;
            camera.pitch = 0.16;
            camera.distance = base_dist * 0.92;
        }
        _ => {
            let d = default_camera_for(species, camera.target);
            camera.yaw = d.yaw;
            camera.pitch = d.pitch;
            camera.distance = d.distance;
        }
    }
}

/// Returns the world-space `(top, bottom)` endpoints of the upper-leg and
/// lower-leg skinned bones for `leg_idx`.
pub(crate) fn rig_leg_segment_endpoints(
    rig: &AnimalRig,
    animal: &Animal,
    leg_idx: usize,
) -> ((Vec3, Vec3), (Vec3, Vec3)) {
    let i = leg_idx.min(rig.leg_count - 1);
    let com = <Animal as Simulation>::state(animal).position;
    let offset = Mat4::translation(com);
    let hu = 0.5 * rig.upper_leg_len;
    let hl = 0.5 * rig.lower_leg_len;
    let ut = offset * rig.live_local_transforms[rig.leg_upper_bones[i]];
    let lt = offset * rig.live_local_transforms[rig.leg_lower_bones[i]];
    (
        (
            ut.transform_point(Vec3::new(0.0, hu, 0.0)),
            ut.transform_point(Vec3::new(0.0, -hu, 0.0)),
        ),
        (
            lt.transform_point(Vec3::new(0.0, hl, 0.0)),
            lt.transform_point(Vec3::new(0.0, -hl, 0.0)),
        ),
    )
}

/// Returns the `(upper_leg_length, lower_leg_length)` spanned by the
/// bind-pose leg skeleton matching the skinned mesh joint rings.
pub(crate) fn rig_leg_segment_lengths(rig: &AnimalRig) -> (f64, f64) {
    let u_bone = rig.bind_transforms[rig.leg_upper_bones[0]];
    let f_bone = rig.bind_transforms[rig.foot_bone_indices[0]];
    let hip = u_bone.transform_point(Vec3::new(0.0, 0.5 * rig.upper_leg_len, 0.0));
    let knee = u_bone.transform_point(Vec3::new(0.0, -0.5 * rig.upper_leg_len, 0.0));
    let foot = f_bone.transform_point(Vec3::ZERO);
    ((hip - knee).length(), (knee - foot).length())
}

/// Returns the actual world-space Y coordinate of the bottom sole of `leg_idx`'s
/// skinned foot mesh transformed by the active bone palette and root node.
pub(crate) fn rig_foot_sole_world_y(rig: &AnimalRig, animal: &Animal, leg_idx: usize) -> f64 {
    let i = leg_idx.min(rig.leg_count - 1);
    let foot_bone = rig.foot_bone_indices[i];
    let bind_pt = rig.foot_sole_bind_points[i];
    let com = <Animal as Simulation>::state(animal).position;
    let live_skin = rig.live_local_transforms[foot_bone] * rig.inv_bind_transforms[foot_bone];
    let _ = rig.foot_mesh;
    (Mat4::translation(com) * live_skin)
        .transform_point(bind_pt)
        .y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body_meshes::build_animal_rig;
    use crate::paddock_assets::bake_coat_texture;

    /// Verifies `apply_camera_preset` configures side, hoof-level (with ground snap),
    /// rear chase, and default fallback angles for every species.
    #[test]
    fn apply_camera_preset_sets_angles_and_snaps_hoof_height() {
        for species in [Species::Horse, Species::Human, Species::Dog, Species::Cat] {
            let plan = BodyPlan::from_species(species);
            let mut cam = default_camera_for(species, Vec3::ZERO);
            let mut cam_y = Spring::critical(0.0, 4.0);
            apply_camera_preset(
                species,
                plan.leg_length_m,
                1,
                true,
                1,
                &mut cam,
                2.0,
                &mut cam_y,
            );
            assert!((cam.yaw - 0.28).abs() < 1e-12);
            let expected_y = paddock_ground_at(1, true, 2.0, 0.0) + 0.68 * plan.leg_length_m;
            assert!((cam.target.y - expected_y).abs() < 1e-12);

            apply_camera_preset(
                species,
                plan.leg_length_m,
                1,
                true,
                2,
                &mut cam,
                2.0,
                &mut cam_y,
            );
            assert!((cam.pitch - 0.16).abs() < 1e-12);

            apply_camera_preset(
                species,
                plan.leg_length_m,
                1,
                true,
                99,
                &mut cam,
                2.0,
                &mut cam_y,
            );
            let def = default_camera_for(species, cam.target);
            assert_eq!(cam.yaw, def.yaw);
            assert_eq!(cam.distance, def.distance);
        }
    }

    /// Verifies `pose_animal_rig` reuses the bone palette and local transform buffers
    /// and that extracted rig geometry helpers match `BodyPlan` and clamp indices.
    #[test]
    fn pose_animal_rig_reuses_buffers_and_rig_queries_clamp_leg_index() {
        let animal = Animal::new(BodyPlan::horse(), 42).expect("horse");
        let mut scene = Scene::new();
        let tex = scene.add_texture(bake_coat_texture(42, 0.045));
        let mut rig = build_animal_rig(&mut scene, &animal, tex);

        pose_animal_rig(&mut scene, &mut rig, &animal, 0, true);
        let live_ptr = rig.live_local_transforms.as_ptr();
        let pal_ptr = scene
            .bone_palette(rig.palette_id)
            .expect("palette")
            .matrices
            .as_ptr();
        pose_animal_rig(&mut scene, &mut rig, &animal, 0, true);
        assert_eq!(rig.live_local_transforms.as_ptr(), live_ptr);
        assert_eq!(
            scene
                .bone_palette(rig.palette_id)
                .expect("palette")
                .matrices
                .as_ptr(),
            pal_ptr
        );

        let (upper, lower) = rig_leg_segment_lengths(&rig);
        assert!((upper - animal.body_plan().upper_leg_m).abs() <= 1e-6);
        assert!((lower - animal.body_plan().lower_leg_m).abs() <= 1e-6);
        assert_eq!(
            rig_leg_segment_endpoints(&rig, &animal, 99),
            rig_leg_segment_endpoints(&rig, &animal, rig.leg_count - 1)
        );
        assert!(rig_foot_sole_world_y(&rig, &animal, 99).is_finite());
    }
}
