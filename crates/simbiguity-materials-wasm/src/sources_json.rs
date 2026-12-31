//! Allocation-light JSON formatting for [`simbiguity_materials`] bibliography
//! entries and per-material citation keys.

use std::string::String;

use simbiguity_materials::{Material, Source};

use crate::json::push_quote;

fn push_opt_quote(out: &mut String, text: Option<&str>) {
    match text {
        Some(t) => push_quote(out, t),
        None => out.push_str("null"),
    }
}

/// Formats the catalog's [`Source`] bibliography as a JSON array of
/// `{ key, title, locator }` objects.
pub(crate) fn sources_json(sources: &[Source]) -> String {
    let mut out = String::with_capacity(sources.len() * 128 + 2);
    out.push('[');
    for (idx, s) in sources.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"key\":");
        push_quote(&mut out, s.key);
        out.push_str(",\"title\":");
        push_quote(&mut out, s.title);
        out.push_str(",\"locator\":");
        push_quote(&mut out, s.locator);
        out.push('}');
    }
    out.push(']');
    out
}

/// Formats one catalog material's per-property citation source keys as a JSON
/// object, emitting `null` for properties absent on that material.
pub(crate) fn entry_sources_json(m: &Material) -> String {
    let mut out = String::with_capacity(320);
    out.push_str("{\"id\":");
    push_quote(&mut out, m.id);
    out.push_str(",\"albedo\":");
    push_opt_quote(&mut out, m.look.as_ref().map(|l| l.albedo.source));
    out.push_str(",\"roughness\":");
    push_opt_quote(&mut out, m.look.as_ref().map(|l| l.roughness.source));
    out.push_str(",\"ior\":");
    push_opt_quote(
        &mut out,
        m.look.as_ref().and_then(|l| l.ior.map(|c| c.source)),
    );
    out.push_str(",\"density\":");
    push_quote(&mut out, m.mechanics.density.source);
    out.push_str(",\"friction\":");
    push_opt_quote(&mut out, m.mechanics.friction.map(|c| c.source));
    out.push_str(",\"frictionKinetic\":");
    push_opt_quote(&mut out, m.mechanics.friction_kinetic.map(|c| c.source));
    out.push_str(",\"youngsModulus\":");
    push_opt_quote(
        &mut out,
        m.mechanics
            .elastic
            .as_ref()
            .map(|e| e.youngs_modulus.source),
    );
    out.push_str(",\"poissonRatio\":");
    push_opt_quote(
        &mut out,
        m.mechanics.elastic.as_ref().map(|e| e.poisson_ratio.source),
    );
    out.push_str(",\"lossFactor\":");
    push_opt_quote(
        &mut out,
        m.mechanics.elastic.as_ref().map(|e| e.loss_factor.source),
    );
    out.push_str(",\"conductivity\":");
    push_quote(&mut out, m.heat.conductivity.source);
    out.push_str(",\"specificHeat\":");
    push_quote(&mut out, m.heat.specific_heat.source);
    out.push_str(",\"emissivity\":");
    push_opt_quote(&mut out, m.heat.emissivity.map(|c| c.source));
    out.push_str(",\"absorption\":");
    push_opt_quote(&mut out, m.sound.absorption.as_ref().map(|a| a.source));
    out.push_str(",\"barrierThickness\":");
    push_opt_quote(&mut out, m.sound.barrier_thickness.map(|c| c.source));
    out.push('}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sources_json` emits an empty array for an empty slice and serializes
    /// every catalog bibliography entry with escaped key, title, and locator.
    #[test]
    fn sources_json_formats_empty_and_catalog_bibliography() {
        assert_eq!(sources_json(&[]), "[]");

        let sample = [Source {
            key: "test-src",
            title: "Handbook \"A\"\nLine 2",
            locator: "p. 1\\2",
        }];
        assert_eq!(
            sources_json(&sample),
            "[{\"key\":\"test-src\",\"title\":\"Handbook \\\"A\\\"\\nLine 2\",\"locator\":\"p. 1\\\\2\"}]"
        );

        let all = sources_json(simbiguity_materials::SOURCES);
        assert!(all.starts_with("[{\"key\":"));
        assert!(all.ends_with(']'));
        assert!(all.contains("\"key\":\"estimate\""));
    }

    /// `entry_sources_json` emits string source keys for present properties
    /// and `null` for properties absent on lookless or fluid materials.
    #[test]
    fn entry_sources_json_covers_solid_and_lookless_materials() {
        let oak = simbiguity_materials::find("oak").expect("oak in catalog");
        let oak_text = entry_sources_json(oak);
        assert!(oak_text.contains("\"id\":\"oak\""));
        assert!(oak_text.contains("\"density\":\""));
        assert!(oak_text.contains("\"conductivity\":\""));
        assert!(oak_text.contains("\"specificHeat\":\""));
        assert!(!oak_text.contains("\"albedo\":null"));
        assert!(!oak_text.contains("\"absorption\":null"));

        let air = simbiguity_materials::find("air").expect("air in catalog");
        let air_text = entry_sources_json(air);
        assert!(air_text.contains("\"id\":\"air\""));
        assert!(air_text.contains("\"albedo\":null"));
        assert!(air_text.contains("\"roughness\":null"));
        assert!(air_text.contains("\"friction\":null"));
        assert!(air_text.contains("\"absorption\":null"));
        assert!(air_text.contains("\"density\":\""));
    }
}
