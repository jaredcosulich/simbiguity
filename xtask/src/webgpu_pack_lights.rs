//! Analytic light, MIS spherical area light, `E_ss` multiscatter LUT, and IES
//! profile binary packers for the `WGPT` WebGPU compute path-tracer scene format.

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{multiscatter_lut, PI};
use simbiguity_render::scene::{LightShape, LightSource};
use simbiguity_render::trace::TraceScene;

use crate::webgpu_pack_shading::push_f32;

/// Polar samples per packed 1D IES profile (`0..=180` deg padded to 192 floats).
pub(crate) const IES_SAMPLES: usize = 192;

#[derive(Default)]
struct PackedLightFields {
    kind: f32,
    p0: [f32; 3],
    col: [f32; 3],
    intensity: f32,
    p2: [f32; 3],
    w_or_r: f32,
    p3: [f32; 3],
    h_or_in: f32,
    range: f32,
    outer: f32,
    ies_p1: f32,
}

fn vec3_f32(v: Vec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

fn encode_area_light(
    p0: [f32; 3],
    shape: LightShape,
    lumens: f64,
    range: f32,
    color: [f32; 3],
    aim: Vec3,
    ies_p1: f32,
) -> PackedLightFields {
    let mut f = PackedLightFields {
        p0,
        col: color,
        intensity: lumens as f32,
        range,
        ies_p1,
        ..PackedLightFields::default()
    };
    match shape {
        LightShape::Rect {
            right,
            up,
            width,
            height,
        } => {
            f.kind = 3.0;
            f.p2 = vec3_f32(right.normalize().unwrap_or(Vec3::X));
            f.w_or_r = width as f32;
            f.p3 = vec3_f32(up.normalize().unwrap_or(Vec3::Y));
            f.h_or_in = height as f32;
        }
        LightShape::Sphere { radius } => {
            f.kind = 4.0;
            f.p2 = vec3_f32(aim);
            f.w_or_r = radius as f32;
        }
        LightShape::Point => {
            f.kind = 1.0;
            f.p2 = vec3_f32(aim);
        }
        LightShape::Tube {
            axis: tube_axis,
            length,
            radius,
        } => {
            f.kind = 5.0;
            f.p2 = vec3_f32(tube_axis.normalize().unwrap_or(Vec3::X));
            f.w_or_r = length as f32;
            f.p3 = vec3_f32(aim);
            f.h_or_in = radius as f32;
        }
    }
    f
}

fn encode_analytic_light(light: LightSource) -> PackedLightFields {
    let finite_range = |r: f64| if r.is_finite() { r as f32 } else { 0.0 };
    match light.without_spectrum() {
        LightSource::Sun {
            direction,
            lux,
            color,
        } => PackedLightFields {
            kind: 0.0,
            p0: vec3_f32(direction.normalize().unwrap_or(Vec3::Y)),
            col: color,
            intensity: lux as f32,
            ..PackedLightFields::default()
        },
        LightSource::Point {
            position,
            lumens,
            range,
            color,
        } => PackedLightFields {
            kind: 1.0,
            p0: vec3_f32(position),
            col: color,
            intensity: lumens as f32,
            range: finite_range(range),
            ..PackedLightFields::default()
        },
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            color,
        } => PackedLightFields {
            kind: 2.0,
            p0: vec3_f32(position),
            col: color,
            intensity: lumens as f32,
            p2: vec3_f32(direction.normalize().unwrap_or(-Vec3::Y)),
            h_or_in: inner as f32,
            range: finite_range(range),
            outer: outer as f32,
            ..PackedLightFields::default()
        },
        LightSource::Area {
            position,
            shape,
            lumens,
            range,
            color,
            axis,
            ies,
        } => encode_area_light(
            vec3_f32(position),
            shape,
            lumens,
            finite_range(range),
            color,
            axis.normalize().unwrap_or(-Vec3::Y),
            ies.map_or(0.0f32, |id| (id.0 + 1) as f32),
        ),
        LightSource::Projector {
            position,
            direction,
            lux,
            range,
            color,
            ..
        } => PackedLightFields {
            kind: 1.0,
            p0: vec3_f32(position),
            col: color,
            intensity: lux as f32,
            p2: vec3_f32(direction.normalize().unwrap_or(-Vec3::Z)),
            range: finite_range(range),
            ..PackedLightFields::default()
        },
        LightSource::Spectral { .. } => PackedLightFields::default(),
    }
}

/// Packs analytic lights (5 `vec4<f32>` = 80 bytes per light).
pub(crate) fn pack_analytic_lights(lights: &[LightSource]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(lights.len().max(1) * 80);
    if lights.is_empty() {
        for _ in 0..20 {
            push_f32(&mut buf, 0.0);
        }
        return buf;
    }
    for &light in lights {
        let f = encode_analytic_light(light);
        let words: [f32; 20] = [
            f.p0[0],
            f.p0[1],
            f.p0[2],
            f.kind,
            f.col[0],
            f.col[1],
            f.col[2],
            f.intensity,
            f.p2[0],
            f.p2[1],
            f.p2[2],
            f.w_or_r,
            f.p3[0],
            f.p3[1],
            f.p3[2],
            f.h_or_in,
            f.range,
            f.outer,
            f.ies_p1,
            0.0,
        ];
        for w in words {
            push_f32(&mut buf, w);
        }
    }
    buf
}

/// Packs spherical MIS area lights (4 `vec4<f32>` = 64 bytes per light).
pub(crate) fn pack_area_lights(trace: &TraceScene) -> Vec<u8> {
    let mut buf = Vec::with_capacity(trace.area_lights.len().max(1) * 64);
    if trace.area_lights.is_empty() {
        for _ in 0..16 {
            push_f32(&mut buf, 0.0);
        }
        return buf;
    }
    for al in &trace.area_lights {
        let rng = if al.range.is_finite() {
            al.range as f32
        } else {
            0.0
        };
        let (ax, has_spot, inner, outer) = match al.spot {
            Some((a, i, o)) => (vec3_f32(a), 1.0f32, i as f32, o as f32),
            None => ([0.0, -1.0, 0.0], 0.0f32, 0.0f32, 0.0f32),
        };
        let words: [f32; 16] = [
            al.center.x as f32,
            al.center.y as f32,
            al.center.z as f32,
            al.radius as f32,
            al.radiance[0] as f32,
            al.radiance[1] as f32,
            al.radiance[2] as f32,
            rng,
            ax[0],
            ax[1],
            ax[2],
            has_spot,
            inner,
            outer,
            0.0,
            0.0,
        ];
        for w in words {
            push_f32(&mut buf, w);
        }
    }
    buf
}

/// Packs the 32×32 `E_ss` multiscatter LUT into 1024 little-endian `f32`s.
pub(crate) fn pack_ess_lut(trace: &TraceScene) -> Vec<u8> {
    let ess_tex = trace.ess_lut.clone().unwrap_or_else(multiscatter_lut);
    let mut buf = Vec::with_capacity(1024 * 4);
    for px in ess_tex.pixels.chunks_exact(4).take(1024) {
        push_f32(&mut buf, f32::from(px[0]) / 255.0);
    }
    while buf.len() < 1024 * 4 {
        push_f32(&mut buf, 1.0);
    }
    buf
}

/// Packs IES polar multiplier tables (`IES_SAMPLES` floats per profile).
pub(crate) fn pack_ies_profiles(trace: &TraceScene) -> Vec<u8> {
    let mut buf = Vec::new();
    if trace.ies_profiles.is_empty() {
        for _ in 0..4 {
            push_f32(&mut buf, 1.0);
        }
        return buf;
    }
    for prof in &trace.ies_profiles {
        let avg_cd = prof.total_lumens() / (4.0 * PI);
        for deg in 0..IES_SAMPLES {
            let theta = (deg.min(180) as f64).to_radians();
            let mult = if avg_cd > 1e-12 {
                prof.candela_at(theta, 0.0) / avg_cd
            } else {
                0.0
            };
            push_f32(&mut buf, mult as f32);
        }
    }
    buf
}
