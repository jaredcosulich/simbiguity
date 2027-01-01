//! A ten-room test house for walking around in: five rooms in a row,
//! two rows deep, joined by doorways, each room lit by its own ceiling
//! lamp. Built in metres for [`crate::house`].
//!
//! ```text
//!   z = 0  ┌────┬────┬────┬────┬────┐
//!          │ 0  ┆ 1  ┆ 2  ┆ 3  ┆ 4  │   ┆ doorway between rooms
//!   z = −4 ├┄┄┄─┼────┼┄┄┄─┼────┼┄┄┄─┤
//!          │ 5  ┆ 6  ┆ 7  ┆ 8  ┆ 9  │
//!   z = −8 └────┴────┴────┴────┴────┘
//!         x = 0                    x = 20
//! ```
//!
//! The doorways along each row line up, so from room 0 you can look down
//! the whole row through four of them: the case portal culling is built
//! for, where most of the house is close by and yet hidden.

use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::portals::Level;
use simbiguity_render::{
    Aabb, CellId, Finish, Look, Luminaire, Material, MaterialCache, Mesh, MeshId, Model, NodeId,
    Scene, WearGeometry,
};

use crate::furnishing::{build_house_doors, furnish_room, install_scanned_model, RoomFixtures};
use crate::house_air::house_interior_dust;

/// Rooms across (along +x).
pub const COLUMNS: usize = 5;
/// Rows of rooms (along −z).
pub const ROWS: usize = 2;
/// Each room is this many metres square.
pub const ROOM: f64 = 4.0;
/// Floor to ceiling, metres.
pub const HEIGHT: f64 = 2.6;
/// Wall thickness, metres; walls are centred on the room boundaries.
pub const WALL: f64 = 0.1;
/// Doorway width, metres.
pub const DOOR_WIDTH: f64 = 0.9;
/// Doorway height, metres.
pub const DOOR_HEIGHT: f64 = 2.1;
/// Each room's ceiling lamp, lumens (a 60 W-equivalent bulb).
pub const LAMP_LUMENS: f64 = 800.0;
/// How far a lamp's light is followed through doorways, metres.
pub const LAMP_RANGE: f64 = 5.0;
/// Columns whose rooms connect front (row 0) to back (row 1).
pub const CROSS_DOORS: [usize; 3] = [0, 2, 4];
/// Exposure for a lamplit interior.
pub const EV100: f64 = 3.0;
/// Light bounced around every room, lux.
pub const AMBIENT_LUX: f64 = 6.0;
/// Default deterministic dressing and furnishing seed for [`house_scene`].
pub const DEFAULT_HOUSE_SEED: u64 = 101;

/// The paint on each room's walls (linear RGB).
const PAINT: [[f32; 3]; COLUMNS * ROWS] = [
    [0.80, 0.76, 0.68],
    [0.45, 0.58, 0.72],
    [0.62, 0.70, 0.52],
    [0.82, 0.64, 0.38],
    [0.70, 0.52, 0.56],
    [0.56, 0.66, 0.66],
    [0.84, 0.80, 0.60],
    [0.60, 0.56, 0.72],
    [0.76, 0.58, 0.48],
    [0.66, 0.72, 0.78],
];

/// A doorway's door leaf, shown only while the door is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Door {
    /// The portal it closes.
    pub portal: usize,
    /// The leaf filling the opening.
    pub leaf: NodeId,
    /// The bright marker drawn over the opening in the map view when the
    /// player sees through it.
    pub marker: NodeId,
}

/// A room placement slot where a decoded CC0 `.sbmesh` asset replaces its
/// procedural stand-in with the scanned model's LOD chain, catalog material
/// and lowest-LOD physics collider.
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedSlot {
    /// Stable asset id (`"ceramic_vase"`, `"brass_vase"`, `"alarm_clock"`,
    /// `"brass_lantern"`, `"scanned_chair"`).
    pub id: &'static str,
    /// Room cell containing this placement.
    pub room: CellId,
    /// World-space placement transform.
    pub transform: Mat4,
    /// Node ids currently occupying this slot (hidden when replaced).
    pub fallback_nodes: Vec<NodeId>,
    /// Deterministic per-item variation seed.
    pub seed: u64,
}

/// Everything [`crate::house::HouseView`] needs to know about the house
/// besides its scene: rooms, doors and the map-only extras.
#[derive(Debug, Clone, PartialEq)]
pub struct HouseLayout {
    /// Rooms and doorways.
    pub level: Level,
    /// One per portal, same order.
    pub doors: Vec<Door>,
    /// Ceilings, hidden from above in the map view.
    pub ceilings: Vec<NodeId>,
    /// Grey floor tiles under every room, drawn only in the map view so
    /// culled rooms still show as an outline.
    pub tiles: Vec<NodeId>,
    /// The player's marker and gaze stick in the map view.
    pub player: [NodeId; 2],
    /// Nodes with levels of detail.
    pub lod_nodes: Vec<NodeId>,
    /// Deterministic furnishing & clutter seed used to build this house.
    pub seed: u64,
    /// Placement slots eligible for real CC0 `.sbmesh` asset upgrades.
    pub scanned_slots: Vec<ScannedSlot>,
    /// Lowest-LOD physics colliders extracted from loaded scanned models.
    pub prop_colliders: Vec<TriMesh>,
    /// Encoded [`simbiguity_geometry::AcousticLayout`] for the ten-room house, doors, and alarm clock.
    pub acoustic_layout: Vec<f64>,
    /// Cached per-vertex wear geometry for fast Age/Use restyling (`?wear=0`).
    pub wear_geometry: Option<WearGeometry>,
}

pub use crate::house_acoustic::build_house_acoustic_layout;

/// The room in column `c`, row `r`.
pub fn room(c: usize, r: usize) -> CellId {
    CellId(r * COLUMNS + c)
}

/// The floor-level box of room `(c, r)`.
pub fn room_bounds(c: usize, r: usize) -> Aabb {
    let x0 = c as f64 * ROOM;
    let z1 = -(r as f64) * ROOM;
    Aabb {
        min: Vec3::new(x0, 0.0, z1 - ROOM),
        max: Vec3::new(x0 + ROOM, HEIGHT, z1),
    }
}

/// The middle of room `(c, r)` at floor level.
pub fn room_centre(c: usize, r: usize) -> Vec3 {
    let b = room_bounds(c, r);
    Vec3::new((b.min.x + b.max.x) * 0.5, 0.0, (b.min.z + b.max.z) * 0.5)
}

pub(crate) struct Builder {
    pub(crate) s: Scene,
    pub(crate) level: Level,
    cube: MeshId,
    bevel_cube: MeshId,
}

impl Builder {
    /// A box from `min` to `max` in the given rooms.
    #[inline(never)]
    pub(crate) fn slab(
        &mut self,
        min: Vec3,
        max: Vec3,
        material: &Material,
        rooms: &[CellId],
    ) -> NodeId {
        self.box_with_mesh(self.cube, min, max, material, rooms)
    }

    /// A bevelled furniture/prop box from `min` to `max` in the given rooms.
    #[inline(never)]
    pub(crate) fn bevel_slab(
        &mut self,
        min: Vec3,
        max: Vec3,
        material: &Material,
        rooms: &[CellId],
    ) -> NodeId {
        self.box_with_mesh(self.bevel_cube, min, max, material, rooms)
    }

    #[inline(never)]
    fn box_with_mesh(
        &mut self,
        mesh: MeshId,
        min: Vec3,
        max: Vec3,
        material: &Material,
        rooms: &[CellId],
    ) -> NodeId {
        let size = max - min;
        let centre = (min + max) * 0.5;
        let t = Mat4::translation(centre) * Mat4::scale(size);
        let n = self.s.add_node(mesh, t, *material);
        for &r in rooms {
            self.level.place(r, n);
        }
        n
    }

    /// A wall along x (`along_z == false`) or z (`along_z == true`) spanning
    /// `p0..p1` at coordinate `fixed`, with an optional doorway centred at `door`.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn wall(
        &mut self,
        along_z: bool,
        fixed: f64,
        p0: f64,
        p1: f64,
        door: Option<f64>,
        m: &Material,
        rooms: &[CellId],
    ) {
        let h = WALL * 0.5;
        let segs: &[(f64, f64, f64)] = match door {
            None => &[(0.0, p0, p1)],
            Some(d) => {
                let (a, b) = (d - DOOR_WIDTH * 0.5, d + DOOR_WIDTH * 0.5);
                &[(0.0, p0, a), (0.0, b, p1), (DOOR_HEIGHT, a, b)]
            }
        };
        for &(y0, s0, s1) in segs {
            let (lo, hi) = if along_z {
                (
                    Vec3::new(fixed - h, y0, s0),
                    Vec3::new(fixed + h, HEIGHT, s1),
                )
            } else {
                (
                    Vec3::new(s0, y0, fixed - h),
                    Vec3::new(s1, HEIGHT, fixed + h),
                )
            };
            self.slab(lo, hi, m, rooms);
        }
    }
}

/// Builds the house scene and its layout using [`DEFAULT_HOUSE_SEED`].
pub fn house_scene() -> (Scene, HouseLayout) {
    house_scene_with_seed(DEFAULT_HOUSE_SEED)
}

/// Builds the house scene and its layout deterministically from `seed`.
pub fn house_scene_with_seed(seed: u64) -> (Scene, HouseLayout) {
    let (scene, layout, _) = house_scene_with_cache(seed);
    (scene, layout)
}

/// Replaces every matching [`ScannedSlot`] in `layout` with the decoded CC0
/// `.sbmesh` `model` (its LOD chain, catalog material, and lowest-LOD collider).
pub fn apply_scanned_model(
    scene: &mut Scene,
    layout: &mut HouseLayout,
    materials: &mut MaterialCache,
    id: &str,
    model: &Model,
) -> usize {
    install_scanned_model(
        scene,
        &mut layout.level,
        materials,
        &mut layout.lod_nodes,
        &mut layout.scanned_slots,
        &mut layout.prop_colliders,
        id,
        model,
    )
}

#[inline(never)]
fn triplanar_or_fallback(
    materials: &mut MaterialCache,
    scene: &mut Scene,
    id: &str,
    finish: Finish,
    seed: u64,
) -> Material {
    materials
        .material_triplanar(scene, id, finish, 0.0, seed)
        .unwrap_or_else(|_| simbiguity_render::catalog_material(id, finish, 0.0, seed))
}

use crate::house_wear::{bake_house_wear, build_wear_floor_mesh};

fn add_hidden_player_markers(scene: &mut Scene, bulb: MeshId, cube: MeshId) -> [NodeId; 2] {
    let red = Material::unlit([1.0, 0.25, 0.2]);
    let marker = scene.add_node(bulb, Mat4::translation(Vec3::ZERO), red);
    let gaze = scene.add_node(cube, Mat4::IDENTITY, red);
    for n in [marker, gaze] {
        scene.node_mut(n).visible = false;
    }
    [marker, gaze]
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn build_room_shell(
    b: &mut Builder,
    materials: &mut MaterialCache,
    floor_grid: MeshId,
    ceiling: &Material,
    c: usize,
    r: usize,
    here: CellId,
    bb: Aabb,
    room_seed: u64,
    ceilings: &mut Vec<NodeId>,
    tiles: &mut Vec<NodeId>,
) {
    let paint = triplanar_or_fallback(materials, &mut b.s, "lime-plaster", Finish::Raw, room_seed)
        .with_tint(PAINT[here.0]);
    let floor = materials
        .floorboards(&mut b.s, Finish::Raw, 0.0, room_seed.wrapping_add(1), true)
        .unwrap_or_else(|_| {
            simbiguity_render::catalog_material("oak", Finish::Raw, 0.0, room_seed.wrapping_add(1))
        });
    b.box_with_mesh(
        floor_grid,
        Vec3::new(bb.min.x, -0.05, bb.min.z),
        Vec3::new(bb.max.x, 0.0, bb.max.z),
        &floor,
        &[here],
    );
    ceilings.push(b.slab(
        Vec3::new(bb.min.x, HEIGHT, bb.min.z),
        Vec3::new(bb.max.x, HEIGHT + 0.05, bb.max.z),
        ceiling,
        &[here],
    ));
    tiles.push(b.slab(
        Vec3::new(bb.min.x + 0.05, -0.12, bb.min.z + 0.05),
        Vec3::new(bb.max.x - 0.05, -0.08, bb.max.z - 0.05),
        &Material::unlit([0.3, 0.31, 0.34]),
        &[],
    ));

    let mid_z = (bb.min.z + bb.max.z) * 0.5;
    let mid_x = (bb.min.x + bb.max.x) * 0.5;
    if c == 0 {
        b.wall(true, bb.min.x, bb.min.z, bb.max.z, None, &paint, &[here]);
    }
    let east_cells = [here, room((c + 1).min(COLUMNS - 1), r)];
    let east = if c + 1 < COLUMNS {
        &east_cells[..]
    } else {
        &east_cells[..1]
    };
    let east_door = (c + 1 < COLUMNS).then_some(mid_z);
    b.wall(true, bb.max.x, bb.min.z, bb.max.z, east_door, &paint, east);
    if r == 0 {
        b.wall(false, bb.max.z, bb.min.x, bb.max.x, None, &paint, &[here]);
    }
    let south_cells = [here, room(c, (r + 1).min(ROWS - 1))];
    let south = if r + 1 < ROWS {
        &south_cells[..]
    } else {
        &south_cells[..1]
    };
    let south_door = (r + 1 < ROWS && CROSS_DOORS.contains(&c)).then_some(mid_x);
    b.wall(
        false, bb.min.z, bb.min.x, bb.max.x, south_door, &paint, south,
    );
}

#[inline(never)]
pub(crate) fn house_scene_with_cache(seed: u64) -> (Scene, HouseLayout, MaterialCache) {
    house_scene_with_cache_probes(seed, true)
}

#[inline(never)]
pub(crate) fn house_scene_with_cache_probes(
    seed: u64,
    prebake_probes: bool,
) -> (Scene, HouseLayout, MaterialCache) {
    let seed = seed.max(1);
    let mut s = Scene::new();
    s.ev100 = EV100;
    s.ambient_lux = AMBIENT_LUX;
    s.clear = [0.02, 0.02, 0.03, 1.0];
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let floor_grid = s.add_mesh(build_wear_floor_mesh(20));
    let bevel_cube = s.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.015, 2));
    let bulb = s.add_mesh(Mesh::sphere(0.055, 8, 12));
    let shade = s.add_mesh(Mesh::drum_shade(0.21, 0.22, 24));
    let pendant = Luminaire::house_linen_drum();
    let shade_ies = s.add_ies_profile(pendant.profile());
    let mut b = Builder {
        s,
        level: Level::new(),
        cube,
        bevel_cube,
    };
    for r in 0..ROWS {
        for c in 0..COLUMNS {
            b.level.add_cell(room_bounds(c, r));
        }
    }

    let mut materials = MaterialCache::progressive();
    let ceiling = triplanar_or_fallback(&mut materials, &mut b.s, "lime-plaster", Finish::Raw, 1);
    let leaf = triplanar_or_fallback(&mut materials, &mut b.s, "walnut", Finish::Varnished, 3);
    let mut ceilings = Vec::new();
    let mut tiles = Vec::new();
    let mut lod_nodes = Vec::new();
    let mut scanned_slots = Vec::new();
    let fixtures = RoomFixtures::build(&mut b.s, &mut materials, bulb, shade, shade_ies, seed);
    let pendant_spectrum = pendant.light_spectrum();
    let mut all_traffic: Vec<Vec<[f64; 2]>> = Vec::new();

    for r in 0..ROWS {
        for c in 0..COLUMNS {
            let here = room(c, r);
            let bb = room_bounds(c, r);
            let room_seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(((here.0 as u64) + 1).wrapping_mul(1_442_695_040_888_963_407))
                | 1;
            build_room_shell(
                &mut b,
                &mut materials,
                floor_grid,
                &ceiling,
                c,
                r,
                here,
                bb,
                room_seed,
                &mut ceilings,
                &mut tiles,
            );
            furnish_room(
                &mut b,
                &fixtures,
                &pendant_spectrum,
                c,
                r,
                here,
                bb,
                room_centre(c, r),
                room_seed,
                &mut lod_nodes,
                &mut scanned_slots,
                &mut all_traffic,
            );
        }
    }

    let doors = build_house_doors(&mut b, &leaf);
    let wear_geo = bake_house_wear(&mut b.s, all_traffic, seed);
    let player = add_hidden_player_markers(&mut b.s, bulb, cube);

    b.s.medium = house_interior_dust(&b.level);

    let mut look = Look::realistic();
    look.flags.probes = prebake_probes;
    look.apply_to_scene_with_level(&mut b.s, &b.level);

    let acoustic_layout =
        crate::house_acoustic::encode_house_acoustic_layout(&b.level, &doors, &scanned_slots);

    let layout = HouseLayout {
        level: b.level,
        doors,
        ceilings,
        tiles,
        player,
        lod_nodes,
        seed,
        scanned_slots,
        prop_colliders: Vec::new(),
        acoustic_layout,
        wear_geometry: Some(wear_geo),
    };
    (b.s, layout, materials)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test house is a 5 × 2 grid: ten rooms, one lamp each. Four
    /// doorways along each row (eight) plus three across the middle make
    /// eleven, each with its own door.
    #[test]
    fn the_house_has_ten_rooms_and_eleven_doorways() {
        let (scene, layout) = house_scene();
        assert_eq!(layout.level.cells.len(), 10);
        assert_eq!(scene.lights.len(), 10);
        assert_eq!(layout.level.portals.len(), 8 + CROSS_DOORS.len());
        assert_eq!(layout.doors.len(), layout.level.portals.len());
        assert!(layout.level.portals.iter().all(|p| p.open));
    }

    /// Rooms are numbered along the front row, then the back row, and each
    /// room's box is 4 m square and 2.6 m tall, the back row behind (−z)
    /// the front.
    #[test]
    fn rooms_tile_the_floor_plan() {
        assert_eq!(room(0, 0), CellId(0));
        assert_eq!(room(4, 0), CellId(4));
        assert_eq!(room(0, 1), CellId(5));
        let b = room_bounds(1, 1);
        assert_eq!(b.min, Vec3::new(4.0, 0.0, -8.0));
        assert_eq!(b.max, Vec3::new(8.0, HEIGHT, -4.0));
        assert_eq!(room_centre(1, 1), Vec3::new(6.0, 0.0, -6.0));
    }

    /// Every room in the house is furnished and dressed with distance LOD nodes
    /// carrying strictly descending finite positive `below_pixels` thresholds
    /// and scanned CC0 placement slots.
    #[test]
    fn every_room_is_furnished_with_lods_and_scanned_slots() {
        let (scene, layout) = house_scene();
        assert!(
            layout.lod_nodes.len() > 30,
            "expected furnished rooms to contribute >30 LOD nodes, got {}",
            layout.lod_nodes.len()
        );
        for &node_id in &layout.lod_nodes {
            let node = scene.node(node_id);
            assert!(!node.lod.is_empty());
            let mut prev = f64::INFINITY;
            for lvl in &node.lod {
                assert!(lvl.below_pixels.is_finite() && lvl.below_pixels > 0.0);
                assert!(
                    lvl.below_pixels < prev,
                    "LOD thresholds must strictly descend"
                );
                prev = lvl.below_pixels;
            }
        }
        assert!(
            layout.scanned_slots.len() >= 10,
            "expected scanned CC0 slots across rooms, got {}",
            layout.scanned_slots.len()
        );
    }

    /// Building the furnished house twice with the same seed yields identical
    /// scene node transforms and scanned placement slots, whereas a distinct
    /// seed varies the deterministic room dressing.
    #[test]
    fn same_seed_gives_identical_house_and_different_seeds_differ() {
        let (scene_a, layout_a) = house_scene_with_seed(DEFAULT_HOUSE_SEED);
        let (scene_b, layout_b) = house_scene_with_seed(DEFAULT_HOUSE_SEED);
        assert_eq!(layout_a.seed, DEFAULT_HOUSE_SEED);
        assert_eq!(scene_a.nodes.len(), scene_b.nodes.len());
        assert_eq!(layout_a.scanned_slots, layout_b.scanned_slots);
        for (a, b) in scene_a.nodes.iter().zip(scene_b.nodes.iter()) {
            assert_eq!(a.transform, b.transform);
            assert_eq!(a.mesh, b.mesh);
        }

        let (scene_other, layout_other) = house_scene_with_seed(202);
        assert_eq!(layout_other.seed, 202);
        let transforms_differ = scene_a.nodes.len() != scene_other.nodes.len()
            || layout_a.scanned_slots != layout_other.scanned_slots
            || scene_a
                .nodes
                .iter()
                .zip(scene_other.nodes.iter())
                .any(|(a, b)| a.transform != b.transform);
        assert!(
            transforms_differ,
            "different house seeds should vary room dressing placements"
        );
    }

    /// Applying a decoded `.sbmesh` model upgrades every matching room slot,
    /// hides procedural fallbacks, attaches embedded LOD levels, and appends
    /// the lowest-LOD physics collider.
    #[test]
    fn apply_scanned_model_upgrades_slots_with_lods_and_colliders() {
        let (mut scene, mut layout, mut materials) = house_scene_with_cache(DEFAULT_HOUSE_SEED);
        let slot_id = layout.scanned_slots[0].id;
        let matching_before = layout
            .scanned_slots
            .iter()
            .filter(|s| s.id == slot_id)
            .count();
        let old_nodes: Vec<NodeId> = layout
            .scanned_slots
            .iter()
            .filter(|s| s.id == slot_id)
            .flat_map(|s| s.fallback_nodes.iter().copied())
            .collect();

        let hi = TriMesh::sphere(0.12, 8, 12);
        let lo = TriMesh::cuboid(Vec3::new(0.24, 0.24, 0.24));
        let model = Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: Mesh::from_trimesh(&hi),
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 48.0,
                error_m: 0.002,
                parts: std::vec![simbiguity_render::Part {
                    mesh: Mesh::from_trimesh(&lo),
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: Some(lo),
            catalog_materials: std::vec![std::string::String::from("porcelain")],
        };

        let upgraded =
            apply_scanned_model(&mut scene, &mut layout, &mut materials, slot_id, &model);
        assert_eq!(upgraded, matching_before);
        assert_eq!(layout.prop_colliders.len(), matching_before);
        for old in old_nodes {
            assert!(!scene.node(old).visible);
        }
        for slot in layout.scanned_slots.iter().filter(|s| s.id == slot_id) {
            assert!(!slot.fallback_nodes.is_empty());
            for &n in &slot.fallback_nodes {
                assert!(scene.node(n).visible);
                assert_eq!(scene.node(n).lod.len(), 1);
                assert!((scene.node(n).lod[0].below_pixels - 48.0).abs() < 1e-6);
            }
        }
    }

    /// The map-only extras start hidden in the walk view: door leaves
    /// (doors start open), doorway markers and the player marker.
    #[test]
    fn map_extras_start_hidden() {
        let (scene, layout) = house_scene();
        for d in &layout.doors {
            assert!(!scene.node(d.leaf).visible);
            assert!(!scene.node(d.marker).visible);
        }
        assert!(layout.player.iter().all(|&n| !scene.node(n).visible));
    }

    /// Acceptance test (`target`, ≤ 1.05): interleaved ratio of house frame
    /// command encoding with derived geometric luminaires vs the legacy
    /// hand-drawn `IesProfile::drum_shade` preset stays within 1.05×, and the
    /// house packs at most 1 IES LUT row.
    #[test]
    #[ignore = "same_run_ratio"]
    fn luminaire_house_encode_cost_ratio() {
        use crate::house::HouseView;
        use simbiguity_render::IesProfile;

        const MAX_RATIO: f64 = 1.05;
        let view = core::cell::RefCell::new(HouseView::new());
        assert!(
            view.borrow().scene.ies_profiles.len() <= 1,
            "house should pack at most 1 IES LUT row, got {}",
            view.borrow().scene.ies_profiles.len()
        );
        let legacy_profiles = core::cell::RefCell::new(std::vec![IesProfile::drum_shade()]);
        let derived_active = core::cell::Cell::new(true);

        // Warm up caches so steady-state frame encoding is measured on the same
        // hot HouseView allocation without two-heap cache/TLB asymmetry or
        // per-round Vec<IesProfile>::clone_from heap noise.
        for _ in 0..4 {
            let mut v = view.borrow_mut();
            let _ = v.encode(1280, 720);
            core::mem::swap(
                &mut v.scene.ies_profiles,
                &mut *legacy_profiles.borrow_mut(),
            );
            let _ = v.encode(1280, 720);
            core::mem::swap(
                &mut v.scene.ies_profiles,
                &mut *legacy_profiles.borrow_mut(),
            );
        }

        // Batch 8 encodes per half-round across 25 interleaved rounds using O(1)
        // profile swaps so neither side pays asymmetric Vec clone overhead and
        // rare VM timer/scheduler jitter stays isolated in the median.
        const ENCODES_PER_HALF: usize = 8;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            25,
            || {
                let mut v = view.borrow_mut();
                if !derived_active.get() {
                    core::mem::swap(
                        &mut v.scene.ies_profiles,
                        &mut *legacy_profiles.borrow_mut(),
                    );
                    derived_active.set(true);
                }
                for _ in 0..ENCODES_PER_HALF {
                    let words = v.encode(1280, 720);
                    let _ = core::hint::black_box(words.len());
                }
            },
            || {
                let mut v = view.borrow_mut();
                if derived_active.get() {
                    core::mem::swap(
                        &mut v.scene.ies_profiles,
                        &mut *legacy_profiles.borrow_mut(),
                    );
                    derived_active.set(false);
                }
                for _ in 0..ENCODES_PER_HALF {
                    let words = v.encode(1280, 720);
                    let _ = core::hint::black_box(words.len());
                }
            },
        );
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "luminaire_house_encode_cost_ratio",
        ) {
            panic!("{msg}");
        }
    }
}
