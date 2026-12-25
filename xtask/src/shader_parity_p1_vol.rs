//! Exact `f64` Rust reference emitters for P1 atmospheric & volumetric GLSL shaders:
//! `air.frag` and `air_apply.frag`.

use std::fmt::Write as _;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::bloom::{tent, Image};
use simbiguity_render::media::{
    froxel_inject_cell, froxel_integrate_column, froxel_lookup_column, henyey_greenstein,
    rayleigh_phase, Atmosphere, DensityVolume, Froxels, Medium, Scatter,
};
use simbiguity_render::scene::{LightSource, TextureId};
use simbiguity_sky::atmosphere::air_mass;

use crate::shader_parity_json::{
    write_arr3, write_arr4_f32_slice, write_f32_slice, write_f64_slice, write_rgb_grid,
    write_rgba_grid, write_vec3,
};
use crate::shader_parity_p1::{ign_noise, smoothstep};

/// Builds an `invViewProj` matrix that maps `ndc = (0, 0, depth*2 - 1)` directly
/// onto `eye + dir * dist` at `depth = 0.5` (and along `dir` at `depth = 1.0`).
pub(crate) fn ray_inv_view_proj(eye: Vec3, dir: Vec3, dist: f64) -> Mat4 {
    let hit = eye + dir * dist;
    let far = eye + dir * (dist * 2.0);
    let dz = far - hit;
    Mat4 {
        m: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, dz.x, dz.y, dz.z, 0.0, hit.x, hit.y, hit.z, 1.0,
        ],
    }
}

/// Evaluates `air.frag`'s `render_sky_dome` calling `simbiguity_sky::atmosphere::air_mass`,
/// `media::rayleigh_phase`, and `media::henyey_greenstein`.
pub(crate) fn eval_sky_dome(atmos: &Atmosphere, eye: Vec3, dir: Vec3, origin_y: f64) -> [f64; 3] {
    const EARTH_R: f64 = 6_371_000.0;
    const ATMOS_TOP: f64 = 6_451_000.0;
    const SOLAR_LUX: f64 = 128_000.0;

    let sun_dir = atmos.sun_direction.normalize().unwrap_or(Vec3::Y);
    let hr = atmos.rayleigh_scale_height.max(1.0);
    let ha = atmos.aerosol_scale_height.max(1.0);
    let eye_alt = (eye.y + origin_y).max(1.0);
    let mu = sun_dir.dot(dir);
    let p_r = rayleigh_phase(mu);
    let p_a = henyey_greenstein(atmos.aerosol_g, mu);
    let dy = dir.y.max(0.008);
    let r0 = EARTH_R + eye_alt;
    let b = r0 * dy;
    let c = r0 * r0 - ATMOS_TOP * ATMOS_TOP;
    let s_max = (-b + float::sqrt((b * b - c).max(0.0))).max(1000.0);

    let elev_deg = float::asin(sun_dir.y.clamp(-1.0, 1.0))
        .to_degrees()
        .clamp(0.0, 90.0);
    let m_sun = air_mass(elev_deg);
    let sun_up = smoothstep(-0.04, 0.025, sun_dir.y);

    let mut in_scatter = [0.0; 3];
    let mut t = [1.0; 3];
    let mut s0 = 0.0;
    for i in 1..=16 {
        let u = i as f64 / 16.0;
        let s1 = s_max * u * u;
        let ds = s1 - s0;
        let sm = 0.5 * (s0 + s1);
        let r = float::sqrt(r0 * r0 + sm * sm + 2.0 * r0 * sm * dy);
        let alt = (r - EARTH_R).max(0.0);
        let rho_r = float::exp(-alt / hr);
        let rho_a = float::exp(-alt / ha);
        for k in 0..3 {
            let sr = atmos.rayleigh_beta[k] * rho_r;
            let sa = atmos.aerosol_beta[k] * rho_a;
            let st = sr + sa;
            let tau_sun =
                (atmos.rayleigh_beta[k] * hr * rho_r + atmos.aerosol_beta[k] * ha * rho_a) * m_sun;
            let sun_e = (SOLAR_LUX * sun_up) * float::exp(-tau_sun);
            let multi = f64::from(atmos.sky_color[k]) * (atmos.sky_nits * 0.85);
            let src = sun_e * (sr * p_r + sa * p_a) + st * multi;
            let through = float::exp(-st * ds);
            let gathered = if st > 1e-12 { (1.0 - through) / st } else { ds };
            in_scatter[k] += t[k] * src * gathered;
            t[k] *= through;
        }
        s0 = s1;
    }
    if sun_up > 0.0 && dir.y > -0.02 {
        let disc = smoothstep(0.999_45, 0.999_85, mu);
        for k in 0..3 {
            in_scatter[k] +=
                t[k] * f64::from(atmos.sun_color[k]) * (atmos.sun_lux * 2.5 * disc * sun_up);
        }
    }
    in_scatter
}

/// Evaluates `media::march` for the local fog + density-volume + 4-light `air.frag` fixture.
fn write_air_local_json(out: &mut String, jitter: f64) {
    let froxels = Froxels {
        columns: 1,
        rows: 1,
        slices: 24,
        near: 0.2,
        far: 40.0,
    };
    let mut medium = Medium::dust(0.08);
    medium.density = 0.5;
    medium.volumes.push(DensityVolume {
        min: Vec3::new(-4.0, -4.0, -14.0),
        max: Vec3::new(4.0, 4.0, -5.0),
        density: 1.5,
    });
    let lights = [
        LightSource::Sun {
            direction: Vec3::new(0.2, 0.6, -0.774_596_669_2)
                .normalize()
                .expect("unit"),
            lux: 60.0,
            color: [1.0, 0.92, 0.80],
        },
        LightSource::Point {
            position: Vec3::new(1.5, 1.0, -6.0),
            lumens: 1200.0,
            range: 15.0,
            color: [0.4, 0.8, 1.0],
        },
        LightSource::Spot {
            position: Vec3::new(-1.5, 2.0, -8.0),
            direction: Vec3::new(0.5, -0.7, -0.5).normalize().expect("unit"),
            lumens: 1800.0,
            inner: 0.35,
            outer: 0.7,
            range: 18.0,
            color: [1.0, 0.6, 0.3],
        },
        LightSource::Projector {
            position: Vec3::new(0.0, 0.5, -2.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            lux: 45.0,
            throw: 4.0,
            half_width: 0.5,
            half_height: 0.4,
            image: TextureId(0),
            blur: 0.0,
            range: 20.0,
            color: [0.6, 1.0, 0.5],
        },
    ];
    let eye = Vec3::new(0.0, 0.5, 0.0);
    let dir = Vec3::new(0.0, 0.0, -1.0);
    let dist = 18.0;
    let ambient = 12.0;
    let exposure = 0.05;

    let mut injected = Vec::with_capacity(froxels.slices as usize);
    let mut expected_inject = Vec::with_capacity(froxels.slices as usize);
    for s in 0..froxels.slices {
        let (z0, z1) = froxels.slice_bounds(s);
        let x = eye + dir * (z0 + jitter * (z1 - z0));
        let cell = froxel_inject_cell(&medium, None, &lights, ambient, 0.0, x, dir, &|_, _| 1.0);
        expected_inject.push([
            cell.in_scatter[0] * exposure,
            cell.in_scatter[1] * exposure,
            cell.in_scatter[2] * exposure,
            cell.extinction,
        ]);
        injected.push(cell);
    }
    let integrated = froxel_integrate_column(&froxels, None, eye, dir, 0.0, &injected);
    let expected_integrate: Vec<[f64; 4]> = integrated
        .iter()
        .map(|c| {
            [
                c.in_scatter[0] * exposure,
                c.in_scatter[1] * exposure,
                c.in_scatter[2] * exposure,
                c.transmittance,
            ]
        })
        .collect();
    let looked = froxel_lookup_column(&froxels, &integrated, dist);
    let local_scatter_rgb = [
        looked.in_scatter[0] * exposure,
        looked.in_scatter[1] * exposure,
        looked.in_scatter[2] * exposure,
    ];
    let local_trans = looked.transmittance[0];

    let med_unifs = medium.uniforms(&froxels);
    let inv_local = ray_inv_view_proj(eye, dir, dist);
    out.push_str("\"local\":{\"eye\":");
    write_vec3(out, eye);
    out.push_str(",\"invViewProj\":");
    write_f64_slice(out, &inv_local.m);
    let _ = write!(
        out,
        ",\"exposure\":{exposure},\"ambient\":{ambient},\"jitter\":{jitter},\"froxelAtlas\":[1,1,8,8],\"mediumUniforms\":"
    );
    write_arr4_f32_slice(out, &med_unifs);
    out.push_str(",\"lights\":[");
    for (i, l) in lights.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_f32_slice(out, &l.pack());
    }
    out.push_str("],\"expectedInject\":");
    write_rgba_grid(out, &expected_inject);
    out.push_str(",\"expectedIntegrate\":");
    write_rgba_grid(out, &expected_integrate);
    let _ = write!(
        out,
        ",\"expected\":[{},{},{},{}]}}",
        local_scatter_rgb[0], local_scatter_rgb[1], local_scatter_rgb[2], local_trans
    );
}

/// Evaluates `froxel_inject_cell`/`froxel_integrate_column`/`froxel_lookup_column` and `render_sky_dome` for the aerial + sky dome cases.
fn write_air_aerial_and_sky_json(out: &mut String, jitter: f64) {
    let atmos = Atmosphere {
        aerosol_beta: [4.2e-5, 5.1e-5, 6.4e-5],
        sun_direction: Vec3::new(0.3, 0.45, -0.841).normalize().expect("unit"),
        sun_color: [1.0, 0.94, 0.85],
        sun_lux: 85_000.0,
        sky_color: [0.30, 0.55, 0.96],
        sky_nits: 3500.0,
        turbidity: 2.5,
        enabled: true,
        ..Atmosphere::default()
    };
    let atmos_froxels = Froxels {
        columns: 1,
        rows: 1,
        slices: 32,
        near: 1.0,
        far: 5000.0,
    };
    let eye_a = Vec3::new(0.0, 120.0, 0.0);
    let dir_a = Vec3::new(0.0, 0.1, -0.994_987_437_1)
        .normalize()
        .expect("unit");
    let dist_a = 2400.0;
    let exp_a = 1e-4;
    let clear_m = Medium::default();
    let mut injected_a = Vec::with_capacity(atmos_froxels.slices as usize);
    let mut expected_inject_a = Vec::with_capacity(atmos_froxels.slices as usize);
    for s in 0..atmos_froxels.slices {
        let (z0, z1) = atmos_froxels.slice_bounds(s);
        let x = eye_a + dir_a * (z0 + jitter * (z1 - z0));
        let cell = froxel_inject_cell(&clear_m, Some(&atmos), &[], 0.0, 0.0, x, dir_a, &|_, _| 1.0);
        expected_inject_a.push([
            cell.in_scatter[0] * exp_a,
            cell.in_scatter[1] * exp_a,
            cell.in_scatter[2] * exp_a,
            cell.extinction,
        ]);
        injected_a.push(cell);
    }
    let integrated_a =
        froxel_integrate_column(&atmos_froxels, Some(&atmos), eye_a, dir_a, 0.0, &injected_a);
    let expected_integrate_a: Vec<[f64; 4]> = integrated_a
        .iter()
        .map(|c| {
            [
                c.in_scatter[0] * exp_a,
                c.in_scatter[1] * exp_a,
                c.in_scatter[2] * exp_a,
                c.transmittance,
            ]
        })
        .collect();
    let sc_atmos = froxel_lookup_column(&atmos_froxels, &integrated_a, dist_a);
    let aerial_expected = [
        sc_atmos.in_scatter[0] * exp_a,
        sc_atmos.in_scatter[1] * exp_a,
        sc_atmos.in_scatter[2] * exp_a,
        1.0,
    ];
    let sky_dirs = [
        (
            "sky_zenith",
            Vec3::new(0.0, 0.98, -0.199).normalize().expect("unit"),
        ),
        (
            "sky_horizon",
            Vec3::new(0.0, 0.08, -0.9968).normalize().expect("unit"),
        ),
        ("sky_near_sun", atmos.sun_direction),
    ];
    let atmos_unifs = atmos.uniforms(0.0);
    let inv_aerial = ray_inv_view_proj(eye_a, dir_a, dist_a);

    out.push_str(",\"aerial\":{\"eye\":");
    write_vec3(out, eye_a);
    out.push_str(",\"invViewProj\":");
    write_f64_slice(out, &inv_aerial.m);
    let _ = write!(
        out,
        ",\"exposure\":{exp_a},\"jitter\":{jitter},\"froxelAtlas\":[1,1,8,8],\"froxels\":[0,32,1,5000],\"atmosUniforms\":"
    );
    write_arr4_f32_slice(out, &atmos_unifs);
    out.push_str(",\"expectedInject\":");
    write_rgba_grid(out, &expected_inject_a);
    out.push_str(",\"expectedIntegrate\":");
    write_rgba_grid(out, &expected_integrate_a);
    let _ = write!(
        out,
        ",\"expected\":[{},{},{},{}]}},\"skyDome\":{{\"eye\":",
        aerial_expected[0], aerial_expected[1], aerial_expected[2], aerial_expected[3]
    );
    write_vec3(out, eye_a);
    let _ = write!(out, ",\"exposure\":{exp_a},\"cases\":[");
    for (i, (name, d)) in sky_dirs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let inv_s = ray_inv_view_proj(eye_a, *d, 1000.0);
        let sky = eval_sky_dome(&atmos, eye_a, *d, 0.0).map(|c| (c * exp_a).min(60000.0));
        let _ = write!(out, "{{\"name\":\"{name}\",\"invViewProj\":");
        write_f64_slice(out, &inv_s.m);
        out.push_str(",\"expected\":");
        write_arr3(out, sky);
        out.push('}');
    }
    out.push_str("]}");
}

/// Appends `"air":{...}` covering `media::march` (local fog + volume + lights),
/// `media::march_atmosphere` (combined aerial perspective), and `render_sky_dome`
/// (`simbiguity_sky::atmosphere::air_mass`).
pub(crate) fn write_air_section(out: &mut String) {
    let jitter = ign_noise(0.5, 0.5);
    out.push_str(",\"air\":{");
    write_air_local_json(out, jitter);
    write_air_aerial_and_sky_json(out, jitter);
    out.push('}');
}

/// Appends `"airApply":{...}` covering `Scatter::apply` + `tent`, sloped & flat
/// `Atmosphere::optical_length` / `transmittance`, and sky passthrough.
pub(crate) fn write_air_apply_section(out: &mut String) {
    let (w, h) = (4usize, 4usize);
    let mut scene = Vec::with_capacity(w * h);
    let mut air = Vec::with_capacity(w * h);
    let mut imgs = [
        Image::new(w, h),
        Image::new(w, h),
        Image::new(w, h),
        Image::new(w, h),
    ];
    for y in 0..h {
        for x in 0..w {
            let s = [
                0.6 + 0.1 * x as f64,
                0.4 + 0.08 * y as f64,
                0.25 + 0.05 * (x + y) as f64,
            ];
            let a = [
                0.05 + 0.02 * x as f64,
                0.08 + 0.015 * y as f64,
                0.12 + 0.01 * x as f64,
                0.55 + 0.05 * (x % 3) as f64,
            ];
            scene.push(s);
            air.push(a);
            for k in 0..4 {
                imgs[k].set(x, y, a[k]);
            }
        }
    }
    let mut expected_local = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let v = (y as f64 + 0.5) / h as f64;
            let t_med = tent(&imgs[3], u, v);
            let rgb = core::array::from_fn(|c| {
                Scatter {
                    in_scatter: tent(&imgs[c], u, v),
                    transmittance: t_med,
                }
                .apply(scene[y * w + x][c])
            });
            expected_local.push(rgb);
        }
    }

    let atmos = Atmosphere {
        aerosol_beta: [4.5e-5, 5.5e-5, 7.0e-5],
        enabled: true,
        ..Atmosphere::default()
    };
    let atmos_unifs = atmos.uniforms(100.0);
    let scene_px = [0.9, 0.7, 0.5];
    let air_px = [0.12, 0.18, 0.26, 0.82];
    let eye_sloped = Vec3::new(0.0, 50.0, 0.0);
    let dir_sloped = Vec3::new(0.0, 0.3, -0.953_939_201_4)
        .normalize()
        .expect("unit");
    let dist_sloped = 3000.0;
    let y0_s = eye_sloped.y + 100.0;
    let y1_s = eye_sloped.y + dir_sloped.y * dist_sloped + 100.0;
    let t_sloped = atmos.transmittance(dist_sloped, y0_s, y1_s);
    let exp_sloped = core::array::from_fn(|c| scene_px[c] * (air_px[3] * t_sloped[c]) + air_px[c]);

    let dir_flat = Vec3::new(0.0, 0.0, -1.0);
    let dist_flat = 2500.0;
    let t_flat = atmos.transmittance(dist_flat, y0_s, y0_s);
    let exp_flat = core::array::from_fn(|c| scene_px[c] * (air_px[3] * t_flat[c]) + air_px[c]);

    let inv_sloped = ray_inv_view_proj(eye_sloped, dir_sloped, dist_sloped);
    let inv_flat = ray_inv_view_proj(eye_sloped, dir_flat, dist_flat);

    let _ = write!(
        out,
        ",\"airApply\":{{\"width\":{w},\"height\":{h},\"scene\":"
    );
    write_rgb_grid(out, &scene);
    out.push_str(",\"air\":");
    write_rgba_grid(out, &air);
    out.push_str(",\"expectedLocal\":");
    write_rgb_grid(out, &expected_local);
    out.push_str(",\"atmosUniforms\":");
    write_arr4_f32_slice(out, &atmos_unifs);
    out.push_str(",\"scenePx\":");
    write_arr3(out, scene_px);
    let _ = write!(
        out,
        ",\"airPx\":[{},{},{},{}],\"eye\":",
        air_px[0], air_px[1], air_px[2], air_px[3]
    );
    write_vec3(out, eye_sloped);
    out.push_str(",\"invSloped\":");
    write_f64_slice(out, &inv_sloped.m);
    out.push_str(",\"expectedSloped\":");
    write_arr3(out, exp_sloped);
    out.push_str(",\"invFlat\":");
    write_f64_slice(out, &inv_flat.m);
    out.push_str(",\"expectedFlat\":");
    write_arr3(out, exp_flat);
    out.push_str(",\"expectedSky\":");
    write_arr3(out, [air_px[0], air_px[1], air_px[2]]);
    out.push('}');
}
