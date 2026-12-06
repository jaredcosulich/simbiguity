//! Keeps the browser API's three descriptions of itself in step.
//!
//! Every engine reaches the browser through a `crates/simbiguity-<engine>-wasm`
//! bridge: a flat list of `extern "C"` functions. The same list appears in
//! two more places an outside programmer reads: the engine's hand-written
//! ES module (`site/js/engines/<engine>.js`, whose `EXPORTS` array it checks
//! at load time) and the reference tables in `site/docs/browser-api.md`.
//! These tests read all three from source and fail on any difference, so a
//! renamed or new export cannot ship half-documented.

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask lives one level below the repo root")
            .to_path_buf()
    }

    /// One bridge crate and the engine name its exports start with.
    struct Bridge {
        crate_dir: PathBuf,
        /// `circuits_view` for `simbiguity-circuits-view-wasm`.
        engine: String,
    }

    impl Bridge {
        /// The engine module's file stem: `circuits-view` for `circuits_view`.
        fn module_stem(&self) -> String {
            self.engine.replace('_', "-")
        }
    }

    /// Every `crates/simbiguity-*-wasm` directory, sorted by name.
    fn bridges() -> Vec<Bridge> {
        let mut out = Vec::new();
        for entry in fs::read_dir(repo_root().join("crates")).expect("crates/ is readable") {
            let path = entry.expect("dir entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            if let Some(middle) = name
                .strip_prefix("simbiguity-")
                .and_then(|n| n.strip_suffix("-wasm"))
            {
                out.push(Bridge {
                    crate_dir: path,
                    engine: middle.replace('-', "_"),
                });
            }
        }
        out.sort_by(|a, b| a.engine.cmp(&b.engine));
        assert!(!out.is_empty(), "no bridge crates found");
        out
    }

    /// The names of `extern "C" fn`s in a bridge's `src/`, skipping comments.
    fn rust_exports(bridge: &Bridge) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let src = bridge.crate_dir.join("src");
        for entry in fs::read_dir(&src).expect("bridge src/ is readable") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = fs::read_to_string(&path).expect("source is UTF-8");
            for line in text.lines() {
                let line = line.trim_start();
                if line.starts_with("//") {
                    continue;
                }
                if let Some(rest) = line.split("extern \"C\" fn ").nth(1) {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    names.insert(name);
                }
            }
        }
        names
    }

    /// The quoted names inside `export const EXPORTS = Object.freeze([ … ]);`.
    fn js_exports(path: &Path) -> BTreeSet<String> {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|_| panic!("missing engine module {}", path.display()));
        let start = text
            .find("export const EXPORTS = Object.freeze([")
            .unwrap_or_else(|| panic!("{} has no EXPORTS array", path.display()));
        let body = &text[start..];
        let end = body.find("]);").expect("EXPORTS array is closed");
        body[..end]
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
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
            for name in rust_exports(bridge) {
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
            .filter(|b| !rust_exports(b).contains(&format!("{}_abi_version", b.engine)))
            .map(|b| b.engine.clone())
            .collect();
        assert_eq!(
            missing.len(),
            0,
            "bridges without <engine>_abi_version: {missing:?}"
        );
    }

    /// The Rust exports, the engine module's `EXPORTS` list and the names in
    /// the browser API document are the same set for every bridge. A name
    /// only in Rust is undocumented; one only in JavaScript or the docs
    /// promises something the `.wasm` does not have.
    #[test]
    fn bridge_exports_match_js_and_docs() {
        let all = bridges();
        let engines: Vec<String> = all.iter().map(|b| b.engine.clone()).collect();
        let docs = docs();
        let mut differences = Vec::new();
        for bridge in &all {
            let rust = rust_exports(bridge);
            let module = repo_root()
                .join("site/js/engines")
                .join(format!("{}.js", bridge.module_stem()));
            let js = js_exports(&module);
            let documented = doc_exports(&docs, &bridge.engine, &engines);
            for name in rust.difference(&js) {
                differences.push(format!(
                    "{name}: in Rust, missing from {}.js",
                    bridge.module_stem()
                ));
            }
            for name in js.difference(&rust) {
                differences.push(format!(
                    "{name}: in {}.js, not exported by Rust",
                    bridge.module_stem()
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
