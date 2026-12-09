//! The material library demo's scenes, built from procedural textures.
//!
//! - **Gallery**: the corner of an old room. Worn oak floorboards, a damask
//!   wallpapered wall, a plaster wall, and four spheres (oak, walnut, new
//!   brass, tarnished brass) under one moving bulb.
//! - **Normals**: the same material twice, side by side: the left panel
//!   with its normal map, the right without. As the bulb circles, only the
//!   left one shows its grooves and trowel marks.
//! - **Seeds**: oak from two different seeds. Same species, same rules,
//!   different grain.
//!
//! Every texture is baked from a seed by `simbiguity-texture`, so the scene
//! is bit-identical on every machine.

use std::vec::Vec;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Maps, Material, Mesh, MeshId, NodeId, Scene,
    Texture, TextureId,
};
use simbiguity_texture::weathering::Environment;
use simbiguity_texture::{MaterialMaps, Preset, TextureError};

use crate::aging_scene::{build_aging_scene, build_parallax_scene, AgingConfig, AgingFocus};

/// The bulb's flux, lumens (a 60 W tungsten bulb).
pub const BULB_LUMENS: f64 = 800.0;
/// The comparison lamp's flux, lumens: it sits 12 cm from the panels.
pub const PANEL_LUMENS: f64 = 60.0;
/// Tungsten's warm white.
pub const TUNGSTEN: [f32; 3] = [1.0, 0.8, 0.58];
/// Camera exposure, EV₁₀₀ (a dim room).
pub const EV100: f64 = 4.0;
/// Light bounced around the room, lux.
pub const AMBIENT_LUX: f64 = 6.0;
/// Side of a comparison panel, metres.
pub const PANEL: f64 = 0.5;
/// Radius of a gallery sphere, metres.
pub const BALL: f64 = 0.22;

/// What the demo shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    /// The room corner with every material.
    Gallery,
    /// One material with and without its normal map.
    Normals(Preset),
    /// Oak from `seed` beside oak from `seed + 1`.
    Seeds,
    /// Aging and weathering showcase: oak armchair, brass lamp, cast-iron pan
    /// and dusty shelf driven by age (0..100 yr) and environment.
    Aging(AgingConfig),
    /// Marble and granite tiles with parallax occlusion mapping on recessed
    /// mortar grout, plus slate, leather, linen, brushed steel and rust.
    Parallax,
}

impl Mode {
    /// `0` gallery, `1` normals (of `material`), `2` seeds, `3` aging,
    /// `4` parallax; unknown ids → gallery.
    pub fn from_ids(mode: u32, material: u32) -> Mode {
        match mode {
            1 => Mode::Normals(Preset::from_id(material).unwrap_or(Preset::Plaster)),
            2 => Mode::Seeds,
            3 => Mode::Aging(AgingConfig::default()),
            4 => Mode::Parallax,
            _ => Mode::Gallery,
        }
    }

    /// Like [`Mode::from_ids`], carrying `age_years`, `environment` and
    /// `focus` into [`Mode::Aging`].
    pub fn from_weathered_ids(
        mode: u32,
        material: u32,
        age_years: f64,
        environment: u32,
        focus: u32,
    ) -> Mode {
        match mode {
            3 => Mode::Aging(AgingConfig {
                age_years: if age_years.is_finite() {
                    age_years.clamp(0.0, 100.0)
                } else {
                    0.0
                },
                env: Environment::from_id(environment),
                focus: AgingFocus::from_id(focus),
            }),
            _ => Mode::from_ids(mode, material),
        }
    }
}

/// A material baked into three scene textures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Baked {
    /// Which preset.
    pub preset: Preset,
    /// The seed it was baked from.
    pub seed: u64,
    /// Albedo, metal/rough and normal textures.
    pub maps: Maps,
    /// Metres of surface one tile covers.
    pub tile_metres: f64,
    /// [`simbiguity_texture::Image::hash`] of the albedo map.
    pub albedo_hash: u64,
}

/// A built gallery scene and the handles the view moves each frame.
#[derive(Debug, Clone)]
pub struct GalleryScene {
    /// The scene.
    pub scene: Scene,
    /// What it shows.
    pub mode: Mode,
    /// The baked materials, in the order they were added.
    pub baked: Vec<Baked>,
    /// The little sphere marking the bulb.
    pub bulb: NodeId,
}

fn texture(img: &simbiguity_texture::Image, srgb: bool) -> Texture {
    Texture {
        width: img.width,
        height: img.height,
        pixels: img.pixels.clone(),
        srgb,
    }
}

/// Bakes `preset` from `seed` at `size` and registers its three textures.
pub fn bake(s: &mut Scene, preset: Preset, seed: u64, size: u32) -> Result<Baked, TextureError> {
    let m: MaterialMaps = preset.bake(seed, size)?;
    let albedo: TextureId = s.add_texture(texture(&m.albedo, true));
    let metal_rough = s.add_texture(texture(&m.metal_rough, false));
    let normal = s.add_texture(texture(&m.normal, false));
    Ok(Baked {
        preset,
        seed,
        maps: Maps {
            albedo: Some(albedo),
            metal_rough: Some(metal_rough),
            normal: Some(normal),
            ..Maps::NONE
        },
        tile_metres: m.tile_metres,
        albedo_hash: m.albedo.hash(),
    })
}

/// A white PBR material reading `b`'s maps, repeated so one tile covers
/// `tile_metres` on a face `w × h` metres wide.
pub fn textured(b: &Baked, w: f64, h: f64) -> Material {
    let metal = match b.preset {
        Preset::Brass | Preset::TarnishedBrass | Preset::BrushedSteel | Preset::Rust => 1.0,
        _ => 0.0,
    };
    Material::textured(
        Maps {
            uv_scale: [(w / b.tile_metres) as f32, (h / b.tile_metres) as f32],
            ..b.maps
        },
        1.0,
        metal,
    )
}

/// Builds the scene for `mode`, baking textures at `size × size` from `seed`.
pub fn gallery_scene(mode: Mode, seed: u64, size: u32) -> Result<GalleryScene, TextureError> {
    if let Mode::Aging(cfg) = mode {
        let (scene, baked, bulb) = build_aging_scene(cfg, seed, size)?;
        let mut g = GalleryScene {
            scene,
            mode,
            baked,
            bulb,
        };
        g.set_time(0.0);
        return Ok(g);
    }
    if matches!(mode, Mode::Parallax) {
        let (scene, baked, bulb) = build_parallax_scene(seed, size)?;
        let mut g = GalleryScene {
            scene,
            mode,
            baked,
            bulb,
        };
        g.set_time(0.0);
        return Ok(g);
    }
    let mut s = Scene::new();
    s.ev100 = EV100;
    s.ambient_lux = AMBIENT_LUX;
    s.clear = [0.015, 0.015, 0.02, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(BALL, 48, 64));
    let bulb_mesh = s.add_mesh(Mesh::sphere(0.03, 12, 16));
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);
    let mut baked = Vec::new();
    match mode {
        Mode::Gallery => {
            let floor = bake(&mut s, Preset::Floorboards, seed, size)?;
            let damask = bake(&mut s, Preset::Damask, seed, size)?;
            let plaster = bake(&mut s, Preset::Plaster, seed, size)?;
            // Floor 4 × 4 m, back wall (damask) 4 × 2.6 m, left wall (plaster).
            s.add_node(
                slab,
                place(Vec3::new(0.0, -0.025, 0.0), Vec3::new(4.0, 0.05, 4.0)),
                textured(&floor, 4.0, 4.0),
            );
            s.add_node(
                slab,
                place(Vec3::new(0.0, 1.3, -2.0), Vec3::new(4.0, 2.6, 0.05)),
                textured(&damask, 4.0, 2.6),
            );
            s.add_node(
                slab,
                place(Vec3::new(-2.0, 1.3, 0.0), Vec3::new(0.05, 2.6, 4.0)),
                textured(&plaster, 4.0, 2.6),
            );
            baked.extend([floor, damask, plaster]);
            let balls = [
                Preset::Oak,
                Preset::Walnut,
                Preset::Brass,
                Preset::TarnishedBrass,
            ];
            // A sphere's UVs wrap its circumference once (u) and pole to pole (v).
            let (around, over) = (core::f64::consts::TAU * BALL, core::f64::consts::PI * BALL);
            for (i, p) in balls.into_iter().enumerate() {
                let b = bake(&mut s, p, seed, size)?;
                let x = -0.9 + 0.6 * i as f64;
                s.add_node(
                    ball,
                    Mat4::translation(Vec3::new(x, BALL, -0.6)),
                    textured(&b, around, over),
                );
                baked.push(b);
            }
        }
        Mode::Normals(p) => {
            let b = bake(&mut s, p, seed, size)?;
            let with = textured(&b, PANEL, PANEL);
            let mut without = with;
            without.maps.normal_strength = 0.0;
            panels(&mut s, slab, with, without);
            baked.push(b);
        }
        Mode::Seeds => {
            let a = bake(&mut s, Preset::Oak, seed, size)?;
            let b = bake(&mut s, Preset::Oak, seed.wrapping_add(1), size)?;
            panels(
                &mut s,
                slab,
                textured(&a, PANEL, PANEL),
                textured(&b, PANEL, PANEL),
            );
            baked.extend([a, b]);
        }
        Mode::Aging(_) | Mode::Parallax => {}
    }
    let bulb = s.add_node(
        bulb_mesh,
        Mat4::IDENTITY,
        Material::unlit(TUNGSTEN).with_emissive(1.0),
    );
    s.lights.push(LightSource::Point {
        position: Vec3::ZERO,
        lumens: GalleryScene::lumens(mode),
        range: f64::INFINITY,
        color: TUNGSTEN,
    });
    Look::realistic().apply_to_scene(&mut s);
    let mut g = GalleryScene {
        scene: s,
        mode,
        baked,
        bulb,
    };
    g.set_time(0.0);
    Ok(g)
}

/// Two panels facing +z, left and right of the origin, on a dark backing.
fn panels(s: &mut Scene, slab: MeshId, left: Material, right: Material) {
    let gap = 0.06;
    let x = 0.5 * (PANEL + gap);
    let size = Vec3::new(PANEL, PANEL, 0.02);
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(-x, 0.0, 0.0)) * Mat4::scale(size),
        left,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(x, 0.0, 0.0)) * Mat4::scale(size),
        right,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 0.0, -0.05)) * Mat4::scale(Vec3::new(3.0, 2.0, 0.02)),
        catalog_material("slate", Finish::Raw, 0.0, 0)
            .with_tint([0.35, 0.35, 0.38])
            .with_roughness(0.9),
    );
}

impl GalleryScene {
    /// Where the bulb is `t` seconds into its loop: a slow circle above
    /// the floor in the gallery; in the comparisons, a sweep up and down the
    /// gap between the two panels, close to their faces, so both get the
    /// same grazing light (a grazing light shows bumps best).
    pub fn bulb_at(&self, t: f64) -> Vec3 {
        // simbiguity's own sin/cos, so the bulb is in the same place on every machine.
        let (s, c) = float::sin_cos(0.6 * t);
        match self.mode {
            Mode::Gallery => Vec3::new(1.1 * s, 1.25, -0.2 + 0.7 * c),
            Mode::Aging(_) => Vec3::new(0.85 * s, 1.32, 0.75 + 0.35 * c),
            Mode::Parallax => Vec3::new(0.55 * s, 0.52, 0.45 + 0.25 * c),
            _ => Vec3::new(0.0, 0.4 * c, 0.12),
        }
    }

    /// The bulb's flux: a 60 W bulb lights the room; a candle-bright
    /// 60 lm lamp lights the panels it sits a hand's breadth from.
    pub fn lumens(mode: Mode) -> f64 {
        match mode {
            Mode::Gallery => BULB_LUMENS,
            _ => PANEL_LUMENS,
        }
    }

    /// Moves the bulb (light and marker) to its position at `t` seconds.
    pub fn set_time(&mut self, t: f64) {
        let at = self.bulb_at(t);
        if let Some(LightSource::Point { position, .. }) = self.scene.lights.first_mut() {
            *position = at;
        }
        self.scene.node_mut(self.bulb).transform = Mat4::translation(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(mode: Mode) -> GalleryScene {
        match gallery_scene(mode, 1, 16) {
            Ok(g) => g,
            Err(e) => panic!("{e:?}"),
        }
    }

    /// The bridge's numbers pick the view: 0 gallery, 1 normals of the
    /// named preset (plaster if the id is unknown), 2 seeds, and anything
    /// else falls back to the gallery rather than failing.
    #[test]
    fn mode_ids_pick_the_view() {
        assert_eq!(Mode::from_ids(0, 4), Mode::Gallery);
        assert_eq!(Mode::from_ids(1, 2), Mode::Normals(Preset::Floorboards));
        assert_eq!(Mode::from_ids(1, 99), Mode::Normals(Preset::Plaster));
        assert_eq!(Mode::from_ids(2, 0), Mode::Seeds);
        assert_eq!(Mode::from_ids(4, 0), Mode::Parallax);
        assert_eq!(Mode::from_ids(9, 0), Mode::Gallery);
        assert_eq!(
            Mode::from_weathered_ids(3, 0, 50.0, 1, 3),
            Mode::Aging(AgingConfig {
                age_years: 50.0,
                env: Environment::DampCellar,
                focus: AgingFocus::Pan,
            })
        );
        assert_eq!(
            Mode::from_weathered_ids(3, 0, f64::NAN, 9, 9),
            Mode::Aging(AgingConfig {
                age_years: 0.0,
                env: Environment::DryRoom,
                focus: AgingFocus::All,
            })
        );
        assert_eq!(Mode::from_weathered_ids(4, 7, 10.0, 0, 0), Mode::Parallax);
    }

    /// The gallery bakes seven materials (floor, damask, plaster and four
    /// spheres), three textures each: 21 textures. The comparison views
    /// bake one and two materials.
    #[test]
    fn each_view_bakes_its_materials() {
        assert_eq!(build(Mode::Gallery).scene.textures.len(), 21);
        assert_eq!(build(Mode::Normals(Preset::Brass)).scene.textures.len(), 3);
        let seeds = build(Mode::Seeds);
        assert_eq!(seeds.scene.textures.len(), 6);
        assert_eq!((seeds.baked[0].seed, seeds.baked[1].seed), (1, 2));
        assert_ne!(seeds.baked[0].albedo_hash, seeds.baked[1].albedo_hash);
    }

    /// In the normals view the two panels are the same material, except
    /// the right one ignores its normal map (strength 0): the only
    /// difference between them is the one the demo is about.
    #[test]
    fn normals_view_differs_only_in_normal_strength() {
        let g = build(Mode::Normals(Preset::Plaster));
        let (left, right) = (g.scene.nodes[0].material, g.scene.nodes[1].material);
        assert_eq!(left.maps.normal_strength, 1.0);
        assert_eq!(right.maps.normal_strength, 0.0);
        let mut same = right;
        same.maps.normal_strength = 1.0;
        assert_eq!(left, same);
    }

    /// A 4 m floor with a 2 m floorboard tile repeats the tile twice each
    /// way; metals are metallic, wood is not.
    #[test]
    fn textured_repeats_tiles_by_size() {
        let mut s = Scene::new();
        let Ok(floor) = bake(&mut s, Preset::Floorboards, 1, 8) else {
            panic!("bake failed")
        };
        let m = textured(&floor, 4.0, 4.0);
        assert_eq!(m.maps.uv_scale, [2.0, 2.0]);
        assert_eq!(m.metallic, 0.0);
        let Ok(brass) = bake(&mut s, Preset::Brass, 1, 8) else {
            panic!("bake failed")
        };
        assert_eq!(textured(&brass, 1.0, 1.0).metallic, 1.0);
        assert_eq!(brass.maps.albedo, Some(TextureId(3)));
        assert!(s.textures[3].srgb && !s.textures[4].srgb && !s.textures[5].srgb);
    }

    /// The bulb moves light and marker together: after `set_time` both sit
    /// at `bulb_at(t)`. In the gallery it circles at 1.25 m; at t = 0 it is
    /// at (0, 1.25, −0.2 + 0.7) = (0, 1.25, 0.5) since sin 0 = 0 and
    /// cos 0 = 1 (to rounding: −0.2 + 0.7 is 0.49999999999999994 in f64).
    #[test]
    fn set_time_moves_light_and_marker() {
        let mut g = build(Mode::Gallery);
        let start = g.bulb_at(0.0);
        assert_eq!((start.x, start.y), (0.0, 1.25));
        assert!((start.z - 0.5).abs() < 1e-12);
        g.set_time(2.0);
        let at = g.bulb_at(2.0);
        assert!(matches!(
            g.scene.lights[0],
            LightSource::Point { position, .. } if position == at
        ));
        assert_eq!(g.scene.node(g.bulb).transform, Mat4::translation(at));
        assert_eq!(GalleryScene::lumens(Mode::Gallery), BULB_LUMENS);
        assert_eq!(GalleryScene::lumens(Mode::Seeds), PANEL_LUMENS);
    }
}
