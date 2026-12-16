//! Ice PBR material builder, Gold safe-load 3D marker placement, and polar
//! open-lead sea-smoke fog updates for [`crate::IceView`].

use simbiguity_core::Simulation;
use simbiguity_ice::{gold_safe_load_kg, IceColumn, IcePack, LoadClass, GOLD_RECOMMENDED_A};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{DensityVolume, Maps, Material, Medium, Scene};

use crate::geometry::{lake_ice_top_y, HALF_D, HALF_W};
use crate::textures::IceTextures;

/// Green PBR/emissive colour for safe load indicators.
pub(crate) const SAFE_COLOR: [f32; 3] = [0.14, 0.80, 0.36];

/// Red PBR/emissive colour for unsafe load indicators.
pub(crate) const UNSAFE_COLOR: [f32; 3] = [0.90, 0.22, 0.18];

/// Scene node indices for the three Gold safe-load models and their beacon rings.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LoadNodes {
    pub walker: usize,
    pub walker_ring: usize,
    pub sled: usize,
    pub sled_ring: usize,
    pub car: usize,
    pub car_ring: usize,
}

/// Builds the PBR ice material: glossy transmissive black ice (`IOR = 1.31`)
/// with Beer-Lambert blue attenuation when clear, transitioning smoothly to
/// frosted snow-ice / polar pack roughness as snow-ice accumulates.
pub(crate) fn build_ice_material(
    textures: IceTextures,
    col: &IceColumn,
    is_polar: bool,
) -> Material {
    let s = col.state();
    let maps = Maps {
        albedo: Some(textures.ice_albedo),
        normal: Some(textures.ice_normal),
        normal_strength: 0.75,
        ..Maps::NONE
    };
    if is_polar {
        Material::textured(maps, 0.36, 0.0)
            .with_ior(1.31)
            .with_snow(0.32, 0.88, 0.42, false)
    } else {
        let total = s.total_ice_m();
        let si_frac = if total > 1e-4 {
            (s.snow_ice_m / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let roughness = (0.09 + 0.38 * si_frac).clamp(0.08, 0.55);
        let transmission = if total > 0.004 {
            (0.62 * (1.0 - si_frac * 0.85)).clamp(0.0, 0.72)
        } else {
            0.0
        };
        let mut mat = Material::textured(maps, roughness, 0.0)
            .with_ior(1.31)
            .with_attenuation([0.64, 0.86, 0.96], 0.95);
        if transmission > 0.05 {
            mat = mat.with_transmission(transmission);
        }
        mat
    }
}

fn place_load_pair(
    scene: &mut Scene,
    body_idx: usize,
    ring_idx: usize,
    pos: Vec3,
    is_safe: bool,
    visible: bool,
) {
    let xform = if visible {
        Mat4::translation(pos)
    } else {
        Mat4::translation(Vec3::new(0.0, -30.0, 0.0))
    };
    let col = if is_safe { SAFE_COLOR } else { UNSAFE_COLOR };
    if let Some(n) = scene.nodes.get_mut(body_idx) {
        n.transform = xform;
        n.material.color = col;
    }
    if let Some(n) = scene.nodes.get_mut(ring_idx) {
        n.transform = xform;
        n.material.color = col;
    }
}

/// Updates the positions and green/red Gold safety colours of the walker,
/// snowmobile, and car models on the lake ice.
pub(crate) fn update_safe_load_nodes(
    scene: &mut Scene,
    nodes: LoadNodes,
    col: &IceColumn,
    is_polar: bool,
) {
    let s = col.state();
    let show_loads = !is_polar && s.total_ice_m() >= 0.015;
    let safe_kg = gold_safe_load_kg(s.black_ice_m, s.snow_ice_m, GOLD_RECOMMENDED_A);
    let y_ice = lake_ice_top_y(col) + (s.snow_depth_m * 0.45).min(0.18);

    let walker_ok = safe_kg >= LoadClass::Person.reference_mass_kg();
    let sled_ok = safe_kg >= LoadClass::Snowmobile.reference_mass_kg();
    let car_ok = safe_kg >= LoadClass::Car.reference_mass_kg();

    place_load_pair(
        scene,
        nodes.walker,
        nodes.walker_ring,
        Vec3::new(-2.8, y_ice, 1.1),
        walker_ok,
        show_loads,
    );
    place_load_pair(
        scene,
        nodes.sled,
        nodes.sled_ring,
        Vec3::new(-0.2, y_ice, 0.6),
        sled_ok,
        show_loads,
    );
    place_load_pair(
        scene,
        nodes.car,
        nodes.car_ring,
        Vec3::new(2.7, y_ice, 0.8),
        car_ok,
        show_loads,
    );
}

/// Updates volumetric sea-smoke steam fog above open polar leads in cold air.
pub(crate) fn update_lead_steam_medium(
    scene: &mut Scene,
    pack: &IcePack,
    air_temp_c: f64,
    is_polar: bool,
) {
    let open_frac = pack.state().open_water_fraction();
    if is_polar && open_frac > 0.02 && air_temp_c < -5.0 {
        let mut med = Medium::fog(0.08);
        med.density = 0.0;
        med.far = 28.0;
        let steam_strength = (open_frac * 2.1 * ((-air_temp_c) / 18.0)).clamp(0.25, 0.85);
        med.volumes.push(DensityVolume {
            min: Vec3::new(-HALF_W, -0.05, -HALF_D * 0.85),
            max: Vec3::new(-HALF_W * 0.15, 0.95, HALF_D * 0.85),
            density: steam_strength,
        });
        scene.medium = med;
    } else {
        scene.medium = Medium::default();
    }
}
