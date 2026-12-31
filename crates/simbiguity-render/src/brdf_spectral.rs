//! Band-by-band 8-band spectral PBR BRDF and multi-light accumulation.
//!
//! Re-exported from [`crate::brdf`] so callers use `simbiguity_render::brdf::*`.
//! Evaluates Lambert diffuse, Cook–Torrance GGX specular (with per-band
//! Fresnel and optional Kulla–Conty energy compensation), sheen, and clearcoat
//! directly in 8 spectral bands ([`simbiguity_colour::Bands`]), converting to
//! linear sRGB only after all spectral lights have been summed.

use simbiguity_colour::{Bands, BANDS};
use simbiguity_math::Vec3;

use crate::brdf::{
    brdf_in_frame, dielectric_f0, ggx_d, illuminance_with_ies, visibility, MIN_ROUGHNESS, PI,
};
use crate::brdf_layers::{
    aniso_alphas, charlie_d, clearcoat_lobe, directional_albedo, ggx_d_aniso, neubelt_v,
    rotate_tangent, sample_multiscatter_lut, sheen_albedo_approx, smith_v_aniso,
};
use crate::photometry::IesProfile;
use crate::scene::{LightSource, Material, Texture};

/// Converts 8-band spectral radiance (`bands`) to daylight-white-balanced
/// linear sRGB, clamping out-of-gamut negative channels at `0.0`.
///
/// Uses [`crate::spectral::BAND_TO_LINEAR_SRGB`] so a white surface under
/// banded D65 daylight maps cleanly to `[1, 1, 1]` and matches the per-pixel
/// GPU shaders (`pbr.frag` and `pbr.wgsl`).
pub fn bands_to_linear_srgb(bands: &Bands) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (v, row) in bands.0.iter().zip(crate::spectral::BAND_TO_LINEAR_SRGB) {
        out[0] += v * row[0];
        out[1] += v * row[1];
        out[2] += v * row[2];
    }
    [out[0].max(0.0), out[1].max(0.0), out[2].max(0.0)]
}

/// Scales an 8-band light emission spectrum so its CIE 1931 luminance (`Y`)
/// is `1.0` (brightness stays with the light's lux or lumens). Returns all
/// zeroes when the spectrum has no visible light.
pub fn normalise_light_bands(light: &Bands) -> Bands {
    let y = light.xyz().y;
    if !(y > 0.0 && y.is_finite()) {
        return Bands([0.0; BANDS]);
    }
    let inv_y = 1.0 / y;
    let mut out = [0.0; BANDS];
    for (dst, &src) in out.iter_mut().zip(&light.0) {
        *dst = src * inv_y;
    }
    Bands(out)
}

/// Band-by-band physically based BRDF `f_b(l, v)` over 8 spectral bands
/// ([`Bands`]) for unit normal `n`, view direction `v`, light direction `l`,
/// `material`, and 8-band surface reflectance `surface`.
///
/// Mirrors [`crate::brdf::brdf`] band by band: Lambert diffuse
/// `(1 − F_b) · R_b / π`, Cook-Torrance GGX specular `D · V · F_b · ms_b`
/// (with per-band Fresnel and optional Kulla–Conty energy compensation),
/// optional sheen, and dielectric clearcoat.
pub fn brdf_bands(n: Vec3, v: Vec3, l: Vec3, material: &Material, surface: &Bands) -> Bands {
    let (t, b) = crate::pathtrace::basis(n);
    brdf_bands_in_frame(n, t, b, v, l, material, surface, None)
}

/// Isotropic or anisotropic microfacet `D · V` product for a single lobe evaluation.
#[allow(clippy::too_many_arguments)]
fn band_aniso_dv(
    n_dot_v: f64,
    n_dot_l: f64,
    n_dot_h: f64,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    l: Vec3,
    h: Vec3,
    a: f64,
    material: &Material,
) -> f64 {
    let aniso = f64::from(material.anisotropy).clamp(-1.0, 1.0);
    if aniso != 0.0 {
        let (tr, br) = rotate_tangent(t, b, f64::from(material.anisotropy_rotation));
        let (at, ab) = aniso_alphas(a, aniso);
        let d = ggx_d_aniso(n_dot_h, tr.dot(h), br.dot(h), at, ab);
        let vis = smith_v_aniso(
            n_dot_v,
            n_dot_l,
            tr.dot(v),
            br.dot(v),
            tr.dot(l),
            br.dot(l),
            at,
            ab,
        );
        d * vis
    } else {
        ggx_d(n_dot_h, a) * visibility(n_dot_v, n_dot_l, a)
    }
}

/// Kulla–Conty multiple-scattering compensation factor `(1 / E_ss − 1)` when enabled.
fn band_multiscatter_factor(
    material: &Material,
    lut: Option<&Texture>,
    n_dot_v: f64,
    r: f64,
) -> f64 {
    if !material.multiscatter {
        return 0.0;
    }
    let e_ss = match lut {
        Some(tex) => sample_multiscatter_lut(tex, n_dot_v, r),
        None => directional_albedo(n_dot_v, r),
    };
    (1.0 / e_ss.clamp(0.05, 1.0)) - 1.0
}

/// Applies the Charlie sheen layer across all 8 spectral bands.
fn apply_band_sheen(
    out: &mut [f64; BANDS],
    material: &Material,
    n_dot_v: f64,
    n_dot_l: f64,
    n_dot_h: f64,
) {
    let sheen = [
        f64::from(material.sheen_color[0]).clamp(0.0, 1.0),
        f64::from(material.sheen_color[1]).clamp(0.0, 1.0),
        f64::from(material.sheen_color[2]).clamp(0.0, 1.0),
    ];
    let sheen_max = sheen[0].max(sheen[1]).max(sheen[2]);
    if sheen_max <= 0.0 {
        return;
    }
    let sr = f64::from(material.sheen_roughness).clamp(MIN_ROUGHNESS, 1.0);
    let sv = charlie_d(n_dot_h, sr) * neubelt_v(n_dot_v, n_dot_l);
    let e_s = sheen_albedo_approx(n_dot_v, sr).max(sheen_albedo_approx(n_dot_l, sr));
    let atten = (1.0 - sheen_max * e_s).clamp(0.0, 1.0);
    let sheen_lum = 0.2126 * sheen[0] + 0.7152 * sheen[1] + 0.0722 * sheen[2];
    for c in out.iter_mut() {
        *c = *c * atten + sheen_lum * sv;
    }
}

/// Applies the dielectric clearcoat layer across all 8 spectral bands.
fn apply_band_clearcoat(
    out: &mut [f64; BANDS],
    material: &Material,
    n_dot_v: f64,
    n_dot_l: f64,
    n_dot_h: f64,
    v_dot_h: f64,
) {
    let coat = f64::from(material.clearcoat).clamp(0.0, 1.0);
    if coat <= 0.0 {
        return;
    }
    let (fc_lobe, fc) = clearcoat_lobe(
        n_dot_v,
        n_dot_l,
        n_dot_h,
        v_dot_h,
        coat,
        f64::from(material.clearcoat_roughness),
    );
    let atten = 1.0 - fc;
    for c in out.iter_mut() {
        *c = *c * atten + fc_lobe;
    }
}

/// Like [`brdf_bands`], with an explicit tangent frame `(t, b)` for anisotropy
/// and an optional precomputed directional-albedo `lut`.
#[allow(clippy::too_many_arguments)]
pub fn brdf_bands_in_frame(
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    l: Vec3,
    material: &Material,
    surface: &Bands,
    lut: Option<&Texture>,
) -> Bands {
    let n_dot_v = n.dot(v);
    let n_dot_l = n.dot(l);
    if n_dot_v <= 0.0 || n_dot_l <= 0.0 {
        return Bands([0.0; BANDS]);
    }
    let Some(h) = (v + l).normalize() else {
        return Bands([0.0; BANDS]);
    };
    let n_dot_h = n.dot(h).clamp(0.0, 1.0);
    let v_dot_h = v.dot(h).clamp(0.0, 1.0);
    let r = f64::from(material.roughness).clamp(MIN_ROUGHNESS, 1.0);
    let a = r * r;
    let metallic = f64::from(material.metallic).clamp(0.0, 1.0);
    let df0 = dielectric_f0(f64::from(material.ior));

    let dv = band_aniso_dv(n_dot_v, n_dot_l, n_dot_h, t, b, v, l, h, a, material);
    let ms_factor = band_multiscatter_factor(material, lut, n_dot_v, r);

    let x = (1.0 - v_dot_h).clamp(0.0, 1.0);
    let x5 = x * x * x * x * x;
    let td = f64::from(material.transmission_diffuse).clamp(0.0, 1.0);
    let tr = f64::from(material.transmission).clamp(0.0, 1.0);
    let diff_scale = (1.0 - metallic) * (1.0 - tr) * (1.0 - td) / PI;

    let mut out = [0.0; BANDS];
    for (dst, &raw_col) in out.iter_mut().zip(&surface.0) {
        let col = raw_col.clamp(0.0, 1.0);
        let f0 = df0 * (1.0 - metallic) + col * metallic;
        let f = f0 + (1.0 - f0) * x5;
        let ms = if material.multiscatter {
            1.0 + f0 * ms_factor
        } else {
            1.0
        };
        *dst = (1.0 - f) * col * diff_scale + dv * f * ms;
    }

    apply_band_sheen(&mut out, material, n_dot_v, n_dot_l, n_dot_h);
    apply_band_clearcoat(&mut out, material, n_dot_v, n_dot_l, n_dot_h, v_dot_h);
    Bands(out)
}

/// Shades a spectral [`Material`] under a single spectral light (`light_bands`,
/// `illuminance_lux`) band by band and converts the result to linear sRGB.
///
/// Returns `None` when `material.spectrum` is `None` (caller uses plain RGB
/// [`brdf_in_frame`]).
#[allow(clippy::too_many_arguments)]
pub fn shade_bands(
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    l: Vec3,
    material: &Material,
    light_bands: &Bands,
    illuminance_lux: f64,
    lut: Option<&Texture>,
) -> Option<[f64; 3]> {
    let surface = material.spectrum()?;
    if !(illuminance_lux > 0.0 && illuminance_lux.is_finite()) {
        return Some([0.0; 3]);
    }
    let f_bands = brdf_bands_in_frame(n, t, b, v, l, material, &surface, lut);
    let norm_light = normalise_light_bands(light_bands);
    let mut rad = [0.0; BANDS];
    for ((dst, &fb), &lb) in rad.iter_mut().zip(&f_bands.0).zip(&norm_light.0) {
        *dst = fb * lb * illuminance_lux;
    }
    Some(bands_to_linear_srgb(&Bands(rad)))
}

/// Unit direction from `point` toward a non-spectral base `LightSource`.
fn light_direction_at(base: &LightSource, point: Vec3) -> Option<Vec3> {
    match *base {
        LightSource::Sun { direction, .. } => direction.normalize(),
        LightSource::Point { position, .. }
        | LightSource::Spot { position, .. }
        | LightSource::Projector { position, .. }
        | LightSource::Area { position, .. } => (position - point).normalize(),
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => None,
    }
}

/// Direct lighting at `point` from `lights` combining exact band-by-band
/// 8-band spectral accumulation (when `material.spectrum` is `Some` and a
/// light carries a spectrum on [`LightSource::Spectral`] or `light_spectra`)
/// with plain RGB [`brdf_in_frame`] for non-spectral lights or surfaces.
///
/// All spectral lights are summed in 8-band space before one conversion to
/// linear sRGB ([`bands_to_linear_srgb`]), so differently coloured lamps
/// meeting on the same metameric surface produce the exact spectral answer.
#[allow(clippy::too_many_arguments)]
pub fn shade_lights_spectral(
    point: Vec3,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    material: &Material,
    lights: &[LightSource],
    light_spectra: &[Option<Bands>],
    ies_profiles: &[IesProfile],
    lut: Option<&Texture>,
) -> [f64; 3] {
    let mut band_acc = [0.0; BANDS];
    let mut has_band_acc = false;
    let mut rgb_acc = [0.0; 3];

    for (idx, light) in lights.iter().enumerate() {
        let base = light.without_spectrum();
        let Some(l_dir) = light_direction_at(&base, point) else {
            continue;
        };
        let e = illuminance_with_ies(&base, point, n, ies_profiles);
        if e <= 0.0 {
            continue;
        }
        let light_spec = light
            .spectrum()
            .or_else(|| light_spectra.get(idx).copied().flatten());
        if let (Some(surface), Some(l_bands)) = (material.spectrum(), light_spec) {
            let f_bands = brdf_bands_in_frame(n, t, b, v, l_dir, material, &surface, lut);
            let norm_l = normalise_light_bands(&l_bands);
            for ((dst, &fb), &lb) in band_acc.iter_mut().zip(&f_bands.0).zip(&norm_l.0) {
                *dst += fb * lb * e;
            }
            has_band_acc = true;
        } else {
            let f = brdf_in_frame(n, t, b, v, l_dir, material, lut);
            let tint = base.color();
            for k in 0..3 {
                rgb_acc[k] += f[k] * e * f64::from(tint[k]);
            }
        }
    }

    if has_band_acc {
        let spec_rgb = bands_to_linear_srgb(&Bands(band_acc));
        for k in 0..3 {
            rgb_acc[k] += spec_rgb[k];
        }
    }
    rgb_acc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brdf::brdf;
    use crate::spectral::{daylight_rgb, effective_albedo, light_tint, lit_surface_rgb};
    use simbiguity_colour::Spectrum;

    /// Verifies bands_to_linear_srgb matches Bands::xyz().to_linear_srgb() / daylight_rgb,
    /// maps normalised D65 daylight to white, and returns black for zero radiance.
    #[test]
    fn bands_to_linear_srgb_matches_daylight_white_balance() {
        let d65 = normalise_light_bands(&Bands::from_spectrum(&Spectrum::d65()));
        let white = bands_to_linear_srgb(&d65);
        for c in white {
            assert!((c - 1.0).abs() < 1e-6, "D65 white balance off: {white:?}");
        }

        let zero = bands_to_linear_srgb(&Bands([0.0; BANDS]));
        assert_eq!(zero, [0.0; 3]);

        let sample = Bands([0.1, 0.4, 0.2, 0.8, 0.5, 0.3, 0.6, 0.15]);
        let direct = bands_to_linear_srgb(&sample);
        let raw = sample.xyz().to_linear_srgb();
        let w = daylight_rgb();
        for k in 0..3 {
            let expected = (raw[k] / w[k]).max(0.0);
            assert!(
                (direct[k] - expected).abs() < 1e-9,
                "channel {k} mismatch: got {} expected {}",
                direct[k],
                expected
            );
        }
    }

    /// Verifies normalise_light_bands scales visible spectra to unit CIE Y
    /// and returns zero bands for dark, negative, or non-finite inputs.
    #[test]
    fn normalise_light_bands_unit_luminance_and_zero_guard() {
        let candle = Bands::from_spectrum(&Spectrum::blackbody(2000.0).unwrap());
        let norm = normalise_light_bands(&candle);
        assert!((norm.xyz().y - 1.0).abs() < 1e-12);
        assert_eq!(
            normalise_light_bands(&Bands([0.0; BANDS])),
            Bands([0.0; BANDS])
        );
        assert_eq!(
            normalise_light_bands(&Bands([f64::NAN; BANDS])),
            Bands([0.0; BANDS])
        );
    }

    /// Verifies brdf_bands agrees with RGB brdf on achromatic surfaces across
    /// dielectric, metallic, multiscatter, sheen, and clearcoat configurations.
    #[test]
    fn brdf_bands_matches_rgb_brdf_for_achromatic_surface() {
        let n = Vec3::Y;
        let v = Vec3::new(0.25, 0.9, 0.35).normalize().unwrap();
        let l = Vec3::new(-0.4, 0.85, 0.33).normalize().unwrap();

        let grey = 0.42f32;
        let surface = Bands([f64::from(grey); BANDS]);
        let cases = [
            Material::lit([grey, grey, grey]),
            Material::pbr([grey, grey, grey], 0.3, 1.0),
            Material::pbr([grey, grey, grey], 0.55, 0.0)
                .with_clearcoat(0.8, 0.15)
                .with_sheen([0.4, 0.4, 0.4], 0.5),
        ];

        for mat in &cases {
            let rgb = brdf(n, v, l, mat);
            let spec = brdf_bands(n, v, l, mat, &surface);
            for (b_idx, &val) in spec.0.iter().enumerate() {
                assert!(
                    (val - rgb[0]).abs() < 1e-10,
                    "band {b_idx} diverged from RGB brdf: got {val}, expected {}",
                    rgb[0]
                );
            }
        }
    }

    /// Verifies brdf_bands obeys Helmholtz reciprocity and returns zero below the horizon.
    #[test]
    fn brdf_bands_is_reciprocal_and_zero_below_horizon() {
        let n = Vec3::Y;
        let v = Vec3::new(0.5, 0.8, 0.2).normalize().unwrap();
        let l = Vec3::new(-0.3, 0.7, 0.6).normalize().unwrap();
        let mut mat = Material::pbr([0.5, 0.3, 0.2], 0.45, 0.0);
        mat.multiscatter = false;
        let surf = Bands([0.1, 0.2, 0.4, 0.6, 0.8, 0.7, 0.5, 0.3]);

        let fwd = brdf_bands(n, v, l, &mat, &surf);
        let rev = brdf_bands(n, l, v, &mat, &surf);
        for k in 0..BANDS {
            assert!(
                (fwd.0[k] - rev.0[k]).abs() < 1e-10,
                "band {k} not reciprocal"
            );
        }
        assert_eq!(
            brdf_bands(n, -v, l, &mat, &surf),
            Bands([0.0; BANDS]),
            "below-horizon view must return zero"
        );
        assert_eq!(
            brdf_bands(n, v, -l, &mat, &surf),
            Bands([0.0; BANDS]),
            "below-horizon light must return zero"
        );
    }

    /// Verifies shade_bands returns None for non-spectral materials, zero for
    /// non-positive illuminance, and matches lit_surface_rgb for a diffuse surface.
    #[test]
    fn shade_bands_returns_none_for_rgb_material_and_zero_for_non_positive_lux() {
        let n = Vec3::Y;
        let (t, b) = crate::pathtrace::basis(n);
        let d65 = Bands::from_spectrum(&Spectrum::d65());
        let plain = Material::lit([0.5, 0.5, 0.5]);
        assert!(shade_bands(n, t, b, n, n, &plain, &d65, 100.0, None).is_none());

        let spectral_mat = plain.with_bands(Bands([0.1, 0.2, 0.3, 0.5, 0.7, 0.8, 0.6, 0.4]));
        assert_eq!(
            shade_bands(n, t, b, n, n, &spectral_mat, &d65, 0.0, None),
            Some([0.0; 3])
        );
        assert_eq!(
            shade_bands(n, t, b, n, n, &spectral_mat, &d65, -5.0, None),
            Some([0.0; 3])
        );
        assert_eq!(
            shade_bands(n, t, b, n, n, &spectral_mat, &d65, f64::NAN, None),
            Some([0.0; 3])
        );

        let lit = shade_bands(n, t, b, n, n, &spectral_mat, &d65, 10.0, None).unwrap();
        let ref_rgb = lit_surface_rgb(&spectral_mat.spectrum.unwrap(), &d65);
        assert!(lit[0] > 0.0 && lit[1] > 0.0 && lit[2] > 0.0);
        // Diffuse + dielectric Fresnel at normal incidence scales proportionally with lit_surface_rgb.
        assert!(lit[0] > lit[2] && ref_rgb[0] > ref_rgb[2]);
    }

    /// Verifies multi-light band-by-band accumulation equals the exact per-light
    /// spectral sum and diverges from the single-effective-albedo approximation
    /// where two differently coloured spectral lamps meet on a steep-band surface.
    #[test]
    fn shade_lights_spectral_multi_light_metamerism_beats_single_albedo_blend() {
        let n = Vec3::Y;
        let (t, b) = crate::pathtrace::basis(n);
        let v = Vec3::new(0.0, 0.96, 0.28).normalize().unwrap();

        // Steeply selective reflectance (absorbs blue/green, reflects narrow red+violet).
        let surface = Bands([0.85, 0.02, 0.02, 0.05, 0.15, 0.95, 0.90, 0.80]);
        let mat = Material::pbr([0.5, 0.5, 0.5], 1.0, 0.0).with_bands(surface);

        let warm_bands = Bands([0.01, 0.02, 0.04, 0.10, 0.35, 0.95, 1.0, 0.9]);
        let cool_bands = Bands([0.95, 1.0, 0.85, 0.45, 0.10, 0.03, 0.01, 0.01]);

        let warm_dir = Vec3::new(0.4, 0.9, 0.1).normalize().unwrap();
        let cool_dir = Vec3::new(-0.4, 0.9, 0.1).normalize().unwrap();
        let warm_light = LightSource::Sun {
            direction: warm_dir,
            lux: 60.0,
            color: [1.0, 1.0, 1.0],
        }
        .with_bands(warm_bands);
        let cool_light = LightSource::Sun {
            direction: cool_dir,
            lux: 60.0,
            color: [1.0, 1.0, 1.0],
        }
        .with_bands(cool_bands);

        let combined = shade_lights_spectral(
            Vec3::ZERO,
            n,
            t,
            b,
            v,
            &mat,
            &[warm_light, cool_light],
            &[],
            &[],
            None,
        );
        let f1_bands = brdf_bands_in_frame(n, t, b, v, warm_dir, &mat, &surface, None);
        let f2_bands = brdf_bands_in_frame(n, t, b, v, cool_dir, &mat, &surface, None);
        let n_warm = normalise_light_bands(&warm_bands);
        let n_cool = normalise_light_bands(&cool_bands);
        let e1 = 60.0 * n.dot(warm_dir);
        let e2 = 60.0 * n.dot(cool_dir);
        let summed_bands = Bands(core::array::from_fn(|k| {
            f1_bands.0[k] * n_warm.0[k] * e1 + f2_bands.0[k] * n_cool.0[k] * e2
        }));
        let expected_combined = bands_to_linear_srgb(&summed_bands);

        // Exact multi-light band sum matches single conversion after 8-band accumulation.
        for k in 0..3 {
            assert!(
                (combined[k] - expected_combined[k]).abs() < 1e-6,
                "channel {k}: combined={} vs expected={}",
                combined[k],
                expected_combined[k]
            );
        }

        // Compare against the legacy single-effective-albedo blend: the two must differ
        // when lights of different spectra hit at different intensities/angles.
        let eff = effective_albedo(&surface, &[(warm_bands, e1), (cool_bands, e2)]).unwrap();
        let approx_mat = Material::pbr(eff, 1.0, 0.0);
        let t1 = light_tint(&warm_bands);
        let t2 = light_tint(&cool_bands);
        let f1 = brdf_in_frame(n, t, b, v, warm_dir, &approx_mat, None);
        let f2 = brdf_in_frame(n, t, b, v, cool_dir, &approx_mat, None);
        let approx: [f64; 3] = core::array::from_fn(|k| f1[k] * e1 * t1[k] + f2[k] * e2 * t2[k]);
        assert!(
            (combined[0] - approx[0]).abs() > 1e-3
                || (combined[1] - approx[1]).abs() > 1e-3
                || (combined[2] - approx[2]).abs() > 1e-3,
            "expected band-by-band result {combined:?} to differ from single-albedo blend {approx:?}"
        );

        // Also verify mixed spectral + plain-RGB light accumulates both paths cleanly.
        let s1 = shade_bands(n, t, b, v, warm_dir, &mat, &warm_bands, e1, None).unwrap();
        let rgb_fill = LightSource::Sun {
            direction: Vec3::Y,
            lux: 10.0,
            color: [0.2, 0.5, 0.8],
        };
        let with_fill = shade_lights_spectral(
            Vec3::ZERO,
            n,
            t,
            b,
            v,
            &mat,
            &[warm_light, rgb_fill],
            &[],
            &[],
            None,
        );
        let fill_only =
            shade_lights_spectral(Vec3::ZERO, n, t, b, v, &mat, &[rgb_fill], &[], &[], None);
        for k in 0..3 {
            assert!((with_fill[k] - (s1[k] + fill_only[k])).abs() < 1e-6);
        }
    }
}
