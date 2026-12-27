//! Composed walkable world scene: a furnished prop-kit cottage seated on a
//! flattened [`SitePad`] heightfield in the 4 km procedural landscape, under
//! one live `simbiguity-sky` sun and exterior portals.

use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_render::{
    Aabb, CellId, GiScene, Level, LightSource, Look, MaterialCache, NodeId, ProbeGrid,
    ProbeSettings, Probes, ProceduralTerrain, Scene, PREVIEW_TEXTURE_SIZE,
};

use crate::landscape_presets::build_landscape_sky_ibl;
use crate::landscape_scene::{
    compute_sky_lighting, init_terrain_and_rock_sets, landscape_valley_haze, ActiveHeightfield,
    SkyLighting,
};
use crate::world_cottage::{build_cottage_door, build_cottage_furniture, build_cottage_shell};
use crate::world_cottage_ext::{build_cottage_exterior, build_cottage_wall_colliders};
pub use crate::world_pad::{
    SitePad, WorldHeightfield, CORE_CLIPMAP_LEVELS, COTTAGE_SIZE, DOOR_HEIGHT, DOOR_WIDTH,
    FULL_CLIPMAP_LEVELS, ROCK_PAD_EXCLUDE_XZ, SITE_PAD_APRON_M, SITE_PAD_BLEND_M, WORLD_TURBIDITY,
};

/// Live handles to the cottage's portal cell, animated door leaf, colliders,
/// and indoor irradiance GI scene.
pub struct CottageHandles {
    /// Portal cell covering the cottage interior.
    pub cottage_cell: CellId,
    /// Portal index in `Level::portals` for the front door.
    pub door_portal: usize,
    /// Node indices for the movable front door leaf and brass knob.
    pub door_leaf_nodes: Vec<NodeId>,
    /// Closed world transform for [`Self::door_leaf_nodes`].
    pub door_closed_tf: Mat4,
    /// Open world transform for [`Self::door_leaf_nodes`].
    pub door_open_tf: Mat4,
    /// Static wall, floor and furniture colliders (always active).
    pub static_colliders: Vec<MeshCollider>,
    /// Door leaf collider (active only when the front door is shut).
    pub door_closed_collider: Option<MeshCollider>,
    /// Cached indoor GI geometry used to refresh probes when `hour` changes.
    pub gi_scene: GiScene,
    /// Node indices placed inside `cottage_cell` (for tests/diagnostics).
    pub interior_nodes: Vec<NodeId>,
    /// Node indices placed outdoors via `Level::place_outside`.
    pub exterior_nodes: Vec<NodeId>,
}

/// Core world build output produced in `render_world_new` before streaming
/// outer rings, rocks, watershed fields and far colliders.
pub struct BuiltWorldCore {
    /// Assembled scene (cottage + inner clipmap + sky + indoor probes).
    pub scene: Scene,
    /// Portal graph with the cottage cell, outside nodes, and 3 exterior portals.
    pub level: Level,
    /// Shared procedural material cache.
    pub materials: MaterialCache,
    /// Cottage site pad wrapping `ProceduralTerrain`.
    pub pad: SitePad,
    /// Active single-sun sky lighting.
    pub lighting: SkyLighting,
    /// Cottage handles for door control, colliders and probe refreshes.
    pub cottage: CottageHandles,
}

/// Builds the fast `Core` stage of the walkable world: cottage on its flattened
/// [`SitePad`], inner [`CORE_CLIPMAP_LEVELS`] terrain rings, sky, one sun,
/// indoor probes, and empty rock `InstanceSet`s ready to stream into.
#[inline(never)]
pub fn build_world_core(seed: u64, hour: f64, turbidity: f64) -> BuiltWorldCore {
    let base = ActiveHeightfield::Hills(ProceduralTerrain::default());
    let pad = SitePad::for_cottage(base);
    let pad_y = pad.pad_y;

    let mut scene = Scene::new();
    scene.clear = [0.02, 0.04, 0.08, 1.0];
    scene.upload_textures_in_frame = true;

    // 1. Register terrain material atlas, inner clipmap rings, and empty rock sets.
    init_terrain_and_rock_sets(&mut scene, CORE_CLIPMAP_LEVELS, Vec::new(), Vec::new());
    if let Some(terrain) = scene.terrain.as_mut() {
        let core_hf = WorldHeightfield {
            pad: &pad,
            fields: None,
        };
        terrain.clipmap.update_layered(0.0, 0.0, &core_hf);
    }

    // 3. Build cottage interior, exterior shell, furnishings, portals, colliders.
    let mut materials = MaterialCache::new(PREVIEW_TEXTURE_SIZE);
    let mut level = Level::new();
    let hx = COTTAGE_SIZE.x * 0.5;
    let hy = COTTAGE_SIZE.y;
    let hz = COTTAGE_SIZE.z * 0.5;
    let cottage_cell = level.add_cell(Aabb {
        min: Vec3::new(-hx, pad_y - 0.15, -hz),
        max: Vec3::new(hx, pad_y + hy + 0.10, hz),
    });

    let mut static_colliders = Vec::new();
    let mut interior_nodes = Vec::new();
    let mut exterior_nodes = Vec::new();

    build_cottage_shell(
        &mut scene,
        &mut materials,
        &mut level,
        cottage_cell,
        pad_y,
        seed,
        &mut static_colliders,
        &mut interior_nodes,
    );
    build_cottage_furniture(
        &mut scene,
        &mut materials,
        &mut level,
        cottage_cell,
        pad_y,
        seed,
        &mut static_colliders,
        &mut interior_nodes,
    );
    let (door_leaf_nodes, door_closed_tf, door_open_tf, door_closed_collider) = build_cottage_door(
        &mut scene,
        &mut materials,
        &mut level,
        cottage_cell,
        pad_y,
        seed,
        &mut static_colliders,
        &mut interior_nodes,
        &mut exterior_nodes,
    );
    build_cottage_exterior(
        &mut scene,
        &mut materials,
        &mut level,
        pad_y,
        seed,
        &mut exterior_nodes,
    );
    build_cottage_wall_colliders(pad_y, &mut static_colliders);

    let door_portal = add_cottage_portals(&mut level, cottage_cell, hx, hz, pad_y);

    // Warm cottage ceiling lamp (`3600 lm`, 2600 K) + one live sun so the
    // room glows warmly through the windows against the dusk hills at 18:30.
    let lighting = compute_sky_lighting(hour, turbidity);
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.0, pad_y + 2.65, 0.25),
        lumens: 3_600.0,
        range: 10.0,
        color: [1.0, 0.80, 0.50],
    });
    apply_world_lighting(&mut scene, &pad, &lighting, 1);

    // 6. Fast indoor irradiance probes covering only the cottage interior so
    //    `probe_covers(v_world)` isolates indoor bounce from outdoor sky IBL.
    let mut gi_scene = GiScene::from_scene(&scene);
    let probes = build_cottage_probes(&mut gi_scene, &scene, &lighting, pad_y);
    scene.probes = Some(probes);

    Look::realistic().apply_to_scene(&mut scene);

    BuiltWorldCore {
        scene,
        level,
        materials,
        pad,
        lighting,
        cottage: CottageHandles {
            cottage_cell,
            door_portal,
            door_leaf_nodes,
            door_closed_tf,
            door_open_tf,
            static_colliders,
            door_closed_collider,
            gi_scene,
            interior_nodes,
            exterior_nodes,
        },
    }
}

fn add_cottage_portals(
    level: &mut Level,
    cottage_cell: CellId,
    hx: f64,
    hz: f64,
    pad_y: f64,
) -> usize {
    let (hxf, hzf, dw2, dh) = (
        hx as f32,
        hz as f32,
        (DOOR_WIDTH * 0.5) as f32,
        DOOR_HEIGHT as f32,
    );
    let portals = [
        [
            [-dw2, 0.0, -hzf],
            [dw2, 0.0, -hzf],
            [dw2, dh, -hzf],
            [-dw2, dh, -hzf],
        ],
        [
            [-hxf, 0.85, 0.20],
            [-hxf, 0.85, 1.50],
            [-hxf, 2.25, 1.50],
            [-hxf, 2.25, 0.20],
        ],
        [
            [hxf, 0.85, 0.20],
            [hxf, 0.85, 1.50],
            [hxf, 2.25, 1.50],
            [hxf, 2.25, 0.20],
        ],
    ];
    let mut door_portal = 0;
    for (idx, quad) in portals.iter().enumerate() {
        let pts = quad
            .iter()
            .map(|p| Vec3::new(f64::from(p[0]), pad_y + f64::from(p[1]), f64::from(p[2])))
            .collect();
        let pid = level.add_exterior_portal(cottage_cell, pts);
        if idx == 0 {
            door_portal = pid;
        }
    }
    door_portal
}

/// Applies one live `SkyLighting` to `scene`: single `LightSource::Sun`,
/// aerial perspective, valley haze, and outdoor-capable `SkyIbl` (`outdoor = false`
/// so indoor probes win inside the cottage while sky IBL lights the hills).
#[inline(never)]
pub fn apply_world_lighting(
    scene: &mut Scene,
    pad: &SitePad,
    lighting: &SkyLighting,
    ibl_version: u64,
) {
    scene.set_daylight(&lighting.daylight);
    scene.atmosphere = Some(lighting.atmosphere);
    scene.medium = landscape_valley_haze(&pad.base, lighting.sun_elevation_deg);
    let mut ibl = build_landscape_sky_ibl(lighting.daylight.ambient_lux, ibl_version);
    ibl.outdoor = false;
    scene.sky_ibl = Some(ibl);
}

/// Refreshes the cottage's indoor irradiance probes after a time-of-day change.
#[inline(never)]
pub fn refresh_cottage_probes(scene: &mut Scene, gi_scene: &mut GiScene, lighting: &SkyLighting) {
    gi_scene.lights.clone_from(&scene.lights);
    let indoor_amb = (lighting.daylight.ambient_lux * 0.03).clamp(4.0, 260.0);
    gi_scene.ambient_lux = indoor_amb;
    let sky_nits = (lighting.daylight.ambient_lux * 0.35 / core::f64::consts::PI).max(1.0);
    gi_scene.sky = [sky_nits, sky_nits, sky_nits];
    if let Some(probes) = scene.probes.as_mut() {
        probes.update(gi_scene);
    }
}

#[inline(never)]
fn build_cottage_probes(
    gi_scene: &mut GiScene,
    scene: &Scene,
    lighting: &SkyLighting,
    pad_y: f64,
) -> Probes {
    gi_scene.lights.clone_from(&scene.lights);
    let indoor_amb = (lighting.daylight.ambient_lux * 0.03).clamp(4.0, 260.0);
    gi_scene.ambient_lux = indoor_amb;
    let sky_nits = (lighting.daylight.ambient_lux * 0.35 / core::f64::consts::PI).max(1.0);
    gi_scene.sky = [sky_nits, sky_nits, sky_nits];

    // 2×2×2 grid spanning the exact cottage interior (`[-2.5, 2.5] × [pad_y, pad_y + 3.0] × [-2.2, 2.2]`).
    let grid = ProbeGrid {
        origin: Vec3::new(-1.25, pad_y + 0.75, -1.10),
        spacing: Vec3::new(2.50, 1.50, 2.20),
        counts: [2, 2, 2],
    };
    let settings = ProbeSettings {
        rays_per_probe: 32,
        rays_per_frame: 256,
        hysteresis: 0.25,
        ..ProbeSettings::default()
    };
    let mut probes = Probes::new(grid, settings);
    probes.update(gi_scene);
    probes.update(gi_scene);
    probes.settings.hysteresis = 0.65;
    probes
}
