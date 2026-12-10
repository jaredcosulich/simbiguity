//! Floor checks that prevent 3D scenes from slipping back below the realistic
//! default look:
//!
//! 1. `every_3d_demo_uses_a_look` — every 3D view/bridge/example that builds
//!    a `simbiguity_render::Scene` must configure it through `Look::realistic`
//!    or `Look::teaching` instead of hand-assembling a bare pipeline.
//! 2. `no_lit_shading_in_3d_scenes` — `Material::lit` / `Shading::Lit` is
//!    reserved for 2D/diagram views and renderer internals, never 3D scenes.
//! 3. `no_literal_colours_in_3d_bridges` — 3D scenes/views/bridges must source
//!    physical colours from `catalog_material` / `render_material` /
//!    `MaterialCache` (or `Material::emissive` for self-luminous light sources
//!    and `Material::debug_pbr` strictly for colorimetric/debug calibration
//!    targets), never raw `Material::pbr(` calls (whether inline array,
//!    variable, or constant).

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Crates that are allowed to reference `Material::lit` / `Shading::Lit`
    /// or build bare `Scene`s (the renderer itself and 2D plotting).
    const EXEMPT_CRATES: &[&str] = &["simbiguity-render", "simbiguity-plot"];

    /// 3D demo/view crates that must each use `Look::realistic` or
    /// `Look::teaching` in production code.
    const REQUIRED_LOOK_CRATES: &[&str] = &[
        "simbiguity-circuits-view",
        "simbiguity-flocks-wasm",
        "simbiguity-fluids-wasm",
        "simbiguity-house-wasm",
        "simbiguity-moisture-wasm",
        "simbiguity-physics-view",
        "simbiguity-plants-wasm",
        "simbiguity-render-wasm",
        "simbiguity-terrain-wasm",
        "simbiguity-walk-wasm",
    ];

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask lives directly under the repository root")
            .to_path_buf()
    }

    /// Strips `#[cfg(test)]` tail modules and `//` line comments so the floor
    /// scan checks production code only.
    fn production_code(src: &str) -> String {
        let mut out = String::new();
        for line in src.lines() {
            let trimmed = line.trim();
            if trimmed == "#[cfg(test)]" {
                break;
            }
            if trimmed.starts_with("//") {
                continue;
            }
            let code = line.split("//").next().unwrap_or("");
            out.push_str(code);
            out.push('\n');
        }
        out
    }

    /// Lists all crate directories under `crates/` that depend on
    /// `simbiguity-render` and are not exempt.
    fn render_consumer_crates(root: &Path) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        let crates_dir = root.join("crates");
        let entries = fs::read_dir(&crates_dir).expect("read crates/");
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if EXEMPT_CRATES.contains(&name) {
                continue;
            }
            let manifest = dir.join("Cargo.toml");
            let Ok(toml) = fs::read_to_string(&manifest) else {
                continue;
            };
            if toml.contains("simbiguity-render") {
                out.push((name.to_string(), dir));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    fn rust_files_under(dir: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for subdir in ["src", "examples"] {
            let path = dir.join(subdir);
            if path.is_dir() {
                collect_rs_files(&path, &mut files);
            }
        }
        files.sort();
        files
    }

    fn scan_missing_look(src: &str) -> bool {
        let prod = production_code(src);
        let builds_scene = prod.contains("Scene::new()");
        let uses_look = prod.contains("Look::realistic") || prod.contains("Look::teaching");
        builds_scene && !uses_look
    }

    fn scan_lit_shading(src: &str) -> Vec<usize> {
        let prod = production_code(src);
        let mut lines = Vec::new();
        for (idx, line) in prod.lines().enumerate() {
            if line.contains("Material::lit") || line.contains("Shading::Lit") {
                lines.push(idx + 1);
            }
        }
        lines
    }

    fn scan_literal_pbr_colours(src: &str) -> Vec<usize> {
        let prod = production_code(src);
        let mut lines = Vec::new();
        for (idx, line) in prod.lines().enumerate() {
            if line.contains("Material::pbr(") {
                lines.push(idx + 1);
            }
        }
        lines
    }

    /// Every 3D demo, view, bridge and example that constructs a
    /// `simbiguity_render::Scene` must configure it through `Look::realistic`
    /// or `Look::teaching` (0 violations).
    #[test]
    fn every_3d_demo_uses_a_look() {
        let root = repo_root();
        let consumers = render_consumer_crates(&root);
        let mut violations = Vec::new();

        for (crate_name, dir) in &consumers {
            let mut crate_uses_look = false;
            for file in rust_files_under(dir) {
                let src = fs::read_to_string(&file).expect("read rust source");
                let prod = production_code(&src);
                if prod.contains("Look::realistic") || prod.contains("Look::teaching") {
                    crate_uses_look = true;
                }
                if scan_missing_look(&src) {
                    let rel = file.strip_prefix(&root).unwrap_or(&file);
                    violations.push(format!(
                        "{}: builds Scene::new() without Look::realistic / Look::teaching",
                        rel.display()
                    ));
                }
            }
            if REQUIRED_LOOK_CRATES.contains(&crate_name.as_str()) && !crate_uses_look {
                violations.push(format!(
                    "crates/{crate_name}: expected Look::realistic / Look::teaching in production code"
                ));
            }
        }

        assert_eq!(
            violations.len(),
            0,
            "3D scene(s) missing a Look preset ({} violation(s)):\n  {}",
            violations.len(),
            violations.join("\n  ")
        );
    }

    /// No 3D scene outside `simbiguity-render` and 2D plotting may use the old
    /// Blinn-Phong `Material::lit` or `Shading::Lit` (0 violations).
    #[test]
    fn no_lit_shading_in_3d_scenes() {
        let root = repo_root();
        let consumers = render_consumer_crates(&root);
        let mut violations = Vec::new();

        for (_, dir) in &consumers {
            for file in rust_files_under(dir) {
                let src = fs::read_to_string(&file).expect("read rust source");
                let hits = scan_lit_shading(&src);
                if !hits.is_empty() {
                    let rel = file.strip_prefix(&root).unwrap_or(&file);
                    violations.push(format!(
                        "{}: Material::lit / Shading::Lit at production line(s) {:?}",
                        rel.display(),
                        hits
                    ));
                }
            }
        }

        assert_eq!(
            violations.len(),
            0,
            "3D scene(s) using legacy Lit shading ({} violation(s)):\n  {}",
            violations.len(),
            violations.join("\n  ")
        );
    }

    /// No 3D bridge, view or example outside `simbiguity-render` and 2D plotting
    /// may construct a PBR material directly via `Material::pbr(` (whether given
    /// an inline array literal, a local variable, or a named constant); physical
    /// surfaces use `catalog_material` / `render_material` / `MaterialCache`,
    /// light sources use `Material::emissive`, and calibration/debug geometry
    /// uses `Material::debug_pbr` (acceptance value: 0 violations).
    #[test]
    fn no_literal_colours_in_3d_bridges() {
        let root = repo_root();
        let consumers = render_consumer_crates(&root);
        let mut violations = Vec::new();

        for (_, dir) in &consumers {
            for file in rust_files_under(dir) {
                let src = fs::read_to_string(&file).expect("read rust source");
                let hits = scan_literal_pbr_colours(&src);
                if !hits.is_empty() {
                    let rel = file.strip_prefix(&root).unwrap_or(&file);
                    violations.push(format!(
                        "{}: raw Material::pbr( at production line(s) {:?}",
                        rel.display(),
                        hits
                    ));
                }
            }
        }

        assert_eq!(
            violations.len(),
            0,
            "3D bridge(s) using raw Material::pbr( ({} violation(s)):\n  {}",
            violations.len(),
            violations.join("\n  ")
        );
    }

    /// The floor scanners detect missing Look, legacy Lit shading, and literal
    /// PBR colours while ignoring comments and inline `#[cfg(test)]` modules.
    #[test]
    fn floor_scanners_catch_regressions_and_ignore_tests() {
        let bare = "fn build() { let mut s = Scene::new(); }\n";
        assert!(scan_missing_look(bare));

        let with_look =
            "fn build() { let mut s = Scene::new(); Look::realistic().apply_to_scene(&mut s); }\n";
        assert!(!scan_missing_look(with_look));

        let with_lit = "fn mat() { let _ = Material::lit([1.0; 3]); }\n";
        assert_eq!(scan_lit_shading(with_lit), vec![1]);

        let with_literal_pbr = "fn mat() { let _ = Material::pbr([0.5, 0.4, 0.3], 0.6, 0.0); }\n";
        assert_eq!(scan_literal_pbr_colours(with_literal_pbr), vec![1]);
        let with_var_pbr = "fn mat(c: [f32; 3]) { let _ = render::Material::pbr(c, 0.6, 0.0); }\n";
        assert_eq!(scan_literal_pbr_colours(with_var_pbr), vec![1]);
        let with_const_pbr = "fn mat() { let _ = Material::pbr(TUNGSTEN, 1.0, 0.0); }\n";
        assert_eq!(scan_literal_pbr_colours(with_const_pbr), vec![1]);
        let with_emissive = "fn mat() { let _ = Material::emissive(TUNGSTEN, 1.0, 50.0); }\n";
        assert!(scan_literal_pbr_colours(with_emissive).is_empty());
        let with_debug_pbr =
            "fn mat() { let _ = Material::debug_pbr([0.5, 0.4, 0.3], 0.6, 0.0); }\n";
        assert!(scan_literal_pbr_colours(with_debug_pbr).is_empty());

        let only_in_tests = "fn ok() {}\n#[cfg(test)]\nmod tests { fn t() { let _ = Shading::Lit; let _ = Scene::new(); let _ = Material::pbr([0.1, 0.2, 0.3], 0.5, 0.0); } }\n";
        assert!(!scan_missing_look(only_in_tests));
        assert!(scan_lit_shading(only_in_tests).is_empty());
        assert!(scan_literal_pbr_colours(only_in_tests).is_empty());
    }
}
