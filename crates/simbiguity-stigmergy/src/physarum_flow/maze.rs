//! Maze constructors, Dijkstra shortest-path reference, dominant-path trace,
//! and trail-field stamping for [`super::TubeNetwork`].

use alloc::vec;
use alloc::vec::Vec;

use crate::error::StigmergyError;
use crate::trail::TrailField;

use super::{TubeNetwork, TubeNodeId};

impl TubeNetwork {
    /// Builds a classic multi-route maze with dead ends and four distinct
    /// paths from entrance (`source`) to exit (`sink`), inspired by Nakagaki,
    /// Yamada & Tóth (2000).
    ///
    /// Constructed on a `9 × 6` corridor lattice mapped into the `96 × 64`
    /// world coordinate frame so it aligns directly with [`TrailField`].
    pub fn nakagaki_maze() -> Result<Self, StigmergyError> {
        const COLS: usize = 9;
        const ROWS: usize = 6;
        #[rustfmt::skip]
        const OPEN: [[u8; COLS]; ROWS] = [
            // 0  1  2  3  4  5  6  7  8
            [  1, 1, 1, 1, 1, 1, 1, 1, 0 ], // row 0: upper long detour + dead end at (0,0)
            [  1, 0, 1, 0, 0, 0, 0, 1, 1 ], // row 1: dead end (0,1) + branches
            [  1, 1, 1, 1, 1, 0, 1, 1, 0 ], // row 2: entrance at (0,2), middle corridor
            [  0, 0, 1, 0, 1, 1, 1, 0, 1 ], // row 3: shortest step-down + exit at (8,3)
            [  1, 1, 1, 0, 1, 0, 1, 1, 1 ], // row 4: lower medium route + dead end (0,4)
            [  0, 0, 1, 1, 1, 1, 1, 0, 0 ], // row 5: bottom detour
        ];

        Self::from_grid_maze(&OPEN, (0, 2), (8, 3), 10.0, 8.0, 7.0)
    }

    /// Builds a [`TubeNetwork`] from an open-cell grid (`1` = walkable corridor,
    /// `0` = wall) with spacing `step_m` and top-left origin `(origin_x, origin_z)`.
    pub fn from_grid_maze<const COLS: usize, const ROWS: usize>(
        open: &[[u8; COLS]; ROWS],
        start: (usize, usize),
        goal: (usize, usize),
        step_m: f64,
        origin_x: f64,
        origin_z: f64,
    ) -> Result<Self, StigmergyError> {
        let mut net = Self::new();
        let mut node_of = [[None::<TubeNodeId>; COLS]; ROWS];

        for (r, row) in open.iter().enumerate() {
            for (c, &cell) in row.iter().enumerate() {
                if cell != 0 {
                    let x = origin_x + c as f64 * step_m;
                    let z = origin_z + r as f64 * step_m;
                    node_of[r][c] = Some(net.add_node(x, z)?);
                }
            }
        }

        for r in 0..ROWS {
            for c in 0..COLS {
                let Some(u) = node_of[r][c] else {
                    continue;
                };
                if c + 1 < COLS {
                    if let Some(v) = node_of[r][c + 1] {
                        net.add_edge(u, v, step_m, 1.0)?;
                    }
                }
                if r + 1 < ROWS {
                    if let Some(v) = node_of[r + 1][c] {
                        net.add_edge(u, v, step_m, 1.0)?;
                    }
                }
            }
        }

        let (Some(s), Some(t)) = (node_of[start.1][start.0], node_of[goal.1][goal.0]) else {
            return Err(StigmergyError::InvalidSourceSink);
        };
        net.set_source_sink(s, t)?;
        net.refresh_summary();
        Ok(net)
    }

    /// Computes the exact shortest-path length from `source` to `sink` using
    /// Dijkstra's algorithm on the tube lengths `L_ij`.
    pub fn dijkstra_shortest_path_length(&self) -> Option<f64> {
        let n = self.nodes.len();
        let (src, snk) = (self.source.index(), self.sink.index());
        if n < 2 || src >= n || snk >= n || src == snk {
            return None;
        }
        let mut dist = vec![f64::INFINITY; n];
        let mut visited = vec![false; n];
        dist[src] = 0.0;

        for _ in 0..n {
            let mut u = usize::MAX;
            let mut best = f64::INFINITY;
            for i in 0..n {
                if !visited[i] && dist[i] < best {
                    best = dist[i];
                    u = i;
                }
            }
            if u == usize::MAX || !best.is_finite() {
                break;
            }
            if u == snk {
                return Some(best);
            }
            visited[u] = true;

            for e in &self.edges {
                let (eu, ev) = (e.u.index(), e.v.index());
                let (a, b) = if eu == u {
                    (eu, ev)
                } else if ev == u {
                    (ev, eu)
                } else {
                    continue;
                };
                if !visited[b] {
                    let cand = dist[a] + e.length;
                    if cand < dist[b] {
                        dist[b] = cand;
                    }
                }
            }
        }
        let d = dist[snk];
        d.is_finite().then_some(d)
    }

    /// Traces the dominant converged path from `source` to `sink` by following
    /// the highest-conductivity unvisited outgoing tube at each junction,
    /// returning `(node_ids, total_length)`.
    pub fn converged_path(&self) -> Option<(Vec<TubeNodeId>, f64)> {
        let n = self.nodes.len();
        let (src, snk) = (self.source.index(), self.sink.index());
        if n < 2 || src == snk {
            return None;
        }
        let mut visited = vec![false; n];
        let mut path = vec![self.source];
        let mut total_len = 0.0;
        let mut cur = src;
        visited[cur] = true;

        for _ in 0..n {
            if cur == snk {
                return Some((path, total_len));
            }
            let mut best_next = usize::MAX;
            let mut best_d = -1.0;
            let mut best_len = 0.0;
            for e in &self.edges {
                let (eu, ev) = (e.u.index(), e.v.index());
                let next = if eu == cur {
                    ev
                } else if ev == cur {
                    eu
                } else {
                    continue;
                };
                if !visited[next] && e.conductivity > best_d {
                    best_d = e.conductivity;
                    best_next = next;
                    best_len = e.length;
                }
            }
            if best_next == usize::MAX {
                return None;
            }
            visited[best_next] = true;
            path.push(TubeNodeId(best_next));
            total_len += best_len;
            cur = best_next;
        }
        None
    }

    /// Stamps the network's current tube conductivities onto `trail` (channel
    /// `channel`) so renderers or game agents can sample the slime tubes
    /// through the shared [`TrailField::trail_at`] query.
    pub fn stamp_into_trail(&self, trail: &mut TrailField, channel: usize) {
        let _ = trail.clear_channel(channel);
        let max_d = self.max_conductivity().max(1e-12);
        let cs = trail.cell_size();
        for e in &self.edges {
            let norm = e.conductivity / max_d;
            if norm < 1e-4 {
                continue;
            }
            let a = self.nodes[e.u.index()];
            let b = self.nodes[e.v.index()];
            let steps = ((e.length / (cs * 0.5)) as usize).max(2);
            for s in 0..=steps {
                let t = s as f64 / steps as f64;
                let x = a.x + (b.x - a.x) * t;
                let z = a.z + (b.z - a.z) * t;
                trail.deposit(channel, x, z, norm);
            }
        }
    }
}
