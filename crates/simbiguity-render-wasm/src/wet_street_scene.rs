//! Rain-soaked street and mirror puddle showcase preset (`#scene=wetstreet`)
//! reflecting a 256×256 clouded sunlit sky and flanking brick/ochre buildings
//! with glowing shop windows via live box-parallax reflection probes + SSR.

use simbiguity_math::Vec3;
use simbiguity_render::{Material, MeshId, Scene, SkyIbl};

use crate::surface_weather_scenes::{add_cyl, add_placed, add_sphere, add_unit_cube, cat_mat};

/// Preset `22`: wet street & puddle reflecting a 256×256 clouded sky and
/// flanking buildings with glowing windows via live reflection probes + SSR.
pub const PRESET_WET_STREET: u32 = 22;

fn place_wet_street_architecture(s: &mut Scene, slab: MeshId) {
    let mut wet_road = cat_mat("slate", true, 21, 0.16);
    wet_road.clearcoat = 0.85;
    wet_road.clearcoat_roughness = 0.06;
    let mut puddle = cat_mat("slate", true, 28, 0.02);
    puddle.color = [
        puddle.color[0] * 0.12,
        puddle.color[1] * 0.16,
        puddle.color[2] * 0.21,
    ];
    puddle.ior = 1.333;
    puddle.clearcoat = 1.0;
    puddle.clearcoat_roughness = 0.015;
    let mut ochre = cat_mat("lime-plaster", false, 24, 0.84);
    ochre.color = [
        ochre.color[0] * 0.92,
        ochre.color[1] * 0.74,
        ochre.color[2] * 0.48,
    ];
    let mats = [
        wet_road,
        puddle,
        cat_mat("limestone", false, 22, 0.55),
        cat_mat("brick", false, 23, 0.82),
        ochre,
        cat_mat("slate", false, 25, 0.75),
        Material::emissive([1.0, 0.68, 0.30], 0.15, 2_600.0),
        Material::emissive([0.58, 0.80, 1.0], 0.15, 2_100.0),
    ];
    // 0 wet_road, 1 puddle, 2 kerb, 3 brick, 4 ochre, 5 slate_roof, 6 warm_shop, 7 cool_shop.
    const BOXES: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.05, -1.5], [6.0, 0.10, 14.0], 0),
        ([0.0, 0.002, -1.2], [3.2, 0.004, 6.4], 1),
        ([-2.45, 0.06, -1.5], [1.5, 0.12, 14.0], 2),
        ([2.45, 0.06, -1.5], [1.5, 0.12, 14.0], 2),
        ([-3.2, 2.2, -1.8], [1.2, 4.4, 11.5], 3),
        ([-3.2, 4.5, -1.8], [1.4, 0.25, 11.8], 5),
        ([3.2, 2.1, -1.8], [1.2, 4.2, 11.5], 4),
        ([3.2, 4.3, -1.8], [1.4, 0.25, 11.8], 5),
        ([-2.45, 1.55, -7.4], [2.3, 3.1, 0.9], 3),
        ([2.45, 1.45, -7.4], [2.3, 2.9, 0.9], 4),
        ([-2.45, 1.05, -6.92], [1.25, 1.25, 0.06], 6),
        ([2.45, 1.05, -6.92], [1.25, 1.25, 0.06], 6),
    ];
    crate::surface_weather_scenes::add_boxes(s, slab, &mats, BOXES);
    crate::surface_weather_scenes::add_street_windows(s, slab, mats[6], mats[7]);
}

fn build_wet_street_sky_ibl() -> (SkyIbl, Vec3, f64, [f32; 3]) {
    crate::surface_weather_scenes::MatSpec::build_clouded_sky(
        26.0,
        205.0,
        2.5,
        950.0,
        0.54,
        1.0,
        1.0,
        3_400.0,
        0.0,
        [1.0, 0.90, 0.76],
        [0.22, 0.24, 0.28],
        0x57E7_C10D,
        2022,
    )
}

/// Rain-soaked street and mirror puddle reflecting a 256×256 clouded sunlit
/// sky and flanking warm-brick / ochre buildings with glowing shopfront
/// windows, combining SSR with a live box-parallax local reflection probe.
pub fn wet_street_scene() -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(12.6, 9_500.0, [0.46, 0.64, 0.88, 1.0]);

    let slab = add_unit_cube(&mut s);
    let bollard = add_cyl(&mut s, 0.11, 0.72, 28);
    let sphere = add_sphere(&mut s, 0.24, 36, 56);
    place_wet_street_architecture(&mut s, slab);

    let (ibl, sun_dir, sun_lux, sun_color) = build_wet_street_sky_ibl();
    crate::surface_weather_scenes::add_sun_light(&mut s, sun_dir, sun_lux, sun_color);
    crate::surface_weather_scenes::add_shadow(
        &mut s,
        0,
        simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
    );
    s.sky_ibl = Some(ibl);

    crate::surface_weather_scenes::apply_look(&mut s, 0.65);

    // Live box-parallax reflection probe along the street corridor so the
    // puddle and kerb metals reflect the flanking brick/ochre facades, glowing
    // shop windows, and 256² clouded sky even when buildings are off-screen.
    crate::surface_weather_scenes::capture_street_probe(
        &mut s,
        [0.0, 1.15, -1.4],
        [-2.6, 0.0, -7.0],
        [2.6, 4.6, 3.8],
        1.2,
    );

    let chrome = cat_mat("chromium", true, 26, 0.03);
    let brass = cat_mat("brass", true, 27, 0.07);
    // Kerbside brass bollards + polished chrome & brass orbs flanking the puddle
    // (placed after probe capture so metallic spheres never self-occlude the probe).
    const PROPS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([-1.82, 0.48, -0.4], [1.0, 1.0, 1.0], 0, 0),
        ([1.82, 0.48, -0.4], [1.0, 1.0, 1.0], 0, 0),
        ([-1.35, 0.24, -1.65], [1.0, 1.0, 1.0], 1, 0),
        ([1.35, 0.24, -1.65], [1.0, 1.0, 1.0], 1, 1),
    ];
    add_placed(
        &mut s,
        &[bollard, sphere],
        &[brass, chrome],
        Vec3::ZERO,
        PROPS,
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `wet_street_scene` builds a 256×256 outdoor clouded `SkyIbl`, captures a
    /// ready live street-corridor reflection probe, and places the wet road,
    /// mirror puddle, buildings, and metallic kerb props.
    #[test]
    fn wet_street_scene_has_high_res_clouded_sky_and_live_reflection_probe() {
        let s = wet_street_scene();
        let ibl = s.sky_ibl.as_ref().expect("outdoor clouded SkyIbl");
        assert!(ibl.outdoor);
        assert!(ibl.tile_inner >= 256);

        let rp = s
            .reflection_probes
            .as_ref()
            .expect("street reflection probe");
        assert_eq!(rp.len(), 1);
        assert!(rp.probes()[0].is_ready());
        assert!(rp.version() >= 1);
        let (side_col, cov) =
            rp.sample(Vec3::new(0.0, 0.05, -1.4), Vec3::new(-1.0, 0.2, 0.0), 0.05);
        assert_eq!(cov, 1.0);
        assert!(side_col.iter().all(|v| v.is_finite() && *v >= 0.0));
        assert!(side_col[0] > 0.0);
    }
}
