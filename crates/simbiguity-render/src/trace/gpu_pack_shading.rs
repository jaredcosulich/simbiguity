//! Shading, light, area-light, `E_ss` LUT, and IES profile binary encoders
//! for [`super::gpu_pack`].

use alloc::vec::Vec;

use simbiguity_colour::spectrum::SAMPLES as SPECTRAL_SAMPLES;
use simbiguity_colour::uplift::{basis_sample, d65_norm_sample, observer_srgb_weight_sample};
use simbiguity_math::Vec3;

#[cfg(feature = "spectral-fresnel")]
use crate::brdf::spectral_fresnel;
use crate::brdf::{multiscatter_lut, PI};
use crate::scene::{LightShape, LightSource, Texture, TextureId};
use crate::trace::bsdf::Bsdf;
#[cfg(feature = "spectral-fresnel")]
use crate::trace::gpu_pack::FRESNEL_LUT_SAMPLES;
use crate::trace::gpu_pack::{
    f32_bits, norm_or, push_f32s, push_u32, push_zeros, set_arr3, set_vec3, IES_SAMPLES,
};
use crate::trace::scene::{TraceMaterial, TraceScene};

#[inline(never)]
pub(super) fn append_materials_and_fresnel(
    mat_out: &mut Vec<u8>,
    fresnel_out: &mut Vec<u8>,
    materials: &[TraceMaterial],
    casts_shadow: &[bool],
    alpha_cutoffs: &[f32],
) -> usize {
    #[cfg(feature = "spectral-fresnel")]
    let mut fresnel_count = 0usize;
    #[cfg(not(feature = "spectral-fresnel"))]
    let fresnel_count = 0usize;
    if materials.is_empty() {
        push_zeros(mat_out, 32);
        push_zeros(fresnel_out, 4);
        return 0;
    }
    for (mi, mat) in materials.iter().enumerate() {
        let m = mat.bsdf.as_material();
        let kind: u8 = match mat.bsdf {
            Bsdf::Lambert { .. } => 0,
            Bsdf::Ggx { .. } => 1,
            Bsdf::Dielectric { .. } => 2,
            Bsdf::Clearcoat { .. } => 3,
            Bsdf::Sheen { .. } => 4,
            Bsdf::AnisoGgx { .. } => 5,
            Bsdf::Layered { .. } => 6,
            Bsdf::Spectral { .. } => 7,
            Bsdf::Subsurface { .. } => 8,
        };
        let mut w = [0.0f32; 32];
        w[0] = f32::from(kind);
        w[1] = m.roughness;
        w[2] = m.metallic;
        w[3] = m.ior;
        w[4] = m.color[0];
        w[5] = m.color[1];
        w[6] = m.color[2];
        w[7] = m.clearcoat;
        set_arr3(&mut w, 8, mat.emission);
        w[11] = m.clearcoat_roughness;
        w[12] = m.sheen_color[0];
        w[13] = m.sheen_color[1];
        w[14] = m.sheen_color[2];
        w[15] = m.sheen_roughness;
        w[19] = m.dispersion;
        w[24] = m.anisotropy;
        w[25] = m.anisotropy_rotation;
        w[26] = f32::from(u8::from(m.multiscatter));
        w[27] = f32::from(u8::from(casts_shadow.get(mi).copied().unwrap_or(true)));
        w[28] = -1.0;
        w[29] = alpha_cutoffs.get(mi).copied().unwrap_or(0.0);

        match mat.bsdf {
            #[cfg(feature = "transmission")]
            Bsdf::Dielectric { sigma_a, .. } => {
                set_arr3(&mut w, 16, sigma_a);
            }
            #[cfg(feature = "sss")]
            Bsdf::Subsurface {
                sigma_s,
                sigma_a,
                g,
                ..
            } => {
                w[4] = 0.0;
                w[5] = 0.0;
                w[6] = 0.0;
                set_arr3(&mut w, 16, sigma_a);
                set_arr3(&mut w, 20, sigma_s);
                w[23] = g as f32;
            }
            #[cfg(feature = "spectral-fresnel")]
            Bsdf::Spectral { .. } => {
                w[28] = fresnel_count as f32;
                fresnel_count += 1;
                for s in 0..FRESNEL_LUT_SAMPLES {
                    let cos_t = s as f64 / (FRESNEL_LUT_SAMPLES - 1) as f64;
                    let fr = spectral_fresnel(&m, cos_t).unwrap_or([0.04; 3]);
                    push_f32s(
                        fresnel_out,
                        &[fr[0] as f32, fr[1] as f32, fr[2] as f32, 1.0],
                    );
                }
            }
            _ => {}
        }
        push_f32s(mat_out, &w);
    }
    if fresnel_count == 0 {
        push_zeros(fresnel_out, 4);
    }
    fresnel_count
}

/// Number of `f32` words occupied by [`append_spectral_table`] (`81 × 7 + 1 = 568`,
/// 16-byte aligned).
pub(super) const SPECTRAL_TABLE_F32_LEN: u32 = (SPECTRAL_SAMPLES as u32) * 7 + 1;

/// Computes the deterministic `(rel_f32_off, width, height, srgb)` layout
/// relative to `spectral_off` for projector texture `image` in
/// `(projector_texture_ids, projector_textures)`, with zero heap allocation.
pub(super) fn projector_texture_layout(
    projector_texture_ids: &[u32],
    projector_textures: &[Texture],
    image: TextureId,
) -> Option<(u32, u32, u32, bool)> {
    let mut cursor = SPECTRAL_TABLE_F32_LEN;
    for (&id, tex) in projector_texture_ids.iter().zip(projector_textures.iter()) {
        if !tex.has_valid_rgba8_pixels() {
            continue;
        }
        if id == image.0 {
            return Some((cursor, tex.width, tex.height, tex.srgb));
        }
        let words = (tex.pixels.len() / 4) as u32;
        cursor = cursor.saturating_add((words + 3) & !3);
    }
    None
}

/// Packs one RGBA8 texel's RGB channels into a `u32` whose IEEE-754 `f32`
/// bit pattern is always a positive normal finite number in `[0.5, 2.0)`
/// (`0x3f00_0000 | r | (g << 8) | (b << 16)`), preventing GPU NaN/subnormal
/// canonicalization when read from `luts: array<f32>` via `bitcast<u32>`.
#[inline(never)]
pub(super) fn pack_projector_texel_word(px: [u8; 4]) -> u32 {
    0x3f00_0000 | u32::from(px[0]) | (u32::from(px[1]) << 8) | (u32::from(px[2]) << 16)
}

/// Appends packed RGB8 projector textures (one IEEE-safe `u32` per texel,
/// padded per texture to 16-byte alignment) after the spectral LUT block.
/// Emits zero bytes when no valid projector texture is present.
#[inline(never)]
pub(super) fn append_projector_textures(out: &mut Vec<u8>, projector_textures: &[Texture]) {
    for tex in projector_textures {
        if !tex.has_valid_rgba8_pixels() {
            continue;
        }
        let words = tex.pixels.len() / 4;
        for px in tex.pixels.chunks_exact(4) {
            push_u32(out, pack_projector_texel_word([px[0], px[1], px[2], px[3]]));
        }
        let pad = (4 - (words & 3)) & 3;
        push_zeros(out, pad);
    }
}

/// Packs the projector-specific words (`w[3]`, `w[8..16]`, `w[17]`, `w[19]`)
/// into a 20-float GPU `Light` record.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn pack_projector_light_words(
    w: &mut [f32; 20],
    direction: Vec3,
    half_width: f64,
    half_height: f64,
    blur: f64,
    image: TextureId,
    projector_texture_ids: &[u32],
    projector_textures: &[Texture],
) {
    w[3] = 6.0;
    set_vec3(w, 8, norm_or(direction, -Vec3::Z));
    w[11] = half_width as f32;
    w[12] = half_height as f32;
    w[13] = blur.max(0.0) as f32;
    if let Some((rel_f32_off, width, height, srgb)) =
        projector_texture_layout(projector_texture_ids, projector_textures, image)
    {
        w[14] = width as f32;
        w[15] = height as f32;
        w[17] = rel_f32_off as f32;
        w[19] = if srgb { 1.0 } else { 0.0 };
    }
}

#[inline(never)]
pub(super) fn append_lights(
    out: &mut Vec<u8>,
    lights: &[LightSource],
    projector_texture_ids: &[u32],
    projector_textures: &[Texture],
) {
    if lights.is_empty() {
        push_zeros(out, 20);
        return;
    }
    for &light in lights {
        let mut w = [0.0f32; 20];
        let (p0, col, intensity, range) = match light.without_spectrum() {
            LightSource::Sun {
                direction,
                lux,
                color,
            } => (norm_or(direction, Vec3::Y), color, lux, 0.0),
            LightSource::Point {
                position,
                lumens,
                range,
                color,
            } => {
                w[3] = 1.0;
                (position, color, lumens, range)
            }
            LightSource::Spot {
                position,
                direction,
                lumens,
                inner,
                outer,
                range,
                color,
            } => {
                w[3] = 2.0;
                set_vec3(&mut w, 8, norm_or(direction, -Vec3::Y));
                w[15] = inner as f32;
                w[17] = outer as f32;
                (position, color, lumens, range)
            }
            LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            } => {
                let aim = norm_or(axis, -Vec3::Y);
                w[18] = ies.map_or(0.0f32, |id| (id.0 + 1) as f32);
                match shape {
                    LightShape::Rect {
                        right,
                        up,
                        width,
                        height,
                    } => {
                        w[3] = 3.0;
                        set_vec3(&mut w, 8, norm_or(right, Vec3::X));
                        w[11] = width as f32;
                        set_vec3(&mut w, 12, norm_or(up, Vec3::Y));
                        w[15] = height as f32;
                    }
                    LightShape::Sphere { radius } => {
                        w[3] = 4.0;
                        set_vec3(&mut w, 8, aim);
                        w[11] = radius as f32;
                    }
                    LightShape::Point => {
                        w[3] = 1.0;
                        set_vec3(&mut w, 8, aim);
                    }
                    LightShape::Tube {
                        axis: ta,
                        length,
                        radius,
                    } => {
                        w[3] = 5.0;
                        set_vec3(&mut w, 8, norm_or(ta, Vec3::X));
                        w[11] = length as f32;
                        set_vec3(&mut w, 12, aim);
                        w[15] = radius as f32;
                    }
                }
                (position, color, lumens, range)
            }
            LightSource::Projector {
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                image,
                blur,
                range,
                color,
            } => {
                pack_projector_light_words(
                    &mut w,
                    direction,
                    half_width,
                    half_height,
                    blur,
                    image,
                    projector_texture_ids,
                    projector_textures,
                );
                (position, color, lux * throw * throw, range)
            }
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { .. } => (Vec3::ZERO, [0.0; 3], 0.0, 0.0),
        };
        set_vec3(&mut w, 0, p0);
        w[4] = col[0];
        w[5] = col[1];
        w[6] = col[2];
        w[7] = intensity as f32;
        w[16] = if range.is_finite() { range as f32 } else { 0.0 };
        push_f32s(out, &w);
    }
}

#[inline(never)]
pub(super) fn append_area_lights(out: &mut Vec<u8>, trace: &TraceScene) {
    if trace.area_lights.is_empty() {
        push_zeros(out, 16);
        return;
    }
    for al in &trace.area_lights {
        let mut w = [0.0f32; 16];
        set_vec3(&mut w, 0, al.center);
        w[3] = al.radius as f32;
        set_arr3(&mut w, 4, al.radiance);
        w[7] = if al.range.is_finite() {
            al.range as f32
        } else {
            0.0
        };
        let (ax, has_spot, inner, outer) = match al.spot {
            Some((a, i, o)) => (a, 1.0f32, i as f32, o as f32),
            None => (Vec3::new(0.0, -1.0, 0.0), 0.0f32, 0.0f32, 0.0f32),
        };
        set_vec3(&mut w, 8, ax);
        w[11] = has_spot;
        w[12] = inner;
        w[13] = outer;
        push_f32s(out, &w);
    }
}

#[inline(never)]
pub(super) fn append_ess_lut(out: &mut Vec<u8>, trace: &TraceScene) {
    let owned;
    let tex = match &trace.ess_lut {
        Some(t) => t,
        None => {
            owned = multiscatter_lut();
            &owned
        }
    };
    let mut written = 0usize;
    for px in tex.pixels.chunks_exact(4).take(1024) {
        push_u32(out, f32_bits(f32::from(px[0]) / 255.0));
        written += 1;
    }
    while written < 1024 {
        push_u32(out, f32_bits(1.0));
        written += 1;
    }
}

#[inline(never)]
pub(super) fn append_ies_profiles(out: &mut Vec<u8>, trace: &TraceScene) {
    if trace.ies_profiles.is_empty() {
        push_f32s(out, &[1.0; 4]);
        return;
    }
    for (idx, prof) in trace.ies_profiles.iter().enumerate() {
        let avg_cd = trace
            .ies_avg_cd
            .get(idx)
            .copied()
            .unwrap_or_else(|| prof.total_lumens() / (4.0 * PI));
        for deg in 0..IES_SAMPLES {
            let theta = (deg.min(180) as f64).to_radians();
            let mult = if avg_cd > 1e-12 {
                prof.candela_at(theta, 0.0) / avg_cd
            } else {
                0.0
            };
            push_u32(out, f32_bits(mult as f32));
        }
    }
}

/// Appends the 81-sample spectral LUT block (`81 × 7 f32` plus 1 padding `f32`
/// for 16-byte alignment): per wavelength `[observer_srgb_weight.rgb,
/// basis.rgb, D65 / k]`.
#[inline(never)]
pub(super) fn append_spectral_table(out: &mut Vec<u8>) {
    for i in 0..SPECTRAL_SAMPLES {
        let obs = observer_srgb_weight_sample(i);
        let b = basis_sample(i);
        let d = d65_norm_sample(i);
        push_f32s(
            out,
            &[
                obs[0] as f32,
                obs[1] as f32,
                obs[2] as f32,
                b[0] as f32,
                b[1] as f32,
                b[2] as f32,
                d as f32,
            ],
        );
    }
    push_u32(out, 0);
}
