//! Rooms and doorways: drawing only what you could see through them.
//!
//! Indoors, walls hide almost everything. Stand in the kitchen and the
//! bedroom upstairs is invisible however close it is, unless a chain of
//! open doorways lines up between you and it. The **cells-and-portals**
//! technique turns that observation into an exact, cheap test:
//!
//! - A level is split into **cells** (rooms), each a box of space.
//! - Cells are joined by **portals**: flat convex openings (a doorway, a
//!   window) that you can see through. Walls are everything else.
//! - Start in the camera's cell with the camera's whole frustum. For every
//!   open portal out of it, clip the portal to the frustum. If anything is
//!   left, you can see into the next cell, but only through that clipped
//!   opening, so recurse into it with the narrower frustum through the
//!   opening ([`Frustum::through_polygon`]).
//!
//! Each room is then drawn only if it was reached, and each object in it
//! only if its box is inside one of the frustums it was reached through.
//! A closed door simply makes its portal stop being a way through.
//!
//! The same graph decides which lights matter: a lamp only lights the
//! rooms its light can reach through open portals ([`Level::light_reach`]).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::cull::{centroid, polygon_normal, Frustum, CULL_EPSILON};
use crate::pick::Aabb;
use crate::scene::{NodeId, Scene, MAX_LIGHTS};

/// A cell (room) in a [`Level`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellId(pub usize);

/// Sentinel [`CellId`] representing the outdoors on the far side of an
/// exterior portal ([`Level::add_exterior_portal`]).
pub const OUTSIDE_CELL: CellId = CellId(usize::MAX);

/// The deepest chain of portals followed. A house never needs more; it
/// stops a pathological level (two mirrors facing) from running forever.
pub const MAX_PORTAL_DEPTH: usize = 32;

/// How close to a doorway (metres) the eye counts as standing in it. A
/// camera cannot see anything nearer than its near plane (a few
/// centimetres), so a doorway this close is clipped out of the view even
/// though you are looking straight through it. Within this reach the
/// doorway is treated as wide open: the room beyond is seen through the
/// whole view, which may draw a little extra but never leaves a hole.
pub const DOORWAY_REACH: f64 = 0.3;

/// One room: the box of space it fills and what stands in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// The room's space. Neighbouring cells share a wall face.
    pub bounds: Aabb,
    /// Nodes in (or touching) this room. A wall between two rooms belongs
    /// to both.
    pub nodes: Vec<NodeId>,
}

/// An opening between two cells.
#[derive(Debug, Clone, PartialEq)]
pub struct Portal {
    /// One side.
    pub a: CellId,
    /// The other side.
    pub b: CellId,
    /// The opening's corners, a flat convex polygon lying in the wall the
    /// two cells share.
    pub polygon: Vec<Vec3>,
    /// A closed door blocks sight (and light) through the portal.
    pub open: bool,
}

impl Portal {
    /// `true` when this portal opens from [`Self::a`] onto the outdoors.
    pub fn is_exterior(&self) -> bool {
        self.b == OUTSIDE_CELL
    }

    /// The cell on the other side from `from`, if `from` is one side of an
    /// interior portal. Exterior portals return `None` here.
    pub fn other(&self, from: CellId) -> Option<CellId> {
        if self.is_exterior() {
            return None;
        }
        if from == self.a {
            Some(self.b)
        } else if from == self.b {
            Some(self.a)
        } else {
            None
        }
    }
}

/// Rooms joined by doorways, with optional exterior portals opening onto the
/// outdoor world.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Level {
    /// The rooms, indexed by [`CellId`].
    pub cells: Vec<Cell>,
    /// The openings between them (and between cells and the outdoors).
    pub portals: Vec<Portal>,
    /// Exterior nodes (such as a building's outer shell and roof) visible from
    /// outdoors and through open exterior portals.
    pub outside_nodes: Vec<NodeId>,
}

/// One way a cell was seen: through which frustum.
#[derive(Debug, Clone, PartialEq)]
pub struct Visit {
    /// The cell reached.
    pub cell: CellId,
    /// The region of it that is visible.
    pub frustum: Frustum,
    /// The portal crossed to get here (`None` for the camera's own cell).
    pub via: Option<usize>,
    /// The visible part of that portal: the opening clipped to the view.
    pub opening: Vec<Vec3>,
}

/// What [`Level::visibility`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Visibility {
    /// Every cell reached and how, in the order they were reached.
    pub visits: Vec<Visit>,
    /// `true` for each node of the scene that should be drawn.
    pub nodes: Vec<bool>,
    /// `true` for each cell reached at least once.
    pub cells: Vec<bool>,
    /// Indices into the scene's `lights` worth sending, at most
    /// [`MAX_LIGHTS`], nearest the eye first.
    pub lights: Vec<usize>,
    /// `true` when the outdoors is visible (either standing outside every cell
    /// or looking through an open exterior portal).
    pub outside: bool,
    /// Narrowed frustums through which the outdoors was reached, used to cull
    /// outdoor instance sets and grass.
    pub outside_frustums: Vec<Frustum>,
}

impl Visibility {
    /// How many cells were reached.
    pub fn cell_count(&self) -> usize {
        self.cells.iter().filter(|&&c| c).count()
    }

    /// How many nodes survive culling.
    pub fn node_count(&self) -> usize {
        self.nodes.iter().filter(|&&n| n).count()
    }

    /// How many portals were looked through (a portal seen along two
    /// different chains counts twice).
    pub fn portals_traversed(&self) -> usize {
        self.visits.iter().filter(|v| v.via.is_some()).count()
    }

    /// Every node the camera's frustum alone keeps: the answer without
    /// portals, for scenes that have no level, or a camera outdoors.
    pub fn frustum_only(scene: &Scene, frustum: &Frustum) -> Visibility {
        let mesh_bounds: Vec<Aabb> = scene.meshes.iter().map(|m| m.bounds()).collect();
        let nodes = scene
            .nodes
            .iter()
            .map(|n| {
                n.visible
                    && frustum
                        .intersects_aabb(&mesh_bounds[n.mesh.0 as usize].transformed(&n.transform))
            })
            .collect();
        Visibility {
            visits: Vec::new(),
            nodes,
            cells: Vec::new(),
            lights: (0..scene.lights.len().min(MAX_LIGHTS)).collect(),
            outside: true,
            outside_frustums: vec![frustum.clone()],
        }
    }
}

impl Level {
    /// An empty level.
    pub fn new() -> Level {
        Level::default()
    }

    /// Adds a room filling `bounds`.
    pub fn add_cell(&mut self, bounds: Aabb) -> CellId {
        self.cells.push(Cell {
            bounds,
            nodes: Vec::new(),
        });
        CellId(self.cells.len() - 1)
    }

    /// Adds an open portal between `a` and `b`; returns its index.
    pub fn add_portal(&mut self, a: CellId, b: CellId, polygon: Vec<Vec3>) -> usize {
        self.portals.push(Portal {
            a,
            b,
            polygon,
            open: true,
        });
        self.portals.len() - 1
    }

    /// Adds an open exterior portal connecting `cell` to the outdoors; returns
    /// its index in [`Self::portals`].
    pub fn add_exterior_portal(&mut self, cell: CellId, polygon: Vec<Vec3>) -> usize {
        self.add_portal(cell, OUTSIDE_CELL, polygon)
    }

    /// Records that `node` stands in `cell`.
    pub fn place(&mut self, cell: CellId, node: NodeId) {
        if let Some(c) = self.cells.get_mut(cell.0) {
            c.nodes.push(node);
        }
    }

    /// Records that `node` belongs to the outdoors (for instance, a cottage's
    /// exterior walls and roof) rather than an interior cell.
    pub fn place_outside(&mut self, node: NodeId) {
        self.outside_nodes.push(node);
    }

    /// `true` when this level declares exterior portals or outside nodes.
    fn has_exterior(&self) -> bool {
        !self.outside_nodes.is_empty() || self.portals.iter().any(Portal::is_exterior)
    }

    /// The first cell whose box holds `p`, if any.
    pub fn cell_at(&self, p: Vec3) -> Option<CellId> {
        self.cells
            .iter()
            .position(|c| inside(&c.bounds, p, 0.0))
            .map(CellId)
    }

    /// What can be seen from `eye` with the camera frustum `view`, and
    /// which of the scene's lights matter.
    ///
    /// When the level has no exterior portals or outside nodes, an eye outside
    /// every cell falls back to [`Visibility::frustum_only`]. When exterior
    /// portals are present, standing outside draws outside nodes by `view` and
    /// enters interior cells only through visible open exterior portals.
    pub fn visibility(&self, scene: &Scene, eye: Vec3, view: &Frustum) -> Visibility {
        let mut walk = crate::portals_query::PortalWalk::new(eye);

        if let Some(start) = self.cell_at(eye) {
            self.visit_and_recurse(start, None, view.clone(), Vec::new(), &mut walk);
        } else if !self.has_exterior() {
            return Visibility::frustum_only(scene, view);
        } else {
            self.traverse_from_outside(view, &mut walk);
        }

        let mesh_bounds: Vec<Aabb> = scene.meshes.iter().map(|m| m.bounds()).collect();
        let mut cells = vec![false; self.cells.len()];
        let mut nodes = vec![false; scene.nodes.len()];
        for v in &walk.visits {
            cells[v.cell.0] = true;
            crate::portals_query::mark_visible_nodes(
                scene,
                &mesh_bounds,
                &self.cells[v.cell.0].nodes,
                core::slice::from_ref(&v.frustum),
                &mut nodes,
            );
        }
        if walk.outside {
            crate::portals_query::mark_visible_nodes(
                scene,
                &mesh_bounds,
                &self.outside_nodes,
                &walk.outside_frustums,
                &mut nodes,
            );
        }
        let lights = self.frame_lights_with_outside(scene, eye, &cells, walk.outside);
        Visibility {
            visits: walk.visits,
            nodes,
            cells,
            lights,
            outside: walk.outside,
            outside_frustums: walk.outside_frustums,
        }
    }

    pub(crate) fn recurse(
        &self,
        cell: CellId,
        frustum: &Frustum,
        walk: &mut crate::portals_query::PortalWalk,
    ) {
        if walk.path.len() > MAX_PORTAL_DEPTH {
            return;
        }
        for (i, portal) in self.portals.iter().enumerate() {
            if !portal.open {
                continue;
            }
            if portal.is_exterior() {
                if portal.a != cell {
                    continue;
                }
                if let Some((narrowed, _)) = walk.clip_portal(frustum, &portal.polygon) {
                    walk.outside = true;
                    walk.outside_frustums.push(narrowed);
                }
                continue;
            }
            let Some(next) = portal.other(cell) else {
                continue;
            };
            if walk.path.contains(&next) {
                continue; // never look back into a room on this chain
            }
            let Some((narrowed, opening)) = walk.clip_portal(frustum, &portal.polygon) else {
                continue;
            };
            self.visit_and_recurse(next, Some(i), narrowed, opening, walk);
        }
    }
}

/// `p` within `b`, grown by `margin`.
pub(crate) fn inside(b: &Aabb, p: Vec3, margin: f64) -> bool {
    p.x >= b.min.x - margin
        && p.x <= b.max.x + margin
        && p.y >= b.min.y - margin
        && p.y <= b.max.y + margin
        && p.z >= b.min.z - margin
        && p.z <= b.max.z + margin
}

/// Where (as a fraction of `dir`) the line `from + dir·t`, already inside
/// `b` at `t_now`, leaves it.
pub(crate) fn exit_t(b: &Aabb, from: Vec3, dir: Vec3, t_now: f64) -> Option<f64> {
    let mut t_exit = f64::INFINITY;
    for (o, d, lo, hi) in [
        (from.x, dir.x, b.min.x, b.max.x),
        (from.y, dir.y, b.min.y, b.max.y),
        (from.z, dir.z, b.min.z, b.max.z),
    ] {
        if d > 0.0 {
            t_exit = t_exit.min((hi - o) / d);
        } else if d < 0.0 {
            t_exit = t_exit.min((lo - o) / d);
        }
    }
    (t_exit.is_finite() && t_exit >= t_now).then_some(t_exit)
}

/// `p` lies on the convex polygon (within a hair of its plane and inside
/// every edge).
pub(crate) fn in_polygon(polygon: &[Vec3], p: Vec3) -> bool {
    let Some(n) = polygon_normal(polygon) else {
        return false;
    };
    if (p - polygon[0]).dot(n).abs() > 1e-6 {
        return false;
    }
    let c = centroid(polygon);
    polygon.iter().enumerate().all(|(i, &a)| {
        let b = polygon[(i + 1) % polygon.len()];
        let edge_n = (b - a).cross(n);
        let side_c = (c - a).dot(edge_n);
        let side_p = (p - a).dot(edge_n);
        side_p * side_c.signum() >= -CULL_EPSILON
    })
}

/// Distance from `p` to the nearest point of a polygon's box: a cheap
/// stand-in for the exact distance that never overestimates it.
pub(crate) fn distance_to_polygon(p: Vec3, polygon: &[Vec3]) -> f64 {
    let b = polygon.iter().fold(Aabb::EMPTY, |b, &q| b.including(q));
    let q = Vec3::new(
        simbiguity_math::clamp_f64(p.x, b.min.x, b.max.x),
        simbiguity_math::clamp_f64(p.y, b.min.y, b.max.y),
        simbiguity_math::clamp_f64(p.z, b.min.z, b.max.z),
    );
    (p - q).length()
}

/// The view frustum of a camera's world → clip matrix (see
/// [`Frustum::from_view_projection`]).
pub fn view_frustum(view_projection: &Mat4) -> Frustum {
    Frustum::from_view_projection(view_projection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::FirstPersonCamera;
    use crate::commands::{Command, CommandBuffer};
    use crate::frame::{encode_frame_culled, FrameBuf};
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, MeshId};

    /// Two rooms, 4 m wide and 3 m tall, one behind the other along −z:
    /// the hall (z from −4 to 0) and the study (z from −8 to −4), joined by
    /// a 1 m × 2 m doorway in the middle of the wall at z = −4. The study
    /// holds a box in line with the doorway and one hidden behind the wall
    /// beside it, each with its own mesh so draws can be counted.
    struct TwoRooms {
        scene: Scene,
        level: Level,
        hall: CellId,
        study: CellId,
        in_line: MeshId,
        beside: MeshId,
    }

    fn two_rooms() -> TwoRooms {
        let mut scene = Scene::new();
        let mut level = Level::new();
        let hall = level.add_cell(Aabb {
            min: Vec3::new(-2.0, 0.0, -4.0),
            max: Vec3::new(2.0, 3.0, 0.0),
        });
        let study = level.add_cell(Aabb {
            min: Vec3::new(-2.0, 0.0, -8.0),
            max: Vec3::new(2.0, 3.0, -4.0),
        });
        level.add_portal(
            hall,
            study,
            vec![
                Vec3::new(-0.5, 0.0, -4.0),
                Vec3::new(0.5, 0.0, -4.0),
                Vec3::new(0.5, 2.0, -4.0),
                Vec3::new(-0.5, 2.0, -4.0),
            ],
        );
        let small = Vec3::new(0.2, 0.2, 0.2);
        let in_line = scene.add_mesh(Mesh::cuboid(small));
        let beside = scene.add_mesh(Mesh::cuboid(small));
        let a = scene.add_node(
            in_line,
            Mat4::translation(Vec3::new(0.0, 1.0, -6.0)),
            Material::lit([1.0; 3]),
        );
        let b = scene.add_node(
            beside,
            Mat4::translation(Vec3::new(1.8, 1.0, -7.5)),
            Material::lit([1.0; 3]),
        );
        level.place(study, a);
        level.place(study, b);
        TwoRooms {
            scene,
            level,
            hall,
            study,
            in_line,
            beside,
        }
    }

    /// The player in the hall, 1 m from the front wall, eyes 1.6 m up,
    /// looking straight at the doorway.
    fn player() -> FirstPersonCamera {
        FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, -1.0),
            ..FirstPersonCamera::default()
        }
    }

    /// How many times a frame drawn by `player()` binds `mesh`.
    fn draws_of(t: &TwoRooms, mesh: MeshId) -> usize {
        let cam = player();
        let view = view_frustum(&cam.view_projection(1.6));
        let visible = t.level.visibility(&t.scene, cam.eye(), &view);
        let mut out = CommandBuffer::new();
        encode_frame_culled(
            &t.scene,
            &cam,
            640,
            400,
            &visible,
            &mut FrameBuf::new(),
            &mut out,
        );
        CommandBuffer::decode(out.words())
            .unwrap_or_default()
            .iter()
            .filter(|c| **c == Command::BindMesh(mesh.0))
            .count()
    }

    /// Acceptance: through an open doorway you see into the next room, so
    /// the box lined up with the doorway is drawn, exactly once.
    #[test]
    fn room_seen_through_doorway_is_drawn() {
        let t = two_rooms();
        assert_eq!(draws_of(&t, t.in_line), 1);
    }

    /// Acceptance: shut the door and the room behind it is not drawn at all,
    /// even though the box is straight ahead and inside the camera's view.
    #[test]
    fn room_behind_closed_door_is_not_drawn() {
        let mut t = two_rooms();
        t.level.portals[0].open = false;
        assert_eq!(draws_of(&t, t.in_line), 0);
    }

    /// The doorway narrows the view: a box in the next room that is in
    /// the camera's frustum but hidden behind the wall beside the doorway
    /// (the line to it crosses z = −4 at x ≈ 0.83, outside the ±0.5 m
    /// opening) is not drawn.
    #[test]
    fn wall_beside_the_doorway_hides_what_is_behind_it() {
        let t = two_rooms();
        let cam = player();
        let view = view_frustum(&cam.view_projection(1.6));
        let b = t.scene.world_bounds(NodeId(1));
        assert!(view.intersects_aabb(&b));
        assert_eq!(draws_of(&t, t.beside), 0);
    }

    /// Walking through a doorway puts the eye closer to the opening than
    /// the camera's near plane (5 cm), so the opening itself is clipped
    /// away. The room beyond must still be drawn: 2 cm short of the
    /// doorway, and exactly in its plane, the box ahead is drawn once.
    #[test]
    fn room_beyond_is_drawn_while_standing_in_the_doorway() {
        let t = two_rooms();
        for z in [-3.98, -4.0] {
            let cam = FirstPersonCamera {
                position: Vec3::new(0.0, 1.6, z),
                ..FirstPersonCamera::default()
            };
            let view = view_frustum(&cam.view_projection(1.6));
            let v = t.level.visibility(&t.scene, cam.eye(), &view);
            assert!(v.nodes[0], "box beyond the doorway culled at z = {z}");
            assert_eq!(v.cell_count(), 2, "at z = {z}");
        }
    }

    /// Visibility reports both rooms reached and one doorway looked through;
    /// with the door shut, only the hall and no doorways.
    #[test]
    fn visibility_counts_rooms_and_doorways() {
        let mut t = two_rooms();
        let cam = player();
        let view = view_frustum(&cam.view_projection(1.6));
        let v = t.level.visibility(&t.scene, cam.eye(), &view);
        assert_eq!(
            (v.cell_count(), v.portals_traversed(), v.node_count()),
            (2, 1, 1)
        );
        t.level.portals[0].open = false;
        let v = t.level.visibility(&t.scene, cam.eye(), &view);
        assert_eq!(
            (v.cell_count(), v.portals_traversed(), v.node_count()),
            (1, 0, 0)
        );
    }

    /// Standing outside every room (in the garden), there is no portal
    /// graph to walk, so the camera's frustum alone decides.
    #[test]
    fn outside_every_room_the_frustum_alone_decides() {
        let t = two_rooms();
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, 5.0),
            ..FirstPersonCamera::default()
        };
        let view = view_frustum(&cam.view_projection(1.6));
        let v = t.level.visibility(&t.scene, cam.eye(), &view);
        assert!(v.visits.is_empty());
        assert_eq!(v, Visibility::frustum_only(&t.scene, &view));
    }

    /// A portal joins exactly two rooms; from either side `other` names
    /// the far one, and from an unrelated room it names none.
    #[test]
    fn portal_other_side() {
        let t = two_rooms();
        let p = &t.level.portals[0];
        assert_eq!(p.other(t.hall), Some(t.study));
        assert_eq!(p.other(t.study), Some(t.hall));
        assert_eq!(p.other(CellId(7)), None);
    }

    /// `cell_at` finds the room a point is in, or none outside the house.
    #[test]
    fn cell_at_finds_the_room() {
        let t = two_rooms();
        assert_eq!(t.level.cell_at(Vec3::new(0.0, 1.0, -1.0)), Some(t.hall));
        assert_eq!(t.level.cell_at(Vec3::new(0.0, 1.0, -6.0)), Some(t.study));
        assert_eq!(t.level.cell_at(Vec3::new(0.0, 1.0, 3.0)), None);
    }

    /// The brute-force line of sight: straight through the doorway is
    /// clear, through the wall beside it is not, and a shut door blocks it.
    #[test]
    fn segment_clear_only_through_open_doorways() {
        let mut t = two_rooms();
        let eye = player().eye();
        assert!(t.level.segment_clear(eye, Vec3::new(0.0, 1.0, -6.0)));
        assert!(!t.level.segment_clear(eye, Vec3::new(1.8, 1.0, -7.5)));
        assert!(t.level.segment_clear(eye, Vec3::new(1.0, 1.0, -2.0)));
        t.level.portals[0].open = false;
        assert!(!t.level.segment_clear(eye, Vec3::new(0.0, 1.0, -6.0)));
        assert!(!t.level.segment_clear(Vec3::new(0.0, 1.0, 9.0), eye));
    }

    fn lamp(at: Vec3, range: f64) -> LightSource {
        LightSource::Point {
            position: at,
            lumens: 800.0,
            range,
            color: [1.0; 3],
        }
    }

    /// A hall lamp (10 m range) lights the study through the open door; with
    /// the door shut, or a range too short to reach the doorway 3 m away,
    /// it lights only the hall. The sun lights everywhere.
    #[test]
    fn light_reach_follows_open_doorways() {
        let mut t = two_rooms();
        let hall_lamp = lamp(Vec3::new(0.0, 2.5, -1.0), 10.0);
        assert_eq!(t.level.light_reach(&hall_lamp), [true, true]);
        assert_eq!(
            t.level.light_reach(&lamp(Vec3::new(0.0, 2.5, -1.0), 1.0)),
            [true, false]
        );
        let sun = LightSource::Sun {
            direction: Vec3::new(0.0, -1.0, 0.0),
            lux: 1000.0,
            color: [1.0; 3],
        };
        t.level.portals[0].open = false;
        assert_eq!(t.level.light_reach(&hall_lamp), [true, false]);
        assert_eq!(t.level.light_reach(&sun), [true, true]);
    }

    /// The frame's lights are those reaching a visible room, nearest the
    /// eye first, and never more than the shader's eight.
    #[test]
    fn frame_lights_are_nearest_first_and_capped() {
        let mut t = two_rooms();
        t.level.portals[0].open = false;
        let eye = player().eye();
        t.scene.lights.push(lamp(Vec3::new(0.0, 2.5, -6.0), 1.0)); // study
        t.scene.lights.push(lamp(Vec3::new(0.0, 2.5, -3.0), 1.0)); // hall, far
        t.scene.lights.push(lamp(Vec3::new(0.0, 2.5, -1.5), 1.0)); // hall, near
        assert_eq!(t.level.frame_lights(&t.scene, eye, &[true, false]), [2, 1]);
        assert_eq!(t.level.lights_in_cell(&t.scene, t.study), 1);
        for _ in 0..10 {
            t.scene.lights.push(lamp(Vec3::new(1.0, 2.0, -2.0), 1.0));
        }
        assert_eq!(
            t.level.frame_lights(&t.scene, eye, &[true, true]).len(),
            MAX_LIGHTS
        );
    }

    /// One 4 × 4 × 3 m room (`z ∈ [-4, 0]`) with a 0.9 × 2.0 m front doorway
    /// exterior portal on `z = -4`, one interior prop aligned with the doorway,
    /// one exterior shell node, and a terrain clipmap attached to the scene.
    struct ExteriorCottage {
        scene: Scene,
        level: Level,
        room: CellId,
        door_portal: usize,
        interior_node: NodeId,
        exterior_node: NodeId,
    }

    fn exterior_cottage() -> ExteriorCottage {
        let mut scene = Scene::new();
        let mut level = Level::new();
        let room = level.add_cell(Aabb {
            min: Vec3::new(-2.0, 0.0, -4.0),
            max: Vec3::new(2.0, 3.0, 0.0),
        });
        let box_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(0.6, 0.6, 0.6)));
        let interior_node = scene.add_node(
            box_mesh,
            Mat4::translation(Vec3::new(0.0, 1.0, -2.0)),
            Material::lit([0.7, 0.6, 0.5]),
        );
        level.place(room, interior_node);

        let shell_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let exterior_node = scene.add_node(
            shell_mesh,
            Mat4::translation(Vec3::new(0.0, 1.0, -10.0)),
            Material::lit([0.8, 0.8, 0.75]),
        );
        level.place_outside(exterior_node);

        let door_portal = level.add_exterior_portal(
            room,
            vec![
                Vec3::new(-0.45, 0.0, -4.0),
                Vec3::new(0.45, 0.0, -4.0),
                Vec3::new(0.45, 2.0, -4.0),
                Vec3::new(-0.45, 2.0, -4.0),
            ],
        );
        ExteriorCottage {
            scene,
            level,
            room,
            door_portal,
            interior_node,
            exterior_node,
        }
    }

    /// Standing inside facing the open 0.9 m doorway reaches the outdoors
    /// through exactly one narrowed exterior frustum clipped to the doorway.
    #[test]
    fn exterior_portal_inside_facing_open_door_sees_outside() {
        let c = exterior_cottage();
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, -1.0),
            yaw: 0.0,
            ..FirstPersonCamera::default()
        };
        let view = view_frustum(&cam.view_projection(16.0 / 9.0));
        assert!(c.level.portals[c.door_portal].is_exterior());
        assert_eq!(c.level.portals[c.door_portal].other(c.room), None);
        let mut layered = crate::clipmap::Clipmap::new(crate::clipmap::ClipmapConfig {
            levels: 3,
            grid_size: 16,
            base_spacing: 1.0,
            ..crate::clipmap::ClipmapConfig::default()
        });
        assert!(layered.update_layered_range(
            0.0,
            0.0,
            &crate::clipmap::FlatHeightfield { height: 2.0 },
            0,
            2,
        ));
        let vis = c.level.visibility(&c.scene, cam.eye(), &view);
        assert!(
            vis.outside,
            "open doorway in view must mark outside visible"
        );
        assert_eq!(
            vis.outside_frustums.len(),
            1,
            "one open exterior portal yields one narrowed outside frustum"
        );
        let narrowed = &vis.outside_frustums[0];
        let through_door = Aabb {
            min: Vec3::new(-0.3, 0.5, -8.3),
            max: Vec3::new(0.3, 1.5, -7.7),
        };
        let behind_wall = Aabb {
            min: Vec3::new(4.5, 0.5, -6.5),
            max: Vec3::new(5.5, 1.5, -5.5),
        };
        assert!(narrowed.intersects_aabb(&through_door));
        assert!(
            !narrowed.intersects_aabb(&behind_wall),
            "outside frustum must be clipped to the 0.9 m doorway"
        );
    }

    /// Standing inside facing the shut front door marks `outside == false` and
    /// skips encoding terrain commands altogether.
    #[test]
    fn exterior_portal_inside_door_shut_hides_outside() {
        let mut c = exterior_cottage();
        c.level.portals[c.door_portal].open = false;
        let terrain_cfg = crate::clipmap::ClipmapConfig {
            levels: 2,
            grid_size: 16,
            base_spacing: 1.0,
            ..crate::clipmap::ClipmapConfig::default()
        };
        let terrain = c
            .scene
            .add_terrain(terrain_cfg, Material::lit([0.4, 0.5, 0.3]));
        terrain
            .clipmap
            .update(0.0, 0.0, &crate::clipmap::FlatHeightfield { height: 0.0 });

        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, -1.0),
            yaw: 0.0,
            ..FirstPersonCamera::default()
        };
        let view = view_frustum(&cam.view_projection(16.0 / 9.0));
        let vis = c.level.visibility(&c.scene, cam.eye(), &view);
        assert!(!vis.outside, "shut door must hide outdoors");
        assert!(vis.outside_frustums.is_empty());

        let mut buf = FrameBuf::default();
        let mut cmds = CommandBuffer::new();
        encode_frame_culled(&c.scene, &cam, 128, 128, &vis, &mut buf, &mut cmds);
        let terrain_uploads = CommandBuffer::decode(cmds.words())
            .unwrap_or_default()
            .iter()
            .filter(|cmd| matches!(cmd, Command::UploadTerrain { .. }))
            .count();
        assert_eq!(
            terrain_uploads, 0,
            "terrain must not be encoded when outside is hidden"
        );
    }

    /// Standing 3 m outside facing away from the doorway draws zero interior
    /// nodes while still drawing visible exterior shell nodes.
    #[test]
    fn exterior_portal_outside_facing_away_draws_no_interior_node() {
        let c = exterior_cottage();
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, -7.0),
            yaw: 0.0,
            ..FirstPersonCamera::default()
        };
        let view = view_frustum(&cam.view_projection(16.0 / 9.0));
        let vis = c.level.visibility(&c.scene, cam.eye(), &view);
        assert!(vis.outside);
        assert_eq!(vis.cell_count(), 0);
        assert!(
            !vis.nodes[c.interior_node.0],
            "interior node must not be drawn when facing away"
        );
        assert!(
            vis.nodes[c.exterior_node.0],
            "exterior shell node in view must still be drawn"
        );
    }

    /// Standing 3 m outside facing the open 0.9 m doorway reaches the room cell
    /// and draws the interior node seen through the opening.
    #[test]
    fn exterior_portal_outside_through_door_draws_room() {
        let mut c = exterior_cottage();
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, -7.0),
            yaw: core::f64::consts::PI,
            ..FirstPersonCamera::default()
        };
        let view = view_frustum(&cam.view_projection(16.0 / 9.0));
        let vis = c.level.visibility(&c.scene, cam.eye(), &view);
        assert!(vis.outside);
        assert!(
            vis.cell_count() >= 1,
            "room cell must be reached through open door"
        );
        assert!(vis.cells[c.room.0]);
        assert!(vis.nodes[c.interior_node.0]);

        c.level.portals[c.door_portal].open = false;
        let shut_vis = c.level.visibility(&c.scene, cam.eye(), &view);
        assert_eq!(shut_vis.cell_count(), 0);
        assert!(!shut_vis.nodes[c.interior_node.0]);
    }
}
