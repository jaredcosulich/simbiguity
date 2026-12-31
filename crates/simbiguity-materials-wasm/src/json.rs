//! Allocation-light JSON formatting for [`simbiguity_materials`] catalog
//! entries, pair friction, and modified surfaces.
//!
//! Avoids `core::fmt` float formatting so the release `.wasm` stays small.

use std::string::String;

use simbiguity_materials::{
    friction_between, kinetic_friction_between, measured_pair, Finish, Heat, Look, Material,
    MaterialError, Mechanics, Phase, Sound, DEFAULT_DIELECTRIC_IOR,
};

fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

/// Appends `value` formatted with `decimals` fractional digits without `core::fmt`.
pub(crate) fn push_fixed(out: &mut String, value: f64, decimals: u32) {
    if !value.is_finite() {
        out.push_str("null");
        return;
    }
    let dec = decimals.min(6);
    let scale = 10_u64.pow(dec);
    let abs = value.abs();
    if abs * (scale as f64) >= 1.0e18 {
        if value < 0.0 {
            out.push('-');
        }
        push_u64(out, (abs + 0.5) as u64);
        return;
    }
    let scaled = (abs * (scale as f64) + 0.5) as u64;
    if value < 0.0 && scaled != 0 {
        out.push('-');
    }
    push_u64(out, scaled / scale);
    if dec > 0 {
        out.push('.');
        let mut frac = scaled % scale;
        let mut fbuf = [b'0'; 6];
        let mut idx = dec as usize;
        while idx > 0 {
            idx -= 1;
            fbuf[idx] = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        for &b in &fbuf[..dec as usize] {
            out.push(b as char);
        }
    }
}

fn push_opt_fixed(out: &mut String, value: Option<f64>, decimals: u32) {
    match value {
        Some(v) => push_fixed(out, v, decimals),
        None => out.push_str("null"),
    }
}

pub(crate) fn push_quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_vec3(out: &mut String, v: [f64; 3], decimals: u32) {
    out.push('[');
    push_fixed(out, v[0], decimals);
    out.push(',');
    push_fixed(out, v[1], decimals);
    out.push(',');
    push_fixed(out, v[2], decimals);
    out.push(']');
}

fn phase_str(phase: Phase) -> &'static str {
    match phase {
        Phase::Solid => "solid",
        Phase::Liquid => "liquid",
        Phase::Gas => "gas",
    }
}

fn finish_str(finish: Finish) -> &'static str {
    match finish {
        Finish::Raw => "raw",
        Finish::Polished => "polished",
        Finish::Worn => "worn",
        Finish::Varnished => "varnished",
    }
}

/// Maps a numeric finish code (`0` raw, `1` polished, `2` worn, `3` varnished)
/// to a [`Finish`].
pub(crate) fn decode_finish(code: u32) -> Option<Finish> {
    match code {
        0 => Some(Finish::Raw),
        1 => Some(Finish::Polished),
        2 => Some(Finish::Worn),
        3 => Some(Finish::Varnished),
        _ => None,
    }
}

/// Formats every catalog material's index, stable id, name, phase, and metal
/// flag as a JSON array.
pub(crate) fn list_json(materials: &[Material]) -> String {
    let mut out = String::with_capacity(materials.len() * 64 + 2);
    out.push('[');
    for (idx, m) in materials.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"index\":");
        push_u64(&mut out, idx as u64);
        out.push_str(",\"id\":");
        push_quote(&mut out, m.id);
        out.push_str(",\"name\":");
        push_quote(&mut out, m.name);
        out.push_str(",\"phase\":");
        push_quote(&mut out, phase_str(m.phase));
        out.push_str(",\"metal\":");
        out.push_str(if m.metal { "true" } else { "false" });
        out.push('}');
    }
    out.push(']');
    out
}

fn push_look_json(out: &mut String, look: Option<&Look>) {
    let Some(look) = look else {
        out.push_str("null");
        return;
    };
    out.push_str("{\"albedo\":");
    push_vec3(out, look.albedo.value, 4);
    out.push_str(",\"roughness\":");
    push_fixed(out, look.roughness.value, 4);
    out.push_str(",\"ior\":");
    let ior = look.ior.map_or(DEFAULT_DIELECTRIC_IOR, |c| c.value);
    push_fixed(out, ior, 4);
    out.push_str(",\"texture\":");
    match look.texture {
        Some(tex) => push_quote(out, tex),
        None => out.push_str("null"),
    }
    out.push('}');
}

fn push_mechanics_json(out: &mut String, mechanics: &Mechanics) {
    out.push_str("{\"density\":");
    push_fixed(out, mechanics.density.value, 2);
    out.push_str(",\"friction\":");
    push_opt_fixed(out, mechanics.friction.map(|c| c.value), 4);
    out.push_str(",\"frictionKinetic\":");
    push_opt_fixed(out, mechanics.friction_kinetic.map(|c| c.value), 4);
    out.push_str(",\"elastic\":");
    if let Some(el) = &mechanics.elastic {
        out.push_str("{\"youngsModulus\":");
        push_fixed(out, el.youngs_modulus.value, 0);
        out.push_str(",\"poissonRatio\":");
        push_fixed(out, el.poisson_ratio.value, 4);
        out.push_str(",\"lossFactor\":");
        push_fixed(out, el.loss_factor.value, 5);
        out.push('}');
    } else {
        out.push_str("null");
    }
    out.push('}');
}

fn push_heat_json(out: &mut String, heat: &Heat) {
    out.push_str("{\"conductivity\":");
    push_fixed(out, heat.conductivity.value, 3);
    out.push_str(",\"specificHeat\":");
    push_fixed(out, heat.specific_heat.value, 1);
    out.push_str(",\"emissivity\":");
    push_opt_fixed(out, heat.emissivity.map(|c| c.value), 3);
    out.push('}');
}

fn push_sound_json(out: &mut String, sound: &Sound) {
    out.push_str("{\"absorption\":");
    if let Some(abs) = &sound.absorption {
        out.push('[');
        for (i, &band) in abs.value.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_fixed(out, band, 3);
        }
        out.push(']');
    } else {
        out.push_str("null");
    }
    out.push_str(",\"barrierThickness\":");
    push_opt_fixed(out, sound.barrier_thickness.map(|c| c.value), 4);
    out.push('}');
}

/// Formats one catalog material's look, mechanics, heat, and sound properties
/// as a JSON object.
pub(crate) fn entry_json(m: &Material) -> String {
    let mut out = String::with_capacity(384);
    out.push_str("{\"id\":");
    push_quote(&mut out, m.id);
    out.push_str(",\"name\":");
    push_quote(&mut out, m.name);
    out.push_str(",\"phase\":");
    push_quote(&mut out, phase_str(m.phase));
    out.push_str(",\"metal\":");
    out.push_str(if m.metal { "true" } else { "false" });
    out.push_str(",\"look\":");
    push_look_json(&mut out, m.look.as_ref());
    out.push_str(",\"mechanics\":");
    push_mechanics_json(&mut out, &m.mechanics);
    out.push_str(",\"heat\":");
    push_heat_json(&mut out, &m.heat);
    out.push_str(",\"sound\":");
    push_sound_json(&mut out, &m.sound);
    out.push('}');
    out
}

/// Formats the static and kinetic friction between two catalog materials as a
/// JSON object, noting whether the pair is a measured handbook entry.
pub(crate) fn friction_json(a: &Material, b: &Material) -> String {
    let static_mu = friction_between(a, b);
    let kinetic_mu = kinetic_friction_between(a, b);
    let pair = measured_pair(a.id, b.id);

    let mut out = String::with_capacity(140);
    out.push_str("{\"a\":");
    push_quote(&mut out, a.id);
    out.push_str(",\"b\":");
    push_quote(&mut out, b.id);
    out.push_str(",\"static\":");
    push_opt_fixed(&mut out, static_mu, 4);
    out.push_str(",\"kinetic\":");
    push_opt_fixed(&mut out, kinetic_mu, 4);
    out.push_str(",\"measured\":");
    out.push_str(if pair.is_some() { "true" } else { "false" });
    out.push_str(",\"source\":");
    match pair {
        Some(p) => push_quote(&mut out, p.mu.source),
        None if static_mu.is_some() => push_quote(&mut out, "geometric-mean"),
        None => out.push_str("null"),
    }
    out.push('}');
    out
}

/// Evaluates `m.surface(finish, wetness)` and formats the resulting surface as
/// a JSON object.
pub(crate) fn surface_json(
    m: &Material,
    finish: Finish,
    wetness: f64,
) -> Result<String, MaterialError> {
    let surf = m.surface(finish, wetness)?;
    let mut out = String::with_capacity(192);
    out.push_str("{\"id\":");
    push_quote(&mut out, m.id);
    out.push_str(",\"finish\":");
    push_quote(&mut out, finish_str(finish));
    out.push_str(",\"wetness\":");
    push_fixed(&mut out, wetness, 3);
    out.push_str(",\"albedo\":");
    push_vec3(&mut out, surf.albedo, 4);
    out.push_str(",\"roughness\":");
    push_fixed(&mut out, surf.roughness, 4);
    out.push_str(",\"friction\":");
    push_opt_fixed(&mut out, surf.friction, 4);
    out.push_str(",\"clearcoat\":");
    push_fixed(&mut out, surf.clearcoat, 4);
    out.push_str(",\"clearcoatRoughness\":");
    push_fixed(&mut out, surf.clearcoat_roughness, 4);
    out.push('}');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `push_fixed` formats signed decimals, zero decimals, negative zeros, and
    /// non-finite floats without `core::fmt`.
    #[test]
    fn push_fixed_formats_finite_and_non_finite_values() {
        let fmt = |v: f64, dec: u32| {
            let mut s = String::new();
            push_fixed(&mut s, v, dec);
            s
        };
        assert_eq!(fmt(0.0, 2), "0.00");
        assert_eq!(fmt(-0.0001, 2), "0.00");
        assert_eq!(fmt(-12.345, 2), "-12.35");
        assert_eq!(fmt(700.0, 0), "700");
        assert_eq!(fmt(f64::NAN, 2), "null");
        assert_eq!(fmt(f64::INFINITY, 2), "null");
        assert_eq!(fmt(1.0e19, 2), "10000000000000000000");
    }

    /// `decode_finish` accepts only the four documented numeric finish codes
    /// and returns `None` for any out-of-range value.
    #[test]
    fn decode_finish_maps_known_codes_and_rejects_others() {
        assert_eq!(decode_finish(0), Some(Finish::Raw));
        assert_eq!(decode_finish(1), Some(Finish::Polished));
        assert_eq!(decode_finish(2), Some(Finish::Worn));
        assert_eq!(decode_finish(3), Some(Finish::Varnished));
        assert_eq!(decode_finish(4), None);
        assert_eq!(decode_finish(u32::MAX), None);
    }

    /// `list_json` emits an empty array for an empty slice and includes every
    /// catalog entry's index, id, name, phase, and metal flag.
    #[test]
    fn list_json_formats_empty_and_catalog_slices() {
        assert_eq!(list_json(&[]), "[]");
        let all = simbiguity_materials::all();
        let text = list_json(all);
        assert!(text.starts_with("[{\"index\":0,"));
        assert!(text.ends_with(']'));
        assert!(text.contains("\"id\":\"oak\""));
        assert!(text.contains("\"phase\":\"solid\""));
    }

    /// `entry_json` emits look, mechanics, heat, and sound sections for a solid
    /// material and `"look":null` for a gas with no surface appearance.
    #[test]
    fn entry_json_covers_solid_and_lookless_materials() {
        let oak = simbiguity_materials::find("oak").expect("oak in catalog");
        let oak_json = entry_json(oak);
        assert!(oak_json.contains("\"id\":\"oak\""));
        assert!(oak_json.contains("\"look\":{\"albedo\":["));
        assert!(oak_json.contains("\"mechanics\":{\"density\":"));
        assert!(oak_json.contains("\"heat\":{\"conductivity\":"));
        assert!(oak_json.contains("\"sound\":{\"absorption\":["));

        let air = simbiguity_materials::find("air").expect("air in catalog");
        let air_json = entry_json(air);
        assert!(air_json.contains("\"phase\":\"gas\""));
        assert!(air_json.contains("\"look\":null"));
    }

    /// `friction_json` marks handbook-measured pairs as measured, falls back to
    /// geometric-mean for unmeasured solids, and emits nulls for fluids.
    #[test]
    fn friction_json_reports_measured_geometric_and_missing_pairs() {
        let oak = simbiguity_materials::find("oak").expect("oak in catalog");
        let concrete = simbiguity_materials::find("concrete").expect("concrete in catalog");

        let measured = friction_json(oak, oak);
        assert!(measured.contains("\"a\":\"oak\",\"b\":\"oak\""));
        assert!(measured.contains("\"measured\":true"));
        assert!(measured.contains("\"source\":\"et-friction\""));
        assert!(!measured.contains("\"static\":null"));
        assert!(!measured.contains("\"kinetic\":null"));

        let geometric = friction_json(oak, concrete);
        assert!(geometric.contains("\"a\":\"oak\",\"b\":\"concrete\""));
        assert!(geometric.contains("\"measured\":false"));
        assert!(geometric.contains("\"source\":\"geometric-mean\""));
        assert!(!geometric.contains("\"static\":null"));
        assert!(!geometric.contains("\"kinetic\":null"));

        let air = simbiguity_materials::find("air").expect("air in catalog");
        let no_fric = friction_json(oak, air);
        assert!(no_fric.contains("\"static\":null,\"kinetic\":null"));
        assert!(no_fric.contains("\"measured\":false,\"source\":null"));
    }

    /// `surface_json` applies finish and wetness modifiers and propagates
    /// `MaterialError` for invalid wetness or lookless materials.
    #[test]
    fn surface_json_formats_modified_surface_and_rejects_bad_inputs() {
        let oak = simbiguity_materials::find("oak").expect("oak in catalog");
        let varnished = surface_json(oak, Finish::Varnished, 0.25).expect("valid surface");
        assert!(varnished.contains("\"finish\":\"varnished\""));
        assert!(varnished.contains("\"wetness\":0.250"));
        assert!(varnished.contains("\"clearcoat\":"));

        assert!(surface_json(oak, Finish::Raw, -0.1).is_err());
        assert!(surface_json(oak, Finish::Raw, 1.5).is_err());

        let air = simbiguity_materials::find("air").expect("air in catalog");
        assert!(surface_json(air, Finish::Raw, 0.0).is_err());
    }
}
