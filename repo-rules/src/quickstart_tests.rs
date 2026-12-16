//! Repository rules enforcing that every engine crate ships a headless
//! quickstart example (`examples/<short>_quickstart.rs` with `test = true`)
//! and a runnable `//! # Quickstart` doctest in `src/lib.rs` using only the
//! crate's own `[dependencies]`.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use crate::layers::{layer_of, Layer, LAYER_TABLE};

    /// Snapshot of the quickstart surfaces for one `Layer::Engine` crate.
    struct EngineQuickstartFacts {
        name: String,
        /// `Cargo.toml` contents.
        manifest: String,
        /// `src/lib.rs` contents.
        lib_rs: String,
        /// Sorted filenames found in `examples/` (e.g. `circuits_quickstart.rs`).
        example_files: Vec<String>,
        /// Contents of `examples/<short>_quickstart.rs`, if present.
        quickstart_source: Option<String>,
    }

    /// One fenced code block parsed from a crate's `//! # Quickstart` section.
    struct DocFence {
        tag: String,
        has_assert: bool,
    }

    fn expected_engine_count() -> usize {
        LAYER_TABLE
            .iter()
            .filter(|(_, layer)| *layer == Layer::Engine)
            .count()
    }

    fn short_name(crate_name: &str) -> &str {
        crate_name.strip_prefix("simbiguity-").unwrap_or(crate_name)
    }

    fn quickstart_stem(crate_name: &str) -> String {
        format!("{}_quickstart", short_name(crate_name))
    }

    /// Returns whether `manifest` declares a `[[example]]` entry for `name`
    /// with `test = true`.
    fn manifest_declares_tested_example(manifest: &str, target_name: &str) -> bool {
        let mut in_example = false;
        let mut current_name: Option<String> = None;
        let mut current_test = false;

        let flush = |name: &Option<String>, test: bool| -> bool {
            name.as_deref() == Some(target_name) && test
        };

        for raw in manifest.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                if in_example && flush(&current_name, current_test) {
                    return true;
                }
                in_example = line == "[[example]]";
                current_name = None;
                current_test = false;
                continue;
            }
            if !in_example {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "name" => {
                        current_name = Some(v.trim().trim_matches('"').to_string());
                    }
                    "test" => {
                        current_test = v.trim() == "true";
                    }
                    _ => {}
                }
            }
        }
        in_example && flush(&current_name, current_test)
    }

    /// Checks example presence and `[[example]] ... test = true` declaration.
    fn example_violations(facts: &EngineQuickstartFacts) -> Vec<String> {
        let mut out = Vec::new();
        let stem = quickstart_stem(&facts.name);
        let filename = format!("{stem}.rs");
        let has_any_example = facts.example_files.iter().any(|f| f.ends_with(".rs"));
        if !has_any_example || facts.quickstart_source.is_none() {
            out.push(format!(
                "{} has no examples/{filename}: add a headless quickstart example",
                facts.name
            ));
            return out;
        }
        if !manifest_declares_tested_example(&facts.manifest, &stem) {
            out.push(format!(
                "{}/Cargo.toml must declare `[[example]] name = \"{stem}\"` with `test = true`",
                facts.name
            ));
        }
        out
    }

    /// Extracts every closed fenced code block from a crate's `//! # Quickstart`
    /// inner-doc section. Returns `None` if no `//! # Quickstart` heading exists.
    fn extract_quickstart_fences(lib_rs: &str) -> Option<Vec<DocFence>> {
        let mut in_quickstart = false;
        let mut in_fence = false;
        let mut fence_tag = String::new();
        let mut fence_has_assert = false;
        let mut fences = Vec::new();

        for raw in lib_rs.lines() {
            let trimmed = raw.trim_start();
            let Some(doc) = trimmed.strip_prefix("//!") else {
                if in_quickstart {
                    break;
                }
                continue;
            };
            let doc_line = doc.strip_prefix(' ').unwrap_or(doc).trim();

            if !in_quickstart {
                if doc_line == "# Quickstart" {
                    in_quickstart = true;
                }
                continue;
            }

            if !in_fence {
                if doc_line.starts_with('#') {
                    break;
                }
                if let Some(rest) = doc_line.strip_prefix("```") {
                    in_fence = true;
                    fence_tag = rest.trim().to_string();
                    fence_has_assert = false;
                }
            } else if doc_line.starts_with("```") {
                in_fence = false;
                fences.push(DocFence {
                    tag: std::mem::take(&mut fence_tag),
                    has_assert: fence_has_assert,
                });
            } else if doc_line.contains("assert") {
                fence_has_assert = true;
            }
        }

        in_quickstart.then_some(fences)
    }

    /// Checks that `src/lib.rs` has a `//! # Quickstart` heading followed,
    /// before the next heading, by a plain ```` ``` ```` doctest containing
    /// an `assert`.
    fn doctest_violations(facts: &EngineQuickstartFacts) -> Vec<String> {
        let Some(fences) = extract_quickstart_fences(&facts.lib_rs) else {
            return vec![format!(
                "{}/src/lib.rs is missing a `//! # Quickstart` section",
                facts.name
            )];
        };

        let mut bad_tag: Option<&str> = None;
        for fence in &fences {
            let tag_is_runnable = fence.tag.is_empty() || fence.tag == "rust";
            if !tag_is_runnable {
                bad_tag.get_or_insert(fence.tag.as_str());
            } else if fence.has_assert {
                return Vec::new();
            }
        }

        if let Some(tag) = bad_tag {
            vec![format!(
                "{}/src/lib.rs Quickstart doctest uses non-runnable fence ```` ```{tag} ````; use a plain ```` ``` ```` fence that runs under `cargo test`",
                facts.name
            )]
        } else if fences.is_empty() {
            vec![format!(
                "{}/src/lib.rs has no ```` ``` ```` doctest under `//! # Quickstart`",
                facts.name
            )]
        } else {
            vec![format!(
                "{}/src/lib.rs Quickstart doctest must contain an `assert` checking the textbook answer",
                facts.name
            )]
        }
    }

    /// Strips a leading `use`, `pub use`, `pub(...) use`, or `extern crate`
    /// keyword from a trimmed source line, returning the imported path.
    fn strip_import_prefix(line: &str) -> Option<&str> {
        if let Some(rest) = line.strip_prefix("use ") {
            return Some(rest);
        }
        if let Some(rest) = line.strip_prefix("pub use ") {
            return Some(rest);
        }
        if let Some(rest) = line.strip_prefix("extern crate ") {
            return Some(rest);
        }
        if let Some(after_pub) = line.strip_prefix("pub(") {
            if let Some((_, after_vis)) = after_pub.split_once(") ") {
                if let Some(rest) = after_vis.trim_start().strip_prefix("use ") {
                    return Some(rest);
                }
            }
        }
        None
    }

    /// Root crate identifiers imported by `use` or `extern crate` statements
    /// in Rust source (skipping comment lines).
    fn imported_crates(source: &str) -> Vec<String> {
        let mut out = Vec::new();
        for raw in source.lines() {
            let line = raw.trim();
            if line.starts_with("//") {
                continue;
            }
            let Some(rest) = strip_import_prefix(line) else {
                continue;
            };
            let rest = rest.trim().trim_start_matches("::");
            let ident: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !ident.is_empty() && !out.contains(&ident) {
                out.push(ident);
            }
        }
        out
    }

    /// Checks that the quickstart example imports only the crate itself, Rust
    /// built-ins (`std`, `core`, `alloc`), local paths (`crate`, `self`,
    /// `super`), and crates declared in the engine's own `[dependencies]`
    /// (and never another engine or external dependency).
    fn dependency_violations(facts: &EngineQuickstartFacts) -> Vec<String> {
        let Some(ref src) = facts.quickstart_source else {
            return Vec::new();
        };
        let (workspace_deps, external_deps) = crate::dependencies(&facts.manifest);
        let mut out = Vec::new();
        if !external_deps.is_empty() {
            out.push(format!(
                "{} has external dependencies {:?}; quickstarts must add zero dependencies",
                facts.name, external_deps
            ));
        }

        let self_ident = facts.name.replace('-', "_");
        let allowed_deps: Vec<String> =
            workspace_deps.iter().map(|d| d.replace('-', "_")).collect();
        let stem = quickstart_stem(&facts.name);

        for imported in imported_crates(src) {
            if matches!(
                imported.as_str(),
                "std" | "core" | "alloc" | "crate" | "self" | "super"
            ) || imported == self_ident
                || allowed_deps.contains(&imported)
            {
                continue;
            }
            out.push(format!(
                "{}/examples/{stem}.rs imports `{imported}`, which is not in {}'s `[dependencies]`",
                facts.name, facts.name
            ));
        }
        out
    }

    /// All quickstart rule violations for one engine crate.
    fn all_violations(facts: &EngineQuickstartFacts) -> Vec<String> {
        let mut out = example_violations(facts);
        out.extend(doctest_violations(facts));
        out.extend(dependency_violations(facts));
        out
    }

    /// Reads manifest, crate docs, and quickstart example files for one engine
    /// directory.
    fn read_one_engine_facts(dir: &Path, name: String) -> EngineQuickstartFacts {
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).expect("manifest");
        let lib_rs = fs::read_to_string(dir.join("src/lib.rs")).unwrap_or_default();
        let examples_dir = dir.join("examples");
        let mut example_files = Vec::new();
        if let Ok(entries) = fs::read_dir(&examples_dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() {
                    example_files.push(entry.file_name().to_string_lossy().into_owned());
                }
            }
        }
        example_files.sort();
        let quickstart_path = examples_dir.join(format!("{}.rs", quickstart_stem(&name)));
        let quickstart_source = fs::read_to_string(quickstart_path).ok();
        EngineQuickstartFacts {
            name,
            manifest,
            lib_rs,
            example_files,
            quickstart_source,
        }
    }

    /// Reads quickstart facts for every `Layer::Engine` crate in the repository.
    fn read_engine_facts(root: &Path) -> Vec<EngineQuickstartFacts> {
        let dirs = crate::crate_dirs(root).expect("crates/ is readable");
        let mut engines = Vec::new();
        for dir in dirs {
            let name = dir
                .file_name()
                .expect("crate dir name")
                .to_string_lossy()
                .into_owned();
            if layer_of(&name) != Some(Layer::Engine) {
                continue;
            }
            engines.push(read_one_engine_facts(&dir, name));
        }
        engines
    }

    /// A healthy engine fixture for negative tests to break one rule at a time.
    fn healthy_engine(name: &str) -> EngineQuickstartFacts {
        let stem = quickstart_stem(name);
        let ident = name.replace('-', "_");
        EngineQuickstartFacts {
            name: name.to_string(),
            manifest: format!(
                "[package]\nname = \"{name}\"\n\n[[example]]\nname = \"{stem}\"\ntest = true\n\n[dependencies]\nsimbiguity-math = {{ path = \"../simbiguity-math\" }}\n"
            ),
            lib_rs: format!(
                "//! # {name}\n//!\n//! # Quickstart\n//!\n//! ```\n//! use {ident}::value;\n//! assert_eq!(value(), 42);\n//! ```\n"
            ),
            example_files: vec![format!("{stem}.rs")],
            quickstart_source: Some(format!(
                "use {ident}::value;\nuse simbiguity_math::Vec2;\nfn main() {{ println!(\"{{:?}}\", (value(), Vec2::ZERO)); }}\n"
            )),
        }
    }

    /// Every `Layer::Engine` crate in the workspace ships a headless
    /// `examples/<engine>_quickstart.rs` declared with `[[example]] test = true`
    /// in its `Cargo.toml`.
    #[test]
    fn every_engine_has_a_quickstart_example() {
        let expected = expected_engine_count();
        assert!(
            expected >= 37,
            "expected at least 37 engines, got {expected}"
        );
        let engines = read_engine_facts(&crate::repo_root());
        assert_eq!(
            engines.len(),
            expected,
            "workspace engine crate count must match LAYER_TABLE"
        );
        let violations: Vec<String> = engines.iter().flat_map(example_violations).collect();
        assert_eq!(
            violations.len(),
            0,
            "missing or misconfigured engine quickstart examples:\n  {}",
            violations.join("\n  ")
        );
    }

    /// Every `Layer::Engine` crate in the workspace opens its `src/lib.rs`
    /// documentation with a `//! # Quickstart` section containing a runnable
    /// plain ```` ``` ```` doctest that asserts a hand-computed answer.
    #[test]
    fn every_engine_has_a_quickstart_doctest() {
        let expected = expected_engine_count();
        let engines = read_engine_facts(&crate::repo_root());
        assert_eq!(engines.len(), expected);
        let violations: Vec<String> = engines.iter().flat_map(doctest_violations).collect();
        assert_eq!(
            violations.len(),
            0,
            "missing or invalid engine quickstart doctests:\n  {}",
            violations.join("\n  ")
        );
    }

    /// Every engine's quickstart example imports only its own crate and its
    /// existing `[dependencies]`, with zero new dependencies and no
    /// engine-to-engine imports.
    #[test]
    fn quickstart_examples_use_only_their_crates_dependencies() {
        let expected = expected_engine_count();
        let engines = read_engine_facts(&crate::repo_root());
        assert_eq!(engines.len(), expected);
        let violations: Vec<String> = engines.iter().flat_map(dependency_violations).collect();
        assert_eq!(
            violations.len(),
            0,
            "quickstart dependency violations:\n  {}",
            violations.join("\n  ")
        );
    }

    /// A fixture engine missing both `examples/<engine>_quickstart.rs` and a
    /// `//! # Quickstart` doctest reports exactly two violations naming the
    /// crate and both gaps.
    #[test]
    fn an_engine_without_a_quickstart_fails() {
        let mut engine = healthy_engine("simbiguity-glaciers");
        engine.example_files.clear();
        engine.quickstart_source = None;
        engine.lib_rs = "//! # simbiguity-glaciers\n//! Shallow-ice dynamics.\n".to_string();

        let found = all_violations(&engine);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found[0].contains("simbiguity-glaciers has no examples/glaciers_quickstart.rs"),
            "{found:?}"
        );
        assert!(found[1].contains("//! # Quickstart"), "{found:?}");
    }

    /// A fixture engine whose `Cargo.toml` omits `test = true` on its
    /// `[[example]]` entry is flagged so `cargo test --workspace` always runs
    /// every quickstart's assertions.
    #[test]
    fn an_untested_quickstart_example_fails() {
        let mut engine = healthy_engine("simbiguity-circuits");
        engine.manifest = "[package]\nname = \"simbiguity-circuits\"\n\n[[example]]\nname = \"circuits_quickstart\"\n\n[dependencies]\nsimbiguity-math = { path = \"../simbiguity-math\" }\n".to_string();

        let found = all_violations(&engine);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("test = true"), "{found:?}");
    }

    /// A fixture engine whose `//! # Quickstart` doctest is marked
    /// ```` ```ignore ```` or ```` ```no_run ```` reports a violation refusing
    /// non-runnable quickstart snippets.
    #[test]
    fn an_ignored_quickstart_doctest_fails() {
        let mut engine = healthy_engine("simbiguity-optics");
        engine.lib_rs = "//! # simbiguity-optics\n//!\n//! # Quickstart\n//!\n//! ```ignore\n//! assert_eq!(2 + 2, 4);\n//! ```\n".to_string();

        let found = all_violations(&engine);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("ignore"), "{found:?}");

        engine.lib_rs = "//! # simbiguity-optics\n//!\n//! # Quickstart\n//!\n//! ```no_run\n//! assert_eq!(2 + 2, 4);\n//! ```\n".to_string();
        let no_run_found = all_violations(&engine);
        assert_eq!(no_run_found.len(), 1, "{no_run_found:?}");
        assert!(no_run_found[0].contains("no_run"), "{no_run_found:?}");
    }

    /// A fixture engine whose `//! # Quickstart` doctest compiles without any
    /// `assert` is flagged so every crate-level quickstart verifies a textbook
    /// value.
    #[test]
    fn a_quickstart_doctest_without_assert_fails() {
        let mut engine = healthy_engine("simbiguity-ciphers");
        engine.lib_rs = "//! # simbiguity-ciphers\n//!\n//! # Quickstart\n//!\n//! ```\n//! let _ = 2 + 2;\n//! ```\n".to_string();

        let found = all_violations(&engine);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("assert"), "{found:?}");
    }

    /// A fixture engine whose quickstart imports another engine crate (whether
    /// via `use` or `pub(crate) use`) is caught by the dependency check.
    #[test]
    fn an_example_importing_another_engine_fails() {
        let mut engine = healthy_engine("simbiguity-wildfire");
        engine.quickstart_source = Some(
            "use simbiguity_terrain::Heightfield;\nuse simbiguity_wildfire::FuelModel;\nfn main() {}\n"
                .to_string(),
        );

        let found = all_violations(&engine);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("simbiguity_terrain"), "{found:?}");

        engine.quickstart_source = Some(
            "pub(crate) use simbiguity_wind::WindField;\nuse simbiguity_wildfire::FuelModel;\nfn main() {}\n"
                .to_string(),
        );
        let vis_found = all_violations(&engine);
        assert_eq!(vis_found.len(), 1, "{vis_found:?}");
        assert!(vis_found[0].contains("simbiguity_wind"), "{vis_found:?}");
    }
}
