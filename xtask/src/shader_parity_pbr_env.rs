//! Environment, area-light, photometric, and material-extension reference
//! builders for `site/js/shaders/pbr.frag` P0 shader-vs-Rust parity checks.
//!
//! Covers `ltc.rs`, `probes/{octahedral,lookup}.rs`, `ibl.rs`, `photometry.rs`,
//! `projector.rs`, `screen_gi.rs`, `subsurface.rs`, and `catalog_material.rs`.

use std::fmt::Write as _;

use simbiguity_geometry::Aabb;
use simbiguity_math::{float, Vec3};
use simbiguity_render::brdf::{brdf_in_frame, illuminance_with_ies, schlick_f, DIELECTRIC_F0, PI};
use simbiguity_render::catalog_material::{catalog_specular_aa_roughness, triplanar_weights};
use simbiguity_render::ibl::Sh9;
use simbiguity_render::ltc::{ltc_ggx, ltc_rect_irradiance, tube_ribbon_axes, LtcTables};
use simbiguity_render::photometry::{IesId, IesProfile};
use simbiguity_render::probes::{GiBox, GiScene, ProbeGrid, ProbeSettings, Probes};
use simbiguity_render::projector;
use simbiguity_render::scene::{LightShape, LightSource, Material};
use simbiguity_render::screen_gi::{env_brdf, env_brdf_clearcoat};
use simbiguity_render::subsurface::thin_transmittance;

use crate::shader_parity_json::{
    write_arr3, write_arr4_f32, write_f32_slice, write_material_uniforms, write_u8_slice,
    write_vec3,
};
use crate::shader_parity_pbr::unit_dir;

/// Computes Lambertian LTC diffuse radiance for a dielectric under a rect light.
#[allow(clippy::too_many_arguments)]
pub fn ltc_diffuse_expected(
    point: Vec3,
    n: Vec3,
    center: Vec3,
    hr: Vec3,
    hu: Vec3,
    radiance: f64,
    two_sided: bool,
    mat: &Material,
    nv: f64,
) -> [f64; 3] {
    let e = ltc_rect_irradiance(point, n, center, hr, hu, radiance, two_sided);
    let fv = schlick_f([DIELECTRIC_F0; 3], nv);
    core::array::from_fn(|k| (1.0 - fv[k]) * f64::from(mat.color[k]) * e / PI)
}

/// Computes combined two-sided diffuse + GGX specular radiance for a tube ribbon light.
#[allow(clippy::too_many_arguments)]
pub fn ltc_tube_expected(
    point: Vec3,
    n: Vec3,
    v: Vec3,
    center: Vec3,
    axis: Vec3,
    length: f64,
    radius: f64,
    lumens: f64,
    mat: &Material,
    tables: &LtcTables,
) -> [f64; 3] {
    let nv = n.dot(v).clamp(0.0, 1.0);
    let rad = lumens / (2.0 * PI * PI * radius * length);
    let (hr, hu) = tube_ribbon_axes(point, center, axis, length * 0.5, radius);
    let diff = ltc_diffuse_expected(point, n, center, hr, hu, rad, true, mat, nv);
    let spec = ltc_ggx(
        point,
        n,
        v,
        center,
        hr,
        hu,
        [rad; 3],
        [DIELECTRIC_F0; 3],
        f64::from(mat.roughness),
        true,
        tables,
    );
    core::array::from_fn(|k| diff[k] + spec[k])
}

/// Appends `"ltcCases":[...]` for rect diffuse, horizon-clipped, backface-culled,
/// rect GGX specular, and tube ribbon area lights.
pub fn write_ltc_cases(out: &mut String, tables: &LtcTables) {
    let n = Vec3::Y;
    let point = Vec3::ZERO;
    let v = unit_dir(0.45, 0.3);
    let nv = n.dot(v).clamp(0.0, 1.0);

    out.push_str(",\"ltcCases\":[");
    let mut first = true;
    let mut push_ltc = |out: &mut String,
                        name: &str,
                        mat: &Material,
                        pt: Vec3,
                        view: Vec3,
                        use_light_lut: bool,
                        light_words: &[f32; 16],
                        expected: [f64; 3]| {
        if !first {
            out.push(',');
        }
        first = false;
        let _ = write!(out, "{{\"name\":\"{name}\",");
        write_material_uniforms(out, mat);
        out.push_str(",\"point\":");
        write_vec3(out, pt);
        out.push_str(",\"v\":");
        write_vec3(out, view);
        let _ = write!(
            out,
            ",\"useLightLut\":{},\"lightWords\":",
            if use_light_lut { 1 } else { 0 }
        );
        write_f32_slice(out, light_words);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    };

    let rect_overhead = LightSource::rect(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::X,
        Vec3::Z,
        1.0,
        1.0,
        PI * 100.0,
        f64::INFINITY,
        [1.0; 3],
    );
    let mat_overhead = Material::pbr([0.8, 0.6, 0.4], 0.7, 0.0);
    push_ltc(
        out,
        "rect_diffuse_overhead",
        &mat_overhead,
        point,
        v,
        false,
        &rect_overhead.pack(),
        ltc_diffuse_expected(
            point,
            n,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.5, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 0.5),
            100.0,
            false,
            &mat_overhead,
            nv,
        ),
    );

    let rect_horizon = LightSource::rect(
        Vec3::new(0.0, 0.2, -1.5),
        Vec3::X,
        Vec3::Y,
        2.0,
        1.2,
        PI * 2.0 * 1.2 * 80.0,
        f64::INFINITY,
        [1.0; 3],
    );
    let mat_horizon = Material::pbr([0.7, 0.75, 0.8], 0.65, 0.0);
    push_ltc(
        out,
        "rect_diffuse_horizon_clip",
        &mat_horizon,
        point,
        v,
        false,
        &rect_horizon.pack(),
        ltc_diffuse_expected(
            point,
            n,
            Vec3::new(0.0, 0.2, -1.5),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.6, 0.0),
            80.0,
            false,
            &mat_horizon,
            nv,
        ),
    );

    let r_dir_t = Vec3::new(0.8, 0.6, 0.0).normalize().expect("unit");
    let u_dir_t = Vec3::new(-0.6, 0.8, 0.0).normalize().expect("unit");
    let rect_tilted = LightSource::rect(
        Vec3::new(0.0, 0.35, -1.5),
        r_dir_t,
        u_dir_t,
        1.2,
        1.2,
        PI * 1.2 * 1.2 * 60.0,
        f64::INFINITY,
        [1.0; 3],
    );
    let mat_tilted = Material::pbr([0.6, 0.7, 0.85], 0.5, 0.0);
    push_ltc(
        out,
        "rect_diffuse_tilted_5vert",
        &mat_tilted,
        point,
        v,
        false,
        &rect_tilted.pack(),
        ltc_diffuse_expected(
            point,
            n,
            Vec3::new(0.0, 0.35, -1.5),
            r_dir_t * 0.6,
            u_dir_t * 0.6,
            60.0,
            false,
            &mat_tilted,
            nv,
        ),
    );

    let mat_back = Material::pbr([0.8, 0.8, 0.8], 0.5, 0.0);
    push_ltc(
        out,
        "rect_backface_culled",
        &mat_back,
        Vec3::new(0.0, 2.0, 0.0),
        v,
        true,
        &rect_overhead.pack(),
        [0.0; 3],
    );

    let mat_metal = Material::pbr([0.91, 0.78, 0.42], 0.35, 1.0);
    let spec_expected = ltc_ggx(
        point,
        n,
        v,
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 0.5),
        [100.0; 3],
        mat_metal.color.map(f64::from),
        0.35,
        false,
        tables,
    );
    push_ltc(
        out,
        "rect_specular_metal",
        &mat_metal,
        point,
        v,
        true,
        &rect_overhead.pack(),
        spec_expected,
    );

    let tube = LightSource::tube(
        Vec3::new(0.0, 1.4, -0.5),
        Vec3::X,
        1.6,
        0.08,
        2000.0,
        f64::INFINITY,
        [1.0; 3],
    );
    let mat_tube = Material::pbr([0.65, 0.50, 0.40], 0.40, 0.0);
    let tube_expected = ltc_tube_expected(
        point,
        n,
        v,
        Vec3::new(0.0, 1.4, -0.5),
        Vec3::X,
        1.6,
        0.08,
        2000.0,
        &mat_tube,
        tables,
    );
    push_ltc(
        out,
        "tube_combined",
        &mat_tube,
        point,
        v,
        true,
        &tube.pack(),
        tube_expected,
    );

    out.push(']');
}

/// Builds a small deterministic 2m³ colour-walled GI room with an interior
/// partition and bakes a 2×2×2 [`Probes`] grid exercising Chebyshev occlusion.
pub fn build_probe_parity_scene() -> Probes {
    let room = Aabb {
        min: Vec3::new(0.0, 0.0, 0.0),
        max: Vec3::new(2.0, 2.0, 2.0),
    };
    let boxes = vec![
        GiBox {
            bounds: Aabb {
                min: Vec3::new(-0.1, -0.1, -0.1),
                max: Vec3::new(2.1, 0.0, 2.1),
            },
            albedo: [0.6, 0.6, 0.6],
            emission: [0.0; 3],
        },
        GiBox {
            bounds: Aabb {
                min: Vec3::new(-0.1, 2.0, -0.1),
                max: Vec3::new(2.1, 2.1, 2.1),
            },
            albedo: [0.8, 0.8, 0.8],
            emission: [12.0, 10.0, 7.0],
        },
        GiBox {
            bounds: Aabb {
                min: Vec3::new(-0.1, 0.0, -0.1),
                max: Vec3::new(0.0, 2.0, 2.1),
            },
            albedo: [0.8, 0.15, 0.1],
            emission: [0.0; 3],
        },
        GiBox {
            bounds: Aabb {
                min: Vec3::new(2.0, 0.0, -0.1),
                max: Vec3::new(2.1, 2.0, 2.1),
            },
            albedo: [0.1, 0.65, 0.75],
            emission: [0.0; 3],
        },
        GiBox {
            bounds: Aabb {
                min: Vec3::new(0.0, 0.0, -0.1),
                max: Vec3::new(2.0, 2.0, 0.0),
            },
            albedo: [0.7, 0.65, 0.5],
            emission: [0.0; 3],
        },
        GiBox {
            bounds: Aabb {
                min: Vec3::new(0.6, 0.0, 0.0),
                max: Vec3::new(0.7, 1.2, 0.9),
            },
            albedo: [0.3, 0.3, 0.35],
            emission: [0.0; 3],
        },
    ];
    let gi_scene = GiScene::new(
        boxes,
        vec![LightSource::Point {
            position: Vec3::new(1.3, 1.7, 1.2),
            lumens: 900.0,
            range: f64::INFINITY,
            color: [1.0, 0.95, 0.85],
        }],
    );
    let mut probes = Probes::new(
        ProbeGrid::in_cell(&room, 1.0),
        ProbeSettings {
            rays_per_probe: 64,
            rays_per_frame: 512,
            ..ProbeSettings::default()
        },
    );
    for _ in 0..4 {
        probes.update(&gi_scene);
    }
    probes
}

/// Appends `"probes":{...}` containing the baked atlas, uniforms, and 4 lookup cases.
pub fn write_probe_cases(out: &mut String) {
    let probes = build_probe_parity_scene();
    let (atlas_w, atlas_h) = probes.atlas_size();
    let mut texels = Vec::new();
    probes.write_texels(&mut texels);
    let uniforms = probes.uniforms();

    let _ = write!(
        out,
        ",\"probes\":{{\"atlasWidth\":{atlas_w},\"atlasHeight\":{atlas_h},\"uniforms\":["
    );
    for (i, u) in uniforms.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr4_f32(out, *u);
    }
    out.push_str("],\"texels\":");
    write_f32_slice(out, &texels);
    out.push_str(",\"ambientFallback\":7.5,\"cases\":[");

    let queries = [
        ("center_up", Vec3::new(1.0, 1.0, 1.0), Vec3::Y),
        (
            "near_occluded_probe0",
            Vec3::new(0.75, 0.75, 0.75),
            Vec3::new(0.4, 0.8, 0.44).normalize().expect("unit"),
        ),
        (
            "oct_lower_hemisphere",
            Vec3::new(1.2, 0.9, 1.3),
            Vec3::new(0.3, -0.4, -0.86).normalize().expect("unit"),
        ),
        ("outside_coverage", Vec3::new(5.0, 1.0, 1.0), Vec3::Y),
    ];
    for (i, (name, pt, n)) in queries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let expected = probes.irradiance_or(7.5, *pt, *n);
        let _ = write!(out, "{{\"name\":\"probe_{name}\",\"point\":");
        write_vec3(out, *pt);
        out.push_str(",\"normal\":");
        write_vec3(out, *n);
        out.push_str(",\"expectedIrradiance\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push_str("]}");
}

/// Builds an asymmetric synthetic sky-plus-sun [`Sh9`] harmonic environment.
pub fn build_sky_sh() -> Sh9 {
    let sun_dir = Vec3::new(0.4, 0.7, 0.59).normalize().expect("unit");
    Sh9::from_radiance(16, |d| {
        let up = d.y.max(0.0);
        let sun = d.dot(sun_dir).max(0.0);
        let sun_glow = sun * sun * sun * sun * 8.0;
        [
            1.5 + 2.0 * (1.0 - up) + sun_glow,
            2.5 + 3.0 * up + 0.8 * sun_glow,
            4.0 + 6.0 * up + 0.4 * sun_glow,
        ]
    })
}

/// Computes expected Sky-IBL + clearcoat indirect radiance (`o_color`) matching `pbr.frag`.
pub fn ibl_clearcoat_indirect_expected(
    sh: &Sh9,
    n: Vec3,
    v: Vec3,
    color: [f64; 3],
    rough: f64,
    coat: f64,
    coat_rough: f64,
) -> [f64; 3] {
    let nv = n.dot(v).clamp(0.0, 1.0);
    let irr = sh.irradiance(n);
    let f0 = [DIELECTRIC_F0; 3];
    let base_spec = env_brdf(f0, rough, nv);
    let (eb_spec, coat_fc) = env_brdf_clearcoat(f0, rough, nv, coat, coat_rough);
    core::array::from_fn(|k| {
        let diff = (1.0 - base_spec[k]) * color[k] * (1.0 - coat_fc) * irr[k] / PI;
        let spec = eb_spec[k] * irr[k] / PI;
        diff + spec
    })
}

/// Appends `"ibl":{...}` containing packed `Sh9` uniforms, directional irradiance
/// cases, and the Sky-IBL clearcoat indirect parity case.
pub fn write_ibl_cases(out: &mut String) {
    let sh = build_sky_sh();
    let packed = sh.pack_uniforms(true);

    out.push_str(",\"ibl\":{\"shUniforms\":[");
    for (i, u) in packed.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr4_f32(out, *u);
    }
    out.push_str("],\"cases\":[");
    let normals = [
        ("zenith", Vec3::Y),
        ("nadir", -Vec3::Y),
        ("east", Vec3::X),
        (
            "tilted_sunward",
            Vec3::new(0.4, 0.7, 0.59).normalize().expect("unit"),
        ),
        (
            "tilted_opposite",
            Vec3::new(-0.6, 0.3, -0.74).normalize().expect("unit"),
        ),
    ];
    for (i, (name, n)) in normals.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let expected = sh.irradiance(*n);
        let _ = write!(out, "{{\"name\":\"sky_sh_{name}\",\"normal\":");
        write_vec3(out, *n);
        out.push_str(",\"expectedIrradiance\":");
        write_arr3(out, expected);
        out.push('}');
    }

    let coat_n = Vec3::Y;
    let coat_v = unit_dir(0.5, 0.3);
    let color = [0.42, 0.26, 0.13];
    let rough = 0.55;
    let coat = 1.0;
    let coat_rough = 0.12;
    let expected_coat =
        ibl_clearcoat_indirect_expected(&sh, coat_n, coat_v, color, rough, coat, coat_rough);
    out.push_str("],\"clearcoatIndirect\":{\"normal\":");
    write_vec3(out, coat_n);
    out.push_str(",\"v\":");
    write_vec3(out, coat_v);
    let _ = write!(
        out,
        ",\"color\":[{},{},{}],\"roughness\":{rough},\"clearcoat\":{coat},\"clearcoatRoughness\":{coat_rough},\"expected\":",
        color[0], color[1], color[2]
    );
    write_arr3(out, expected_coat);
    out.push_str("}}");
}

/// Appends `"iesCases":[...]` testing drum-shade and downlight IES polar rows.
pub fn write_ies_cases(out: &mut String, drum: &IesProfile, down: &IesProfile) {
    let profiles = [drum.clone(), down.clone()];
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;
    let v = Vec3::Y;
    let mat = Material::pbr([0.8, 0.8, 0.8], 0.8, 0.0);

    out.push_str(",\"iesCases\":[");
    let mut first = true;
    for (p_idx, (prof_name, ies_id)) in [("drum_shade", IesId(0)), ("downlight", IesId(1))]
        .iter()
        .enumerate()
    {
        let light = LightSource::Area {
            position: Vec3::new(0.0, 2.0, 0.0),
            shape: LightShape::Point,
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
            axis: -Vec3::Y,
            ies: Some(*ies_id),
        };
        let packed = light.pack();
        for &deg in &[0.0f64, 45.0, 80.0] {
            if !first {
                out.push(',');
            }
            first = false;
            let rad = deg.to_radians();
            let dist = 2.0;
            let pt = Vec3::new(dist * rad.sin(), 2.0 - dist * rad.cos(), 0.0);
            let l = (Vec3::new(0.0, 2.0, 0.0) - pt).normalize().expect("unit");
            let e = illuminance_with_ies(&light, pt, n, &profiles);
            let expected = brdf_in_frame(n, t, b, v, l, &mat, None).map(|c| c * e);
            let _ = write!(
                out,
                "{{\"name\":\"ies_{prof_name}_{deg:.0}deg\",\"profileIndex\":{p_idx},"
            );
            write_material_uniforms(out, &mat);
            out.push_str(",\"point\":");
            write_vec3(out, pt);
            out.push_str(",\"v\":");
            write_vec3(out, v);
            out.push_str(",\"lightWords\":");
            write_f32_slice(out, &packed);
            out.push_str(",\"expected\":");
            write_arr3(out, expected);
            out.push('}');
        }
    }
    out.push(']');
}

/// Evaluates expected radiance on a wall under a 2×2 NEAREST projector slide.
#[allow(clippy::too_many_arguments)]
pub fn projector_point_expected(
    pos: Vec3,
    axis: Vec3,
    hw: f64,
    hh: f64,
    lux: f64,
    throw: f64,
    pt: Vec3,
    wall_n: Vec3,
    wall_t: Vec3,
    wall_b: Vec3,
    v: Vec3,
    mat: &Material,
    proj_texels: &[[u8; 4]; 4],
) -> [f64; 3] {
    match projector::picture_coords(pos, axis, hw, hh, pt) {
        None => [0.0; 3],
        Some([u, vv]) => {
            let ix = usize::from(u >= 0.5);
            let iy = usize::from(vv >= 0.5);
            let px = proj_texels[iy * 2 + ix];
            let tint = [
                f64::from(px[0]) / 255.0,
                f64::from(px[1]) / 255.0,
                f64::from(px[2]) / 255.0,
            ];
            let e = projector::illuminance(pos, axis, lux, throw, hw, hh, pt, wall_n);
            let l = (pos - pt).normalize().expect("unit");
            let b_rgb = brdf_in_frame(wall_n, wall_t, wall_b, v, l, mat, None);
            core::array::from_fn(|k| b_rgb[k] * e * tint[k])
        }
    }
}

/// Appends `"projector":{...}` verifying inside-quadrant UV lookup, outside frustum, and behind-light culling.
pub fn write_projector_cases(out: &mut String) {
    let proj_texels: [[u8; 4]; 4] = [
        [255, 51, 26, 255],
        [26, 255, 51, 255],
        [51, 26, 255, 255],
        [255, 255, 51, 255],
    ];
    let pos = Vec3::new(0.0, 1.0, 0.0);
    let axis = -Vec3::Z;
    let hw = 0.5;
    let hh = 0.25;
    let lux = 50.0;
    let throw = 3.0;
    let light = LightSource::Projector {
        position: pos,
        direction: axis,
        lux,
        throw,
        half_width: hw,
        half_height: hh,
        blur: 0.0,
        range: f64::INFINITY,
        color: [1.0; 3],
        image: simbiguity_render::TextureId(0),
    };
    let packed = light.pack();
    let wall_n = Vec3::Z;
    let wall_t = Vec3::X;
    let wall_b = Vec3::Y;
    let v = Vec3::Z;
    let mat = Material::pbr([1.0, 1.0, 1.0], 0.9, 0.0);

    out.push_str(",\"projector\":{\"width\":2,\"height\":2,\"pixels\":");
    let flat: Vec<u8> = proj_texels.iter().flat_map(|p| *p).collect();
    write_u8_slice(out, &flat);
    out.push_str(",\"lightWords\":");
    write_f32_slice(out, &packed);
    out.push_str(",\"cases\":[");

    let pts = [
        ("quad_bl", Vec3::new(-0.75, 0.625, -3.0)),
        ("quad_tr", Vec3::new(0.75, 1.375, -3.0)),
        ("outside_right", Vec3::new(2.0, 1.0, -3.0)),
        ("behind_light", Vec3::new(0.0, 1.0, 2.0)),
    ];
    for (i, (name, pt)) in pts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let expected = projector_point_expected(
            pos,
            axis,
            hw,
            hh,
            lux,
            throw,
            *pt,
            wall_n,
            wall_t,
            wall_b,
            v,
            &mat,
            &proj_texels,
        );
        let _ = write!(out, "{{\"name\":\"proj_{name}\",");
        write_material_uniforms(out, &mat);
        out.push_str(",\"point\":");
        write_vec3(out, *pt);
        out.push_str(",\"normal\":");
        write_vec3(out, wall_n);
        out.push_str(",\"v\":");
        write_vec3(out, v);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push_str("]}");
}

/// Appends `"screenGiCases":[...]` for `env_brdf` and `env_brdf_clearcoat` read from `o_surface`.
pub fn write_screen_gi_cases(out: &mut String) {
    out.push_str(",\"screenGiCases\":[");
    let cases = [
        (
            "dielectric_head_on",
            [0.4, 0.5, 0.6],
            0.3,
            0.0,
            0.0,
            0.0,
            0.95,
        ),
        (
            "metal_rough_grazing",
            [0.91, 0.78, 0.42],
            0.75,
            1.0,
            0.0,
            0.0,
            0.25,
        ),
        (
            "clearcoat_mid",
            [0.42, 0.26, 0.13],
            0.65,
            0.0,
            1.0,
            0.12,
            0.55,
        ),
        (
            "clearcoat_metal_grazing",
            [0.85, 0.35, 0.25],
            0.4,
            1.0,
            0.75,
            0.2,
            0.2,
        ),
    ];
    for (i, (name, color, rough, metallic, coat, coat_rough, nv)) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let f0 = core::array::from_fn(|k| DIELECTRIC_F0 * (1.0 - *metallic) + color[k] * *metallic);
        let expected_spec = if *coat > 0.0 {
            env_brdf_clearcoat(f0, *rough, *nv, *coat, *coat_rough).0
        } else {
            env_brdf(f0, *rough, *nv)
        };
        let sin_v = float::sqrt((1.0 - nv * nv).max(0.0));
        let v = Vec3::new(sin_v, *nv, 0.0);
        let mat = Material::pbr(color.map(|c| c as f32), *rough as f32, *metallic as f32)
            .with_clearcoat(*coat as f32, *coat_rough as f32);
        let _ = write!(out, "{{\"name\":\"env_{name}\",");
        write_material_uniforms(out, &mat);
        out.push_str(",\"v\":");
        write_vec3(out, v);
        out.push_str(",\"expectedSpec\":");
        write_arr3(out, expected_spec);
        out.push('}');
    }
    out.push(']');
}

/// Computes the backlit view + wrap geometric factor used by `pbr.frag` thin subsurface transmission.
pub fn subsurface_backlit_term(n: Vec3, v: Vec3, l_back: Vec3) -> f64 {
    let back_h = (l_back + n * 0.35).normalize().expect("unit");
    let view_back = v.dot(-back_h).clamp(0.0, 1.0).powi(3);
    let wrap_back = ((-n).dot(l_back) * 0.5 + 0.5).clamp(0.0, 1.0);
    0.55 * view_back + 0.35 * wrap_back
}

/// Appends `"subsurfaceCases":[...]` for thin-object subsurface transmittance (`thin_transmittance`).
pub fn write_subsurface_cases(out: &mut String) {
    let n = Vec3::Y;
    let v = Vec3::new(0.2, 0.979795897, 0.0).normalize().expect("unit");
    let l_back = Vec3::new(-0.2, -0.979795897, 0.0)
        .normalize()
        .expect("unit");
    let lux = 20.0;
    let trans_term = subsurface_backlit_term(n, v, l_back);

    out.push_str(",\"subsurfaceCases\":[");
    let cases = [
        (
            "skin_thin",
            [0.85, 0.65, 0.55],
            [0.0048, 0.0017, 0.0011],
            0.006,
        ),
        (
            "wax_medium",
            [0.95, 0.85, 0.65],
            [0.012, 0.008, 0.004],
            0.02,
        ),
        (
            "marble_thick",
            [0.9, 0.9, 0.88],
            [0.009, 0.007, 0.006],
            0.045,
        ),
    ];
    for (i, (name, color, d, thickness)) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let thin_t = thin_transmittance(*thickness, *d);
        let expected_surface =
            core::array::from_fn(|k| color[k] * thin_t[k] * trans_term * lux / PI);
        let _ = write!(out, "{{\"name\":\"sss_{name}\",\"color\":");
        write_arr3(out, *color);
        out.push_str(",\"d\":");
        write_arr3(out, *d);
        let _ = write!(out, ",\"thickness\":{thickness},\"v\":");
        write_vec3(out, v);
        out.push_str(",\"l\":");
        write_vec3(out, l_back);
        let _ = write!(out, ",\"lux\":{lux},\"expectedSurface\":");
        write_arr3(out, expected_surface);
        out.push('}');
    }
    out.push(']');
}

/// Appends `"triplanarCases":[...]` for `catalog_material::triplanar_weights`.
pub fn write_triplanar_cases(out: &mut String) {
    out.push_str(",\"triplanarCases\":[");
    let normals = [
        ("axis_x", Vec3::X),
        ("axis_y", Vec3::Y),
        ("axis_z", Vec3::Z),
        (
            "diag_xy",
            Vec3::new(1.0, 1.0, 0.0).normalize().expect("unit"),
        ),
        (
            "bevel_xyz",
            Vec3::new(0.6, 0.7, 0.38729833).normalize().expect("unit"),
        ),
        (
            "steep_yz",
            Vec3::new(0.15, 0.5, 0.8529361).normalize().expect("unit"),
        ),
    ];
    for (i, (name, n)) in normals.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let w = triplanar_weights(*n);
        let _ = write!(out, "{{\"name\":\"triplanar_{name}\",\"normal\":");
        write_vec3(out, *n);
        out.push_str(",\"expectedWeights\":");
        write_arr3(out, w);
        out.push('}');
    }
    out.push(']');
}

/// Computes the exact pixel-centre normal `n00` and exact screen-space normal
/// derivatives `(dn_dx, dn_dy)` for a 2×2 WebGL2 quad whose vertex normals are
/// `(±kx, 1, ±ky)` over NDC `[-1, 1]²`.
pub fn quad_normal_derivatives(kx: f64, ky: f64) -> (Vec3, Vec3, Vec3) {
    let n00 = Vec3::new(-0.5 * kx, 1.0, -0.5 * ky)
        .normalize()
        .unwrap_or(Vec3::Y);
    let n10 = Vec3::new(0.5 * kx, 1.0, -0.5 * ky)
        .normalize()
        .unwrap_or(Vec3::Y);
    let n01 = Vec3::new(-0.5 * kx, 1.0, 0.5 * ky)
        .normalize()
        .unwrap_or(Vec3::Y);
    (n00, n10 - n00, n01 - n00)
}

/// Evaluates the expected specular-AA widened perceptual roughness and direct
/// radiance for a single parity case under a directional light of `lux` along `l`.
#[allow(clippy::too_many_arguments)]
pub fn specular_aa_expected_radiance(
    n: Vec3,
    v: Vec3,
    l: Vec3,
    lux: f64,
    mat: &Material,
    normal_strength: f64,
    normal_bz: u8,
    dn_dx: Vec3,
    dn_dy: Vec3,
) -> (f64, [f64; 3]) {
    let raw_len = (f64::from(normal_bz) - 128.0) / 127.0;
    let r_aa = catalog_specular_aa_roughness(
        f64::from(mat.roughness),
        normal_strength,
        raw_len,
        dn_dx,
        dn_dy,
    );
    let coat_aa = if mat.clearcoat > 0.0 {
        catalog_specular_aa_roughness(
            f64::from(mat.clearcoat_roughness),
            normal_strength,
            raw_len,
            dn_dx,
            dn_dy,
        )
    } else {
        f64::from(mat.clearcoat_roughness)
    };
    let sheen_aa = if mat.sheen_color.iter().any(|&c| c > 0.0) {
        catalog_specular_aa_roughness(
            f64::from(mat.sheen_roughness),
            normal_strength,
            raw_len,
            dn_dx,
            dn_dy,
        )
    } else {
        f64::from(mat.sheen_roughness)
    };
    let mut eff = *mat;
    eff.roughness = r_aa as f32;
    eff.clearcoat_roughness = coat_aa as f32;
    eff.sheen_roughness = sheen_aa as f32;
    // Tangent frame matching pbr.frag (t = normalize(vec3(1,0,0) - n*n.x), b = cross(n,t)*(-1)).
    let t_raw = Vec3::X - n * n.x;
    let t = t_raw.normalize().unwrap_or(Vec3::X);
    let b = -n.cross(t);
    let e = lux * n.dot(l).max(0.0);
    let rgb = brdf_in_frame(n, t, b, v, l, &eff, None).map(|c| c * e);
    (r_aa, rgb)
}

/// Appends `"specularAaCases":[...]` verifying Toksvig filtered-normal-length
/// and Tokuyoshi & Kaplanyan (2019) screen-space normal-derivative roughness
/// widening across GGX, clearcoat, sheen, planar, and triplanar paths.
pub fn write_specular_aa_cases(out: &mut String) {
    out.push_str(",\"specularAaCases\":[");
    let v = unit_dir(0.45, 0.35);
    let l = unit_dir(0.45, 3.49); // close to specular half-vector so roughness widening moves peak strongly
    let lux = 20.0;

    struct SpecAaCase<'a> {
        name: &'a str,
        mat: Material,
        normal_strength: f64,
        normal_bz: u8,
        triplanar: bool,
        kx: f64,
        ky: f64,
    }

    let cases = [
        SpecAaCase {
            name: "flat_neutral_identity",
            mat: Material::pbr([0.85, 0.72, 0.40], 0.20, 1.0),
            normal_strength: 1.0,
            normal_bz: 255,
            triplanar: false,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "toksvig_planar_ggx",
            mat: Material::pbr([0.85, 0.72, 0.40], 0.20, 1.0),
            normal_strength: 1.0,
            normal_bz: 235,
            triplanar: false,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "toksvig_strength_half",
            mat: Material::pbr([0.85, 0.72, 0.40], 0.20, 1.0),
            normal_strength: 0.5,
            normal_bz: 225,
            triplanar: false,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "toksvig_strength_zero",
            mat: Material::pbr([0.85, 0.72, 0.40], 0.20, 1.0),
            normal_strength: 0.0,
            normal_bz: 215,
            triplanar: false,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "toksvig_triplanar_ggx",
            mat: Material::pbr([0.75, 0.55, 0.35], 0.22, 1.0),
            normal_strength: 1.0,
            normal_bz: 232,
            triplanar: true,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "toksvig_clearcoat",
            mat: Material::pbr([0.30, 0.20, 0.12], 0.55, 0.0).with_clearcoat(1.0, 0.10),
            normal_strength: 1.0,
            normal_bz: 235,
            triplanar: false,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "toksvig_sheen",
            mat: Material::pbr([0.65, 0.60, 0.52], 0.85, 0.0).with_sheen([0.85, 0.82, 0.76], 0.25),
            normal_strength: 1.0,
            normal_bz: 230,
            triplanar: false,
            kx: 0.0,
            ky: 0.0,
        },
        SpecAaCase {
            name: "geo_deriv_only",
            mat: Material::pbr([0.85, 0.72, 0.40], 0.18, 1.0),
            normal_strength: 1.0,
            normal_bz: 255,
            triplanar: false,
            kx: 0.36,
            ky: 0.28,
        },
        SpecAaCase {
            name: "toksvig_plus_geo_combined",
            mat: Material::pbr([0.42, 0.26, 0.13], 0.24, 0.0).with_clearcoat(0.9, 0.10),
            normal_strength: 1.0,
            normal_bz: 238,
            triplanar: false,
            kx: 0.30,
            ky: 0.24,
        },
    ];

    for (i, c) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let (n00, dn_dx, dn_dy) = quad_normal_derivatives(c.kx, c.ky);
        let (expected_roughness, expected_rgb) = specular_aa_expected_radiance(
            n00,
            v,
            l,
            lux,
            &c.mat,
            c.normal_strength,
            c.normal_bz,
            dn_dx,
            dn_dy,
        );
        let _ = write!(out, "{{\"name\":\"specaa_{}\",", c.name);
        write_material_uniforms(out, &c.mat);
        out.push_str(",\"v\":");
        write_vec3(out, v);
        out.push_str(",\"l\":");
        write_vec3(out, l);
        let _ = write!(
            out,
            ",\"lux\":{lux},\"normalStrength\":{},\"normalBz\":{},\"triplanar\":{},\"kx\":{},\"ky\":{},\"expectedRoughness\":{expected_roughness},\"expected\":",
            c.normal_strength,
            c.normal_bz,
            if c.triplanar { "true" } else { "false" },
            c.kx,
            c.ky,
        );
        write_arr3(out, expected_rgb);
        out.push('}');
    }
    out.push(']');
}
