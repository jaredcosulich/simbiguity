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
        check_abi_compatibility, check_all, discover_bridges, parse_abi_record, parse_exports_js,
        parse_js_abi_version, render_abi_record, rust_abi_signatures, rust_abi_version,
        rust_exports, AbiRecord, BridgeInfo,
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

    /// Every bridge crate defines `pub const ABI_VERSION: u32 = N;` and returns
    /// that constant from `<engine>_abi_version()` rather than a bare literal,
    /// so build rules can read every bridge's version uniformly.
    #[test]
    fn every_bridge_defines_abi_version_constant() {
        let mut issues = Vec::new();
        for bridge in bridges() {
            match rust_abi_version(&bridge) {
                Ok(info) => {
                    if !info.fn_returns_const {
                        issues.push(format!(
                            "{}: `{}_abi_version()` must return `ABI_VERSION` (defined in {}), not a bare literal",
                            bridge.engine, bridge.engine, info.const_rel_path
                        ));
                    }
                }
                Err(e) => issues.push(e),
            }
        }
        assert_eq!(
            issues.len(),
            0,
            "bridges without readable ABI_VERSION constant:\n  {}",
            issues.join("\n  ")
        );
    }

    /// Removing or changing any `extern "C"` export recorded in
    /// `api/browser-abi/<engine>.txt` fails the build unless the bridge's
    /// `ABI_VERSION` has been raised above the recorded version.
    #[test]
    fn removed_exports_raise_the_abi_version() {
        let root = repo_root();
        let mut violations = Vec::new();
        for bridge in bridges() {
            let record_path = bridge.abi_record_path(&root);
            let Ok(text) = fs::read_to_string(&record_path) else {
                violations.push(format!(
                    "{}: missing api/browser-abi/{}.txt — run `cargo run -p xtask -- exports`",
                    bridge.engine, bridge.engine
                ));
                continue;
            };
            let recorded = match parse_abi_record(&text) {
                Ok(r) => r,
                Err(e) => {
                    violations.push(format!("api/browser-abi/{}.txt: {e}", bridge.engine));
                    continue;
                }
            };
            let rust_ver = match rust_abi_version(&bridge) {
                Ok(v) => v,
                Err(e) => {
                    violations.push(e);
                    continue;
                }
            };
            let source_sigs = rust_abi_signatures(&bridge.crate_dir)
                .expect("bridge source is readable for ABI signatures");
            if let Err(msg) = check_abi_compatibility(
                &recorded,
                rust_ver.version,
                &source_sigs,
                &bridge,
                &rust_ver.const_rel_path,
            ) {
                violations.push(msg);
            }
        }
        assert_eq!(
            violations.len(),
            0,
            "browser ABI version bump required:\n{}",
            violations.join("\n\n")
        );
    }

    /// Every `api/browser-abi/<engine>.txt` record exists, matches the bridge's
    /// current `ABI_VERSION`, and lists every current `extern "C"` signature so
    /// new exports cannot slip in unrecorded.
    #[test]
    fn abi_record_is_current() {
        let root = repo_root();
        let mut stale = Vec::new();
        for bridge in bridges() {
            let record_path = bridge.abi_record_path(&root);
            let Ok(actual) = fs::read_to_string(&record_path) else {
                stale.push(format!(
                    "api/browser-abi/{}.txt is missing — run `cargo run -p xtask -- exports`",
                    bridge.engine
                ));
                continue;
            };
            let rust_ver = match rust_abi_version(&bridge) {
                Ok(v) => v,
                Err(e) => {
                    stale.push(e);
                    continue;
                }
            };
            let source_sigs = rust_abi_signatures(&bridge.crate_dir)
                .expect("bridge source is readable for ABI signatures");
            let expected = render_abi_record(&AbiRecord {
                abi_version: rust_ver.version,
                signatures: source_sigs,
            });
            if actual != expected {
                stale.push(format!(
                    "api/browser-abi/{}.txt is out of date — run `cargo run -p xtask -- exports`",
                    bridge.engine
                ));
            }
        }
        assert_eq!(
            stale.len(),
            0,
            "stale or missing browser ABI records:\n  {}",
            stale.join("\n  ")
        );
    }

    /// Each JS module's `export const ABI_VERSION = N` under
    /// `site/js/engines/<engine>.js` equals its Rust bridge's `ABI_VERSION`.
    #[test]
    fn js_module_speaks_its_bridges_abi_version() {
        let root = repo_root();
        let mut mismatches = Vec::new();
        for bridge in bridges() {
            let rust_ver = match rust_abi_version(&bridge) {
                Ok(v) => v,
                Err(e) => {
                    mismatches.push(e);
                    continue;
                }
            };
            let module_path = bridge.module_js_path(&root);
            let Ok(js_text) = fs::read_to_string(&module_path) else {
                mismatches.push(format!(
                    "missing site/js/engines/{}.js for bridge `{}`",
                    bridge.module_stem, bridge.engine
                ));
                continue;
            };
            match parse_js_abi_version(&js_text) {
                Ok(js_ver) if js_ver != rust_ver.version => {
                    mismatches.push(format!(
                        "{}: site/js/engines/{}.js has ABI_VERSION = {js_ver}, but {} has ABI_VERSION = {}",
                        bridge.engine, bridge.module_stem, rust_ver.const_rel_path, rust_ver.version
                    ));
                }
                Err(e) => {
                    mismatches.push(format!("site/js/engines/{}.js: {e}", bridge.module_stem));
                }
                Ok(_) => {}
            }
        }
        assert_eq!(
            mismatches.len(),
            0,
            "JS module ABI_VERSION differs from Rust bridge:\n  {}",
            mismatches.join("\n  ")
        );
    }
}
