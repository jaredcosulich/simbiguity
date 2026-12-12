//! Finding the water's surface: from particles to a smooth shape.
//!
//! The liquid is a cloud of particles ([`crate::flip`]); to draw it we need
//! a surface. Two steps:
//!
//! 1. **A smooth density field.** Every particle spreads a soft bump,
//!    `k(s) = (1 − s²)³` for `s = distance / radius < 1`, onto a fine grid
//!    of sample points. Summing the bumps and dividing by what a completely
//!    full region would give makes a field that is about 1 deep in the
//!    water, 0 in the air and passes smoothly through ½ at the surface.
//! 2. **An iso-surface.** The surface is where the field equals ½. In 3D,
//!    [`marching_tetrahedra`] finds it: each little cube of samples is cut
//!    into six tetrahedra, and in each one the surface crosses the edges
//!    whose two ends lie on opposite sides of ½, at the point found by
//!    linear interpolation. A tetrahedron has only three cases (no
//!    crossing, one corner cut off, or two corners split from two), so
//!    unlike classic marching cubes it needs no 256-entry table and has no
//!    ambiguous cases that leave holes.
//!
//! The normal at each surface point is the field's gradient, pointing out
//! of the water (toward lower density), which is what lighting needs.
//! In 2D the field itself is drawn: each pixel reads it and is water
//! wherever it is above ½.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use crate::flip::Particle;
use crate::grid::{Boundary, Grid};

/// Samples of a scalar on a regular lattice: sample `(i, j, k)` sits at
/// `origin + (i, j, k)·spacing`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScalarField {
    /// Samples along x, y and z (1 along a flat axis).
    pub dims: [usize; 3],
    /// Distance between samples, metres.
    pub spacing: f64,
    /// Where sample (0, 0, 0) sits, metres.
    pub origin: [f64; 3],
    /// The values, x fastest, then y, then z.
    pub values: Vec<f64>,
}

impl ScalarField {
    /// The flat index of sample `(i, j, k)`.
    pub fn index(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.dims[0] * (j + self.dims[1] * k)
    }

    /// The value of sample `(i, j, k)`.
    pub fn at(&self, i: usize, j: usize, k: usize) -> f64 {
        self.values[self.index(i, j, k)]
    }

    /// Where sample `(i, j, k)` sits, metres.
    pub fn position(&self, i: usize, j: usize, k: usize) -> [f64; 3] {
        [
            self.origin[0] + i as f64 * self.spacing,
            self.origin[1] + j as f64 * self.spacing,
            self.origin[2] + k as f64 * self.spacing,
        ]
    }

    /// Bilinear/trilinear interpolation at `p` (clamped to the lattice).
    pub fn sample(&self, p: [f64; 3]) -> f64 {
        let mut idx = [[0usize; 2]; 3];
        let mut t = [0.0; 3];
        for a in 0..3 {
            if self.dims[a] < 2 {
                continue;
            }
            let last = (self.dims[a] - 1) as f64;
            let g = simbiguity_math::clamp_f64((p[a] - self.origin[a]) / self.spacing, 0.0, last);
            let i0 = (g as usize).min(self.dims[a] - 2);
            idx[a] = [i0, i0 + 1];
            t[a] = g - i0 as f64;
        }
        let mut total = 0.0;
        for (dk, wk) in [(0, 1.0 - t[2]), (1, t[2])] {
            for (dj, wj) in [(0, 1.0 - t[1]), (1, t[1])] {
                for (di, wi) in [(0, 1.0 - t[0]), (1, t[0])] {
                    let w = wi * wj * wk;
                    if w != 0.0 {
                        total += w * self.at(idx[0][di], idx[1][dj], idx[2][dk]);
                    }
                }
            }
        }
        total
    }

    /// The gradient at sample `(i, j, k)` by central differences (one-sided
    /// at the edges; zero along a flat axis).
    pub fn gradient(&self, ijk: [usize; 3]) -> [f64; 3] {
        let mut g = [0.0; 3];
        for (a, ga) in g.iter_mut().enumerate() {
            if self.dims[a] < 2 {
                continue;
            }
            let mut lo = ijk;
            let mut hi = ijk;
            if ijk[a] > 0 {
                lo[a] -= 1;
            }
            if ijk[a] + 1 < self.dims[a] {
                hi[a] += 1;
            }
            let span = (hi[a] - lo[a]) as f64 * self.spacing;
            *ga = (self.at(hi[0], hi[1], hi[2]) - self.at(lo[0], lo[1], lo[2])) / span;
        }
        g
    }
}

/// The smooth "how much water is here" field: `samples_per_cell` samples
/// per grid cell along each active axis, each particle spreading a bump of
/// `radius` metres, normalised so a region full of particles at the
/// fill density reads about 1.
pub fn particle_density(
    grid: &Grid,
    particles: &[Particle],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
) -> ScalarField {
    splat(
        grid,
        particles,
        particles_per_cell,
        samples_per_cell,
        radius,
    )
}

/// Marks every lattice sample inside a deep grid-only `interior` cell with
/// density at least `1.0` so narrow-band surfaces have no hollow cavity.
fn fill_interior_density(grid: &Grid, interior: &[bool], field: &mut ScalarField) {
    if interior.len() != grid.cell_count() || !interior.iter().any(|&v| v) {
        return;
    }
    let n = grid.dims();
    let h = grid.spacing();
    let [dx, dy, dz] = field.dims;
    for k in 0..dz {
        let pz = field.origin[2] + k as f64 * field.spacing;
        let ck = if n[2] > 1 {
            (float::floor(pz / h).max(0.0) as usize).min(n[2] - 1)
        } else {
            0
        };
        for j in 0..dy {
            let py = field.origin[1] + j as f64 * field.spacing;
            let cj = (float::floor(py / h).max(0.0) as usize).min(n[1] - 1);
            for i in 0..dx {
                let px = field.origin[0] + i as f64 * field.spacing;
                let ci = (float::floor(px / h).max(0.0) as usize).min(n[0] - 1);
                if interior[grid.cell(ci, cj, ck)] {
                    let idx = i + dx * (j + dy * k);
                    if field.values[idx] < 1.0 {
                        field.values[idx] = 1.0;
                    }
                }
            }
        }
    }
}

/// Like [`particle_density`], but fills in deep grid-only `interior` cells
/// (whose particles were culled by narrow-band FLIP) with density `1.0` so
/// the drawn surface has no hollow cavity inside the water.
pub fn particle_density_narrow_band(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
) -> ScalarField {
    let mut field = splat(
        grid,
        particles,
        particles_per_cell,
        samples_per_cell,
        radius,
    );
    fill_interior_density(grid, interior, &mut field);
    field
}

/// Spreads every particle's bump onto a lattice of `samples_per_cell`
/// samples per cell, starting on the box's corner.
fn splat(
    grid: &Grid,
    particles: &[Particle],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
) -> ScalarField {
    let n = grid.dims();
    let h = grid.spacing();
    let spc = samples_per_cell.max(1);
    let spacing = h / spc as f64;
    let size = grid.size();
    let mut dims = [1usize; 3];
    let mut origin = [0.0; 3];
    let mut active = 0;
    for a in 0..3 {
        if grid.active(a) {
            dims[a] = n[a] * spc + 1;
            active += 1;
        } else {
            origin[a] = 0.5 * size[a];
        }
    }
    let mut values = vec![0.0; dims[0] * dims[1] * dims[2]];
    let r = radius.max(1e-9);
    // ∫ k over the bump: πR²/4 in 2D, (64π/315)·R³ in 3D. Times the
    // number of particles per unit area or volume, that is what a full
    // region sums to.
    let pi = core::f64::consts::PI;
    let full = if active == 3 {
        particles_per_cell as f64 / (h * h * h) * 64.0 * pi / 315.0 * r * r * r
    } else {
        particles_per_cell as f64 / (h * h) * pi / 4.0 * r * r
    };
    let reach = float::floor(r / spacing) as i64 + 1;
    let mut bump = |pos: [f64; 3]| {
        let mut lo = [0i64; 3];
        let mut hi = [0i64; 3];
        for a in 0..3 {
            if dims[a] > 1 {
                let c = float::round((pos[a] - origin[a]) / spacing) as i64;
                lo[a] = (c - reach).max(0);
                hi[a] = (c + reach).min(dims[a] as i64 - 1);
            }
        }
        for k in lo[2]..=hi[2] {
            for j in lo[1]..=hi[1] {
                for i in lo[0]..=hi[0] {
                    let q = [
                        origin[0] + i as f64 * spacing,
                        origin[1] + j as f64 * spacing,
                        origin[2] + k as f64 * spacing,
                    ];
                    let mut d2 = 0.0;
                    for a in 0..3 {
                        if dims[a] > 1 {
                            let d = q[a] - pos[a];
                            d2 += d * d;
                        }
                    }
                    let s2 = d2 / (r * r);
                    if s2 < 1.0 {
                        let w = 1.0 - s2;
                        let idx = i as usize + dims[0] * (j as usize + dims[1] * k as usize);
                        values[idx] += w * w * w;
                    }
                }
            }
        }
    };
    // A wall of the box reflects: each particle near one also counts as
    // its mirror image beyond it. Otherwise the water would look thinner
    // against every wall (there are no particles inside the wall to fill
    // out the bump sum), and the surface would seem to dip there.
    let reflects = |a: usize, side: usize| {
        let b = grid.boundaries().axis(a)[side];
        grid.active(a) && b != Boundary::Open && b != Boundary::Periodic
    };
    for p in particles {
        let mut options = [[p.position[0]; 2], [p.position[1]; 2], [p.position[2]; 2]];
        let mut count = [1usize; 3];
        for a in 0..3 {
            let x = p.position[a];
            if reflects(a, 0) && x < r {
                options[a][1] = -x;
                count[a] = 2;
            } else if reflects(a, 1) && size[a] - x < r {
                options[a][1] = 2.0 * size[a] - x;
                count[a] = 2;
            }
        }
        for k in 0..count[2] {
            for j in 0..count[1] {
                for i in 0..count[0] {
                    bump([options[0][i], options[1][j], options[2][k]]);
                }
            }
        }
    }
    if full > 0.0 {
        values.iter_mut().for_each(|v| *v /= full);
    }
    ScalarField {
        dims,
        spacing,
        origin,
        values,
    }
}

/// A triangle mesh of a surface: positions, unit normals, and three
/// indices per triangle (anticlockwise seen from outside).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SurfaceMesh {
    /// Vertex positions, metres.
    pub positions: Vec<[f64; 3]>,
    /// Unit normals, pointing out of the water.
    pub normals: Vec<[f64; 3]>,
    /// Three per triangle.
    pub indices: Vec<u32>,
}

impl SurfaceMesh {
    /// Triangles in the mesh.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Interleaved `x y z nx ny nz` per vertex as `f32`, the layout the
    /// renderer's meshes use.
    pub fn interleaved(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.positions.len() * 6);
        for (p, n) in self.positions.iter().zip(&self.normals) {
            out.extend(p.iter().chain(n).map(|v| *v as f32));
        }
        out
    }
}

/// The six tetrahedra of a cube, all sharing the diagonal from corner 0 to
/// corner 6 (corners numbered as in [`CORNERS`]). Neighbouring cubes cut
/// their shared faces along the same diagonals, so the surface has no
/// cracks between cubes.
const TETS: [[usize; 4]; 6] = [
    [0, 5, 1, 6],
    [0, 1, 2, 6],
    [0, 2, 3, 6],
    [0, 3, 7, 6],
    [0, 7, 4, 6],
    [0, 4, 5, 6],
];

/// Cube corner offsets, marching-cubes numbering.
const CORNERS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [1, 1, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [1, 1, 1],
    [0, 1, 1],
];

/// The surface where `field = iso`, by marching tetrahedra. "Inside" is
/// `field ≥ iso`. Vertices on a shared edge are shared between triangles,
/// so a closed shape gives a closed (watertight) mesh. Needs at least two
/// samples along every axis; a flat field gives an empty mesh.
pub fn marching_tetrahedra(field: &ScalarField, iso: f64) -> SurfaceMesh {
    let mut mesh = SurfaceMesh::default();
    let d = field.dims;
    if d.iter().any(|&n| n < 2) {
        return mesh;
    }
    // Edge (lower sample index, higher sample index) -> vertex number.
    let mut made: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for k in 0..d[2] - 1 {
        for j in 0..d[1] - 1 {
            for i in 0..d[0] - 1 {
                let corner = |c: usize| {
                    let o = CORNERS[c];
                    [i + o[0], j + o[1], k + o[2]]
                };
                for tet in TETS {
                    let v: [[usize; 3]; 4] = [
                        corner(tet[0]),
                        corner(tet[1]),
                        corner(tet[2]),
                        corner(tet[3]),
                    ];
                    let inside: Vec<usize> = (0..4)
                        .filter(|&q| field.at(v[q][0], v[q][1], v[q][2]) >= iso)
                        .collect();
                    let outside: Vec<usize> = (0..4).filter(|q| !inside.contains(q)).collect();
                    let mut edge = |a: usize, b: usize, mesh: &mut SurfaceMesh| {
                        vertex_on_edge(field, iso, v[a], v[b], &mut made, mesh)
                    };
                    match inside.len() {
                        1 | 3 => {
                            let (lone, rest) = if inside.len() == 1 {
                                (inside[0], &outside)
                            } else {
                                (outside[0], &inside)
                            };
                            let a = edge(lone, rest[0], &mut mesh);
                            let b = edge(lone, rest[1], &mut mesh);
                            let c = edge(lone, rest[2], &mut mesh);
                            push_oriented(&mut mesh, [a, b, c]);
                        }
                        2 => {
                            let (p, q) = (inside[0], inside[1]);
                            let (r, s) = (outside[0], outside[1]);
                            let a = edge(p, r, &mut mesh);
                            let b = edge(p, s, &mut mesh);
                            let c = edge(q, s, &mut mesh);
                            let e = edge(q, r, &mut mesh);
                            push_oriented(&mut mesh, [a, b, c]);
                            push_oriented(&mut mesh, [a, c, e]);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    mesh
}

/// The vertex where the surface crosses the edge between samples `a` and
/// `b`, made once and shared.
fn vertex_on_edge(
    field: &ScalarField,
    iso: f64,
    a: [usize; 3],
    b: [usize; 3],
    made: &mut BTreeMap<(usize, usize), u32>,
    mesh: &mut SurfaceMesh,
) -> u32 {
    let ia = field.index(a[0], a[1], a[2]);
    let ib = field.index(b[0], b[1], b[2]);
    let key = (ia.min(ib), ia.max(ib));
    if let Some(&v) = made.get(&key) {
        return v;
    }
    let (fa, fb) = (field.values[ia], field.values[ib]);
    let t = if fb != fa {
        ((iso - fa) / (fb - fa)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let pa = field.position(a[0], a[1], a[2]);
    let pb = field.position(b[0], b[1], b[2]);
    let ga = field.gradient(a);
    let gb = field.gradient(b);
    let mut pos = [0.0; 3];
    let mut normal = [0.0; 3];
    for c in 0..3 {
        pos[c] = pa[c] + (pb[c] - pa[c]) * t;
        // Out of the water is down the density gradient.
        normal[c] = -(ga[c] + (gb[c] - ga[c]) * t);
    }
    let len = float::sqrt(normal.iter().map(|x| x * x).sum());
    if len > 0.0 {
        normal.iter_mut().for_each(|x| *x /= len);
    }
    let v = mesh.positions.len() as u32;
    mesh.positions.push(pos);
    mesh.normals.push(normal);
    made.insert(key, v);
    v
}

/// Adds triangle `t`, flipping its winding if needed so that it turns
/// anticlockwise seen from outside (its face normal agrees with the vertex
/// normals). A triangle squashed to zero area is skipped.
fn push_oriented(mesh: &mut SurfaceMesh, t: [u32; 3]) {
    if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
        return;
    }
    let p = |i: u32| mesh.positions[i as usize];
    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let face = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let mut avg = [0.0; 3];
    for &i in &t {
        let n = mesh.normals[i as usize];
        for c in 0..3 {
            avg[c] += n[c];
        }
    }
    let dot = face[0] * avg[0] + face[1] * avg[1] + face[2] * avg[2];
    if dot < 0.0 {
        mesh.indices.extend([t[0], t[2], t[1]]);
    } else {
        mesh.indices.extend(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;

    /// A 2 × 2 lattice of one-metre spacing holding 0, 1 (bottom row) and
    /// 2, 3 (top row).
    fn square() -> ScalarField {
        ScalarField {
            dims: [2, 2, 1],
            spacing: 1.0,
            origin: [0.0; 3],
            values: vec![0.0, 1.0, 2.0, 3.0],
        }
    }

    /// Bilinear interpolation: the middle of the square is the average of
    /// its four corners, (0 + 1 + 2 + 3) / 4 = 1.5, halfway along the
    /// bottom edge is 0.5, and a point outside is clamped to the edge.
    #[test]
    fn sample_interpolates_between_lattice_points() {
        let f = square();
        assert_eq!(f.sample([0.5, 0.5, 0.0]), 1.5);
        assert_eq!(f.sample([0.5, 0.0, 0.0]), 0.5);
        assert_eq!(f.sample([5.0, -5.0, 0.0]), 1.0);
    }

    /// Lattice bookkeeping: sample (1, 1) is fourth in x-fastest order,
    /// holds 3, and sits one metre along each axis from the origin.
    #[test]
    fn index_at_and_position_agree() {
        let f = square();
        assert_eq!(f.index(1, 1, 0), 3);
        assert_eq!(f.at(1, 1, 0), 3.0);
        assert_eq!(f.position(1, 1, 0), [1.0, 1.0, 0.0]);
    }

    /// The field rises by 1 per metre in x and 2 per metre in y, so its
    /// gradient is (1, 2, 0) everywhere, flat z included.
    #[test]
    fn gradient_of_a_plane_is_its_slope() {
        let f = square();
        assert_eq!(f.gradient([0, 0, 0]), [1.0, 2.0, 0.0]);
        assert_eq!(f.gradient([1, 1, 0]), [1.0, 2.0, 0.0]);
    }

    /// Particles at the fill density read about 1 deep in the water, even
    /// right against a wall (each particle near one is mirrored beyond it),
    /// and 0 well up in the air.
    #[test]
    fn particle_density_is_one_in_water_and_zero_in_air() {
        let g = Grid::new(8, 8, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let mut water = Vec::new();
        for j in 0..8 {
            for i in 0..16 {
                water.push(Particle {
                    position: [0.025 + 0.05 * i as f64, 0.025 + 0.05 * j as f64, 0.05],
                    velocity: [0.0; 3],
                });
            }
        }
        let f = particle_density(&g, &water, 4, 2, 0.1);
        let middle = f.sample([0.4, 0.15, 0.05]);
        let wall = f.sample([0.0, 0.15, 0.05]);
        assert!((middle - 1.0).abs() < 0.05, "middle {middle}");
        assert!((wall - 1.0).abs() < 0.05, "wall {wall}");
        assert_eq!(f.sample([0.4, 0.7, 0.05]), 0.0);
    }

    /// A ball of radius 3 drawn by marching tetrahedra: every vertex lies
    /// within a tenth of a sample of 3 from the centre, every normal points
    /// outward, and every edge is shared by exactly two triangles, so the
    /// mesh is watertight.
    #[test]
    fn marching_tetrahedra_wraps_a_ball_watertight() {
        let n = 10;
        let c = 4.5;
        let mut values = Vec::new();
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let d = [i as f64 - c, j as f64 - c, k as f64 - c];
                    values.push(3.0 - float::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]));
                }
            }
        }
        let field = ScalarField {
            dims: [n, n, n],
            spacing: 1.0,
            origin: [0.0; 3],
            values,
        };
        let mesh = marching_tetrahedra(&field, 0.0);
        assert!(mesh.triangle_count() > 100);
        for (p, nrm) in mesh.positions.iter().zip(&mesh.normals) {
            let d = [p[0] - c, p[1] - c, p[2] - c];
            let r = float::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
            assert!((r - 3.0).abs() < 0.1, "radius {r}");
            assert!(d[0] * nrm[0] + d[1] * nrm[1] + d[2] * nrm[2] > 0.0);
        }
        let mut edges: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        for t in mesh.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|&count| count == 2));
    }

    /// Triangles wind anticlockwise seen from outside: each face's normal
    /// (by the right-hand rule) points away from the ball's centre.
    #[test]
    fn marching_tetrahedra_winds_triangles_outward() {
        let n = 6;
        let mut values = Vec::new();
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let d = [i as f64 - 2.5, j as f64 - 2.5, k as f64 - 2.5];
                    values.push(2.0 - float::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]));
                }
            }
        }
        let field = ScalarField {
            dims: [n, n, n],
            spacing: 1.0,
            origin: [0.0; 3],
            values,
        };
        let mesh = marching_tetrahedra(&field, 0.0);
        for t in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|q| mesh.positions[t[q] as usize]);
            let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let face = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let out = [a[0] - 2.5, a[1] - 2.5, a[2] - 2.5];
            assert!(face[0] * out[0] + face[1] * out[1] + face[2] * out[2] > 0.0);
        }
    }

    /// A flat (2D) field has no volume to wrap, so the mesh is empty; and
    /// an empty mesh has no triangles and nothing to interleave.
    #[test]
    fn marching_tetrahedra_of_a_flat_field_is_empty() {
        let mesh = marching_tetrahedra(&square(), 1.5);
        assert_eq!(mesh.triangle_count(), 0);
        assert!(mesh.interleaved().is_empty());
    }

    /// The renderer's layout: six floats per vertex, position then normal.
    #[test]
    fn interleaved_puts_position_then_normal() {
        let mesh = SurfaceMesh {
            positions: vec![[1.0, 2.0, 3.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            indices: Vec::new(),
        };
        assert_eq!(mesh.interleaved(), vec![1.0, 2.0, 3.0, 0.0, 1.0, 0.0]);
    }

    /// Deep narrow-band interior cells with zero particles still read density
    /// 1.0 so the rendered surface stays solid instead of hollow, while air
    /// cells stay at 0.0.
    #[test]
    fn particle_density_narrow_band_fills_interior_cavity_only() {
        let g = Grid::new(4, 4, 1, 0.1, Boundaries::closed()).expect("valid");
        let mut interior = vec![false; g.cell_count()];
        interior[g.cell(1, 1, 0)] = true;
        let f = particle_density_narrow_band(&g, &[], &interior, 4, 2, 0.1);
        assert_eq!(f.sample([0.15, 0.15, 0.05]), 1.0);
        assert_eq!(f.sample([0.35, 0.35, 0.05]), 0.0);
    }
}
