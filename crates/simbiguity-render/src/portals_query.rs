//! Exterior portal entry traversal, light reachability and line-of-sight
//! queries for [`crate::portals::Level`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::cull::Frustum;
use crate::pick::Aabb;
use crate::portals::{
    distance_to_polygon, exit_t, in_polygon, inside, CellId, Level, Visit, DOORWAY_REACH,
};
use crate::scene::{LightSource, NodeId, Scene, MAX_LIGHTS};

/// Mutable state threaded through recursive portal traversal.
pub(crate) struct PortalWalk {
    pub(crate) eye: Vec3,
    pub(crate) path: Vec<CellId>,
    pub(crate) visits: Vec<Visit>,
    pub(crate) outside: bool,
    pub(crate) outside_frustums: Vec<Frustum>,
}

impl PortalWalk {
    pub(crate) fn new(eye: Vec3) -> PortalWalk {
        PortalWalk {
            eye,
            path: Vec::new(),
            visits: Vec::new(),
            outside: false,
            outside_frustums: Vec::new(),
        }
    }

    pub(crate) fn clip_portal(
        &self,
        frustum: &Frustum,
        polygon: &[Vec3],
    ) -> Option<(Frustum, Vec<Vec3>)> {
        if distance_to_polygon(self.eye, polygon) <= DOORWAY_REACH {
            return Some((frustum.clone(), polygon.to_vec()));
        }
        let opening = frustum.clip_polygon(polygon);
        if opening.is_empty() {
            return None;
        }
        let mut narrowed = frustum.clone();
        if let Some(through) = Frustum::through_polygon(self.eye, &opening) {
            narrowed.planes.extend(through.planes);
        }
        Some((narrowed, opening))
    }
}

pub(crate) fn mark_visible_nodes(
    scene: &Scene,
    mesh_bounds: &[Aabb],
    candidates: &[NodeId],
    frustums: &[Frustum],
    nodes: &mut [bool],
) {
    for &n in candidates {
        let Some(node) = scene.nodes.get(n.0) else {
            continue;
        };
        if nodes[n.0] || !node.visible {
            continue;
        }
        let world = mesh_bounds[node.mesh.0 as usize].transformed(&node.transform);
        if frustums.iter().any(|f| f.intersects_aabb(&world)) {
            nodes[n.0] = true;
        }
    }
}

impl Level {
    pub(crate) fn visit_and_recurse(
        &self,
        target: CellId,
        via: Option<usize>,
        narrowed: Frustum,
        opening: Vec<Vec3>,
        walk: &mut PortalWalk,
    ) {
        walk.visits.push(Visit {
            cell: target,
            frustum: narrowed.clone(),
            via,
            opening,
        });
        walk.path.push(target);
        self.recurse(target, &narrowed, walk);
        walk.path.pop();
    }

    /// Enters interior cells from an eye standing outdoors by checking every
    /// open exterior portal against `view`.
    pub(crate) fn traverse_from_outside(&self, view: &Frustum, walk: &mut PortalWalk) {
        walk.outside = true;
        walk.outside_frustums.push(view.clone());
        for (i, portal) in self.portals.iter().enumerate() {
            if !portal.open || !portal.is_exterior() {
                continue;
            }
            let Some((narrowed, opening)) = walk.clip_portal(view, &portal.polygon) else {
                continue;
            };
            self.visit_and_recurse(portal.a, Some(i), narrowed, opening, walk);
        }
    }

    /// The cells light from `light` reaches: its own, and every cell
    /// beyond an open portal no further away than the light's range.
    /// A sun shines in everywhere (through windows and doors alike).
    pub fn light_reach(&self, light: &LightSource) -> Vec<bool> {
        let (pos, range) = match light.without_spectrum() {
            LightSource::Sun { .. } => {
                return vec![true; self.cells.len()];
            }
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { .. } => {
                return vec![true; self.cells.len()];
            }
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
        self.frame_lights_with_outside(scene, eye, seen, false)
    }

    pub(crate) fn frame_lights_with_outside(
        &self,
        scene: &Scene,
        eye: Vec3,
        seen: &[bool],
        outside: bool,
    ) -> Vec<usize> {
        let mut useful: Vec<(f64, usize)> = scene
            .lights
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                let outdoor_light = outside
                    && match l.position() {
                        None => true,
                        Some(pos) => self.cell_at(pos).is_none(),
                    };
                outdoor_light
                    || self
                        .light_reach(l)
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
