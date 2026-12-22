//! Coastline terrain geometry, coastal albedo baking, sky IBL, and camera
//! preset builders for [`crate::HurricaneView`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, exp, ln, sin};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_render::camera::FirstPersonCamera;
use simbiguity_render::clouds::{CloudLayer, CloudType, CLOUD_VOLUME_ID};
use simbiguity_render::{
    Atmosphere, Daylight, Maps, Material, Mesh, NodeId, OrbitCamera, Scene, SkyIbl, Texture,
    TextureId,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};

use crate::presets::{PresetKind, COAST_X_PHYS_M, TOWN_POS_PHYS_M};
use crate::scene::{COVERAGE_TEX_SIZE, SCENE_HALF_M, SCENE_PER_PHYS};

pub(crate) fn phys_to_scene(p: Vec2) -> (f64, f64) {
    (p.x * SCENE_PER_PHYS, -p.y * SCENE_PER_PHYS)
}

pub(crate) fn phys_to_scene_vec3(p: Vec2, y: f64) -> Vec3 {
    let (x, z) = phys_to_scene(p);
    Vec3::new(x, y, z)
}

pub(crate) fn make_orbit_camera(preset: PresetKind, center_scene: Vec3) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match preset {
        PresetKind::Landfall => (
            Vec3::new(center_scene.x * 0.55 + 2200.0, 450.0, center_scene.z),
            0.16,
            1.02,
            20_500.0,
        ),
        _ => (
            Vec3::new(center_scene.x + 500.0, 450.0, center_scene.z),
            0.08,
            1.10,
            20_200.0,
        ),
    };
    OrbitCamera {
        target,
        yaw,
        pitch,
        distance,
        fov_y: 48.0f64.to_radians(),
        near: 35.0,
        far: 150_000.0,
        min_pitch: 0.14,
        max_pitch: 1.48,
        min_distance: 3_500.0,
        max_distance: 38_000.0,
    }
}

pub(crate) fn make_eye_camera(center_scene: Vec3) -> FirstPersonCamera {
    FirstPersonCamera {
        position: Vec3::new(center_scene.x + 260.0, 620.0, center_scene.z - 200.0),
        yaw: 2.35,   // Looks toward (-X, +Z), catching direct sunlight on the eyewall face
        pitch: 0.72, // ~41° upward: sunlit eyewall amphitheatre below, vivid blue sky above
        fov_y: 86.0f64.to_radians(),
        near: 10.0,
        far: 60_000.0,
        max_pitch: 84.0f64.to_radians(),
        head_bob: 0.0,
        bob_phase: 0.0,
    }
}

pub(crate) fn coast_shore_x(z: f64) -> f64 {
    let base = COAST_X_PHYS_M * SCENE_PER_PHYS;
    base + 320.0 * sin(z * 0.00035) + 180.0 * cos(z * 0.00085 + 0.6)
}

pub(crate) fn coast_height_at(x: f64, z: f64) -> f64 {
    let shore = coast_shore_x(z);
    let dist_inland = x - shore;
    if dist_inland <= -300.0 {
        -45.0
    } else if dist_inland < 0.0 {
        let t = (dist_inland + 300.0) / 300.0;
        -45.0 * (1.0 - t * t)
    } else {
        let ridge = 1.0 - exp(-dist_inland / 2600.0);
        let hills = 0.55 + 0.45 * sin(x * 0.00075 + z * 0.00055) * cos(z * 0.00045);
        14.0 + ridge * (180.0 + 130.0 * hills)
    }
}

pub(crate) fn build_box_mesh(sx: f64, sy: f64, sz: f64) -> Mesh {
    let hx = (0.5 * sx) as f32;
    let hy = (0.5 * sy) as f32;
    let hz = (0.5 * sz) as f32;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [0.0, 1.0, 0.0],
            [[-hx, hy, -hz], [-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz]],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [-hx, -hy, -hz],
                [hx, -hy, -hz],
                [hx, -hy, hz],
                [-hx, -hy, hz],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [[hx, -hy, -hz], [hx, hy, -hz], [hx, hy, hz], [hx, -hy, hz]],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [-hx, -hy, -hz],
                [-hx, -hy, hz],
                [-hx, hy, hz],
                [-hx, hy, -hz],
            ],
        ),
        (
            [0.0, 0.0, 1.0],
            [[-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz]],
        ),
        (
            [0.0, 0.0, -1.0],
            [
                [-hx, -hy, -hz],
                [-hx, hy, -hz],
                [hx, hy, -hz],
                [hx, -hy, -hz],
            ],
        ),
    ];
    let mut vertices = Vec::with_capacity(24 * 6);
    let mut indices = Vec::with_capacity(36);
    for (n, verts) in faces {
        let base = (vertices.len() / 6) as u32;
        for v in verts {
            vertices.extend_from_slice(&[v[0], v[1], v[2], n[0], n[1], n[2]]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    Mesh {
        vertices,
        surface: Vec::new(),
        indices,
    }
}

pub(crate) fn sun_direction_from_angles(elevation_deg: f64, azimuth_deg: f64) -> Vec3 {
    let el = elevation_deg.to_radians();
    let az = azimuth_deg.to_radians();
    Vec3::new(cos(el) * sin(az), sin(el), cos(el) * cos(az))
        .normalize()
        .unwrap_or(Vec3::Y)
}

pub(crate) fn outdoor_ev100(outdoor_lux: f64) -> f64 {
    let metered = (outdoor_lux.max(0.0) * 0.55).max(1e-4);
    let ev_meter = ln((metered / 2.5).max(1e-6)) / core::f64::consts::LN_2;
    (0.72 * ev_meter + 0.28 * 14.2)
        .min(ev_meter + 1.5)
        .clamp(-2.0, 15.0)
}

pub(crate) fn build_tropical_sky_ibl(
    sun_dir: Vec3,
    sun_color: [f32; 3],
    sky_color: [f32; 3],
    sky_nits: f64,
    version: u64,
) -> SkyIbl {
    let zenith = [
        f64::from(sky_color[0]) * sky_nits,
        f64::from(sky_color[1]) * sky_nits,
        f64::from(sky_color[2]) * sky_nits,
    ];
    let horizon = [
        (zenith[0] * 0.70 + f64::from(sun_color[0]) * sky_nits * 0.50).max(1.0),
        (zenith[1] * 0.78 + f64::from(sun_color[1]) * sky_nits * 0.45).max(1.0),
        (zenith[2] * 0.88 + f64::from(sun_color[2]) * sky_nits * 0.28).max(1.0),
    ];
    let sea = [zenith[0] * 0.08, zenith[1] * 0.22, zenith[2] * 0.34];

    SkyIbl::from_radiance(
        16,
        |dir| {
            let y = dir.y;
            if y < 0.0 {
                let t = (-y).clamp(0.0, 1.0);
                [
                    horizon[0] * (1.0 - t) + sea[0] * t,
                    horizon[1] * (1.0 - t) + sea[1] * t,
                    horizon[2] * (1.0 - t) + sea[2] * t,
                ]
            } else {
                let t = y.powf(0.55);
                let sun_glow = dir.dot(sun_dir).max(0.0).powi(8) * sky_nits * 0.85;
                [
                    horizon[0] * (1.0 - t) + zenith[0] * t + f64::from(sun_color[0]) * sun_glow,
                    horizon[1] * (1.0 - t) + zenith[1] * t + f64::from(sun_color[1]) * sun_glow,
                    horizon[2] * (1.0 - t) + zenith[2] * t + f64::from(sun_color[2]) * sun_glow,
                ]
            }
        },
        version,
    )
}

pub(crate) fn attach_coast_and_town(scene: &mut Scene) -> NodeId {
    let (town_x, town_z) = phys_to_scene(TOWN_POS_PHYS_M);
    let town_mesh = scene.add_mesh(build_box_mesh(110.0, 320.0, 110.0));
    let town_mat = Material::emissive([0.96, 0.38, 0.14], 0.35, 1.4);
    scene.add_node(
        town_mesh,
        Mat4::translation(Vec3::new(town_x, 180.0, town_z)),
        town_mat,
    );

    let surge_tex = scene.add_texture(Texture {
        width: 2,
        height: 2,
        pixels: [
            20, 118, 158, 255, 24, 126, 166, 255, 24, 126, 166, 255, 20, 118, 158, 255,
        ]
        .to_vec(),
        srgb: true,
    });
    let surge_mesh = scene.add_mesh(build_box_mesh(700.0, 40.0, 3800.0));
    let surge_mat = Material::textured(
        Maps {
            albedo: Some(surge_tex),
            ..Maps::NONE
        },
        0.18,
        0.0,
    );
    scene.add_node(
        surge_mesh,
        Mat4::translation(Vec3::new(town_x - 120.0, -30.0, town_z)),
        surge_mat,
    )
}

pub(crate) fn attach_lighting_and_clouds(scene: &mut Scene) -> (TextureId, Atmosphere) {
    let coverage_tex = scene.add_texture(Texture {
        width: COVERAGE_TEX_SIZE,
        height: COVERAGE_TEX_SIZE,
        pixels: vec![0u8; (COVERAGE_TEX_SIZE * COVERAGE_TEX_SIZE * 4) as usize],
        srgb: false,
    });

    // Physical tropical afternoon sun from simbiguity-sky positioned near the
    // orbital camera's mirror reflection angle for realistic ocean sun glint.
    let turb = 2.2;
    let elev_deg = match (Place::new(20.0, 0.0), UtcDateTime::new(2025, 8, 25, 14.2)) {
        (Ok(place), Ok(dt)) => solar_position(&dt, &place)
            .map(|p| p.elevation.clamp(46.0, 62.0))
            .unwrap_or(54.0),
        _ => 54.0,
    };
    let sun_dir = sun_direction_from_angles(elev_deg, 196.0);
    let sun = sunlight(elev_deg, turb).ok();
    let sun_color = sun.map_or([1.0f32, 0.97, 0.91], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(96_000.0, |s| s.lux.clamp(78_000.0, 112_000.0));
    let sky_color = [0.14f32, 0.44, 0.96];
    let sky_nits = 5800.0;

    let outdoor_lux = sun_lux * 0.65 + sky_nits * core::f64::consts::PI;
    scene.ev100 = outdoor_ev100(outdoor_lux);
    scene.set_daylight(&Daylight {
        sun_toward: sun_dir,
        sun_lux,
        sun_color,
        ambient_lux: (outdoor_lux * 0.30).max(900.0),
    });
    scene.sky_ibl = Some(build_tropical_sky_ibl(
        sun_dir, sun_color, sky_color, sky_nits, 1,
    ));

    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];
    let orbit_atmosphere = Atmosphere::from_optical_depths(
        tau_r, tau_a, turb, sun_dir, sun_color, sun_lux, sky_color, sky_nits,
    );

    scene.clouds = Some(CloudLayer {
        base_m: 360.0,
        top_m: 2200.0,
        cover: 0.90,
        kind: CloudType::Cumulonimbus,
        wind: [18.0, -10.0],
        time_s: 0.0,
        extinction: 0.0066,
        sun_direction: sun_dir,
        sun_color,
        sun_lux,
        sky_color,
        sky_nits,
        volume_id: CLOUD_VOLUME_ID,
        shadow_extent_m: SCENE_HALF_M + 2500.0,
        frame_index: 0,
        coverage_map: Some((
            coverage_tex,
            [-SCENE_HALF_M, -SCENE_HALF_M, SCENE_HALF_M, SCENE_HALF_M],
        )),
    });
    (coverage_tex, orbit_atmosphere)
}
