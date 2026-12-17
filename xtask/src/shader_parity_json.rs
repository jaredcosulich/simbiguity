//! Shared compact JSON serialization helpers for `xtask shader-parity-ref`.
//!
//! Used by `shader_parity`, `shader_parity_pbr`, `shader_parity_pbr_env`, and
//! `shader_parity_composite` so formatting logic is never duplicated across
//! reference emitters.

use std::fmt::Write as _;

use simbiguity_math::Vec3;
use simbiguity_render::scene::{Material, Texture};

/// Appends a 3-element JSON array `[x,y,z]` for a `Vec3`.
pub fn write_vec3(out: &mut String, v: Vec3) {
    let _ = write!(out, "[{},{},{}]", v.x, v.y, v.z);
}

/// Appends a 3-element JSON array `[r,g,b]` for an `[f64; 3]`.
pub fn write_arr3(out: &mut String, v: [f64; 3]) {
    let _ = write!(out, "[{},{},{}]", v[0], v[1], v[2]);
}

/// Appends a 4-element JSON array for a packed `[f32; 4]` GPU uniform.
pub fn write_arr4_f32(out: &mut String, v: [f32; 4]) {
    let _ = write!(
        out,
        "[{},{},{},{}]",
        f64::from(v[0]),
        f64::from(v[1]),
        f64::from(v[2]),
        f64::from(v[3])
    );
}

/// Appends a JSON array of `f32` values promoted losslessly to `f64`.
pub fn write_f32_slice(out: &mut String, values: &[f32]) {
    out.push('[');
    for (i, &v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{}", f64::from(v));
    }
    out.push(']');
}

/// Appends a JSON array of exact `f64` values.
pub fn write_f64_slice(out: &mut String, values: &[f64]) {
    out.push('[');
    for (i, &v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{v}");
    }
    out.push(']');
}

/// Appends a JSON array of `u8` texel bytes.
pub fn write_u8_slice(out: &mut String, values: &[u8]) {
    out.push('[');
    for (i, &v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{v}");
    }
    out.push(']');
}

/// Appends a JSON array of packed `u32` LUT words.
pub fn write_u32_slice(out: &mut String, values: &[u32]) {
    out.push('[');
    for (i, &v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{v}");
    }
    out.push(']');
}

/// Appends a JSON array of packed `[f32; 4]` GPU uniforms.
pub fn write_arr4_f32_slice(out: &mut String, values: &[[f32; 4]]) {
    out.push('[');
    for (i, &v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr4_f32(out, v);
    }
    out.push(']');
}

/// Appends a JSON array of `[r,g,b]` pixels.
pub fn write_rgb_grid(out: &mut String, pixels: &[[f64; 3]]) {
    out.push('[');
    for (i, p) in pixels.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_arr3(out, *p);
    }
    out.push(']');
}

/// Appends a JSON array of `[r,g,b,a]` pixels.
pub fn write_rgba_grid(out: &mut String, pixels: &[[f64; 4]]) {
    out.push('[');
    for (i, p) in pixels.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{},{},{},{}]", p[0], p[1], p[2], p[3]);
    }
    out.push(']');
}

/// Appends a JSON object `{width,height,pixels}` for an RGBA8 [`Texture`].
pub fn write_texture(out: &mut String, tex: &Texture) {
    let _ = write!(
        out,
        "{{\"width\":{},\"height\":{},\"pixels\":",
        tex.width, tex.height
    );
    write_u8_slice(out, &tex.pixels);
    out.push('}');
}

/// Appends PBR material uniform fields (`color`, `surface`, `coat`, `sheen`,
/// `multiscatter`, `transmissionDiffuse`) inside an open JSON object.
pub fn write_material_uniforms(out: &mut String, m: &Material) {
    let _ = write!(
        out,
        "\"color\":[{},{},{},1.0],\"surface\":[{},{},{},{}],\"coat\":[{},{},{},{}],\"sheen\":[{},{},{},{}],\"multiscatter\":{},\"transmissionDiffuse\":{}",
        f64::from(m.color[0]),
        f64::from(m.color[1]),
        f64::from(m.color[2]),
        f64::from(m.roughness),
        f64::from(m.metallic),
        f64::from(m.transmission),
        f64::from(m.ior),
        f64::from(m.clearcoat),
        f64::from(m.clearcoat_roughness),
        f64::from(m.anisotropy),
        f64::from(m.anisotropy_rotation),
        f64::from(m.sheen_color[0]),
        f64::from(m.sheen_color[1]),
        f64::from(m.sheen_color[2]),
        f64::from(m.sheen_roughness),
        if m.multiscatter { 1 } else { 0 },
        f64::from(m.transmission_diffuse),
    );
}
