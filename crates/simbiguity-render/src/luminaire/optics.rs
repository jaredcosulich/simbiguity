//! Internal optical calculations for [`crate::luminaire`]: drum/hood
//! geometry, solid-angle escape fractions, Lambertian shade luminance,
//! spectral emissive tint/strength, and IES intensity profile synthesis.

use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_colour::{Bands, Spectrum};
use simbiguity_math::float;

use crate::brdf::{exposure, PI};
use crate::luminaire::Fabric;
use crate::photometry::IesProfile;
use crate::spectral::{light_tint, lit_surface_rgb};

/// Solid-angle fractions and dimensions of a drum shade.
pub(crate) struct DrumMetrics {
    pub(crate) theta_bot: f64,
    pub(crate) theta_top_z: f64,
    pub(crate) f_bot: f64,
    pub(crate) f_top: f64,
    pub(crate) f_side: f64,
    pub(crate) area_side: f64,
}

/// Solid-angle fraction of the upper drum aperture `[π − theta_top_z, π]`
/// unobstructed by the pendant's E26 screw base, brass socket cup and top
/// spider/baffle assembly.
fn pendant_top_visibility(theta_deg: f64) -> f64 {
    0.16 * (1.0 - 0.85 * smoothstep(130.0, 175.0, theta_deg))
}

/// Exact solid-angle fraction `0.5 ∫_{π - theta_top_z}^{π} pendant_top_visibility(θ) sin θ dθ`.
fn drum_top_open_fraction(theta_top_z: f64) -> f64 {
    let start = PI - theta_top_z;
    let span = theta_top_z;
    if span <= 1e-9 {
        return 0.0;
    }
    let n = 48usize;
    let d_theta = span / n as f64;
    let mut acc = 0.0;
    for i in 0..n {
        let theta = start + (i as f64 + 0.5) * d_theta;
        acc += pendant_top_visibility(theta.to_degrees()) * float::sin(theta) * d_theta;
    }
    0.5 * acc
}

pub(crate) fn drum_metrics(r_top: f64, r_bottom: f64, height: f64, bulb_y: f64) -> DrumMetrics {
    let rt = r_top.max(1e-4);
    let rb = r_bottom.max(1e-4);
    let h = height.max(1e-4);
    let half_h = 0.5 * h;
    let limit = (half_h - 1e-4).max(0.0);
    let clamped_y = float::clamp_f64(bulb_y, -limit, limit);
    let h_bot = (half_h + clamped_y).max(1e-4);
    let h_top = (half_h - clamped_y).max(1e-4);

    let theta_bot = float::atan(rb / h_bot);
    let theta_top_z = float::atan(rt / h_top);
    let f_bot = 0.5 * (1.0 - float::cos(theta_bot));
    let f_top = 0.5 * (1.0 - float::cos(theta_top_z));
    let f_open = float::clamp_f64(f_bot + f_top, 0.0, 1.0);
    let f_side = (1.0 - f_open).max(0.0);
    let dr = rb - rt;
    let slant = float::sqrt(h * h + dr * dr);
    let area_side = PI * (rt + rb) * slant;

    DrumMetrics {
        theta_bot,
        theta_top_z,
        f_bot,
        f_top,
        f_side,
        area_side,
    }
}

/// Smoothstep in `[0, 1]`.
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if float::abs(span) < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = float::clamp_f64((x - edge0) / span, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline(never)]
fn build_angle_grid(edges_deg: &[f64]) -> Vec<f64> {
    let mut angles = Vec::with_capacity(91 + edges_deg.len() * 3);
    for step in 0..=90 {
        angles.push((step * 2) as f64);
    }
    for &e in edges_deg {
        if e.is_finite() && e > 0.0 && e < 180.0 {
            for delta in [-0.5, 0.0, 0.5] {
                angles.push(float::clamp_f64(e + delta, 0.0, 180.0));
            }
        }
    }
    for i in 1..angles.len() {
        let mut j = i;
        while j > 0 {
            match (angles.get(j - 1), angles.get(j)) {
                (Some(&a), Some(&b)) if a > b => {
                    angles.swap(j - 1, j);
                    j -= 1;
                }
                _ => break,
            }
        }
    }
    let mut out = Vec::with_capacity(angles.len());
    for a in angles {
        if out.last().is_some_and(|&prev| a - prev < 0.05) {
            continue;
        }
        out.push(a);
    }
    if let Some(last) = out.last_mut() {
        *last = 180.0;
    }
    out
}

/// Constructs an axially symmetric [`IesProfile`] from pre-built angle and
/// candela vectors, scaled so its exact spherical integral equals `lumens`.
#[inline(never)]
fn finish_symmetric_profile(
    name: &str,
    vertical_angles_deg: Vec<f64>,
    candela: Vec<f64>,
    lumens: f64,
) -> IesProfile {
    let mut p = IesProfile {
        name: name.to_string(),
        nominal_lumens: lumens.max(0.0),
        vertical_angles_deg,
        horizontal_angles_deg: vec![0.0],
        candela,
    };
    let raw = p.total_lumens();
    if raw > 1e-12 && lumens > 0.0 {
        let s = lumens / raw;
        for c in &mut p.candela {
            *c *= s;
        }
    }
    p
}

/// Fractional visibility of a bare A19 bulb past its E26 screw base at polar
/// angle `theta_deg` from nadir (`0°` = bottom tip, `180°` = screw cap).
fn bare_a19_visibility(theta_deg: f64) -> f64 {
    1.0 - 0.95 * smoothstep(138.0, 178.0, theta_deg)
}

/// Fraction of total isotropic flux escaping a bare A19 bulb past its base.
fn bare_a19_escape_fraction() -> f64 {
    let n = 180usize;
    let d_theta = PI / n as f64;
    let mut acc = 0.0;
    for i in 0..n {
        let theta = (i as f64 + 0.5) * d_theta;
        acc += bare_a19_visibility(theta.to_degrees()) * float::sin(theta) * d_theta;
    }
    acc * 0.5
}

#[inline(never)]
pub(crate) fn emissive_tint_from_spectrum(spec: &Spectrum, tint_bands: Option<&Bands>) -> [f32; 3] {
    let light_bands = Bands::from_spectrum(spec);
    let raw = match tint_bands {
        Some(tb) => lit_surface_rgb(tb, &light_bands),
        None => light_tint(&light_bands),
    };
    let peak = raw[0].max(raw[1]).max(raw[2]);
    if peak > 1e-12 && peak.is_finite() {
        [
            (raw[0] / peak) as f32,
            (raw[1] / peak) as f32,
            (raw[2] / peak) as f32,
        ]
    } else {
        [1.0, 1.0, 1.0]
    }
}

#[inline(never)]
pub(crate) fn emissive_pair_from_spectrum(
    spec: &Spectrum,
    tint_bands: Option<&Bands>,
    lum: f64,
    ev100: f64,
    cap: f64,
) -> ([f32; 3], f32) {
    let tint = emissive_tint_from_spectrum(spec, tint_bands);
    let strength = emissive_strength_for(lum, tint, ev100, cap);
    (tint, strength)
}

#[inline(never)]
pub(crate) fn emissive_strength_for(lum: f64, tint: [f32; 3], ev100: f64, cap: f64) -> f32 {
    if lum <= 0.0 {
        return 0.0;
    }
    let y_tint =
        0.2126 * f64::from(tint[0]) + 0.7152 * f64::from(tint[1]) + 0.0722 * f64::from(tint[2]);
    if y_tint <= 1e-9 {
        return 0.0;
    }
    (lum * exposure(ev100) / y_tint).min(cap) as f32
}

pub(crate) fn bare_output_lumens(phi: f64) -> f64 {
    phi * bare_a19_escape_fraction()
}

#[inline(never)]
pub(crate) fn drum_output_lumens(
    phi: f64,
    r_top: f64,
    r_bottom: f64,
    height: f64,
    bulb_y: f64,
    fabric: &Fabric,
) -> f64 {
    let m = drum_metrics(r_top, r_bottom, height, bulb_y);
    let (tau, rho) = fabric.clamped_optics();
    let denom = (1.0 - rho * m.f_side).max(1e-6);
    let f_top_eff = drum_top_open_fraction(m.theta_top_z).min(m.f_top);
    let f_open_eff = float::clamp_f64(m.f_bot + f_top_eff, 0.0, 1.0);
    let escape_frac = f_open_eff + (tau + rho * f_open_eff) * m.f_side / denom;
    phi * float::clamp_f64(escape_frac, 0.0, 1.0)
}

#[inline(never)]
pub(crate) fn hood_output_lumens(phi: f64, lip_angle_deg: f64, fabric: &Fabric) -> f64 {
    let theta_lip = float::clamp_f64(lip_angle_deg, 1.0, 89.0).to_radians();
    let f_open = 0.5 * (1.0 - float::cos(theta_lip));
    let f_hood = (1.0 - f_open).max(0.0);
    let (tau, rho) = fabric.clamped_optics();
    let denom = (1.0 - rho * f_hood).max(1e-6);
    let escape_frac = f_open + (tau + rho * f_open) * f_hood / denom;
    phi * float::clamp_f64(escape_frac, 0.0, 1.0)
}

#[inline(never)]
pub(crate) fn drum_shade_luminance(
    phi: f64,
    r_top: f64,
    r_bottom: f64,
    height: f64,
    bulb_y: f64,
    fabric: &Fabric,
) -> f64 {
    let m = drum_metrics(r_top, r_bottom, height, bulb_y);
    let (tau, _) = fabric.clamped_optics();
    let phi_side = phi * m.f_side;
    if m.area_side > 1e-9 {
        (tau * phi_side) / (PI * m.area_side)
    } else {
        0.0
    }
}

#[inline(never)]
pub(crate) fn hood_shade_luminance(
    phi: f64,
    half_width: f64,
    depth: f64,
    lip_angle_deg: f64,
    fabric: &Fabric,
) -> f64 {
    let theta_lip = float::clamp_f64(lip_angle_deg, 1.0, 89.0).to_radians();
    let f_open = 0.5 * (1.0 - float::cos(theta_lip));
    let f_hood = (1.0 - f_open).max(0.0);
    let (tau, _) = fabric.clamped_optics();
    let w = half_width.max(1e-4);
    let d = depth.max(1e-4);
    let area_hood = PI * w * float::sqrt(w * w + d * d) * 1.4;
    let phi_hood = phi * f_hood;
    (tau * phi_hood) / (PI * area_hood)
}

#[inline(never)]
pub(crate) fn bare_profile(name: &str, phi: f64) -> IesProfile {
    let out_lumens = bare_output_lumens(phi);
    let i_bulb = phi / (4.0 * PI);
    let angles = build_angle_grid(&[]);
    let mut candela = Vec::with_capacity(angles.len());
    for &deg in &angles {
        candela.push((i_bulb * bare_a19_visibility(deg)).max(0.0));
    }
    finish_symmetric_profile(name, angles, candela, out_lumens)
}

#[inline(never)]
pub(crate) fn drum_profile(
    name: &str,
    phi: f64,
    r_top: f64,
    r_bottom: f64,
    height: f64,
    bulb_y: f64,
    fabric: &Fabric,
) -> IesProfile {
    let i_bulb = phi / (4.0 * PI);
    let m = drum_metrics(r_top, r_bottom, height, bulb_y);
    let (tau, rho) = fabric.clamped_optics();
    let denom = (1.0 - rho * m.f_side).max(1e-6);
    let f_top_eff = drum_top_open_fraction(m.theta_top_z).min(m.f_top);
    let f_open_eff = float::clamp_f64(m.f_bot + f_top_eff, 0.0, 1.0);
    let escape_frac = f_open_eff + (tau + rho * f_open_eff) * m.f_side / denom;
    let out_lumens = phi * float::clamp_f64(escape_frac, 0.0, 1.0);
    let phi_trans_total = phi * tau * m.f_side / denom;
    let phi_inter_open = phi * rho * f_open_eff * m.f_side / denom;
    let (phi_esc_bot, phi_esc_top) = if f_open_eff > 1e-9 {
        (
            phi_inter_open * (m.f_bot / f_open_eff),
            phi_inter_open * (f_top_eff / f_open_eff),
        )
    } else {
        (0.0, 0.0)
    };
    let bot_deg = m.theta_bot.to_degrees();
    let top_deg = 180.0 - m.theta_top_z.to_degrees();
    let angles = build_angle_grid(&[bot_deg, top_deg]);
    let mut candela = Vec::with_capacity(angles.len());
    for &deg in &angles {
        let theta = deg.to_radians();
        let direct_bot = 1.0 - smoothstep(bot_deg - 0.5, bot_deg + 0.5, deg);
        let direct_top =
            smoothstep(top_deg - 4.0, top_deg + 8.0, deg) * pendant_top_visibility(deg);
        let i_direct = i_bulb * (direct_bot + direct_top).min(1.0);
        let i_side = (phi_trans_total / (PI * PI)) * float::sin(theta);
        let cos_t = float::cos(theta);
        let i_esc = if cos_t > 0.0 {
            (phi_esc_bot / PI) * cos_t
        } else {
            (phi_esc_top / PI) * (-cos_t)
        };
        candela.push((i_direct + i_side + i_esc).max(0.0));
    }
    finish_symmetric_profile(name, angles, candela, out_lumens)
}

#[inline(never)]
pub(crate) fn hood_profile(
    name: &str,
    phi: f64,
    lip_angle_deg: f64,
    fabric: &Fabric,
) -> IesProfile {
    let i_bulb = phi / (4.0 * PI);
    let lip = float::clamp_f64(lip_angle_deg, 1.0, 89.0);
    let theta_lip = lip.to_radians();
    let f_open = 0.5 * (1.0 - float::cos(theta_lip));
    let f_hood = (1.0 - f_open).max(0.0);
    let (tau, rho) = fabric.clamped_optics();
    let denom = (1.0 - rho * f_hood).max(1e-6);
    let escape_frac = f_open + (tau + rho * f_open) * f_hood / denom;
    let out_lumens = phi * float::clamp_f64(escape_frac, 0.0, 1.0);
    let phi_trans_total = phi * tau * f_hood / denom;
    let phi_refl_down = phi * rho * f_open * f_hood / denom;
    let angles = build_angle_grid(&[lip, 90.0]);
    let mut candela = Vec::with_capacity(angles.len());
    for &deg in &angles {
        let theta = deg.to_radians();
        let direct = 1.0 - smoothstep(lip - 1.0, lip + 1.0, deg);
        let i_direct = i_bulb * direct;
        let cos_t = float::cos(theta);
        let i_refl = if cos_t > 0.0 {
            let sin_lip = float::sin(theta_lip).max(1e-4);
            let cap_norm = PI * sin_lip * sin_lip;
            let rim_fade = 1.0 - smoothstep(lip - 2.0, (lip + 14.0).min(89.5), deg);
            (phi_refl_down / cap_norm) * cos_t * rim_fade
        } else {
            0.0
        };
        let i_glass = if deg >= lip - 1.0 {
            phi_trans_total / (4.0 * PI * f_hood.max(1e-4))
        } else {
            0.0
        };
        candela.push((i_direct + i_refl + i_glass).max(0.0));
    }
    finish_symmetric_profile(name, angles, candela, out_lumens)
}
