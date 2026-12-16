//! Coastline terrain geometry, coastal albedo baking, sky IBL, and camera
//! preset builders for [`crate::HurricaneView`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, exp, ln, sin};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_render::camera::FirstPersonCamera;
use simbiguity_render::clouds::{CloudLayer, CloudType, CLOUD_VOLUME_ID};
use simbiguity_render::{
    Daylight, Maps, Material, Mesh, NodeId, OrbitCamera, Scene, SkyIbl, Texture, TextureId,
};

use crate::ocean_textures::to_u8;
use crate::presets::{PresetKind, COAST_X_PHYS_M, TOWN_POS_PHYS_M};
use crate::scene::{COVERAGE_TEX_SIZE, SCENE_HALF_M, SCENE_PER_PHYS};

/// Resolution of the baked coastal terrain sRGB albedo texture.
const COAST_TEX_SIZE: u32 = 128;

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

/// Builds the curving eastern coastline terrain mesh (x from `+4.1 km` shelf
/// edge to `+14.0 km` inland, spanning `z = -14.0 km .. +14.0 km`).
pub(crate) fn build_coast_mesh() -> Mesh {
    const NX: usize = 40;
    const NZ: usize = 64;
    let x_min = COAST_X_PHYS_M * SCENE_PER_PHYS - 900.0;
    let x_max = SCENE_HALF_M + 3500.0;
    let z_min = -SCENE_HALF_M - 3500.0;
    let z_max = SCENE_HALF_M + 3500.0;

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let u = ix as f64 / (NX - 1) as f64;
        let v = iz as f64 / (NZ - 1) as f64;
        let x = x_min + u * (x_max - x_min);
        let z = z_min + v * (z_max - z_min);
        Vec3::new(x, coast_height_at(x, z), z)
    };

    let mut vertices = Vec::with_capacity(NX * NZ * 6);
    let mut surface = Vec::with_capacity(NX * NZ * 6);

    for iz in 0..NZ {
        let v = iz as f32 / (NZ - 1) as f32;
        for ix in 0..NX {
            let u = ix as f32 / (NX - 1) as f32;
            let p = sample_pos(ix, iz);
            let pl = sample_pos(ix.saturating_sub(1), iz);
            let pr = sample_pos((ix + 1).min(NX - 1), iz);
            let pb = sample_pos(ix, iz.saturating_sub(1));
            let pf = sample_pos(ix, (iz + 1).min(NZ - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let tang = tx.normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    let mut indices = Vec::with_capacity((NX - 1) * (NZ - 1) * 6);
    for iz in 0..(NZ - 1) {
        for ix in 0..(NX - 1) {
            let a = (iz * NX + ix) as u32;
            let b = (iz * NX + ix + 1) as u32;
            let c = ((iz + 1) * NX + ix) as u32;
            let d = ((iz + 1) * NX + ix + 1) as u32;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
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

pub(crate) fn build_coast_texture() -> Texture {
    let size = COAST_TEX_SIZE as usize;
    let x_min = COAST_X_PHYS_M * SCENE_PER_PHYS - 900.0;
    let x_max = SCENE_HALF_M + 3500.0;
    let z_min = -SCENE_HALF_M - 3500.0;
    let z_max = SCENE_HALF_M + 3500.0;
    let mut pixels = vec![255u8; size * size * 4];

    for iz in 0..size {
        let v = iz as f64 / (size - 1) as f64;
        let z = z_min + v * (z_max - z_min);
        for ix in 0..size {
            let u = ix as f64 / (size - 1) as f64;
            let x = x_min + u * (x_max - x_min);
            let h = coast_height_at(x, z);
            let dist = x - coast_shore_x(z);
            let rgb = if dist < -40.0 {
                [0.09, 0.44, 0.52]
            } else if dist < 240.0 {
                [0.82, 0.76, 0.60]
            } else if h < 130.0 {
                [0.18, 0.38, 0.19]
            } else {
                [0.24, 0.34, 0.22]
            };
            let off = (iz * size + ix) * 4;
            pixels[off] = to_u8(rgb[0]);
            pixels[off + 1] = to_u8(rgb[1]);
            pixels[off + 2] = to_u8(rgb[2]);
            pixels[off + 3] = 255;
        }
    }
    Texture {
        width: COAST_TEX_SIZE,
        height: COAST_TEX_SIZE,
        pixels,
        srgb: true,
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
    let coast_tex = scene.add_texture(build_coast_texture());
    let coast_mesh = scene.add_mesh(build_coast_mesh());
    let coast_mat = Material::textured(
        Maps {
            albedo: Some(coast_tex),
            ..Maps::NONE
        },
        0.88,
        0.0,
    );
    scene.add_node(coast_mesh, Mat4::IDENTITY, coast_mat);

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

pub(crate) fn attach_lighting_and_clouds(scene: &mut Scene) -> TextureId {
    let coverage_tex = scene.add_texture(Texture {
        width: COVERAGE_TEX_SIZE,
        height: COVERAGE_TEX_SIZE,
        pixels: vec![0u8; (COVERAGE_TEX_SIZE * COVERAGE_TEX_SIZE * 4) as usize],
        srgb: false,
    });

    let sun_dir = sun_direction_from_angles(44.0, 128.0);
    let sun_color = [1.0f32, 0.97, 0.91];
    let sun_lux = 96_000.0;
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
    coverage_tex
}
