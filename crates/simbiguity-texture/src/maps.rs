//! Baking a material: from one formula per texel to three GPU-ready maps.
//!
//! A physically based material (see `simbiguity-render`'s `brdf` module)
//! needs, at every point of the surface:
//!
//! - an **albedo**: the colour of a non-metal, or the reflectance of a metal;
//! - a **roughness** and a **metalness**;
//! - which way the surface **faces**, perturbed by bumps too small to model.
//!
//! A generator describes one texel as a [`Sample`]. [`MaterialMaps::bake`]
//! evaluates it over the tile and packs the result the way glTF 2.0 does:
//!
//! | map           | R           | G         | B        | A   |
//! |---------------|-------------|-----------|----------|-----|
//! | `albedo`      | colour (sRGB-encoded)  ||         | 255 |
//! | `metal_rough` | 255 (unused)| roughness | metalness| 255 |
//! | `normal`      | x           | y         | z        | 255 |

use alloc::vec::Vec;

use crate::image::{unorm8, Image, SrgbEncoder};
use crate::normal::{encode_normals, normals_from_height};
use crate::{check_size, TextureError};

/// What a material is like at one texel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Linear RGB albedo (non-metal) or reflectance (metal), `0..=1`.
    pub albedo: [f64; 3],
    /// Perceptual roughness, `0` mirror to `1` chalk.
    pub roughness: f64,
    /// `0` non-metal, `1` metal.
    pub metallic: f64,
    /// Height above the mean surface, metres.
    pub height: f64,
}

/// The three maps of one tileable material.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialMaps {
    /// Base colour, sRGB-encoded (upload as an sRGB texture).
    pub albedo: Image,
    /// G = roughness, B = metalness (linear).
    pub metal_rough: Image,
    /// Tangent-space normals, encoded by [`crate::normal::encode_component`].
    pub normal: Image,
    /// How many metres of surface one tile covers.
    pub tile_metres: f64,
}

impl MaterialMaps {
    /// Evaluates `f(u, v)` at every texel centre of a `size × size` tile
    /// covering `tile_metres × tile_metres` of surface, then packs the maps.
    /// Normals come from the heights by [`normals_from_height`].
    pub fn bake(
        size: u32,
        tile_metres: f64,
        mut f: impl FnMut(f64, f64) -> Sample,
    ) -> Result<MaterialMaps, TextureError> {
        check_size(size, size)?;
        let n = size as usize;
        let mut albedo = Image::new(size, size);
        let mut metal_rough = Image::new(size, size);
        let mut heights = Vec::with_capacity(n * n);
        let inv = 1.0 / f64::from(size);
        let srgb = SrgbEncoder::new();
        for y in 0..size {
            let v = (f64::from(y) + 0.5) * inv;
            for x in 0..size {
                let u = (f64::from(x) + 0.5) * inv;
                let s = f(u, v);
                albedo.set(
                    x,
                    y,
                    [
                        srgb.encode(s.albedo[0]),
                        srgb.encode(s.albedo[1]),
                        srgb.encode(s.albedo[2]),
                        255,
                    ],
                );
                metal_rough.set(x, y, [255, unorm8(s.roughness), unorm8(s.metallic), 255]);
                heights.push(s.height);
            }
        }
        let normals = normals_from_height(&heights, size, size, tile_metres * inv);
        Ok(MaterialMaps {
            albedo,
            metal_rough,
            normal: encode_normals(&normals, size, size),
            tile_metres,
        })
    }

    /// One hash over all three maps (see [`Image::hash`]).
    pub fn hash(&self) -> u64 {
        let mut all = Vec::new();
        for img in [&self.albedo, &self.metal_rough, &self.normal] {
            all.extend_from_slice(&img.pixels);
        }
        crate::image::fnv1a(&all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::srgb8;

    /// A constant sample bakes to constant maps packed the glTF way:
    /// albedo sRGB-encoded (linear 0.5 → 188), roughness in green, metalness
    /// in blue, and a flat (128, 128, 255) normal because the height never
    /// changes.
    #[test]
    fn constant_sample_packs_like_gltf() {
        let m = MaterialMaps::bake(4, 1.0, |_, _| Sample {
            albedo: [0.5, 0.0, 1.0],
            roughness: 0.25,
            metallic: 1.0,
            height: 0.01,
        });
        let Ok(m) = m else { panic!("bake failed") };
        assert_eq!(m.albedo.get(3, 2), [188, 0, 255, 255]);
        assert_eq!(m.metal_rough.get(0, 0), [255, 64, 255, 255]);
        assert_eq!(m.normal.get(1, 3), [128, 128, 255, 255]);
        assert_eq!(m.tile_metres, 1.0);
    }

    /// The baker samples texel centres: the first texel of a 4-wide tile
    /// sees u = 0.125, the last u = 0.875, and rows run from v = 0.
    #[test]
    fn bake_samples_texel_centres() {
        let Ok(m) = MaterialMaps::bake(4, 1.0, |u, v| Sample {
            albedo: [u, v, 0.0],
            roughness: 0.0,
            metallic: 0.0,
            height: 0.0,
        }) else {
            panic!("bake failed")
        };
        assert_eq!(m.albedo.get(0, 3)[0], srgb8(0.125));
        assert_eq!(m.albedo.get(3, 0)[0], srgb8(0.875));
        assert_eq!(m.albedo.get(0, 3)[1], srgb8(0.875));
    }

    /// A height step tilts the normals beside it, so the bake really does
    /// feed heights through the Sobel filter.
    #[test]
    fn heights_become_normals() {
        let Ok(m) = MaterialMaps::bake(8, 0.08, |u, _| Sample {
            albedo: [0.5; 3],
            roughness: 0.5,
            metallic: 0.0,
            height: if u < 0.5 { 0.0 } else { 0.001 },
        }) else {
            panic!("bake failed")
        };
        assert!(m.normal.get(3, 4)[0] < 128, "leans away from the step");
        assert_eq!(m.normal.get(1, 4), [128, 128, 255, 255]);
    }

    /// Zero-sized tiles are refused before any work is done.
    #[test]
    fn zero_size_is_refused() {
        let r = MaterialMaps::bake(0, 1.0, |_, _| Sample {
            albedo: [0.0; 3],
            roughness: 0.0,
            metallic: 0.0,
            height: 0.0,
        });
        assert!(r.is_err());
    }
}
