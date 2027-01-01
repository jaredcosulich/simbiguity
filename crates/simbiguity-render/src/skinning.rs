//! GPU linear blend skinning (LBS): bone palettes, 4-influence weight
//! normalisation, draw-command encoding, and an exact CPU twin for verification.
//!
//! ## How linear blend skinning works
//!
//! Each vertex of a skinned mesh is authored in a canonical **bind pose**
//! (rest pose) with position $\mathbf{p}_0$, normal $\mathbf{n}_0$, up to
//! [`MAX_INFLUENCES`] (`4`) bone indices $(j_0, j_1, j_2, j_3)$, and
//! non-negative blend weights $(w_0, w_1, w_2, w_3)$ summing to $1$.
//!
//! Each bone $i$ has a bind-pose transform $B_i$ (bone $\to$ rest model space)
//! and a live pose transform $W_i$ driven directly by the physics engine
//! (e.g. `simbiguity-locomotion`'s segment transforms). The per-bone **skinning
//! matrix** sent to the vertex shader is:
//!
//! $$M_i = W_i \, B_i^{-1}$$
//!
//! In the vertex shader (`site/js/shaders/mesh_skinned.vert`), the blended
//! matrix is the convex combination:
//!
//! $$S = \sum_{k=0}^{3} w_k \, M_{j_k}$$
//!
//! Because $\sum w_k = 1$, an identity bone palette ($M_i = I$) gives $S = I$
//! and leaves every vertex completely unchanged. Positions transform by
//! $M_{\text{model}} \, S \, \mathbf{p}_0$, while normals use the inverse
//! transpose of the upper $3 \times 3$ to stay perpendicular under non-uniform
//! scale or shear.
//!
//! ## Buffer layout
//!
//! Per-vertex skinning attributes live alongside the mesh in
//! [`crate::Scene::mesh_skin_weights`] (just like lightmap UVs) as
//! [`SKIN_STRIDE`] (`8`) interleaved `f32` values per vertex:
//! `[j0, j1, j2, j3, w0, w1, w2, w3]`.
//!
//! Bone palettes are uploaded via [`crate::Command::SetBonePalette`] (opcode
//! `42`) with up to [`MAX_BONES`] (`32`) column-major `4×4` matrices (`128`
//! uniform `vec4` slots — safely within WebGL2's minimum `256`
//! `MAX_VERTEX_UNIFORM_VECTORS`).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::{Mat4, Vec3};

use crate::commands::CommandBuffer;
use crate::mesh::{Mesh, VERTEX_STRIDE};

/// Maximum bones in one [`BonePalette`] (`32 × 4 = 128` vertex uniform `vec4`s,
/// fitting well under WebGL2's guaranteed `256` `MAX_VERTEX_UNIFORM_VECTORS`).
pub const MAX_BONES: usize = 32;

/// Number of bone influences per vertex (`a_joints` / `a_weights` `vec4`).
pub const MAX_INFLUENCES: usize = 4;

/// Interleaved `f32` count per vertex in a packed skin buffer:
/// `[j0, j1, j2, j3, w0, w1, w2, w3]`.
pub const SKIN_STRIDE: usize = 8;

/// Identity `4×4` column-major `f32` matrix.
pub const IDENTITY_MAT4_F32: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

/// Handle to a [`BonePalette`] registered on a [`crate::Scene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BonePaletteId(pub usize);

/// Four bone indices and normalised blend weights for a single mesh vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinVertex {
    /// Bone indices into the active [`BonePalette`] (`0..MAX_BONES`).
    pub joints: [u16; MAX_INFLUENCES],
    /// Non-negative blend weights summing to `1.0`.
    pub weights: [f32; MAX_INFLUENCES],
}

impl Default for SkinVertex {
    fn default() -> Self {
        Self::rigid(0)
    }
}

impl SkinVertex {
    /// Constructs a vertex bound with normalised `weights` across `joints`.
    pub fn new(joints: [u16; MAX_INFLUENCES], weights: [f32; MAX_INFLUENCES]) -> Self {
        let clamped_joints = [
            joints[0].min((MAX_BONES - 1) as u16),
            joints[1].min((MAX_BONES - 1) as u16),
            joints[2].min((MAX_BONES - 1) as u16),
            joints[3].min((MAX_BONES - 1) as u16),
        ];
        Self {
            joints: clamped_joints,
            weights: normalise_weights(weights),
        }
    }

    /// Constructs a vertex bound rigidly (`100%` weight) to a single `joint`.
    pub fn rigid(joint: u16) -> Self {
        let j = joint.min((MAX_BONES - 1) as u16);
        Self {
            joints: [j, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }

    /// Constructs a vertex blended smoothly between two bones (`t ∈ [0, 1]` on `joint_b`).
    pub fn blend2(joint_a: u16, joint_b: u16, weight_b: f32) -> Self {
        let wb = if weight_b.is_finite() {
            weight_b.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self::new([joint_a, joint_b, 0, 0], [1.0 - wb, wb, 0.0, 0.0])
    }
}

/// Normalises four bone influence weights so all entries are finite, non-negative,
/// and sum to `1.0` within floating-point precision.
///
/// Negative, `NaN`, or infinite entries are clamped to `0.0`. If the remaining
/// sum is `<= 1e-12`, the fallback `[1.0, 0.0, 0.0, 0.0]` is returned so every
/// vertex always has a valid affine partition of unity.
pub fn normalise_weights(weights: [f32; MAX_INFLUENCES]) -> [f32; MAX_INFLUENCES] {
    let mut clean = [0.0f64; MAX_INFLUENCES];
    let mut sum = 0.0f64;
    for (dst, &w) in clean.iter_mut().zip(&weights) {
        if w.is_finite() && w > 0.0 {
            let v = f64::from(w);
            *dst = v;
            sum += v;
        }
    }
    if sum <= 1e-12 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let inv = 1.0 / sum;
    [
        (clean[0] * inv) as f32,
        (clean[1] * inv) as f32,
        (clean[2] * inv) as f32,
        (clean[3] * inv) as f32,
    ]
}

/// Packs per-vertex [`SkinVertex`] influences into the interleaved `f32` GPU
/// buffer (`[j0, j1, j2, j3, w0, w1, w2, w3]`, [`SKIN_STRIDE`] floats per vertex).
#[inline(never)]
pub fn pack_skin_buffer(vertices: &[SkinVertex]) -> Vec<f32> {
    let mut out = Vec::with_capacity(vertices.len() * SKIN_STRIDE);
    for v in vertices {
        let w = normalise_weights(v.weights);
        let max_j = (MAX_BONES - 1) as u16;
        out.extend_from_slice(&[
            f32::from(v.joints[0].min(max_j)),
            f32::from(v.joints[1].min(max_j)),
            f32::from(v.joints[2].min(max_j)),
            f32::from(v.joints[3].min(max_j)),
            w[0],
            w[1],
            w[2],
            w[3],
        ]);
    }
    out
}

/// Column-major `f32` skinning matrix array uploaded to `u_bones[MAX_BONES]`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BonePalette {
    /// Skinning matrices $M_i = W_i \, B_i^{-1}$, column-major (`len <= MAX_BONES`).
    pub matrices: Vec<[f32; 16]>,
}

impl BonePalette {
    /// Creates an identity palette of `bone_count` bones (clamped to `1..=MAX_BONES`).
    pub fn identity(bone_count: usize) -> Self {
        let count = bone_count.clamp(1, MAX_BONES);
        Self {
            matrices: vec![IDENTITY_MAT4_F32; count],
        }
    }

    /// Creates a palette from already-composed `Mat4` skinning matrices
    /// (truncated to [`MAX_BONES`]).
    pub fn from_mat4s(mats: &[Mat4]) -> Self {
        let count = mats.len().min(MAX_BONES);
        let mut matrices = Vec::with_capacity(count);
        for m in mats.iter().take(count) {
            matrices.push(mat4_to_f32(m));
        }
        Self { matrices }
    }

    /// Composes skinning matrices $M_i = W_i \, B_i^{-1}$ from live pose
    /// transforms `world` and pre-inverted bind-pose matrices `inv_bind`.
    #[inline(never)]
    pub fn from_world_and_inv_bind(world: &[Mat4], inv_bind: &[Mat4]) -> Self {
        let mut palette = Self {
            matrices: Vec::with_capacity(world.len().min(inv_bind.len()).min(MAX_BONES)),
        };
        palette.update_from_world_and_inv_bind(world, inv_bind);
        palette
    }

    /// Recomputes skinning matrices $M_i = W_i \, B_i^{-1}$ in place from live
    /// pose transforms `world` and pre-inverted bind-pose matrices `inv_bind`,
    /// reusing the existing matrix allocation.
    #[inline(never)]
    pub fn update_from_world_and_inv_bind(&mut self, world: &[Mat4], inv_bind: &[Mat4]) {
        let count = world.len().min(inv_bind.len()).min(MAX_BONES);
        self.matrices.clear();
        self.matrices.reserve(count);
        for i in 0..count {
            let skin = world[i] * inv_bind[i];
            self.matrices.push(mat4_to_f32(&skin));
        }
    }

    /// Composes skinning matrices $M_i = W_i \, B_i^{-1}$ directly from live
    /// pose transforms `world` and rest-pose `bind` transforms.
    #[inline(never)]
    pub fn from_world_and_bind(world: &[Mat4], bind: &[Mat4]) -> Self {
        let count = world.len().min(bind.len()).min(MAX_BONES);
        let mut matrices = Vec::with_capacity(count);
        for i in 0..count {
            let inv_b = invert_affine_mat4(&bind[i]);
            let skin = world[i] * inv_b;
            matrices.push(mat4_to_f32(&skin));
        }
        Self { matrices }
    }

    /// Number of bones in this palette.
    pub fn len(&self) -> usize {
        self.matrices.len()
    }

    /// `true` when this palette holds zero matrices.
    pub fn is_empty(&self) -> bool {
        self.matrices.is_empty()
    }

    /// Encodes this palette into `out` as [`crate::Command::SetBonePalette`]
    /// (opcode `42`). Does nothing if the palette is empty.
    pub fn encode(&self, out: &mut CommandBuffer) {
        if !self.matrices.is_empty() {
            let count = self.matrices.len().min(MAX_BONES);
            out.push_bone_palette(&self.matrices[..count]);
        }
    }
}

/// Converts a `simbiguity_math::Mat4` (`f64`, column-major) to GPU `[f32; 16]`.
#[inline]
pub fn mat4_to_f32(m: &Mat4) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for (o, &v) in out.iter_mut().zip(&m.m) {
        *o = v as f32;
    }
    out
}

/// Inverts an affine `4×4` matrix `[A t; 0 1]` (rotation, uniform/non-uniform
/// scale, shear, and translation). Returns [`Mat4::IDENTITY`] if `A` is singular.
#[inline(never)]
pub fn invert_affine_mat4(m: &Mat4) -> Mat4 {
    let a00 = m.m[0];
    let a10 = m.m[1];
    let a20 = m.m[2];
    let a01 = m.m[4];
    let a11 = m.m[5];
    let a21 = m.m[6];
    let a02 = m.m[8];
    let a12 = m.m[9];
    let a22 = m.m[10];
    let tx = m.m[12];
    let ty = m.m[13];
    let tz = m.m[14];

    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;
    let det = a00 * c00 + a01 * c01 + a02 * c02;
    if !det.is_finite() || det.abs() < 1e-12 {
        return Mat4::IDENTITY;
    }
    let inv_det = 1.0 / det;

    // Cofactor transpose (adjugate) divided by determinant.
    let i00 = c00 * inv_det;
    let i01 = -(a01 * a22 - a02 * a21) * inv_det;
    let i02 = (a01 * a12 - a02 * a11) * inv_det;

    let i10 = c01 * inv_det;
    let i11 = (a00 * a22 - a02 * a20) * inv_det;
    let i12 = -(a00 * a12 - a02 * a10) * inv_det;

    let i20 = c02 * inv_det;
    let i21 = -(a00 * a21 - a01 * a20) * inv_det;
    let i22 = (a00 * a11 - a01 * a10) * inv_det;

    let itx = -(i00 * tx + i01 * ty + i02 * tz);
    let ity = -(i10 * tx + i11 * ty + i12 * tz);
    let itz = -(i20 * tx + i21 * ty + i22 * tz);

    Mat4 {
        m: [
            i00, i10, i20, 0.0, // col 0
            i01, i11, i21, 0.0, // col 1
            i02, i12, i22, 0.0, // col 2
            itx, ity, itz, 1.0, // col 3
        ],
    }
}

/// Evaluates linear blend skinning on one vertex (`pos`, `normal`) using
/// `joints`, `weights`, and `palette`. Exact CPU twin of `mesh_skinned.vert`.
pub fn skin_vertex_cpu(
    pos: [f32; 3],
    normal: [f32; 3],
    joints: [u16; MAX_INFLUENCES],
    weights: [f32; MAX_INFLUENCES],
    palette: &BonePalette,
) -> ([f32; 3], [f32; 3]) {
    if palette.matrices.is_empty() {
        return (pos, normal);
    }
    let w = normalise_weights(weights);
    let last = palette.matrices.len() - 1;
    let mut s = [0.0f64; 16];
    for k in 0..MAX_INFLUENCES {
        let wk = f64::from(w[k]);
        if wk == 0.0 {
            continue;
        }
        let m = &palette.matrices[(joints[k] as usize).min(last)];
        for (dst, &src) in s.iter_mut().zip(m) {
            *dst += wk * f64::from(src);
        }
    }

    let px = f64::from(pos[0]);
    let py = f64::from(pos[1]);
    let pz = f64::from(pos[2]);
    let out_pos = [
        (s[0] * px + s[4] * py + s[8] * pz + s[12]) as f32,
        (s[1] * px + s[5] * py + s[9] * pz + s[13]) as f32,
        (s[2] * px + s[6] * py + s[10] * pz + s[14]) as f32,
    ];

    // Normal transforms by inverse-transpose of the upper 3x3 of S.
    let inv = invert_affine_mat4(&Mat4 { m: s });
    let nx = f64::from(normal[0]);
    let ny = f64::from(normal[1]);
    let nz = f64::from(normal[2]);
    // Transpose of inv upper 3x3 multiplies n: row r of inv^T is col r of inv.
    let rx = inv.m[0] * nx + inv.m[1] * ny + inv.m[2] * nz;
    let ry = inv.m[4] * nx + inv.m[5] * ny + inv.m[6] * nz;
    let rz = inv.m[8] * nx + inv.m[9] * ny + inv.m[10] * nz;
    let len = sqrt(rx * rx + ry * ry + rz * rz);
    let out_norm = if len > 1e-12 {
        [(rx / len) as f32, (ry / len) as f32, (rz / len) as f32]
    } else {
        normal
    };

    (out_pos, out_norm)
}

/// Evaluates linear blend skinning across every vertex of `mesh` using its
/// packed `skin` buffer (`SKIN_STRIDE` floats per vertex) and `palette`.
pub fn skin_mesh_cpu(mesh: &Mesh, skin: &[f32], palette: &BonePalette) -> Mesh {
    let v_count = mesh.vertex_count();
    if skin.len() != v_count * SKIN_STRIDE || palette.matrices.is_empty() {
        return mesh.clone();
    }
    let mut out = mesh.clone();
    for i in 0..v_count {
        let vo = i * VERTEX_STRIDE;
        let so = i * SKIN_STRIDE;
        let pos = [
            mesh.vertices[vo],
            mesh.vertices[vo + 1],
            mesh.vertices[vo + 2],
        ];
        let norm = [
            mesh.vertices[vo + 3],
            mesh.vertices[vo + 4],
            mesh.vertices[vo + 5],
        ];
        let joints = [
            skin[so].max(0.0) as u16,
            skin[so + 1].max(0.0) as u16,
            skin[so + 2].max(0.0) as u16,
            skin[so + 3].max(0.0) as u16,
        ];
        let weights = [skin[so + 4], skin[so + 5], skin[so + 6], skin[so + 7]];
        let (sp, sn) = skin_vertex_cpu(pos, norm, joints, weights, palette);
        out.vertices[vo] = sp[0];
        out.vertices[vo + 1] = sp[1];
        out.vertices[vo + 2] = sp[2];
        out.vertices[vo + 3] = sn[0];
        out.vertices[vo + 4] = sn[1];
        out.vertices[vo + 5] = sn[2];
    }
    out
}

/// Maximum Euclidean vertex position displacement between two meshes with
/// matching vertex counts (returns `f32::INFINITY` if counts differ).
pub fn max_vertex_displacement(a: &Mesh, b: &Mesh) -> f32 {
    if a.vertex_count() != b.vertex_count() {
        return f32::INFINITY;
    }
    let mut max_d = 0.0f64;
    for i in 0..a.vertex_count() {
        let d = (a.position(i) - b.position(i)).length();
        if d > max_d {
            max_d = d;
        }
    }
    max_d as f32
}

/// Computes the Euclidean midpoint and orientation transform for a `+Y`-aligned
/// rigid bone segment spanning from `top` (`+Y`) to `bottom` (`-Y`).
pub fn bone_segment_transform(top: Vec3, bottom: Vec3) -> Mat4 {
    let mid = (top + bottom) * 0.5;
    let axis = top - bottom;
    let rot = match axis.normalize() {
        Some(dir) => {
            let d = dir.y.clamp(-1.0, 1.0);
            if d > 0.999_999_999 {
                simbiguity_math::Quat::IDENTITY
            } else if d < -0.999_999_999 {
                simbiguity_math::Quat::from_axis_angle(Vec3::Z, core::f64::consts::PI)
            } else {
                let cross = Vec3::Y.cross(dir);
                simbiguity_math::Quat::new(1.0 + d, cross.x, cross.y, cross.z).normalize()
            }
        }
        None => simbiguity_math::Quat::IDENTITY,
    };
    Mat4::translation(mid) * Mat4::rotation(rot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        encode_frame, Command, CommandBuffer, FrameBuf, Material, OrbitCamera, Program, Scene,
    };
    use simbiguity_math::Quat;

    /// Required acceptance test: skinning any mesh with an identity bone palette
    /// leaves every vertex position unchanged within 1e-6 (max displacement 0).
    #[test]
    fn skinning_identity_palette_leaves_mesh_unchanged() {
        let mesh = Mesh::cuboid(Vec3::new(0.8, 1.4, 0.5));
        let n = mesh.vertex_count();
        let mut skins = Vec::with_capacity(n);
        for i in 0..n {
            let b0 = (i % 4) as u16;
            let b1 = ((i + 1) % 4) as u16;
            let b2 = ((i + 2) % 4) as u16;
            skins.push(SkinVertex::new([b0, b1, b2, 0], [0.5, 0.3, 0.2, 0.0]));
        }
        let skin_buf = pack_skin_buffer(&skins);
        let palette = BonePalette::identity(8);
        let skinned = skin_mesh_cpu(&mesh, &skin_buf, &palette);
        let disp = max_vertex_displacement(&mesh, &skinned);
        assert!(
            disp <= 1e-6,
            "identity bone palette displaced mesh by {disp:.3e} (> 1e-6)"
        );

        // Bind pose == world pose must also produce zero displacement.
        let bind = [
            Mat4::translation(Vec3::new(0.0, 0.5, 0.0)),
            Mat4::translation(Vec3::new(0.4, 1.0, -0.2))
                * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, 0.35)),
            Mat4::translation(Vec3::new(-0.3, 0.2, 0.6))
                * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, -0.5)),
            Mat4::translation(Vec3::new(0.1, -0.4, 0.1)),
        ];
        let bind_palette = BonePalette::from_world_and_bind(&bind, &bind);
        let skinned_bind = skin_mesh_cpu(&mesh, &skin_buf, &bind_palette);
        let disp_bind = max_vertex_displacement(&mesh, &skinned_bind);
        assert!(
            disp_bind <= 1e-5,
            "world==bind palette displaced mesh by {disp_bind:.3e}"
        );

        // Non-identity translation shifts every vertex by the exact translation delta.
        let shifted = [Mat4::translation(Vec3::new(2.0, -1.0, 0.5)); 4];
        let moved_palette = BonePalette::from_mat4s(&shifted);
        let moved = skin_mesh_cpu(&mesh, &skin_buf, &moved_palette);
        let moved_disp = max_vertex_displacement(&mesh, &moved);
        let expected = Vec3::new(2.0, -1.0, 0.5).length() as f32;
        assert!(
            (moved_disp - expected).abs() <= 1e-4,
            "expected displacement {expected}, got {moved_disp}"
        );
    }

    /// Required acceptance test: skin weights always normalise so the four
    /// influence weights sum to 1.0 ± 1e-6 across arbitrary, negative, and zero inputs.
    #[test]
    fn skinning_weights_normalise_to_one() {
        let cases = [
            [0.25, 0.25, 0.25, 0.25],
            [3.0, 1.0, 0.0, 0.0],
            [0.1, 0.2, 0.3, 0.4],
            [0.0, 0.0, 0.0, 0.0],
            [-2.0, 5.0, -1.0, 3.0],
            [f32::NAN, 2.0, f32::INFINITY, 1.0],
        ];
        for raw in cases {
            let w = normalise_weights(raw);
            let sum: f32 = w.iter().sum();
            assert!(
                (sum - 1.0).abs() <= 1e-6,
                "normalise_weights({raw:?}) summed to {sum} (expected 1.0 ± 1e-6)"
            );
            for &c in &w {
                assert!((0.0..=1.0 + 1e-6).contains(&c) && c.is_finite());
            }
        }

        let verts = [
            SkinVertex::rigid(3),
            SkinVertex::blend2(1, 2, 0.37),
            SkinVertex::new([0, 1, 2, 3], [2.0, 4.0, 6.0, 8.0]),
            SkinVertex::new([0, 1, 2, 3], [0.0, 0.0, 0.0, 0.0]),
        ];
        let packed = pack_skin_buffer(&verts);
        assert_eq!(packed.len(), verts.len() * SKIN_STRIDE);
        for chunk in packed.chunks_exact(SKIN_STRIDE) {
            let sum = chunk[4] + chunk[5] + chunk[6] + chunk[7];
            assert!((sum - 1.0).abs() <= 1e-6, "packed weights sum {sum} != 1.0");
        }
    }

    /// Verifies affine matrix inversion, segment frame construction, and
    /// `SetBonePalette` + `PbrSkinned` + `DepthSkinned` command encoding/decoding.
    #[test]
    fn skinning_invert_segment_and_command_stream_roundtrip() {
        let m = Mat4::translation(Vec3::new(1.5, -2.0, 3.25))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, 0.7))
            * Mat4::scale(Vec3::new(1.0, 1.2, 0.8));
        let inv = invert_affine_mat4(&m);
        let prod = m * inv;
        for col in 0..4 {
            for row in 0..4 {
                let expected = if col == row { 1.0 } else { 0.0 };
                let got = prod.m[col * 4 + row];
                assert!(
                    (got - expected).abs() < 1e-9,
                    "M * M^-1 mismatch at ({row},{col}): {got} vs {expected}"
                );
            }
        }

        let seg_up = bone_segment_transform(Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO);
        assert!((seg_up.m[13] - 1.0).abs() < 1e-9);
        let seg_down = bone_segment_transform(Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0));
        assert!((seg_down.m[5] + 1.0).abs() < 1e-9);
        let seg_tilt = bone_segment_transform(Vec3::new(1.0, 1.0, 0.0), Vec3::ZERO);
        assert!((seg_tilt.m[12] - 0.5).abs() < 1e-9);

        let translated_m = Mat4::translation(Vec3::new(1.0, 2.0, 3.0));
        let translated_f32 = mat4_to_f32(&translated_m);
        assert!((translated_f32[12] - 1.0).abs() < 1e-6);
        assert!((translated_f32[13] - 2.0).abs() < 1e-6);
        assert!((translated_f32[14] - 3.0).abs() < 1e-6);

        let inv_bind = [
            invert_affine_mat4(&Mat4::IDENTITY),
            invert_affine_mat4(&Mat4::IDENTITY),
        ];
        let from_inv =
            BonePalette::from_world_and_inv_bind(&[Mat4::IDENTITY, translated_m], &inv_bind);
        let (vp, vn) = skin_vertex_cpu(
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [1, 0, 0, 0],
            [1.0, 0.0, 0.0, 0.0],
            &from_inv,
        );
        assert!(
            (vp[0] - 1.0).abs() < 1e-5 && (vp[1] - 3.0).abs() < 1e-5 && (vp[2] - 3.0).abs() < 1e-5
        );
        assert!((vn[1] - 1.0).abs() < 1e-5);

        let mut direct_cb = CommandBuffer::new();
        direct_cb.push_bone_palette(&[IDENTITY_MAT4_F32, translated_f32]);
        let direct_decoded =
            CommandBuffer::decode(direct_cb.words()).expect("decode push_bone_palette");
        assert_eq!(direct_decoded.len(), 1);

        let palette = BonePalette::from_mat4s(&[Mat4::IDENTITY, translated_m]);
        let mut cb = CommandBuffer::new();
        palette.encode(&mut cb);
        let decoded = CommandBuffer::decode(cb.words()).expect("decode bone palette");
        assert_eq!(decoded.len(), 1);
        match &decoded[0] {
            Command::SetBonePalette(mats) => {
                assert_eq!(mats.len(), 2);
                assert!((mats[1][12] - 1.0).abs() < 1e-6);
                assert!((mats[1][13] - 2.0).abs() < 1e-6);
                assert!((mats[1][14] - 3.0).abs() < 1e-6);
            }
            other => panic!("expected SetBonePalette, got {other:?}"),
        }

        // Full scene render with a shadow-casting sun emits DepthSkinned, PbrSkinned, and SetBonePalette.
        let mut scene = Scene::new();
        scene.lights.push(crate::LightSource::Sun {
            direction: Vec3::new(0.5, 1.0, 0.4).normalize().unwrap_or(Vec3::Y),
            lux: 50_000.0,
            color: [1.0, 0.98, 0.94],
        });
        scene.shadows.push(crate::Shadow {
            light: 0,
            size: 0.03,
        });
        let mesh = Mesh::cuboid(Vec3::new(0.5, 0.5, 0.5));
        let skin = pack_skin_buffer(&vec![SkinVertex::rigid(0); mesh.vertex_count()]);
        let mid = scene.add_skinned_mesh(mesh.clone(), skin.clone());
        let updated_skin = pack_skin_buffer(&vec![SkinVertex::rigid(1); mesh.vertex_count()]);
        scene.set_mesh_skin_weights(mid, updated_skin.clone());
        assert_eq!(scene.mesh_skin_weights(mid), updated_skin.as_slice());
        let pid = scene.add_bone_palette(BonePalette::identity(2));
        scene.set_bone_palette(pid, from_inv);
        assert_eq!(scene.bone_palettes[pid.0].len(), 2);
        scene.add_skinned_node(
            mid,
            Mat4::IDENTITY,
            Material::pbr([0.6, 0.3, 0.2], 0.5, 0.0),
            pid,
        );

        let cam = OrbitCamera {
            target: Vec3::ZERO,
            distance: 3.0,
            yaw: 0.4,
            pitch: 0.3,
            ..OrbitCamera::default()
        };
        let mut fb = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&scene, &cam, 320, 200, &mut fb, &mut out);
        let cmds = CommandBuffer::decode(out.words()).expect("decode skinned scene frame");
        assert!(cmds
            .iter()
            .any(|c| matches!(c, Command::SetProgram(Program::PbrSkinned))));
        assert!(cmds
            .iter()
            .any(|c| matches!(c, Command::SetProgram(Program::DepthSkinned))));
        assert!(cmds.iter().any(|c| matches!(c, Command::SetBonePalette(_))));
    }

    /// Verifies `BonePalette::update_from_world_and_inv_bind` matches `from_world_and_inv_bind`
    /// bit-for-bit, reuses its `matrices` buffer, and handles empty or mismatched slices.
    #[test]
    fn bone_palette_update_in_place_reuses_capacity_and_matches_constructor() {
        let bind = [
            Mat4::translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::translation(Vec3::new(1.0, 2.0, -0.5)),
        ];
        let inv_bind: Vec<Mat4> = bind.iter().map(invert_affine_mat4).collect();
        let world_a = [
            Mat4::translation(Vec3::new(2.0, 1.5, 0.0)),
            Mat4::translation(Vec3::new(3.0, 2.5, 0.5)),
        ];
        let mut pal = BonePalette::from_world_and_inv_bind(&world_a, &inv_bind);
        let ptr = pal.matrices.as_ptr();

        let world_b = [
            Mat4::translation(Vec3::new(-1.0, 0.25, 0.5)),
            Mat4::IDENTITY,
        ];
        pal.update_from_world_and_inv_bind(&world_b, &inv_bind);
        assert_eq!(pal.matrices.as_ptr(), ptr);
        let fresh = BonePalette::from_world_and_inv_bind(&world_b, &inv_bind);
        assert_eq!(pal.matrices, fresh.matrices);

        // Mismatched lengths take min; empty clears without reallocating.
        pal.update_from_world_and_inv_bind(&world_b[..1], &inv_bind);
        assert_eq!(pal.matrices.len(), 1);
        pal.update_from_world_and_inv_bind(&[], &inv_bind);
        assert!(pal.matrices.is_empty());
        assert_eq!(pal.matrices.as_ptr(), ptr);
    }
}
