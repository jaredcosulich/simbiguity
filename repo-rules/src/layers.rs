//! Workspace crate layers: the single source of truth shared by the
//! architecture rules (`architecture_tests`) and the crates.io publish rules
//! (`publish`).

/// The seven layers, lowest first. A crate may only use crates from the
/// layers [`may_depend`] allows, which always sit below it (or, for
/// foundation and presentation, beside it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Maths and plain data tables every other layer can share.
    Foundation,
    /// The simulation contract, fixed clock and seeded RNG.
    Runtime,
    /// Simulations and game rules. Never see a pixel or another engine.
    Engine,
    /// Rendering, animation, plotting and textures. Never see an engine.
    Presentation,
    /// Crates that turn one engine family's state into pictures.
    View,
    /// `*-wasm` browser bridges. Nothing depends on them.
    Bridge,
    /// The `simbiguity` crate that re-exports engines behind features.
    Umbrella,
}

/// Layers for crates whose name doesn't already say (`-wasm` is always
/// a bridge and `-view` always a view). A new crate must be added here,
/// on purpose, before `cargo test` passes again.
pub const LAYER_TABLE: &[(&str, Layer)] = &[
    ("simbiguity", Layer::Umbrella),
    ("simbiguity-colour", Layer::Foundation),
    ("simbiguity-geometry", Layer::Foundation),
    ("simbiguity-materials", Layer::Foundation),
    ("simbiguity-math", Layer::Foundation),
    ("simbiguity-signals", Layer::Foundation),
    ("simbiguity-core", Layer::Runtime),
    ("simbiguity-aeolian", Layer::Engine),
    ("simbiguity-audio", Layer::Engine),
    ("simbiguity-aurora", Layer::Engine),
    ("simbiguity-avalanche", Layer::Engine),
    ("simbiguity-bioelectric", Layer::Engine),
    ("simbiguity-chemistry", Layer::Engine),
    ("simbiguity-ciphers", Layer::Engine),
    ("simbiguity-circuits", Layer::Engine),
    ("simbiguity-epidemics", Layer::Engine),
    ("simbiguity-evolution", Layer::Engine),
    ("simbiguity-films", Layer::Engine),
    ("simbiguity-flocks", Layer::Engine),
    ("simbiguity-fluids", Layer::Engine),
    ("simbiguity-glaciers", Layer::Engine),
    ("simbiguity-groundwater", Layer::Engine),
    ("simbiguity-hemodynamics", Layer::Engine),
    ("simbiguity-hurricanes", Layer::Engine),
    ("simbiguity-ice", Layer::Engine),
    ("simbiguity-lava", Layer::Engine),
    ("simbiguity-learn", Layer::Engine),
    ("simbiguity-life", Layer::Engine),
    ("simbiguity-lightning", Layer::Engine),
    ("simbiguity-locomotion", Layer::Engine),
    ("simbiguity-moisture", Layer::Engine),
    ("simbiguity-morphogenesis", Layer::Engine),
    ("simbiguity-neurons", Layer::Engine),
    ("simbiguity-optics", Layer::Engine),
    ("simbiguity-orbits", Layer::Engine),
    ("simbiguity-perception", Layer::Engine),
    ("simbiguity-physics", Layer::Engine),
    ("simbiguity-plants", Layer::Engine),
    ("simbiguity-puzzle", Layer::Engine),
    ("simbiguity-quakes", Layer::Engine),
    ("simbiguity-rhythms", Layer::Engine),
    ("simbiguity-rivers", Layer::Engine),
    ("simbiguity-sky", Layer::Engine),
    ("simbiguity-snow", Layer::Engine),
    ("simbiguity-stigmergy", Layer::Engine),
    ("simbiguity-surf", Layer::Engine),
    ("simbiguity-terrain", Layer::Engine),
    ("simbiguity-thermal", Layer::Engine),
    ("simbiguity-turbid", Layer::Engine),
    ("simbiguity-waves", Layer::Engine),
    ("simbiguity-weather", Layer::Engine),
    ("simbiguity-wildfire", Layer::Engine),
    ("simbiguity-wind", Layer::Engine),
    ("simbiguity-anim", Layer::Presentation),
    ("simbiguity-plot", Layer::Presentation),
    ("simbiguity-props", Layer::Presentation),
    ("simbiguity-reference", Layer::Presentation),
    ("simbiguity-render", Layer::Presentation),
    ("simbiguity-texture", Layer::Presentation),
    ("simbiguity-circuits-puzzle", Layer::View),
];

/// Parses `("simbiguity-...", Layer::...),` entries from `LAYER_TABLE` in
/// Rust source text, returning `(crate_name, layer_variant)` pairs in source order.
pub fn parse_layer_table_source(src: &str) -> Result<Vec<(String, String)>, String> {
    let start = src
        .find("pub const LAYER_TABLE")
        .ok_or_else(|| "missing `pub const LAYER_TABLE` declaration".to_string())?;
    let body = &src[start..];
    let open = body
        .find("&[")
        .ok_or_else(|| "missing `&[` opening `LAYER_TABLE`".to_string())?;
    let rest = &body[open + 2..];
    let close = rest
        .find("];")
        .ok_or_else(|| "missing `];` closing `LAYER_TABLE`".to_string())?;
    let inner = &rest[..close];

    let mut rows = Vec::new();
    for raw in inner.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let Some(after_open) = trimmed.strip_prefix("(\"") else {
            continue;
        };
        let Some((name, after_name)) = after_open.split_once("\",") else {
            continue;
        };
        let Some(after_layer) = after_name.trim().strip_prefix("Layer::") else {
            continue;
        };
        let layer: String = after_layer
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !layer.is_empty() {
            rows.push((name.to_string(), layer));
        }
    }
    if rows.is_empty() {
        return Err("no entries parsed from `LAYER_TABLE`".to_string());
    }
    Ok(rows)
}

/// Returns a diagnostic message for every `LAYER_TABLE` entry whose crate name
/// is not strictly sorted alphabetically within its layer.
pub fn unsorted_layer_rows(entries: &[(String, String)]) -> Vec<String> {
    let mut violations = Vec::new();
    let mut last_by_layer: std::collections::BTreeMap<&str, &str> =
        std::collections::BTreeMap::new();
    for (name, layer) in entries {
        if let Some(prev) = last_by_layer.get(layer.as_str()) {
            if name.as_str() <= *prev {
                violations.push(format!(
                    "Layer::{layer}: `{name}` must come after `{prev}` in sorted order"
                ));
            }
        }
        last_by_layer.insert(layer.as_str(), name.as_str());
    }
    violations
}

/// Checks that `[features]` (excluding `default` and `std`), the `std = [...]`
/// passthrough array, and `[dependencies]` in `crates/simbiguity/Cargo.toml`
/// are each strictly sorted alphabetically.
pub fn unsorted_umbrella_manifest_entries(src: &str) -> Vec<String> {
    let mut violations = Vec::new();
    let mut section = "";
    let mut in_std = false;
    let mut prev_feature: Option<String> = None;
    let mut prev_std: Option<String> = None;
    let mut prev_dep: Option<String> = None;

    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && !in_std {
            section = line;
            continue;
        }
        if section == "[features]" {
            if in_std {
                for item in line.split('"').skip(1).step_by(2) {
                    if let Some(prev) = &prev_std {
                        if item <= prev.as_str() {
                            violations
                                .push(format!("[features].std: `{item}` must come after `{prev}`"));
                        }
                    }
                    prev_std = Some(item.to_string());
                }
                if line.contains(']') {
                    in_std = false;
                }
                continue;
            }
            if let Some((key, rhs)) = line.split_once('=') {
                let key = key.trim();
                if key == "default" {
                    continue;
                }
                if key == "std" {
                    in_std = !rhs.contains(']');
                    for item in rhs.split('"').skip(1).step_by(2) {
                        if let Some(prev) = &prev_std {
                            if item <= prev.as_str() {
                                violations.push(format!(
                                    "[features].std: `{item}` must come after `{prev}`"
                                ));
                            }
                        }
                        prev_std = Some(item.to_string());
                    }
                    continue;
                }
                if let Some(prev) = &prev_feature {
                    if key <= prev.as_str() {
                        violations.push(format!("[features]: `{key}` must come after `{prev}`"));
                    }
                }
                prev_feature = Some(key.to_string());
            }
        } else if section == "[dependencies]" {
            if let Some((key, _)) = line.split_once('=') {
                let key = key.trim();
                if let Some(prev) = &prev_dep {
                    if key <= prev.as_str() {
                        violations
                            .push(format!("[dependencies]: `{key}` must come after `{prev}`"));
                    }
                }
                prev_dep = Some(key.to_string());
            }
        }
    }
    violations
}

/// The layer a crate belongs to: from its name for bridges and views,
/// from [`LAYER_TABLE`] for everything else, `None` if nobody placed it
/// (for example workspace tools `repo-rules` and `xtask`).
pub fn layer_of(name: &str) -> Option<Layer> {
    if name.ends_with("-wasm") {
        return Some(Layer::Bridge);
    }
    if name.ends_with("-view") {
        return Some(Layer::View);
    }
    LAYER_TABLE
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, layer)| *layer)
}

/// Whether a crate in layer `from` may depend on one in layer `to`.
pub fn may_depend(from: Layer, to: Layer) -> bool {
    use Layer::*;
    match from {
        Foundation | Runtime => to == Foundation,
        Engine => matches!(to, Foundation | Runtime),
        Presentation => matches!(to, Foundation | Runtime | Presentation),
        View => matches!(to, Foundation | Runtime | Engine | Presentation),
        Bridge => matches!(to, Foundation | Runtime | Engine | Presentation | View),
        Umbrella => matches!(to, Foundation | Runtime | Engine | Presentation | View),
    }
}
