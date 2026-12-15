//! The architecture test: simbiguity's crate layers, written down as code.
//!
//! `ARCHITECTURE.md` explains the layers for a reader; this file is the
//! source of truth. Every crate under `crates/` gets a layer, and each layer
//! may only depend on the layers allowed below it. `cargo test -p repo-rules`
//! fails, naming the crate, the edge and the broken rule, the moment a
//! change pulls rendering into a simulation, wires two engines together,
//! adds an outside dependency, or adds a crate nobody placed in a layer.

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// The seven layers, lowest first. A crate may only use crates from the
    /// layers [`may_depend`] allows, which always sit below it (or, for
    /// foundation and presentation, beside it).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Layer {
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
    const LAYER_TABLE: &[(&str, Layer)] = &[
        ("simbiguity", Layer::Umbrella),
        ("simbiguity-math", Layer::Foundation),
        ("simbiguity-materials", Layer::Foundation),
        ("simbiguity-geometry", Layer::Foundation),
        ("simbiguity-colour", Layer::Foundation),
        ("simbiguity-signals", Layer::Foundation),
        ("simbiguity-core", Layer::Runtime),
        ("simbiguity-aeolian", Layer::Engine),
        ("simbiguity-audio", Layer::Engine),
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
    /// from [`LAYER_TABLE`] for everything else, `None` if nobody placed it.
    fn layer_of(name: &str) -> Option<Layer> {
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
    fn may_depend(from: Layer, to: Layer) -> bool {
        use Layer::*;
        match from {
            Foundation | Runtime => to == Foundation,
            Engine => matches!(to, Foundation | Runtime),
            Presentation => matches!(to, Foundation | Runtime | Presentation),
            View => matches!(to, Foundation | Runtime | Engine | Presentation),
            Bridge => matches!(to, Foundation | Runtime | Engine | Presentation | View),
            Umbrella => matches!(to, Foundation | Runtime | Engine | Presentation),
        }
    }

    /// The rule a forbidden edge breaks, in words a learner can act on.
    fn broken_rule(from: Layer, to: Layer) -> &'static str {
        use Layer::*;
        match (from, to) {
            (Engine, Engine) => {
                "engines never depend on each other; pass plain numbers through the code that uses both"
            }
            (Engine, Presentation) => {
                "simulation never depends on rendering or animation; presentation reads simulation output, never the reverse"
            }
            (Presentation, Engine) => {
                "presentation never depends on an engine; put the glue in a `-view` crate"
            }
            (_, Bridge) => "nothing depends on a `-wasm` bridge, not even another bridge",
            (_, Umbrella) => "nothing depends on the `simbiguity` umbrella crate",
            _ => "dependencies may only point down to an allowed layer",
        }
    }

    /// What the test knows about one crate under `crates/`.
    struct CrateFacts {
        name: String,
        /// Other simbiguity crates it depends on (normal, dev and build).
        workspace_deps: Vec<String>,
        /// Anything that isn't a path dependency on a simbiguity crate.
        external_deps: Vec<String>,
        /// `src/lib.rs` carries a `#![no_std]` (or `cfg_attr` no_std) line.
        no_std: bool,
        has_capabilities: bool,
        /// `src/lib.rs` carries `#![deny(missing_docs)]`.
        denies_missing_docs: bool,
        /// The crate's own `pub enum …Error`, if lib.rs exports one.
        error_enum: Option<String>,
        /// Non-test source has an `impl … Simulation for …`.
        implements_simulation: bool,
    }

    /// Engines that are not stepped through time, so they have no
    /// `Simulation` to implement, and why. Each is a deliberate exception;
    /// a new engine that steps must not be added here.
    const NOT_STEPPED: &[(&str, &str)] = &[
        (
            "simbiguity-bioelectric",
            "a calculator: fields from given sources",
        ),
        (
            "simbiguity-ciphers",
            "a calculator: shifts and keyword enciphering don't have a time dimension",
        ),
        (
            "simbiguity-audio",
            "a calculator: reverberation and what a listener hears follow directly from the room",
        ),
        (
            "simbiguity-sky",
            "a calculator: the sun's position is a formula of date, time and place",
        ),
        (
            "simbiguity-optics",
            "a calculator: where a lens or mirror forms an image is a formula of its shape and the distances",
        ),
        (
            "simbiguity-puzzle",
            "a harness: it checks goals against any engine's Simulation and steps nothing itself",
        ),
        (
            "simbiguity-turbid",
            "a calculator: diffusion theory, seeded Monte Carlo photon transport and Beer-Lambert spectroscopy have no time-stepped state",
        ),
    ];

    /// Engines with no fallible calls, so no error enum, and why.
    const NO_ERRORS: &[(&str, &str)] = &[(
        "simbiguity-puzzle",
        "nothing it does can fail: undo on an empty stack is `None`, a goal is met or not",
    )];

    /// The API habits outside programs rely on, as far as a test can check
    /// them (see "API habits" in ARCHITECTURE.md): every crate denies
    /// missing docs, and every engine has its own error enum and implements
    /// the shared `Simulation` contract.
    fn habit_violations(crates: &[CrateFacts]) -> Vec<String> {
        let mut out = Vec::new();
        for krate in crates {
            let name = &krate.name;
            if !krate.denies_missing_docs {
                out.push(format!(
                    "{name} is missing `#![deny(missing_docs)]` in src/lib.rs: every public \
                     item is documented, so outside programs never have to read the source"
                ));
            }
            if layer_of(name) != Some(Layer::Engine) {
                continue;
            }
            let exempt = |list: &[(&str, &str)]| list.iter().any(|(n, _)| n == name);
            if krate.error_enum.is_none() && !exempt(NO_ERRORS) {
                out.push(format!(
                    "{name} exports no error enum: every fallible call returns the crate's \
                     own `pub enum …Error`, re-exported from lib.rs"
                ));
            }
            if !krate.implements_simulation && !exempt(NOT_STEPPED) {
                out.push(format!(
                    "{name} does not implement `simbiguity_core::Simulation`: engines step \
                     through the shared contract so programs can run them on one clock"
                ));
            }
        }
        out
    }

    /// A file's text up to its top-level `#[cfg(test)] mod …` (test modules
    /// sit at the end of a file by convention). A `#[cfg(test)]` on a single
    /// method earlier in the file is NOT a cut point: the real code after
    /// it (such as an `impl Simulation`) still counts.
    fn without_test_module(text: &str) -> &str {
        let mut offset = 0;
        let mut lines = text.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            if line.trim_end() == "#[cfg(test)]" {
                let next = lines.peek().map_or("", |l| l.trim_start());
                if next.starts_with("mod ") || next.starts_with("pub mod ") {
                    return &text[..offset];
                }
            }
            offset += line.len();
        }
        text
    }

    /// Source text with test code removed: whole `*_tests.rs` files, and
    /// each file's trailing test module (see [`without_test_module`]).
    fn non_test_source(dir: &Path) -> String {
        let mut out = String::new();
        let mut stack = vec![dir.join("src")];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                let name = p.to_string_lossy().into_owned();
                if p.is_dir() {
                    stack.push(p);
                } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") {
                    let text = std::fs::read_to_string(&p).unwrap_or_default();
                    out.push_str(without_test_module(&text));
                    out.push('\n');
                }
            }
        }
        out
    }

    /// The name of a `pub enum …Error` in `source` that `lib_rs` exports.
    fn exported_error_enum(source: &str, lib_rs: &str) -> Option<String> {
        source.split("pub enum ").skip(1).find_map(|rest| {
            let name = crate::public_api::identifier(rest);
            (name.ends_with("Error") && lib_rs.contains(&name)).then_some(name)
        })
    }

    /// Whether `source` implements the `Simulation` trait for some type.
    fn implements_simulation(source: &str) -> bool {
        source.lines().map(str::trim).any(|l| {
            l.starts_with("impl")
                && (l.contains(" Simulation for ") || l.contains("::Simulation for "))
        })
    }

    /// Every rule the crate graph breaks, one readable line each. Empty
    /// means the architecture holds. `umbrella_features` lists the crates
    /// the `simbiguity` crate exposes through a `dep:` feature.
    fn violations(crates: &[CrateFacts], umbrella_features: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for krate in crates {
            let name = &krate.name;
            for ext in &krate.external_deps {
                out.push(format!(
                    "{name} depends on external crate `{ext}`: simbiguity crates have zero \
                     external dependencies; write it, document it and test it instead"
                ));
            }
            let Some(layer) = layer_of(name) else {
                out.push(format!(
                    "{name} has no layer: add it to LAYER_TABLE in repo-rules/src/architecture_tests.rs \
                     and to the diagram in ARCHITECTURE.md"
                ));
                continue;
            };
            // A crate's dev-dependency on itself only switches on features
            // for its own tests and examples; it adds no edge to the graph.
            for dep in krate.workspace_deps.iter().filter(|d| *d != name) {
                let Some(dep_layer) = layer_of(dep) else {
                    continue; // reported against `dep` itself
                };
                if !may_depend(layer, dep_layer) {
                    out.push(format!(
                        "{name} ({layer:?}) -> {dep} ({dep_layer:?}): {}",
                        broken_rule(layer, dep_layer)
                    ));
                }
            }
            if layer != Layer::Bridge && !krate.no_std {
                out.push(format!(
                    "{name} is missing `#![no_std]` in src/lib.rs: every crate except a \
                     `-wasm` bridge must run without the standard library"
                ));
            }
            if matches!(layer, Layer::Engine | Layer::Presentation) {
                if !krate.has_capabilities {
                    out.push(format!(
                        "{name} has no capabilities.toml: every engine and presentation crate \
                         lists what it can do for the engine status page"
                    ));
                }
                if !umbrella_features.iter().any(|f| f == name) {
                    out.push(format!(
                        "{name} is not reachable through the umbrella: add a `dep:{name}` \
                         feature to crates/simbiguity/Cargo.toml and re-export it in its lib.rs"
                    ));
                }
            }
        }
        out
    }

    fn crates_dir() -> PathBuf {
        crate::repo_root().join("crates")
    }

    /// The `name = "…"` from a manifest's `[package]` table.
    fn package_name(manifest: &str) -> Option<String> {
        let mut in_package = false;
        for line in manifest.lines().map(str::trim) {
            if line.starts_with('[') {
                in_package = line == "[package]";
                continue;
            }
            if in_package {
                if let Some((key, value)) = line.split_once('=') {
                    if key.trim() == "name" {
                        return Some(value.trim().trim_matches('"').to_string());
                    }
                }
            }
        }
        None
    }

    /// Crates the umbrella exposes: every `dep:<crate>` in its `[features]`.
    fn umbrella_features(manifest: &str) -> Vec<String> {
        let mut in_features = false;
        let mut out = Vec::new();
        for line in manifest.lines().map(str::trim) {
            if line.starts_with('[') {
                in_features = line == "[features]";
                continue;
            }
            if in_features {
                for part in line.split('"') {
                    if let Some(dep) = part.strip_prefix("dep:") {
                        out.push(dep.to_string());
                    }
                }
            }
        }
        out
    }

    /// A `#![no_std]` or `#![cfg_attr(…, no_std)]` attribute line.
    fn declares_no_std(lib_rs: &str) -> bool {
        lib_rs
            .lines()
            .map(str::trim)
            .any(|l| l.starts_with("#![") && l.contains("no_std"))
    }

    /// Reads every crate under `crates/` from disk.
    fn read_repo() -> (Vec<CrateFacts>, Vec<String>) {
        let mut crates = Vec::new();
        let mut umbrella = Vec::new();
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(crates_dir())
            .expect("crates/ is readable")
            .map(|e| e.expect("crates/ entry").path())
            .filter(|p| p.join("Cargo.toml").is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).expect("manifest");
            let name = package_name(&manifest).expect("every crate has a package name");
            if name == "simbiguity" {
                umbrella = umbrella_features(&manifest);
            }
            let (workspace_deps, external_deps) = crate::dependencies(&manifest);
            let lib_rs =
                std::fs::read_to_string(dir.join("src").join("lib.rs")).unwrap_or_default();
            let source = non_test_source(&dir);
            crates.push(CrateFacts {
                name,
                workspace_deps,
                external_deps,
                no_std: declares_no_std(&lib_rs),
                has_capabilities: crate::capabilities::has_manifest(&dir),
                denies_missing_docs: lib_rs.lines().any(|l| l.trim() == "#![deny(missing_docs)]"),
                error_enum: exported_error_enum(&source, &lib_rs),
                implements_simulation: implements_simulation(&source),
            });
        }
        (crates, umbrella)
    }

    /// A healthy engine crate for the fixture tests below to break one way.
    fn engine(name: &str, deps: &[&str]) -> CrateFacts {
        CrateFacts {
            name: name.to_string(),
            workspace_deps: deps.iter().map(|d| d.to_string()).collect(),
            external_deps: Vec::new(),
            no_std: true,
            has_capabilities: true,
            denies_missing_docs: true,
            error_enum: Some("FixtureError".to_string()),
            implements_simulation: true,
        }
    }

    fn umbrella_with(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// The real repository obeys every layering rule. This is the test
    /// that keeps simbiguity modular as new engines arrive: if it fails,
    /// its message names the crate, the dependency and the rule it broke.
    #[test]
    fn the_real_crate_graph_obeys_the_architecture() {
        let (crates, umbrella) = read_repo();
        assert!(
            crates.len() > 10,
            "expected to find the crates under crates/"
        );
        let found = violations(&crates, &umbrella);
        assert!(
            found.is_empty(),
            "architecture violations:\n  {}",
            found.join("\n  ")
        );
    }

    /// A healthy engine that uses only maths and the runtime passes: the
    /// fixtures below each break exactly one rule against this baseline.
    #[test]
    fn a_well_behaved_engine_passes() {
        let crates = [engine(
            "simbiguity-circuits",
            &["simbiguity-math", "simbiguity-core"],
        )];
        assert!(violations(&crates, &umbrella_with(&["simbiguity-circuits"])).is_empty());
    }

    /// A simulation that imports the renderer is rejected: physics and
    /// circuits must stay usable in a headless test or a server, so
    /// rendering reads simulation output and never the other way round.
    #[test]
    fn an_engine_depending_on_render_fails() {
        let crates = [engine("simbiguity-physics", &["simbiguity-render"])];
        let found = violations(&crates, &umbrella_with(&["simbiguity-physics"]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("simbiguity-physics (Engine) -> simbiguity-render"));
        assert!(found[0].contains("simulation never depends on rendering"));
    }

    /// Two engines wired together are rejected, so each engine can be
    /// imported alone; code that needs both passes numbers between them.
    #[test]
    fn an_engine_depending_on_another_engine_fails() {
        let crates = [engine("simbiguity-waves", &["simbiguity-physics"])];
        let found = violations(&crates, &umbrella_with(&["simbiguity-waves"]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("engines never depend on each other"));
    }

    /// The umbrella crate may list itself as a dev-dependency (that is how
    /// its example gets the engines it needs under plain `cargo test`), but
    /// any other crate depending on the umbrella is still rejected.
    #[test]
    fn only_a_self_dependency_on_the_umbrella_is_allowed() {
        let umbrella = engine("simbiguity", &["simbiguity", "simbiguity-math"]);
        assert!(violations(&[umbrella], &[]).is_empty());

        let crates = [engine("simbiguity-waves", &["simbiguity"])];
        let found = violations(&crates, &umbrella_with(&["simbiguity-waves"]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("nothing depends on the `simbiguity` umbrella crate"));
    }

    /// A browser bridge depending on another bridge is rejected: each
    /// bridge is a separate `.wasm` file, and linking one into another
    /// would duplicate its exports.
    #[test]
    fn a_bridge_depending_on_another_bridge_fails() {
        let bridge = CrateFacts {
            no_std: false,
            has_capabilities: false,
            ..engine("simbiguity-physics-wasm", &["simbiguity-render-wasm"])
        };
        let found = violations(&[bridge], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("nothing depends on a `-wasm` bridge"));
    }

    /// Any outside crate is rejected, because simbiguity is meant to be
    /// read end to end by a learner with nothing hidden in a dependency.
    #[test]
    fn an_external_dependency_fails() {
        let mut krate = engine("simbiguity-math", &[]);
        krate.external_deps.push("libm".to_string());
        let found = violations(&[krate], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("external crate `libm`"));
    }

    /// A crate nobody placed in a layer fails with directions to the table,
    /// so every new crate gets a deliberate place in the architecture.
    #[test]
    fn a_crate_missing_from_the_layer_table_fails() {
        let found = violations(&[engine("simbiguity-brand-new", &[])], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("has no layer: add it to LAYER_TABLE"));
    }

    /// An engine the umbrella crate can't reach fails, so `simbiguity` with
    /// the right feature really does give access to every engine.
    #[test]
    fn an_engine_missing_from_the_umbrella_fails() {
        let found = violations(&[engine("simbiguity-sky", &["simbiguity-math"])], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("not reachable through the umbrella"));
    }

    /// An engine without `#![no_std]` or without a capabilities.toml fails:
    /// the first keeps it running in WASM and on small devices, the second
    /// keeps the public engine status page complete.
    #[test]
    fn missing_no_std_or_capabilities_fails() {
        let mut krate = engine("simbiguity-waves", &[]);
        krate.no_std = false;
        krate.has_capabilities = false;
        let found = violations(&[krate], &umbrella_with(&["simbiguity-waves"]));
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("missing `#![no_std]`"));
        assert!(found[1].contains("no capabilities.toml"));
    }

    /// Views may combine an engine with the renderer: that glue is exactly
    /// what the view layer is for, so this edge is allowed.
    #[test]
    fn a_view_may_combine_an_engine_with_render() {
        let view = engine(
            "simbiguity-circuits-view",
            &[
                "simbiguity-circuits",
                "simbiguity-render",
                "simbiguity-anim",
            ],
        );
        assert!(violations(&[view], &[]).is_empty());
    }

    /// The manifest helpers read the facts the rules need: the package
    /// name, the umbrella's `dep:` features and a real `#![no_std]` line
    /// (a doc comment that merely mentions no_std doesn't count).
    #[test]
    fn manifest_helpers_read_names_features_and_no_std() {
        let manifest = "[package]\nname = \"simbiguity\"\n\n[features]\nmath = [\"dep:simbiguity-math\"]\ncore = [\"dep:simbiguity-core\", \"math\"]\n";
        assert_eq!(package_name(manifest).as_deref(), Some("simbiguity"));
        assert_eq!(
            umbrella_features(manifest),
            ["simbiguity-math", "simbiguity-core"]
        );
        assert!(declares_no_std("//! docs\n#![no_std]\n"));
        assert!(declares_no_std(
            "#![cfg_attr(not(feature = \"std\"), no_std)]"
        ));
        assert!(!declares_no_std("//! `#![no_std]` with alloc\n"));
    }

    /// ARCHITECTURE.md names every crate under `crates/`, so the diagram a
    /// learner reads never falls behind the real crate graph.
    #[test]
    fn architecture_md_names_every_crate() {
        let doc = std::fs::read_to_string(crate::repo_root().join("ARCHITECTURE.md"))
            .expect("ARCHITECTURE.md exists at the repo root");
        let (crates, _) = read_repo();
        let missing: Vec<&str> = crates
            .iter()
            .map(|c| c.name.as_str())
            .filter(|n| !doc.contains(&format!("`{n}`")))
            .collect();
        assert!(
            missing.is_empty(),
            "ARCHITECTURE.md does not mention: {missing:?}"
        );
    }

    /// Every crate under `crates/` denies missing docs, so a public item
    /// can't land without a doc comment: an outside program learns the API
    /// from `cargo doc`, never by reading the source.
    #[test]
    fn every_crate_denies_missing_docs() {
        let (crates, _) = read_repo();
        let missing: Vec<&str> = crates
            .iter()
            .filter(|c| !c.denies_missing_docs)
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(
            missing.len(),
            0,
            "crate(s) missing #![deny(missing_docs)]: {missing:?}"
        );
    }

    /// Every engine exports its own error enum and implements the shared
    /// `Simulation` contract (bar the listed, explained exceptions), so an
    /// outside program handles errors and steps engines the same way for
    /// all of them.
    #[test]
    fn every_engine_has_an_error_enum_and_implements_simulation() {
        let (crates, _) = read_repo();
        let found = habit_violations(&crates);
        assert!(
            found.is_empty(),
            "API habits broken:\n  {}",
            found.join("\n  ")
        );
    }

    /// An engine with no error enum and no `Simulation` impl is caught,
    /// with a message naming the habit; an exempt calculator (sky) is not
    /// asked for a `Simulation`.
    #[test]
    fn an_engine_missing_its_habits_fails() {
        let mut krate = engine("simbiguity-waves", &[]);
        krate.error_enum = None;
        krate.implements_simulation = false;
        krate.denies_missing_docs = false;
        let found = habit_violations(&[krate]);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].contains("#![deny(missing_docs)]"));
        assert!(found[1].contains("exports no error enum"));
        assert!(found[2].contains("does not implement `simbiguity_core::Simulation`"));

        let mut sky = engine("simbiguity-sky", &[]);
        sky.implements_simulation = false;
        assert!(habit_violations(&[sky]).is_empty());
    }

    /// The source readers find a re-exported error enum and a `Simulation`
    /// impl, and ignore an enum lib.rs never exports.
    #[test]
    fn habit_readers_find_error_enums_and_simulation_impls() {
        let src = "pub enum WaveError { Bad }\npub enum Mode { A }\nimpl Simulation for Tank {\n";
        assert_eq!(
            exported_error_enum(src, "pub use error::WaveError;").as_deref(),
            Some("WaveError")
        );
        assert_eq!(exported_error_enum(src, "pub mod tank;"), None);
        assert!(implements_simulation(src));
        assert!(implements_simulation(
            "impl simbiguity_core::Simulation for World {"
        ));
        assert!(!implements_simulation("// Simulation for later\n"));
    }

    /// Only the trailing test module is cut. A test-only method earlier in
    /// the file (as in circuits' `sim.rs`) must not hide the real
    /// `impl Simulation` after it, and test code itself is still dropped.
    #[test]
    fn without_test_module_cuts_only_the_test_module() {
        let src = "impl Sim {\n    #[cfg(test)]\n    fn probe(&self) {}\n}\n\
                   impl Simulation for Sim {\n}\n#[cfg(test)]\nmod tests {\n    impl Simulation for Fake {}\n}\n";
        let code = without_test_module(src);
        assert!(code.contains("impl Simulation for Sim"));
        assert!(!code.contains("Fake"));
        assert!(!code.contains("mod tests"));
        assert_eq!(without_test_module("fn a() {}\n"), "fn a() {}\n");
    }
}
