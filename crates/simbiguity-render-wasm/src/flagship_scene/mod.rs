//! The flagship furnished period room: the realism bar for simbiguity.
//!
//! Built entirely from `simbiguity-props`, `simbiguity-materials`,
//! `simbiguity-render` (`Look::realistic()`, `MaterialCache`, area lights with
//! IES photometry, automatic irradiance probes), `simbiguity-sky` (Preetham
//! daylight and moonlight), and `simbiguity-physics` (a cloth curtain and
//! walkable character colliders).
//!
//! Supports four lighting presets (Noon, Golden Hour, Evening Lamplight,
//! Moonlight with lamps off) plus a Seed Comparison view showing three chairs
//! built from three distinct seeds side-by-side.

mod bake;
mod layout;
mod lighting;

use std::vec::Vec;

use simbiguity_geometry::Transform;
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::{Cloth, MeshCollider};
use simbiguity_props::dimensions::CHEST_HEIGHT;
use simbiguity_props::room::RoomSpec;
use simbiguity_props::{clutter, furniture, room, Imperfection};
use simbiguity_render::{
    BakedLight, IesId, IesProfile, LightSource, Look, MaterialCache, Mesh, MeshId, NodeId, Scene,
};

use layout::{
    place_curtain_and_rail, place_fixtures_and_clutter, place_furniture_and_books, place_prop,
    place_room_architecture, PresetFixtures,
};
use lighting::{apply_preset_lighting, configure_lighting_and_cache, PresetLightingCache};

/// Interior dimensions of the flagship period room (width, height, depth), metres.
pub const ROOM_SIZE: Vec3 = Vec3::new(4.8, 3.0, 4.4);
/// Default base seed for the flagship room's seeded imperfections.
pub const DEFAULT_SEED: u64 = 101;
/// Curtain physics step, seconds (60 Hz).
pub const CLOTH_DT: f64 = 1.0 / 60.0;

/// Lighting presets for the flagship room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagshipPreset {
    /// Midday sunlight raking through the east/south-east window onto the oak
    /// floorboards with blue sky fill and lamps switched off.
    Noon = 0,
    /// Low golden-hour amber sunlight casting long mullion shadows across the
    /// desk, rug and bookcase.
    GoldenHour = 1,
    /// Evening twilight outside; ceiling pendant and brass desk lamp switched
    /// on with warm area lights and IES drum-shade photometry.
    Lamplight = 2,
    /// Full moon night with lamps off: cool silver-blue moonlight through the
    /// window and mesopic/scotopic night-vision adaptation.
    Moonlight = 3,
}

impl FlagshipPreset {
    /// Converts a JS integer code into a preset (clamping out-of-range values to `Noon`).
    pub fn from_code(code: u32) -> FlagshipPreset {
        match code {
            1 => FlagshipPreset::GoldenHour,
            2 => FlagshipPreset::Lamplight,
            3 => FlagshipPreset::Moonlight,
            _ => FlagshipPreset::Noon,
        }
    }

    /// Whether the room's interior lamps (ceiling pendant and desk lamp) are switched on.
    pub fn lamps_on(self) -> bool {
        matches!(self, FlagshipPreset::Lamplight)
    }

    /// Human-readable label.
    pub fn label(self) -> &'static str {
        match self {
            FlagshipPreset::Noon => "Noon",
            FlagshipPreset::GoldenHour => "Golden Hour",
            FlagshipPreset::Lamplight => "Evening Lamplight",
            FlagshipPreset::Moonlight => "Moonlight (lamps off)",
        }
    }
}

/// View mode: walkable furnished room, 3-seed chair showcase, articulated open
/// props showcase, or 3-seed studio easel & writing box comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagshipViewMode {
    /// Full furnished period room (walkable in first person).
    Room = 0,
    /// Single prop (a turned-leg chair) shown side-by-side at three seeds.
    Seeds = 1,
    /// Writing box with its hinged lid open and chest of drawers with a drawer slid out.
    OpenProps = 2,
    /// Three seeds of the studio easel and the walnut writing box side by side.
    StudioSeeds = 3,
}

impl FlagshipViewMode {
    /// Converts a JS integer code into a view mode.
    pub fn from_code(code: u32) -> FlagshipViewMode {
        match code {
            1 => FlagshipViewMode::Seeds,
            2 => FlagshipViewMode::OpenProps,
            3 => FlagshipViewMode::StudioSeeds,
            _ => FlagshipViewMode::Room,
        }
    }
}

/// The assembled flagship scene plus dynamic curtain, colliders and counts.
#[derive(Debug, Clone)]
pub struct FlagshipRoom {
    /// The rendered 3D scene.
    pub scene: Scene,
    /// Solid mesh colliders for walking inside the room.
    pub colliders: Vec<MeshCollider>,
    /// Cloth curtain hanging beside the window (`None` in Seed Comparison view).
    pub cloth: Option<Cloth>,
    /// Dynamic mesh id of the cloth curtain.
    pub cloth_mesh: Option<MeshId>,
    /// Number of procedural props placed in the scene.
    pub prop_count: usize,
    /// Total triangle count across static and dynamic meshes.
    pub triangle_count: usize,
    /// Active lighting preset.
    pub preset: FlagshipPreset,
    /// Active view mode.
    pub mode: FlagshipViewMode,
    /// Base seed used to build the room or showcase.
    pub seed: u64,
    /// Sky node outside the window (for dynamic updates).
    pub sky_node: Option<NodeId>,
    /// Elapsed curtain animation time, seconds.
    pub time_s: f64,
    vertex_buf: Vec<f32>,
    shade_ies: IesId,
    preset_fixtures: PresetFixtures,
    lighting_cache: PresetLightingCache,
    base_lights: Vec<LightSource>,
    base_ambient_lux: f64,
    base_ev100: f64,
    parked_baked: Option<BakedLight>,
    uvs_packed_res: Option<(u32, u32)>,
}

/// Builds the full furnished flagship period room for `preset` and `seed`.
pub fn build_flagship_room(preset: FlagshipPreset, seed: u64) -> FlagshipRoom {
    build_flagship_room_inner(preset, seed, true)
}

/// Builds the full furnished flagship period room without eager live irradiance
/// probe baking, for fast startup directly into baked lightmaps. Live probes
/// are generated lazily if baked lighting is later toggled off.
pub fn build_flagship_room_for_bake(preset: FlagshipPreset, seed: u64) -> FlagshipRoom {
    build_flagship_room_inner(preset, seed, false)
}

fn build_flagship_room_inner(
    preset: FlagshipPreset,
    seed: u64,
    prebake_probes: bool,
) -> FlagshipRoom {
    let mut scene = Scene::new();
    let mut cache = MaterialCache::progressive();
    let mut colliders = Vec::new();
    let shade_ies = scene.add_ies_profile(IesProfile::drum_shade());

    let mut prop_count = 0usize;
    prop_count += place_room_architecture(&mut scene, &mut cache, &mut colliders, seed);
    prop_count += place_furniture_and_books(&mut scene, &mut cache, &mut colliders, seed);
    let (fixture_props, preset_fixtures) =
        place_fixtures_and_clutter(&mut scene, &mut cache, &mut colliders, preset, seed);
    prop_count += fixture_props;
    let (cloth, cloth_mesh) = place_curtain_and_rail(&mut scene, &mut cache, seed);

    let triangle_count = scene.meshes.iter().map(Mesh::triangle_count).sum();
    let mut room = FlagshipRoom {
        scene,
        colliders,
        cloth,
        cloth_mesh,
        prop_count,
        triangle_count,
        preset,
        mode: FlagshipViewMode::Room,
        seed,
        sky_node: None,
        time_s: 0.0,
        vertex_buf: Vec::new(),
        shade_ies,
        preset_fixtures,
        lighting_cache: PresetLightingCache::default(),
        base_lights: Vec::new(),
        base_ambient_lux: 0.0,
        base_ev100: 4.0,
        parked_baked: None,
        uvs_packed_res: None,
    };
    room.write_cloth();
    room.lighting_cache = configure_lighting_and_cache(
        &mut room.scene,
        preset,
        shade_ies,
        &room.preset_fixtures,
        prebake_probes,
    );
    room.snapshot_base_lighting();
    room
}

/// Builds one of the studio showcase views (`Seeds`, `OpenProps`, `StudioSeeds`).
pub fn build_showcase(mode: FlagshipViewMode, seed: u64) -> FlagshipRoom {
    let mut scene = Scene::new();
    let mut cache = MaterialCache::progressive();
    let mut colliders = Vec::new();
    let shade_ies = scene.add_ies_profile(IesProfile::drum_shade());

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
    let mut prop_count = 0usize;
    match mode {
        FlagshipViewMode::OpenProps => {
            if let Ok(chest) = furniture::chest_of_drawers(seed + 102) {
                let open = chest.to_prop_with_offsets(&[0.0, 0.0, 0.21, 0.08]);
                let tf = Transform {
                    position: Vec3::new(-0.36, 0.0, -0.35),
                    rotation: Quat::from_axis_angle(Vec3::Y, 0.28),
                    ..Transform::IDENTITY
                };
                place_prop(
                    &mut scene,
                    &mut cache,
                    &mut colliders,
                    &open,
                    &tf,
                    true,
                    true,
                );
                prop_count += 1;
            }
            if let Ok(wb) = clutter::writing_box(seed + 105) {
                let open = wb.to_prop_open(1.38);
                let tf = Transform {
                    position: Vec3::new(-0.28, CHEST_HEIGHT, -0.32),
                    rotation: Quat::from_axis_angle(Vec3::Y, 0.22),
                    ..Transform::IDENTITY
                };
                place_prop(
                    &mut scene,
                    &mut cache,
                    &mut colliders,
                    &open,
                    &tf,
                    false,
                    false,
                );
                prop_count += 1;
            }
            if let Ok(cs) = clutter::candlestick(seed + 104) {
                let tf = Transform::from_position(Vec3::new(-0.66, CHEST_HEIGHT, -0.44));
                place_prop(
                    &mut scene,
                    &mut cache,
                    &mut colliders,
                    &cs.to_prop_lit(),
                    &tf,
                    false,
                    false,
                );
                prop_count += 1;
            }
            if let Ok(pw) = clutter::pocket_watch(seed + 106) {
                let tf = Transform::from_position(Vec3::new(-0.02, CHEST_HEIGHT, -0.22));
                place_prop(
                    &mut scene,
                    &mut cache,
                    &mut colliders,
                    &pw.to_prop(),
                    &tf,
                    false,
                    false,
                );
                prop_count += 1;
            }
            if let Ok(fp) = room::fireplace(seed + 103) {
                let tf = Transform {
                    position: Vec3::new(0.76, 0.0, -0.58),
                    rotation: Quat::from_axis_angle(Vec3::Y, -0.32),
                    ..Transform::IDENTITY
                };
                place_prop(
                    &mut scene,
                    &mut cache,
                    &mut colliders,
                    &fp.to_prop(),
                    &tf,
                    true,
                    true,
                );
                prop_count += 1;
            }
        }
        FlagshipViewMode::StudioSeeds => {
            let xs = [-1.08, 0.0, 1.08];
            for (i, (&s, &x)) in seeds.iter().zip(&xs).enumerate() {
                let yaw = match i {
                    0 => 0.16,
                    1 => 0.0,
                    _ => -0.16,
                };
                if let Ok(es) = furniture::easel(s) {
                    let tf = Transform {
                        position: Vec3::new(x, 0.0, -0.55),
                        rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                        ..Transform::IDENTITY
                    };
                    place_prop(&mut scene, &mut cache, &mut colliders, &es, &tf, true, true);
                    prop_count += 1;
                }
                if let Ok(wb) = clutter::writing_box(s) {
                    let tf = Transform {
                        position: Vec3::new(x, 0.0, 0.35),
                        rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                        ..Transform::IDENTITY
                    };
                    place_prop(
                        &mut scene,
                        &mut cache,
                        &mut colliders,
                        &wb.to_prop_open(0.95),
                        &tf,
                        false,
                        false,
                    );
                    prop_count += 1;
                }
            }
        }
        _ => {
            let xs = [-0.92, 0.0, 0.92];
            for (i, (&s, &x)) in seeds.iter().zip(&xs).enumerate() {
                let ch = furniture::chair(s);
                let imp = Imperfection::from_seed(s, 0.14, 0.015, 0.0);
                let base_yaw = match i {
                    0 => 0.30,
                    1 => 0.14,
                    _ => -0.22,
                };
                let tf = Transform {
                    position: Vec3::new(x + imp.offset_xz[0], 0.0, -0.15 + imp.offset_xz[1]),
                    rotation: Quat::from_axis_angle(Vec3::Y, base_yaw + imp.yaw),
                    ..Transform::IDENTITY
                };
                place_prop(&mut scene, &mut cache, &mut colliders, &ch, &tf, true, true);
                prop_count += 1;
            }
        }
    }

    scene.lights.push(
        LightSource::sphere(
            Vec3::new(0.6, 2.45, 0.8),
            0.08,
            1_800.0,
            8.0,
            [1.0, 0.95, 0.88],
        )
        .with_ies(shade_ies, -Vec3::Y),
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
    scene.ambient_lux = 45.0;
    scene.ev100 = 5.4;
    scene.clear = [0.06, 0.06, 0.07, 1.0];
    Look::realistic()
        .with_render_scale(0.85)
        .apply_to_scene(&mut scene);

    let triangle_count = scene.meshes.iter().map(Mesh::triangle_count).sum();
    FlagshipRoom {
        scene,
        colliders,
        cloth: None,
        cloth_mesh: None,
        prop_count,
        triangle_count,
        preset: FlagshipPreset::Noon,
        mode,
        seed,
        sky_node: None,
        time_s: 0.0,
        vertex_buf: Vec::new(),
        shade_ies,
        preset_fixtures: PresetFixtures::default(),
        lighting_cache: PresetLightingCache::default(),
        base_lights: Vec::new(),
        base_ambient_lux: 0.0,
        base_ev100: 5.4,
        parked_baked: None,
        uvs_packed_res: None,
    }
}

/// Builds the 3-seed prop showcase: three turned-leg chairs generated from
/// `seed`, `seed + 101`, and `seed + 202` standing side by side on oak
/// floorboards so subtle seeded variations (wood, rake, turned legs, linen tone)
/// are immediately visible.
pub fn build_seed_showcase(seed: u64) -> FlagshipRoom {
    build_showcase(FlagshipViewMode::Seeds, seed)
}

impl FlagshipRoom {
    /// Switches lighting presets in-place for [`FlagshipViewMode::Room`]
    /// without rebuilding meshes, procedural textures, colliders, or GI probes.
    pub fn apply_preset(&mut self, preset: FlagshipPreset) {
        if self.preset == preset && self.mode == FlagshipViewMode::Room {
            return;
        }
        self.preset_fixtures
            .apply_lit_state(&mut self.scene, preset.lamps_on());
        self.lighting_cache
            .swap_probes(&mut self.scene, self.preset, preset);
        apply_preset_lighting(
            &mut self.scene,
            preset,
            self.shade_ies,
            self.lighting_cache.noon_colors,
            self.lighting_cache.golden_sky_ibl.as_ref(),
            true,
        );
        self.preset = preset;
        self.scene.baked_light = None;
        self.parked_baked = None;
        self.snapshot_base_lighting();
    }

    fn snapshot_base_lighting(&mut self) {
        self.base_lights = self.scene.lights.clone();
        self.base_ambient_lux = self.scene.ambient_lux;
        self.base_ev100 = self.scene.ev100;
    }

    /// Steps the cloth curtain by `dt` seconds in a gentle window draught.
    pub fn step_cloth(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        self.time_s += dt;
        if let Some(cloth) = self.cloth.as_mut() {
            let t = self.time_s;
            let gust = -0.85 - 0.65 * simbiguity_math::float::sin(t * 1.15);
            let swirl = 0.28 * simbiguity_math::float::cos(t * 0.73);
            cloth.wind = Vec3::new(gust, 0.0, swirl);
            let steps = ((dt / CLOTH_DT).ceil() as usize).clamp(1, 4);
            let sub = dt / (steps as f64);
            for _ in 0..steps {
                let _ = cloth.step(sub, Vec3::new(0.0, -9.81, 0.0));
            }
        }
        self.write_cloth();
    }

    fn write_cloth(&mut self) {
        let (Some(cloth), Some(mesh_id)) = (&self.cloth, self.cloth_mesh) else {
            return;
        };
        cloth.write_vertices(&mut self.vertex_buf);
        if let Some(m) = self.scene.meshes.get_mut(mesh_id.0 as usize) {
            m.vertices.clear();
            m.vertices.extend_from_slice(&self.vertex_buf);
            for v in self.vertex_buf.chunks_exact(6) {
                m.vertices
                    .extend_from_slice(&[v[0], v[1], v[2], -v[3], -v[4], -v[5]]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every lighting preset builds a furnished room with 28 props, shadows on
    /// every light, probes baked, and distinct lighting/vision configuration.
    #[test]
    fn all_four_presets_build_furnished_room_with_expected_lighting() {
        let noon = build_flagship_room(FlagshipPreset::Noon, DEFAULT_SEED);
        let golden = build_flagship_room(FlagshipPreset::GoldenHour, DEFAULT_SEED);
        let lamp = build_flagship_room(FlagshipPreset::Lamplight, DEFAULT_SEED);
        let moon = build_flagship_room(FlagshipPreset::Moonlight, DEFAULT_SEED);

        for r in [&noon, &golden, &lamp, &moon] {
            assert_eq!(r.prop_count, 28);
            assert!(r.triangle_count > 20_000);
            assert!(r.cloth.is_some());
            assert!(!r.colliders.is_empty());
            assert!(r.scene.probes.is_some());
            assert_eq!(r.scene.shadows.len(), r.scene.lights.len());
        }
        assert!(noon.scene.ev100 > golden.scene.ev100);
        assert!(golden.scene.ev100 > lamp.scene.ev100);
        assert!(lamp.scene.ev100 > moon.scene.ev100);
        assert!(moon.scene.post.vision);
        assert!(!noon.scene.post.vision);
        assert!(FlagshipPreset::Lamplight.lamps_on());
        assert!(!FlagshipPreset::Noon.lamps_on());
        assert!(!FlagshipPreset::GoldenHour.lamps_on());
        assert!(!FlagshipPreset::Moonlight.lamps_on());
    }

    /// Stepping the cloth curtain advances time and moves free curtain vertices
    /// while keeping pinned rail vertices fixed.
    #[test]
    fn curtain_steps_under_window_draught() {
        let mut room = build_flagship_room(FlagshipPreset::Noon, DEFAULT_SEED);
        let id = room.cloth_mesh.expect("curtain mesh");
        let before = room.scene.meshes[id.0 as usize].vertices.clone();
        room.step_cloth(0.25);
        let after = &room.scene.meshes[id.0 as usize].vertices;
        assert!(room.time_s > 0.24);
        assert_eq!(before.len(), after.len());
        assert_ne!(&before, after);
    }

    /// The 3-seed chair showcase renders three distinct seeded chairs and maps
    /// JS codes cleanly for presets and view modes.
    #[test]
    fn seed_showcase_and_enum_codes() {
        let sc = build_seed_showcase(DEFAULT_SEED);
        assert_eq!(sc.prop_count, 3);
        assert_eq!(sc.mode, FlagshipViewMode::Seeds);
        assert!(sc.cloth.is_none());
        assert!(sc.triangle_count > 1_000);
        assert_eq!(FlagshipPreset::from_code(2), FlagshipPreset::Lamplight);
        assert_eq!(FlagshipPreset::from_code(99), FlagshipPreset::Noon);
        assert_eq!(FlagshipViewMode::from_code(1), FlagshipViewMode::Seeds);
        assert_eq!(FlagshipViewMode::from_code(2), FlagshipViewMode::OpenProps);
        assert_eq!(
            FlagshipViewMode::from_code(3),
            FlagshipViewMode::StudioSeeds
        );
        assert_eq!(FlagshipViewMode::from_code(42), FlagshipViewMode::Room);

        let open = build_showcase(FlagshipViewMode::OpenProps, DEFAULT_SEED);
        assert_eq!(open.mode, FlagshipViewMode::OpenProps);
        assert_eq!(open.prop_count, 5);
        assert!(open.triangle_count > 5_000);

        let studio = build_showcase(FlagshipViewMode::StudioSeeds, DEFAULT_SEED);
        assert_eq!(studio.mode, FlagshipViewMode::StudioSeeds);
        assert_eq!(studio.prop_count, 6);
        assert!(studio.triangle_count > 5_000);
    }

    /// `FlagshipRoom::apply_preset` switches between all four lighting presets
    /// in-place without rebuilding meshes, textures, or colliders, while
    /// matching freshly built rooms on lights, shadows, EV100, night vision,
    /// Golden Hour sky IBL, lamp materials, candlestick flame visibility, and
    /// populated irradiance probes.
    #[test]
    fn apply_preset_matches_fresh_build_and_preserves_geometry_and_textures() {
        let mut room = build_flagship_room(FlagshipPreset::Noon, DEFAULT_SEED);
        let mesh_count = room.scene.meshes.len();
        let tex_count = room.scene.textures.len();
        let collider_count = room.colliders.len();
        let node_count = room.scene.nodes.len();

        // Re-applying the already active preset is a no-op.
        room.apply_preset(FlagshipPreset::Noon);
        assert_eq!(room.preset, FlagshipPreset::Noon);
        assert!(room.scene.probes.is_some());

        for target in [
            FlagshipPreset::Lamplight,
            FlagshipPreset::GoldenHour,
            FlagshipPreset::Moonlight,
            FlagshipPreset::Noon,
        ] {
            room.apply_preset(target);
            let fresh = build_flagship_room(target, DEFAULT_SEED);
            assert_eq!(room.preset, target);
            assert_eq!(room.scene.meshes.len(), mesh_count);
            assert_eq!(room.scene.textures.len(), tex_count);
            assert_eq!(room.colliders.len(), collider_count);
            assert_eq!(room.scene.nodes.len(), node_count);
            assert_eq!(room.scene.lights, fresh.scene.lights);
            assert_eq!(room.scene.shadows, fresh.scene.shadows);
            assert_eq!(room.scene.ambient_lux, fresh.scene.ambient_lux);
            assert_eq!(room.scene.ev100, fresh.scene.ev100);
            assert_eq!(room.scene.clear, fresh.scene.clear);
            assert_eq!(room.scene.post.vision, fresh.scene.post.vision);
            assert_eq!(room.scene.sky_ibl.is_some(), fresh.scene.sky_ibl.is_some());
            assert!(room.scene.probes.is_some());

            // Every lit-override node material and flame visibility matches fresh build.
            for &(node_id, _, _) in &room.preset_fixtures.lit_overrides {
                assert_eq!(
                    room.scene.nodes[node_id.0].material, fresh.scene.nodes[node_id.0].material,
                    "material mismatch on node {:?} for {:?}",
                    node_id, target
                );
            }
            if let Some(flame_id) = room.preset_fixtures.flame_node {
                assert_eq!(room.scene.nodes[flame_id.0].visible, target.lamps_on());
            }
        }
    }
}
