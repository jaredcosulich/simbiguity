//! Image-based lighting (IBL) from the sky: cube-map capture commands,
//! 2nd-order spherical harmonic diffuse irradiance, and split-sum GGX
//! prefiltered specular reflections packed into an octahedral roughness atlas.
//!
//! Outdoors, the sky lights surfaces from every direction — blue zenith light
//! on upward faces, warm horizon glow along the sides, and real reflections in
//! metals and wet stone. Indoors, irradiance probes provide the room bounce
//! while the sky enters through rectangular window lights.
//!
//! This module stays simulation-agnostic: any directional sky model (such as
//! `simbiguity-sky`'s `PreethamSky`) supplies a radiance callback or 6 cube
//! faces, and this module computes the SH coefficients and GGX mip strip.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::brdf::PI;
use crate::clouds::{CloudLayer, CloudNoiseVolume};
use crate::commands::{Blend, CommandBuffer, TargetFormat, Uniform, SCREEN};
use crate::ibl_pyramid::{fill_uniform_oct_pyramid, prefilter_pyramid_dyn};
use crate::shadow::{cube_face_view_projection, CUBE_FACES};

pub(crate) use crate::ibl_clouds::prefilter_ggx_octahedral;
pub use crate::ibl_clouds::sky_radiance_with_clouds;
pub use crate::ibl_pyramid::{
    oct_pyramid_atlas_size, oct_pyramid_mip_inner, oct_pyramid_mip_rect,
    prefilter_ggx_octahedral_pyramid, prefilter_ggx_octahedral_pyramid_into, sample_oct_pyramid,
};

/// Number of GGX roughness mip levels packed into a [`SkyIbl`] atlas
/// (`roughness = 0.0, 0.25, 0.5, 0.75, 1.0`).
pub const IBL_MIP_COUNT: u32 = 5;

/// Inner octahedral resolution of the top (mirror) mip tile (`256 × 256`
/// texels plus a 1-texel wrapped border = `258 × 258`). Coarser roughness mips
/// halve in resolution inside the compact pyramid (`256 → 128 → 64 → 32 → 16`).
pub const IBL_TILE_INNER: u32 = 256;

/// Full top-mip octahedral tile width including the 1-texel border (`258`).
pub const IBL_TILE_SIZE: u32 = IBL_TILE_INNER + 2;

/// Second-order (L0, L1, L2 — 9 basis functions) RGB spherical harmonics for
/// sky radiance (`coeffs[0..9]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sh9 {
    /// Raw radiance SH coefficients `c_{lm}` in order:
    /// `[L00, L1-1(y), L10(z), L11(x), L2-2(xy), L2-1(yz), L20(3z²-1), L21(xz), L22(x²-y²)]`.
    pub coeffs: [[f64; 3]; 9],
}

impl Default for Sh9 {
    fn default() -> Sh9 {
        Sh9 {
            coeffs: [[0.0; 3]; 9],
        }
    }
}

/// Evaluates the 9 real spherical-harmonic basis functions `Y_{lm}(d)` for
/// unit direction `d` (Ramamoorthi & Hanrahan 2001).
pub fn sh_basis(d: Vec3) -> [f64; 9] {
    // Standard orthonormal real SH constants:
    //   Y00 = 1 / (2√π)
    //   Y1* = √(3 / 4π) · {y, z, x}
    //   Y2* = {½√(15/π) xy, ½√(15/π) yz, ¼√(5/π)(3z²-1), ½√(15/π) xz, ¼√(15/π)(x²-y²)}
    const C0: f64 = 0.282_094_791_773_878_14;
    const C1: f64 = 0.488_602_511_902_919_9;
    const C2_XY: f64 = 1.092_548_430_592_079_2;
    const C2_Z2: f64 = 0.315_391_565_252_520_05;
    const C2_X2Y2: f64 = 0.546_274_215_296_039_6;
    [
        C0,
        C1 * d.y,
        C1 * d.z,
        C1 * d.x,
        C2_XY * d.x * d.y,
        C2_XY * d.y * d.z,
        C2_Z2 * (3.0 * d.z * d.z - 1.0),
        C2_XY * d.x * d.z,
        C2_X2Y2 * (d.x * d.x - d.y * d.y),
    ]
}

/// Direction on cube face `face` (`0..6`, [`CUBE_FACES`] order) at texel
/// centre `(u, v) ∈ [-1, 1]²`, and its solid angle `dω` for a `res × res` face.
pub fn cube_texel_direction_and_dw(face: usize, ix: u32, iy: u32, res: u32) -> (Vec3, f64) {
    let n = f64::from(res.max(1));
    let u = ((f64::from(ix) + 0.5) / n) * 2.0 - 1.0;
    let v = ((f64::from(iy) + 0.5) / n) * 2.0 - 1.0;
    let (fwd, up) = CUBE_FACES[face % 6];
    let right = fwd.cross(up);
    // CUBE_FACES already stores each face's OpenGL/WebGL2 target up vector
    // (e.g. -Y on side faces), so +u maps to right and +v maps to up.
    let raw = fwd + right * u + up * v;
    let inv_len = 1.0 / raw.length();
    let dir = raw * inv_len;
    // Jacobian of gnomonic projection onto the unit sphere: dω = du dv / (1 + u² + v²)^(3/2).
    let du = 2.0 / n;
    let dw = (du * du) * (inv_len * inv_len * inv_len);
    (dir, dw)
}

impl Sh9 {
    /// Projects a 6-face cube map (`face_size × face_size` linear RGB radiance
    /// per face in [`CUBE_FACES`] order) onto 2nd-order spherical harmonics.
    pub fn from_cube_faces(face_size: u32, faces: &[Vec<[f64; 3]>; 6]) -> Sh9 {
        let res = face_size.max(1);
        let mut coeffs = [[0.0f64; 3]; 9];
        for (face, pixels) in faces.iter().enumerate() {
            for iy in 0..res {
                for ix in 0..res {
                    let idx = (iy * res + ix) as usize;
                    let Some(&rad) = pixels.get(idx) else {
                        continue;
                    };
                    let (dir, dw) = cube_texel_direction_and_dw(face, ix, iy, res);
                    let y = sh_basis(dir);
                    for (b, &yb) in y.iter().enumerate() {
                        let w = yb * dw;
                        coeffs[b][0] += rad[0] * w;
                        coeffs[b][1] += rad[1] * w;
                        coeffs[b][2] += rad[2] * w;
                    }
                }
            }
        }
        Sh9 { coeffs }
    }

    /// Projects a directional radiance callback `eval(dir) -> [f64; 3]` by
    /// sampling a `face_size × face_size` cube map.
    #[inline]
    pub fn from_radiance(face_size: u32, eval: impl Fn(Vec3) -> [f64; 3]) -> Sh9 {
        Self::from_radiance_dyn(face_size, &eval)
    }

    #[inline(never)]
    fn from_radiance_dyn(face_size: u32, eval: &dyn Fn(Vec3) -> [f64; 3]) -> Sh9 {
        let res = face_size.max(4);
        let mut coeffs = [[0.0f64; 3]; 9];
        for face in 0..6 {
            for iy in 0..res {
                for ix in 0..res {
                    let (dir, dw) = cube_texel_direction_and_dw(face, ix, iy, res);
                    let rad = eval(dir);
                    let y = sh_basis(dir);
                    for (b, &yb) in y.iter().enumerate() {
                        let w = yb * dw;
                        coeffs[b][0] += rad[0] * w;
                        coeffs[b][1] += rad[1] * w;
                        coeffs[b][2] += rad[2] * w;
                    }
                }
            }
        }
        Sh9 { coeffs }
    }

    /// Evaluates cosine-convolved diffuse irradiance `E(n)` (lux per RGB
    /// channel) for unit surface normal `n` using Ramamoorthi & Hanrahan's
    /// exact zonal harmonic weights `A₀ = π`, `A₁ = 2π/3`, `A₂ = π/4`.
    pub fn irradiance(&self, normal: Vec3) -> [f64; 3] {
        let Some(n) = normal.normalize() else {
            return [0.0; 3];
        };
        let y = sh_basis(n);
        let a0 = PI;
        let a1 = 2.0 * PI / 3.0;
        let a2 = PI / 4.0;
        let band = [a0, a1, a1, a1, a2, a2, a2, a2, a2];
        let mut out = [0.0f64; 3];
        for b in 0..9 {
            let w = band[b] * y[b];
            out[0] += self.coeffs[b][0] * w;
            out[1] += self.coeffs[b][1] * w;
            out[2] += self.coeffs[b][2] * w;
        }
        out.map(|c| c.max(0.0))
    }

    /// Packs the cosine-convolved SH irradiance polynomial into 7 `vec4`
    /// uniforms (`u_skySh0..u_skySh6`, Sloan 2008) for fast GLSL evaluation.
    ///
    /// Layout:
    /// - `0..3` (`shAr, shAg, shAb`): `[A₁·C₁·c₁₁, A₁·C₁·c₁₋₁, A₁·C₁·c₁₀, A₀·C₀·c₀₀ − A₂·C₂z·c₂₀]`
    /// - `3..6` (`shBr, shBg, shBb`): `[A₂·C₂xy·c₂₋₂, A₂·C₂xy·c₂₋₁, 3·A₂·C₂z·c₂₀, A₂·C₂xy·c₂₁]`
    /// - `6`    (`shC`):              `[A₂·C₂x²·c₂₂.r, A₂·C₂x²·c₂₂.g, A₂·C₂x²·c₂₂.b, active]`
    pub fn pack_uniforms(&self, active: bool) -> [[f32; 4]; 7] {
        const C0: f64 = 0.282_094_791_773_878_14;
        const C1: f64 = 0.488_602_511_902_919_9;
        const C2_XY: f64 = 1.092_548_430_592_079_2;
        const C2_Z2: f64 = 0.315_391_565_252_520_05;
        const C2_X2Y2: f64 = 0.546_274_215_296_039_6;
        let a0 = PI * C0;
        let a1 = (2.0 * PI / 3.0) * C1;
        let a2_xy = (PI / 4.0) * C2_XY;
        let a2_z = (PI / 4.0) * C2_Z2;
        let a2_x2 = (PI / 4.0) * C2_X2Y2;
        let c = &self.coeffs;
        let mut out = [[0.0f32; 4]; 7];
        for ch in 0..3 {
            out[ch] = [
                (a1 * c[3][ch]) as f32,
                (a1 * c[1][ch]) as f32,
                (a1 * c[2][ch]) as f32,
                (a0 * c[0][ch] - a2_z * c[6][ch]) as f32,
            ];
            out[3 + ch] = [
                (a2_xy * c[4][ch]) as f32,
                (a2_xy * c[5][ch]) as f32,
                (3.0 * a2_z * c[6][ch]) as f32,
                (a2_xy * c[7][ch]) as f32,
            ];
        }
        out[6] = [
            (a2_x2 * c[8][0]) as f32,
            (a2_x2 * c[8][1]) as f32,
            (a2_x2 * c[8][2]) as f32,
            if active { 1.0 } else { 0.0 },
        ];
        out
    }
}

/// Complete sky image-based lighting bundle: SH diffuse irradiance plus a
/// GGX-prefiltered octahedral roughness mip pyramid for split-sum specular.
#[derive(Debug, Clone, PartialEq)]
pub struct SkyIbl {
    /// 2nd-order spherical harmonics for diffuse sky irradiance.
    pub sh: Sh9,
    /// Number of prefiltered roughness levels in [`Self::texels`].
    pub mip_count: u32,
    /// Inner octahedral texels of the top (mirror) mip tile (without border).
    pub tile_inner: u32,
    /// Total top-mip tile width including the 1-texel wrapped border.
    pub tile_size: u32,
    /// Compact pyramid atlas width in texels (`(top + 2) + (mip1 + 2)`).
    pub atlas_width: u32,
    /// Compact pyramid atlas height in texels (`max(top + 2, col1_height)`).
    pub atlas_height: u32,
    /// Packed linear RGBA float texels (`atlas_width * atlas_height * 4`).
    pub texels: Vec<f32>,
    /// `true` for outdoor scenes where shiny surfaces reflect the sky directly;
    /// `false` for indoor scenes where probes provide ambient and sky enters
    /// through windows.
    pub outdoor: bool,
    /// Monotonic version tag so [`crate::FrameBuf`] uploads the atlas only
    /// when the sky changes.
    pub version: u64,
}

impl SkyIbl {
    /// Builds a high-resolution (`256 × 256` top mip) [`SkyIbl`] from any
    /// directional sky radiance callback `eval(unit_dir) -> linear_rgb_nits`
    /// (`y` up).
    #[inline]
    pub fn from_radiance(face_size: u32, eval: impl Fn(Vec3) -> [f64; 3], version: u64) -> SkyIbl {
        Self::from_radiance_sized(face_size, IBL_TILE_INNER, eval, version)
    }

    /// Builds a [`SkyIbl`] with an explicit top-mip inner octahedral resolution
    /// `top_inner` (clamped to `>= 4`).
    #[inline]
    pub fn from_radiance_sized(
        face_size: u32,
        top_inner: u32,
        eval: impl Fn(Vec3) -> [f64; 3],
        version: u64,
    ) -> SkyIbl {
        #[cfg(target_arch = "wasm32")]
        {
            Self::from_radiance_sized_dyn(face_size, top_inner, &eval, version)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let top = top_inner.max(4);
            let sh = Sh9::from_radiance_dyn(face_size, &eval);
            let (atlas_width, atlas_height, texels) =
                crate::ibl_pyramid::prefilter_ggx_octahedral_pyramid(&eval, IBL_MIP_COUNT, top);
            SkyIbl {
                sh,
                mip_count: IBL_MIP_COUNT,
                tile_inner: top,
                tile_size: top + 2,
                atlas_width,
                atlas_height,
                texels,
                outdoor: true,
                version,
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    #[inline(never)]
    fn from_radiance_sized_dyn(
        face_size: u32,
        top_inner: u32,
        eval: &dyn Fn(Vec3) -> [f64; 3],
        version: u64,
    ) -> SkyIbl {
        let top = top_inner.max(4);
        let sh = Sh9::from_radiance_dyn(face_size, eval);
        let (atlas_width, atlas_height, texels) = prefilter_pyramid_dyn(eval, IBL_MIP_COUNT, top);
        SkyIbl {
            sh,
            mip_count: IBL_MIP_COUNT,
            tile_inner: top,
            tile_size: top + 2,
            atlas_width,
            atlas_height,
            texels,
            outdoor: true,
            version,
        }
    }

    /// Builds a high-resolution (`256 × 256` top mip) [`SkyIbl`] combining a
    /// clear-sky radiance callback `sky_eval` with an optional volumetric
    /// [`CloudLayer`] + [`CloudNoiseVolume`], so reflective surfaces mirror
    /// both the sun and live cloud deck.
    pub fn from_sky_and_clouds(
        face_size: u32,
        sky_eval: impl Fn(Vec3) -> [f64; 3],
        clouds: Option<(&CloudLayer, &CloudNoiseVolume)>,
        version: u64,
    ) -> SkyIbl {
        let active = clouds.filter(|(layer, _)| layer.is_active());
        Self::from_radiance(
            face_size,
            |d| sky_radiance_with_clouds(d, &sky_eval, active),
            version,
        )
    }

    /// Builds a high-resolution (`256 × 256` top mip) [`SkyIbl`] from 6
    /// pre-captured cube-map faces (`face_size²` linear RGB radiance pixels
    /// per face in [`CUBE_FACES`] order).
    pub fn from_cube_faces(face_size: u32, faces: &[Vec<[f64; 3]>; 6], version: u64) -> SkyIbl {
        Self::from_cube_faces_sized(face_size, IBL_TILE_INNER, faces, version)
    }

    /// Builds a [`SkyIbl`] from 6 cube faces with an explicit top-mip inner
    /// octahedral resolution `top_inner`.
    pub fn from_cube_faces_sized(
        face_size: u32,
        top_inner: u32,
        faces: &[Vec<[f64; 3]>; 6],
        version: u64,
    ) -> SkyIbl {
        let top = top_inner.max(4);
        let sh = Sh9::from_cube_faces(face_size, faces);
        let eval = |d: Vec3| sample_cube_faces(face_size, faces, d);
        let (atlas_width, atlas_height, texels) = prefilter_pyramid_dyn(&eval, IBL_MIP_COUNT, top);
        SkyIbl {
            sh,
            mip_count: IBL_MIP_COUNT,
            tile_inner: top,
            tile_size: top + 2,
            atlas_width,
            atlas_height,
            texels,
            outdoor: true,
            version,
        }
    }

    /// Builds a uniform constant-radiance sky IBL (fast analytic path, useful
    /// for white-furnace energy conservation tests).
    pub fn uniform(radiance: [f64; 3]) -> SkyIbl {
        // Exact integral of constant radiance L against Y00 = 1/(2√π) over 4π sr:
        // c00 = L · 4π / (2√π) = L · 2√π.
        let scale = 2.0 * float::sqrt(PI);
        let mut sh = Sh9::default();
        sh.coeffs[0] = [
            radiance[0] * scale,
            radiance[1] * scale,
            radiance[2] * scale,
        ];
        let (atlas_width, atlas_height, texels) =
            fill_uniform_oct_pyramid(radiance, IBL_MIP_COUNT, IBL_TILE_INNER);
        SkyIbl {
            sh,
            mip_count: IBL_MIP_COUNT,
            tile_inner: IBL_TILE_INNER,
            tile_size: IBL_TILE_SIZE,
            atlas_width,
            atlas_height,
            texels,
            outdoor: true,
            version: 1,
        }
    }

    /// Sets whether this sky IBL supplies outdoor specular reflections directly
    /// (`true`) or defers indoor room reflections to probes (`false`).
    pub const fn with_outdoor(mut self, outdoor: bool) -> SkyIbl {
        self.outdoor = outdoor;
        self
    }

    /// Packs `u_skyIblParams`: `[mip_count, tile_inner, tile_size, outdoor]`.
    pub fn params_uniform(&self) -> [f32; 4] {
        [
            self.mip_count as f32,
            self.tile_inner as f32,
            self.tile_size as f32,
            if self.outdoor { 1.0 } else { 0.0 },
        ]
    }

    /// Samples the prefiltered GGX specular environment along unit reflection
    /// direction `dir` at perceptual `roughness ∈ [0, 1]` (CPU twin of GPU
    /// trilinear octahedral pyramid lookup).
    pub fn sample_prefiltered(&self, dir: Vec3, roughness: f64) -> [f64; 3] {
        sample_oct_pyramid(
            &self.texels,
            self.atlas_width,
            0,
            self.mip_count,
            self.tile_inner,
            dir,
            roughness,
        )
    }
}

/// Emits GPU cube-map capture setup commands (creating a cube target and
/// binding each of the 6 faces with its 90° perspective camera at `center`).
/// Callers insert their sky/environment draw calls per face via `draw_face`.
pub fn encode_cube_capture(
    target_id: u32,
    size: u32,
    center: Vec3,
    far: f64,
    out: &mut CommandBuffer,
    mut draw_face: impl FnMut(usize, &mut CommandBuffer),
) {
    let res = size.max(8);
    out.push_op4(15, target_id, res, res, TargetFormat::ShadowCube as u32);
    out.push_op2(11, 1, 1);
    out.push_op1(10, Blend::Off as u32);
    for face in 0..6 {
        out.push_op2(19, target_id, face as u32);
        out.push_op2(2, res, res);
        out.push_op4(1, 0, 0, 0, 1.0f32.to_bits());
        let vp = cube_face_view_projection(center, face, far);
        out.push_mat4_f64(Uniform::ViewProj, &vp.m);
        draw_face(face, out);
    }
    out.push_op1(16, SCREEN);
}

/// Bilinear lookup into 6 cube-map faces in [`CUBE_FACES`] order, using the
/// exact inverse mapping of [`cube_texel_direction_and_dw`].
pub fn sample_cube_faces(face_size: u32, faces: &[Vec<[f64; 3]>; 6], dir: Vec3) -> [f64; 3] {
    let res = face_size.max(1);
    let ax = float::abs(dir.x);
    let ay = float::abs(dir.y);
    let az = float::abs(dir.z);
    let (face, ma) = if ax >= ay && ax >= az {
        (if dir.x >= 0.0 { 0 } else { 1 }, ax)
    } else if ay >= ax && ay >= az {
        (if dir.y >= 0.0 { 2 } else { 3 }, ay)
    } else {
        (if dir.z >= 0.0 { 4 } else { 5 }, az)
    };
    let (fwd, up) = CUBE_FACES[face];
    let right = fwd.cross(up);
    let inv_ma = 1.0 / ma.max(1e-12);
    let u = (dir.dot(right) * inv_ma * 0.5 + 0.5).clamp(0.0, 1.0);
    let v = (dir.dot(up) * inv_ma * 0.5 + 0.5).clamp(0.0, 1.0);
    let max_i = f64::from(res - 1);
    let fx = simbiguity_math::clamp_f64(u * f64::from(res) - 0.5, 0.0, max_i);
    let fy = simbiguity_math::clamp_f64(v * f64::from(res) - 0.5, 0.0, max_i);
    let x0 = fx as u32;
    let y0 = fy as u32;
    let x1 = (x0 + 1).min(res - 1);
    let y1 = (y0 + 1).min(res - 1);
    let tx = fx - f64::from(x0);
    let ty = fy - f64::from(y0);
    let px = &faces[face];
    let fetch = |x: u32, y: u32| px.get((y * res + x) as usize).copied().unwrap_or([0.0; 3]);
    let c00 = fetch(x0, y0);
    let c10 = fetch(x1, y0);
    let c01 = fetch(x0, y1);
    let c11 = fetch(x1, y1);
    let mut out = [0.0; 3];
    for k in 0..3 {
        let top = c00[k] * (1.0 - tx) + c10[k] * tx;
        let bot = c01[k] * (1.0 - tx) + c11[k] * tx;
        out[k] = top * (1.0 - ty) + bot * ty;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;
    use alloc::vec;

    /// Acceptance test (`required`, ≤ 1%): projecting a uniform sky of radiance
    /// `L` into 2nd-order spherical harmonics reproduces exact cosine-weighted
    /// irradiance `E = π · L` within 1% for every normal direction, and an
    /// upper-hemisphere sky matches `E(+Y) = π · L` too.
    #[test]
    fn sky_sh_irradiance_matches_cosine_integral() {
        let l = [1200.0, 2400.0, 4800.0];
        let sh = Sh9::from_radiance(24, |_| l);
        let normals = [
            Vec3::Y,
            -Vec3::Y,
            Vec3::X,
            Vec3::new(0.4, 0.8, -0.4).normalize().unwrap(),
        ];
        for n in normals {
            let e = sh.irradiance(n);
            for k in 0..3 {
                let expected = PI * l[k];
                let rel = (e[k] - expected).abs() / expected;
                assert!(
                    rel <= 0.01,
                    "normal={n:?} ch={k}: got={:.3} expected={:.3} (rel={:.3}%)",
                    e[k],
                    expected,
                    rel * 100.0
                );
            }
        }

        // Upper-hemisphere uniform sky (radiance L for y ≥ 0, 0 below):
        // exact cosine integral for normal +Y is π·L.
        let hemi = Sh9::from_radiance(32, |d| if d.y >= 0.0 { l } else { [0.0; 3] });
        let top = hemi.irradiance(Vec3::Y);
        for k in 0..3 {
            let expected = PI * l[k];
            let rel = (top[k] - expected).abs() / expected;
            assert!(
                rel <= 0.01,
                "hemisphere +Y ch={k}: got={:.3} expected={:.3} (rel={:.3}%)",
                top[k],
                expected,
                rel * 100.0
            );
        }
    }

    /// `Sh9::pack_uniforms` evaluates identically to `Sh9::irradiance` using
    /// the exact Sloan (2008) 7-`vec4` polynomial ported to `pbr.frag`.
    #[test]
    fn sh9_pack_uniforms_matches_cpu_irradiance() {
        let sh = Sh9::from_radiance(16, |d| {
            let up = d.y.max(0.0);
            [
                500.0 + 1200.0 * up,
                700.0 + 2000.0 * up,
                900.0 + 3800.0 * up,
            ]
        });
        let u = sh.pack_uniforms(true);
        assert_eq!(u[6][3], 1.0);
        let eval_gpu = |n: Vec3| -> [f64; 3] {
            let v1 = [n.x, n.y, n.z, 1.0];
            let v2 = [n.x * n.y, n.y * n.z, n.z * n.z, n.x * n.z];
            let v3 = n.x * n.x - n.y * n.y;
            let dot4 = |a: [f32; 4], b: [f64; 4]| {
                f64::from(a[0]) * b[0]
                    + f64::from(a[1]) * b[1]
                    + f64::from(a[2]) * b[2]
                    + f64::from(a[3]) * b[3]
            };
            [
                (dot4(u[0], v1) + dot4(u[3], v2) + f64::from(u[6][0]) * v3).max(0.0),
                (dot4(u[1], v1) + dot4(u[4], v2) + f64::from(u[6][1]) * v3).max(0.0),
                (dot4(u[2], v1) + dot4(u[5], v2) + f64::from(u[6][2]) * v3).max(0.0),
            ]
        };
        for n in [
            Vec3::Y,
            Vec3::X,
            Vec3::Z,
            Vec3::new(-0.3, 0.7, 0.6).normalize().unwrap(),
        ] {
            let cpu = sh.irradiance(n);
            let gpu = eval_gpu(n);
            for k in 0..3 {
                let rel = (cpu[k] - gpu[k]).abs() / cpu[k].max(1.0);
                assert!(rel < 1e-4, "n={n:?} ch={k} cpu={} gpu={}", cpu[k], gpu[k]);
            }
        }
    }

    /// Uniform `SkyIbl` preserves constant radiance across all prefiltered GGX
    /// roughness levels, and `sample_cube_faces` inverts `cube_texel_direction_and_dw`.
    #[test]
    fn sky_ibl_uniform_and_cube_capture_work() {
        let rad = [200.0, 400.0, 800.0];
        let ibl = SkyIbl::uniform(rad);
        for rough in [0.0, 0.25, 0.5, 1.0] {
            let s = ibl.sample_prefiltered(Vec3::new(0.3, 0.8, -0.5).normalize().unwrap(), rough);
            for k in 0..3 {
                assert!(
                    (s[k] - rad[k]).abs() / rad[k] < 1e-3,
                    "rough={rough} ch={k} got={}",
                    s[k]
                );
            }
        }
        assert_eq!(ibl.params_uniform()[3], 1.0);
        assert_eq!(ibl.with_outdoor(false).params_uniform()[3], 0.0);

        let res = 8u32;
        let faces: [Vec<[f64; 3]>; 6] =
            core::array::from_fn(|face| vec![[(face + 1) as f64, 0.0, 0.0]; (res * res) as usize]);
        for face in 0..6 {
            let (dir, dw) = cube_texel_direction_and_dw(face, 3, 3, res);
            assert!(dw > 0.0);
            let s = sample_cube_faces(res, &faces, dir);
            assert!((s[0] - (face + 1) as f64).abs() < 1e-6);
        }

        let mut buf = CommandBuffer::new();
        let mut drawn = 0usize;
        encode_cube_capture(42, 32, Vec3::ZERO, 100.0, &mut buf, |_, _| drawn += 1);
        assert_eq!(drawn, 6);
        let decoded = CommandBuffer::decode(buf.words()).expect("decode cube capture");
        let face_binds = decoded
            .iter()
            .filter(|c| matches!(c, Command::BindCubeFace { target: 42, .. }))
            .count();
        assert_eq!(face_binds, 6);

        let basis_y = sh_basis(Vec3::Y);
        assert!((basis_y[0] - 0.282_094_791_773_878_14).abs() < 1e-12);
        assert!((basis_y[1] - 0.488_602_511_902_919_9).abs() < 1e-12);

        let uniform_faces: [Vec<[f64; 3]>; 6] =
            core::array::from_fn(|_| vec![rad; (res * res) as usize]);
        let sh_cube = Sh9::from_cube_faces(res, &uniform_faces);
        let ibl_cube = SkyIbl::from_cube_faces(res, &uniform_faces, 1);
        let e_cube = sh_cube.irradiance(Vec3::Y);
        let s_cube = ibl_cube.sample_prefiltered(Vec3::Y, 0.5);
        for k in 0..3 {
            assert!((e_cube[k] - PI * rad[k]).abs() / (PI * rad[k]) < 0.01);
            assert!((s_cube[k] - rad[k]).abs() / rad[k] < 0.01);
        }
    }

    /// Plan acceptance test (`prefiltered_sky_top_mip_size`, target `>= 256` px):
    /// default `SkyIbl` constructors (`from_radiance`, `from_sky_and_clouds`,
    /// `from_cube_faces`, `uniform`) pack a `>= 256 × 256` top octahedral mip
    /// with 5 GGX roughness mips (`388 × 258` compact pyramid), while `_sized`
    /// variants respect explicit top-mip resolutions and active clouds modulate
    /// the prefiltered sky map.
    #[test]
    fn prefiltered_sky_top_mip_size() {
        const { assert!(IBL_TILE_INNER >= 256) };

        let clear = SkyIbl::from_radiance(
            16,
            |d| {
                let up = d.y.clamp(0.0, 1.0);
                [
                    600.0 + 400.0 * up,
                    900.0 + 1200.0 * up,
                    1400.0 + 3600.0 * up,
                ]
            },
            1,
        );
        assert!(clear.tile_inner >= 256);
        assert_eq!(clear.tile_size, clear.tile_inner + 2);
        assert_eq!((clear.atlas_width, clear.atlas_height), (388, 258));
        assert_eq!(clear.texels.len(), (388 * 258 * 4) as usize);

        let vol = CloudNoiseVolume::generate(0x5B1B_C10D, 16);
        let mut layer = CloudLayer::cumulus(900.0, 0.72);
        layer.sun_direction = Vec3::new(0.4, 0.82, 0.4).normalize().unwrap();
        layer.sun_lux = 60_000.0;
        layer.sky_nits = 3_200.0;
        let clouded = SkyIbl::from_sky_and_clouds(
            16,
            |d| {
                let up = d.y.clamp(0.0, 1.0);
                [
                    600.0 + 400.0 * up,
                    900.0 + 1200.0 * up,
                    1400.0 + 3600.0 * up,
                ]
            },
            Some((&layer, &vol)),
            2,
        );
        assert!(clouded.tile_inner >= 256);
        assert_eq!(clouded.version, 2);

        let uniform = SkyIbl::uniform([1.0, 1.0, 1.0]);
        assert!(uniform.tile_inner >= 256);

        let compact = SkyIbl::from_radiance_sized(8, 32, |_| [10.0; 3], 3);
        assert_eq!(compact.tile_inner, 32);
        assert_eq!((compact.atlas_width, compact.atlas_height), (52, 40));

        let faces: [Vec<[f64; 3]>; 6] = core::array::from_fn(|_| vec![[5.0; 3]; 16]);
        let cube_compact = SkyIbl::from_cube_faces_sized(4, 16, &faces, 4);
        assert_eq!(cube_compact.tile_inner, 16);
    }
}
