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

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{catalog_material, Finish, LightSource, Look, Material, Mesh, Scene};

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
    let mut s = Scene::new();
    s.ev100 = ev100;
    s.ambient_lux = ambient_lux;
    s.clear = [0.012, 0.013, 0.016, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let floor = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.55, 0.52, 0.50])
        .with_roughness(0.85);
    let wall = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.40, 0.42, 0.48])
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

/// Measured Jensen et al. (2001) Carrara marble subsurface material.
fn marble_sss() -> Material {
    catalog_material("marble", Finish::Raw, 0.0, 0)
        .with_roughness(0.24)
        .with_ior(1.572)
        .with_subsurface_params(
            [0.00851, 0.00556, 0.00395],
            [0.99904, 0.99844, 0.99764],
            0.0,
            1.6,
        )
}

/// Measured paraffin/beeswax candle subsurface material.
fn wax_sss() -> Material {
    catalog_material("candle-wax", Finish::Raw, 0.0, 0)
        .with_roughness(0.30)
        .with_ior(1.44)
        .with_subsurface_params(
            [0.0140, 0.0072, 0.0028],
            [0.9975, 0.9920, 0.9620],
            0.65,
            1.6,
        )
}

/// Measured Jensen et al. (2001) / Donner & Jensen human skin material.
fn skin_sss() -> Material {
    catalog_material("skin", Finish::Raw, 0.0, 0)
        .with_roughness(0.38)
        .with_ior(1.40)
        .with_subsurface_params(
            [0.00367, 0.00137, 0.00068],
            [0.95855, 0.83810, 0.67785],
            0.80,
            2.4,
        )
}

/// Measured Jensen et al. (2001) whole milk material.
fn milk_sss() -> Material {
    catalog_material("milk", Finish::Raw, 0.0, 0)
        .with_roughness(0.06)
        .with_ior(1.35)
        .with_subsurface_params(
            [0.01090, 0.00658, 0.00251],
            [0.99957, 0.99925, 0.99630],
            0.75,
            1.8,
        )
}

/// Translucent nephrite jade material.
fn jade_sss() -> Material {
    catalog_material("jade", Finish::Raw, 0.0, 0)
        .with_roughness(0.16)
        .with_ior(1.61)
        .with_subsurface_params([0.0032, 0.0095, 0.0024], [0.890, 0.991, 0.860], 0.30, 1.8)
}

/// Translucent castile / glycerine soap material.
fn soap_sss() -> Material {
    catalog_material("soap", Finish::Raw, 0.0, 0)
        .with_roughness(0.26)
        .with_ior(1.45)
        .with_subsurface_params(
            [0.0092, 0.0074, 0.0052],
            [0.9965, 0.9945, 0.9890],
            0.55,
            1.5,
        )
}

/// Adds a classical sculpted bust (pedestal, shoulders, neck, head, nose ridge
/// and ear rims) centred at `x` with `mat`.
fn add_bust(s: &mut Scene, x: f64, mat: Material) {
    let pedestal = s.add_mesh(Mesh::cylinder(0.14, 0.08, 36));
    let torso = s.add_mesh(Mesh::sphere(0.19, 28, 40));
    let neck = s.add_mesh(Mesh::cylinder(0.065, 0.13, 28));
    let head = s.add_mesh(Mesh::sphere(0.145, 32, 48));
    let nose = s.add_mesh(Mesh::capsule(0.022, 0.045, 12, 16));
    let ear = s.add_mesh(Mesh::sphere(0.036, 16, 24));
    let dark_plinth = catalog_material("slate", Finish::Raw, 0.0, 0).with_roughness(0.55);

    // Stone plinth
    s.add_node(
        pedestal,
        Mat4::translation(Vec3::new(x, 0.04, 0.0)),
        dark_plinth,
    );
    // Draped shoulders
    s.add_node(
        torso,
        Mat4::translation(Vec3::new(x, 0.21, 0.0)) * Mat4::scale(Vec3::new(1.25, 0.75, 0.72)),
        mat,
    );
    // Neck
    s.add_node(neck, Mat4::translation(Vec3::new(x, 0.36, 0.01)), mat);
    // Classical elongated head
    s.add_node(
        head,
        Mat4::translation(Vec3::new(x, 0.50, 0.02)) * Mat4::scale(Vec3::new(0.86, 1.12, 0.96)),
        mat,
    );
    // Thin nose bridge (catches warm subsurface scatter & grazing light)
    s.add_node(
        nose,
        Mat4::translation(Vec3::new(x, 0.495, 0.152))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, 0.16)),
        mat,
    );
    // Thin outer ears
    for side in [-1.0, 1.0] {
        s.add_node(
            ear,
            Mat4::translation(Vec3::new(x + side * 0.125, 0.495, 0.015))
                * Mat4::scale(Vec3::new(0.32, 1.15, 0.65)),
            mat,
        );
    }
}

/// Marble bust under a dramatic angled spotlight: plain chalky diffuse marble
/// on the left beside measured subsurface-scattered marble on the right so the
/// warm, soft shadow terminator stands out immediately.
pub fn marble_bust_scene() -> Scene {
    let mut s = sss_studio(4.7, 6.0);
    let mut chalky = catalog_material("marble", Finish::Raw, 0.0, 0)
        .with_roughness(0.24)
        .with_ior(1.572);
    chalky.subsurface = simbiguity_render::Subsurface::NONE;
    let marble = marble_sss();

    add_bust(&mut s, -0.44, chalky);
    add_bust(&mut s, 0.44, marble);

    // Matching angled warm spotlights (one per bust, identical offset) so the
    // ONLY visual difference between left and right is diffuse chalk vs SSS.
    let bulb = s.add_mesh(Mesh::sphere(0.028, 12, 16));
    for bx in [-0.44, 0.44] {
        let spot_pos = Vec3::new(bx + 0.95, 1.10, 0.35);
        let spot_dir = (Vec3::new(bx, 0.42, 0.0) - spot_pos)
            .normalize()
            .unwrap_or(-Vec3::Y);
        s.lights.push(LightSource::Spot {
            position: spot_pos,
            direction: spot_dir,
            lumens: 2600.0,
            inner: 16f64.to_radians(),
            outer: 36f64.to_radians(),
            range: f64::INFINITY,
            color: [1.0, 0.92, 0.80],
        });
        s.add_node(
            bulb,
            Mat4::translation(spot_pos),
            Material::unlit([1.0, 0.94, 0.82]).with_emissive(1.0),
        );
    }
    // Symmetric warm rim light behind both busts so thin ears & edges glow on
    // the SSS bust while remaining dark chalk on the plain diffuse bust.
    s.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 0.62, -0.78),
        lumens: 1200.0,
        range: f64::INFINITY,
        color: [1.0, 0.80, 0.58],
    });
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Lit beeswax candle whose flame illuminates the wax sides from inside,
/// accompanied by a translucent nephrite jade stone and a bar of castile soap.
pub fn candle_scene() -> Scene {
    let mut s = sss_studio(2.6, 4.0);
    let wax = wax_sss();
    let jade = jade_sss();
    let soap = soap_sss();

    let holder = s.add_mesh(Mesh::cylinder(0.16, 0.025, 40));
    let pillar = s.add_mesh(Mesh::cylinder(0.115, 0.36, 48));
    let rim_ring = s.add_mesh(Mesh::sphere(0.115, 24, 40));
    let wick = s.add_mesh(Mesh::cylinder(0.004, 0.045, 12));
    let flame_outer = s.add_mesh(Mesh::sphere(0.022, 16, 24));
    let flame_core = s.add_mesh(Mesh::sphere(0.011, 12, 16));

    // Brass candle saucer
    s.add_node(
        holder,
        Mat4::translation(Vec3::new(0.0, 0.0125, 0.0)),
        catalog_material("brass", Finish::Raw, 0.0, 0).with_roughness(0.24),
    );
    // Main beeswax cylinder with explicit thin-wall feel near top cup
    s.add_node(
        pillar,
        Mat4::translation(Vec3::new(0.0, 0.205, 0.0)),
        wax.with_thickness(0.016),
    );
    // Soft rounded melted top rim
    s.add_node(
        rim_ring,
        Mat4::translation(Vec3::new(0.0, 0.382, 0.0)) * Mat4::scale(Vec3::new(1.0, 0.18, 1.0)),
        wax.with_thickness(0.008),
    );
    // Charred cotton wick
    s.add_node(
        wick,
        Mat4::translation(Vec3::new(0.0, 0.405, 0.0)),
        catalog_material("cotton", Finish::Raw, 0.0, 0)
            .with_tint([0.08, 0.07, 0.06])
            .with_roughness(0.95),
    );
    // Flame teardrop (emissive outer amber + bright core, coupled to the flame point light)
    let flame_pos = Vec3::new(0.0, 0.445, 0.0);
    s.add_node(
        flame_outer,
        Mat4::translation(flame_pos) * Mat4::scale(Vec3::new(0.72, 1.85, 0.72)),
        Material::emissive([1.0, 0.52, 0.10], 0.5, 1400.0),
    );
    s.add_node(
        flame_core,
        Mat4::translation(Vec3::new(0.0, 0.436, 0.0)) * Mat4::scale(Vec3::new(0.65, 1.4, 0.65)),
        Material::emissive([1.0, 0.92, 0.68], 0.5, 3200.0),
    );
    // Warm glow halo around the flame
    s.add_node(
        flame_outer,
        Mat4::translation(flame_pos) * Mat4::scale(Vec3::new(2.2, 3.0, 2.2)),
        Material::glow([1.0, 0.55, 0.14], 0.65),
    );

    // Translucent jade pebble (left) and castile soap bar (right) catching candlelight
    let pebble = s.add_mesh(Mesh::sphere(0.095, 28, 40));
    let soap_bar = s.add_mesh(Mesh::cuboid(Vec3::new(0.18, 0.065, 0.11)));
    s.add_node(
        pebble,
        Mat4::translation(Vec3::new(-0.34, 0.075, 0.08)) * Mat4::scale(Vec3::new(1.2, 0.80, 0.95)),
        jade,
    );
    s.add_node(
        soap_bar,
        Mat4::translation(Vec3::new(0.35, 0.034, 0.08))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, -0.32)),
        soap,
    );

    // Flame light source right at the candle wick + an inner-wax scatter fill
    // representing light trapped inside the melted wax cup (no engine dependency).
    s.lights.push(LightSource::Point {
        position: flame_pos,
        lumens: 520.0,
        range: f64::INFINITY,
        color: [1.0, 0.64, 0.24],
    });
    s.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 0.34, -0.06),
        lumens: 180.0,
        range: 1.5,
        color: [1.0, 0.46, 0.12],
    });
    // Gentle cool studio fill so the room stays readable
    s.lights.push(LightSource::Point {
        position: Vec3::new(-1.1, 1.1, 1.1),
        lumens: 260.0,
        range: f64::INFINITY,
        color: [0.78, 0.86, 1.0],
    });
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Sculpted human hand (left) and thin ear silhouette (right) placed directly
/// in front of a bright warm lamp behind them, demonstrating crimson-red thin
/// transmission through fingers and ear edges (Barré-Brisebois & Bouchard 2011;
/// Jensen 2001 / Donner & Jensen).
pub fn backlit_skin_scene() -> Scene {
    let mut s = sss_studio(4.2, 5.0);
    let skin = skin_sss();

    // Sculpted palm (thicker core) + five slender fingers (thin edges glow red)
    let palm = s.add_mesh(Mesh::sphere(0.14, 28, 40));
    let wrist = s.add_mesh(Mesh::cylinder(0.065, 0.16, 24));
    let finger = s.add_mesh(Mesh::capsule(0.022, 0.13, 16, 24));
    let thumb = s.add_mesh(Mesh::capsule(0.024, 0.095, 16, 24));

    let hx = -0.18;
    // Wrist & palm (thicker core → deeper warm crimson)
    s.add_node(
        wrist,
        Mat4::translation(Vec3::new(hx, 0.08, 0.0)) * Mat4::scale(Vec3::new(1.15, 1.0, 0.55)),
        skin.with_thickness(0.034),
    );
    s.add_node(
        palm,
        Mat4::translation(Vec3::new(hx, 0.26, 0.0)) * Mat4::scale(Vec3::new(1.05, 1.12, 0.28)),
        skin.with_thickness(0.022),
    );
    // Four fingers fanned gently upward so light streams between them
    let fingers = [
        (-0.095, 0.455, 0.14, 0.92),
        (-0.032, 0.490, 0.04, 1.05),
        (0.032, 0.480, -0.05, 0.98),
        (0.092, 0.440, -0.16, 0.80),
    ];
    for (fx, fy, rot_z, len_scale) in fingers {
        s.add_node(
            finger,
            Mat4::translation(Vec3::new(hx + fx, fy, 0.0))
                * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, rot_z))
                * Mat4::scale(Vec3::new(0.92, len_scale, 0.65)),
            skin.with_thickness(0.0085),
        );
    }
    // Thumb
    s.add_node(
        thumb,
        Mat4::translation(Vec3::new(hx - 0.165, 0.29, 0.01))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, 0.68))
            * Mat4::scale(Vec3::new(0.95, 1.0, 0.72)),
        skin.with_thickness(0.010),
    );

    // Sculpted ear silhouette: thicker inner cartilage bowl + thin glowing outer helix rim
    let ear_helix = s.add_mesh(Mesh::sphere(0.115, 28, 40));
    let ear_core = s.add_mesh(Mesh::sphere(0.072, 24, 32));
    let ear_lobe = s.add_mesh(Mesh::sphere(0.052, 20, 28));
    let ex = 0.34;
    s.add_node(
        ear_helix,
        Mat4::translation(Vec3::new(ex, 0.33, 0.0)) * Mat4::scale(Vec3::new(0.75, 1.35, 0.15)),
        skin.with_thickness(0.0065),
    );
    s.add_node(
        ear_core,
        Mat4::translation(Vec3::new(ex - 0.025, 0.32, 0.018))
            * Mat4::scale(Vec3::new(0.68, 1.15, 0.26)),
        skin.with_thickness(0.024),
    );
    s.add_node(
        ear_lobe,
        Mat4::translation(Vec3::new(ex - 0.02, 0.19, 0.005))
            * Mat4::scale(Vec3::new(0.85, 1.0, 0.24)),
        skin.with_thickness(0.0080),
    );

    // Bright warm back-lamp directly behind the hand & ear
    let lamp_pos = Vec3::new(0.04, 0.36, -0.45);
    s.lights.push(LightSource::Point {
        position: lamp_pos,
        lumens: 2400.0,
        range: f64::INFINITY,
        color: [1.0, 0.78, 0.56],
    });
    // Soft cool front fill so the silhouette and surface contours stay visible
    s.lights.push(LightSource::Point {
        position: Vec3::new(-0.65, 0.85, 1.35),
        lumens: 420.0,
        range: f64::INFINITY,
        color: [0.85, 0.90, 1.0],
    });
    let bulb = s.add_mesh(Mesh::sphere(0.055, 16, 24));
    s.add_node(
        bulb,
        Mat4::translation(lamp_pos),
        Material::emissive([1.0, 0.90, 0.72], 0.2, 2200.0),
    );
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Glass of clear refractive water (left) beside an identical glass of
/// measured Jensen whole milk (right), demonstrating clear Snell refraction vs
/// creamy warm subsurface scattering side by side.
pub fn milk_vs_water_scene() -> Scene {
    let mut s = sss_studio(4.0, 18.0);
    let glass_shell = s.add_mesh(Mesh::cylinder(0.145, 0.34, 48));
    let liquid = s.add_mesh(Mesh::cylinder(0.130, 0.275, 48));
    let rim_marker = s.add_mesh(Mesh::cuboid(Vec3::new(0.03, 0.44, 0.03)));

    // Striped back reference rod behind each glass so water's refraction stands
    // out starkly against milk's opaque creamy glow.
    let stripe_a = catalog_material("porcelain", Finish::Raw, 0.0, 0)
        .with_tint([1.0, 0.28, 0.19])
        .with_roughness(0.55);
    let stripe_b = catalog_material("porcelain", Finish::Raw, 0.0, 0)
        .with_tint([0.19, 0.56, 0.96])
        .with_roughness(0.55);
    for (x, mat) in [
        (-0.34, stripe_a),
        (-0.22, stripe_b),
        (0.22, stripe_a),
        (0.34, stripe_b),
    ] {
        s.add_node(
            rim_marker,
            Mat4::translation(Vec3::new(x, 0.22, -0.34)),
            mat,
        );
    }

    // Glass tumbler material (clear crown glass, IOR 1.52)
    let tumbler_glass = catalog_material("glass", Finish::Raw, 0.0, 0)
        .with_roughness(0.02)
        .with_transmission(1.0)
        .with_ior(1.52)
        .with_attenuation([0.94, 0.99, 0.96], 0.20);

    // Clear water inside the left glass (IOR 1.333, Pope & Fry absorption)
    let water = catalog_material("water", Finish::Raw, 0.0, 0)
        .with_roughness(0.02)
        .with_transmission(1.0)
        .with_ior(1.333)
        .with_attenuation([0.65, 0.93, 0.96], 1.0);

    // Whole milk inside the right glass (measured Jensen 2001 SSS)
    let milk = milk_sss().with_thickness(0.028);

    // Left: glass of water
    let lx = -0.28;
    s.add_node(liquid, Mat4::translation(Vec3::new(lx, 0.155, 0.0)), water);
    s.add_node(
        glass_shell,
        Mat4::translation(Vec3::new(lx, 0.17, 0.0)),
        tumbler_glass,
    );

    // Right: glass of whole milk (milk is opaque SSS, tumbler is clear glass around it)
    let rx = 0.28;
    s.add_node(liquid, Mat4::translation(Vec3::new(rx, 0.155, 0.0)), milk);
    s.add_node(
        glass_shell,
        Mat4::translation(Vec3::new(rx, 0.17, 0.0)),
        tumbler_glass,
    );

    // Warm key + back-rim lighting so the milk glows cream-gold on its sides
    // while the water refracts the striped rods behind it cleanly.
    let lamps = [
        (Vec3::new(0.85, 1.15, 0.95), 2200.0, [1.0, 0.95, 0.86]),
        (Vec3::new(-0.95, 0.75, -0.75), 1800.0, [1.0, 0.88, 0.72]),
        (Vec3::new(0.95, 0.65, -0.70), 1500.0, [0.92, 0.96, 1.0]),
    ];
    let bulb = s.add_mesh(Mesh::sphere(0.03, 12, 16));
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
