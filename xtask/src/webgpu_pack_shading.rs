//! Material and spectral Fresnel LUT binary packers for the `WGPT` WebGPU
//! compute path-tracer scene format.

use simbiguity_render::brdf::spectral_fresnel;
use simbiguity_render::scene::Material;
use simbiguity_render::trace::{Bsdf, TraceMaterial};

/// Angular samples per packed spectral Fresnel LUT (`cos_theta` in `0..=1`).
pub(crate) const FRESNEL_LUT_SAMPLES: usize = 64;

pub(crate) fn push_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub(crate) fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

struct PackedMaterialFields {
    kind: u32,
    roughness: f32,
    metallic: f32,
    ior: f32,
    color: [f32; 3],
    clearcoat: f32,
    clearcoat_roughness: f32,
    sheen_color: [f32; 3],
    sheen_roughness: f32,
    sigma_a: [f32; 3],
    dispersion: f32,
    sigma_s: [f32; 3],
    sss_g: f32,
    anisotropy: f32,
    aniso_rot: f32,
    multiscatter: f32,
    fresnel_lut_idx: f32,
}

impl Default for PackedMaterialFields {
    fn default() -> Self {
        Self {
            kind: 0,
            roughness: 0.5,
            metallic: 0.0,
            ior: 1.5,
            color: [0.0; 3],
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.5,
            sigma_a: [0.0; 3],
            dispersion: 0.0,
            sigma_s: [0.0; 3],
            sss_g: 0.0,
            anisotropy: 0.0,
            aniso_rot: 0.0,
            multiscatter: 0.0,
            fresnel_lut_idx: -1.0,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn append_spectral_fresnel_lut(
    rec: &mut PackedMaterialFields,
    optical_metal: Option<&'static str>,
    film_thickness_nm: f64,
    film_ior: f64,
    multiscatter: bool,
    fresnel_bytes: &mut Vec<u8>,
    fresnel_lut_count: &mut usize,
) {
    let mut tmp = Material::pbr(rec.color, rec.roughness, rec.metallic)
        .with_ior(rec.ior)
        .with_multiscatter(multiscatter);
    tmp.optical_metal = optical_metal;
    tmp.film_thickness_nm = film_thickness_nm as f32;
    tmp.film_ior = film_ior as f32;
    rec.fresnel_lut_idx = *fresnel_lut_count as f32;
    *fresnel_lut_count += 1;
    for s in 0..FRESNEL_LUT_SAMPLES {
        let cos_t = s as f64 / (FRESNEL_LUT_SAMPLES - 1) as f64;
        let fr = spectral_fresnel(&tmp, cos_t).unwrap_or([0.04; 3]);
        push_f32(fresnel_bytes, fr[0] as f32);
        push_f32(fresnel_bytes, fr[1] as f32);
        push_f32(fresnel_bytes, fr[2] as f32);
        push_f32(fresnel_bytes, 1.0);
    }
}

fn encode_bsdf_record(
    bsdf: Bsdf,
    fresnel_bytes: &mut Vec<u8>,
    fresnel_lut_count: &mut usize,
) -> PackedMaterialFields {
    let mut rec = PackedMaterialFields::default();
    match bsdf {
        Bsdf::Lambert { albedo } => {
            rec.kind = 0;
            rec.color = albedo.map(|c| c as f32);
        }
        Bsdf::Ggx {
            color,
            roughness,
            metallic,
        } => {
            rec.kind = 1;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
        }
        Bsdf::Dielectric {
            ior,
            roughness,
            sigma_a,
            dispersion,
        } => {
            rec.kind = 2;
            rec.color = [1.0; 3];
            rec.ior = ior as f32;
            rec.roughness = roughness as f32;
            rec.sigma_a = sigma_a.map(|v| v as f32);
            rec.dispersion = dispersion as f32;
        }
        Bsdf::Clearcoat {
            color,
            roughness,
            metallic,
            clearcoat,
            clearcoat_roughness,
            multiscatter,
        } => {
            rec.kind = 3;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.clearcoat = clearcoat as f32;
            rec.clearcoat_roughness = clearcoat_roughness as f32;
            rec.multiscatter = f32::from(u8::from(multiscatter));
        }
        Bsdf::Sheen {
            color,
            roughness,
            metallic,
            sheen_color,
            sheen_roughness,
        } => {
            rec.kind = 4;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.sheen_color = sheen_color.map(|v| v as f32);
            rec.sheen_roughness = sheen_roughness as f32;
        }
        Bsdf::AnisoGgx {
            color,
            roughness,
            metallic,
            anisotropy,
            anisotropy_rotation,
            multiscatter,
        } => {
            rec.kind = 5;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.anisotropy = anisotropy as f32;
            rec.aniso_rot = anisotropy_rotation as f32;
            rec.multiscatter = f32::from(u8::from(multiscatter));
        }
        Bsdf::Layered {
            color,
            roughness,
            metallic,
            clearcoat,
            clearcoat_roughness,
            sheen_color,
            sheen_roughness,
            anisotropy,
            anisotropy_rotation,
            multiscatter,
        } => {
            rec.kind = 6;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.clearcoat = clearcoat as f32;
            rec.clearcoat_roughness = clearcoat_roughness as f32;
            rec.sheen_color = sheen_color.map(|v| v as f32);
            rec.sheen_roughness = sheen_roughness as f32;
            rec.anisotropy = anisotropy as f32;
            rec.aniso_rot = anisotropy_rotation as f32;
            rec.multiscatter = f32::from(u8::from(multiscatter));
        }
        Bsdf::Spectral {
            color,
            roughness,
            metallic,
            optical_metal,
            film_thickness_nm,
            film_ior,
            substrate_ior,
            multiscatter,
        } => {
            rec.kind = 7;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.ior = substrate_ior as f32;
            rec.multiscatter = f32::from(u8::from(multiscatter));
            append_spectral_fresnel_lut(
                &mut rec,
                optical_metal,
                film_thickness_nm,
                film_ior,
                multiscatter,
                fresnel_bytes,
                fresnel_lut_count,
            );
        }
        Bsdf::Subsurface {
            sigma_s,
            sigma_a,
            g,
            ior,
            roughness,
        } => {
            rec.kind = 8;
            rec.sigma_s = sigma_s.map(|v| v as f32);
            rec.sigma_a = sigma_a.map(|v| v as f32);
            rec.sss_g = g as f32;
            rec.ior = ior as f32;
            rec.roughness = roughness as f32;
        }
    }
    rec
}

fn push_material_record(
    mat_bytes: &mut Vec<u8>,
    rec: &PackedMaterialFields,
    em: [f32; 3],
    casts_shadow: f32,
    alpha_cutoff: f32,
) {
    let words: [f32; 32] = [
        rec.kind as f32,
        rec.roughness,
        rec.metallic,
        rec.ior,
        rec.color[0],
        rec.color[1],
        rec.color[2],
        rec.clearcoat,
        em[0],
        em[1],
        em[2],
        rec.clearcoat_roughness,
        rec.sheen_color[0],
        rec.sheen_color[1],
        rec.sheen_color[2],
        rec.sheen_roughness,
        rec.sigma_a[0],
        rec.sigma_a[1],
        rec.sigma_a[2],
        rec.dispersion,
        rec.sigma_s[0],
        rec.sigma_s[1],
        rec.sigma_s[2],
        rec.sss_g,
        rec.anisotropy,
        rec.aniso_rot,
        rec.multiscatter,
        casts_shadow,
        rec.fresnel_lut_idx,
        alpha_cutoff,
        0.0,
        0.0,
    ];
    for w in words {
        push_f32(mat_bytes, w);
    }
}

/// Packs 128-byte material records (including per-material `alpha_cutoff` in
/// `v7.y`) plus any spectral Fresnel LUT tables.
pub(crate) fn pack_materials_with_cutoffs(
    materials: &[TraceMaterial],
    casts_shadow: &[bool],
    alpha_cutoffs: &[f32],
) -> (Vec<u8>, Vec<u8>, usize, [usize; 9]) {
    let mut mat_bytes = Vec::with_capacity(materials.len().max(1) * 128);
    let mut fresnel_bytes = Vec::new();
    let mut fresnel_lut_count = 0usize;
    let mut bsdf_counts = [0usize; 9];

    if materials.is_empty() {
        for _ in 0..32 {
            push_f32(&mut mat_bytes, 0.0);
        }
    } else {
        for (mi, mat) in materials.iter().enumerate() {
            let cs = f32::from(u8::from(casts_shadow.get(mi).copied().unwrap_or(true)));
            let alpha_cutoff = alpha_cutoffs.get(mi).copied().unwrap_or(0.0);
            let rec = encode_bsdf_record(mat.bsdf, &mut fresnel_bytes, &mut fresnel_lut_count);
            bsdf_counts[rec.kind as usize] += 1;
            let em = mat.emission.map(|v| v as f32);
            push_material_record(&mut mat_bytes, &rec, em, cs, alpha_cutoff);
        }
    }

    if fresnel_bytes.is_empty() {
        for _ in 0..4 {
            push_f32(&mut fresnel_bytes, 0.0);
        }
    }
    (mat_bytes, fresnel_bytes, fresnel_lut_count, bsdf_counts)
}

/// Packs 128-byte material records without alpha cutoffs plus spectral Fresnel LUTs.
#[cfg(test)]
pub(crate) fn pack_materials_and_fresnel_luts(
    materials: &[TraceMaterial],
    casts_shadow: &[bool],
) -> (Vec<u8>, Vec<u8>, usize, [usize; 9]) {
    pack_materials_with_cutoffs(materials, casts_shadow, &[])
}
