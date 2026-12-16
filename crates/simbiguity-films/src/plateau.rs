//! Plateau's laws on a regular tetrahedral wire frame: six soap films meeting
//! three-at-a-time along four internal Plateau borders at `120°`, and the four
//! borders meeting at the central vertex at the Maraldi / tetrahedral angle
//! `arccos(−1/3) ≈ 109.4712°`.

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::{float, Vec3};

use crate::error::{check_positive, FilmsError};
use crate::minimal::{SoapMesh, SoapMeshKind};

/// Exact Plateau dihedral angle between three films meeting along a border
/// (`120°`).
pub const PLATEAU_FILM_ANGLE_DEG: f64 = 120.0;

/// Exact Plateau / Maraldi angle `arccos(−1/3) ≈ 109.47122°` between four
/// Plateau borders meeting at a point.
pub const PLATEAU_BORDER_ANGLE_DEG: f64 = 109.471_220_634_490_69;

/// Summary of measured Plateau angles on a tetrahedral soap-film frame.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateauAngles {
    /// Dihedral angles (degrees) between adjacent films meeting along the four
    /// internal Plateau borders (target `120°`).
    pub film_dihedral_deg: Vec<f64>,
    /// Pairwise angles (degrees) between the four internal Plateau borders at
    /// the central junction vertex (target `arccos(−1/3) ≈ 109.47°`).
    pub border_junction_deg: Vec<f64>,
}

impl PlateauAngles {
    /// Mean dihedral angle between films meeting along internal borders (deg).
    pub fn mean_film_angle_deg(&self) -> f64 {
        mean(&self.film_dihedral_deg)
    }

    /// Mean angle between the four Plateau borders at the central vertex (deg).
    pub fn mean_border_angle_deg(&self) -> f64 {
        mean(&self.border_junction_deg)
    }
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let sum: f64 = values.iter().copied().sum();
    sum / values.len() as f64
}

/// Returns the four corners of a regular tetrahedron centred at the origin
/// with edge length `edge_length`.
pub fn regular_tetrahedron_corners(edge_length: f64) -> [Vec3; 4] {
    // Vertices of (±1, ±1, ±1) with even parity have edge length 2√2.
    let s = edge_length / (2.0 * float::sqrt(2.0));
    [
        Vec3::new(s, s, s),
        Vec3::new(s, -s, -s),
        Vec3::new(-s, s, -s),
        Vec3::new(-s, -s, s),
    ]
}

impl SoapMesh {
    /// Builds the six-film soap mesh spanning a regular tetrahedral wire frame
    /// of edge length `edge_length`, starting with its central junction
    /// perturbed off-centre so relaxation via [`SoapMesh::relax`] visibly and
    /// genuinely drives the films and borders to Plateau equilibrium.
    pub fn tetrahedral_frame(edge_length: f64) -> Result<Self, FilmsError> {
        Self::tetrahedral_frame_with_subdivisions(edge_length, 6)
    }

    /// Builds a regular tetrahedral soap-film frame with `subdiv` edge
    /// subdivisions per film (`subdiv >= 2`).
    pub fn tetrahedral_frame_with_subdivisions(
        edge_length: f64,
        subdiv: usize,
    ) -> Result<Self, FilmsError> {
        let edge = check_positive("edge_length", edge_length)?;
        if subdiv < 2 {
            return Err(FilmsError::InvalidGeometry {
                name: "subdiv",
                value: subdiv,
            });
        }

        let corners = regular_tetrahedron_corners(edge);
        // Perturb the starting centre so relaxation genuinely finds Plateau's
        // equilibrium rather than starting at it by construction.
        let initial_center = Vec3::new(0.11 * edge, -0.09 * edge, 0.08 * edge);

        let mut vertices = Vec::new();
        let mut fixed = Vec::new();

        // Vertex 0: free central junction where all 4 Plateau borders meet.
        let center_vertex = 0usize;
        vertices.push(initial_center);
        fixed.push(false);

        // 4 internal Plateau border polylines: from center (k=0) to corner[c] (k=subdiv).
        let mut border_polylines: [Vec<usize>; 4] =
            [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for c in 0..4 {
            let mut poly = Vec::with_capacity(subdiv + 1);
            poly.push(center_vertex);
            for k in 1..=subdiv {
                let t = k as f64 / subdiv as f64;
                let p = initial_center + (corners[c] - initial_center) * t;
                let idx = vertices.len();
                vertices.push(p);
                // Only the tetrahedron wire corner (k == subdiv) is pinned.
                fixed.push(k == subdiv);
                poly.push(idx);
            }
            border_polylines[c] = poly;
        }

        // 6 triangular films spanning each wire edge (c_a, c_b) to the centre.
        let pairs = [(0usize, 1usize), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
        let mut triangles = Vec::new();

        for (ca, cb) in pairs {
            // Grid index table row[r][j] for r = 0..=subdiv, j = 0..=r:
            //   j == 0 -> border_polylines[ca][r]
            //   j == r -> border_polylines[cb][r]
            //   r == subdiv -> pinned wire edge between corners[ca] and corners[cb]
            let poly_a = &border_polylines[ca];
            let poly_b = &border_polylines[cb];
            let mut grid: Vec<Vec<usize>> = Vec::with_capacity(subdiv + 1);
            for r in 0..=subdiv {
                let mut row = Vec::with_capacity(r + 1);
                for j in 0..=r {
                    if j == 0 {
                        row.push(poly_a[r]);
                    } else if j == r {
                        row.push(poly_b[r]);
                    } else {
                        let wa = (r - j) as f64 / subdiv as f64;
                        let wb = j as f64 / subdiv as f64;
                        let wc = 1.0 - wa - wb;
                        let p = initial_center * wc + corners[ca] * wa + corners[cb] * wb;
                        let idx = vertices.len();
                        vertices.push(p);
                        fixed.push(r == subdiv);
                        row.push(idx);
                    }
                }
                grid.push(row);
            }

            for r in 0..subdiv {
                for j in 0..=r {
                    let top = grid[r][j];
                    let bl = grid[r + 1][j];
                    let br = grid[r + 1][j + 1];
                    triangles.push([top, bl, br]);
                    if j < r {
                        let top_r = grid[r][j + 1];
                        triangles.push([top, br, top_r]);
                    }
                }
            }
        }

        Ok(SoapMesh::from_internal(
            vertices,
            triangles,
            fixed,
            SoapMeshKind::TetrahedralFrame {
                edge_length: edge,
                center_vertex,
                border_polylines,
            },
        ))
    }

    /// Measures all dihedral angles between films meeting at the four internal
    /// Plateau borders, and all six pairwise angles between the four borders
    /// meeting at the central vertex.
    ///
    /// Returns `None` if this mesh was not created by
    /// [`SoapMesh::tetrahedral_frame`].
    pub fn plateau_angles(&self) -> Option<PlateauAngles> {
        let SoapMeshKind::TetrahedralFrame {
            center_vertex,
            border_polylines,
            ..
        } = &self.kind
        else {
            return None;
        };

        let center = self.state.vertices[*center_vertex];

        // 1. Pairwise angles between the 4 Plateau border directions leaving center.
        let mut border_dirs = [Vec3::ZERO; 4];
        for (c, poly) in border_polylines.iter().enumerate() {
            // Use the first internal segment (center -> poly[1]) for the local
            // junction tangent.
            let next_v = poly.get(1).copied().unwrap_or(*center_vertex);
            let d = self.state.vertices[next_v] - center;
            let len = d.length();
            border_dirs[c] = if len > 1e-12 {
                d * (1.0 / len)
            } else {
                Vec3::X
            };
        }

        let mut border_junction_deg = Vec::with_capacity(6);
        for i in 0..4 {
            for j in (i + 1)..4 {
                let cos_a = float::clamp_f64(border_dirs[i].dot(border_dirs[j]), -1.0, 1.0);
                border_junction_deg.push(float::acos(cos_a) * (180.0 / PI));
            }
        }

        // 2. Dihedral angles between the 3 films meeting along every segment of
        //    each internal Plateau border.
        let mut film_dihedral_deg = Vec::new();
        for poly in border_polylines {
            for seg in poly.windows(2) {
                let u = seg[0];
                let v = seg[1];
                let axis = self.state.vertices[v] - self.state.vertices[u];
                let axis_len = axis.length();
                if axis_len <= 1e-12 {
                    continue;
                }
                let axis_hat = axis * (1.0 / axis_len);

                // Find all triangles sharing edge (u, v) and project the vector
                // from u to the third vertex perpendicular to axis_hat.
                let mut sheet_dirs = Vec::new();
                for &[a, b, c] in &self.state.triangles {
                    let opp = if (a == u && b == v) || (a == v && b == u) {
                        Some(c)
                    } else if (b == u && c == v) || (b == v && c == u) {
                        Some(a)
                    } else if (c == u && a == v) || (c == v && a == u) {
                        Some(b)
                    } else {
                        None
                    };
                    if let Some(w) = opp {
                        let rel = self.state.vertices[w] - self.state.vertices[u];
                        let perp = rel - axis_hat * rel.dot(axis_hat);
                        let plen = perp.length();
                        if plen > 1e-12 {
                            sheet_dirs.push(perp * (1.0 / plen));
                        }
                    }
                }

                if sheet_dirs.len() == 3 {
                    for i in 0..3 {
                        for j in (i + 1)..3 {
                            let cos_a =
                                float::clamp_f64(sheet_dirs[i].dot(sheet_dirs[j]), -1.0, 1.0);
                            film_dihedral_deg.push(float::acos(cos_a) * (180.0 / PI));
                        }
                    }
                }
            }
        }

        Some(PlateauAngles {
            film_dihedral_deg,
            border_junction_deg,
        })
    }

    /// Returns the four tetrahedron wire corner positions and the central
    /// Plateau junction position (for rendering wire edges and internal
    /// borders).
    pub fn tetrahedral_frame_geometry(&self) -> Option<([Vec3; 4], Vec3, [Vec<Vec3>; 4])> {
        let SoapMeshKind::TetrahedralFrame {
            center_vertex,
            border_polylines,
            ..
        } = &self.kind
        else {
            return None;
        };
        let center = self.state.vertices[*center_vertex];
        let mut corners = [Vec3::ZERO; 4];
        let mut lines: [Vec<Vec3>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for (c, poly) in border_polylines.iter().enumerate() {
            let pts: Vec<Vec3> = poly.iter().map(|&idx| self.state.vertices[idx]).collect();
            if let Some(&last) = pts.last() {
                corners[c] = last;
            }
            lines[c] = pts;
        }
        Some((corners, center, lines))
    }
}
