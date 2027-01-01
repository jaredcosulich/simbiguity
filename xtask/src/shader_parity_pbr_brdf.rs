//! Direct-lighting BRDF parity case emitters for `pbr.frag` shader-vs-Rust checks.
//!
//! Covers base dielectric/metal/high-IOR, clearcoat, sheen, anisotropy,
//! multiscatter (dedicated `E_ss` LUT and combined LTC+IES atlas LUT),
//! 1D/2D Fresnel LUTs, combined layered materials (`brushed_steel_*`,
//! `layered_all`), and diffuse transmission.

use std::fmt::Write as _;

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{brdf_in_frame, diffuse_transmission};
use simbiguity_render::scene::Material;

use crate::shader_parity_json::{write_arr3, write_material_uniforms, write_vec3};
use crate::shader_parity_pbr::{
    brdf_with_fresnel_lut, multiscatter_combined_lut_expected, unit_dir, PbrSharedAssets,
};

/// `(tag, (view_theta, view_phi), (light_theta, light_phi))` polar angle triple.
type AngleTriple = (&'static str, (f64, f64), (f64, f64));

/// Standard view/light angle triples used across direct BRDF parity groups.
const DIRECT_ANGLES: [AngleTriple; 3] = [
    ("head_on", (0.25, 0.2), (0.4, 2.5)),
    ("mid", (0.65, 0.9), (0.7, 3.8)),
    ("grazing", (1.2, 1.4), (0.5, 4.7)),
];

/// Serialized specification for one direct-lighting `brdfCases` JSON entry.
pub struct BrdfCaseSpec<'a> {
    pub name: &'a str,
    pub group: &'a str,
    pub mat: &'a Material,
    pub v: Vec3,
    pub l: Vec3,
    pub lux: f64,
    pub fresnel_kind: &'a str,
    pub film_thickness_nm: f64,
    pub film_max_nm: f64,
    pub expected: [f64; 3],
    pub expected_exact: Option<[f64; 3]>,
}

/// Appends one `brdfCases` JSON object to `out`, inserting a leading comma when
/// `*first` is false and emitting `"expectedExact"` when provided.
pub fn write_brdf_case_json(out: &mut String, first: &mut bool, spec: &BrdfCaseSpec<'_>) {
    if !*first {
        out.push(',');
    }
    *first = false;
    let _ = write!(
        out,
        "{{\"name\":\"{}\",\"group\":\"{}\",",
        spec.name, spec.group
    );
    write_material_uniforms(out, spec.mat);
    out.push_str(",\"v\":");
    write_vec3(out, spec.v);
    out.push_str(",\"l\":");
    write_vec3(out, spec.l);
    let _ = write!(
        out,
        ",\"lux\":{},\"fresnelLut\":\"{}\",\"filmThicknessNm\":{},\"filmMaxNm\":{},\"expected\":",
        spec.lux, spec.fresnel_kind, spec.film_thickness_nm, spec.film_max_nm
    );
    write_arr3(out, spec.expected);
    if let Some(exact) = spec.expected_exact {
        out.push_str(",\"expectedExact\":");
        write_arr3(out, exact);
    }
    out.push('}');
}

/// Emits base dielectric, high-IOR dielectric, metal, clearcoat, sheen, and
/// positive/negative anisotropy BRDF cases with exact analytical references.
pub fn write_base_and_layer_brdf_cases(out: &mut String, first: &mut bool, lux: f64) {
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;

    let emit_exact = |out: &mut String,
                      first: &mut bool,
                      name: &str,
                      group: &str,
                      mat: &Material,
                      v: Vec3,
                      l: Vec3| {
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, mat, None).map(|c| c * e);
        write_brdf_case_json(
            out,
            first,
            &BrdfCaseSpec {
                name,
                group,
                mat,
                v,
                l,
                lux,
                fresnel_kind: "none",
                film_thickness_nm: 0.0,
                film_max_nm: 1.0,
                expected: rgb,
                expected_exact: Some(rgb),
            },
        );
    };

    let dielectric = Material::pbr([0.45, 0.30, 0.18], 0.45, 0.0);
    for (tag, (vt, vp), (lt, lp)) in DIRECT_ANGLES {
        emit_exact(
            out,
            first,
            &format!("dielectric_{tag}"),
            "base",
            &dielectric,
            unit_dir(vt, vp),
            unit_dir(lt, lp),
        );
    }

    let high_ior = Material::pbr([0.35, 0.45, 0.65], 0.30, 0.0).with_ior(1.8);
    emit_exact(
        out,
        first,
        "dielectric_high_ior",
        "base",
        &high_ior,
        unit_dir(0.35, 0.2),
        unit_dir(0.35, 3.1),
    );

    let metal = Material::pbr([0.91, 0.78, 0.42], 0.25, 1.0);
    let coat = Material::pbr([0.42, 0.26, 0.13], 0.65, 0.0).with_clearcoat(1.0, 0.11);
    let sheen = Material::pbr([0.22, 0.03, 0.05], 0.90, 0.0).with_sheen([0.92, 0.34, 0.40], 0.35);
    let aniso_pos = Material::pbr([0.72, 0.74, 0.77], 0.36, 1.0).with_anisotropy(0.85, 0.4);
    let aniso_neg = Material::pbr([0.72, 0.74, 0.77], 0.36, 1.0).with_anisotropy(-0.70, 1.1);

    for (prefix, group, mat) in [
        ("metal", "base", &metal),
        ("clearcoat", "clearcoat", &coat),
        ("sheen", "sheen", &sheen),
    ] {
        for (tag, (vt, vp), (lt, lp)) in DIRECT_ANGLES {
            emit_exact(
                out,
                first,
                &format!("{prefix}_{tag}"),
                group,
                mat,
                unit_dir(vt, vp),
                unit_dir(lt, lp),
            );
        }
    }

    for (tag, (vt, vp), (lt, lp)) in DIRECT_ANGLES {
        let v = unit_dir(vt, vp);
        let l = unit_dir(lt, lp);
        emit_exact(
            out,
            first,
            &format!("aniso_pos_{tag}"),
            "anisotropy",
            &aniso_pos,
            v,
            l,
        );
        emit_exact(
            out,
            first,
            &format!("aniso_neg_{tag}"),
            "anisotropy",
            &aniso_neg,
            v,
            l,
        );
    }
}

/// Emits multiscatter (`ess_lut` and combined LTC+IES atlas LUT), brushed-steel
/// layered anisotropy+multiscatter, and all-layer combined BRDF cases, each
/// carrying both LUT-matched `expected` and exact analytical `expectedExact`.
pub fn write_multiscatter_and_layered_brdf_cases(
    out: &mut String,
    first: &mut bool,
    assets: &PbrSharedAssets,
    lux: f64,
) {
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;

    let emit_lut_and_exact = |out: &mut String,
                              first: &mut bool,
                              name: &str,
                              group: &str,
                              mat: &Material,
                              v: Vec3,
                              l: Vec3,
                              expected: [f64; 3]| {
        let e = lux * n.dot(l).max(0.0);
        let exact = brdf_in_frame(n, t, b, v, l, mat, None).map(|c| c * e);
        write_brdf_case_json(
            out,
            first,
            &BrdfCaseSpec {
                name,
                group,
                mat,
                v,
                l,
                lux,
                fresnel_kind: "none",
                film_thickness_nm: 0.0,
                film_max_nm: 1.0,
                expected,
                expected_exact: Some(exact),
            },
        );
    };

    let ms_gold = Material::pbr([1.0, 0.766, 0.336], 0.95, 1.0).with_multiscatter(true);
    for (tag, (vt, vp), (lt, lp)) in DIRECT_ANGLES {
        let v = unit_dir(vt, vp);
        let l = unit_dir(lt, lp);
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_in_frame(n, t, b, v, l, &ms_gold, Some(&assets.ess_lut)).map(|c| c * e);
        emit_lut_and_exact(
            out,
            first,
            &format!("multiscatter_{tag}"),
            "multiscatter",
            &ms_gold,
            v,
            l,
            rgb,
        );
    }

    let (v_mid, l_mid) = (unit_dir(0.65, 0.9), unit_dir(0.7, 3.8));
    let rgb_combined =
        multiscatter_combined_lut_expected(n, v_mid, l_mid, &ms_gold, &assets.ltc_tables, lux);
    emit_lut_and_exact(
        out,
        first,
        "multiscatter_combined_lut",
        "multiscatter",
        &ms_gold,
        v_mid,
        l_mid,
        rgb_combined,
    );

    let brushed_steel = Material::pbr([0.72, 0.74, 0.77], 0.36, 1.0)
        .with_anisotropy(0.85, 0.4)
        .with_multiscatter(true);
    for (tag, (vt, vp), (lt, lp)) in DIRECT_ANGLES {
        let v = unit_dir(vt, vp);
        let l = unit_dir(lt, lp);
        let e = lux * n.dot(l).max(0.0);
        let rgb =
            brdf_in_frame(n, t, b, v, l, &brushed_steel, Some(&assets.ess_lut)).map(|c| c * e);
        emit_lut_and_exact(
            out,
            first,
            &format!("brushed_steel_{tag}"),
            "layered",
            &brushed_steel,
            v,
            l,
            rgb,
        );
    }

    let layered = Material::pbr([0.35, 0.22, 0.48], 0.55, 0.0)
        .with_clearcoat(0.8, 0.15)
        .with_sheen([0.6, 0.7, 0.9], 0.4)
        .with_anisotropy(0.5, 0.3)
        .with_multiscatter(true);
    let e_mid = lux * n.dot(l_mid).max(0.0);
    let rgb_layered =
        brdf_in_frame(n, t, b, v_mid, l_mid, &layered, Some(&assets.ess_lut)).map(|c| c * e_mid);
    emit_lut_and_exact(
        out,
        first,
        "layered_all",
        "layered",
        &layered,
        v_mid,
        l_mid,
        rgb_layered,
    );
}

/// Emits 1D conductor Fresnel LUT, 2D iron-oxide thin-film Fresnel LUT, and
/// backlit/frontlit diffuse transmission BRDF cases.
pub fn write_fresnel_and_transmission_brdf_cases(
    out: &mut String,
    first: &mut bool,
    assets: &PbrSharedAssets,
    lux: f64,
) {
    let n = Vec3::Y;
    let t = Vec3::X;
    let b = Vec3::Z;

    let gold_mat = Material::pbr([1.0, 0.766, 0.336], 0.25, 1.0);
    for (tag, (vt, vp), (lt, lp)) in DIRECT_ANGLES {
        let v = unit_dir(vt, vp);
        let l = unit_dir(lt, lp);
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_with_fresnel_lut(n, v, l, &gold_mat, &assets.gold_lut, 0.0).map(|c| c * e);
        write_brdf_case_json(
            out,
            first,
            &BrdfCaseSpec {
                name: &format!("fresnel_gold_{tag}"),
                group: "fresnel_lut",
                mat: &gold_mat,
                v,
                l,
                lux,
                fresnel_kind: "gold",
                film_thickness_nm: 0.0,
                film_max_nm: 1.0,
                expected: rgb,
                expected_exact: None,
            },
        );
    }

    let film_mat = Material::pbr([0.56, 0.57, 0.58], 0.22, 1.0);
    for (nm_tag, d_nm) in [("52nm", 52.0), ("120nm", 120.0)] {
        let (v, l) = (unit_dir(0.45, 0.3), unit_dir(0.45, 3.1));
        let e = lux * n.dot(l).max(0.0);
        let rgb = brdf_with_fresnel_lut(n, v, l, &film_mat, &assets.iron_film_lut, d_nm / 400.0)
            .map(|c| c * e);
        write_brdf_case_json(
            out,
            first,
            &BrdfCaseSpec {
                name: &format!("fresnel_film_{nm_tag}"),
                group: "fresnel_lut",
                mat: &film_mat,
                v,
                l,
                lux,
                fresnel_kind: "iron_film",
                film_thickness_nm: d_nm,
                film_max_nm: 400.0,
                expected: rgb,
                expected_exact: None,
            },
        );
    }

    let leaf = Material::pbr([0.6, 0.8, 0.2], 0.55, 0.0).with_transmission_diffuse(0.55);
    let v = unit_dir(0.4, 0.0);
    let l_back = Vec3::new(0.6, -0.8, 0.0).normalize().expect("unit");
    let albedo_t = leaf.color.map(|c| f64::from(c) * 0.55);
    let expected_back = diffuse_transmission(albedo_t, n.dot(l_back)).map(|c| c * lux);
    write_brdf_case_json(
        out,
        first,
        &BrdfCaseSpec {
            name: "diffuse_transmission_backlit",
            group: "diffuse_transmission",
            mat: &leaf,
            v,
            l: l_back,
            lux,
            fresnel_kind: "none",
            film_thickness_nm: 0.0,
            film_max_nm: 1.0,
            expected: expected_back,
            expected_exact: None,
        },
    );

    let l_front = Vec3::new(0.6, 0.8, 0.0).normalize().expect("unit");
    let e_front = lux * n.dot(l_front).max(0.0);
    let expected_front = brdf_in_frame(n, t, b, v, l_front, &leaf, None).map(|c| c * e_front);
    write_brdf_case_json(
        out,
        first,
        &BrdfCaseSpec {
            name: "diffuse_transmission_frontlit",
            group: "diffuse_transmission",
            mat: &leaf,
            v,
            l: l_front,
            lux,
            fresnel_kind: "none",
            film_thickness_nm: 0.0,
            film_max_nm: 1.0,
            expected: expected_front,
            expected_exact: None,
        },
    );
}
