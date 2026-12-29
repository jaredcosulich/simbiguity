//! Measured subsurface scattering showcase scenes for the materials demo:
//!
//! - [`marble_bust_scene`] (`PRESET_MARBLE = 16`): a classical marble bust
//!   under an angled spotlight — chalky plain diffuse on the left vs measured
//!   Jensen et al. (2001) subsurface-scattered marble on the right.
//! - [`candle_scene`] (`PRESET_CANDLE = 17`): a lit beeswax/paraffin candle
//!   whose flame illuminates the wax sides from inside, paired with translucent
//!   jade and bar soap on a dark studio table.
//! - [`backlit_skin_scene`] (`PRESET_BACKLIT = 18`): a thin sculpted hand and
//!   ear rim back-lit by a warm lamp behind them, showing crimson-red
//!   thickness-dependent transmission through human skin (Jensen 2001 / Donner
//!   & Jensen).
//! - [`milk_vs_water_scene`] (`PRESET_MILK = 19`): a glass of clear refractive
//!   water beside an identical glass of measured whole milk (Jensen 2001),
//!   comparing transparent Snell refraction against creamy subsurface glow.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Material, Mesh, Scene};

use crate::metal_scenes::add_point_lamps;
use crate::surface_weather_scenes::{
    add_at, add_cyl, add_placed, add_sphere, add_spot_light, build_studio_room, cat_glass, cat_raw,
    cat_raw_tinted,
};

/// Preset `16`: Marble bust under a spotlight (diffuse chalky vs measured SSS).
pub const PRESET_MARBLE: u32 = 16;
/// Preset `17`: Lit candle with glowing wax sides (plus jade and soap).
pub const PRESET_CANDLE: u32 = 17;
/// Preset `18`: Back-lit hand and ear silhouette (thin skin transmission).
pub const PRESET_BACKLIT: u32 = 18;
/// Preset `19`: Glass of clear water beside a glass of creamy whole milk.
pub const PRESET_MILK: u32 = 19;

/// Dark studio room with filmic tone-mapping so subsurface glow and soft
/// shadow terminators read clearly without clipping.
fn sss_studio(ev100: f64, ambient_lux: f64) -> Scene {
    build_studio_room(
        ev100,
        ambient_lux,
        [0.012, 0.013, 0.016, 1.0],
        cat_raw_tinted("slate", 0.85, [0.55, 0.52, 0.50]),
        cat_raw_tinted("slate", 0.92, [0.40, 0.42, 0.48]),
        -1.2,
    )
}

struct SssSpec {
    id: &'static str,
    rough: f32,
    ior: f32,
    mfp: [f32; 3],
    albedo: [f32; 3],
    aniso: f32,
    scale: f32,
}

const SSS_SPECS: [SssSpec; 6] = [
    SssSpec {
        id: "marble",
        rough: 0.24,
        ior: 1.572,
        mfp: [0.00851, 0.00556, 0.00395],
        albedo: [0.99904, 0.99844, 0.99764],
        aniso: 0.0,
        scale: 1.6,
    },
    SssSpec {
        id: "candle-wax",
        rough: 0.30,
        ior: 1.44,
        mfp: [0.0140, 0.0072, 0.0028],
        albedo: [0.9975, 0.9920, 0.9620],
        aniso: 0.65,
        scale: 1.6,
    },
    SssSpec {
        id: "skin",
        rough: 0.38,
        ior: 1.40,
        mfp: [0.00367, 0.00137, 0.00068],
        albedo: [0.95855, 0.83810, 0.67785],
        aniso: 0.80,
        scale: 2.4,
    },
    SssSpec {
        id: "milk",
        rough: 0.06,
        ior: 1.35,
        mfp: [0.01090, 0.00658, 0.00251],
        albedo: [0.99957, 0.99925, 0.99630],
        aniso: 0.75,
        scale: 1.8,
    },
    SssSpec {
        id: "jade",
        rough: 0.16,
        ior: 1.61,
        mfp: [0.0032, 0.0095, 0.0024],
        albedo: [0.890, 0.991, 0.860],
        aniso: 0.30,
        scale: 1.8,
    },
    SssSpec {
        id: "soap",
        rough: 0.26,
        ior: 1.45,
        mfp: [0.0092, 0.0074, 0.0052],
        albedo: [0.9965, 0.9945, 0.9890],
        aniso: 0.55,
        scale: 1.5,
    },
];

#[inline(never)]
fn sss_preset(idx: usize) -> Material {
    let s = &SSS_SPECS[idx];
    let mut m = cat_raw(s.id, s.rough);
    m.ior = s.ior;
    m.subsurface = simbiguity_render::Subsurface {
        mfp: s.mfp,
        single_scatter_albedo: s.albedo,
        g: s.aniso,
        scale: s.scale,
    };
    m
}

fn with_thick(mut m: Material, t: f32) -> Material {
    m.thickness = t;
    m
}

/// Measured Jensen et al. (2001) Carrara marble subsurface material.
fn marble_sss() -> Material {
    sss_preset(0)
}

/// Measured paraffin/beeswax candle subsurface material.
fn wax_sss() -> Material {
    sss_preset(1)
}

/// Measured Jensen et al. (2001) / Donner & Jensen human skin material.
fn skin_sss() -> Material {
    sss_preset(2)
}

/// Measured Jensen et al. (2001) whole milk material.
fn milk_sss() -> Material {
    sss_preset(3)
}

/// Translucent nephrite jade material.
fn jade_sss() -> Material {
    sss_preset(4)
}

/// Translucent castile / glycerine soap material.
fn soap_sss() -> Material {
    sss_preset(5)
}

#[inline(never)]
fn capsule_mesh(radius: f64, length: f64, segments: u32) -> Mesh {
    let half = length * 0.5;
    let mut prof = [[0.0; 2]; 10];
    for i in 0..5 {
        let a = -core::f64::consts::FRAC_PI_2 + (i as f64) * (core::f64::consts::FRAC_PI_2 / 4.0);
        let (s, c) = simbiguity_math::float::sin_cos(a);
        prof[i] = [radius * c.max(0.0), -half + radius * s];
        prof[9 - i] = [radius * c.max(0.0), half - radius * s];
    }
    Mesh::from_trimesh(&simbiguity_geometry::TriMesh::lathe(&prof, segments))
}

/// Adds a classical sculpted bust (pedestal, shoulders, neck, head, nose ridge
/// and ear rims) centred at `x` with `mat`.
#[inline(never)]
fn add_bust(s: &mut Scene, x: f64, mat: Material) {
    let pedestal = add_cyl(s, 0.14, 0.08, 36);
    let torso = add_sphere(s, 0.19, 28, 40);
    let neck = add_cyl(s, 0.065, 0.13, 28);
    let head = add_sphere(s, 0.145, 32, 48);
    let nose = s.add_mesh(capsule_mesh(0.022, 0.045, 16));
    let ear = add_sphere(s, 0.036, 16, 24);
    let dark_plinth = cat_raw("slate", 0.55);

    const PARTS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, 0.04, 0.0], [1.0, 1.0, 1.0], 0, 0),
        ([0.0, 0.21, 0.0], [1.25, 0.75, 0.72], 1, 1),
        ([0.0, 0.36, 0.01], [1.0, 1.0, 1.0], 2, 1),
        ([0.0, 0.50, 0.02], [0.86, 1.12, 0.96], 3, 1),
        ([-0.125, 0.495, 0.015], [0.32, 1.15, 0.65], 4, 1),
        ([0.125, 0.495, 0.015], [0.32, 1.15, 0.65], 4, 1),
    ];
    add_placed(
        s,
        &[pedestal, torso, neck, head, ear],
        &[dark_plinth, mat],
        Vec3::new(x, 0.0, 0.0),
        PARTS,
    );
    // Thin nose bridge (catches warm subsurface scatter & grazing light)
    s.add_node(
        nose,
        Mat4::translation(Vec3::new(x, 0.495, 0.152))
            * crate::surface_weather_scenes::rot_axis(Vec3::X, 0.16),
        mat,
    );
}

/// Marble bust under a dramatic angled spotlight: plain chalky diffuse marble
/// on the left beside measured subsurface-scattered marble on the right so the
/// warm, soft shadow terminator stands out immediately.
#[inline(never)]
pub fn marble_bust_scene() -> Scene {
    let mut s = sss_studio(4.7, 6.0);
    let mut chalky = cat_raw("marble", 0.24);
    chalky.ior = 1.572;
    chalky.subsurface = simbiguity_render::Subsurface::NONE;
    let marble = marble_sss();

    add_bust(&mut s, -0.44, chalky);
    add_bust(&mut s, 0.44, marble);

    // Matching angled warm spotlights (one per bust, identical offset) so the
    // ONLY visual difference between left and right is diffuse chalk vs SSS.
    let bulb = add_sphere(&mut s, 0.028, 12, 16);
    for bx in [-0.44, 0.44] {
        let spot_pos = Vec3::new(bx + 0.95, 1.10, 0.35);
        let spot_dir = (Vec3::new(bx, 0.42, 0.0) - spot_pos)
            .normalize()
            .unwrap_or(-Vec3::Y);
        add_spot_light(
            &mut s,
            spot_pos,
            spot_dir,
            2600.0,
            16.0,
            36.0,
            [1.0, 0.92, 0.80],
        );
        add_at(
            &mut s,
            bulb,
            spot_pos,
            crate::surface_weather_scenes::unlit_glow([1.0, 0.94, 0.82]),
        );
    }
    // Symmetric warm rim light behind both busts so thin ears & edges glow on
    // the SSS bust while remaining dark chalk on the plain diffuse bust.
    crate::surface_weather_scenes::add_point_light(
        &mut s,
        Vec3::new(0.0, 0.62, -0.78),
        1200.0,
        f64::INFINITY,
        [1.0, 0.80, 0.58],
    );
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    s
}

/// Lit beeswax candle whose flame illuminates the wax sides from inside,
/// accompanied by a translucent nephrite jade stone and a bar of castile soap.
#[inline(never)]
pub fn candle_scene() -> Scene {
    let mut s = sss_studio(2.6, 4.0);
    let wax = wax_sss();
    let jade = jade_sss();
    let soap = soap_sss();

    let holder = add_cyl(&mut s, 0.16, 0.025, 40);
    let pillar = add_cyl(&mut s, 0.115, 0.36, 48);
    let rim_ring = add_sphere(&mut s, 0.115, 24, 40);
    let wick = add_cyl(&mut s, 0.004, 0.045, 12);
    let flame_outer = add_sphere(&mut s, 0.022, 16, 24);
    let flame_core = add_sphere(&mut s, 0.011, 12, 16);
    let pebble = add_sphere(&mut s, 0.095, 28, 40);
    let soap_bar = s.add_mesh(Mesh::cuboid(Vec3::new(0.18, 0.065, 0.11)));

    let mats = [
        cat_raw("brass", 0.24),
        with_thick(wax, 0.016),
        with_thick(wax, 0.008),
        cat_raw_tinted("cotton", 0.95, [0.08, 0.07, 0.06]),
        Material::emissive([1.0, 0.52, 0.10], 0.5, 1400.0),
        Material::emissive([1.0, 0.92, 0.68], 0.5, 3200.0),
        Material::glow([1.0, 0.55, 0.14], 0.65),
        jade,
    ];
    let meshes = [
        holder,
        pillar,
        rim_ring,
        wick,
        flame_outer,
        flame_core,
        pebble,
    ];
    const ITEMS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, 0.0125, 0.0], [1.0, 1.0, 1.0], 0, 0),
        ([0.0, 0.205, 0.0], [1.0, 1.0, 1.0], 1, 1),
        ([0.0, 0.382, 0.0], [1.0, 0.18, 1.0], 2, 2),
        ([0.0, 0.405, 0.0], [1.0, 1.0, 1.0], 3, 3),
        ([0.0, 0.445, 0.0], [0.72, 1.85, 0.72], 4, 4),
        ([0.0, 0.436, 0.0], [0.65, 1.4, 0.65], 5, 5),
        ([0.0, 0.445, 0.0], [2.2, 3.0, 2.2], 4, 6),
        ([-0.34, 0.075, 0.08], [1.2, 0.80, 0.95], 6, 7),
    ];
    add_placed(&mut s, &meshes, &mats, Vec3::ZERO, ITEMS);

    s.add_node(
        soap_bar,
        Mat4::translation(Vec3::new(0.35, 0.034, 0.08))
            * crate::surface_weather_scenes::rot_axis(Vec3::Y, -0.32),
        soap,
    );

    // Flame light source right at the candle wick + an inner-wax scatter fill
    // representing light trapped inside the melted wax cup (no engine dependency).
    crate::surface_weather_scenes::MatSpec::add_points(
        &mut s,
        &[
            ([0.0, 0.445, 0.0], 520.0, f32::INFINITY, [1.0, 0.64, 0.24]),
            ([0.0, 0.34, -0.06], 180.0, 1.5, [1.0, 0.46, 0.12]),
            ([-1.1, 1.1, 1.1], 260.0, f32::INFINITY, [0.78, 0.86, 1.0]),
        ],
    );
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    s
}

/// Sculpted human hand (left) and thin ear silhouette (right) placed directly
/// in front of a bright warm lamp behind them, demonstrating crimson-red thin
/// transmission through fingers and ear edges (Barré-Brisebois & Bouchard 2011;
/// Jensen 2001 / Donner & Jensen).
#[inline(never)]
pub fn backlit_skin_scene() -> Scene {
    let mut s = sss_studio(4.2, 5.0);
    let skin = skin_sss();

    // Sculpted palm (thicker core) + five slender fingers (thin edges glow red)
    let palm = add_sphere(&mut s, 0.14, 28, 40);
    let wrist = add_cyl(&mut s, 0.065, 0.16, 24);
    let finger = s.add_mesh(capsule_mesh(0.022, 0.13, 24));
    let thumb = s.add_mesh(capsule_mesh(0.024, 0.095, 24));
    let ear_helix = add_sphere(&mut s, 0.115, 28, 40);
    let ear_core = add_sphere(&mut s, 0.072, 24, 32);
    let ear_lobe = add_sphere(&mut s, 0.052, 20, 28);

    let hx = -0.18;
    let meshes = [wrist, palm, ear_helix, ear_core, ear_lobe];
    const STATIC_PARTS: &[([f32; 3], [f32; 3], u8, f32)] = &[
        ([-0.18, 0.08, 0.0], [1.15, 1.0, 0.55], 0, 0.034),
        ([-0.18, 0.26, 0.0], [1.05, 1.12, 0.28], 1, 0.022),
        ([0.34, 0.33, 0.0], [0.75, 1.35, 0.15], 2, 0.0065),
        ([0.315, 0.32, 0.018], [0.68, 1.15, 0.26], 3, 0.024),
        ([0.32, 0.19, 0.005], [0.85, 1.0, 0.24], 4, 0.0080),
    ];
    for &(p, sc, mi, thick) in STATIC_PARTS {
        s.add_node(
            meshes[mi as usize],
            Mat4::translation(Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])))
                * Mat4::scale(Vec3::new(
                    f64::from(sc[0]),
                    f64::from(sc[1]),
                    f64::from(sc[2]),
                )),
            with_thick(skin, thick),
        );
    }
    // Four fingers fanned gently upward + thumb so light streams between them
    type DigitSpec = ([f32; 3], f32, [f32; 3], f32, bool);
    const DIGITS: &[DigitSpec] = &[
        (
            [-0.095, 0.455, 0.0],
            0.14,
            [0.92, 0.92, 0.65],
            0.0085,
            false,
        ),
        (
            [-0.032, 0.490, 0.0],
            0.04,
            [0.92, 1.05, 0.65],
            0.0085,
            false,
        ),
        (
            [0.032, 0.480, 0.0],
            -0.05,
            [0.92, 0.98, 0.65],
            0.0085,
            false,
        ),
        (
            [0.092, 0.440, 0.0],
            -0.16,
            [0.92, 0.80, 0.65],
            0.0085,
            false,
        ),
        ([-0.165, 0.29, 0.01], 0.68, [0.95, 1.0, 0.72], 0.010, true),
    ];
    for &(p, rot_z, sc, thick, is_thumb) in DIGITS {
        s.add_node(
            if is_thumb { thumb } else { finger },
            Mat4::translation(Vec3::new(
                hx + f64::from(p[0]),
                f64::from(p[1]),
                f64::from(p[2]),
            )) * crate::surface_weather_scenes::rot_axis(Vec3::Z, f64::from(rot_z))
                * Mat4::scale(Vec3::new(
                    f64::from(sc[0]),
                    f64::from(sc[1]),
                    f64::from(sc[2]),
                )),
            with_thick(skin, thick),
        );
    }

    // Bright warm back-lamp directly behind the hand & ear + soft cool front fill.
    let lamp_pos = Vec3::new(0.04, 0.36, -0.45);
    crate::surface_weather_scenes::MatSpec::add_points(
        &mut s,
        &[
            (
                [0.04, 0.36, -0.45],
                2400.0,
                f32::INFINITY,
                [1.0, 0.78, 0.56],
            ),
            ([-0.65, 0.85, 1.35], 420.0, f32::INFINITY, [0.85, 0.90, 1.0]),
        ],
    );
    let bulb = add_sphere(&mut s, 0.055, 16, 24);
    add_at(
        &mut s,
        bulb,
        lamp_pos,
        Material::emissive([1.0, 0.90, 0.72], 0.2, 2200.0),
    );
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    s
}

/// Glass of clear refractive water (left) beside an identical glass of
/// measured Jensen whole milk (right), demonstrating clear Snell refraction vs
/// creamy warm subsurface scattering side by side.
#[inline(never)]
pub fn milk_vs_water_scene() -> Scene {
    let mut s = sss_studio(4.0, 18.0);
    let glass_shell = add_cyl(&mut s, 0.145, 0.34, 48);
    let liquid = add_cyl(&mut s, 0.130, 0.275, 48);
    let rim_marker = crate::surface_weather_scenes::add_unit_cube(&mut s);

    // Striped back reference rods, liquid cylinders, and clear glass tumblers.
    let stripe_a = cat_raw_tinted("porcelain", 0.55, [1.0, 0.28, 0.19]);
    let stripe_b = cat_raw_tinted("porcelain", 0.55, [0.19, 0.56, 0.96]);
    let tumbler_glass = cat_glass("glass", 0.02, 1.52, [0.94, 0.99, 0.96], 0.20);
    let water = cat_glass("water", 0.02, 1.333, [0.65, 0.93, 0.96], 1.0);
    let milk = with_thick(milk_sss(), 0.028);

    const NODES: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([-0.34, 0.22, -0.34], [0.03, 0.44, 0.03], 0, 0),
        ([-0.22, 0.22, -0.34], [0.03, 0.44, 0.03], 0, 1),
        ([0.22, 0.22, -0.34], [0.03, 0.44, 0.03], 0, 0),
        ([0.34, 0.22, -0.34], [0.03, 0.44, 0.03], 0, 1),
        ([-0.28, 0.155, 0.0], [1.0, 1.0, 1.0], 1, 3),
        ([-0.28, 0.17, 0.0], [1.0, 1.0, 1.0], 2, 2),
        ([0.28, 0.155, 0.0], [1.0, 1.0, 1.0], 1, 4),
        ([0.28, 0.17, 0.0], [1.0, 1.0, 1.0], 2, 2),
    ];
    add_placed(
        &mut s,
        &[rim_marker, liquid, glass_shell],
        &[stripe_a, stripe_b, tumbler_glass, water, milk],
        Vec3::ZERO,
        NODES,
    );

    const LAMPS: &[([f32; 3], f32, [f32; 3])] = &[
        ([0.85, 1.15, 0.95], 2200.0, [1.0, 0.95, 0.86]),
        ([-0.95, 0.75, -0.75], 1800.0, [1.0, 0.88, 0.72]),
        ([0.95, 0.65, -0.70], 1500.0, [0.92, 0.96, 1.0]),
    ];
    let bulb = add_sphere(&mut s, 0.03, 12, 16);
    add_point_lamps(&mut s, bulb, LAMPS);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every subsurface showcase preset builds a lit scene with at least one
    /// active subsurface-scattering node, and the milk-vs-water scene pairs
    /// refractive glass/water nodes with an SSS milk node.
    #[test]
    fn sss_showcase_scenes_contain_expected_subsurface_nodes() {
        let marble = marble_bust_scene();
        assert!(marble.nodes.iter().any(|n| n.material.has_subsurface()));
        assert!(marble.nodes.iter().any(|n| !n.material.has_subsurface()));
        assert!(!marble.lights.is_empty());

        let candle = candle_scene();
        assert!(
            candle
                .nodes
                .iter()
                .filter(|n| n.material.has_subsurface())
                .count()
                >= 4
        );
        assert!(!candle.lights.is_empty());

        let backlit = backlit_skin_scene();
        assert!(backlit
            .nodes
            .iter()
            .any(|n| n.material.has_subsurface() && n.material.thickness > 0.0));

        let milk = milk_vs_water_scene();
        assert!(milk.nodes.iter().any(|n| n.material.has_subsurface()));
        assert!(milk.nodes.iter().any(|n| n.material.is_transmissive()));
    }
}
