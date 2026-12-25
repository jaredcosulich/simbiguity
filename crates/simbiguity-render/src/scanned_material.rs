//! Scanned CC0 material set resolution, progressive texture-binding JSON
//! serialisation, channel packing (`albedo+height`, `Nxy+roughness+AO`,
//! high-pass fine detail), and scene-wide surface detail toggling.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_texture::MaterialMaps;

use crate::catalog_material::TextureRecipe;
use crate::scene::{Node, Texture, TextureId};

/// Where a catalog material's surface maps originate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MaterialSource {
    /// Shipped CC0 scanned texture set streamed by the site (e.g. `"plaster"`,
    /// `"wood-floor"`, `"fabric"`, `"brass"`, `"stone"`), backed by a fast
    /// procedural fallback until streamed mips arrive.
    Scanned(&'static str),
    /// Procedural texture recipe baked at
    /// [`crate::catalog_material::DEFAULT_TEXTURE_SIZE`] (`1024`) off the main
    /// thread.
    Procedural(TextureRecipe),
}

/// Configuration for one shipped CC0 scanned texture set mapped from a
/// catalog material id.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScannedSet {
    /// Asset identifier matching `site/assets/materials/<id>.<fmt>.sbtex`.
    pub id: &'static str,
    /// Physical tile span in metres.
    pub tile_metres: f64,
    /// Fine detail map UV repeat multiplier relative to base UV.
    pub detail_scale: f32,
    /// Fine detail normal/roughness modulation strength (`0..=1`).
    pub detail_strength: f32,
    /// Low-frequency world-space albedo/roughness variation amplitude (`0..=0.5`).
    pub macro_variation: f32,
    /// Stochastic anti-tiling mode (`0` = off, `1` = isotropic hex-tile, `2` = plank-aligned).
    pub stochastic: u8,
    /// Multiplicative linear RGB tint compensating scanned neutral metal maps.
    pub albedo_tint: [f32; 3],
    /// Maximum streamed tier resolution for this scanned set (`512`, `1024`, or `2048`).
    pub max_tier: u32,
}

/// Resolves the shipped CC0 scanned texture set for a catalog material `id`,
/// returning `None` for materials that stay procedural (e.g. `"oak"`,
/// `"walnut"`, `"pine"`, `"leather"`).
pub fn scanned_set_for(catalog_id: &str) -> Option<ScannedSet> {
    match catalog_id {
        "lime-plaster" | "plaster" => Some(ScannedSet {
            id: "plaster",
            tile_metres: 2.0,
            detail_scale: 6.0,
            detail_strength: 0.55,
            macro_variation: 0.12,
            stochastic: 1,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 2048,
        }),
        "floorboards" | "pine-floorboards" => Some(ScannedSet {
            id: "wood-floor",
            tile_metres: 2.0,
            detail_scale: 6.0,
            detail_strength: 0.45,
            macro_variation: 0.14,
            stochastic: 2,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 2048,
        }),
        "linen" | "wool" | "wool-carpet" | "primed-canvas" | "canvas" => Some(ScannedSet {
            id: "fabric",
            tile_metres: 0.25,
            detail_scale: 4.0,
            detail_strength: 0.50,
            macro_variation: 0.08,
            stochastic: 1,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 1024,
        }),
        "brass" | "tarnished-brass" => Some(ScannedSet {
            id: "brass",
            tile_metres: 0.5,
            detail_scale: 4.0,
            detail_strength: 0.30,
            macro_variation: 0.06,
            stochastic: 0,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 1024,
        }),
        "slate" | "marble" | "granite" => Some(ScannedSet {
            id: "stone",
            tile_metres: 1.5,
            detail_scale: 6.0,
            detail_strength: 0.55,
            macro_variation: 0.12,
            stochastic: 1,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 2048,
        }),
        "bark" => Some(ScannedSet {
            id: "bark",
            tile_metres: 0.8,
            detail_scale: 5.0,
            detail_strength: 0.50,
            macro_variation: 0.10,
            stochastic: 0,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 512,
        }),
        "foliage" => Some(ScannedSet {
            id: "foliage",
            tile_metres: 0.45,
            detail_scale: 4.0,
            detail_strength: 0.35,
            macro_variation: 0.0,
            stochastic: 0,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 512,
        }),
        "conifer" => Some(ScannedSet {
            id: "conifer",
            tile_metres: 0.45,
            detail_scale: 4.0,
            detail_strength: 0.35,
            macro_variation: 0.0,
            stochastic: 0,
            albedo_tint: [1.0, 1.0, 1.0],
            max_tier: 512,
        }),
        _ => None,
    }
}

/// Progressive texture upgrade descriptor recorded on [`crate::Scene::texture_bindings`]
/// so the site loader (`texture-assets.js`) can stream CC0 `.sbtex` mip chains
/// or dispatch 1024×1024 off-main-thread procedural bakes into the exact GPU
/// texture handles bound by the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureBinding {
    /// Slot 0 GPU texture id (`u_albedoMap`: sRGB albedo RGB + linear height A).
    pub albedo: TextureId,
    /// Slot 1 GPU texture id (`u_metalRoughMap`: packed R=Nx, G=Ny, B=Roughness, A=AO).
    pub surface: TextureId,
    /// Slot 2 GPU texture id (`u_normalMap`: fine detail R=dNx, G=dNy, B=dRough, A=dAO).
    pub detail: TextureId,
    /// Scanned CC0 asset id or procedural recipe backing this material.
    pub source: MaterialSource,
    /// Procedural fallback/target recipe.
    pub recipe: TextureRecipe,
    /// Deterministic procedural bake seed.
    pub seed: u64,
    /// Resolution already baked synchronously for the initial frame.
    pub initial_size: u32,
    /// Target resolution for off-main-thread procedural upgrade (typically `1024`).
    pub target_size: u32,
    /// Physical tile span in metres.
    pub tile_metres: f64,
    /// Maximum streamed tier resolution for this binding (`512`, `1024`, or `2048`).
    pub max_tier: u32,
}

fn push_u64_dec(out: &mut String, mut n: u64) {
    let mut buf = [0u8; 20];
    let mut len = 0usize;
    if n == 0 {
        out.push('0');
        return;
    }
    while n > 0 {
        buf[len] = b'0' + (n % 10) as u8;
        n /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        out.push(buf[len] as char);
    }
}

fn push_f64_3dp(out: &mut String, v: f64) {
    let clamped = if v.is_finite() && v > 0.0 { v } else { 0.0 };
    let millis = (clamped * 1000.0 + 0.5) as u64;
    push_u64_dec(out, millis / 1000);
    out.push('.');
    let frac = millis % 1000;
    out.push((b'0' + (frac / 100) as u8) as char);
    out.push((b'0' + ((frac / 10) % 10) as u8) as char);
    out.push((b'0' + (frac % 10) as u8) as char);
}

/// Serialises a slice of [`TextureBinding`]s into a compact JSON array for
/// browser WASM bridges (`flagship-bridge.js`, `house-bridge.js`).
/// Avoids `core::fmt::float` so WASM release bridges stay lean.
#[inline(never)]
pub fn format_texture_bindings_json(bindings: &[TextureBinding]) -> String {
    let mut out = String::from("[");
    for (i, b) in bindings.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"albedo\":");
        push_u64_dec(&mut out, u64::from(b.albedo.0));
        out.push_str(",\"surface\":");
        push_u64_dec(&mut out, u64::from(b.surface.0));
        out.push_str(",\"detail\":");
        push_u64_dec(&mut out, u64::from(b.detail.0));
        out.push_str(",\"scanned\":");
        match b.source {
            MaterialSource::Scanned(id) => {
                out.push('"');
                out.push_str(id);
                out.push('"');
            }
            MaterialSource::Procedural(_) => out.push_str("null"),
        }
        out.push_str(",\"recipe\":");
        push_u64_dec(&mut out, u64::from(b.recipe.code()));
        out.push_str(",\"recipeName\":\"");
        out.push_str(b.recipe.key_name());
        out.push_str("\",\"seed\":");
        push_u64_dec(&mut out, b.seed);
        out.push_str(",\"initialSize\":");
        push_u64_dec(&mut out, u64::from(b.initial_size));
        out.push_str(",\"targetSize\":");
        push_u64_dec(&mut out, u64::from(b.target_size));
        out.push_str(",\"tileMetres\":");
        push_f64_3dp(&mut out, b.tile_metres);
        out.push_str(",\"maxTier\":");
        push_u64_dec(&mut out, u64::from(b.max_tier));
        out.push('}');
    }
    out.push(']');
    out
}

/// Packs a [`MaterialMaps`] tile into three channel-packed GPU textures:
/// 1. `albedo_height` (`srgb: true`): RGB = sRGB albedo, A = linear height;
/// 2. `packed_surface` (`srgb: false`): R = Nx, G = Ny, B = Roughness, A = AO;
/// 3. `detail` (`srgb: false`, `detail_size × detail_size`): high-pass fine
///    detail `(dNx, dNy, dRough, dAO)` extracted from the baked normal & ORM maps.
pub fn pack_material_maps(maps: &MaterialMaps, detail_size: u32) -> (Texture, Texture, Texture) {
    let w = maps.albedo.width;
    let h = maps.albedo.height;
    let px_count = (w as usize) * (h as usize);
    let mut alb = vec![0u8; px_count * 4];
    let mut surf = vec![0u8; px_count * 4];

    for i in 0..px_count {
        let b = i * 4;
        alb[b] = maps.albedo.pixels[b];
        alb[b + 1] = maps.albedo.pixels[b + 1];
        alb[b + 2] = maps.albedo.pixels[b + 2];
        alb[b + 3] = maps.height.pixels[b];

        surf[b] = maps.normal.pixels[b]; // Nx
        surf[b + 1] = maps.normal.pixels[b + 1]; // Ny
        surf[b + 2] = maps.metal_rough.pixels[b + 1]; // Roughness (from ORM G)
        surf[b + 3] = maps.metal_rough.pixels[b]; // AO (from ORM R)
    }

    let dsz = detail_size.max(8).min(w.max(8));
    let mut det = vec![0u8; (dsz as usize) * (dsz as usize) * 4];
    let wi = w as i32;
    let hi = h as i32;
    let step = (w / dsz).max(1);
    for dy in 0..dsz {
        let sy = ((dy * step) % w.max(1)) as i32;
        for dx in 0..dsz {
            let sx = ((dx * step) % w.max(1)) as i32;
            let idx = ((sy as u32) * w + (sx as u32)) as usize * 4;
            // 5-tap cross neighbourhood mean for fast tile-wrapped high-pass detail.
            let mut avg = [0i32; 4];
            for (ox, oy) in [(0, 0), (-2, 0), (2, 0), (0, -2), (0, 2)] {
                let nx = (sx + ox).rem_euclid(wi) as u32;
                let ny = (sy + oy).rem_euclid(hi) as u32;
                let ni = (ny * w + nx) as usize * 4;
                avg[0] += i32::from(surf[ni]);
                avg[1] += i32::from(surf[ni + 1]);
                avg[2] += i32::from(surf[ni + 2]);
                avg[3] += i32::from(surf[ni + 3]);
            }
            let d = (dy * dsz + dx) as usize * 4;
            let dnx = ((i32::from(surf[idx]) - avg[0] / 5) * 2 + 128).clamp(0, 255) as u8;
            let dny = ((i32::from(surf[idx + 1]) - avg[1] / 5) * 2 + 128).clamp(0, 255) as u8;
            let dr = ((i32::from(surf[idx + 2]) - avg[2] / 5) * 2 + 128).clamp(0, 255) as u8;
            let da_diff = (i32::from(surf[idx + 3]) - avg[3] / 5).min(0);
            let da = (255 + da_diff).clamp(180, 255) as u8;
            det[d] = dnx;
            det[d + 1] = dny;
            det[d + 2] = dr;
            det[d + 3] = da;
        }
    }

    (
        Texture {
            width: w,
            height: h,
            pixels: alb,
            srgb: true,
        },
        Texture {
            width: w,
            height: h,
            pixels: surf,
            srgb: false,
        },
        Texture {
            width: dsz,
            height: dsz,
            pixels: det,
            srgb: false,
        },
    )
}

/// Toggles fine detail maps, stochastic anti-tiling, and macro variation across
/// every scene node while remembering each node's original settings in `saved`
/// so re-enabling restores them verbatim (used for before/after comparisons).
pub fn set_scene_surface_detail(
    nodes: &mut [Node],
    saved: &mut Vec<(f32, f32, u8)>,
    enabled: bool,
) {
    if !enabled {
        if saved.len() != nodes.len() {
            *saved = nodes
                .iter()
                .map(|n| {
                    (
                        n.material.maps.detail_strength,
                        n.material.maps.macro_variation,
                        n.material.maps.stochastic,
                    )
                })
                .collect();
        }
        for node in nodes.iter_mut() {
            node.material.maps.detail_strength = 0.0;
            node.material.maps.macro_variation = 0.0;
            node.material.maps.stochastic = 0;
        }
    } else if saved.len() == nodes.len() {
        for (node, &(ds, mv, st)) in nodes.iter_mut().zip(saved.iter()) {
            node.material.maps.detail_strength = ds;
            node.material.maps.macro_variation = mv;
            node.material.maps.stochastic = st;
        }
    }
}
