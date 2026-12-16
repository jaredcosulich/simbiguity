//! Baking a material: from one formula per texel to GPU-ready maps.
//!
//! A physically based material (see `simbiguity-render`'s `brdf` module)
//! needs, at every point of the surface:
//!
//! - an **albedo**: the colour of a non-metal, or the reflectance of a metal;
//! - an **ambient occlusion**, **roughness** and **metalness**;
//! - which way the surface **faces**, perturbed by bumps too small to model;
//! - a **height** map for parallax occlusion mapping.
//!
//! A generator describes one texel as a [`Sample`]. [`MaterialMaps::bake`]
//! evaluates it over the tile and packs the result the way glTF 2.0 does:
//!
//! | map           | R           | G         | B        | A   |
//! |---------------|-------------|-----------|----------|-----|
//! | `albedo`      | colour (sRGB-encoded)  ||         | 255 |
//! | `metal_rough` | occlusion   | roughness | metalness| 255 |
//! | `normal`      | x           | y         | z        | 255 |
//! | `height`      | height (0 = trough, 255 = crest) || 255 |
//! | `ao`          | ambient occlusion (0 = cavity, 255 = open) || 255 |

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

/// The five maps of one tileable material.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialMaps {
    /// Base colour, sRGB-encoded (upload as an sRGB texture).
    pub albedo: Image,
    /// R = ambient occlusion, G = roughness, B = metalness (linear, glTF ORM).
    pub metal_rough: Image,
    /// Tangent-space normals, encoded by [`crate::normal::encode_component`].
    pub normal: Image,
    /// Normalised height map (`0` = deepest groove, `255` = highest crest, linear).
    pub height: Image,
    /// Cavity ambient occlusion (`0` = occluded groove, `255` = open crest, linear).
    pub ao: Image,
    /// How many metres of surface one tile covers.
    pub tile_metres: f64,
    /// Peak-to-trough height span across the tile, metres (`0` when flat).
    pub height_range: f64,
}

/// Encodes one texel's [`Sample`] into `albedo`, `metal_rough` and `heights`.
#[inline]
fn write_texel(
    albedo: &mut Image,
    metal_rough: &mut Image,
    heights: &mut Vec<f64>,
    srgb: &SrgbEncoder,
    x: u32,
    y: u32,
    s: Sample,
) {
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

/// Encodes normalised heights into a grayscale RGBA8 image (`0` = trough,
/// `255` = crest; flat surfaces encode `255`) and returns `(height_img, range)`.
fn encode_heights(heights: &[f64], size: u32) -> (Image, f64) {
    let mut min_h = f64::INFINITY;
    let mut max_h = f64::NEG_INFINITY;
    for &h in heights {
        if h < min_h {
            min_h = h;
        }
        if h > max_h {
            max_h = h;
        }
    }
    let range = if min_h.is_finite() && max_h.is_finite() {
        (max_h - min_h).max(0.0)
    } else {
        0.0
    };
    let mut img = Image::new(size, size);
    if range <= 1e-12 {
        img.pixels.fill(255);
        return (img, 0.0);
    }
    let inv_range = 1.0 / range;
    for (&h, p) in heights.iter().zip(img.pixels.chunks_exact_mut(4)) {
        let b = unorm8((h - min_h) * inv_range);
        p[0] = b;
        p[1] = b;
        p[2] = b;
        p[3] = 255;
    }
    (img, range)
}

/// Computes cavity ambient occlusion from a wrapped height field and writes
/// the same occlusion byte into `metal_rough`'s red channel (glTF ORM).
///
/// Texels sitting below their local neighbourhood average are darkened in
/// proportion to the local cavity slope `dip / texel`; flat surfaces receive
/// `1.0` (`255`).
fn encode_ao(
    heights: &[f64],
    size: u32,
    texel: f64,
    height_range: f64,
    metal_rough: &mut Image,
) -> Image {
    let n = size as usize;
    let mut ao = Image::new(size, size);
    if height_range <= 1e-12 || texel <= 1e-12 {
        ao.pixels.fill(255);
        for p in metal_rough.pixels.chunks_exact_mut(4) {
            p[0] = 255;
        }
        return ao;
    }
    let scale = 3.0 / texel;
    let r2 = 2usize.min(n.saturating_sub(1));
    let eval = |h0: f64, near_sum: f64, wide_sum: f64| -> u8 {
        let near = 0.25 * near_sum;
        let wide = 0.25 * wide_sum;
        let dip = (0.55 * (near - h0) + 0.45 * (wide - h0)).max(0.0);
        let occ = (1.0 / (1.0 + dip * scale)).clamp(0.15, 1.0);
        unorm8(occ)
    };
    for y in 0..n {
        let row = &heights[y * n..(y + 1) * n];
        let row_m1 = &heights[((y + n - 1) % n) * n..(((y + n - 1) % n) + 1) * n];
        let row_p1 = &heights[((y + 1) % n) * n..(((y + 1) % n) + 1) * n];
        let row_m2 = &heights[((y + n - r2) % n) * n..(((y + n - r2) % n) + 1) * n];
        let row_p2 = &heights[((y + r2) % n) * n..(((y + r2) % n) + 1) * n];
        let ao_row = &mut ao.pixels[y * n * 4..(y + 1) * n * 4];
        let mr_row = &mut metal_rough.pixels[y * n * 4..(y + 1) * n * 4];

        let write_ao =
            |ao_row: &mut [u8], mr_row: &mut [u8], x: usize, near_sum: f64, wide_sum: f64| {
                let b = eval(row[x], near_sum, wide_sum);
                let o = x * 4;
                ao_row[o] = b;
                ao_row[o + 1] = b;
                ao_row[o + 2] = b;
                ao_row[o + 3] = 255;
                mr_row[o] = b;
            };
        let write_wrapped = |ao_row: &mut [u8], mr_row: &mut [u8], x: usize| {
            let xm1 = (x + n - 1) % n;
            let xp1 = (x + 1) % n;
            let xm2 = (x + n - r2) % n;
            let xp2 = (x + r2) % n;
            write_ao(
                ao_row,
                mr_row,
                x,
                row[xm1] + row[xp1] + row_m1[x] + row_p1[x],
                row[xm2] + row[xp2] + row_m2[x] + row_p2[x],
            );
        };

        if n >= 5 {
            // Fast interior path with zero modulo divisions.
            for x in 2..n - 2 {
                write_ao(
                    ao_row,
                    mr_row,
                    x,
                    row[x - 1] + row[x + 1] + row_m1[x] + row_p1[x],
                    row[x - 2] + row[x + 2] + row_m2[x] + row_p2[x],
                );
            }
            for x in [0, 1, n - 2, n - 1] {
                write_wrapped(ao_row, mr_row, x);
            }
        } else {
            for x in 0..n {
                write_wrapped(ao_row, mr_row, x);
            }
        }
    }
    ao
}

/// Converts baked heights into tangent-space normals, normalised height and
/// cavity ambient occlusion, and bundles all five maps into a [`MaterialMaps`].
fn finish_maps(
    albedo: Image,
    mut metal_rough: Image,
    heights: &[f64],
    size: u32,
    tile_metres: f64,
) -> MaterialMaps {
    let inv = 1.0 / f64::from(size);
    let texel = tile_metres * inv;
    let normals = normals_from_height(heights, size, size, texel);
    let (height, height_range) = encode_heights(heights, size);
    let ao = encode_ao(heights, size, texel, height_range, &mut metal_rough);
    MaterialMaps {
        albedo,
        metal_rough,
        normal: encode_normals(&normals, size, size),
        height,
        ao,
        tile_metres,
        height_range,
    }
}

/// Non-generic core baking only the sRGB albedo [`Image`], skipping normal,
/// height, roughness and cavity-AO map synthesis for 2D preview callers.
pub(crate) fn bake_albedo_dyn(
    size: u32,
    f: &mut dyn FnMut(f64, f64) -> Sample,
) -> Result<Image, TextureError> {
    check_size(size, size)?;
    let mut albedo = Image::new(size, size);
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
        }
    }
    Ok(albedo)
}

/// Non-generic core of [`MaterialMaps::bake`], keeping one copy of the tile
/// allocation, sRGB encoding and map-finalisation loop across all generators.
#[inline(never)]
fn bake_dyn(
    size: u32,
    tile_metres: f64,
    f: &mut dyn FnMut(f64, f64) -> Sample,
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
            write_texel(&mut albedo, &mut metal_rough, &mut heights, &srgb, x, y, s);
        }
    }
    Ok(finish_maps(
        albedo,
        metal_rough,
        &heights,
        size,
        tile_metres,
    ))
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
        bake_dyn(size, tile_metres, &mut f)
    }

    /// Like [`Self::bake`], but evaluates two adjacent texels per call along
    /// each row so SIMD generators can vectorise across `u`, with `single`
    /// handling the trailing odd texel when `size` is odd.
    pub fn bake_pairs<R>(
        size: u32,
        tile_metres: f64,
        mut on_row: impl FnMut(f64) -> R,
        mut pair: impl FnMut(&R, [f64; 2], f64) -> [Sample; 2],
        mut single: impl FnMut(&R, f64, f64) -> Sample,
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
            let row_state = on_row(v);
            let mut x = 0;
            while x + 2 <= size {
                let u0 = (f64::from(x) + 0.5) * inv;
                let u1 = (f64::from(x + 1) + 0.5) * inv;
                let samples = pair(&row_state, [u0, u1], v);
                for (dx, s) in samples.into_iter().enumerate() {
                    write_texel(
                        &mut albedo,
                        &mut metal_rough,
                        &mut heights,
                        &srgb,
                        x + dx as u32,
                        y,
                        s,
                    );
                }
                x += 2;
            }
            if x < size {
                let u = (f64::from(x) + 0.5) * inv;
                let s = single(&row_state, u, v);
                write_texel(&mut albedo, &mut metal_rough, &mut heights, &srgb, x, y, s);
            }
        }
        Ok(finish_maps(
            albedo,
            metal_rough,
            &heights,
            size,
            tile_metres,
        ))
    }

    /// One hash over all five maps (see [`Image::hash`]).
    pub fn hash(&self) -> u64 {
        let mut all = Vec::new();
        for img in [
            &self.albedo,
            &self.metal_rough,
            &self.normal,
            &self.height,
            &self.ao,
        ] {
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
        let rp = MaterialMaps::bake_pairs(
            0,
            1.0,
            |_| (),
            |_, _, _| {
                [Sample {
                    albedo: [0.0; 3],
                    roughness: 0.0,
                    metallic: 0.0,
                    height: 0.0,
                }; 2]
            },
            |_, _, _| Sample {
                albedo: [0.0; 3],
                roughness: 0.0,
                metallic: 0.0,
                height: 0.0,
            },
        );
        assert!(rp.is_err());
    }

    /// `bake_pairs` (through `write_texel` and `finish_maps`) produces maps
    /// bit-identical to `bake` for both even and odd tile dimensions, exercising
    /// the trailing single-texel path as well as the paired path.
    #[test]
    fn bake_pairs_matches_bake_for_even_and_odd_sizes() {
        let eval = |u: f64, v: f64| Sample {
            albedo: [u, v, (u + v) * 0.5],
            roughness: u * 0.7 + 0.1,
            metallic: if u > 0.5 { 1.0 } else { 0.0 },
            height: (u * 0.002) - (v * 0.001),
        };
        for size in [1u32, 4, 7, 16] {
            let Ok(a) = MaterialMaps::bake(size, 0.5, eval) else {
                panic!("bake failed")
            };
            let Ok(b) = MaterialMaps::bake_pairs(
                size,
                0.5,
                |v| v,
                |&rv, [u0, u1], v| {
                    assert_eq!(rv, v);
                    [eval(u0, v), eval(u1, v)]
                },
                |&rv, u, v| {
                    assert_eq!(rv, v);
                    eval(u, v)
                },
            ) else {
                panic!("bake_pairs failed")
            };
            assert_eq!(a, b, "size={size}");
            assert_eq!(a.hash(), b.hash(), "hash mismatch size={size}");
        }
    }

    /// A grooved surface normalises its `height` map into `0..=255`, records
    /// positive `height_range`, darkens cavity `ao` inside the recess, and
    /// mirrors AO into `metal_rough.r` (glTF ORM packing).
    #[test]
    fn height_and_ao_maps_capture_grooves_and_pack_orm() {
        let Ok(m) = MaterialMaps::bake(16, 0.16, |u, _| {
            let in_groove = (u - 0.5).abs() < 0.12;
            Sample {
                albedo: [0.5; 3],
                roughness: 0.4,
                metallic: 0.0,
                height: if in_groove { -0.004 } else { 0.0 },
            }
        }) else {
            panic!("bake failed")
        };
        assert!((m.height_range - 0.004).abs() < 1e-9);
        assert_eq!(m.height.get(8, 8)[0], 0);
        assert_eq!(m.height.get(1, 8)[0], 255);
        assert!(m.ao.get(8, 8)[0] < m.ao.get(1, 8)[0]);
        for (mr, ao) in m.metal_rough.pixels.chunks(4).zip(m.ao.pixels.chunks(4)) {
            assert_eq!(mr[0], ao[0], "metal_rough.r must carry packed cavity AO");
        }
    }
}
