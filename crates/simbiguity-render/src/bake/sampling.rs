//! CPU mirrors of baked-lighting shader sampling and GPU atlas packing.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{clamp_f64, Vec3};

use crate::probes::{oct_encode, INNER, TILE};

use super::BakedLight;

/// Fitted hemispherical directional albedo `E_sheen(n·v, sheen_roughness)` of
/// the Charlie + Neubelt microfibre sheen BRDF (Estevez & Kulla 2017), used by
/// baked indirect shading in both Rust and `pbr.frag` so fabrics match the
/// path-traced reference across all roughnesses and view angles.
pub fn charlie_directional_albedo(n_dot_v: f64, sheen_roughness: f64) -> f64 {
    let nv = clamp_f64(n_dot_v, 0.0, 1.0);
    let r = clamp_f64(sheen_roughness, crate::brdf::MIN_ROUGHNESS, 1.0);
    let s = r / (r + 0.25);
    let g = 1.0 - nv;
    let g3 = g * g * g;
    let v = (-0.1296 + 0.3354 * s) + (0.1606 + 0.1137 * s) * g + (1.2315 - 1.3157 * s) * g3;
    clamp_f64(v, 0.0, 1.0)
}

impl BakedLight {
    /// Packs lightmaps (rows `0..lm_height`), reflection probe strips (rows
    /// `lm_height..lm_height + refl_height`), and irradiance volumes (rows
    /// `lm_height + refl_height..atlas_height`) into ONE combined
    /// `atlas_w × atlas_h × light_count` RGBA32F 2D-array texture for GPU upload
    /// on `u_bakedAtlas` (unit 4).
    pub fn pack_gpu_atlas(&self) -> (u32, u32, Vec<f32>) {
        let aw = self
            .lm_width
            .max(self.refl_width)
            .max(self.vol_width)
            .max(1);
        let ah = self
            .lm_height
            .saturating_add(self.refl_height)
            .saturating_add(self.vol_height)
            .max(1);
        let aw_u = aw as usize;
        let ah_u = ah as usize;
        let mut out = vec![0.0f32; self.light_count * aw_u * ah_u * 4];

        let lm_w = self.lm_width as usize;
        let lm_h = self.lm_height as usize;
        let rf_w = self.refl_width as usize;
        let rf_h = self.refl_height as usize;
        let vl_w = self.vol_width as usize;
        let vl_h = self.vol_height as usize;

        for k in 0..self.light_count {
            let dst_layer = k * aw_u * ah_u * 4;
            let lm_src = k * lm_w * lm_h * 4;
            for y in 0..lm_h {
                let s = lm_src + y * lm_w * 4;
                let d = dst_layer + y * aw_u * 4;
                out[d..d + lm_w * 4].copy_from_slice(&self.lightmap_texels[s..s + lm_w * 4]);
            }
            let rf_src = k * rf_w * rf_h * 4;
            for y in 0..rf_h {
                let s = rf_src + y * rf_w * 4;
                let d = dst_layer + (lm_h + y) * aw_u * 4;
                out[d..d + rf_w * 4].copy_from_slice(&self.refl_texels[s..s + rf_w * 4]);
            }
            let vl_src = k * vl_w * vl_h * 4;
            for y in 0..vl_h {
                let s = vl_src + y * vl_w * 4;
                let d = dst_layer + (lm_h + rf_h + y) * aw_u * 4;
                out[d..d + vl_w * 4].copy_from_slice(&self.vol_texels[s..s + vl_w * 4]);
            }
        }
        (aw, ah, out)
    }

    /// Packs the seven shared baked-light uniform `vec4`s:
    /// `[BakedParams, BakedReflPos, BakedBoxMin, BakedBoxMax, BakedVolOrigin, BakedVolSpacing, BakedVolCounts]`.
    pub fn scene_uniforms(&self, use_lightmap: bool) -> [[f32; 4]; 7] {
        let refl_tile = self.refl_inner + 2;
        let has_vol = !self.vol_grid.is_empty() && self.vol_width > 0 && self.vol_height >= 2;
        let vol_cols = (self.vol_grid.counts[0] * self.vol_grid.counts[1]) as f32;
        [
            [
                self.light_count as f32,
                if use_lightmap { 1.0 } else { 0.0 },
                self.refl_mips as f32,
                self.refl_inner as f32,
            ],
            [
                self.refl_pos.x as f32,
                self.refl_pos.y as f32,
                self.refl_pos.z as f32,
                refl_tile as f32,
            ],
            [
                self.refl_box_min.x as f32,
                self.refl_box_min.y as f32,
                self.refl_box_min.z as f32,
                if has_vol { 1.0 } else { 0.0 },
            ],
            [
                self.refl_box_max.x as f32,
                self.refl_box_max.y as f32,
                self.refl_box_max.z as f32,
                vol_cols,
            ],
            [
                self.vol_grid.origin.x as f32,
                self.vol_grid.origin.y as f32,
                self.vol_grid.origin.z as f32,
                self.vol_normal_bias as f32,
            ],
            [
                self.vol_grid.spacing.x as f32,
                self.vol_grid.spacing.y as f32,
                self.vol_grid.spacing.z as f32,
                self.lm_width as f32,
            ],
            [
                self.vol_grid.counts[0] as f32,
                self.vol_grid.counts[1] as f32,
                self.vol_grid.counts[2] as f32,
                self.lm_height as f32,
            ],
        ]
    }

    /// Evaluates the live-weighted baked diffuse irradiance (lux) at lightmap
    /// coordinate `uv ∈ [0, 1]²` (CPU mirror of `pbr.frag::baked_lightmap_irradiance`).
    pub fn sample_lightmap(&self, uv: [f64; 2]) -> [f64; 3] {
        if self.light_count == 0 || self.lm_width == 0 || self.lm_height == 0 {
            return [0.0; 3];
        }
        let w = self.lm_width as usize;
        let h = self.lm_height as usize;
        let fx = clamp_f64(uv[0] * (w as f64) - 0.5, 0.0, (w - 1) as f64);
        let fy = clamp_f64(uv[1] * (h as f64) - 0.5, 0.0, (h - 1) as f64);
        let x0 = (fx as usize).min(w - 1);
        let y0 = (fy as usize).min(h - 1);
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let layer_stride = w * h * 4;
        let mut out = [0.0f64; 3];

        for k in 0..self.light_count {
            let weight = self.weights.get(k).copied().unwrap_or([0.0; 3]);
            if weight[0] <= 0.0 && weight[1] <= 0.0 && weight[2] <= 0.0 {
                continue;
            }
            let base = k * layer_stride;
            let fetch = |x: usize, y: usize| -> [f64; 3] {
                let o = base + (y * w + x) * 4;
                [
                    f64::from(self.lightmap_texels[o]),
                    f64::from(self.lightmap_texels[o + 1]),
                    f64::from(self.lightmap_texels[o + 2]),
                ]
            };
            let a = fetch(x0, y0);
            let b = fetch(x1, y0);
            let c = fetch(x0, y1);
            let d = fetch(x1, y1);
            for ch in 0..3 {
                let top = a[ch] * (1.0 - tx) + b[ch] * tx;
                let bot = c[ch] * (1.0 - tx) + d[ch] * tx;
                let val = top * (1.0 - ty) + bot * ty;
                out[ch] += val * f64::from(weight[ch]);
            }
        }
        out
    }

    /// Computes the box-parallax-corrected reflection lookup direction from
    /// world point `world_pos` along unit reflection ray `refl_dir` inside
    /// `[box_min, box_max]` relative to `probe_pos` (CPU mirror of
    /// `pbr.frag::box_parallax_dir` and `ssr.frag::box_parallax_dir`).
    pub fn box_parallax_direction(
        world_pos: Vec3,
        refl_dir: Vec3,
        box_min: Vec3,
        box_max: Vec3,
        probe_pos: Vec3,
    ) -> Vec3 {
        let safe_inv = |v: f64| -> f64 {
            if v.abs() < 1e-6 {
                if v >= 0.0 {
                    1e6
                } else {
                    -1e6
                }
            } else {
                1.0 / v
            }
        };
        let ix = safe_inv(refl_dir.x);
        let iy = safe_inv(refl_dir.y);
        let iz = safe_inv(refl_dir.z);
        let t0x = (box_min.x - world_pos.x) * ix;
        let t1x = (box_max.x - world_pos.x) * ix;
        let t0y = (box_min.y - world_pos.y) * iy;
        let t1y = (box_max.y - world_pos.y) * iy;
        let t0z = (box_min.z - world_pos.z) * iz;
        let t1z = (box_max.z - world_pos.z) * iz;
        let tfx = t0x.max(t1x);
        let tfy = t0y.max(t1y);
        let tfz = t0z.max(t1z);
        let t_hit = tfx.min(tfy).min(tfz).max(0.0);
        let hit = world_pos + refl_dir * t_hit;
        (hit - probe_pos).normalize().unwrap_or(refl_dir)
    }

    /// Evaluates the live-weighted, box-parallax-corrected baked reflection
    /// radiance (nits `cd/m²`) for `world_pos`, reflection direction `refl_dir`,
    /// and perceptual `roughness ∈ [0, 1]` (CPU mirror of
    /// `pbr.frag::baked_reflection` and `ssr.frag::baked_reflection`).
    pub fn sample_reflection(&self, world_pos: Vec3, refl_dir: Vec3, roughness: f64) -> [f64; 3] {
        if self.light_count == 0 || self.refl_width == 0 || self.refl_height == 0 {
            return [0.0; 3];
        }
        let Some(r_unit) = refl_dir.normalize() else {
            return [0.0; 3];
        };
        let dir = Self::box_parallax_direction(
            world_pos,
            r_unit,
            self.refl_box_min,
            self.refl_box_max,
            self.refl_pos,
        );
        let m_max = self.refl_mips.saturating_sub(1);
        let lod = clamp_f64(roughness, 0.0, 1.0) * f64::from(m_max);
        let m0 = (lod as u32).min(m_max);
        let m1 = (m0 + 1).min(m_max);
        let frac = lod - f64::from(m0);

        let oct = oct_encode(dir);
        let inner = f64::from(self.refl_inner);
        let tile = self.refl_inner + 2;
        let fx = clamp_f64(
            1.0 + (oct[0] * 0.5 + 0.5) * inner - 0.5,
            0.0,
            f64::from(tile - 1),
        );
        let fy = clamp_f64(
            1.0 + (oct[1] * 0.5 + 0.5) * inner - 0.5,
            0.0,
            f64::from(tile - 1),
        );
        let x0 = (fx as u32).min(tile - 1);
        let y0 = (fy as u32).min(tile - 1);
        let x1 = (x0 + 1).min(tile - 1);
        let y1 = (y0 + 1).min(tile - 1);
        let tx = fx - f64::from(x0);
        let ty = fy - f64::from(y0);

        let w = self.refl_width as usize;
        let h = self.refl_height as usize;
        let layer_stride = w * h * 4;
        let mut out = [0.0f64; 3];

        for k in 0..self.light_count {
            let weight = self.weights.get(k).copied().unwrap_or([0.0; 3]);
            if weight[0] <= 0.0 && weight[1] <= 0.0 && weight[2] <= 0.0 {
                continue;
            }
            let base = k * layer_stride;
            let sample_mip = |mip: u32| -> [f64; 3] {
                let bx = (mip * tile) as usize;
                let fetch = |x: u32, y: u32| -> [f64; 3] {
                    let o = base + ((y as usize) * w + bx + (x as usize)) * 4;
                    [
                        f64::from(self.refl_texels[o]),
                        f64::from(self.refl_texels[o + 1]),
                        f64::from(self.refl_texels[o + 2]),
                    ]
                };
                let a = fetch(x0, y0);
                let b = fetch(x1, y0);
                let c = fetch(x0, y1);
                let d = fetch(x1, y1);
                core::array::from_fn(|ch| {
                    let top = a[ch] * (1.0 - tx) + b[ch] * tx;
                    let bot = c[ch] * (1.0 - tx) + d[ch] * tx;
                    top * (1.0 - ty) + bot * ty
                })
            };
            let c0 = sample_mip(m0);
            let c1 = sample_mip(m1);
            for ch in 0..3 {
                let val = c0[ch] * (1.0 - frac) + c1[ch] * frac;
                out[ch] += val * f64::from(weight[ch]);
            }
        }
        out
    }

    /// Samples one octahedral tile from the baked irradiance volume atlas.
    fn fetch_volume_oct(
        &self,
        layer: usize,
        probe_idx: usize,
        dir: Vec3,
        part_y: usize,
        cols: usize,
    ) -> [f64; 3] {
        let w = self.vol_width as usize;
        let h = self.vol_height as usize;
        let layer_stride = w * h * 4;
        let oct = oct_encode(dir);
        let tx_base = (probe_idx % cols) * TILE;
        let ty_base = part_y + (probe_idx / cols) * TILE;
        let fx = clamp_f64(
            tx_base as f64 + 1.0 + (oct[0] * 0.5 + 0.5) * (INNER as f64) - 0.5,
            0.0,
            (w - 1) as f64,
        );
        let fy = clamp_f64(
            ty_base as f64 + 1.0 + (oct[1] * 0.5 + 0.5) * (INNER as f64) - 0.5,
            0.0,
            (h - 1) as f64,
        );
        let x0 = (fx as usize).min(w - 1);
        let y0 = (fy as usize).min(h - 1);
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let sx = fx - x0 as f64;
        let sy = fy - y0 as f64;
        let lbase = layer * layer_stride;
        let get = |x: usize, y: usize| -> [f64; 3] {
            let o = lbase + (y * w + x) * 4;
            [
                f64::from(self.vol_texels[o]),
                f64::from(self.vol_texels[o + 1]),
                f64::from(self.vol_texels[o + 2]),
            ]
        };
        let a = get(x0, y0);
        let b = get(x1, y0);
        let c = get(x0, y1);
        let d = get(x1, y1);
        core::array::from_fn(|ch| {
            let top = a[ch] * (1.0 - sx) + b[ch] * sx;
            let bot = c[ch] * (1.0 - sx) + d[ch] * sx;
            top * (1.0 - sy) + bot * sy
        })
    }

    /// Evaluates the live-weighted baked irradiance volume (lux) at `world_pos`
    /// with surface normal `normal` for movable objects (CPU mirror of
    /// `pbr.frag::baked_volume_irradiance`).
    pub fn sample_volume(&self, world_pos: Vec3, normal: Vec3) -> [f64; 3] {
        if self.light_count == 0
            || self.vol_grid.is_empty()
            || self.vol_width == 0
            || self.vol_height < 2
        {
            return [0.0; 3];
        }
        let n = normal.normalize().unwrap_or(Vec3::Y);
        let biased = world_pos + n * self.vol_normal_bias;
        let g = &self.vol_grid;
        let counts = [g.counts[0] as f64, g.counts[1] as f64, g.counts[2] as f64];
        let coord = [
            clamp_f64(
                (biased.x - g.origin.x) / g.spacing.x,
                0.0,
                (counts[0] - 1.0).max(0.0),
            ),
            clamp_f64(
                (biased.y - g.origin.y) / g.spacing.y,
                0.0,
                (counts[1] - 1.0).max(0.0),
            ),
            clamp_f64(
                (biased.z - g.origin.z) / g.spacing.z,
                0.0,
                (counts[2] - 1.0).max(0.0),
            ),
        ];
        let base = [
            clamp_f64(
                simbiguity_math::float::floor(coord[0]),
                0.0,
                (counts[0] - 2.0).max(0.0),
            ) as usize,
            clamp_f64(
                simbiguity_math::float::floor(coord[1]),
                0.0,
                (counts[1] - 2.0).max(0.0),
            ) as usize,
            clamp_f64(
                simbiguity_math::float::floor(coord[2]),
                0.0,
                (counts[2] - 2.0).max(0.0),
            ) as usize,
        ];
        let alpha = [
            clamp_f64(coord[0] - base[0] as f64, 0.0, 1.0),
            clamp_f64(coord[1] - base[1] as f64, 0.0, 1.0),
            clamp_f64(coord[2] - base[2] as f64, 0.0, 1.0),
        ];

        let cols = g.counts[0] * g.counts[1];
        let half_h = (self.vol_height as usize) / 2;

        let mut sum = [0.0f64; 3];
        let mut total_w = 0.0f64;

        for corner in 0..8usize {
            let ox = corner & 1;
            let oy = (corner >> 1) & 1;
            let oz = (corner >> 2) & 1;
            let gx = (base[0] + ox).min(g.counts[0].saturating_sub(1));
            let gy = (base[1] + oy).min(g.counts[1].saturating_sub(1));
            let gz = (base[2] + oz).min(g.counts[2].saturating_sub(1));
            let idx = gx + g.counts[0] * (gy + g.counts[1] * gz);
            let probe = g.position(idx);

            let tri_x = if ox == 0 { 1.0 - alpha[0] } else { alpha[0] };
            let tri_y = if oy == 0 { 1.0 - alpha[1] } else { alpha[1] };
            let tri_z = if oz == 0 { 1.0 - alpha[2] } else { alpha[2] };

            let to_probe = probe - world_pos;
            let lt = to_probe.length();
            let dir_to = if lt > 1e-9 { to_probe * (1.0 / lt) } else { n };
            let facing = (dir_to.dot(n) + 1.0) * 0.5;
            let mut weight = facing * facing + 0.2;

            let from_probe = biased - probe;
            let d = from_probe.length();
            if d > 1e-9 {
                let m = self.fetch_volume_oct(0, idx, from_probe * (1.0 / d), half_h, cols);
                if d > m[0] {
                    let variance = (m[1] - m[0] * m[0]).abs();
                    let gap = d - m[0];
                    let cheb = variance / (variance + gap * gap).max(1e-12);
                    weight *= (cheb * cheb * cheb).max(0.05);
                }
            }
            if weight < 0.2 {
                weight = weight * weight * weight / 0.04;
            }
            weight = (weight * tri_x * tri_y * tri_z).max(0.0);
            if weight <= 0.0 {
                continue;
            }

            let mut mixed = [0.0f64; 3];
            for k in 0..self.light_count {
                let lw = self.weights.get(k).copied().unwrap_or([0.0; 3]);
                if lw[0] <= 0.0 && lw[1] <= 0.0 && lw[2] <= 0.0 {
                    continue;
                }
                let irrad = self.fetch_volume_oct(k, idx, n, 0, cols);
                mixed[0] += irrad[0] * f64::from(lw[0]);
                mixed[1] += irrad[1] * f64::from(lw[1]);
                mixed[2] += irrad[2] * f64::from(lw[2]);
            }
            sum[0] += weight * mixed[0];
            sum[1] += weight * mixed[1];
            sum[2] += weight * mixed[2];
            total_w += weight;
        }

        if total_w > 1e-12 {
            [sum[0] / total_w, sum[1] / total_w, sum[2] / total_w]
        } else {
            [0.0; 3]
        }
    }
}
