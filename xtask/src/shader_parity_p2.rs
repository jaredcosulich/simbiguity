//! Exact `f64` Rust reference emitters for P2 optical & particulate fragment GLSL
//! shaders (`transmission.frag`, `bloom_down.frag`, `bloom_up.frag`, `motes.frag`),
//! plus the top-level `p2_reference_json()` aggregator.

use std::fmt::Write as _;

use simbiguity_math::Vec3;
use simbiguity_render::bloom::{downsample, upsample_mix, Image};
use simbiguity_render::brdf::{
    beer_lambert, dispersed_ior, fresnel_dielectric_exact, ggx_d, refract, visibility,
    MIN_ROUGHNESS, PI,
};
use simbiguity_render::media::{henyey_greenstein, light_source_term};
use simbiguity_render::motes::Motes;
use simbiguity_render::scene::{LightSource, MeshId, TextureId};

use crate::shader_parity_json::{write_arr3, write_f32_slice, write_rgb_grid, write_vec3};
use crate::shader_parity_p2_inst::{write_grass_section, write_impostor_section};
use crate::shader_parity_p2_post::{
    write_depth_section, write_dof_section, write_motion_blur_section,
};
use crate::shader_parity_p2_vert::{write_ocean_section, write_terrain_section};

/// Computes all P2 GLSL shader Rust reference payloads (`transmission.frag`,
/// `bloom_down.frag`, `bloom_up.frag`, `motes.frag`, `dof.frag`,
/// `motion_blur.frag`, `depth.frag`, `terrain.vert`, `ocean.vert`,
/// `impostor.vert`, `grass.vert`) and serializes compact JSON.
pub fn p2_reference_json() -> String {
    let mut out = String::with_capacity(512 * 1024);
    out.push_str(
        "{\"target\":\"p2\",\"sources\":[\
        \"crates/simbiguity-render/src/brdf.rs\",\
        \"crates/simbiguity-render/src/bloom.rs\",\
        \"crates/simbiguity-render/src/motes.rs\",\
        \"crates/simbiguity-render/src/media.rs\",\
        \"crates/simbiguity-render/src/projector.rs\",\
        \"crates/simbiguity-render/src/physical_camera.rs\",\
        \"crates/simbiguity-render/src/shadow.rs\",\
        \"crates/simbiguity-render/src/clipmap.rs\",\
        \"crates/simbiguity-render/src/ocean.rs\",\
        \"crates/simbiguity-render/src/probes/octahedral.rs\",\
        \"crates/simbiguity-render/src/scene.rs\",\
        \"crates/simbiguity-plants/src/grass.rs\"]",
    );

    write_transmission_section(&mut out);
    write_bloom_section(&mut out);
    write_motes_section(&mut out);
    write_dof_section(&mut out);
    write_motion_blur_section(&mut out);
    write_depth_section(&mut out);
    write_terrain_section(&mut out);
    write_ocean_section(&mut out);
    write_impostor_section(&mut out);
    write_grass_section(&mut out);

    out.push('}');
    out
}

/// Evaluates linear gradient background `(u, v, 0.35 + 0.5 * u)` clamped to `[0.002, 0.998]`.
pub(crate) fn bg_grad_rgb(u: f64, v: f64) -> [f64; 3] {
    let cu = u.clamp(0.002, 0.998);
    let cv = v.clamp(0.002, 0.998);
    [cu, cv, 0.35 + 0.5 * cu]
}

/// Evaluates `transmission.frag` using `brdf.rs` (`refract`, `fresnel_dielectric_exact`,
/// `beer_lambert`, `dispersed_ior`, `ggx_d`, `visibility`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_transmission_case(
    entering: bool,
    eye: Vec3,
    rough: f64,
    transmission: f64,
    ior: f64,
    sigma_a: [f64; 3],
    dispersion: f64,
    back_dist: f64,
    color: [f64; 3],
    light_dir: Vec3,
    light_lux: f64,
    ambient: f64,
    exposure: f64,
) -> [f64; 3] {
    let n = Vec3::Z;
    let v = eye.normalize().expect("unit");
    let nv = n.dot(v).clamp(0.0, 1.0);
    let r = rough.clamp(MIN_ROUGHNESS, 1.0);
    let a = r * r;
    let (eta_i, eta_t) = if entering { (1.0, ior) } else { (ior, 1.0) };
    let mut f = fresnel_dielectric_exact(nv, eta_i, eta_t);
    let front_dist = eye.length();
    let thickness = if entering {
        if back_dist > front_dist {
            back_dist - front_dist
        } else {
            0.0
        }
    } else {
        front_dist
    };
    let refr_dist = if entering { thickness.max(0.08) } else { 0.9 };
    let refr_uv = |ei: f64, et: f64| -> (f64, f64, bool) {
        match refract(v, n, ei / et) {
            None => (0.5, 0.5, true),
            Some(t) => {
                let p = t * refr_dist;
                (p.x * 0.25 + 0.5, p.y * 0.25 + 0.5, false)
            }
        }
    };
    let (bg, any_tir) = if dispersion > 1e-4 {
        let nr = dispersed_ior(ior, dispersion, 650.0);
        let ng = dispersed_ior(ior, dispersion, 550.0);
        let nb = dispersed_ior(ior, dispersion, 450.0);
        let (ur, vr, tr) = refr_uv(
            if entering { 1.0 } else { nr },
            if entering { nr } else { 1.0 },
        );
        let (ug, vg, tg) = refr_uv(
            if entering { 1.0 } else { ng },
            if entering { ng } else { 1.0 },
        );
        let (ub, vb, tb) = refr_uv(
            if entering { 1.0 } else { nb },
            if entering { nb } else { 1.0 },
        );
        (
            [
                bg_grad_rgb(ur, vr)[0],
                bg_grad_rgb(ug, vg)[1],
                bg_grad_rgb(ub, vb)[2],
            ],
            tr && tg && tb,
        )
    } else {
        let (u, vv, tir) = refr_uv(eta_i, eta_t);
        (bg_grad_rgb(u, vv), tir)
    };
    if any_tir {
        f = 1.0;
    }
    let trans = beer_lambert(sigma_a, thickness);
    let nl = n.dot(light_dir).max(0.0);
    let spec_nits = if nl > 0.0 && light_lux > 0.0 {
        let h = (v + light_dir).normalize().expect("unit");
        let nh = n.dot(h).clamp(0.0, 1.0);
        let vh = v.dot(h).clamp(0.0, 1.0);
        let fl = fresnel_dielectric_exact(vh, eta_i, eta_t);
        ggx_d(nh, a) * visibility(nv, nl, a) * fl * light_lux * nl
    } else {
        0.0
    };
    let env_refl = if !entering {
        let refl = n * (2.0 * n.dot(v)) - v;
        let p = refl * 1.2;
        let ru = p.x * 0.25 + 0.5;
        let rv = p.y * 0.25 + 0.5;
        let on_screen = (0.0..=1.0).contains(&ru) && (0.0..=1.0).contains(&rv);
        let under = [0.04, 0.14, 0.19].map(|c| c * ambient.max(12.0) / PI * exposure);
        if on_screen {
            let rs = bg_grad_rgb(ru, rv);
            core::array::from_fn(|k| under[k] * 0.15 + rs[k] * trans[k] * 0.85)
        } else {
            under
        }
    } else {
        [ambient / PI * exposure; 3]
    };
    core::array::from_fn(|k| {
        let transmitted = bg[k] * trans[k] * color[k] * (1.0 - f);
        let reflected = spec_nits * exposure + env_refl[k] * f;
        let opaque = (1.0 - f) * color[k] * (ambient / PI * exposure);
        (opaque + reflected) * (1.0 - transmission) + (transmitted + reflected) * transmission
    })
}

/// Appends `"transmission":{...}` testing entering refraction, Beer-Lambert,
/// Cauchy dispersion, back-face TIR, GGX specular, and partial transmission.
pub(crate) fn write_transmission_section(out: &mut String) {
    let light_dir = Vec3::new(0.25, 0.35, 0.902_773_5)
        .normalize()
        .expect("unit");
    let light_lux = 12.0;
    let ambient = 4.0;
    let exposure = 0.25;
    let light_pack = LightSource::Sun {
        direction: light_dir,
        lux: light_lux,
        color: [1.0, 1.0, 1.0],
    }
    .pack();
    let tir_angle = 55.0_f64.to_radians();
    let cases = [
        (
            "entering_glass",
            true,
            Vec3::new(0.4, 0.2, 1.5),
            0.0,
            1.0,
            1.5,
            [0.8, 0.2, 0.1],
            0.0,
            2.15,
            [0.95, 0.98, 1.0],
        ),
        (
            "dispersive_crystal",
            true,
            Vec3::new(1.3, 0.45, 0.9),
            0.0,
            1.0,
            1.75,
            [0.05, 0.05, 0.05],
            0.12,
            3.2,
            [1.0, 1.0, 1.0],
        ),
        (
            "backface_tir",
            false,
            Vec3::new(tir_angle.sin() * 1.4, 0.0, tir_angle.cos() * 1.4),
            0.0,
            1.0,
            1.5,
            [0.2, 0.1, 0.05],
            0.0,
            0.0,
            [1.0, 1.0, 1.0],
        ),
        (
            "partial_transmission",
            true,
            Vec3::new(0.2, 0.1, 1.5),
            0.0,
            0.45,
            1.5,
            [0.4, 0.2, 0.1],
            0.0,
            2.0,
            [0.8, 0.6, 0.5],
        ),
    ];

    let _ = write!(
        out,
        ",\"transmission\":{{\"ambient\":{ambient},\"exposure\":{exposure},\"light\":"
    );
    write_f32_slice(out, &light_pack);
    out.push_str(",\"cases\":[");
    for (i, &(name, entering, eye, rough, tr, ior, sigma, disp, back_d, col)) in
        cases.iter().enumerate()
    {
        if i > 0 {
            out.push(',');
        }
        let expected = eval_transmission_case(
            entering, eye, rough, tr, ior, sigma, disp, back_d, col, light_dir, light_lux, ambient,
            exposure,
        );
        let _ = write!(
            out,
            "{{\"name\":\"{name}\",\"entering\":{entering},\"eye\":"
        );
        write_vec3(out, eye);
        let _ = write!(
            out,
            ",\"surface\":[{rough},0.0,{tr},{ior}],\"attenuation\":[{},{},{},{disp}],\
            \"backDist\":{back_d},\"color\":[{},{},{},1.0],\"expected\":",
            sigma[0], sigma[1], sigma[2], col[0], col[1], col[2]
        );
        write_arr3(out, expected);
        out.push('}');
    }
    out.push_str("]}");
}

/// Appends `"bloom":{...}` testing `bloom_down.frag` (`bloom::downsample` single
/// and dual-source) and `bloom_up.frag` (`bloom::upsample_mix` + `tent`).
pub(crate) fn write_bloom_section(out: &mut String) {
    let (w, h) = (8usize, 8usize);
    let mut s0 = [Image::new(w, h), Image::new(w, h), Image::new(w, h)];
    let mut s1 = [Image::new(w, h), Image::new(w, h), Image::new(w, h)];
    let mut s0_rgb = Vec::with_capacity(w * h);
    let mut s1_rgb = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let a = [
                0.2 + 0.4 * ((x * 3 + y) % 5) as f64,
                0.1 + 0.3 * ((x + y * 2) % 4) as f64,
                0.5 + 0.25 * ((x ^ y) % 3) as f64,
            ];
            let b = [
                if x == 3 && y == 4 {
                    4.0
                } else {
                    0.1 * x as f64
                },
                if x == 5 && y == 2 {
                    3.0
                } else {
                    0.08 * y as f64
                },
                0.05 * (x + y) as f64,
            ];
            s0_rgb.push(a);
            s1_rgb.push(b);
            for c in 0..3 {
                s0[c].set(x, y, a[c]);
                s1[c].set(x, y, b[c]);
            }
        }
    }
    let d0: [Image; 3] = core::array::from_fn(|c| downsample(&s0[c]));
    let mut down_single = Vec::with_capacity(16);
    for y in 0..4 {
        for x in 0..4 {
            down_single.push([d0[0].get(x, y), d0[1].get(x, y), d0[2].get(x, y)]);
        }
    }
    let (w0, w1) = (0.3, 0.7);
    let comb: [Image; 3] = core::array::from_fn(|c| {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.set(x, y, s0[c].get(x, y) * w0 + s1[c].get(x, y) * w1);
            }
        }
        downsample(&img)
    });
    let mut down_dual = Vec::with_capacity(16);
    for y in 0..4 {
        for x in 0..4 {
            down_dual.push([comb[0].get(x, y), comb[1].get(x, y), comb[2].get(x, y)]);
        }
    }
    let spread = 0.65;
    let up_ch: [Image; 3] = core::array::from_fn(|c| upsample_mix(&d0[c], &s0[c], spread));
    let mut up_expected = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            up_expected.push([up_ch[0].get(x, y), up_ch[1].get(x, y), up_ch[2].get(x, y)]);
        }
    }

    let _ = write!(
        out,
        ",\"bloom\":{{\"width\":{w},\"height\":{h},\"w0\":{w0},\"w1\":{w1},\"spread\":{spread},\"src0\":"
    );
    write_rgb_grid(out, &s0_rgb);
    out.push_str(",\"src1\":");
    write_rgb_grid(out, &s1_rgb);
    out.push_str(",\"expectedDownSingle\":");
    write_rgb_grid(out, &down_single);
    out.push_str(",\"expectedDownDual\":");
    write_rgb_grid(out, &down_dual);
    out.push_str(",\"expectedUp\":");
    write_rgb_grid(out, &up_expected);
    out.push('}');
}

/// Appends `"motes":{...}` verifying `motes.frag` Henyey-Greenstein scattering,
/// projector `in_frame` clipping, spot/point/sun lights, and rim falloff.
pub(crate) fn write_motes_section(out: &mut String) {
    let cloud = Motes::new(MeshId(0), 4, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 0.01, 7);
    let albedo = cloud.albedo.map(f64::from);
    let g = cloud.g;
    let eye = Vec3::new(0.0, 1.0, 4.0);
    let exposure = 0.04;
    let ambient = 8.0;

    let sun = LightSource::Sun {
        direction: Vec3::new(0.2, 0.3, -0.932_737_9).normalize().expect("unit"),
        lux: 90.0,
        color: [1.0, 0.95, 0.85],
    };
    let spot = LightSource::Spot {
        position: Vec3::new(0.0, 2.5, 0.0),
        direction: Vec3::new(0.0, -1.0, 0.0),
        lumens: 1500.0,
        inner: 0.3,
        outer: 0.65,
        range: 10.0,
        color: [0.9, 0.7, 0.4],
    };
    let proj = LightSource::Projector {
        position: Vec3::new(0.0, 1.0, 3.0),
        direction: Vec3::new(0.0, 0.0, -1.0),
        lux: 120.0,
        throw: 3.0,
        half_width: 0.4,
        half_height: 0.3,
        image: TextureId(0),
        blur: 0.0,
        range: 12.0,
        color: [0.5, 0.9, 1.0],
    };
    let cases = [
        ("mote_sun_forward", Vec3::new(0.0, 1.0, 0.0), Vec3::Z, &sun),
        (
            "mote_spot_angled_rim",
            Vec3::new(0.1, 1.0, 0.0),
            Vec3::new(0.5, 0.0, 0.866_025_4).normalize().expect("unit"),
            &spot,
        ),
        (
            "mote_projector_inside",
            Vec3::new(0.2, 1.1, 0.0),
            Vec3::Z,
            &proj,
        ),
        (
            "mote_projector_outside",
            Vec3::new(2.2, 1.0, 0.0),
            Vec3::Z,
            &proj,
        ),
    ];

    let _ = write!(
        out,
        ",\"motes\":{{\"albedo\":[{},{},{}],\"g\":{g},\"eye\":",
        albedo[0], albedo[1], albedo[2]
    );
    write_vec3(out, eye);
    let _ = write!(
        out,
        ",\"exposure\":{exposure},\"ambient\":{ambient},\"cases\":["
    );
    for (i, &(name, pos, normal, light)) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let to_eye = (eye - pos).normalize().expect("unit");
        let view_dir = -to_eye;
        let edge = normal.dot(to_eye).clamp(0.0, 1.0);
        let col = match *light {
            LightSource::Sun { color, .. }
            | LightSource::Spot { color, .. }
            | LightSource::Projector { color, .. }
            | LightSource::Point { color, .. }
            | LightSource::Area { color, .. } => color.map(f64::from),
        };
        let term = light_source_term(light, pos, view_dir, g, 1.0);
        let _ = henyey_greenstein(g, 1.0);
        let expected = core::array::from_fn(|k| {
            let s = ambient / (4.0 * PI) + col[k] * term;
            albedo[k] * s * exposure * edge * edge
        });
        let packed = light.pack();
        let _ = write!(out, "{{\"name\":\"{name}\",\"pos\":");
        write_vec3(out, pos);
        out.push_str(",\"normal\":");
        write_vec3(out, normal);
        out.push_str(",\"light\":");
        write_f32_slice(out, &packed);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push_str("]}");
}
