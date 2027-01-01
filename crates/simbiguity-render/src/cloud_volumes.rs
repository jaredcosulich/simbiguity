//! Tileable 3D volumetric cloud noise containers (`128³` base Perlin–Worley
//! shape volume and `32³` high-frequency Worley erosion + 3D curl volume) and
//! wrapping trilinear CPU samplers matching WebGL2/WebGPU `GL_LINEAR` + `GL_REPEAT`.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::cloud_lighting::lerp;
use crate::cloud_noise::generate_base_shape_volume;
use crate::cloud_noise_worley::generate_detail_curl_volume;

fn wrap01(x: f64) -> f64 {
    x - float::floor(x)
}

/// Deterministic, tileable 3D Perlin–Worley noise volume (`size³` bytes, R8,
/// `x` fastest, then `y`, then `z`).
///
/// Generated in Rust from a single seed with zero external dependencies and
/// histogram-equalised so coverage thresholds map linearly onto sky fraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudNoiseVolume {
    /// Voxels per axis (`size × size × size` total).
    pub size: u32,
    /// `size³` bytes in `0..=255`, x fastest.
    pub data: Vec<u8>,
}

impl CloudNoiseVolume {
    /// Generates a deterministic, tileable 3D Perlin–Worley base shape volume of
    /// `size³` voxels from `seed` (typically `128³`).
    pub fn generate(seed: u64, size: u32) -> CloudNoiseVolume {
        let s = size.max(4);
        let data = generate_base_shape_volume(seed, s);
        CloudNoiseVolume { size: s, data }
    }

    /// Wrapping trilinear sample at texture coordinates `(u, v, w)` (matching
    /// WebGL2 `GL_LINEAR` + `GL_REPEAT`), returning `0..=1`.
    pub fn sample(&self, u: f64, v: f64, w: f64) -> f64 {
        let s = self.size as usize;
        if s == 0 || self.data.len() != s * s * s {
            return 0.0;
        }
        let sf = s as f64;
        let fx = wrap01(u) * sf - 0.5;
        let fy = wrap01(v) * sf - 0.5;
        let fz = wrap01(w) * sf - 0.5;

        let ix0 = float::floor(fx) as i64;
        let iy0 = float::floor(fy) as i64;
        let iz0 = float::floor(fz) as i64;
        let tx = fx - ix0 as f64;
        let ty = fy - iy0 as f64;
        let tz = fz - iz0 as f64;

        let x0 = ix0.rem_euclid(s as i64) as usize;
        let y0 = iy0.rem_euclid(s as i64) as usize;
        let z0 = iz0.rem_euclid(s as i64) as usize;
        let x1 = (x0 + 1) % s;
        let y1 = (y0 + 1) % s;
        let z1 = (z0 + 1) % s;

        let at = |x: usize, y: usize, z: usize| f64::from(self.data[x + s * (y + s * z)]) / 255.0;

        let c000 = at(x0, y0, z0);
        let c100 = at(x1, y0, z0);
        let c010 = at(x0, y1, z0);
        let c110 = at(x1, y1, z0);
        let c001 = at(x0, y0, z1);
        let c101 = at(x1, y0, z1);
        let c011 = at(x0, y1, z1);
        let c111 = at(x1, y1, z1);

        let c00 = lerp(c000, c100, tx);
        let c10 = lerp(c010, c110, tx);
        let c01 = lerp(c001, c101, tx);
        let c11 = lerp(c011, c111, tx);
        let c0 = lerp(c00, c10, ty);
        let c1 = lerp(c01, c11, ty);
        lerp(c0, c1, tz)
    }
}

/// Deterministic, tileable `32³` RGBA8 high-frequency cloud erosion and
/// divergence-free 3D curl distortion volume (`size³` packed `u32` words,
/// `x` fastest, then `y`, then `z`).
///
/// Channel layout:
/// - `R`: 3-octave tileable inverted Worley fBm for crisp billowing edge erosion.
/// - `G`, `B`, `A`: divergence-free 3D curl noise `∇ × ψ` encoded from `[-1, 1]`
///   to `0..=255` (`128` = zero displacement).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudDetailVolume {
    /// Voxels per axis (`size × size × size` total, typically `32`).
    pub size: u32,
    /// `size³` packed RGBA8 words (`R | G<<8 | B<<16 | A<<24`), `x` fastest.
    pub texels: Vec<u32>,
}

impl CloudDetailVolume {
    /// Generates a deterministic, tileable `size³` high-frequency Worley erosion
    /// + 3D curl distortion volume from `seed`.
    pub fn generate(seed: u64, size: u32) -> CloudDetailVolume {
        let s = size.max(4);
        let texels = generate_detail_curl_volume(seed, s);
        CloudDetailVolume { size: s, texels }
    }

    /// Wrapping trilinear RGBA sample at `(u, v, w)` returning `[0, 1]⁴`
    /// (`[erosion, curl_x_01, curl_y_01, curl_z_01]`).
    pub fn sample(&self, u: f64, v: f64, w: f64) -> [f64; 4] {
        let s = self.size as usize;
        if s == 0 || self.texels.len() != s * s * s {
            return [0.5, 0.5, 0.5, 0.5];
        }
        let sf = s as f64;
        let fx = wrap01(u) * sf - 0.5;
        let fy = wrap01(v) * sf - 0.5;
        let fz = wrap01(w) * sf - 0.5;

        let ix0 = float::floor(fx) as i64;
        let iy0 = float::floor(fy) as i64;
        let iz0 = float::floor(fz) as i64;
        let tx = fx - ix0 as f64;
        let ty = fy - iy0 as f64;
        let tz = fz - iz0 as f64;

        let x0 = ix0.rem_euclid(s as i64) as usize;
        let y0 = iy0.rem_euclid(s as i64) as usize;
        let z0 = iz0.rem_euclid(s as i64) as usize;
        let x1 = (x0 + 1) % s;
        let y1 = (y0 + 1) % s;
        let z1 = (z0 + 1) % s;

        let mut out = [0.0; 4];
        for (ch, slot) in out.iter_mut().enumerate() {
            let shift = ch * 8;
            let at = |x: usize, y: usize, z: usize| {
                f64::from((self.texels[x + s * (y + s * z)] >> shift) & 0xff) / 255.0
            };
            let c00 = lerp(at(x0, y0, z0), at(x1, y0, z0), tx);
            let c10 = lerp(at(x0, y1, z0), at(x1, y1, z0), tx);
            let c01 = lerp(at(x0, y0, z1), at(x1, y0, z1), tx);
            let c11 = lerp(at(x0, y1, z1), at(x1, y1, z1), tx);
            *slot = lerp(lerp(c00, c10, ty), lerp(c01, c11, ty), tz);
        }
        out
    }

    /// Wrapping trilinear 3D curl displacement vector in `[-1, 1]³`.
    pub fn sample_curl(&self, u: f64, v: f64, w: f64) -> Vec3 {
        let s = self.sample(u, v, w);
        Vec3::new(s[1] * 2.0 - 1.0, s[2] * 2.0 - 1.0, s[3] * 2.0 - 1.0)
    }
}
