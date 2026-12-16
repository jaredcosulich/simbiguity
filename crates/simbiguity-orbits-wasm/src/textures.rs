//! Procedural planet albedo textures baked with [`simbiguity_texture::Noise`].

use std::vec;

use simbiguity_math::float::{abs, clamp_f64, sin, sqrt};
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_texture::Noise;

/// Equirectangular texture width in texels.
pub const TEX_W: u32 = 96;
/// Equirectangular texture height in texels.
pub const TEX_H: u32 = 48;

/// Texture IDs for all 9 bodies (Mercury..Pluto) plus Saturn's ring texture.
#[derive(Debug, Clone, Copy)]
pub struct PlanetTextures {
    /// Albedo texture per planet index (`0 = Mercury .. 8 = Pluto`).
    pub planets: [TextureId; 9],
    /// Procedural banded albedo texture for Saturn's rings.
    pub saturn_ring: TextureId,
}

fn to_u8(c: f64) -> u8 {
    (clamp_f64(c, 0.0, 1.0) * 255.0 + 0.5) as u8
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Bakes deterministic procedural albedo textures for Mercury through Pluto
/// and Saturn's banded ring system.
pub fn bake_planet_textures(scene: &mut Scene) -> PlanetTextures {
    let mut ids = [TextureId(0); 9];
    for (idx, slot) in ids.iter_mut().enumerate() {
        let tex = bake_single_planet(idx);
        *slot = scene.add_texture(tex);
    }
    let saturn_ring = scene.add_texture(bake_saturn_ring_texture());
    PlanetTextures {
        planets: ids,
        saturn_ring,
    }
}

fn bake_saturn_ring_texture() -> Texture {
    let w = 64u32;
    let h = 8u32;
    let noise = Noise::new(0x5A70_9109);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = (f64::from(y) + 0.5) / f64::from(h);
        for x in 0..w {
            let u = (f64::from(x) + 0.5) / f64::from(w);
            let n = noise.fbm(u, v, 8, 2, 3, 0.5);
            let band = 0.5 + 0.5 * sin(u * 26.0 + n * 1.2);
            let cassini = if (u - 0.62).abs() < 0.045 { 0.35 } else { 1.0 };
            let col = lerp3([0.66, 0.59, 0.44], [0.92, 0.85, 0.68], band);
            let off = ((y * w + x) * 4) as usize;
            pixels[off] = to_u8(col[0] * cassini);
            pixels[off + 1] = to_u8(col[1] * cassini);
            pixels[off + 2] = to_u8(col[2] * cassini);
            pixels[off + 3] = 255;
        }
    }
    Texture {
        width: w,
        height: h,
        pixels,
        srgb: true,
    }
}

fn bake_single_planet(idx: usize) -> Texture {
    let noise = Noise::new(0x501A_0000 + (idx as u64) * 97 + 13);
    let mut pixels = vec![0u8; (TEX_W * TEX_H * 4) as usize];

    for y in 0..TEX_H {
        let v = (f64::from(y) + 0.5) / f64::from(TEX_H);
        let lat = (v - 0.5) * core::f64::consts::PI; // -pi/2..pi/2
        let abs_lat = abs(lat) / (0.5 * core::f64::consts::PI); // 0 equator .. 1 pole
        for x in 0..TEX_W {
            let u = (f64::from(x) + 0.5) / f64::from(TEX_W);
            let n1 = noise.fbm(u, v, 4, 2, 4, 0.52);
            let n2 = noise.fbm(u, v, 10, 5, 3, 0.5);

            let rgb = match idx {
                // Mercury: cratered grey-taupe regolith
                0 => {
                    let base = lerp3([0.42, 0.40, 0.38], [0.72, 0.69, 0.65], 0.5 + 0.5 * n1);
                    let crater = clamp_f64(abs(n2) * 1.4, 0.0, 1.0);
                    lerp3([0.28, 0.27, 0.26], base, crater)
                }
                // Venus: golden-cream sulfuric cloud bands
                1 => {
                    let band = 0.5 + 0.5 * sin(lat * 9.0 + n1 * 2.2);
                    let col = lerp3([0.78, 0.64, 0.39], [0.95, 0.87, 0.68], band);
                    lerp3(col, [0.88, 0.78, 0.56], 0.35 * (0.5 + 0.5 * n2))
                }
                // Earth: deep ocean, green/ochre continents, polar ice, clouds
                2 => {
                    let height = n1 + 0.35 * n2;
                    let surface = if abs_lat > 0.84 + 0.08 * n2 {
                        [0.92, 0.95, 0.98]
                    } else if height > 0.06 {
                        let dry = clamp_f64(0.5 + 0.5 * sin(lat * 4.5 + n2), 0.0, 1.0);
                        lerp3([0.16, 0.44, 0.18], [0.64, 0.56, 0.34], dry * 0.65)
                    } else {
                        lerp3([0.05, 0.16, 0.42], [0.10, 0.32, 0.62], 0.5 + 0.5 * n2)
                    };
                    let cloud = clamp_f64((n2 - 0.18) * 2.2, 0.0, 0.62);
                    lerp3(surface, [0.96, 0.97, 0.99], cloud)
                }
                // Mars: rusty ochre regolith, dark basaltic regions, polar caps
                3 => {
                    if abs_lat > 0.88 + 0.05 * n1 {
                        [0.93, 0.90, 0.87]
                    } else {
                        let dark = clamp_f64(0.5 + 0.65 * n1 + 0.25 * n2, 0.0, 1.0);
                        lerp3([0.44, 0.20, 0.12], [0.85, 0.46, 0.25], dark)
                    }
                }
                // Jupiter: banded cream, ochre, rust belts + Great Red Spot
                4 => {
                    let warp = 0.28 * n1 + 0.12 * n2;
                    let zone = 0.5 + 0.5 * sin(lat * 16.0 + warp * 4.5);
                    let fine = 0.5 + 0.5 * sin(lat * 32.0 - warp * 3.0);
                    let mut col = lerp3([0.62, 0.38, 0.24], [0.92, 0.86, 0.74], zone);
                    col = lerp3(col, [0.78, 0.58, 0.40], 0.35 * fine);
                    // Great Red Spot at ~22 deg S
                    let du = (u - 0.35) * 6.0;
                    let dv = (v - 0.38) * 14.0;
                    let spot_r = sqrt(du * du + dv * dv);
                    if spot_r < 1.0 {
                        let w = (1.0 - spot_r) * (1.0 - spot_r);
                        col = lerp3(col, [0.82, 0.30, 0.18], w * 0.85);
                    }
                    col
                }
                // Saturn: pale butterscotch-gold atmospheric bands
                5 => {
                    let band = 0.5 + 0.5 * sin(lat * 14.0 + n1 * 1.4);
                    let col = lerp3([0.74, 0.66, 0.47], [0.93, 0.87, 0.69], band);
                    lerp3(col, [0.68, 0.62, 0.48], abs_lat * 0.35)
                }
                // Uranus: soft cyan-aquamarine
                6 => {
                    let band = 0.5 + 0.5 * sin(lat * 6.0 + n1 * 0.8);
                    lerp3([0.50, 0.80, 0.86], [0.68, 0.90, 0.94], band)
                }
                // Neptune: rich deep cobalt-azure with bright cloud streaks
                7 => {
                    let band = 0.5 + 0.5 * sin(lat * 11.0 + n1 * 2.0);
                    let base = lerp3([0.14, 0.28, 0.72], [0.24, 0.48, 0.92], band);
                    let streak = clamp_f64((n2 - 0.35) * 2.4, 0.0, 0.55);
                    lerp3(base, [0.75, 0.88, 0.98], streak)
                }
                // Pluto: icy tan with darker reddish tholin patches
                _ => {
                    let t = clamp_f64(0.5 + 0.6 * n1 + 0.2 * n2, 0.0, 1.0);
                    lerp3([0.46, 0.33, 0.26], [0.86, 0.80, 0.72], t)
                }
            };

            let off = ((y * TEX_W + x) * 4) as usize;
            pixels[off] = to_u8(rgb[0]);
            pixels[off + 1] = to_u8(rgb[1]);
            pixels[off + 2] = to_u8(rgb[2]);
            pixels[off + 3] = 255;
        }
    }

    Texture {
        width: TEX_W,
        height: TEX_H,
        pixels,
        srgb: true,
    }
}
