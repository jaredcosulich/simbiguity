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
    ("simbiguity-math", Layer::Foundation),
    ("simbiguity-materials", Layer::Foundation),
    ("simbiguity-geometry", Layer::Foundation),
    ("simbiguity-colour", Layer::Foundation),
    ("simbiguity-signals", Layer::Foundation),
    ("simbiguity-core", Layer::Runtime),
    ("simbiguity-aeolian", Layer::Engine),
    ("simbiguity-audio", Layer::Engine),
    ("simbiguity-aurora", Layer::Engine),
    ("simbiguity-avalanche", Layer::Engine),
    ("simbiguity-bioelectric", Layer::Engine),
    ("simbiguity-circuits", Layer::Engine),
    ("simbiguity-epidemics", Layer::Engine),
    ("simbiguity-physics", Layer::Engine),
    ("simbiguity-puzzle", Layer::Engine),
    ("simbiguity-sky", Layer::Engine),
    ("simbiguity-optics", Layer::Engine),
    ("simbiguity-waves", Layer::Engine),
    ("simbiguity-weather", Layer::Engine),
    ("simbiguity-thermal", Layer::Engine),
    ("simbiguity-fluids", Layer::Engine),
    ("simbiguity-chemistry", Layer::Engine),
    ("simbiguity-ciphers", Layer::Engine),
    ("simbiguity-hemodynamics", Layer::Engine),
    ("simbiguity-moisture", Layer::Engine),
    ("simbiguity-flocks", Layer::Engine),
    ("simbiguity-terrain", Layer::Engine),
    ("simbiguity-plants", Layer::Engine),
    ("simbiguity-quakes", Layer::Engine),
    ("simbiguity-snow", Layer::Engine),
    ("simbiguity-life", Layer::Engine),
    ("simbiguity-neurons", Layer::Engine),
    ("simbiguity-perception", Layer::Engine),
    ("simbiguity-rhythms", Layer::Engine),
    ("simbiguity-learn", Layer::Engine),
    ("simbiguity-turbid", Layer::Engine),
    ("simbiguity-wind", Layer::Engine),
    ("simbiguity-wildfire", Layer::Engine),
    ("simbiguity-rivers", Layer::Engine),
    ("simbiguity-lava", Layer::Engine),
    ("simbiguity-glaciers", Layer::Engine),
    ("simbiguity-surf", Layer::Engine),
    ("simbiguity-locomotion", Layer::Engine),
    ("simbiguity-lightning", Layer::Engine),
    ("simbiguity-morphogenesis", Layer::Engine),
    ("simbiguity-stigmergy", Layer::Engine),
    ("simbiguity-anim", Layer::Presentation),
    ("simbiguity-plot", Layer::Presentation),
    ("simbiguity-props", Layer::Presentation),
    ("simbiguity-reference", Layer::Presentation),
    ("simbiguity-render", Layer::Presentation),
    ("simbiguity-texture", Layer::Presentation),
    ("simbiguity-circuits-puzzle", Layer::View),
];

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
