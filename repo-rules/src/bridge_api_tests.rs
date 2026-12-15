//! Keeps the browser API's three descriptions of itself in step.
//!
//! Every engine reaches the browser through a `crates/simbiguity-<engine>-wasm`
//! bridge: a flat list of `extern "C"` functions. The same list is generated
//! into `site/js/engines/<engine>.exports.js` (`cargo run -p xtask -- exports`)
//! and imported by `site/js/engines/<engine>.js`, and documented in the
//! reference tables in `site/docs/browser-api.md`. These tests read all three
//! from source and fail on any difference, so a renamed or new export cannot
//! ship stale or half-documented.

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use crate::bridge_exports::{
        check_all, discover_bridges, parse_exports_js, rust_exports, BridgeInfo,
    };
    use crate::repo_root;

    fn bridges() -> Vec<BridgeInfo> {
        discover_bridges(&repo_root()).expect("bridge crates are readable")
    }

    fn exports_of(bridge: &BridgeInfo) -> BTreeSet<String> {
        rust_exports(&bridge.crate_dir).expect("bridge src/ is readable")
    }

    /// The quoted names inside `site/js/engines/<engine>.exports.js`.
    fn js_exports(path: &Path) -> BTreeSet<String> {
        let text = fs::read_to_string(path).unwrap_or_else(|_| {
            panic!(
                "missing generated export list {} — run `cargo run -p xtask -- exports`",
                path.display()
            )
        });
        parse_exports_js(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// Every `` `name` `` in the docs that looks like an export of `engine`.
    fn doc_exports(docs: &str, engine: &str, others: &[String]) -> BTreeSet<String> {
        let prefix = format!("{engine}_");
        docs.split('`')
            .skip(1)
            .step_by(2)
            .filter(|s| s.starts_with(&prefix))
            .filter(|s| {
                s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            })
            // `circuits_view_new` belongs to circuits_view, not circuits.
            .filter(|s| {
                !others
                    .iter()
                    .any(|o| o.len() > engine.len() && s.starts_with(&format!("{o}_")))
            })
            .map(str::to_string)
            .collect()
    }

    fn docs() -> String {
        fs::read_to_string(repo_root().join("site/docs/browser-api.md"))
            .expect("site/docs/browser-api.md exists")
    }

    /// Every export is named `<engine>_<rest>`: the engine's name first, so
    /// two bridges loaded on one page can never be confused, then lowercase
    /// words joined by underscores. A bridge also may not use a longer
    /// engine's prefix (`circuits_view_…` inside the circuits bridge), which
    /// would make the name ambiguous.
    #[test]
    fn every_export_follows_the_naming_pattern() {
        let all = bridges();
        let engines: Vec<String> = all.iter().map(|b| b.engine.clone()).collect();
        let mut exceptions = Vec::new();
        for bridge in &all {
            let prefix = format!("{}_", bridge.engine);
            for name in exports_of(bridge) {
                let rest = name.strip_prefix(&prefix).unwrap_or_default();
                let well_formed = !rest.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                    && !name.contains("__")
                    && !name.ends_with('_');
                let borrowed = engines.iter().any(|other| {
                    other.len() > bridge.engine.len() && name.starts_with(&format!("{other}_"))
                });
                if !well_formed || borrowed {
                    exceptions.push(format!("{}: {name}", bridge.engine));
                }
            }
        }
        assert_eq!(
            exceptions.len(),
            0,
            "exports not named <engine>_<rest>: {exceptions:?}"
        );
    }

    /// Each bridge exports `<engine>_abi_version`, the number its JavaScript
    /// module compares against before calling anything else. Without it a
    /// game could pair a new `.wasm` with an old module and fail in a
    /// confusing way deep inside a frame, instead of with one clear message
    /// at load time.
    #[test]
    fn every_bridge_reports_its_abi_version() {
        let missing: Vec<String> = bridges()
            .iter()
            .filter(|b| !exports_of(b).contains(&format!("{}_abi_version", b.engine)))
            .map(|b| b.engine.clone())
            .collect();
        assert_eq!(
            missing.len(),
            0,
            "bridges without <engine>_abi_version: {missing:?}"
        );
    }

    /// Every generated `site/js/engines/<engine>.exports.js` matches its Rust
    /// bridge crate byte-for-byte, and every `site/js/engines/<engine>.js`
    /// imports `EXPORTS` from that generated file rather than maintaining a
    /// hand-sorted copy.
    #[test]
    fn generated_bridge_exports_are_up_to_date() {
        let root = repo_root();
        check_all(&root).expect("generated bridge export lists must match Rust sources");

        let mut hand_kept = Vec::new();
        for bridge in bridges() {
            let module = bridge.module_js_path(&root);
            let text = fs::read_to_string(&module)
                .unwrap_or_else(|_| panic!("missing engine module {}", module.display()));
            let expected_import = format!("./{}.exports.js", bridge.module_stem);
            if !text.contains(&expected_import) {
                hand_kept.push(format!(
                    "site/js/engines/{}.js must import EXPORTS from {expected_import}",
                    bridge.module_stem
                ));
            }
            if text.contains("export const EXPORTS = Object.freeze([") {
                hand_kept.push(format!(
                    "site/js/engines/{}.js must not inline EXPORTS; import from {expected_import}",
                    bridge.module_stem
                ));
            }
        }
        assert_eq!(
            hand_kept.len(),
            0,
            "engine modules not using generated exports: {hand_kept:?}"
        );
    }

    /// The Rust exports, the generated `<engine>.exports.js` `EXPORTS` list
    /// and the names in the browser API document are the same set for every
    /// bridge. A name only in Rust is undocumented; one only in JavaScript or
    /// the docs promises something the `.wasm` does not have.
    #[test]
    fn bridge_exports_match_js_and_docs() {
        let root = repo_root();
        let all = bridges();
        let engines: Vec<String> = all.iter().map(|b| b.engine.clone()).collect();
        let docs = docs();
        let mut differences = Vec::new();
        for bridge in &all {
            let rust = exports_of(bridge);
            let exports_file = bridge.exports_js_path(&root);
            let js = js_exports(&exports_file);
            let documented = doc_exports(&docs, &bridge.engine, &engines);
            for name in rust.difference(&js) {
                differences.push(format!(
                    "{name}: in Rust, missing from {}.exports.js (run `cargo run -p xtask -- exports`)",
                    bridge.module_stem
                ));
            }
            for name in js.difference(&rust) {
                differences.push(format!(
                    "{name}: in {}.exports.js, not exported by Rust (run `cargo run -p xtask -- exports`)",
                    bridge.module_stem
                ));
            }
            for name in rust.difference(&documented) {
                differences.push(format!("{name}: in Rust, missing from browser-api.md"));
            }
            for name in documented.difference(&rust) {
                differences.push(format!("{name}: in browser-api.md, not exported by Rust"));
            }
        }
        assert_eq!(
            differences.len(),
            0,
            "exports differ between Rust, JS and docs: {differences:?}"
        );
    }

    /// Renaming exports must not change what the engine computes. The
    /// circuits bridge's golden file records a hash of the "hello" circuit's
    /// results (a 12 V battery, a closed switch and a 12 V / 6 W bulb), and
    /// `golden_determinism_check` proves the engine still produces it. This
    /// test pins that file to the value it had before the browser API was
    /// renamed, so the hash can't quietly be regenerated to match new output.
    #[test]
    fn circuits_golden_hashes_unchanged() {
        let golden = fs::read_to_string(
            repo_root().join("crates/simbiguity-circuits-wasm/golden-hashes.json"),
        )
        .expect("golden-hashes.json exists");
        let pinned = [
            ("hello", "16452471488581957077"),
            ("wheatstone", "14874655606321895497"),
            ("rc", "14333502112743561104"),
            ("view3d", "14695981039346656037"),
        ];
        let differing: Vec<&str> = pinned
            .iter()
            .filter(|(name, hash)| !golden.contains(&format!("\"{name}\": \"{hash}\"")))
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(differing.len(), 0, "golden hashes changed: {differing:?}");
    }
}
