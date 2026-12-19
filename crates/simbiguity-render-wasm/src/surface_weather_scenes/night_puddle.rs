//! Calm night puddle reflecting a warm lit mullioned window (`#scene=nightpuddle`).

use simbiguity_math::float::sin_cos;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::clouds::{CloudLayer, CloudNoiseVolume};
use simbiguity_render::{LightSource, Look, Material, Mesh, Scene, Shadow, SkyIbl, SurfaceWeather};
use simbiguity_sky::{sunlight, PreethamSky};

use crate::lighting_scenes::eval_preetham_radiance;

use super::{add_boxes, build_day_sky, capture_street_probe, MatSpec};

impl MatSpec {
    #[inline(never)]
    pub(super) fn finish_outdoor_sun(
        s: &mut Scene,
        el: f64,
        az: f64,
        cloud: f32,
        seed: u64,
        min_lux: f64,
    ) {
        let (ibl, sun_dir, sun_lux, sun_color) = build_day_sky(el, az, cloud, seed);
        s.lights.push(LightSource::Sun {
            direction: sun_dir,
            lux: sun_lux.max(min_lux),
            color: sun_color,
        });
        s.shadows.push(Shadow {
            light: 0,
            size: simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
        });
        s.sky_ibl = Some(ibl);
    }

    #[inline(never)]
    pub(super) fn add_points(s: &mut Scene, lights: &[([f32; 3], f32, f32, [f32; 3])]) {
        for &(p, lumens, range, color) in lights {
            s.lights.push(LightSource::Point {
                position: Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])),
                lumens: f64::from(lumens),
                range: f64::from(range),
                color,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub(crate) fn build_clouded_sky(
        el_deg: f64,
        az_deg: f64,
        turbidity: f64,
        cloud_alt: f64,
        cloud_cov: f32,
        sun_atten: f64,
        sky_scale: f64,
        sky_nits: f64,
        min_cloud_lux: f64,
        fallback_col: [f32; 3],
        horizon_col: [f64; 3],
        vol_seed: u64,
        ibl_seed: u64,
    ) -> (SkyIbl, Vec3, f64, [f32; 3]) {
        let (se, ce) = sin_cos(el_deg.to_radians());
        let (sa, ca) = sin_cos(az_deg.to_radians());
        let sun_dir = Vec3::new(ce * sa, se, ce * ca)
            .normalize()
            .unwrap_or(Vec3::Y);
        let (base_lux, sun_color) = match sunlight(el_deg, turbidity) {
            Ok(b) => (
                b.lux,
                [b.color[0] as f32, b.color[1] as f32, b.color[2] as f32],
            ),
            Err(_) => (52_000.0, fallback_col),
        };
        let sun_lux = base_lux * sun_atten;
        let sky = PreethamSky::new(el_deg, az_deg, turbidity).ok();
        let mut clouds = CloudLayer::cumulus(cloud_alt, f64::from(cloud_cov));
        clouds.sun_direction = sun_dir;
        clouds.sun_lux = sun_lux.max(min_cloud_lux);
        clouds.sun_color = sun_color;
        clouds.sky_nits = sky_nits;
        let vol = CloudNoiseVolume::generate(vol_seed, 16);
        let ibl = SkyIbl::from_sky_and_clouds(
            24,
            |d| {
                let r = eval_preetham_radiance(sky.as_ref(), sun_dir, d, horizon_col);
                [r[0] * sky_scale, r[1] * sky_scale, r[2] * sky_scale]
            },
            Some((&clouds, &vol)),
            ibl_seed,
        )
        .with_outdoor(true);
        (ibl, sun_dir, sun_lux, sun_color)
    }
}

/// Calm night puddle reflecting a warm golden lit mullioned apartment/cafe
/// window at a grazing street angle (`#scene=nightpuddle`).
#[inline(never)]
pub fn night_puddle_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 3.2;
    s.ambient_lux = 3.2;
    s.clear = [0.015, 0.022, 0.045, 1.0];
    s.surface_weather = SurfaceWeather {
        rain_rate_mm_h: 0.0,
        time_since_rain_s: 900.0,
        soak: 0.96,
        puddle_level: 0.98,
        dust: 0.12,
        ..SurfaceWeather::NONE
    };

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let pole = s.add_mesh(Mesh::cylinder(0.055, 3.2, 20));
    let globe = s.add_mesh(Mesh::sphere(0.14, 20, 28));

    const SPECS: &[MatSpec] = &[
        MatSpec::catalog("slate", 41, 0.68, true)
            .tint([0.22, 0.24, 0.28])
            .outdoor(0.65)
            .puddle(0.68),
        MatSpec::catalog("slate", 42, 0.02, true)
            .polished()
            .tint([0.14, 0.16, 0.20])
            .outdoor(0.55)
            .puddle(1.0)
            .full_sheet(),
        MatSpec::catalog("sandstone", 43, 0.76, true)
            .tint([0.46, 0.43, 0.40])
            .puddle(0.35),
        MatSpec::catalog("brick", 44, 0.84, true),
        MatSpec::catalog("walnut", 45, 0.58, true),
    ];
    const EMISSIVES: &[([f32; 3], f32, f32)] = &[
        ([1.0, 0.62, 0.20], 0.18, 92.0),
        ([1.0, 0.74, 0.38], 0.18, 38.0),
    ];
    let mats = MatSpec::build_list(SPECS, EMISSIVES);
    let dark_wood = mats[4];
    let lamp_glow = Material::emissive([1.0, 0.78, 0.42], 0.15, 190.0);
    // 0 asphalt, 1 mirror_puddle, 2 kerb, 3 brick, 4 dark_wood, 5 warm_glass, 6 soft_upper.
    const BOXES: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.05, -0.5], [10.0, 0.10, 10.0], 0),
        ([0.0, 0.002, -0.80], [4.2, 0.004, 4.4], 1),
        ([0.0, 0.06, -3.05], [9.0, 0.12, 0.9], 2),
        ([0.0, 2.4, -3.9], [9.0, 5.0, 0.6], 3),
        ([-4.1, 2.3, -1.0], [0.6, 4.8, 7.0], 3),
        ([4.1, 2.3, -1.0], [0.6, 4.8, 7.0], 3),
        ([0.0, 1.50, -3.57], [2.40, 1.56, 0.06], 5),
        ([0.0, 0.66, -3.48], [2.68, 0.12, 0.26], 2),
        ([0.0, 2.32, -3.52], [2.62, 0.12, 0.16], 4),
        ([-1.24, 1.50, -3.52], [0.12, 1.66, 0.16], 4),
        ([1.24, 1.50, -3.52], [0.12, 1.66, 0.16], 4),
        ([-0.40, 1.50, -3.51], [0.065, 1.56, 0.10], 4),
        ([0.40, 1.50, -3.51], [0.065, 1.56, 0.10], 4),
        ([0.0, 1.55, -3.51], [2.40, 0.065, 0.10], 4),
        ([-1.85, 3.25, -3.57], [0.95, 1.05, 0.06], 6),
        ([-1.85, 3.25, -3.52], [0.05, 1.05, 0.08], 4),
        ([1.85, 3.25, -3.57], [0.95, 1.05, 0.06], 6),
        ([1.85, 3.25, -3.52], [0.05, 1.05, 0.08], 4),
    ];
    add_boxes(&mut s, slab, &mats, BOXES);
    s.add_node(
        pole,
        Mat4::translation(Vec3::new(-2.35, 1.60, -2.55)),
        dark_wood,
    );
    s.add_node(
        globe,
        Mat4::translation(Vec3::new(-2.35, 3.25, -2.55)),
        lamp_glow,
    );

    // Warm light spilling out of the window + streetlamp + cool moonlight sky IBL.
    const POINTS: &[([f32; 3], f32, f32, [f32; 3])] = &[
        ([0.0, 1.52, -3.05], 2_600.0, 12.0, [1.0, 0.70, 0.30]),
        ([-2.35, 3.25, -2.55], 1_900.0, 14.0, [1.0, 0.80, 0.48]),
    ];
    MatSpec::add_points(&mut s, POINTS);
    let moon_dir = Vec3::new(0.4, 0.65, 0.64).normalize().unwrap_or(Vec3::Y);
    s.lights.push(LightSource::Sun {
        direction: moon_dir,
        lux: 4.5,
        color: [0.58, 0.72, 1.0],
    });
    s.shadows.push(Shadow {
        light: 0,
        size: 0.18,
    });

    let night_ibl = SkyIbl::from_radiance(
        24,
        |d| {
            let up = d.y.max(0.0);
            let hor = (1.0 - up) * (1.0 - up);
            [0.35 + 0.55 * hor, 0.55 + 0.75 * hor, 1.35 + 1.10 * hor]
        },
        2026,
    )
    .with_outdoor(true);
    s.sky_ibl = Some(night_ibl);

    Look::realistic()
        .with_render_scale(0.65)
        .apply_to_scene(&mut s);

    capture_street_probe(
        &mut s,
        [0.0, 0.85, -1.2],
        [-3.8, 0.0, -3.6],
        [3.8, 4.6, 2.8],
        1.0,
    );
    s
}
