//! Smoothly shaded, UV-mapped, seam-stitched GPU-skinned organic loft mesh
//! builder shared by quadruped and human rig builders in `simbiguity-locomotion-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::{pack_skin_buffer, Mesh, SkinVertex};

/// One cross-section ring along a lofted organic body part.
#[derive(Clone, Copy)]
pub(crate) struct LoftRing {
    pub center: Vec3,
    /// Half-width along the ring's local right axis (`+Z` for a `+X` spine).
    pub rx: f64,
    /// Upper half-height along `+up`.
    pub ry_top: f64,
    /// Lower half-height along `-up`.
    pub ry_bot: f64,
    /// Per-ring smooth skinning influence.
    pub skin: SkinVertex,
}

/// Accumulates smoothly shaded, UV-mapped, GPU-skinned organic geometry into a
/// single [`Mesh`] plus packed `[j0..j3, w0..w3]` skinning buffer.
pub(crate) struct SkinnedMeshBuilder {
    positions: Vec<Vec3>,
    uvs: Vec<[f64; 2]>,
    tangents: Vec<Vec3>,
    skins: Vec<SkinVertex>,
    indices: Vec<u32>,
    seam_pairs: Vec<(usize, usize)>,
}

impl SkinnedMeshBuilder {
    pub(crate) fn new() -> Self {
        Self {
            positions: Vec::new(),
            uvs: Vec::new(),
            tangents: Vec::new(),
            skins: Vec::new(),
            indices: Vec::new(),
            seam_pairs: Vec::new(),
        }
    }

    /// Sweeps a closed organic loft along `rings` with `segs` radial vertices
    /// per ring, outward-facing CCW winding, continuous arc-length UVs, and
    /// smooth end caps.
    #[inline(never)]
    pub(crate) fn add_loft(
        &mut self,
        rings: &[LoftRing],
        segs: usize,
        up_hint: Vec3,
        uv_scale: f64,
    ) {
        if rings.len() < 2 || segs < 4 {
            return;
        }
        let n_rings = rings.len();
        let stride = segs + 1;
        let base_v = self.positions.len() as u32;
        let mut arc_v = 0.0f64;

        for r in 0..n_rings {
            if r > 0 {
                arc_v += (rings[r].center - rings[r - 1].center).length() * uv_scale;
            }
            let tang = if r == 0 {
                rings[1].center - rings[0].center
            } else if r + 1 == n_rings {
                rings[r].center - rings[r - 1].center
            } else {
                rings[r + 1].center - rings[r - 1].center
            }
            .normalize()
            .unwrap_or(Vec3::X);

            let mut up = up_hint - tang * up_hint.dot(tang);
            if up.length() < 1e-6 {
                let alt = if tang.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                up = alt - tang * alt.dot(tang);
            }
            let up = up.normalize().unwrap_or(Vec3::Y);
            let right = tang.cross(up).normalize().unwrap_or(Vec3::Z);
            let up = right.cross(tang).normalize().unwrap_or(Vec3::Y);

            let ring = rings[r];
            let row_start = self.positions.len();
            for k in 0..=segs {
                let u = k as f64 / segs as f64;
                let theta = u * core::f64::consts::TAU;
                let c = cos(theta);
                let s = sin(theta);
                let ry = if s >= 0.0 { ring.ry_top } else { ring.ry_bot };
                let p = ring.center + right * (ring.rx * c) + up * (ry * s);
                let dp_du = (right * (-ring.rx * s) + up * (ry * c))
                    .normalize()
                    .unwrap_or(right);
                self.positions.push(p);
                self.uvs.push([u, arc_v]);
                self.tangents.push(dp_du);
                self.skins.push(ring.skin);
            }
            self.seam_pairs.push((row_start, row_start + segs));
        }

        for r in 0..(n_rings - 1) {
            let row0 = base_v + (r * stride) as u32;
            let row1 = base_v + ((r + 1) * stride) as u32;
            for k in 0..(segs as u32) {
                let a = row0 + k;
                let b = row1 + k;
                let c = row1 + k + 1;
                let d = row0 + k + 1;
                self.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }

        // Start cap (faces -tangent).
        let start_center_idx = self.positions.len() as u32;
        self.positions.push(rings[0].center);
        self.uvs.push([0.5, 0.0]);
        self.tangents.push(Vec3::Z);
        self.skins.push(rings[0].skin);
        for k in 0..(segs as u32) {
            self.indices
                .extend_from_slice(&[start_center_idx, base_v + k + 1, base_v + k]);
        }

        // End cap (faces +tangent).
        let end_center_idx = self.positions.len() as u32;
        let last_ring = rings[n_rings - 1];
        self.positions.push(last_ring.center);
        self.uvs.push([0.5, arc_v]);
        self.tangents.push(Vec3::Z);
        self.skins.push(last_ring.skin);
        let last_row = base_v + ((n_rings - 1) * stride) as u32;
        for k in 0..(segs as u32) {
            self.indices
                .extend_from_slice(&[end_center_idx, last_row + k, last_row + k + 1]);
        }
    }

    /// Adds a smooth ellipsoidal volume centred at `center` with radii `(rx, ry, rz)`
    /// bound to `skin`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_ellipsoid(
        &mut self,
        center: Vec3,
        rx: f64,
        ry: f64,
        rz: f64,
        rings_n: usize,
        segs: usize,
        skin: SkinVertex,
    ) {
        let mut rings = Vec::with_capacity(rings_n + 1);
        for i in 0..=rings_n {
            let t = i as f64 / rings_n as f64;
            let phi = (t - 0.5) * core::f64::consts::PI;
            let x = center.x + rx * sin(phi);
            let radial = cos(phi).max(0.03);
            rings.push(LoftRing {
                center: Vec3::new(x, center.y, center.z),
                rx: rz * radial,
                ry_top: ry * radial,
                ry_bot: ry * radial,
                skin,
            });
        }
        self.add_loft(&rings, segs, Vec3::Y, 1.8);
    }

    /// Computes area-weighted smooth vertex normals and emits `(Mesh, skin_buffer)`.
    pub(crate) fn finish(self) -> (Mesh, Vec<f32>) {
        let n = self.positions.len();
        let mut normals = vec![Vec3::ZERO; n];
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let e1 = self.positions[i1] - self.positions[i0];
            let e2 = self.positions[i2] - self.positions[i0];
            let fn_area = e1.cross(e2);
            normals[i0] += fn_area;
            normals[i1] += fn_area;
            normals[i2] += fn_area;
        }

        // Stitch seam normals for coincident vertices on closed loft seams.
        for &(a, b) in &self.seam_pairs {
            let sum = normals[a] + normals[b];
            normals[a] = sum;
            normals[b] = sum;
        }
        let mut vertices = Vec::with_capacity(n * 6);
        let mut surface = Vec::with_capacity(n * 6);
        for (i, raw_n) in normals.iter().enumerate() {
            let p = self.positions[i];
            let norm = raw_n.normalize().unwrap_or(Vec3::Y);
            let uv = self.uvs[i];
            let t_raw = self.tangents[i];
            let t_orth = (t_raw - norm * t_raw.dot(norm))
                .normalize()
                .unwrap_or_else(|| {
                    let alt = if norm.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                    alt.cross(norm).normalize().unwrap_or(Vec3::X)
                });
            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            surface.extend_from_slice(&[
                uv[0] as f32,
                uv[1] as f32,
                t_orth.x as f32,
                t_orth.y as f32,
                t_orth.z as f32,
                1.0,
            ]);
        }

        let skin_buf = pack_skin_buffer(&self.skins);
        (
            Mesh {
                vertices,
                indices: self.indices,
                surface,
            },
            skin_buf,
        )
    }
}
