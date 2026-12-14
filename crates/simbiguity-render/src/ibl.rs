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

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::brdf::PI;
use crate::commands::{Blend, Command, CommandBuffer, TargetFormat, Uniform};
use crate::frame::mat;
use crate::pathtrace::basis;
use crate::probes::{oct_decode, oct_encode};
use crate::shadow::{cube_face_view_projection, CUBE_FACES};

/// Number of GGX roughness mip levels packed into a [`SkyIbl`] atlas
/// (`roughness = 0.0, 0.25, 0.5, 0.75, 1.0`).
pub const IBL_MIP_COUNT: u32 = 5;

/// Inner octahedral resolution per mip tile (`32 × 32` texels plus a 1-texel
/// wrapped border = `34 × 34` per tile).
pub const IBL_TILE_INNER: u32 = 32;

/// Full octahedral tile width including the 1-texel border (`18`).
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
    pub fn from_radiance(face_size: u32, eval: impl Fn(Vec3) -> [f64; 3]) -> Sh9 {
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
/// GGX-prefiltered octahedral roughness mip strip for split-sum specular.
#[derive(Debug, Clone, PartialEq)]
pub struct SkyIbl {
    /// 2nd-order spherical harmonics for diffuse sky irradiance.
    pub sh: Sh9,
    /// Number of prefiltered roughness levels in [`Self::texels`].
    pub mip_count: u32,
    /// Inner octahedral texels per tile (without border).
    pub tile_inner: u32,
    /// Total tile width including the 1-texel wrapped border.
    pub tile_size: u32,
    /// Atlas width in texels (`mip_count * tile_size`).
    pub atlas_width: u32,
    /// Atlas height in texels (`tile_size`).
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
    /// Builds a [`SkyIbl`] from any directional sky radiance callback
    /// `eval(unit_dir) -> linear_rgb_nits` (`y` up).
    pub fn from_radiance(face_size: u32, eval: impl Fn(Vec3) -> [f64; 3], version: u64) -> SkyIbl {
        let sh = Sh9::from_radiance(face_size, &eval);
        let texels = prefilter_ggx_octahedral(&eval, IBL_MIP_COUNT, IBL_TILE_INNER);
        SkyIbl {
            sh,
            mip_count: IBL_MIP_COUNT,
            tile_inner: IBL_TILE_INNER,
            tile_size: IBL_TILE_SIZE,
            atlas_width: IBL_MIP_COUNT * IBL_TILE_SIZE,
            atlas_height: IBL_TILE_SIZE,
            texels,
            outdoor: true,
            version,
        }
    }

    /// Builds a [`SkyIbl`] from 6 pre-captured cube-map faces (`face_size²`
    /// linear RGB radiance pixels per face in [`CUBE_FACES`] order).
    pub fn from_cube_faces(face_size: u32, faces: &[Vec<[f64; 3]>; 6], version: u64) -> SkyIbl {
        let sh = Sh9::from_cube_faces(face_size, faces);
        let eval = |d: Vec3| sample_cube_faces(face_size, faces, d);
        let texels = prefilter_ggx_octahedral(&eval, IBL_MIP_COUNT, IBL_TILE_INNER);
        SkyIbl {
            sh,
            mip_count: IBL_MIP_COUNT,
            tile_inner: IBL_TILE_INNER,
            tile_size: IBL_TILE_SIZE,
            atlas_width: IBL_MIP_COUNT * IBL_TILE_SIZE,
            atlas_height: IBL_TILE_SIZE,
            texels,
            outdoor: true,
            version,
        }
    }

    /// Builds a uniform constant-radiance sky IBL (useful for furnace tests).
    pub fn uniform(radiance: [f64; 3]) -> SkyIbl {
        SkyIbl::from_radiance(16, |_| radiance, 1)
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
    /// trilinear octahedral lookup).
    pub fn sample_prefiltered(&self, dir: Vec3, roughness: f64) -> [f64; 3] {
        let Some(d) = dir.normalize() else {
            return [0.0; 3];
        };
        let m_max = (self.mip_count.saturating_sub(1)) as f64;
        let lod = roughness.clamp(0.0, 1.0) * m_max;
        let m0 = (lod as u32).min(self.mip_count.saturating_sub(1));
        let m1 = (m0 + 1).min(self.mip_count.saturating_sub(1));
        let frac = lod - f64::from(m0);
        let c0 = self.sample_mip(m0, d);
        let c1 = self.sample_mip(m1, d);
        core::array::from_fn(|k| c0[k] * (1.0 - frac) + c1[k] * frac)
    }

    fn sample_mip(&self, mip: u32, dir: Vec3) -> [f64; 3] {
        let oct = oct_encode(dir);
        let inner = f64::from(self.tile_inner);
        let u = (oct[0] * 0.5 + 0.5) * inner;
        let v = (oct[1] * 0.5 + 0.5) * inner;
        let fx = simbiguity_math::clamp_f64(1.0 + u - 0.5, 0.0, f64::from(self.tile_size - 1));
        let fy = simbiguity_math::clamp_f64(1.0 + v - 0.5, 0.0, f64::from(self.tile_size - 1));
        let x0 = (fx as u32).min(self.tile_size - 1);
        let y0 = (fy as u32).min(self.tile_size - 1);
        let x1 = (x0 + 1).min(self.tile_size - 1);
        let y1 = (y0 + 1).min(self.tile_size - 1);
        let tx = fx - f64::from(x0);
        let ty = fy - f64::from(y0);
        let base_x = mip * self.tile_size;
        let fetch = |x: u32, y: u32| -> [f64; 3] {
            let idx = ((y * self.atlas_width + base_x + x) * 4) as usize;
            [
                f64::from(self.texels[idx]),
                f64::from(self.texels[idx + 1]),
                f64::from(self.texels[idx + 2]),
            ]
        };
        let a = fetch(x0, y0);
        let b = fetch(x1, y0);
        let c = fetch(x0, y1);
        let d = fetch(x1, y1);
        core::array::from_fn(|k| {
            let top = a[k] * (1.0 - tx) + b[k] * tx;
            let bot = c[k] * (1.0 - tx) + d[k] * tx;
            top * (1.0 - ty) + bot * ty
        })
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
    out.push(&Command::CreateTarget {
        id: target_id,
        width: res,
        height: res,
        format: TargetFormat::ShadowCube,
    });
    out.push(&Command::SetDepth {
        test: true,
        write: true,
    });
    out.push(&Command::SetBlend(Blend::Off));
    for face in 0..6 {
        out.push(&Command::BindCubeFace {
            target: target_id,
            face: face as u32,
        });
        out.push(&Command::Viewport(res, res));
        out.push(&Command::Clear([0.0, 0.0, 0.0, 1.0]));
        let vp = cube_face_view_projection(center, face, far);
        out.push(&Command::SetUniformMat4(Uniform::ViewProj, mat(&vp)));
        draw_face(face, out);
    }
    out.push(&Command::BindTarget(None));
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

/// Radical-inverse base-2 Van der Corput sequence for deterministic Hammersley
/// GGX prefiltering samples.
fn van_der_corput(mut bits: u32) -> f64 {
    bits = bits.rotate_right(16);
    bits = ((bits & 0x5555_5555) << 1) | ((bits & 0xAAAA_AAAA) >> 1);
    bits = ((bits & 0x3333_3333) << 2) | ((bits & 0xCCCC_CCCC) >> 2);
    bits = ((bits & 0x0F0F_0F0F) << 4) | ((bits & 0xF0F0_F0F0) >> 4);
    bits = ((bits & 0x00FF_00FF) << 8) | ((bits & 0xFF00_FF00) >> 8);
    f64::from(bits) * (1.0 / 4_294_967_296.0)
}

/// Prefilters `eval(dir)` into `mip_count` GGX roughness octahedral tiles
/// (each `inner × inner` inside a 1-texel wrapped border).
pub(crate) fn prefilter_ggx_octahedral(
    eval: &impl Fn(Vec3) -> [f64; 3],
    mip_count: u32,
    inner: u32,
) -> Vec<f32> {
    let tile = inner + 2;
    let width = (mip_count * tile) as usize;
    let height = tile as usize;
    let mut out = vec![0.0f32; width * height * 4];

    for mip in 0..mip_count {
        let roughness = if mip_count <= 1 {
            0.0
        } else {
            f64::from(mip) / f64::from(mip_count - 1)
        };
        let a = (roughness * roughness).max(1e-4);
        let a2 = a * a;
        let samples: u32 = if mip == 0 { 1 } else { 16 };
        let base_x = (mip * tile) as usize;

        for iy in 0..inner {
            for ix in 0..inner {
                let u = ((f64::from(ix) + 0.5) / f64::from(inner)) * 2.0 - 1.0;
                let v = ((f64::from(iy) + 0.5) / f64::from(inner)) * 2.0 - 1.0;
                let r = oct_decode([u, v]);
                let color = if mip == 0 {
                    eval(r)
                } else {
                    let (t, b) = basis(r);
                    let mut sum = [0.0f64; 3];
                    let mut w_sum = 0.0;
                    for s in 0..samples {
                        let u1 = (f64::from(s) + 0.5) / f64::from(samples);
                        let u2 = van_der_corput(s);
                        let cos_h =
                            float::sqrt(((1.0 - u1) / (1.0 + (a2 - 1.0) * u1)).clamp(0.0, 1.0));
                        let sin_h = float::sqrt((1.0 - cos_h * cos_h).max(0.0));
                        let (sp, cp) = float::sin_cos(2.0 * PI * u2);
                        let h = t * (sin_h * cp) + b * (sin_h * sp) + r * cos_h;
                        let l = h * (2.0 * r.dot(h)) - r;
                        let nl = r.dot(l);
                        if nl > 0.0 {
                            let rad = eval(l);
                            sum[0] += rad[0] * nl;
                            sum[1] += rad[1] * nl;
                            sum[2] += rad[2] * nl;
                            w_sum += nl;
                        }
                    }
                    if w_sum > 1e-12 {
                        [sum[0] / w_sum, sum[1] / w_sum, sum[2] / w_sum]
                    } else {
                        eval(r)
                    }
                };
                let dst = ((iy as usize + 1) * width + base_x + ix as usize + 1) * 4;
                out[dst] = color[0] as f32;
                out[dst + 1] = color[1] as f32;
                out[dst + 2] = color[2] as f32;
                out[dst + 3] = 1.0;
            }
        }

        // Octahedral 1-texel border wrap so GPU bilinear filtering is seamless.
        let n = inner as usize;
        let copy = |buf: &mut [f32], sx: usize, sy: usize, dx: usize, dy: usize| {
            let s = (sy * width + base_x + sx) * 4;
            let d = (dy * width + base_x + dx) * 4;
            let px = [buf[s], buf[s + 1], buf[s + 2], buf[s + 3]];
            buf[d..d + 4].copy_from_slice(&px);
        };
        for i in 0..n {
            let mir = n - 1 - i;
            copy(&mut out, 1 + mir, 1, 1 + i, 0);
            copy(&mut out, 1 + mir, n, 1 + i, n + 1);
            copy(&mut out, 1, 1 + mir, 0, 1 + i);
            copy(&mut out, n, 1 + mir, n + 1, 1 + i);
        }
        copy(&mut out, n, n, 0, 0);
        copy(&mut out, 1, n, n + 1, 0);
        copy(&mut out, n, 1, 0, n + 1);
        copy(&mut out, 1, 1, n + 1, n + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
