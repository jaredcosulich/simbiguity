//! Exact periodic Voronoi tessellation via half-plane polygon clipping for
//! seeding [`crate::foam2d::Foam2d`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::error::FilmsError;
use crate::foam2d::Foam2d;
use crate::foam2d_types::{wrap_coord, wrap_delta, Foam2dParams, Foam2dState, FoamCell, FoamEdge};

pub(crate) fn ceil_int_sqrt(n: usize) -> usize {
    let mut r = float::floor(float::sqrt(n as f64)) as usize;
    if r * r < n {
        r += 1;
    }
    r.max(1)
}

/// Builds a periodic Voronoi foam from `sites` in `[0, box_size)²`.
pub(crate) fn build_periodic_voronoi(
    sites: &[[f64; 2]],
    box_size: f64,
    params: Foam2dParams,
) -> Result<Foam2d, FilmsError> {
    let cell_polys = clip_voronoi_cells(sites, box_size)?;
    let (vertices, cell_vids) = deduplicate_cell_rings(sites, &cell_polys, box_size)?;
    Ok(assemble_voronoi_network(
        sites, vertices, &cell_vids, box_size, params,
    ))
}

type VoronoiPoly = Vec<([f64; 2], usize)>;
type CellRing = Vec<(usize, usize)>;

fn clip_voronoi_cells(sites: &[[f64; 2]], box_size: f64) -> Result<Vec<VoronoiPoly>, FilmsError> {
    let n = sites.len();
    let mut cell_polys: Vec<VoronoiPoly> = Vec::with_capacity(n);

    for (i, &si) in sites.iter().enumerate() {
        let half = 0.65 * box_size;
        let mut poly: VoronoiPoly = vec![
            ([-half, -half], usize::MAX),
            ([half, -half], usize::MAX),
            ([half, half], usize::MAX),
            ([-half, half], usize::MAX),
        ];

        for (j, &sj) in sites.iter().enumerate() {
            for ox in -1..=1 {
                for oy in -1..=1 {
                    if i == j && ox == 0 && oy == 0 {
                        continue;
                    }
                    let dx = (sj[0] + ox as f64 * box_size) - si[0];
                    let dy = (sj[1] + oy as f64 * box_size) - si[1];
                    let d2 = dx * dx + dy * dy;
                    if d2 <= 1e-18 {
                        continue;
                    }
                    poly = clip_polygon_halfplane(&poly, dx, dy, 0.5 * d2, j);
                    if poly.len() < 3 {
                        return Err(FilmsError::InvalidGeometry {
                            name: "voronoi_cell",
                            value: i,
                        });
                    }
                }
            }
        }
        cell_polys.push(poly);
    }

    Ok(cell_polys)
}

fn deduplicate_cell_rings(
    sites: &[[f64; 2]],
    cell_polys: &[VoronoiPoly],
    box_size: f64,
) -> Result<(Vec<[f64; 2]>, Vec<CellRing>), FilmsError> {
    let tol = 1e-6 * box_size;
    let mut vertices: Vec<[f64; 2]> = Vec::new();
    let mut find_or_add_vertex = |wx: f64, wy: f64| -> usize {
        let x = wrap_coord(wx, box_size);
        let y = wrap_coord(wy, box_size);
        for (idx, v) in vertices.iter().enumerate() {
            let dx = wrap_delta(v[0] - x, box_size);
            let dy = wrap_delta(v[1] - y, box_size);
            if dx * dx + dy * dy <= tol * tol {
                return idx;
            }
        }
        let idx = vertices.len();
        vertices.push([x, y]);
        idx
    };

    let mut cell_vids: Vec<Vec<(usize, usize)>> = Vec::with_capacity(sites.len());
    for (i, poly) in cell_polys.iter().enumerate() {
        let si = sites[i];
        let mut ring: Vec<(usize, usize)> = Vec::with_capacity(poly.len());
        for &(rel, nb) in poly {
            let vid = find_or_add_vertex(si[0] + rel[0], si[1] + rel[1]);
            if ring.last().is_some_and(|&(prev_v, _)| prev_v == vid) {
                continue;
            }
            ring.push((vid, nb));
        }
        if ring.len() >= 2 && ring[0].0 == ring[ring.len() - 1].0 {
            ring.pop();
        }
        if ring.len() < 3 {
            return Err(FilmsError::InvalidGeometry {
                name: "voronoi_ring",
                value: i,
            });
        }
        cell_vids.push(ring);
    }

    Ok((vertices, cell_vids))
}

fn assemble_voronoi_network(
    sites: &[[f64; 2]],
    vertices: Vec<[f64; 2]>,
    cell_vids: &[CellRing],
    box_size: f64,
    params: Foam2dParams,
) -> Foam2d {
    let n = sites.len();
    let mut edges: Vec<FoamEdge> = Vec::new();
    let mut cells: Vec<FoamCell> = Vec::with_capacity(n);
    for (i, &site) in sites.iter().enumerate() {
        cells.push(FoamCell {
            id: i,
            sides: 0,
            area: 0.0,
            pressure: 0.0,
            centroid: site,
            vertices: Vec::new(),
            edges: Vec::new(),
            alive: true,
        });
    }

    for (cid, ring) in cell_vids.iter().enumerate() {
        let m = ring.len();
        for k in 0..m {
            let (va, nb) = ring[k];
            let (vb, _) = ring[(k + 1) % m];
            let existing = edges
                .iter()
                .position(|e| e.v0 == vb && e.v1 == va && e.left == nb && e.right == cid);
            let eid = if let Some(idx) = existing {
                idx
            } else {
                let idx = edges.len();
                edges.push(FoamEdge {
                    v0: va,
                    v1: vb,
                    left: cid,
                    right: nb,
                    curvature: 0.0,
                    half_angle: 0.0,
                    alive: true,
                });
                idx
            };
            cells[cid].vertices.push(va);
            cells[cid].edges.push(eid);
        }
        cells[cid].sides = cells[cid].edges.len();
    }

    let n_verts = vertices.len();
    let state = Foam2dState {
        box_size,
        vertices,
        vertex_alive: vec![true; n_verts],
        edges,
        cells,
        time_s: 0.0,
        steps: 0,
        t1_count: 0,
        t2_count: 0,
    };
    Foam2d::from_voronoi_state(params, state)
}

/// Clips a CCW polygon `(vertex_pos, outgoing_edge_neighbor)` against the
/// half-plane `nx * x + ny * y <= rhs`, tagging any newly created edge with
/// `clip_neighbor`.
fn clip_polygon_halfplane(
    poly: &[([f64; 2], usize)],
    nx: f64,
    ny: f64,
    rhs: f64,
    clip_neighbor: usize,
) -> Vec<([f64; 2], usize)> {
    let m = poly.len();
    if m < 3 {
        return Vec::new();
    }
    let eval = |p: [f64; 2]| nx * p[0] + ny * p[1] - rhs;
    let eps = 1e-12;

    let mut out: Vec<([f64; 2], usize)> = Vec::with_capacity(m + 1);
    for i in 0..m {
        let (p0, nb0) = poly[i];
        let (p1, _) = poly[(i + 1) % m];
        let d0 = eval(p0);
        let d1 = eval(p1);
        let in0 = d0 <= eps;
        let in1 = d1 <= eps;

        if in0 && in1 {
            out.push((p0, nb0));
        } else if in0 && !in1 {
            out.push((p0, nb0));
            let t = d0 / (d0 - d1);
            let inter = [p0[0] + t * (p1[0] - p0[0]), p0[1] + t * (p1[1] - p0[1])];
            out.push((inter, clip_neighbor));
        } else if !in0 && in1 {
            let t = d0 / (d0 - d1);
            let inter = [p0[0] + t * (p1[0] - p0[0]), p0[1] + t * (p1[1] - p0[1])];
            out.push((inter, nb0));
        }
    }

    let mut cleaned: Vec<([f64; 2], usize)> = Vec::with_capacity(out.len());
    for item in out {
        if let Some(last) = cleaned.last() {
            let dx = item.0[0] - last.0[0];
            let dy = item.0[1] - last.0[1];
            if dx * dx + dy * dy < 1e-18 {
                continue;
            }
        }
        cleaned.push(item);
    }
    if cleaned.len() >= 2 {
        let first = cleaned[0].0;
        let last = cleaned[cleaned.len() - 1].0;
        let dx = first[0] - last[0];
        let dy = first[1] - last[1];
        if dx * dx + dy * dy < 1e-18 {
            cleaned.pop();
        }
    }
    cleaned
}
