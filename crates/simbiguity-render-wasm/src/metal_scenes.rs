//! Metal Fresnel and thin-film interference showcase scenes for the materials
//! demo:
//!
//! - [`metals_scene`] (`PRESET_METALS = 12`): Gold, copper, silver and
//!   aluminium spheres using exact spectral conductor Fresnel LUTs, lit both
//!   head-on and at grazing angles.
//! - [`metal_temper_scene`] (`PRESET_TEMPER = 13`): interactive metal picker
//!   plus a 0–400 nm heat-tint / oxide film thickness slider on a polished
//!   sphere (bare steel → straw → bronze → purple → blue).
//! - [`thin_film_scene`] (`PRESET_THINFILM = 14`): soap bubble floating above
//!   an oil-on-water film, both with spatially varying Airy interference.
//! - [`brass_tarnish_scene`] (`PRESET_TARNISH = 15`): polished brass beside
//!   old brass carrying a thin oxide tarnish film.

use simbiguity_colour::metals::{
    BRASS_OXIDE_IOR, IRON_OXIDE_IOR, METALS, OIL_FILM_IOR, SOAP_FILM_IOR,
};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::{metal_fresnel_lut, thin_film_lut, ThinFilm};
use simbiguity_render::{catalog_material, Finish, LightSource, Look, Material, Mesh, Scene};

/// Preset `12`: Gold, copper, silver and aluminium spheres with exact spectral
/// conductor Fresnel LUTs.
pub const PRESET_METALS: u32 = 12;
/// Preset `13`: Interactive metal picker and 0–400 nm thin-film / temper slider.
pub const PRESET_TEMPER: u32 = 13;
/// Preset `14`: Soap bubble above an oil-on-water film with varying thickness.
pub const PRESET_THINFILM: u32 = 14;
/// Preset `15`: Polished brass vs old brass with a thin oxide film.
pub const PRESET_TARNISH: u32 = 15;

/// Default metal index in [`METALS`] for the temper scene (`4` = Iron / Steel).
pub const DEFAULT_METAL_INDEX: u32 = 4;
/// Default temper oxide film thickness in nanometres (`48 nm` = rich purple-blue).
pub const DEFAULT_FILM_THICKNESS_NM: f64 = 48.0;
/// Maximum thickness of the temper / metal-oxide slider, nanometres.
pub const TEMPER_MAX_THICKNESS_NM: f64 = 400.0;

/// Dark matte studio backdrop so metallic reflections and iridescence stand out.
fn dark_studio_room(ev100: f64, ambient_lux: f64) -> Scene {
    let mut s = Scene::new();
    s.ev100 = ev100;
    s.ambient_lux = ambient_lux;
    s.clear = [0.015, 0.016, 0.02, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let floor = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.75, 0.75, 0.80])
        .with_roughness(0.85);
    let wall = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.55, 0.55, 0.65])
        .with_roughness(0.92);
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.01, 0.5), Vec3::new(8.0, 0.02, 5.0)),
        floor,
    );
    s.add_node(
        slab,
        place(Vec3::new(0.0, 1.5, -1.2), Vec3::new(8.0, 3.0, 0.04)),
        wall,
    );
    s
}

/// Gold, copper, silver and aluminium spheres rendered with exact measured
/// complex refractive indices (`n + i·k`), lit both head-on and at grazing
/// angles to show the chromaticity shift toward white at the rim.
#[inline(never)]
pub fn metals_scene() -> Scene {
    let mut s = dark_studio_room(4.4, 24.0);
    let ball = s.add_mesh(Mesh::sphere(0.27, 32, 48));
    let bulb = s.add_mesh(Mesh::sphere(0.03, 12, 16));

    // Gold, Copper, Silver, Aluminium — matching the plan's showcase quartet.
    let quartet = [
        (&METALS[0], -0.90), // Gold (Au)
        (&METALS[2], -0.30), // Copper (Cu)
        (&METALS[1], 0.30),  // Silver (Ag)
        (&METALS[3], 0.90),  // Aluminium (Al)
    ];

    for (metal, x) in quartet {
        let lut = s.add_texture(metal_fresnel_lut(metal));
        let catalog_id = if metal.id == "iron" {
            "steel"
        } else {
            metal.id
        };
        let mat = catalog_material(catalog_id, Finish::Polished, 0.0, 0)
            .with_roughness(0.14)
            .with_optical_metal(metal.id, lut);
        s.add_node(ball, Mat4::translation(Vec3::new(x, 0.27, 0.0)), mat);
    }

    // Overhead key light + two strong grazing rim lights to reveal the
    // Fresnel angle shift on every sphere's silhouette.
    let lamps = [
        (Vec3::new(0.0, 1.35, 1.10), 1800.0, [1.0, 0.98, 0.95]),
        (Vec3::new(-1.85, 0.55, -0.35), 2200.0, [0.95, 0.97, 1.0]),
        (Vec3::new(1.85, 0.55, -0.35), 2200.0, [1.0, 0.95, 0.90]),
    ];
    for (pos, lumens, color) in lamps {
        s.lights.push(LightSource::Point {
            position: pos,
            lumens,
            range: f64::INFINITY,
            color,
        });
        s.add_node(
            bulb,
            Mat4::translation(pos),
            Material::unlit(color).with_emissive(1.0),
        );
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Interactive metal + thin-film temper scene: one large polished sphere of
/// `METALS[metal_idx]` coated with an oxide film (`n = 2.40`) of thickness
/// `thickness_nm` (`0..=400 nm`), beside a smaller bare reference sphere of the
/// same metal for instant comparison.
#[inline(never)]
pub fn metal_temper_scene(metal_idx: u32, thickness_nm: f64) -> Scene {
    let mut s = dark_studio_room(4.2, 28.0);
    let idx = (metal_idx as usize).min(METALS.len() - 1);
    let metal = &METALS[idx];
    let d = thickness_nm.clamp(0.0, TEMPER_MAX_THICKNESS_NM);

    let film = ThinFilm::over_metal(IRON_OXIDE_IOR, metal, TEMPER_MAX_THICKNESS_NM);
    let film_lut = s.add_texture(thin_film_lut(&film));
    let bare_lut = s.add_texture(metal_fresnel_lut(metal));
    let catalog_id = if metal.id == "iron" {
        "steel"
    } else {
        metal.id
    };

    let main_ball = s.add_mesh(Mesh::sphere(0.36, 36, 56));
    let ref_ball = s.add_mesh(Mesh::sphere(0.20, 28, 40));
    let bulb = s.add_mesh(Mesh::sphere(0.032, 12, 16));

    // Main sphere: coated with the interactive thin film (node index 2).
    let mut coated = catalog_material(catalog_id, Finish::Polished, 0.0, 0)
        .with_roughness(0.14)
        .with_thin_film(
            film_lut,
            d as f32,
            IRON_OXIDE_IOR as f32,
            TEMPER_MAX_THICKNESS_NM as f32,
        );
    coated.optical_metal = Some(metal.id);
    s.add_node(
        main_ball,
        Mat4::translation(Vec3::new(-0.18, 0.36, 0.0)),
        coated,
    );

    // Smaller bare reference sphere on the right (0 nm oxide).
    let bare = catalog_material(catalog_id, Finish::Polished, 0.0, 0)
        .with_roughness(0.14)
        .with_optical_metal(metal.id, bare_lut);
    s.add_node(
        ref_ball,
        Mat4::translation(Vec3::new(0.56, 0.20, 0.12)),
        bare,
    );

    let lamps = [
        (Vec3::new(-0.25, 1.30, 1.05), 1800.0, [1.0, 0.99, 0.97]),
        (Vec3::new(1.25, 0.85, 0.85), 1200.0, [0.95, 0.98, 1.0]),
        (Vec3::new(-1.35, 0.55, -0.35), 1400.0, [1.0, 0.96, 0.92]),
    ];
    for (pos, lumens, color) in lamps {
        s.lights.push(LightSource::Point {
            position: pos,
            lumens,
            range: f64::INFINITY,
            color,
        });
        s.add_node(
            bulb,
            Mat4::translation(pos),
            Material::unlit(color).with_emissive(1.0),
        );
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Soap bubble floating above a dark oil-on-water puddle, both shaded with
/// Airy thin-film LUTs whose thickness varies smoothly across each surface.
#[inline(never)]
pub fn thin_film_scene() -> Scene {
    let mut s = dark_studio_room(3.6, 42.0);
    let bubble_mesh = s.add_mesh(Mesh::sphere(0.32, 40, 64));
    let puddle_mesh = s.add_mesh(Mesh::cylinder(0.88, 0.015, 64));
    let bulb = s.add_mesh(Mesh::sphere(0.03, 12, 16));

    let soap = ThinFilm::soap_bubble();
    let oil = ThinFilm::oil_on_water();
    let soap_lut = s.add_texture(thin_film_lut(&soap));
    let oil_lut = s.add_texture(thin_film_lut(&oil));

    // Oil-on-water pool on the floor.
    let oil_mat = catalog_material("water", Finish::Raw, 0.0, 1)
        .with_transmission(0.0)
        .with_tint([0.02, 0.02, 0.03])
        .with_roughness(0.06)
        .with_metallic(1.0)
        .with_ior(1.333)
        .with_thin_film(
            oil_lut,
            300.0,
            OIL_FILM_IOR as f32,
            oil.max_thickness_nm as f32,
        )
        .with_film_variation(250.0);
    s.add_node(
        puddle_mesh,
        Mat4::translation(Vec3::new(0.0, 0.012, 0.05)),
        oil_mat,
    );

    // Translucent iridescent soap bubble hovering above the pool.
    let soap_mat = catalog_material("soap", Finish::Raw, 0.0, 2)
        .with_tint([0.0, 0.0, 0.0])
        .with_roughness(0.05)
        .with_metallic(1.0)
        .with_ior(1.0)
        .with_alpha(0.74)
        .with_thin_film(
            soap_lut,
            340.0,
            SOAP_FILM_IOR as f32,
            soap.max_thickness_nm as f32,
        )
        .with_film_variation(240.0);
    s.add_node(
        bubble_mesh,
        Mat4::translation(Vec3::new(0.0, 0.42, 0.05)),
        soap_mat,
    );

    let lamps = [
        (Vec3::new(-0.85, 1.25, 1.05), 1600.0, [1.0, 0.99, 0.98]),
        (Vec3::new(0.95, 1.15, 0.95), 1500.0, [0.96, 0.98, 1.0]),
        (Vec3::new(0.0, 0.70, -0.85), 1200.0, [1.0, 0.98, 0.95]),
    ];
    for (pos, lumens, color) in lamps {
        s.lights.push(LightSource::Point {
            position: pos,
            lumens,
            range: f64::INFINITY,
            color,
        });
        s.add_node(
            bulb,
            Mat4::translation(pos),
            Material::unlit(color).with_emissive(1.0),
        );
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Polished brass (left, bare brass Fresnel LUT) beside old brass (right,
/// coated with a 34 nm Cu₂O oxide tarnish film).
#[inline(never)]
pub fn brass_tarnish_scene() -> Scene {
    let mut s = dark_studio_room(4.3, 24.0);
    let ball = s.add_mesh(Mesh::sphere(0.34, 36, 56));
    let bulb = s.add_mesh(Mesh::sphere(0.032, 12, 16));

    let brass = &METALS[5];
    let bare_lut = s.add_texture(metal_fresnel_lut(brass));
    let tarnish = ThinFilm::brass_tarnish();
    let tarnish_lut = s.add_texture(thin_film_lut(&tarnish));

    let polished = catalog_material("brass", Finish::Polished, 0.0, 0)
        .with_roughness(0.14)
        .with_optical_metal("brass", bare_lut);
    let mut old_brass = catalog_material("brass", Finish::Raw, 0.0, 0)
        .with_roughness(0.24)
        .with_thin_film(
            tarnish_lut,
            34.0,
            BRASS_OXIDE_IOR as f32,
            tarnish.max_thickness_nm as f32,
        );
    old_brass.optical_metal = Some("brass");

    s.add_node(
        ball,
        Mat4::translation(Vec3::new(-0.54, 0.34, 0.0)),
        polished,
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(0.54, 0.34, 0.0)),
        old_brass,
    );

    let lamps = [
        (Vec3::new(0.0, 1.30, 1.05), 1800.0, [1.0, 0.97, 0.92]),
        (Vec3::new(-1.35, 0.70, 0.20), 1100.0, [0.96, 0.98, 1.0]),
        (Vec3::new(1.35, 0.70, 0.20), 1100.0, [1.0, 0.94, 0.86]),
    ];
    for (pos, lumens, color) in lamps {
        s.lights.push(LightSource::Point {
            position: pos,
            lumens,
            range: f64::INFINITY,
            color,
        });
        s.add_node(
            bulb,
            Mat4::translation(pos),
            Material::unlit(color).with_emissive(1.0),
        );
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The metals quartet scene builds gold, copper, silver and aluminium
    /// spheres, each wired to its own 64x1 spectral conductor Fresnel LUT.
    #[test]
    fn metals_scene_wires_four_spectral_metal_luts() {
        let s = metals_scene();
        assert_eq!(s.textures.len(), 4);
        let ids: std::vec::Vec<&str> = s
            .nodes
            .iter()
            .filter_map(|n| n.material.optical_metal)
            .collect();
        assert_eq!(ids, ["gold", "copper", "silver", "aluminium"]);
        assert_eq!(
            s.nodes
                .iter()
                .filter(|n| n.material.fresnel_lut.is_some())
                .count(),
            4
        );
    }

    /// The temper scene clamps thickness into 0..=400 nm and binds a 2D
    /// thin-film LUT alongside a bare metal reference sphere.
    #[test]
    fn metal_temper_scene_clamps_thickness_and_binds_film_lut() {
        let s = metal_temper_scene(4, 52.0);
        assert_eq!(s.textures.len(), 2);
        let coated = s
            .nodes
            .iter()
            .find(|n| n.material.film_thickness_nm > 0.0)
            .expect("coated temper sphere");
        assert!((coated.material.film_thickness_nm - 52.0).abs() < 1e-4);
        assert_eq!(coated.material.optical_metal, Some("iron"));

        let clamped = metal_temper_scene(99, 900.0);
        let coated_hi = clamped
            .nodes
            .iter()
            .find(|n| n.material.film_thickness_nm > 0.0)
            .expect("clamped sphere");
        assert!((coated_hi.material.film_thickness_nm - 400.0).abs() < 1e-4);
    }

    /// Thin-film and brass tarnish showcase scenes both attach valid Airy LUTs.
    #[test]
    fn thin_film_and_tarnish_scenes_attach_airy_luts() {
        let tf = thin_film_scene();
        assert_eq!(tf.textures.len(), 2);
        assert_eq!(
            tf.nodes
                .iter()
                .filter(|n| n.material.film_variation_nm > 0.0)
                .count(),
            2
        );

        let tr = brass_tarnish_scene();
        assert_eq!(tr.textures.len(), 2);
        assert_eq!(
            tr.nodes
                .iter()
                .filter(|n| n.material.optical_metal == Some("brass"))
                .count(),
            2
        );
    }
}
