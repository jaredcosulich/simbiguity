//! Brass & chrome reflections showcase view (`FlagshipViewMode::Reflections`)
//! inside the flagship period room: places mirror chrome, polished brass, and
//! brushed brass orbs on the writing table with a live box-parallax reflection
//! probe captured right above the table.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_props::dimensions::TABLE_HEIGHT;
use simbiguity_render::probes::GiScene;
use simbiguity_render::{catalog_material, Finish, Mesh, ReflectionProbes};

use super::lighting::{flagship_refl_probe_spec, preset_window_sky_nits};
use super::{build_flagship_room_inner, FlagshipPreset, FlagshipRoom, FlagshipViewMode};

/// Builds the furnished flagship room with prominent polished brass, mirror
/// chrome, and brushed brass display spheres resting on the writing table so
/// live local reflection probes and roughness-aware SSR handoff are clearly visible.
pub fn build_flagship_reflections(preset: FlagshipPreset, seed: u64) -> FlagshipRoom {
    let mut room = build_flagship_room_inner(preset, seed, true);
    room.mode = FlagshipViewMode::Reflections;
    // Clear the centre of the oak writing table for the three metallic display
    // spheres so none of them intersect the walnut writing box.
    for &(nid, _) in &room.preset_fixtures.writing_box_nodes {
        if let Some(n) = room.scene.nodes.get_mut(nid.0) {
            n.visible = false;
        }
    }
    // Capture a live reflection probe centred right above the writing table
    // *before* placing the metallic display spheres so the probe captures the
    // oak table and furnished room cleanly without self-occluding the orbs.
    let mut gi = GiScene::from_scene(&room.scene);
    gi.sky = preset_window_sky_nits(preset, room.lighting_cache.noon_colors.1);
    let spec = flagship_refl_probe_spec(Vec3::new(1.12, TABLE_HEIGHT + 0.35, -0.06));
    let mut rp = ReflectionProbes::from_specs(&[spec]);
    rp.capture_all_gi(&gi, &room.scene);
    room.scene.reflection_probes = Some(rp);
    room.lighting_cache.refl_gi = Some(gi);

    let big = room.scene.add_mesh(Mesh::sphere(0.145, 36, 56));
    let small = room.scene.add_mesh(Mesh::sphere(0.115, 32, 48));
    let chrome = catalog_material("chromium", Finish::Polished, 0.0, seed)
        .with_roughness(0.03)
        .with_multiscatter(true);
    let brass = catalog_material("brass", Finish::Polished, 0.0, seed + 1)
        .with_roughness(0.06)
        .with_multiscatter(true);
    let rough_brass = catalog_material("brass", Finish::Raw, 0.0, seed + 2)
        .with_roughness(0.38)
        .with_multiscatter(true);
    room.scene.add_node(
        big,
        Mat4::translation(Vec3::new(1.08, TABLE_HEIGHT + 0.145, -0.24)),
        chrome,
    );
    room.scene.add_node(
        big,
        Mat4::translation(Vec3::new(1.10, TABLE_HEIGHT + 0.145, 0.12)),
        brass,
    );
    room.scene.add_node(
        small,
        Mat4::translation(Vec3::new(1.36, TABLE_HEIGHT + 0.115, -0.06)),
        rough_brass,
    );
    room.prop_count += 3;
    room.triangle_count = room.scene.meshes.iter().map(Mesh::triangle_count).sum();
    room
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flagship_scene::DEFAULT_SEED;

    /// `build_flagship_reflections` places the 3 brass/chrome display spheres on
    /// the writing table, hides the overlapping writing box, and captures a
    /// ready room-scale live reflection probe centred above the desk.
    #[test]
    fn flagship_reflections_places_metallic_spheres_and_captures_live_probe() {
        let room = build_flagship_reflections(FlagshipPreset::Noon, DEFAULT_SEED);
        assert_eq!(room.mode, FlagshipViewMode::Reflections);
        assert_eq!(room.prop_count, 38);
        let rp = room
            .scene
            .reflection_probes
            .as_ref()
            .expect("live desk reflection probe");
        assert_eq!(rp.len(), 1);
        assert!(rp.probes()[0].is_ready());
        assert_eq!(
            FlagshipViewMode::from_code(4),
            FlagshipViewMode::Reflections
        );
    }

    /// `step_reflection_probe` refreshes the live local reflection probe one
    /// cube face per frame via `capture_one_face_gi`, cycling all six faces
    /// and bumping the atlas version while live (unbaked) lighting is active.
    #[test]
    fn flagship_step_reflection_probe_cycles_one_face_per_frame() {
        let mut room = build_flagship_reflections(FlagshipPreset::Noon, DEFAULT_SEED);
        let v0 = room
            .scene
            .reflection_probes
            .as_ref()
            .expect("live probe")
            .version();
        for step in 0..6usize {
            assert_eq!(
                room.scene.reflection_probes.as_ref().unwrap().probes()[0].next_face(),
                step
            );
            assert!(room.step_reflection_probe());
        }
        let rp = room.scene.reflection_probes.as_ref().expect("live probe");
        assert_eq!(rp.probes()[0].next_face(), 0);
        assert_eq!(rp.version(), v0 + 6);
    }
}
