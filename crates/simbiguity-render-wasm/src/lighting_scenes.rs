//! Outdoor sky-IBL and area-light showcase presets for the materials demo:
//!
//! - [`sky_brass_scene`] (`#scene=skybrass`): a polished brass sphere outdoors
//!   under a physical [`PreethamSky`] IBL reflecting the blue sky dome, pale
//!   horizon and warm ground bounce, alongside brushed brass and matte plaster
//!   companions grounded by contact shadows.
//! - [`area_lights_scene`] (`#scene=arealights`): rectangular softbox, shaded
//!   IES drum pendant and linear glowing tube demonstrating LTC highlights,
//!   candela-profiled falloff and soft emitter shadows.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{asin, atan2, sin_cos};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::ibl::cube_texel_direction_and_dw;
use simbiguity_render::{
    catalog_material, Finish, IesProfile, LightSource, Look, Material, Mesh, Scene, Shadow, SkyIbl,
};
use simbiguity_sky::{sunlight, PreethamSky};

/// Preset `20`: polished brass sphere reflecting the sky outdoors (Sky IBL +
/// direct sun + contact shadows).
pub const PRESET_SKY_BRASS: u32 = 20;

/// Preset `21`: area lights (rectangular softbox, glowing tube) and an IES
/// shaded pendant fixture over a reflective studio floor.
pub const PRESET_AREA_LIGHTS: u32 = 21;

/// Builds an outdoor `SkyIbl` from a clear afternoon [`PreethamSky`] (with
/// sunlit stone-terrace bounce below the horizon and a soft solar corona lobe
/// so mirror-like metals reflect both the sky dome and the sun).
fn outdoor_preetham_ibl(elevation_deg: f64, azimuth_deg: f64, turbidity: f64) -> (SkyIbl, Vec3) {
    let el_rad = elevation_deg.to_radians();
    let az_rad = azimuth_deg.to_radians();
    let (se, ce) = sin_cos(el_rad);
    let (sa, ca) = sin_cos(az_rad);
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);

    const RES: u32 = 24;
    let sky = PreethamSky::new(elevation_deg, azimuth_deg, turbidity).ok();
    let faces: [Vec<[f64; 3]>; 6] = core::array::from_fn(|face| {
        let mut pixels = vec![[0.0; 3]; (RES * RES) as usize];
        for iy in 0..RES {
            for ix in 0..RES {
                let (dir, _) = cube_texel_direction_and_dw(face, ix, iy, RES);
                let rad = if let Some(ref s) = sky {
                    if dir.y >= 0.0 {
                        let el = asin(dir.y.clamp(0.0, 1.0)).to_degrees().max(0.5);
                        let az = atan2(dir.x, dir.z).to_degrees().rem_euclid(360.0);
                        let mut r = s.radiance_at(el, az);
                        // Add a smooth solar-corona boost near the sun disk so
                        // mirror metals pick up a crisp sun highlight in the sky.
                        let cos_sun = dir.dot(sun_dir).clamp(0.0, 1.0);
                        let corona = cos_sun.powi(64) * 32_000.0;
                        r[0] += corona * 1.05;
                        r[1] += corona * 0.98;
                        r[2] += corona * 0.86;
                        r
                    } else {
                        // Sunlit warm-stone terrace bounce below the horizon,
                        // darkening smoothly toward nadir.
                        let nadir = (-dir.y).clamp(0.0, 1.0);
                        let base = 1_400.0 + 1_600.0 * (1.0 - nadir);
                        [base * 0.92, base * 0.84, base * 0.70]
                    }
                } else if dir.y >= 0.0 {
                    [2_200.0, 3_600.0, 6_400.0]
                } else {
                    [1_800.0, 1_650.0, 1_400.0]
                };
                pixels[(iy * RES + ix) as usize] = rad;
            }
        }
        pixels
    });
    let ibl = SkyIbl::from_cube_faces(RES, &faces, 2001).with_outdoor(true);
    (ibl, sun_dir)
}

/// Outdoor scene: a polished brass sphere reflecting the blue Preetham sky
/// dome and horizon via prefiltered GGX Sky IBL, flanked by a brushed brass
/// sphere (showing mid-roughness mip blur) and a matte plaster sphere (showing
/// blue-sky SH shadow fill and grounded contact shadows).
pub fn sky_brass_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 13.5;
    s.ambient_lux = 12_000.0;
    // Clear afternoon sky horizon backdrop behind the terrace.
    s.clear = [0.36, 0.58, 0.86, 1.0];

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let main_ball = s.add_mesh(Mesh::sphere(0.36, 48, 72));
    let side_ball = s.add_mesh(Mesh::sphere(0.22, 36, 48));

    let stone = catalog_material("limestone", Finish::Raw, 0.0, 1).with_roughness(0.86);
    let plinth = catalog_material("granite", Finish::Raw, 0.0, 2).with_roughness(0.72);
    let polished_brass = catalog_material("brass", Finish::Polished, 0.0, 3).with_roughness(0.06);
    let brushed_brass = catalog_material("brass", Finish::Raw, 0.0, 4).with_roughness(0.30);
    let matte_plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 5).with_roughness(0.88);

    // Wide sunlit terrace floor + low plinth under the centre sphere.
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(22.0, 0.10, 22.0)),
        stone,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 0.04, 0.0)) * Mat4::scale(Vec3::new(1.9, 0.08, 0.95)),
        plinth,
    );

    // Centre: mirror-polished brass sphere reflecting the sky dome.
    s.add_node(
        main_ball,
        Mat4::translation(Vec3::new(0.0, 0.08 + 0.36, 0.0)),
        polished_brass,
    );
    // Left: matte plaster sphere showing blue-sky SH shadow fill.
    s.add_node(
        side_ball,
        Mat4::translation(Vec3::new(-0.64, 0.08 + 0.22, 0.06)),
        matte_plaster,
    );
    // Right: brushed brass sphere showing rough prefiltered sky reflection.
    s.add_node(
        side_ball,
        Mat4::translation(Vec3::new(0.64, 0.08 + 0.22, 0.06)),
        brushed_brass,
    );

    let (el_deg, az_deg, turbidity) = (32.0, 215.0, 2.4);
    let (ibl, sun_dir) = outdoor_preetham_ibl(el_deg, az_deg, turbidity);
    let (sun_lux, sun_color) = match sunlight(el_deg, turbidity) {
        Ok(b) => (
            b.lux,
            [b.color[0] as f32, b.color[1] as f32, b.color[2] as f32],
        ),
        Err(_) => (68_000.0, [1.0, 0.95, 0.86]),
    };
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
        .with_render_scale(0.60)
        .apply_to_scene(&mut s);
    s
}

/// Studio showcase of physical area lights and IES fixtures: a cool daylight
/// rectangular softbox on the left, a warm drum-shaded IES pendant in the
/// centre, and a glowing linear tube on the right over a semi-glossy floor.
pub fn area_lights_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 4.2;
    s.ambient_lux = 8.0;
    s.clear = [0.015, 0.018, 0.024, 1.0];

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.28, 36, 56));
    let cyl = s.add_mesh(Mesh::cylinder(0.18, 0.50, 40));
    let bulb = s.add_mesh(Mesh::sphere(0.045, 10, 14));
    let shade = s.add_mesh(Mesh::drum_shade(0.17, 0.18, 24));
    let tube_mesh = s.add_mesh(Mesh::cylinder(0.025, 0.85, 20));
    let shade_ies = s.add_ies_profile(IesProfile::drum_shade());

    let floor_mat = catalog_material("slate", Finish::Polished, 0.0, 6).with_roughness(0.28);
    let wall_mat = catalog_material("lime-plaster", Finish::Raw, 0.0, 7).with_roughness(0.90);
    let brass = catalog_material("brass", Finish::Polished, 0.0, 8).with_roughness(0.22);
    let steel = catalog_material("steel", Finish::Polished, 0.0, 9).with_roughness(0.18);
    let matte = catalog_material("lime-plaster", Finish::Raw, 0.0, 10).with_roughness(0.88);

    // Semi-glossy studio floor + matte plaster back wall + ceiling.
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, -0.02, 0.5)) * Mat4::scale(Vec3::new(8.0, 0.04, 6.0)),
        floor_mat,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 1.4, -1.2)) * Mat4::scale(Vec3::new(8.0, 3.0, 0.05)),
        wall_mat,
    );
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 2.4, 0.5)) * Mat4::scale(Vec3::new(8.0, 0.04, 6.0)),
        wall_mat,
    );

    // Three subject primitives grounded on the floor.
    s.add_node(ball, Mat4::translation(Vec3::new(-0.75, 0.28, 0.0)), steel);
    s.add_node(ball, Mat4::translation(Vec3::new(0.0, 0.28, 0.05)), brass);
    s.add_node(cyl, Mat4::translation(Vec3::new(0.78, 0.25, -0.05)), matte);

    // 1. Left: rectangular daylight softbox tilted slightly toward the spheres.
    let rect_pos = Vec3::new(-1.45, 1.05, 0.15);
    let rect_right = Vec3::new(0.0, 0.0, -1.0);
    let rect_up = Vec3::new(0.0, 1.0, 0.0);
    // right × up = (-Z × +Y) = +X (shining right onto the scene).
    let softbox_color = [0.80, 0.90, 1.0];
    s.lights.push(LightSource::rect(
        rect_pos,
        rect_right,
        rect_up,
        0.75,
        0.55,
        2_200.0,
        8.0,
        softbox_color,
    ));
    s.add_node(
        slab,
        Mat4::translation(rect_pos) * Mat4::scale(Vec3::new(0.02, 0.55, 0.75)),
        Material::emissive(softbox_color, 1.0, 38.0),
    );

    // 2. Centre: shaded pendant lamp with IES drum-shade distribution.
    let pendant_pos = Vec3::new(0.0, 1.42, 0.0);
    let warm = [1.0, 0.84, 0.62];
    s.lights.push(
        LightSource::sphere(pendant_pos, 0.05, 1_100.0, 6.0, warm).with_ies(shade_ies, -Vec3::Y),
    );
    s.add_node(
        bulb,
        Mat4::translation(pendant_pos),
        Material::unlit(warm).with_emissive(1.0),
    );
    s.add_node(
        shade,
        Mat4::translation(pendant_pos),
        Material::emissive([0.96, 0.89, 0.75], 0.92, 20.0),
    );

    // 3. Right: horizontal glowing tube emitter.
    let tube_pos = Vec3::new(1.18, 0.95, 0.10);
    let tube_color = [1.0, 0.93, 0.82];
    s.lights.push(LightSource::tube(
        tube_pos,
        Vec3::Z,
        0.85,
        0.025,
        1_350.0,
        7.0,
        tube_color,
    ));
    s.add_node(
        tube_mesh,
        Mat4::translation(tube_pos)
            * Mat4::rotation(Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2)),
        Material::emissive(tube_color, 1.0, 42.0),
    );

    Look::realistic()
        .with_render_scale(0.60)
        .apply_to_scene(&mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::LightShape;

    /// `sky_brass_scene` enables an outdoor Preetham `SkyIbl`, skips indoor
    /// auto-probes, carries a shadow-casting sun, and enables contact shadows.
    #[test]
    fn sky_brass_scene_has_outdoor_sky_ibl_and_contact_shadows() {
        let s = sky_brass_scene();
        let ibl = s.sky_ibl.as_ref().expect("outdoor SkyIbl");
        assert!(ibl.outdoor);
        assert!(ibl.sh.irradiance(Vec3::Y)[2] > ibl.sh.irradiance(Vec3::Y)[0]);
        assert!(s.probes.is_none(), "outdoor sky IBL skips indoor probes");
        assert!(s.screen_gi.contact_shadows);
        assert_eq!(s.shadows.len(), 1);
    }

    /// `area_lights_scene` registers an IES drum-shade profile and includes a
    /// rectangular softbox, an IES-shaded spherical pendant, and a tube light.
    #[test]
    fn area_lights_scene_includes_rect_ies_sphere_and_tube_lights() {
        let s = area_lights_scene();
        assert_eq!(s.ies_profiles.len(), 1);
        let has_rect = s.lights.iter().any(|l| {
            matches!(
                l,
                LightSource::Area {
                    shape: LightShape::Rect { .. },
                    ..
                }
            )
        });
        let has_ies_sphere = s.lights.iter().any(|l| {
            matches!(
                l,
                LightSource::Area {
                    shape: LightShape::Sphere { .. },
                    ies: Some(_),
                    ..
                }
            )
        });
        let has_tube = s.lights.iter().any(|l| {
            matches!(
                l,
                LightSource::Area {
                    shape: LightShape::Tube { .. },
                    ..
                }
            )
        });
        assert!(has_rect && has_ies_sphere && has_tube);
        assert!(s.screen_gi.contact_shadows);
    }
}
