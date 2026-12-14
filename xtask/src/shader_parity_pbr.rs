//! Exact `f64` Rust reference emitter for all P0 `site/js/shaders/pbr.frag`
//! shader-vs-Rust parity checks.
//!
//! Emits structured JSON consumed by `scripts/shader-parity/pbr-runner.js` so
//! zero PBR, LTC, probe, IBL, IES, projector, screen-GI, subsurface, or
//! triplanar math is duplicated in JavaScript.

use std::fmt::Write as _;

use simbiguity_colour::metals::metal_by_id;
use simbiguity_math::{float, Vec3};
use simbiguity_render::brdf::{
    ambient, brdf_in_frame, diffuse_transmission, ggx_d, illuminance, metal_fresnel_lut,
    multiscatter_lut, multiscatter_scale, point_candela, range_window, sample_fresnel_lut,
    schlick_f, sphere_light_irradiance, sphere_light_representative_point, thin_film_lut,
    visibility, ThinFilm, DIELECTRIC_F0, MIN_ROUGHNESS, PI,
};
use simbiguity_render::ltc::LtcTables;
use simbiguity_render::photometry::IesProfile;
use simbiguity_render::scene::{LightSource, Material, Texture};

use crate::shader_parity_json::{
    write_arr3, write_f32_slice, write_material_uniforms, write_texture, write_vec3,
};
use crate::shader_parity_pbr_baked::write_baked_cases;
use crate::shader_parity_pbr_env::{
    write_ibl_cases, write_ies_cases, write_ltc_cases, write_probe_cases, write_projector_cases,
    write_screen_gi_cases, write_specular_aa_cases, write_subsurface_cases, write_triplanar_cases,
};

/// Shared baked LUT assets emitted once per `shader-parity-ref pbr` payload.
pub struct PbrSharedAssets {
    pub ess_lut: Texture,
    pub gold_lut: Texture,
    pub iron_film_lut: Texture,
    pub ltc_tables: LtcTables,
    pub ies_drum: IesProfile,
    pub ies_down: IesProfile,
    pub ies_row_count: usize,
    pub ltc_atlas_width: u32,
    pub ltc_atlas_height: u32,
    pub ltc_atlas: Vec<f32>,
}

/// Converts polar `(theta, phi)` angles (radians, Y-up) to a unit direction.
pub fn unit_dir(theta: f64, phi: f64) -> Vec3 {
    let (s, c) = float::sin_cos(theta);
    let (sp, cp) = float::sin_cos(phi);
    Vec3::new(s * cp, c, s * sp)
}

/// Bakes the shared Rust LUTs (`ess`, conductor Fresnel, thin-film Fresnel,
/// LTC + IES packed atlas) used by `pbr.frag` parity cases.
pub fn build_shared_pbr_assets() -> PbrSharedAssets {
    let ess_lut = multiscatter_lut();
    let gold = metal_by_id("gold").expect("gold metal optical constants");
    let gold_lut = metal_fresnel_lut(gold);
    let iron_film = ThinFilm::iron_oxide();
    let iron_film_lut = thin_film_lut(&iron_film);

    let ltc_tables = LtcTables::default_tables();
    let ies_drum = IesProfile::drum_shade();
    let ies_down = IesProfile::downlight();
    let ies_rows = vec![
        ies_drum.bake_polar_row(ltc_tables.size * 2),
        ies_down.bake_polar_row(ltc_tables.size * 2),
    ];
    let ies_row_count = ies_rows.len();
    let (ltc_atlas_width, ltc_atlas_height, ltc_atlas) = ltc_tables.pack_atlas(&ies_rows);

    PbrSharedAssets {
        ess_lut,
        gold_lut,
        iron_film_lut,
        ltc_tables,
        ies_drum,
        ies_down,
        ies_row_count,
        ltc_atlas_width,
        ltc_atlas_height,
        ltc_atlas,
    }
}

/// Appends `"assets":{...}` for the baked PBR LUTs.
pub fn write_shared_pbr_assets_json(out: &mut String, assets: &PbrSharedAssets) {
    out.push_str(",\"assets\":{\"essLut\":");
    write_texture(out, &assets.ess_lut);
    out.push_str(",\"goldFresnelLut\":");
    write_texture(out, &assets.gold_lut);
    out.push_str(",\"ironFilmLut\":");
    write_texture(out, &assets.iron_film_lut);
    let _ = write!(
        out,
        ",\"lightLut\":{{\"width\":{},\"height\":{},\"ltcSize\":{},\"iesRows\":{},\"texels\":",
        assets.ltc_atlas_width,
        assets.ltc_atlas_height,
        assets.ltc_tables.size,
        assets.ies_row_count
    );
    write_f32_slice(out, &assets.ltc_atlas);
    out.push_str("}}");
}

/// Evaluates isotropic Cook-Torrance + Lambert BRDF with an explicit baked
/// Fresnel LUT (matching the GPU's 8-bit LUT quantization).
pub fn brdf_with_fresnel_lut(
    n: Vec3,
    v: Vec3,
    l: Vec3,
    mat: &Material,
    flut: &Texture,
    film_v: f64,
) -> [f64; 3] {
    let nv = n.dot(v);
    let nl = n.dot(l);
    if nv <= 0.0 || nl <= 0.0 {
        return [0.0; 3];
    }
    let Some(h) = (v + l).normalize() else {
        return [0.0; 3];
    };
    let nh = n.dot(h).clamp(0.0, 1.0);
    let vh = v.dot(h).clamp(0.0, 1.0);
    let r = f64::from(mat.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let a = r * r;
    let metallic = f64::from(mat.metallic).clamp(0.0, 1.0);
    let color = mat.color.map(f64::from);
    let f = sample_fresnel_lut(flut, vh, film_v);
    let dv = ggx_d(nh, a) * visibility(nv, nl, a);
    let td = f64::from(mat.transmission_diffuse).clamp(0.0, 1.0);
    let tr = f64::from(mat.transmission).clamp(0.0, 1.0);
    core::array::from_fn(|k| {
        let diffuse = color[k] * (1.0 - metallic) * (1.0 - tr) * (1.0 - td) / PI;
        (1.0 - f[k]) * diffuse + dv * f[k]
    })
}

/// Evaluates metallic multiscatter radiance using the combined LTC+IES atlas
/// `E_ss` channel (`u_lightLutParams.w = 1` branch in `pbr.frag`).
pub fn multiscatter_combined_lut_expected(
    n: Vec3,
    v: Vec3,
    l: Vec3,
    mat: &Material,
    ltc_tables: &LtcTables,
    lux: f64,
) -> [f64; 3] {
    let nv = n.dot(v).clamp(0.0, 1.0);
    let nl = n.dot(l).clamp(0.0, 1.0);
    if nv <= 0.0 || nl <= 0.0 {
        return [0.0; 3];
    }
    let Some(h) = (v + l).normalize() else {
        return [0.0; 3];
    };
    let r = f64::from(mat.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let a = r * r;
    let nh = n.dot(h).clamp(0.0, 1.0);
    let vh = v.dot(h).clamp(0.0, 1.0);
    let f0 = mat.color.map(f64::from);
    let f = schlick_f(f0, vh);
    let dv = ggx_d(nh, a) * visibility(nv, nl, a);
    let (_, ess_ltc, _) = ltc_tables.sample(r, nv);
    let ms = multiscatter_scale(f0, ess_ltc);
    let e = lux * nl;
    core::array::from_fn(|k| dv * f[k] * ms[k] * e)
}

/// Evaluates expected combined diffuse + representative-point specular radiance
/// for a finite-radius sphere light.
#[allow(clippy::too_many_arguments)]
pub fn sphere_light_expected_radiance(
    point: Vec3,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    center: Vec3,
    radius: f64,
    lumens: f64,
    range: f64,
    mat: &Material,
) -> [f64; 3] {
    let d = (center - point).length();
    let e_diff = sphere_light_irradiance(point, n, center, radius, lumens, range);
    let r_val = f64::from(mat.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let a = r_val * r_val;
    let (l_rep, norm_sq) = sphere_light_representative_point(point, n, v, center, radius, a);
    let a_eff = simbiguity_math::clamp_f64(a + radius / (2.0 * d), a, 1.0);
    let r_eff = float::sqrt(a_eff) as f32;
    let metallic = f64::from(mat.metallic).clamp(0.0, 1.0);
    let color = mat.color.map(f64::from);
    let f0 = color.map(|c| DIELECTRIC_F0 * (1.0 - metallic) + c * metallic);
    let fv = schlick_f(f0, n.dot(v).clamp(0.0, 1.0));
    let d_lobe: [f64; 3] =
        core::array::from_fn(|k| (1.0 - fv[k]) * color[k] * (1.0 - metallic) / PI);

    let spec_mat = Material::pbr(mat.color, r_eff, mat.metallic);
    let full_rep = brdf_in_frame(n, t, b, v, l_rep, &spec_mat, None);
    let mut s_lobe = [0.0; 3];
    if n.dot(l_rep) > 0.0 && n.dot(v) > 0.0 {
        if let Some(h) = (v + l_rep).normalize() {
            let vh = v.dot(h).clamp(0.0, 1.0);
            let fh = schlick_f(f0, vh);
            for k in 0..3 {
                let diff_rep = (1.0 - fh[k]) * color[k] * (1.0 - metallic) / PI;
                s_lobe[k] = (full_rep[k] - diff_rep).max(0.0);
            }
        }
    }
    let e_spec = (point_candela(lumens) / (d * d))
        * range_window(d, range)
        * n.dot(l_rep).max(0.0)
        * norm_sq;
    core::array::from_fn(|k| d_lobe[k] * e_diff + s_lobe[k] * e_spec)
}

/// Computes all P0 `pbr.frag` Rust reference payloads and serializes compact JSON.
pub fn pbr_reference_json() -> String {
    let mut out = String::with_capacity(256 * 1024);
    out.push_str("{\"target\":\"pbr\",\"sources\":[\"crates/simbiguity-render/src/brdf.rs\",\"crates/simbiguity-render/src/brdf_layers.rs\",\"crates/simbiguity-render/src/brdf_fresnel.rs\",\"crates/simbiguity-render/src/ltc.rs\",\"crates/simbiguity-render/src/probes/octahedral.rs\",\"crates/simbiguity-render/src/probes/lookup.rs\",\"crates/simbiguity-render/src/ibl.rs\",\"crates/simbiguity-render/src/photometry.rs\",\"crates/simbiguity-render/src/projector.rs\",\"crates/simbiguity-render/src/screen_gi.rs\",\"crates/simbiguity-render/src/subsurface.rs\",\"crates/simbiguity-render/src/catalog_material.rs\",\"crates/simbiguity-render/src/bake/sampling.rs\"]");

    let assets = build_shared_pbr_assets();
    write_shared_pbr_assets_json(&mut out, &assets);
    write_direct_brdf_cases(&mut out, &assets);
    write_ambient_cases(&mut out);
    write_sphere_light_cases(&mut out);
    write_spot_range_cases(&mut out);
    write_ltc_cases(&mut out, &assets.ltc_tables);
    write_probe_cases(&mut out);
    write_ibl_cases(&mut out);
    write_ies_cases(&mut out, &assets.ies_drum, &assets.ies_down);
    write_projector_cases(&mut out);
    write_screen_gi_cases(&mut out);
    write_subsurface_cases(&mut out);
    write_triplanar_cases(&mut out);
    write_specular_aa_cases(&mut out);
    write_baked_cases(&mut out);

    out.push('}');
    out
}

/// Appends `"brdfCases":[...]` covering base dielectric/metal, non-1.5 IOR,
/// clearcoat, sheen, anisotropy, multiscatter (both LUT paths), 1D/2D Fresnel
/// LUTs, combined layered materials, and diffuse transmission.
pub fn write_direct_brdf_cases(out: &mut String, assets: &PbrSharedAssets) {
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;
    let lux = 10.0;

    out.push_str(",\"brdfCases\":[");
    let mut first = true;
    let mut push_case = |out: &mut String,
                         name: &str,
                         group: &str,
                         mat: &Material,
                         v: Vec3,
                         l: Vec3,
                         fresnel_kind: &str,
                         film_thickness_nm: f64,
                         film_max_nm: f64,
                         expected: [f64; 3]| {
        if !first {
            out.push(',');
        }
        first = false;
        let _ = write!(out, "{{\"name\":\"{name}\",\"group\":\"{group}\",");
        write_material_uniforms(out, mat);
        out.push_str(",\"v\":");
        write_vec3(out, v);
        out.push_str(",\"l\":");
        write_vec3(out, l);
        let _ = write!(
            out,
            ",\"lux\":{lux},\"fresnelLut\":\"{fresnel_kind}\",\"filmThicknessNm\":{film_thickness_nm},\"filmMaxNm\":{film_max_nm},\"expected\":"
        );
        write_arr3(out, expected);
        out.push('}');
    };

    let angles = [
        ("head_on", unit_dir(0.25, 0.2), unit_dir(0.4, 2.5)),
        ("mid", unit_dir(0.65, 0.9), unit_dir(0.7, 3.8)),
        ("grazing", unit_dir(1.2, 1.4), unit_dir(0.5, 4.7)),
    ];

    let dielectric = Material::pbr([0.45, 0.30, 0.18], 0.45, 0.0);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &dielectric, None).map(|c| c * e);
        push_case(
            out,
            &format!("dielectric_{tag}"),
            "base",
            &dielectric,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let high_ior = Material::pbr([0.35, 0.45, 0.65], 0.30, 0.0).with_ior(1.8);
    {
        let (v, l) = (unit_dir(0.35, 0.2), unit_dir(0.35, 3.1));
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &high_ior, None).map(|c| c * e);
        push_case(
            out,
            "dielectric_high_ior",
            "base",
            &high_ior,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let metal = Material::pbr([0.91, 0.78, 0.42], 0.25, 1.0);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &metal, None).map(|c| c * e);
        push_case(
            out,
            &format!("metal_{tag}"),
            "base",
            &metal,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let coat = Material::pbr([0.42, 0.26, 0.13], 0.65, 0.0).with_clearcoat(1.0, 0.11);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &coat, None).map(|c| c * e);
        push_case(
            out,
            &format!("clearcoat_{tag}"),
            "clearcoat",
            &coat,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let sheen = Material::pbr([0.22, 0.03, 0.05], 0.90, 0.0).with_sheen([0.92, 0.34, 0.40], 0.35);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &sheen, None).map(|c| c * e);
        push_case(
            out,
            &format!("sheen_{tag}"),
            "sheen",
            &sheen,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let aniso_pos = Material::pbr([0.72, 0.74, 0.77], 0.36, 1.0).with_anisotropy(0.85, 0.4);
    let aniso_neg = Material::pbr([0.72, 0.74, 0.77], 0.36, 1.0).with_anisotropy(-0.70, 1.1);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb_p = brdf_in_frame(n, t, b, v, l, &aniso_pos, None).map(|c| c * e);
        push_case(
            out,
            &format!("aniso_pos_{tag}"),
            "anisotropy",
            &aniso_pos,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb_p,
        );
        let rgb_n = brdf_in_frame(n, t, b, v, l, &aniso_neg, None).map(|c| c * e);
        push_case(
            out,
            &format!("aniso_neg_{tag}"),
            "anisotropy",
            &aniso_neg,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb_n,
        );
    }

    let ms_gold = Material::pbr([1.0, 0.766, 0.336], 0.95, 1.0).with_multiscatter(true);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &ms_gold, Some(&assets.ess_lut)).map(|c| c * e);
        push_case(
            out,
            &format!("multiscatter_{tag}"),
            "multiscatter",
            &ms_gold,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    {
        let (v, l) = (unit_dir(0.65, 0.9), unit_dir(0.7, 3.8));
        let rgb = multiscatter_combined_lut_expected(n, v, l, &ms_gold, &assets.ltc_tables, lux);
        push_case(
            out,
            "multiscatter_combined_lut",
            "multiscatter",
            &ms_gold,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let gold_mat = Material::pbr([1.0, 0.766, 0.336], 0.25, 1.0);
    for (tag, v, l) in angles {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_with_fresnel_lut(n, v, l, &gold_mat, &assets.gold_lut, 0.0).map(|c| c * e);
        push_case(
            out,
            &format!("fresnel_gold_{tag}"),
            "fresnel_lut",
            &gold_mat,
            v,
            l,
            "gold",
            0.0,
            1.0,
            rgb,
        );
    }

    let film_mat = Material::pbr([0.56, 0.57, 0.58], 0.22, 1.0);
    for (nm_tag, d_nm) in [("52nm", 52.0), ("120nm", 120.0)] {
        let (v, l) = (unit_dir(0.45, 0.3), unit_dir(0.45, 3.1));
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_with_fresnel_lut(n, v, l, &film_mat, &assets.iron_film_lut, d_nm / 400.0)
            .map(|c| c * e);
        push_case(
            out,
            &format!("fresnel_film_{nm_tag}"),
            "fresnel_lut",
            &film_mat,
            v,
            l,
            "iron_film",
            d_nm,
            400.0,
            rgb,
        );
    }

    let layered = Material::pbr([0.35, 0.22, 0.48], 0.55, 0.0)
        .with_clearcoat(0.8, 0.15)
        .with_sheen([0.6, 0.7, 0.9], 0.4)
        .with_anisotropy(0.5, 0.3)
        .with_multiscatter(true);
    {
        let (v, l) = (unit_dir(0.65, 0.9), unit_dir(0.7, 3.8));
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &layered, Some(&assets.ess_lut)).map(|c| c * e);
        push_case(
            out,
            "layered_all",
            "layered",
            &layered,
            v,
            l,
            "none",
            0.0,
            1.0,
            rgb,
        );
    }

    let leaf = Material::pbr([0.6, 0.8, 0.2], 0.55, 0.0).with_transmission_diffuse(0.55);
    {
        let v = unit_dir(0.4, 0.0);
        let l_back = Vec3::new(0.6, -0.8, 0.0).normalize().expect("unit");
        let albedo_t = leaf.color.map(|c| f64::from(c) * 0.55);
        let expected_back = diffuse_transmission(albedo_t, n.dot(l_back)).map(|c| c * lux);
        push_case(
            out,
            "diffuse_transmission_backlit",
            "diffuse_transmission",
            &leaf,
            v,
            l_back,
            "none",
            0.0,
            1.0,
            expected_back,
        );
        let l_front = Vec3::new(0.6, 0.8, 0.0).normalize().expect("unit");
        let e = lux * n.dot(l_front).max(0.0);
        let expected_front = brdf_in_frame(n, t, b, v, l_front, &leaf, None).map(|c| c * e);
        push_case(
            out,
            "diffuse_transmission_frontlit",
            "diffuse_transmission",
            &leaf,
            v,
            l_front,
            "none",
            0.0,
            1.0,
            expected_front,
        );
    }
    out.push(']');
}

/// Appends `"ambientCases":[...]` for `brdf::ambient` across dielectric, metal, sheen, and clearcoat.
pub fn write_ambient_cases(out: &mut String) {
    out.push_str(",\"ambientCases\":[");
    let amb_lux = 100.0;
    let amb_mats: [(&str, Material, f64); 4] = [
        ("dielectric", Material::pbr([0.5, 0.35, 0.2], 0.7, 0.0), 0.8),
        ("metal", Material::pbr([0.91, 0.78, 0.42], 0.25, 1.0), 0.6),
        (
            "sheen",
            Material::pbr([0.22, 0.03, 0.05], 0.9, 0.0).with_sheen([0.9, 0.35, 0.4], 0.35),
            0.4,
        ),
        (
            "clearcoat",
            Material::pbr([0.42, 0.26, 0.13], 0.65, 0.0).with_clearcoat(1.0, 0.12),
            0.7,
        ),
    ];
    for (i, (name, mat, nv)) in amb_mats.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let sin_v = float::sqrt((1.0 - nv * nv).max(0.0));
        let v = Vec3::new(sin_v, *nv, 0.0);
        let expected = ambient(mat, *nv, amb_lux);
        let _ = write!(out, "{{\"name\":\"ambient_{name}\",");
        write_material_uniforms(out, mat);
        out.push_str(",\"v\":");
        write_vec3(out, v);
        let _ = write!(out, ",\"ambientLux\":{amb_lux},\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push(']');
}

/// Appends `"sphereLightCases":[...]` for above-horizon, horizon-straddling, and glossy sphere lights.
pub fn write_sphere_light_cases(out: &mut String) {
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;
    let point = Vec3::ZERO;

    out.push_str(",\"sphereLightCases\":[");
    let sphere_cases = [
        (
            "above_horizon_diffuse",
            Material::pbr([0.75, 0.55, 0.35], 0.8, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            0.4,
            1200.0,
            10.0,
            unit_dir(0.3, 0.5),
        ),
        (
            "straddling_horizon",
            Material::pbr([0.8, 0.8, 0.8], 0.85, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.5,
            1500.0,
            10.0,
            unit_dir(0.3, 1.5),
        ),
        (
            "specular_rep_point",
            Material::pbr([0.91, 0.78, 0.42], 0.25, 1.0),
            Vec3::new(1.2, 1.8, 0.3),
            0.35,
            1000.0,
            12.0,
            unit_dir(0.55, 3.0),
        ),
    ];
    for (i, (name, mat, center, radius, lumens, range, v)) in sphere_cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let light = LightSource::sphere(*center, *radius, *lumens, *range, [1.0; 3]);
        let packed = light.pack();
        let expected = sphere_light_expected_radiance(
            point, n, t, b, *v, *center, *radius, *lumens, *range, mat,
        );

        let _ = write!(out, "{{\"name\":\"sphere_{name}\",");
        write_material_uniforms(out, mat);
        out.push_str(",\"v\":");
        write_vec3(out, *v);
        out.push_str(",\"lightWords\":");
        write_f32_slice(out, &packed);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push(']');
}

/// Appends `"spotRangeCases":[...]` verifying spotlight inner cone, penumbra falloff, and outside cutoff.
pub fn write_spot_range_cases(out: &mut String) {
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;
    let spot = LightSource::Spot {
        position: Vec3::new(0.0, 2.0, 0.0),
        direction: -Vec3::Y,
        lumens: 1000.0,
        inner: 20f64.to_radians(),
        outer: 35f64.to_radians(),
        range: 5.0,
        color: [1.0; 3],
    };
    let spot_packed = spot.pack();
    let matte = Material::pbr([0.8, 0.8, 0.8], 0.85, 0.0);
    let v_up = Vec3::new(0.0, 1.0, 0.0);
    let spot_pts = [
        ("inner", Vec3::new(0.0, 0.0, 0.0)),
        (
            "penumbra",
            Vec3::new(2.0 * 27f64.to_radians().tan(), 0.0, 0.0),
        ),
        (
            "outside",
            Vec3::new(2.0 * 45f64.to_radians().tan(), 0.0, 0.0),
        ),
    ];

    out.push_str(",\"spotRangeCases\":[");
    for (i, (tag, pt)) in spot_pts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let e = illuminance(&spot, *pt, n);
        let l = (Vec3::new(0.0, 2.0, 0.0) - *pt).normalize().expect("unit");
        let expected = brdf_in_frame(n, t, b, v_up, l, &matte, None).map(|c| c * e);
        let _ = write!(out, "{{\"name\":\"spot_{tag}\",");
        write_material_uniforms(out, &matte);
        out.push_str(",\"point\":");
        write_vec3(out, *pt);
        out.push_str(",\"v\":");
        write_vec3(out, v_up);
        out.push_str(",\"lightWords\":");
        write_f32_slice(out, &spot_packed);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push(']');
}
