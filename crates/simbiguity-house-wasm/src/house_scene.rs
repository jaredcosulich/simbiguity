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

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::portals::Level;
use simbiguity_render::{
    Aabb, CellId, Finish, IesProfile, LightSource, LodLevel, Look, Material, MaterialCache, Mesh,
    MeshId, NodeId, Scene,
};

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
}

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

struct Builder {
    s: Scene,
    level: Level,
    cube: MeshId,
    bevel_cube: MeshId,
}

impl Builder {
    /// A box from `min` to `max` in the given rooms.
    #[inline(never)]
    fn slab(&mut self, min: Vec3, max: Vec3, material: Material, rooms: &[CellId]) -> NodeId {
        self.box_with_mesh(self.cube, min, max, material, rooms)
    }

    /// A bevelled furniture/prop box from `min` to `max` in the given rooms.
    #[inline(never)]
    fn bevel_slab(&mut self, min: Vec3, max: Vec3, material: Material, rooms: &[CellId]) -> NodeId {
        self.box_with_mesh(self.bevel_cube, min, max, material, rooms)
    }

    fn box_with_mesh(
        &mut self,
        mesh: MeshId,
        min: Vec3,
        max: Vec3,
        material: Material,
        rooms: &[CellId],
    ) -> NodeId {
        let size = max - min;
        let centre = (min + max) * 0.5;
        let t = Mat4::translation(centre) * Mat4::scale(size);
        let n = self.s.add_node(mesh, t, material);
        for &r in rooms {
            self.level.place(r, n);
        }
        n
    }

    /// A wall along x (constant z) from `x0` to `x1`, with a doorway centred
    /// at `door_x` if given.
    fn wall_x(
        &mut self,
        z: f64,
        x0: f64,
        x1: f64,
        door_x: Option<f64>,
        m: Material,
        rooms: &[CellId],
    ) {
        let h = WALL * 0.5;
        match door_x {
            None => {
                self.slab(
                    Vec3::new(x0, 0.0, z - h),
                    Vec3::new(x1, HEIGHT, z + h),
                    m,
                    rooms,
                );
            }
            Some(d) => {
                let (a, b) = (d - DOOR_WIDTH * 0.5, d + DOOR_WIDTH * 0.5);
                self.slab(
                    Vec3::new(x0, 0.0, z - h),
                    Vec3::new(a, HEIGHT, z + h),
                    m,
                    rooms,
                );
                self.slab(
                    Vec3::new(b, 0.0, z - h),
                    Vec3::new(x1, HEIGHT, z + h),
                    m,
                    rooms,
                );
                self.slab(
                    Vec3::new(a, DOOR_HEIGHT, z - h),
                    Vec3::new(b, HEIGHT, z + h),
                    m,
                    rooms,
                );
            }
        }
    }

    /// A wall along z (constant x) from `z0` to `z1` (z0 < z1), with a
    /// doorway centred at `door_z` if given.
    #[inline(never)]
    fn wall_z(
        &mut self,
        x: f64,
        z0: f64,
        z1: f64,
        door_z: Option<f64>,
        m: Material,
        rooms: &[CellId],
    ) {
        let h = WALL * 0.5;
        match door_z {
            None => {
                self.slab(
                    Vec3::new(x - h, 0.0, z0),
                    Vec3::new(x + h, HEIGHT, z1),
                    m,
                    rooms,
                );
            }
            Some(d) => {
                let (a, b) = (d - DOOR_WIDTH * 0.5, d + DOOR_WIDTH * 0.5);
                self.slab(
                    Vec3::new(x - h, 0.0, z0),
                    Vec3::new(x + h, HEIGHT, a),
                    m,
                    rooms,
                );
                self.slab(
                    Vec3::new(x - h, 0.0, b),
                    Vec3::new(x + h, HEIGHT, z1),
                    m,
                    rooms,
                );
                self.slab(
                    Vec3::new(x - h, DOOR_HEIGHT, a),
                    Vec3::new(x + h, HEIGHT, b),
                    m,
                    rooms,
                );
            }
        }
    }
}

/// Builds the house scene and its layout.
pub fn house_scene() -> (Scene, HouseLayout) {
    let mut s = Scene::new();
    s.ev100 = EV100;
    s.ambient_lux = AMBIENT_LUX;
    s.clear = [0.02, 0.02, 0.03, 1.0];
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bevel_cube = s.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.015, 2));
    let ball_full = s.add_mesh(Mesh::sphere(0.18, 24, 32));
    let ball_mid = s.add_mesh(Mesh::sphere(0.18, 10, 14));
    let ball_low = s.add_mesh(Mesh::sphere(0.18, 4, 6));
    let bulb = s.add_mesh(Mesh::sphere(0.055, 8, 12));
    let shade = s.add_mesh(Mesh::drum_shade(0.21, 0.22, 24));
    let shade_ies = s.add_ies_profile(IesProfile::drum_shade());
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

    let mut materials = MaterialCache::default();
    let fallback = |id: &str, finish: Finish, seed: u64| {
        simbiguity_render::catalog_material(id, finish, 0.0, seed)
    };
    let ceiling = materials
        .material_triplanar(&mut b.s, "lime-plaster", Finish::Raw, 0.0, 1)
        .unwrap_or_else(|_| fallback("lime-plaster", Finish::Raw, 1));
    let brass = materials
        .material(&mut b.s, "brass", Finish::Polished, 0.0, 2)
        .unwrap_or_else(|_| fallback("brass", Finish::Polished, 2));
    let leaf = materials
        .material_triplanar(&mut b.s, "walnut", Finish::Varnished, 0.0, 3)
        .unwrap_or_else(|_| fallback("walnut", Finish::Varnished, 3));
    let mut ceilings = Vec::new();
    let mut tiles = Vec::new();
    let mut lod_nodes = Vec::new();

    for r in 0..ROWS {
        for c in 0..COLUMNS {
            let here = room(c, r);
            let bb = room_bounds(c, r);
            let room_seed = (here.0 as u64) * 16 + 10;
            // Lime plaster walls tinted softly per room so every room stays distinct.
            let paint = materials
                .material_triplanar(&mut b.s, "lime-plaster", Finish::Raw, 0.0, room_seed)
                .unwrap_or_else(|_| fallback("lime-plaster", Finish::Raw, room_seed))
                .with_tint(PAINT[here.0]);
            let floor = materials
                .floorboards(&mut b.s, Finish::Raw, 0.0, room_seed + 1, true)
                .unwrap_or_else(|_| fallback("oak", Finish::Raw, room_seed + 1));
            let tabletop = materials
                .material_triplanar(&mut b.s, "oak", Finish::Varnished, 0.0, room_seed + 2)
                .unwrap_or_else(|_| fallback("oak", Finish::Varnished, room_seed + 2));
            b.slab(
                Vec3::new(bb.min.x, -0.05, bb.min.z),
                Vec3::new(bb.max.x, 0.0, bb.max.z),
                floor,
                &[here],
            );
            let ceil = b.slab(
                Vec3::new(bb.min.x, HEIGHT, bb.min.z),
                Vec3::new(bb.max.x, HEIGHT + 0.05, bb.max.z),
                ceiling,
                &[here],
            );
            ceilings.push(ceil);
            let tile = b.slab(
                Vec3::new(bb.min.x + 0.05, -0.12, bb.min.z + 0.05),
                Vec3::new(bb.max.x - 0.05, -0.08, bb.max.z - 0.05),
                Material::unlit([0.3, 0.31, 0.34]),
                &[],
            );
            tiles.push(tile);

            // Walls. Each shared wall is built once, by the room on its
            // left (−x) or front (+z), and placed in both rooms.
            let mid_z = (bb.min.z + bb.max.z) * 0.5;
            let mid_x = (bb.min.x + bb.max.x) * 0.5;
            if c == 0 {
                b.wall_z(bb.min.x, bb.min.z, bb.max.z, None, paint, &[here]);
            }
            let east: Vec<CellId> = if c + 1 < COLUMNS {
                vec![here, room(c + 1, r)]
            } else {
                vec![here]
            };
            let east_door = (c + 1 < COLUMNS).then_some(mid_z);
            b.wall_z(bb.max.x, bb.min.z, bb.max.z, east_door, paint, &east);
            if r == 0 {
                b.wall_x(bb.max.z, bb.min.x, bb.max.x, None, paint, &[here]);
            }
            let south: Vec<CellId> = if r + 1 < ROWS {
                vec![here, room(c, r + 1)]
            } else {
                vec![here]
            };
            let south_door = (r + 1 < ROWS && CROSS_DOORS.contains(&c)).then_some(mid_x);
            b.wall_x(bb.min.z, bb.min.x, bb.max.x, south_door, paint, &south);

            // A bevelled oak table, two pine stools, brass balls with levels of
            // detail, and the lamp.
            let ctr = room_centre(c, r);
            let off = Vec3::new(0.6, 0.0, 0.9);
            let t = ctr + off;
            b.bevel_slab(
                t + Vec3::new(-0.6, 0.72, -0.4),
                t + Vec3::new(0.6, 0.76, 0.4),
                tabletop,
                &[here],
            );
            for (leg_i, (dx, dz)) in [(-0.5, -0.3), (0.5, -0.3), (-0.5, 0.3), (0.5, 0.3)]
                .into_iter()
                .enumerate()
            {
                let leg_mat = materials
                    .material_triplanar(
                        &mut b.s,
                        "oak",
                        Finish::Varnished,
                        0.0,
                        room_seed + 3 + leg_i as u64,
                    )
                    .unwrap_or(tabletop);
                let p = t + Vec3::new(dx, 0.0, dz);
                b.bevel_slab(
                    p + Vec3::new(-0.03, 0.0, -0.03),
                    p + Vec3::new(0.03, 0.72, 0.03),
                    leg_mat,
                    &[here],
                );
            }
            for (stool_i, dx) in [-0.9, 0.9].into_iter().enumerate() {
                let stool_seed = room_seed + 8 + stool_i as u64;
                let stool_mat = materials
                    .material_triplanar(&mut b.s, "pine", Finish::Raw, 0.0, stool_seed)
                    .unwrap_or_else(|_| fallback("pine", Finish::Raw, stool_seed));
                let p = t + Vec3::new(dx, 0.0, 0.0);
                b.bevel_slab(
                    p + Vec3::new(-0.2, 0.0, -0.2),
                    p + Vec3::new(0.2, 0.45, 0.2),
                    stool_mat,
                    &[here],
                );
            }
            for (i, dx) in [-0.35, 0.0, 0.35].into_iter().enumerate() {
                let p = t + Vec3::new(dx, 0.76 + 0.18, 0.1 * i as f64 - 0.1);
                let n = b.s.add_node(ball_full, Mat4::translation(p), brass);
                b.s.node_mut(n).lod = vec![
                    LodLevel {
                        mesh: ball_mid,
                        below_pixels: 120.0,
                    },
                    LodLevel {
                        mesh: ball_low,
                        below_pixels: 40.0,
                    },
                ];
                b.level.place(here, n);
                lod_nodes.push(n);
            }
            let lamp = Vec3::new(ctr.x, HEIGHT - 0.42, ctr.z);
            let n = b.s.add_node(
                bulb,
                Mat4::translation(lamp),
                Material::unlit([1.0, 0.88, 0.68]).with_emissive(1.0),
            );
            b.level.place(here, n);
            let shade_mat = Material::emissive([0.96, 0.86, 0.68], 0.92, 4.5);
            let shade_node = b.s.add_node(shade, Mat4::translation(lamp), shade_mat);
            b.level.place(here, shade_node);
            b.slab(
                lamp + Vec3::new(-0.005, 0.0, -0.005),
                Vec3::new(lamp.x + 0.005, HEIGHT, lamp.z + 0.005),
                Material::unlit([0.1, 0.1, 0.1]).with_emissive(0.01),
                &[here],
            );
            b.s.lights.push(
                LightSource::sphere(lamp, 0.06, LAMP_LUMENS, LAMP_RANGE, [1.0, 0.84, 0.62])
                    .with_ies(shade_ies, -Vec3::Y),
            );
        }
    }

    // Portals and their doors, in the order: along each row, then across.
    let mut doors = Vec::new();
    let mut add_door =
        |b: &mut Builder, a: CellId, bb: CellId, poly: Vec<Vec3>, lo: Vec3, hi: Vec3| {
            let portal = b.level.add_portal(a, bb, poly);
            let leaf = b.bevel_slab(lo, hi, leaf, &[a, bb]);
            b.s.node_mut(leaf).visible = false;
            let marker = b.slab(
                lo - Vec3::new(0.06, 0.0, 0.06),
                Vec3::new(hi.x + 0.06, 0.05, hi.z + 0.06),
                Material::unlit([1.0, 0.85, 0.2]),
                &[],
            );
            b.s.node_mut(marker).visible = false;
            doors.push(Door {
                portal,
                leaf,
                marker,
            });
        };
    for r in 0..ROWS {
        for c in 0..COLUMNS - 1 {
            let x = (c + 1) as f64 * ROOM;
            let z = room_centre(c, r).z;
            let (z0, z1) = (z - DOOR_WIDTH * 0.5, z + DOOR_WIDTH * 0.5);
            let poly = vec![
                Vec3::new(x, 0.0, z0),
                Vec3::new(x, 0.0, z1),
                Vec3::new(x, DOOR_HEIGHT, z1),
                Vec3::new(x, DOOR_HEIGHT, z0),
            ];
            let h = WALL * 0.3;
            add_door(
                &mut b,
                room(c, r),
                room(c + 1, r),
                poly,
                Vec3::new(x - h, 0.0, z0),
                Vec3::new(x + h, DOOR_HEIGHT, z1),
            );
        }
    }
    for c in CROSS_DOORS {
        let z = -ROOM;
        let x = room_centre(c, 0).x;
        let (x0, x1) = (x - DOOR_WIDTH * 0.5, x + DOOR_WIDTH * 0.5);
        let poly = vec![
            Vec3::new(x0, 0.0, z),
            Vec3::new(x1, 0.0, z),
            Vec3::new(x1, DOOR_HEIGHT, z),
            Vec3::new(x0, DOOR_HEIGHT, z),
        ];
        let h = WALL * 0.3;
        add_door(
            &mut b,
            room(c, 0),
            room(c, 1),
            poly,
            Vec3::new(x0, 0.0, z - h),
            Vec3::new(x1, DOOR_HEIGHT, z + h),
        );
    }

    let marker = b.s.add_node(
        bulb,
        Mat4::translation(Vec3::ZERO),
        Material::unlit([1.0, 0.25, 0.2]),
    );
    let gaze =
        b.s.add_node(cube, Mat4::IDENTITY, Material::unlit([1.0, 0.25, 0.2]));
    for n in [marker, gaze] {
        b.s.node_mut(n).visible = false;
    }

    Look::realistic().apply_to_scene_with_level(&mut b.s, &b.level);

    let layout = HouseLayout {
        level: b.level,
        doors,
        ceilings,
        tiles,
        player: [marker, gaze],
        lod_nodes,
    };
    (b.s, layout)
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

    /// Each room has three brass balls with two simpler stand-ins each,
    /// switching at 120 px and 40 px tall: thirty level-of-detail objects.
    #[test]
    fn every_room_has_three_balls_with_levels_of_detail() {
        let (scene, layout) = house_scene();
        assert_eq!(layout.lod_nodes.len(), 30);
        let ball = scene.node(layout.lod_nodes[0]);
        let below: Vec<f64> = ball.lod.iter().map(|l| l.below_pixels).collect();
        assert_eq!(below, [120.0, 40.0]);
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
}
