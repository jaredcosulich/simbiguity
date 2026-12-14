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
use crate::scene::{LightSource, NodeId, Scene, MAX_LIGHTS};

/// A cell (room) in a [`Level`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellId(pub usize);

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
    /// The cell on the other side from `from`, if `from` is one side.
    pub fn other(&self, from: CellId) -> Option<CellId> {
        if from == self.a {
            Some(self.b)
        } else if from == self.b {
            Some(self.a)
        } else {
            None
        }
    }
}

/// Rooms joined by doorways.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Level {
    /// The rooms, indexed by [`CellId`].
    pub cells: Vec<Cell>,
    /// The openings between them.
    pub portals: Vec<Portal>,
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

    /// Records that `node` stands in `cell`.
    pub fn place(&mut self, cell: CellId, node: NodeId) {
        if let Some(c) = self.cells.get_mut(cell.0) {
            c.nodes.push(node);
        }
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
    /// The eye outside every cell (standing in the garden) sees the whole
    /// level through its frustum alone.
    pub fn visibility(&self, scene: &Scene, eye: Vec3, view: &Frustum) -> Visibility {
        let Some(start) = self.cell_at(eye) else {
            return Visibility::frustum_only(scene, view);
        };
        let mut visits = vec![Visit {
            cell: start,
            frustum: view.clone(),
            via: None,
            opening: Vec::new(),
        }];
        let mut path = vec![start];
        self.recurse(eye, start, view, &mut path, &mut visits);

        let mesh_bounds: Vec<Aabb> = scene.meshes.iter().map(|m| m.bounds()).collect();
        let mut cells = vec![false; self.cells.len()];
        let mut nodes = vec![false; scene.nodes.len()];
        for v in &visits {
            cells[v.cell.0] = true;
            for &n in &self.cells[v.cell.0].nodes {
                let Some(node) = scene.nodes.get(n.0) else {
                    continue;
                };
                if nodes[n.0] || !node.visible {
                    continue;
                }
                let world = mesh_bounds[node.mesh.0 as usize].transformed(&node.transform);
                if v.frustum.intersects_aabb(&world) {
                    nodes[n.0] = true;
                }
            }
        }
        let lights = self.frame_lights(scene, eye, &cells);
        Visibility {
            visits,
            nodes,
            cells,
            lights,
        }
    }

    fn recurse(
        &self,
        eye: Vec3,
        cell: CellId,
        frustum: &Frustum,
        path: &mut Vec<CellId>,
        visits: &mut Vec<Visit>,
    ) {
        if path.len() > MAX_PORTAL_DEPTH {
            return;
        }
        for (i, portal) in self.portals.iter().enumerate() {
            if !portal.open {
                continue;
            }
            let Some(next) = portal.other(cell) else {
                continue;
            };
            if path.contains(&next) {
                continue; // never look back into a room on this chain
            }
            // Standing in (or right at) the doorway, the opening is nearer
            // than the camera's near plane and would be clipped away
            // entirely. It narrows nothing there, so the view carries on.
            if distance_to_polygon(eye, &portal.polygon) <= DOORWAY_REACH {
                visits.push(Visit {
                    cell: next,
                    frustum: frustum.clone(),
                    via: Some(i),
                    opening: portal.polygon.clone(),
                });
                path.push(next);
                self.recurse(eye, next, frustum, path, visits);
                path.pop();
                continue;
            }
            let opening = frustum.clip_polygon(&portal.polygon);
            if opening.is_empty() {
                continue;
            }
            // The region beyond is what both the current view and the
            // opening allow.
            let mut narrowed = frustum.clone();
            if let Some(through) = Frustum::through_polygon(eye, &opening) {
                narrowed.planes.extend(through.planes);
            }
            visits.push(Visit {
                cell: next,
                frustum: narrowed.clone(),
                via: Some(i),
                opening,
            });
            path.push(next);
            self.recurse(eye, next, &narrowed, path, visits);
            path.pop();
        }
    }

    /// The cells light from `light` reaches: its own, and every cell
    /// beyond an open portal no further away than the light's range.
    /// A sun shines in everywhere (through windows and doors alike).
    pub fn light_reach(&self, light: &LightSource) -> Vec<bool> {
        let (pos, range) = match *light {
            LightSource::Sun { .. } => return vec![true; self.cells.len()],
            LightSource::Point {
                position, range, ..
            }
            | LightSource::Spot {
                position, range, ..
            }
            | LightSource::Projector {
                position, range, ..
            }
            | LightSource::Area {
                position, range, ..
            } => (position, if range > 0.0 { range } else { f64::INFINITY }),
        };
        let mut reached = vec![false; self.cells.len()];
        let Some(start) = self.cell_at(pos) else {
            return vec![true; self.cells.len()];
        };
        reached[start.0] = true;
        let mut queue = vec![start];
        while let Some(c) = queue.pop() {
            for p in self.portals.iter().filter(|p| p.open) {
                let Some(n) = p.other(c) else { continue };
                if reached[n.0] || distance_to_polygon(pos, &p.polygon) > range {
                    continue;
                }
                reached[n.0] = true;
                queue.push(n);
            }
        }
        reached
    }

    /// How many of the scene's lights reach `cell`.
    pub fn lights_in_cell(&self, scene: &Scene, cell: CellId) -> usize {
        scene
            .lights
            .iter()
            .filter(|l| self.light_reach(l).get(cell.0).copied().unwrap_or(false))
            .count()
    }

    /// The lights reaching any cell in `seen`, nearest `eye` first (suns,
    /// infinitely far but everywhere, lead), at most [`MAX_LIGHTS`]. Ten
    /// rooms with a lamp each is ten lights, but rarely more than three
    /// rooms are in view, so the shader's eight are plenty.
    pub fn frame_lights(&self, scene: &Scene, eye: Vec3, seen: &[bool]) -> Vec<usize> {
        let mut useful: Vec<(f64, usize)> = scene
            .lights
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                self.light_reach(l)
                    .iter()
                    .zip(seen)
                    .any(|(&lit, &seen)| lit && seen)
            })
            .map(|(i, l)| {
                let d = l
                    .position()
                    .map_or(-1.0, |position| (position - eye).length_squared());
                (d, i)
            })
            .collect();
        simbiguity_core::sort::heapsort_by(&mut useful, |a, b| {
            a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
        });
        useful.truncate(MAX_LIGHTS);
        useful.into_iter().map(|(_, i)| i).collect()
    }

    /// Can you see (or walk) straight from `from` to `to`? The brute-force
    /// answer, with no frusta: follow the segment from cell to cell, and
    /// every time it leaves a cell it must pass through an open portal.
    ///
    /// `false` if `from` is in no cell, or the segment hits a wall.
    pub fn segment_clear(&self, from: Vec3, to: Vec3) -> bool {
        let Some(mut cell) = self.cell_at(from) else {
            return false;
        };
        let dir = to - from;
        let mut t = 0.0;
        let mut came_through: Option<usize> = None;
        for _ in 0..=self.portals.len() + 1 {
            let b = &self.cells[cell.0].bounds;
            if inside(b, to, 0.0) {
                return true;
            }
            let Some(t_exit) = exit_t(b, from, dir, t) else {
                return false;
            };
            let exit = from + dir * t_exit;
            let next = self.portals.iter().enumerate().find(|(i, p)| {
                p.open
                    && Some(*i) != came_through
                    && p.other(cell).is_some()
                    && in_polygon(&p.polygon, exit)
            });
            let Some((i, p)) = next else {
                return false;
            };
            let Some(n) = p.other(cell) else {
                return false;
            };
            cell = n;
            came_through = Some(i);
            t = t_exit;
        }
        false
    }
}

/// `p` within `b`, grown by `margin`.
fn inside(b: &Aabb, p: Vec3, margin: f64) -> bool {
    p.x >= b.min.x - margin
        && p.x <= b.max.x + margin
        && p.y >= b.min.y - margin
        && p.y <= b.max.y + margin
        && p.z >= b.min.z - margin
        && p.z <= b.max.z + margin
}

/// Where (as a fraction of `dir`) the line `from + dir·t`, already inside
/// `b` at `t_now`, leaves it.
fn exit_t(b: &Aabb, from: Vec3, dir: Vec3, t_now: f64) -> Option<f64> {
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
fn in_polygon(polygon: &[Vec3], p: Vec3) -> bool {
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
fn distance_to_polygon(p: Vec3, polygon: &[Vec3]) -> f64 {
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
    use crate::scene::{Material, MeshId};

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
}
