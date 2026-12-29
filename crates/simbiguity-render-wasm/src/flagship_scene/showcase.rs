//! Studio showcase views (`Seeds`, `OpenProps`, `StudioSeeds`) for the
//! flagship period room demo.

use std::vec::Vec;

use simbiguity_geometry::Transform;
use simbiguity_math::Vec3;
use simbiguity_physics::MeshCollider;
use simbiguity_props::dimensions::CHEST_HEIGHT;
use simbiguity_props::room::RoomSpec;
use simbiguity_props::{clutter, furniture, room, Imperfection};
use simbiguity_render::{LightSource, MaterialCache, Mesh, Scene};

use super::fixtures::PresetFixtures;
use super::layout::{place_prop, Coord, Placer};
use super::lighting::PresetLightingCache;
use super::{FlagshipIes, FlagshipPreset, FlagshipRoom, FlagshipViewMode};

impl FlagshipRoom {
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub(super) fn new_base(
        scene: Scene,
        colliders: Vec<MeshCollider>,
        prop_count: usize,
        preset: FlagshipPreset,
        mode: FlagshipViewMode,
        seed: u64,
        ies: FlagshipIes,
        base_ev100: f64,
        materials: MaterialCache,
    ) -> FlagshipRoom {
        let triangle_count = scene.meshes.iter().map(Mesh::triangle_count).sum();
        FlagshipRoom {
            scene,
            colliders,
            cloth: None,
            cloth_mesh: None,
            prop_count,
            triangle_count,
            preset,
            mode,
            seed,
            sky_node: None,
            time_s: 0.0,
            vertex_buf: Vec::new(),
            ies,
            preset_fixtures: PresetFixtures::default(),
            lighting_cache: PresetLightingCache::default(),
            base_lights: Vec::new(),
            base_ambient_lux: 0.0,
            base_ev100,
            parked_baked: None,
            uvs_packed_res: None,
            refl_dirty_faces: 0,
            materials,
            scanned_slots: Vec::new(),
            acoustic_layout: Vec::new(),
            lived_in: simbiguity_render::LivedIn::NEW,
            wear_inputs: None,
            wear_geometry: None,
        }
    }
}

#[inline(never)]
fn place_open_props_showcase(p: &mut Placer<'_>, seed: u64) {
    let ch = CHEST_HEIGHT as Coord;
    p.add_res(
        furniture::chest_of_drawers(seed + 102)
            .map(|c| c.to_prop_with_offsets(&[0.0, 0.0, 0.21, 0.08])),
        [-0.36, 0.0, -0.35],
        0.28,
        3,
    );
    p.add_res(
        clutter::writing_box(seed + 105).map(|wb| wb.to_prop_open(1.38)),
        [-0.28, ch, -0.32],
        0.22,
        0,
    );
    p.add_res0(
        clutter::candlestick(seed + 104).map(|cs| cs.to_prop_lit()),
        [-0.66, ch, -0.44],
    );
    p.add_res0(
        clutter::pocket_watch(seed + 106).map(|pw| pw.to_prop()),
        [-0.02, ch, -0.22],
    );
    p.add_res(
        room::fireplace(seed + 103).map(|fp| fp.to_prop()),
        [0.76, 0.0, -0.58],
        -0.32,
        3,
    );
}

#[inline(never)]
fn place_studio_seeds_showcase(p: &mut Placer<'_>, seeds: [u64; 3]) {
    const XS: [Coord; 3] = [-1.08, 0.0, 1.08];
    const YAWS: [Coord; 3] = [0.16, 0.0, -0.16];
    for i in 0..3 {
        let s = seeds[i];
        p.add_res(furniture::easel(s), [XS[i], 0.0, -0.55], YAWS[i], 3);
        p.add_res(
            clutter::writing_box(s).map(|wb| wb.to_prop_open(0.95)),
            [XS[i], 0.0, 0.35],
            YAWS[i],
            0,
        );
    }
}

#[inline(never)]
fn place_chair_seeds_showcase(p: &mut Placer<'_>, seeds: [u64; 3]) {
    const XS: [Coord; 3] = [-0.92, 0.0, 0.92];
    const YAWS: [Coord; 3] = [0.30, 0.14, -0.22];
    for i in 0..3 {
        let s = seeds[i];
        let ch = furniture::chair(s);
        let imp = Imperfection::from_seed(s, 0.14, 0.015, 0.0);
        p.add(
            ch,
            [
                XS[i] + imp.offset_xz[0] as Coord,
                0.0,
                -0.15 + imp.offset_xz[1] as Coord,
            ],
            YAWS[i] + imp.yaw as Coord,
            3,
        );
    }
}

/// Builds one of the studio showcase views (`Seeds`, `OpenProps`, `StudioSeeds`).
#[inline(never)]
pub fn build_showcase(mode: FlagshipViewMode, seed: u64) -> FlagshipRoom {
    let mut scene = crate::surface_weather_scenes::scene_with(5.4, 45.0, [0.06, 0.06, 0.07, 1.0]);
    let mut cache = MaterialCache::progressive();
    let mut colliders = Vec::new();
    let pendant_ies =
        scene.add_ies_profile(simbiguity_render::Luminaire::tapered_linen_pendant().profile());
    let ies = super::FlagshipIes {
        pendant: pendant_ies,
        bankers: pendant_ies,
    };

    let room_spec = RoomSpec {
        size: Vec3::new(4.6, 2.8, 3.8),
        openings: Vec::new(),
        floor_material: "oak",
        wall_material: "lime-plaster",
        ceiling_material: "lime-plaster",
        trim_material: "pine",
        skirting: true,
        picture_rail: false,
        cornice: true,
        wear_cells: None,
    };
    if let Ok(shell) = room::room_shell(&room_spec, seed) {
        place_prop(
            &mut scene,
            &mut cache,
            &mut colliders,
            &shell,
            &Transform::IDENTITY,
            true,
            true,
        );
    }

    let seeds = [seed, seed.wrapping_add(101), seed.wrapping_add(202)];
    let mut placer = Placer {
        scene: &mut scene,
        cache: &mut cache,
        colliders: &mut colliders,
        count: 0,
        absorbers: None,
    };
    match mode {
        FlagshipViewMode::OpenProps => place_open_props_showcase(&mut placer, seed),
        FlagshipViewMode::StudioSeeds => place_studio_seeds_showcase(&mut placer, seeds),
        _ => place_chair_seeds_showcase(&mut placer, seeds),
    }
    let prop_count = placer.count;

    crate::lighting_scenes::add_sphere_ies(
        &mut scene,
        Vec3::new(0.6, 2.45, 0.8),
        0.08,
        1_800.0,
        8.0,
        [1.0, 0.95, 0.88],
        Some(ies.pendant),
    );
    scene.lights.push(LightSource::rect(
        Vec3::new(-1.8, 1.8, 1.0),
        Vec3::Z,
        Vec3::Y,
        1.2,
        1.0,
        650.0,
        8.0,
        [0.86, 0.92, 1.0],
    ));
    crate::surface_weather_scenes::apply_look(&mut scene, 0.85);

    FlagshipRoom::new_base(
        scene,
        colliders,
        prop_count,
        FlagshipPreset::Noon,
        mode,
        seed,
        ies,
        5.4,
        cache,
    )
}

/// Builds the 3-seed prop showcase: three turned-leg chairs generated from
/// `seed`, `seed + 101`, and `seed + 202` standing side by side on oak
/// floorboards so subtle seeded variations (wood, rake, turned legs, linen tone)
/// are immediately visible.
pub fn build_seed_showcase(seed: u64) -> FlagshipRoom {
    build_showcase(FlagshipViewMode::Seeds, seed)
}
