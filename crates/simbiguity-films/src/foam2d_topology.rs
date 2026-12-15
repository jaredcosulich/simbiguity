//! T1 neighbour-swap and T2 cell-disappearance topological transitions for
//! [`crate::foam2d::Foam2d`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::foam2d::Foam2d;
use crate::foam2d_types::{wrap_coord, wrap_delta, FoamEdge};

impl Foam2d {
    pub(crate) fn perform_t2_pass(&mut self) -> bool {
        let a_min = self.params.t2_area_ratio * self.initial_mean_area;
        // First priority: collapse any 2- or 3-sided cell at or below the T2 area threshold.
        for cid in 0..self.state.cells.len() {
            let cell = &self.state.cells[cid];
            if !cell.alive {
                continue;
            }
            if (cell.edges.len() <= 2 || (cell.edges.len() == 3 && self.target_areas[cid] <= a_min))
                && self.collapse_t2_cell(cid)
            {
                return true;
            }
        }

        // Second priority: if a cell with n >= 4 reached non-positive target area,
        // try T1 swaps on its edges (preferring the shortest valid edge).
        for cid in 0..self.state.cells.len() {
            if !self.state.cells[cid].alive || self.target_areas[cid] > 0.0 {
                continue;
            }
            let edges = self.state.cells[cid].edges.clone();
            if let Some(eid) = self.shortest_swappable_edge(&edges) {
                if self.try_t1_swap(eid) {
                    return true;
                }
            }
            for eid in edges {
                if self.try_t1_swap(eid) {
                    return true;
                }
            }
        }
        false
    }

    fn shortest_swappable_edge(&self, edge_ids: &[usize]) -> Option<usize> {
        let l = self.state.box_size;
        let mut best: Option<(usize, f64)> = None;
        for &eid in edge_ids {
            let e = self.state.edges[eid];
            if !e.alive
                || self.state.cells[e.left].edges.len() <= 3
                || self.state.cells[e.right].edges.len() <= 3
            {
                continue;
            }
            let p0 = self.state.vertices[e.v0];
            let p1 = self.state.vertices[e.v1];
            let dx = wrap_delta(p1[0] - p0[0], l);
            let dy = wrap_delta(p1[1] - p0[1], l);
            let len = float::sqrt(dx * dx + dy * dy);
            if best.map_or(true, |(_, b)| len < b) {
                best = Some((eid, len));
            }
        }
        best.map(|(eid, _)| eid)
    }

    fn collapse_t2_cell(&mut self, cid: usize) -> bool {
        let verts = self.state.cells[cid].vertices.clone();
        let edges = self.state.cells[cid].edges.clone();
        if verts.is_empty() {
            return false;
        }

        let l = self.state.box_size;
        let base = self.state.vertices[verts[0]];
        let mut sx = 0.0;
        let mut sy = 0.0;
        for &vid in &verts {
            let p = self.state.vertices[vid];
            sx += wrap_delta(p[0] - base[0], l);
            sy += wrap_delta(p[1] - base[1], l);
        }
        let centroid = [
            wrap_coord(base[0] + sx / verts.len() as f64, l),
            wrap_coord(base[1] + sy / verts.len() as f64, l),
        ];

        let keep_v = verts[0];
        self.state.vertices[keep_v] = centroid;

        let mut neighbors = Vec::new();
        for &eid in &edges {
            let e = self.state.edges[eid];
            let other = if e.left == cid { e.right } else { e.left };
            if other != cid && self.state.cells[other].alive && !neighbors.contains(&other) {
                neighbors.push(other);
            }
            self.state.edges[eid].alive = false;
        }

        for &old_v in &verts[1..] {
            self.state.vertex_alive[old_v] = false;
            for e in &mut self.state.edges {
                if !e.alive {
                    continue;
                }
                if e.v0 == old_v {
                    e.v0 = keep_v;
                }
                if e.v1 == old_v {
                    e.v1 = keep_v;
                }
                if e.v0 == e.v1 {
                    e.alive = false;
                }
            }
        }

        let n_edges = self.state.edges.len();
        for i in 0..n_edges {
            if !self.state.edges[i].alive {
                continue;
            }
            let ei = self.state.edges[i];
            if ei.left == ei.right {
                self.state.edges[i].alive = false;
            }
        }

        let residual = self.target_areas[cid];
        self.target_areas[cid] = 0.0;
        self.state.cells[cid].alive = false;
        self.state.cells[cid].area = 0.0;
        self.state.cells[cid].sides = 0;
        self.state.cells[cid].vertices.clear();
        self.state.cells[cid].edges.clear();

        if !neighbors.is_empty() {
            let share = residual / neighbors.len() as f64;
            for &nb in &neighbors {
                self.target_areas[nb] += share;
            }
        }

        for &nb in &neighbors {
            self.rebuild_cell_cycle(nb);
        }
        self.state.t2_count += 1;
        true
    }

    pub(crate) fn perform_t1_pass(&mut self) -> bool {
        let l = self.state.box_size;
        let l_min = self.params.t1_length_ratio * float::sqrt(self.initial_mean_area);
        let mut candidate: Option<(usize, f64)> = None;

        for (eid, e) in self.state.edges.iter().enumerate() {
            if !e.alive
                || self.state.cells[e.left].edges.len() <= 3
                || self.state.cells[e.right].edges.len() <= 3
            {
                continue;
            }
            let p0 = self.state.vertices[e.v0];
            let p1 = self.state.vertices[e.v1];
            let dx = wrap_delta(p1[0] - p0[0], l);
            let dy = wrap_delta(p1[1] - p0[1], l);
            let len = float::sqrt(dx * dx + dy * dy);
            if len < l_min && candidate.map_or(true, |(_, b)| len < b) {
                candidate = Some((eid, len));
            }
        }

        let Some((eid, _)) = candidate else {
            return false;
        };
        self.try_t1_swap(eid)
    }

    fn try_t1_swap(&mut self, eid: usize) -> bool {
        let e = self.state.edges[eid];
        if !e.alive {
            return false;
        }
        let v0 = e.v0;
        let v1 = e.v1;
        let c_left = e.left;
        let c_right = e.right;

        if self.state.cells[c_left].edges.len() <= 3 || self.state.cells[c_right].edges.len() <= 3 {
            return false;
        }

        let mut e_v0 = Vec::new();
        let mut e_v1 = Vec::new();
        for (i, ed) in self.state.edges.iter().enumerate() {
            if !ed.alive || i == eid {
                continue;
            }
            if ed.v0 == v0 || ed.v1 == v0 {
                e_v0.push(i);
            }
            if ed.v0 == v1 || ed.v1 == v1 {
                e_v1.push(i);
            }
        }
        if e_v0.len() != 2 || e_v1.len() != 2 {
            return false;
        }

        let (e0_left, _e0_right, c_v0) =
            match classify_vertex_edges(&self.state.edges, e_v0[0], e_v0[1], c_left, c_right) {
                Some(x) => x,
                None => return false,
            };
        let (_e1_left, e1_right, c_v1) =
            match classify_vertex_edges(&self.state.edges, e_v1[0], e_v1[1], c_left, c_right) {
                Some(x) => x,
                None => return false,
            };

        if c_v0 == c_v1 || c_v0 == c_left || c_v0 == c_right || c_v1 == c_left || c_v1 == c_right {
            return false;
        }

        let l = self.state.box_size;
        let p0 = self.state.vertices[v0];
        let p1 = self.state.vertices[v1];
        let dx = wrap_delta(p1[0] - p0[0], l);
        let dy = wrap_delta(p1[1] - p0[1], l);
        let len = float::sqrt(dx * dx + dy * dy).max(1e-12);
        let ux = dx / len;
        let uy = dy / len;
        let mx = wrap_coord(p0[0] + 0.5 * dx, l);
        let my = wrap_coord(p0[1] + 0.5 * dy, l);

        let half_new = 0.85 * self.params.t1_length_ratio * float::sqrt(self.initial_mean_area);
        let new_p1 = [
            wrap_coord(mx - uy * half_new, l),
            wrap_coord(my + ux * half_new, l),
        ];
        let new_p0 = [
            wrap_coord(mx + uy * half_new, l),
            wrap_coord(my - ux * half_new, l),
        ];
        self.state.vertices[v0] = new_p0;
        self.state.vertices[v1] = new_p1;

        replace_endpoint(&mut self.state.edges[e0_left], v0, v1);
        replace_endpoint(&mut self.state.edges[e1_right], v1, v0);

        self.state.edges[eid].left = c_v0;
        self.state.edges[eid].right = c_v1;
        self.state.edges[eid].curvature = 0.0;
        self.state.edges[eid].half_angle = 0.0;

        for cid in [c_left, c_right, c_v0, c_v1] {
            self.rebuild_cell_cycle(cid);
        }
        self.state.t1_count += 1;
        true
    }

    fn rebuild_cell_cycle(&mut self, cid: usize) {
        if !self.state.cells[cid].alive {
            return;
        }
        let mut dir_edges: Vec<(usize, usize, usize)> = Vec::new();
        for (eid, e) in self.state.edges.iter().enumerate() {
            if !e.alive {
                continue;
            }
            if e.left == cid {
                dir_edges.push((e.v0, e.v1, eid));
            } else if e.right == cid {
                dir_edges.push((e.v1, e.v0, eid));
            }
        }
        if dir_edges.is_empty() {
            self.state.cells[cid].vertices.clear();
            self.state.cells[cid].edges.clear();
            self.state.cells[cid].sides = 0;
            return;
        }

        let mut ordered_v = Vec::with_capacity(dir_edges.len());
        let mut ordered_e = Vec::with_capacity(dir_edges.len());
        let mut used = vec![false; dir_edges.len()];

        let mut cur = dir_edges[0];
        used[0] = true;
        ordered_v.push(cur.0);
        ordered_e.push(cur.2);

        for _ in 1..dir_edges.len() {
            let next_v = cur.1;
            let mut found = None;
            for (k, &cand) in dir_edges.iter().enumerate() {
                if !used[k] && cand.0 == next_v {
                    found = Some((k, cand));
                    break;
                }
            }
            if let Some((k, cand)) = found {
                used[k] = true;
                ordered_v.push(cand.0);
                ordered_e.push(cand.2);
                cur = cand;
            } else {
                break;
            }
        }

        self.state.cells[cid].sides = ordered_e.len();
        self.state.cells[cid].vertices = ordered_v;
        self.state.cells[cid].edges = ordered_e;
    }
}

fn replace_endpoint(edge: &mut FoamEdge, old_v: usize, new_v: usize) {
    if edge.v0 == old_v {
        edge.v0 = new_v;
    } else if edge.v1 == old_v {
        edge.v1 = new_v;
    }
}

fn classify_vertex_edges(
    edges: &[FoamEdge],
    ea: usize,
    eb: usize,
    c_left: usize,
    c_right: usize,
) -> Option<(usize, usize, usize)> {
    let a = edges[ea];
    let b = edges[eb];
    let a_touches_left = a.left == c_left || a.right == c_left;
    let b_touches_right = b.left == c_right || b.right == c_right;
    let (e_left, e_right) = if a_touches_left && b_touches_right {
        (ea, eb)
    } else if (b.left == c_left || b.right == c_left) && (a.left == c_right || a.right == c_right) {
        (eb, ea)
    } else {
        return None;
    };
    let el = edges[e_left];
    let c_other_l = if el.left == c_left { el.right } else { el.left };
    let er = edges[e_right];
    let c_other_r = if er.left == c_right {
        er.right
    } else {
        er.left
    };
    if c_other_l != c_other_r {
        return None;
    }
    Some((e_left, e_right, c_other_l))
}
