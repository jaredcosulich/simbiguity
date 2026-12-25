//! Verifies `.codeyam/editor.json`'s `build-site` static-check exclusions and
//! preview warm-start command against the workspace crate dependency graph.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::json::Json;
use crate::render_budget_gate;

/// Returns unique workspace `path = ...` dependencies declared under
/// `[dependencies]` or `[build-dependencies]` (including target-scoped tables),
/// intentionally excluding `[dev-dependencies]` which are not compiled by
/// `cargo rustc --lib --crate-type cdylib`.
pub fn runtime_workspace_deps(manifest: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_runtime_deps = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_runtime_deps = (line.ends_with(".dependencies]")
                || line == "[dependencies]"
                || line.ends_with(".build-dependencies]")
                || line == "[build-dependencies]")
                && !line.contains("dev-dependencies");
            continue;
        }
        if !in_runtime_deps || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, spec)) = line.split_once('=') {
            if spec.contains("path") {
                let name = name.trim().to_string();
                if !deps.contains(&name) {
                    deps.push(name);
                }
            }
        }
    }
    deps
}

/// Computes the sorted set of workspace crates under `root/crates/` that are
/// either `*-wasm` bridge crates or transitive runtime/build dependencies of
/// at least one `*-wasm` bridge crate.
pub fn transitive_wasm_dependencies(root: &Path) -> Result<Vec<String>, String> {
    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut roots = Vec::new();

    for dir in crate::crate_dirs(root)? {
        let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let manifest_path = dir.join("Cargo.toml");
        let manifest = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
        let deps = runtime_workspace_deps(&manifest);
        if name.ends_with("-wasm") {
            roots.push(name.to_string());
        }
        graph.insert(name.to_string(), deps);
    }

    let mut visited = BTreeSet::new();
    let mut stack = roots;
    while let Some(cur) = stack.pop() {
        if !visited.insert(cur.clone()) {
            continue;
        }
        if let Some(deps) = graph.get(&cur) {
            for dep in deps {
                if graph.contains_key(dep) && !visited.contains(dep) {
                    stack.push(dep.clone());
                }
            }
        }
    }

    Ok(visited.into_iter().collect())
}

/// Verifies that no `*-wasm` bridge crate or transitive runtime/build
/// dependency of a `*-wasm` bridge crate is excluded by `.codeyam/editor.json`'s
/// `build-site` static check. Returns the names of any violating crates.
pub fn excluded_wasm_dependency_violations(
    root: &Path,
    editor_json: &Json,
) -> Result<Vec<String>, String> {
    let mut violations = Vec::new();
    for krate in transitive_wasm_dependencies(root)? {
        let src_path = format!("crates/{krate}/src/lib.rs");
        let manifest_path = format!("crates/{krate}/Cargo.toml");
        let src_ok = render_budget_gate::build_site_matches_path(editor_json, &src_path)?;
        let manifest_ok = render_budget_gate::build_site_matches_path(editor_json, &manifest_path)?;
        if !src_ok || !manifest_ok {
            violations.push(krate);
        }
    }
    Ok(violations)
}

/// Extracts the trimmed `startCommand` for the `"site"` app entry in
/// `.codeyam/editor.json`.
pub fn apps_site_start_command(editor_json: &Json) -> Result<String, String> {
    let apps = editor_json
        .get("apps")
        .ok_or_else(|| "missing apps in .codeyam/editor.json".to_string())?
        .items();
    let site = apps
        .iter()
        .find(|entry| entry.get("name").and_then(Json::as_str) == Some("site"))
        .ok_or_else(|| "missing 'site' app entry in .codeyam/editor.json".to_string())?;
    let cmd = site
        .get("startCommand")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "missing startCommand on 'site' app in .codeyam/editor.json".to_string())?;
    Ok(cmd.to_string())
}

/// Returns `true` when the `"site"` app's `startCommand` guards preview startup
/// with `scripts/build-site.sh --if-missing` (or `--ensure`) before starting
/// the HTTP server.
pub fn site_start_uses_if_missing(editor_json: &Json) -> Result<bool, String> {
    let cmd = apps_site_start_command(editor_json)?;
    Ok(
        cmd.starts_with("sh ../scripts/build-site.sh --if-missing &&")
            || cmd.starts_with("sh ../scripts/build-site.sh --ensure &&"),
    )
}

/// Checks every demo directory under `root/site/demos/` containing `index.html`
/// and returns the sorted slugs whose entry script module graph never reaches
/// the ready helper (`markReadyAfterFirstFrame`) or a `dataset.ready = "true"`
/// signal.
pub fn demos_missing_ready_signal(root: &Path) -> Result<Vec<String>, String> {
    let demos_dir = root.join("site/demos");
    let entries =
        fs::read_dir(&demos_dir).map_err(|e| format!("reading {}: {e}", demos_dir.display()))?;
    let mut slugs = Vec::new();
    for entry in entries {
        let dir = entry.map_err(|e| e.to_string())?.path();
        if !dir.is_dir() || !dir.join("index.html").is_file() {
            continue;
        }
        let slug = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("non-UTF-8 demo dir: {}", dir.display()))?;
        if !demo_reaches_ready_signal(&dir)? {
            slugs.push(slug.to_string());
        }
    }
    slugs.sort();
    Ok(slugs)
}

fn demo_reaches_ready_signal(demo_dir: &Path) -> Result<bool, String> {
    let html_path = demo_dir.join("index.html");
    let html = fs::read_to_string(&html_path)
        .map_err(|e| format!("reading {}: {e}", html_path.display()))?;
    if source_marks_ready(&html) {
        return Ok(true);
    }

    let mut stack = Vec::new();
    for src in extract_script_srcs(&html) {
        if !src.starts_with("http://") && !src.starts_with("https://") && !src.starts_with("//") {
            stack.push(normalize_path(&demo_dir.join(src)));
        }
    }

    let mut visited = BTreeSet::new();
    while let Some(file) = stack.pop() {
        if !visited.insert(file.clone()) || !file.is_file() {
            continue;
        }
        let Ok(code) = fs::read_to_string(&file) else {
            continue;
        };
        if source_marks_ready(&code) {
            return Ok(true);
        }
        if let Some(parent) = file.parent() {
            for spec in extract_relative_imports(&code) {
                let next = normalize_path(&parent.join(spec));
                if !visited.contains(&next) {
                    stack.push(next);
                }
            }
        }
    }
    Ok(false)
}

fn source_marks_ready(source: &str) -> bool {
    source.contains("markReadyAfterFirstFrame")
        || source.contains("dataset.ready = \"true\"")
        || source.contains("dataset.ready = 'true'")
        || source.contains("dataset.ready=\"true\"")
        || source.contains("dataset.ready='true'")
}

fn extract_script_srcs(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find("<script") {
        rest = &rest[pos + 7..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        for needle in ["src=\"", "src='"] {
            if let Some(spos) = tag.find(needle) {
                let quote = needle.as_bytes()[4] as char;
                let after = &tag[spos + 5..];
                if let Some(qend) = after.find(quote) {
                    out.push(after[..qend].to_string());
                }
            }
        }
        rest = &rest[end + 1..];
    }
    out
}

fn extract_relative_imports(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in code.lines() {
        let trimmed = line.trim();
        if !(trimmed.starts_with("import ")
            || trimmed.starts_with("import\"")
            || trimmed.starts_with("import'")
            || trimmed.starts_with("export ")
            || trimmed.contains(" from "))
        {
            continue;
        }
        let bytes = trimmed.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let q = bytes[i];
            if q == b'"' || q == b'\'' {
                if let Some(end) = trimmed[i + 1..].find(q as char) {
                    let spec = &trimmed[i + 1..i + 1 + end];
                    if spec.starts_with("./") || spec.starts_with("../") {
                        out.push(spec.to_string());
                    }
                    i += end + 2;
                    continue;
                }
            }
            i += 1;
        }
    }
    out
}

fn normalize_path(path: &Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
#[path = "build_site_tests.rs"]
mod tests;
