//! Packing the probes for the GPU: one texture atlas of octahedral tiles,
//! and the uniforms that tell the shader how to find them.

use alloc::vec::Vec;

use super::octahedral::{INNER, TILE};
use super::Probes;

impl Probes {
    /// Size of the texture atlas: one [`TILE`]² tile per probe, `nx · ny`
    /// tiles across and `nz` down, irradiance in the top half and
    /// distances in the bottom half.
    pub fn atlas_size(&self) -> (u32, u32) {
        let [nx, ny, nz] = self.grid.counts;
        ((nx * ny * TILE) as u32, (nz * TILE * 2) as u32)
    }

    /// Writes the atlas into `out` as RGBA `f32`s, rows from the top:
    /// irradiance tiles (rgb lux, a = 1), then distance tiles (r mean, g
    /// mean²). Each tile's border repeats the octahedron's opposite edge.
    pub fn write_texels(&self, out: &mut Vec<f32>) {
        let (w, h) = self.atlas_size();
        let (w, h) = (w as usize, h as usize);
        out.clear();
        out.resize(w * h * 4, 0.0);
        let cols = self.grid.counts[0] * self.grid.counts[1];
        let half = h / 2;
        for p in 0..self.grid.len() {
            let (tx, ty) = ((p % cols) * TILE, (p / cols) * TILE);
            for by in 0..TILE {
                for bx in 0..TILE {
                    let (i, j) = border_source(bx, by);
                    let t = p * INNER * INNER + j * INNER + i;
                    let at = ((ty + by) * w + tx + bx) * 4;
                    if let (Some(&irr), Some(dst)) =
                        (self.irradiance.get(t), out.get_mut(at..at + 4))
                    {
                        dst.copy_from_slice(&[irr[0] as f32, irr[1] as f32, irr[2] as f32, 1.0]);
                    }
                    let at = ((half + ty + by) * w + tx + bx) * 4;
                    if let (Some(&d), Some(dst)) = (self.distance.get(t), out.get_mut(at..at + 4)) {
                        dst.copy_from_slice(&[d[0] as f32, d[1] as f32, 0.0, 1.0]);
                    }
                }
            }
        }
    }

    /// The probe uniforms the shaders read, as three `vec4`s: origin and
    /// normal bias; spacing and tiles per atlas row; counts and `1` (on).
    pub fn uniforms(&self) -> [[f32; 4]; 3] {
        let g = &self.grid;
        [
            [
                g.origin.x as f32,
                g.origin.y as f32,
                g.origin.z as f32,
                self.settings.normal_bias as f32,
            ],
            [
                g.spacing.x as f32,
                g.spacing.y as f32,
                g.spacing.z as f32,
                (g.counts[0] * g.counts[1]) as f32,
            ],
            [
                g.counts[0] as f32,
                g.counts[1] as f32,
                g.counts[2] as f32,
                1.0,
            ],
        ]
    }
}

/// The interior texel `(i, j)` that tile texel `(bx, by)` shows: itself
/// inside, and across the border the texel the octahedron wraps to
/// (mirrored along the edge; a corner takes the opposite corner).
fn border_source(bx: usize, by: usize) -> (usize, usize) {
    let last = TILE - 1;
    let m = INNER - 1;
    let (x, y) = (bx as isize - 1, by as isize - 1);
    match (bx == 0 || bx == last, by == 0 || by == last) {
        (false, false) => (x as usize, y as usize),
        (true, true) => (if bx == 0 { m } else { 0 }, if by == 0 { m } else { 0 }),
        (false, true) => (m - x as usize, if by == 0 { 0 } else { m }),
        (true, false) => (if bx == 0 { 0 } else { m }, m - y as usize),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ProbeGrid, ProbeSettings};
    use super::*;
    use simbiguity_geometry::Aabb;
    use simbiguity_math::Vec3;

    fn probes() -> Probes {
        let room = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(3.0, 2.0, 4.0),
        };
        Probes::new(ProbeGrid::in_cell(&room, 1.0), ProbeSettings::default())
    }

    /// Inside a tile, each texel shows itself, shifted by the one-texel
    /// border.
    #[test]
    fn border_source_inside_is_identity() {
        for by in 1..TILE - 1 {
            for bx in 1..TILE - 1 {
                assert_eq!(border_source(bx, by), (bx - 1, by - 1));
            }
        }
    }

    /// Across an edge the octahedron wraps with a mirror: the texel above
    /// the top-left interior texel is the top row read right to left, and
    /// each corner takes the diagonally opposite interior corner. That way
    /// the GPU's bilinear filter blends the right neighbours at the seams.
    #[test]
    fn border_source_mirrors_edges_and_swaps_corners() {
        let m = INNER - 1;
        assert_eq!(border_source(1, 0), (m, 0));
        assert_eq!(border_source(TILE - 2, 0), (0, 0));
        assert_eq!(border_source(0, 1), (0, m));
        assert_eq!(border_source(TILE - 1, 1), (m, m));
        assert_eq!(border_source(0, 0), (m, m));
        assert_eq!(border_source(TILE - 1, TILE - 1), (0, 0));
    }

    /// A 3 × 2 × 4 grid packs its 3 · 2 = 6 probes of each z layer across
    /// one row of tiles and its 4 layers down, twice (irradiance, then
    /// distance): 6·8 = 48 by 4·8·2 = 64 texels.
    #[test]
    fn atlas_size_counts_tiles() {
        let p = probes();
        assert_eq!(p.grid.counts, [3, 2, 4]);
        assert_eq!(p.atlas_size(), (48, 64));
    }

    /// The atlas holds four floats per texel; probes that have seen
    /// nothing are black with alpha 1 in both halves.
    #[test]
    fn write_texels_fills_every_texel() {
        let p = probes();
        let mut out = alloc::vec![9.0; 3];
        p.write_texels(&mut out);
        assert_eq!(out.len(), 48 * 64 * 4);
        for px in out.chunks(4) {
            assert_eq!(px, [0.0, 0.0, 0.0, 1.0]);
        }
    }

    /// The three uniform `vec4`s carry what the shader needs to find a
    /// point's probes: the first probe's position and the normal bias,
    /// the spacing and tiles per row, the counts and an "on" flag of 1.
    #[test]
    fn uniforms_describe_the_grid() {
        let p = probes();
        let u = p.uniforms();
        assert_eq!(u[0], [0.5, 0.5, 0.5, 0.15]);
        assert_eq!(u[1], [1.0, 1.0, 1.0, 6.0]);
        assert_eq!(u[2], [3.0, 2.0, 4.0, 1.0]);
    }
}
