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

mod acoustic;
mod bake;
mod curtain;
mod dressing;
mod fixtures;
pub(crate) mod layout;
mod lighting;
mod probes;
mod reflections;
mod showcase;

use std::vec::Vec;

use simbiguity_geometry::Aabb as GeoAabb;
use simbiguity_math::Vec3;
use simbiguity_physics::{Cloth, MeshCollider};
use simbiguity_props::traffic::traffic_paths;
use simbiguity_render::{
    bake_wear_geometry, restyle_scene_wear, BakedLight, IesId, LightSource, LivedIn, Look,
    LookFlags, Luminaire, MaterialCache, Mesh, MeshId, Model, NodeId, Scene, WearGeometry,
    WearInputs,
};

use acoustic::{add_absorber_area, encode_flagship_acoustic_layout};
use curtain::place_curtain_and_rail;
use dressing::{install_flagship_scanned_model, place_dressed_clutter, FlagshipScannedSlot};
use fixtures::{place_fixtures_and_clutter, PresetFixtures};
use layout::{place_furniture_and_books, place_room_architecture, FLAGSHIP_DOOR, FLAGSHIP_WINDOW};
use lighting::{apply_preset_lighting, configure_lighting_and_cache, PresetLightingCache};
use probes::bake_room_probes_into_cache;

pub use reflections::build_flagship_reflections;
pub use showcase::{build_seed_showcase, build_showcase};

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
/// props showcase, 3-seed studio easel & writing box comparison, or brass &
/// chrome room-reflections showcase.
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
    /// Furnished period room with polished brass, mirror chrome, and rough
    /// brushed brass display spheres on the writing table reflecting the room.
    Reflections = 4,
}

impl FlagshipViewMode {
    /// Converts a JS integer code into a view mode.
    pub fn from_code(code: u32) -> FlagshipViewMode {
        match code {
            1 => FlagshipViewMode::Seeds,
            2 => FlagshipViewMode::OpenProps,
            3 => FlagshipViewMode::StudioSeeds,
            4 => FlagshipViewMode::Reflections,
            _ => FlagshipViewMode::Room,
        }
    }
}

/// Derived IES profile handles registered on the flagship room scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FlagshipIes {
    pub(super) pendant: IesId,
    pub(super) bankers: IesId,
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
    ies: FlagshipIes,
    preset_fixtures: PresetFixtures,
    lighting_cache: PresetLightingCache,
    base_lights: Vec<LightSource>,
    base_ambient_lux: f64,
    base_ev100: f64,
    parked_baked: Option<BakedLight>,
    uvs_packed_res: Option<(u32, u32)>,
    pub(crate) refl_dirty_faces: u8,
    materials: MaterialCache,
    scanned_slots: Vec<FlagshipScannedSlot>,
    /// Encoded [`simbiguity_geometry::AcousticLayout`] exported to the audio bridge.
    pub acoustic_layout: Vec<f64>,
    /// Active lived-in wear parameters (`Age` in years, `Use` in `0..=1`).
    pub lived_in: LivedIn,
    pub(super) wear_inputs: Option<WearInputs>,
    pub(super) wear_geometry: Option<WearGeometry>,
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

#[inline(never)]
fn build_flagship_room_inner(
    preset: FlagshipPreset,
    seed: u64,
    prebake_probes: bool,
) -> FlagshipRoom {
    let mut scene = Scene::new();
    Look::teaching(LookFlags {
        probes: false,
        ..LookFlags::ALL
    })
    .with_render_scale(0.85)
    .apply_to_scene(&mut scene);
    let mut cache = MaterialCache::progressive();
    let mut colliders = Vec::new();
    let ies = FlagshipIes {
        pendant: scene.add_ies_profile(Luminaire::tapered_linen_pendant().profile()),
        bankers: scene.add_ies_profile(Luminaire::bankers_lamp().profile()),
    };

    let mut prop_count = 0usize;
    let mut absorbers: Vec<simbiguity_geometry::Absorber> = Vec::new();
    prop_count +=
        place_room_architecture(&mut scene, &mut cache, &mut colliders, &mut absorbers, seed);
    prop_count +=
        place_furniture_and_books(&mut scene, &mut cache, &mut colliders, &mut absorbers, seed);
    let (fixture_props, preset_fixtures) = place_fixtures_and_clutter(
        &mut scene,
        &mut cache,
        &mut colliders,
        &mut absorbers,
        preset,
        seed,
    );
    prop_count += fixture_props;
    let (dressed_props, scanned_slots) =
        place_dressed_clutter(&mut scene, &mut cache, &mut colliders, &mut absorbers, seed);
    prop_count += dressed_props;
    let (cloth, cloth_mesh) = place_curtain_and_rail(&mut scene, &mut cache, seed);

    // Count both faces of the hanging linen curtain as room sound absorption.
    if let Some(linen_idx) = simbiguity_geometry::material_index("linen") {
        add_absorber_area(&mut absorbers, linen_idx, 2.0 * 0.74 * 1.95);
    }
    let mut clock_pos = [1.22, 0.82, -0.15];
    for s in &scanned_slots {
        if s.id == "alarm_clock" {
            let p = s.transform.position;
            clock_pos = [p.x, p.y, p.z];
            break;
        }
    }
    let curtain_pos = [ROOM_SIZE.x * 0.5, 1.55, 0.55];
    let acoustic_layout = encode_flagship_acoustic_layout(seed, &absorbers, clock_pos, curtain_pos);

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
        ies,
        preset_fixtures,
        lighting_cache: PresetLightingCache::default(),
        base_lights: Vec::new(),
        base_ambient_lux: 0.0,
        base_ev100: 4.0,
        parked_baked: None,
        uvs_packed_res: None,
        refl_dirty_faces: 0,
        materials: cache,
        scanned_slots,
        acoustic_layout,
        lived_in: LivedIn::DEFAULT,
        wear_inputs: None,
        wear_geometry: None,
    };
    room.write_cloth();

    // Compute room traffic paths from the doorway to chair, writing table and
    // hearth around floor furniture footprints, then bake per-vertex lived-in wear.
    let (hx, hy, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.y, ROOM_SIZE.z * 0.5);
    let room_aabb = GeoAabb {
        min: Vec3::new(-hx, 0.0, -hz),
        max: Vec3::new(hx, hy, hz),
    };
    let door_pt = [FLAGSHIP_DOOR.centre, -hz + 0.18];
    let use_points = [
        [0.24, -0.08],    // chair front
        [0.72, -0.15],    // writing-box table front
        [0.0, hz - 0.68], // fireplace hearth front
    ];
    const OBSTACLES: [[f32; 4]; 6] = [
        [0.86, -0.83, 1.58, 0.53],   // writing table
        [-0.34, -2.20, 1.18, -1.36], // sofa against north wall
        [-2.40, -0.95, -2.04, 0.25], // bookcase against west wall
        [1.36, -2.20, 2.28, -1.72],  // chest of drawers
        [-0.68, 1.76, 0.68, 2.20],   // fireplace hearth
        [1.34, 0.72, 1.98, 1.38],    // studio easel
    ];
    let obstacles = OBSTACLES.map(|[x0, z0, x1, z1]| GeoAabb {
        min: Vec3::new(f64::from(x0), 0.0, f64::from(z0)),
        max: Vec3::new(f64::from(x1), 1.2, f64::from(z1)),
    });
    let traffic =
        traffic_paths(room_aabb, &[door_pt], &use_points, &obstacles, 0.10).unwrap_or_default();
    let wear_inputs = WearInputs {
        lived_in: LivedIn::DEFAULT,
        traffic,
        windows: std::vec![FLAGSHIP_WINDOW],
        room: room_aabb,
        seed,
    };
    let (wear_geo, _) = bake_wear_geometry(&mut room.scene, &wear_inputs);
    room.preset_fixtures.sync_wear_targets(&room.scene);
    room.wear_inputs = Some(wear_inputs);
    room.wear_geometry = Some(wear_geo);
    room.triangle_count = room.scene.meshes.iter().map(Mesh::triangle_count).sum();

    room.lighting_cache = configure_lighting_and_cache(
        &mut room.scene,
        preset,
        ies,
        &room.preset_fixtures,
        prebake_probes,
    );
    room.snapshot_base_lighting();
    room
}

impl FlagshipRoom {
    /// Updates the room's lived-in `age_years` (`0..=100`) and `use_level`
    /// (`0..=1`), restyling every cached wear stream without re-casting rays or
    /// rebuilding meshes.
    pub fn set_lived_in(&mut self, age_years: f64, use_level: f64) {
        if age_years.is_finite() {
            self.lived_in.age_years = simbiguity_math::clamp_f64(age_years, 0.0, 100.0);
        }
        if use_level.is_finite() {
            self.lived_in.use_level = simbiguity_math::clamp_f64(use_level, 0.0, 1.0);
        }
        if let Some(geo) = self.wear_geometry.as_ref() {
            restyle_scene_wear(&mut self.scene, geo, self.lived_in);
            self.refl_dirty_faces = 6;
        }
    }

    /// Re-bakes cached wear geometry after static meshes are re-split (e.g. `.sbbake` load).
    pub(super) fn rebake_wear(&mut self) {
        if let Some(inputs) = self.wear_inputs.as_mut() {
            inputs.lived_in = self.lived_in;
            let (geo, _) = bake_wear_geometry(&mut self.scene, inputs);
            self.wear_geometry = Some(geo);
        }
    }
    /// Installs a decoded CC0 `.sbmesh` [`Model`] into every matching dressed
    /// room slot, attaching its embedded QEM LOD chain, catalog material and
    /// lowest-LOD physics collider. Returns the number of upgraded placements.
    pub fn load_scanned_model(
        &mut self,
        id: &str,
        bytes: &[u8],
    ) -> Result<usize, std::string::String> {
        let model = Model::decode(bytes).map_err(|e| e.message())?;
        let upgraded = install_flagship_scanned_model(
            &mut self.scene,
            &mut self.materials,
            &mut self.colliders,
            &mut self.scanned_slots,
            id,
            &model,
        );
        self.triangle_count = self.scene.meshes.iter().map(Mesh::triangle_count).sum();
        Ok(upgraded)
    }

    /// Lazily bakes live irradiance and reflection probes for the active preset
    /// and every other room preset slot if they were deferred at construction.
    /// No-op (returns `false`) when probes are already present or outside room
    /// mode.
    pub fn bake_probes(&mut self) -> bool {
        if self.mode != FlagshipViewMode::Room || self.scene.probes.is_some() {
            return false;
        }
        bake_room_probes_into_cache(
            &mut self.scene,
            self.preset,
            self.ies,
            &self.preset_fixtures,
            &mut self.lighting_cache,
        )
    }

    /// Switches lighting presets in-place for [`FlagshipViewMode::Room`] or
    /// [`FlagshipViewMode::Reflections`] without rebuilding meshes, procedural
    /// textures, colliders, or GI probes.
    pub fn apply_preset(&mut self, preset: FlagshipPreset) {
        let is_room_like = matches!(
            self.mode,
            FlagshipViewMode::Room | FlagshipViewMode::Reflections
        );
        if self.preset == preset && is_room_like {
            return;
        }
        let had_probes = self.scene.probes.is_some();
        self.preset_fixtures
            .apply_lit_state(&mut self.scene, preset.lamps_on());
        self.lighting_cache
            .swap_probes(&mut self.scene, self.preset, preset);
        apply_preset_lighting(
            &mut self.scene,
            preset,
            self.ies,
            self.lighting_cache.noon_colors,
            self.lighting_cache.golden_sky_ibl.as_ref(),
            had_probes,
        );
        self.preset = preset;
        self.scene.baked_light = None;
        self.parked_baked = None;
        self.lighting_cache.sync_refl_gi(&self.scene, preset);
        self.refl_dirty_faces = 0;
        self.snapshot_base_lighting();
    }

    fn snapshot_base_lighting(&mut self) {
        self.base_lights = self.scene.lights.clone();
        self.base_ambient_lux = self.scene.ambient_lux;
        self.base_ev100 = self.scene.ev100;
    }

    /// Mean speed (m/s) of free (unpinned) cloth particles in the window
    /// curtain, or `0.0` when no cloth is present.
    #[inline(never)]
    pub fn curtain_mean_speed(&self) -> f64 {
        let Some(cloth) = self.cloth.as_ref() else {
            return 0.0;
        };
        let mut sum = 0.0;
        let mut count = 0usize;
        let n = cloth.velocities.len().min(cloth.inv_mass.len());
        for i in 0..n {
            if cloth.inv_mass[i] > 0.0 {
                sum += cloth.velocities[i].length();
                count += 1;
            }
        }
        if count > 0 {
            sum / count as f64
        } else {
            0.0
        }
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

    /// Advances live local reflection-probe capture by one cube face per frame
    /// when the room is in live (unbaked) lighting mode.
    pub fn step_reflection_probe(&mut self) -> bool {
        if self.scene.baked_light.is_some() {
            return false;
        }
        let (Some(gi), Some(mut rp)) = (
            self.lighting_cache.refl_gi.as_ref(),
            self.scene.reflection_probes.take(),
        ) else {
            return false;
        };
        let updated = rp.capture_one_face_gi(gi, &self.scene);
        self.scene.reflection_probes = Some(rp);
        self.refl_dirty_faces = self.refl_dirty_faces.saturating_sub(1);
        updated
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
            self.scene.bump_mesh_version(mesh_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every lighting preset builds a furnished & dressed room with >= 28 props
    /// (28 core architectural/furniture props plus deterministic dressed clutter),
    /// shadows on every light, probes baked, and distinct lighting/vision configuration.
    #[test]
    fn all_four_presets_build_furnished_room_with_expected_lighting() {
        let noon = build_flagship_room(FlagshipPreset::Noon, DEFAULT_SEED);
        let golden = build_flagship_room(FlagshipPreset::GoldenHour, DEFAULT_SEED);
        let lamp = build_flagship_room(FlagshipPreset::Lamplight, DEFAULT_SEED);
        let moon = build_flagship_room(FlagshipPreset::Moonlight, DEFAULT_SEED);

        for r in [&noon, &golden, &lamp, &moon] {
            assert_eq!(r.prop_count, 36);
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

    /// `FlagshipRoom::load_scanned_model` installs a decoded `.sbmesh` asset
    /// into matching room slots, updates triangle count, and rejects corrupt data.
    #[test]
    fn flagship_room_load_scanned_model_direct_api() {
        let mut room = build_flagship_room(FlagshipPreset::Noon, DEFAULT_SEED);
        let mesh = Mesh::cuboid(Vec3::new(0.14, 0.24, 0.14));
        let bytes = Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: mesh.clone(),
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 32.0,
                error_m: 0.002,
                parts: std::vec![simbiguity_render::Part {
                    mesh,
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: None,
            catalog_materials: std::vec![std::string::String::from("porcelain")],
        }
        .encode();
        let mut upgraded = 0usize;
        for id in ["ceramic_vase", "brass_vase", "alarm_clock", "brass_lantern"] {
            upgraded += room
                .load_scanned_model(id, &bytes)
                .expect("valid .sbmesh must install into FlagshipRoom");
        }
        assert!(upgraded > 0, "expected >= 1 upgraded slot");
        assert!(room.load_scanned_model("ceramic_vase", b"invalid").is_err());
    }

    /// Acceptance test (`target`, flagship ≤ 4, house ≤ 1): the IES LUT rows
    /// packed for the flagship room stay at most 4 (pendant + banker's lamp),
    /// and a derived house drum fixture packs at most 1 row.
    #[test]
    fn ies_lut_rows_stay_small() {
        let room = build_flagship_room(FlagshipPreset::Lamplight, DEFAULT_SEED);
        let flagship_rows = room.scene.ies_profiles.len();
        assert!(
            (2..=4).contains(&flagship_rows),
            "expected 2..=4 IES LUT rows in flagship room, got {flagship_rows}"
        );
        for profile in &room.scene.ies_profiles {
            let row = profile.bake_polar_row(192);
            assert_eq!(row.len(), 192);
            assert!(row.iter().all(|v| v.is_finite() && *v >= 0.0));
        }

        let mut house_probe = simbiguity_render::Scene::new();
        let _ =
            house_probe.add_ies_profile(simbiguity_render::Luminaire::house_linen_drum().profile());
        assert!(house_probe.ies_profiles.len() <= 1);
    }

    /// Acceptance value (`corner_dust_exceeds_corridor_dust`): in the default
    /// lived-in flagship room (Age 40, Use 0.5), floor-corner dust exceeds
    /// door-path corridor dust by at least `3.0×`.
    #[test]
    fn corner_dust_exceeds_corridor_dust() {
        let room = build_flagship_room_for_bake(FlagshipPreset::Noon, DEFAULT_SEED);
        let geo = room
            .wear_geometry
            .as_ref()
            .expect("flagship room has baked wear geometry");
        let (mut corner_sum, mut corner_n) = (0.0f64, 0usize);
        let (mut corridor_sum, mut corridor_n) = (0.0f64, 0usize);
        for ngeo in &geo.nodes {
            let wear = room.scene.mesh_wear(ngeo.mesh);
            for (vi, v) in ngeo.vertices.iter().enumerate() {
                if v.position[1].abs() > 0.03 || v.normal[1] < 0.8 {
                    continue;
                }
                let dust = f64::from(wear[vi * 4]);
                if v.traffic_distance_m <= 0.25 {
                    corridor_sum += dust;
                    corridor_n += 1;
                } else if v.position[0].abs() > 1.8 && v.position[2].abs() > 1.5 {
                    corner_sum += dust;
                    corner_n += 1;
                }
            }
        }
        assert!(corner_n > 0 && corridor_n > 0);
        let corner_mean = corner_sum / (corner_n as f64);
        let corridor_mean = (corridor_sum / (corridor_n as f64)).max(1e-6);
        let ratio = corner_mean / corridor_mean;
        assert!(
            ratio >= 3.0,
            "expected corner/corridor dust ratio >= 3.0, got {ratio:.2} (corner={corner_mean:.2}, corridor={corridor_mean:.2})"
        );
    }

    /// Acceptance value (`curtain_fade_near_window_exceeds_far_side`): on the
    /// flagship linen curtain beside the east window, window-facing vertices
    /// fade at least `2.0×` more than room-facing/far-side vertices.
    #[test]
    fn curtain_fade_near_window_exceeds_far_side() {
        let room = build_flagship_room_for_bake(FlagshipPreset::Noon, DEFAULT_SEED);
        let cloth_mesh = room.cloth_mesh.expect("flagship room has cloth curtain");
        let geo = room
            .wear_geometry
            .as_ref()
            .expect("flagship room has wear geometry");
        let cgeo = geo
            .nodes
            .iter()
            .find(|n| n.mesh == cloth_mesh)
            .expect("cloth curtain present in wear geometry");
        let wear = room.scene.mesh_wear(cloth_mesh);
        let (mut win_sum, mut win_n) = (0.0f64, 0usize);
        let (mut far_sum, mut far_n) = (0.0f64, 0usize);
        for (vi, v) in cgeo.vertices.iter().enumerate() {
            let fade = f64::from(wear[vi * 4 + 3]);
            if v.normal[0] > 0.2 {
                win_sum += fade;
                win_n += 1;
            } else if v.normal[0] < -0.2 {
                far_sum += fade;
                far_n += 1;
            }
        }
        assert!(win_n > 0 && far_n > 0);
        let win_mean = win_sum / (win_n as f64);
        let far_mean = (far_sum / (far_n as f64)).max(1e-6);
        let ratio = win_mean / far_mean;
        assert!(
            ratio >= 2.0,
            "expected window-facing/far-side curtain fade ratio >= 2.0, got {ratio:.2} (win={win_mean:.2}, far={far_mean:.2})"
        );
    }

    /// Acceptance value (`flagship_wear_stream_bytes`): total per-vertex wear
    /// stream size across the entire flagship period room stays at or below
    /// `1.0 MB` (`4 B × vertices`).
    #[test]
    fn flagship_wear_stream_bytes() {
        let room = build_flagship_room_for_bake(FlagshipPreset::Noon, DEFAULT_SEED);
        let total_bytes: usize = room.scene.mesh_wear.iter().map(std::vec::Vec::len).sum();
        assert!(total_bytes > 0, "expected non-empty flagship wear streams");
        let mb = (total_bytes as f64) / (1024.0 * 1024.0);
        assert!(
            mb <= 1.0,
            "expected flagship wear stream <= 1.0 MB, got {mb:.3} MB ({total_bytes} bytes)"
        );
    }

    /// Acceptance value (`flagship_wear_bake_cost`, `realtime_budget`):
    /// one-time `bake_wear_geometry` on the full flagship period room completes
    /// within `60 ms` in native release builds.
    #[test]
    #[ignore = "realtime_budget"]
    fn flagship_wear_bake_cost() {
        let mut room = build_flagship_room_for_bake(FlagshipPreset::Noon, DEFAULT_SEED);
        let inputs = room.wear_inputs.clone().expect("wear inputs cached");
        // Warm once, then measure median of 3 bakes.
        let _ = bake_wear_geometry(&mut room.scene, &inputs);
        let mut times_ms = [0.0f64; 3];
        for slot in &mut times_ms {
            let t0 = std::time::Instant::now();
            let _ = bake_wear_geometry(&mut room.scene, &inputs);
            *slot = t0.elapsed().as_secs_f64() * 1000.0;
        }
        times_ms.sort_by(f64::total_cmp);
        let median_ms = times_ms[1];
        assert!(
            median_ms <= 60.0,
            "flagship wear bake median {median_ms:.2} ms exceeded 60.0 ms budget (samples={times_ms:?})"
        );
    }
}
