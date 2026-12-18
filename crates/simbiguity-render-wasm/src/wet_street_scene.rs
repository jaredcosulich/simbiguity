//! Rain-soaked street and mirror puddle showcase preset (`#scene=wetstreet`)
//! reflecting a 256×256 clouded sunlit sky and flanking brick/ochre buildings
//! with glowing shop windows via live box-parallax reflection probes + SSR.

use simbiguity_math::float::sin_cos;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::clouds::{CloudLayer, CloudNoiseVolume};
use simbiguity_render::probes::GiScene;
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Mesh, MeshId, ReflectionProbeSpec,
    ReflectionProbes, Scene, Shadow, SkyIbl,
};
use simbiguity_sky::{sunlight, PreethamSky};

use crate::lighting_scenes::eval_preetham_radiance;

/// Preset `22`: wet street & puddle reflecting a 256×256 clouded sky and
/// flanking buildings with glowing windows via live reflection probes + SSR.
pub const PRESET_WET_STREET: u32 = 22;

fn place(p: Vec3, sz: Vec3) -> Mat4 {
    Mat4::translation(p) * Mat4::scale(sz)
}

fn place_wet_street_architecture(s: &mut Scene, slab: MeshId) {
    let wet_road = catalog_material("slate", Finish::Polished, 0.0, 21)
        .with_roughness(0.16)
        .with_clearcoat(0.85, 0.06);
    let puddle = catalog_material("slate", Finish::Polished, 0.0, 28)
        .with_tint([0.12, 0.16, 0.21])
        .with_roughness(0.02)
        .with_ior(1.333)
        .with_clearcoat(1.0, 0.015);
    let kerb = catalog_material("limestone", Finish::Raw, 0.0, 22).with_roughness(0.55);
    let brick = catalog_material("brick", Finish::Raw, 0.0, 23).with_roughness(0.82);
    let ochre = catalog_material("lime-plaster", Finish::Raw, 0.0, 24)
        .with_tint([0.92, 0.74, 0.48])
        .with_roughness(0.84);
    let slate_roof = catalog_material("slate", Finish::Raw, 0.0, 25).with_roughness(0.75);
    let warm_shop = Material::emissive([1.0, 0.68, 0.30], 0.15, 2_600.0);
    let cool_shop = Material::emissive([0.58, 0.80, 1.0], 0.15, 2_100.0);

    // Rain-slick asphalt street + raised sidewalks + central mirror puddle.
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.05, -1.5), Vec3::new(6.0, 0.10, 14.0)),
        wet_road,
    );
    s.add_node(
        slab,
        place(Vec3::new(0.0, 0.002, -1.2), Vec3::new(3.2, 0.004, 6.4)),
        puddle,
    );
    s.add_node(
        slab,
        place(Vec3::new(-2.45, 0.06, -1.5), Vec3::new(1.5, 0.12, 14.0)),
        kerb,
    );
    s.add_node(
        slab,
        place(Vec3::new(2.45, 0.06, -1.5), Vec3::new(1.5, 0.12, 14.0)),
        kerb,
    );

    // Left red-brick townhouse + glowing warm shop windows.
    s.add_node(
        slab,
        place(Vec3::new(-3.2, 2.2, -1.8), Vec3::new(1.2, 4.4, 11.5)),
        brick,
    );
    s.add_node(
        slab,
        place(Vec3::new(-3.2, 4.5, -1.8), Vec3::new(1.4, 0.25, 11.8)),
        slate_roof,
    );
    for z in [-4.4, -1.8, 0.8] {
        s.add_node(
            slab,
            place(Vec3::new(-2.58, 1.15, z), Vec3::new(0.06, 1.45, 1.55)),
            warm_shop,
        );
        s.add_node(
            slab,
            place(Vec3::new(-2.58, 3.15, z), Vec3::new(0.06, 1.05, 0.95)),
            warm_shop,
        );
    }

    // Right warm-ochre plaster building + glowing amber & cool-blue upper windows.
    s.add_node(
        slab,
        place(Vec3::new(3.2, 2.1, -1.8), Vec3::new(1.2, 4.2, 11.5)),
        ochre,
    );
    s.add_node(
        slab,
        place(Vec3::new(3.2, 4.3, -1.8), Vec3::new(1.4, 0.25, 11.8)),
        slate_roof,
    );
    for z in [-4.4, -1.8, 0.8] {
        s.add_node(
            slab,
            place(Vec3::new(2.58, 1.15, z), Vec3::new(0.06, 1.45, 1.55)),
            warm_shop,
        );
        s.add_node(
            slab,
            place(Vec3::new(2.58, 3.05, z), Vec3::new(0.06, 1.05, 0.95)),
            cool_shop,
        );
    }

    // Flanking street-end corner buildings opening onto the sunlit afternoon sky.
    s.add_node(
        slab,
        place(Vec3::new(-2.45, 1.55, -7.4), Vec3::new(2.3, 3.1, 0.9)),
        brick,
    );
    s.add_node(
        slab,
        place(Vec3::new(2.45, 1.45, -7.4), Vec3::new(2.3, 2.9, 0.9)),
        ochre,
    );
    s.add_node(
        slab,
        place(Vec3::new(-2.45, 1.05, -6.92), Vec3::new(1.25, 1.25, 0.06)),
        warm_shop,
    );
    s.add_node(
        slab,
        place(Vec3::new(2.45, 1.05, -6.92), Vec3::new(1.25, 1.25, 0.06)),
        warm_shop,
    );
}

fn build_wet_street_sky_ibl() -> (SkyIbl, Vec3, f64, [f32; 3]) {
    let (el_deg, az_deg, turbidity): (f64, f64, f64) = (26.0, 205.0, 2.5);
    let (se, ce) = sin_cos(el_deg.to_radians());
    let (sa, ca) = sin_cos(az_deg.to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let (sun_lux, sun_color) = match sunlight(el_deg, turbidity) {
        Ok(b) => (
            b.lux,
            [b.color[0] as f32, b.color[1] as f32, b.color[2] as f32],
        ),
        Err(_) => (58_000.0, [1.0, 0.90, 0.76]),
    };
    let sky = PreethamSky::new(el_deg, az_deg, turbidity).ok();
    let mut cloud_layer = CloudLayer::cumulus(950.0, 0.54);
    cloud_layer.sun_direction = sun_dir;
    cloud_layer.sun_lux = sun_lux;
    cloud_layer.sun_color = sun_color;
    cloud_layer.sky_nits = 3_400.0;
    let cloud_vol = CloudNoiseVolume::generate(0x57E7_C10D, 16);
    let ibl = SkyIbl::from_sky_and_clouds(
        24,
        |d| eval_preetham_radiance(sky.as_ref(), sun_dir, d, [0.22, 0.24, 0.28]),
        Some((&cloud_layer, &cloud_vol)),
        2022,
    )
    .with_outdoor(true);
    (ibl, sun_dir, sun_lux, sun_color)
}

/// Rain-soaked street and mirror puddle reflecting a 256×256 clouded sunlit
/// sky and flanking warm-brick / ochre buildings with glowing shopfront
/// windows, combining SSR with a live box-parallax local reflection probe.
pub fn wet_street_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 12.6;
    s.ambient_lux = 9_500.0;
    s.clear = [0.46, 0.64, 0.88, 1.0];

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bollard = s.add_mesh(Mesh::cylinder(0.11, 0.72, 28));
    let sphere = s.add_mesh(Mesh::sphere(0.24, 36, 56));
    place_wet_street_architecture(&mut s, slab);

    let (ibl, sun_dir, sun_lux, sun_color) = build_wet_street_sky_ibl();
    s.lights.push(LightSource::Sun {
        direction: sun_dir,
        lux: sun_lux,
        color: sun_color,
    });
    s.shadows.push(Shadow {
        light: 0,
        size: simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
    });
    s.sky_ibl = Some(ibl);

    Look::realistic()
        .with_render_scale(0.65)
        .apply_to_scene(&mut s);

    // Live box-parallax reflection probe along the street corridor so the
    // puddle and kerb metals reflect the flanking brick/ochre facades, glowing
    // shop windows, and 256² clouded sky even when buildings are off-screen.
    let spec = ReflectionProbeSpec {
        position: Vec3::new(0.0, 1.15, -1.4),
        box_min: Vec3::new(-2.6, 0.0, -7.0),
        box_max: Vec3::new(2.6, 4.6, 3.8),
        blend_distance: 1.2,
    };
    let mut rp = ReflectionProbes::from_specs(&[spec]);
    let gi = GiScene::from_scene(&s);
    rp.capture_all_gi(&gi, &s);
    s.reflection_probes = Some(rp);

    let chrome = catalog_material("chromium", Finish::Polished, 0.0, 26)
        .with_roughness(0.03)
        .with_multiscatter(true);
    let brass = catalog_material("brass", Finish::Polished, 0.0, 27)
        .with_roughness(0.07)
        .with_multiscatter(true);
    // Kerbside brass bollards + polished chrome & brass orbs flanking the puddle
    // (placed after probe capture so metallic spheres never self-occlude the probe).
    s.add_node(
        bollard,
        Mat4::translation(Vec3::new(-1.82, 0.48, -0.4)),
        brass,
    );
    s.add_node(
        bollard,
        Mat4::translation(Vec3::new(1.82, 0.48, -0.4)),
        brass,
    );
    s.add_node(
        sphere,
        Mat4::translation(Vec3::new(-1.35, 0.24, -1.65)),
        brass,
    );
    s.add_node(
        sphere,
        Mat4::translation(Vec3::new(1.35, 0.24, -1.65)),
        chrome,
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
