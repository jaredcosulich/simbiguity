//! Generates and verifies per-demo `<head>` preload blocks in
//! `site/demos/*/index.html` from each demo's real static ES module import graph.
//!
//! ```text
//! cargo run -p xtask -- preloads   # regenerate site/demos/*/index.html preload blocks
//! ```
//!
//! Every demo page receives a deterministic block between
//! `<!-- simbiguity:preload:begin -->` and `<!-- simbiguity:preload:end -->`:
//! - `<link rel="modulepreload" href="…">` for every statically imported module
//!   (sorted by BFS depth, then path);
//! - `<script type="application/json" id="simbiguity-early">…</script>` naming
//!   the demo's `.wasm` URLs, executor kind (`"auto"`, `"webgl2"`, or `"none"`),
//!   WebGL2 shader list, and dynamic executor module graphs;
//! - `<script type="module" async src="…/js/early-start.js"></script>`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub use crate::demo_preloads_render::{
    apply_preload_block, render_manifest_json, render_preload_block,
};
use crate::demo_preloads_scan::source_mentions_ident;
pub use crate::demo_preloads_scan::{
    extract_static_imports, extract_wasm_urls, parse_entry_script, parse_webgl2_shaders,
};

/// Opening HTML comment marker enclosing a generated demo preload block.
pub const BEGIN_MARKER: &str = "<!-- simbiguity:preload:begin -->";
/// Closing HTML comment marker enclosing a generated demo preload block.
pub const END_MARKER: &str = "<!-- simbiguity:preload:end -->";

/// Renderer executor strategy discovered from a demo's static module closure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutorKind {
    /// Demo calls `pickExecutor` and chooses WebGPU or WebGL2 at runtime.
    Auto,
    /// Demo directly constructs `WebGL2Executor`.
    WebGl2,
    /// Demo does not use a 3D GPU executor (2D canvas, audio, or DOM only).
    None,
}

impl ExecutorKind {
    /// JSON string representation written into `simbiguity-early`.
    pub fn as_str(self) -> &'static str {
        match self {
            ExecutorKind::Auto => "auto",
            ExecutorKind::WebGl2 => "webgl2",
            ExecutorKind::None => "none",
        }
    }
}

/// Complete preload manifest derived for one demo page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoPreloadPlan {
    /// Statically imported modules as `(depth, href_relative_to_demo_dir)`.
    pub modulepreloads: Vec<(usize, String)>,
    /// Scalar `.wasm` URLs referenced via `new URL("…wasm", import.meta.url)`.
    pub wasm_urls: Vec<String>,
    /// Executor mode discovered from the demo's static closure.
    pub executor: ExecutorKind,
    /// Shader filenames from `PROGRAMS` in `site/js/webgl2-executor.js`.
    pub shaders: Vec<String>,
    /// Extra WebGPU executor modules not already in `modulepreloads`.
    pub webgpu_graph: Vec<String>,
    /// Extra WebGL2 executor modules not already in `modulepreloads`.
    pub webgl2_graph: Vec<String>,
    /// Relative path to `site/js/early-start.js` from the demo directory.
    pub early_start_src: String,
}

/// Normalizes a path lexically (resolving `.` and `..`) without touching the filesystem.
fn normalize_path(path: &Path) -> PathBuf {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(parts.last(), Some(Component::Normal(_))) {
                    parts.pop();
                } else {
                    parts.push(comp);
                }
            }
            other => parts.push(other),
        }
    }
    let mut out = PathBuf::new();
    for part in parts {
        out.push(part.as_os_str());
    }
    out
}

/// Computes a clean forward-slash relative URL from `from_dir` to `target_file`.
pub fn relative_href(from_dir: &Path, target_file: &Path) -> String {
    let from = normalize_path(from_dir);
    let target = normalize_path(target_file);
    let from_parts: Vec<_> = from.components().collect();
    let target_parts: Vec<_> = target.components().collect();
    let common = from_parts
        .iter()
        .zip(target_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();

    let mut segs: Vec<String> = Vec::new();
    for _ in common..from_parts.len() {
        segs.push("..".to_string());
    }
    for comp in &target_parts[common..] {
        segs.push(comp.as_os_str().to_string_lossy().into_owned());
    }
    segs.join("/")
}

/// Resolves a relative JS specifier (`./x.js`, `../y.js`, or bare `demo.js`)
/// against `base_dir` and strips any query/hash suffix.
fn resolve_specifier(base_dir: &Path, spec: &str) -> Option<PathBuf> {
    let clean = spec.split(['?', '#']).next().unwrap_or(spec).trim();
    if clean.is_empty()
        || clean.starts_with('/')
        || clean.contains("://")
        || clean.starts_with("data:")
        || clean.starts_with("node:")
    {
        return None;
    }
    Some(normalize_path(&base_dir.join(clean)))
}

/// Walks the static ES module import closure starting at `entry_file` via BFS,
/// returning each reachable existing file mapped to its minimum BFS depth.
pub fn walk_static_graph(entry_file: &Path) -> Result<BTreeMap<PathBuf, usize>, String> {
    let entry = normalize_path(entry_file);
    let mut depths: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();

    if !entry.is_file() {
        return Err(format!("entry module does not exist: {}", entry.display()));
    }
    depths.insert(entry.clone(), 0);
    queue.push_back((entry, 0));

    while let Some((file, depth)) = queue.pop_front() {
        let src =
            fs::read_to_string(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        let base_dir = file.parent().unwrap_or_else(|| Path::new("."));
        for spec in extract_static_imports(&src) {
            let Some(target) = resolve_specifier(base_dir, &spec) else {
                continue;
            };
            if !target.is_file() {
                continue;
            }
            if !depths.contains_key(&target) {
                depths.insert(target.clone(), depth + 1);
                queue.push_back((target, depth + 1));
            }
        }
    }
    Ok(depths)
}

fn sorted_hrefs(from_dir: &Path, graph: &BTreeMap<PathBuf, usize>) -> Vec<(usize, String)> {
    let mut items: Vec<(usize, String)> = graph
        .iter()
        .map(|(path, &depth)| (depth, relative_href(from_dir, path)))
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    items
}

fn graph_diff_hrefs(
    from_dir: &Path,
    entry_file: &Path,
    already_preloaded: &BTreeSet<PathBuf>,
) -> Result<Vec<String>, String> {
    if !entry_file.is_file() {
        return Ok(Vec::new());
    }
    let graph = walk_static_graph(entry_file)?;
    let mut items: Vec<(usize, String)> = graph
        .into_iter()
        .filter(|(p, _)| !already_preloaded.contains(p))
        .map(|(p, depth)| (depth, relative_href(from_dir, &p)))
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(items.into_iter().map(|(_, href)| href).collect())
}

/// Computes the complete [`DemoPreloadPlan`] for one demo directory under `root`.
pub fn plan_demo(root: &Path, demo_dir: &Path) -> Result<DemoPreloadPlan, String> {
    let index_path = demo_dir.join("index.html");
    let html = fs::read_to_string(&index_path)
        .map_err(|e| format!("reading {}: {e}", index_path.display()))?;
    let entry_src = parse_entry_script(&html).ok_or_else(|| {
        format!(
            "no <script type=\"module\" src=...> found in {}",
            index_path.display()
        )
    })?;
    let entry_path = resolve_specifier(demo_dir, &entry_src).ok_or_else(|| {
        format!(
            "cannot resolve entry script `{entry_src}` in {}",
            index_path.display()
        )
    })?;

    let graph = walk_static_graph(&entry_path)?;
    let visited_set: BTreeSet<PathBuf> = graph.keys().cloned().collect();
    let modulepreloads = sorted_hrefs(demo_dir, &graph);

    let js_dir = normalize_path(&root.join("site/js"));
    let bridge_js = normalize_path(&js_dir.join("engines/bridge.js"));
    let renderer_select_js = normalize_path(&js_dir.join("renderer-select.js"));
    let texture_assets_js = normalize_path(&js_dir.join("texture-assets.js"));
    let webgl2_js = normalize_path(&js_dir.join("webgl2-executor.js"));
    let webgpu_js = normalize_path(&js_dir.join("webgpu-executor.js"));
    let early_start_js = normalize_path(&js_dir.join("early-start.js"));

    let mut wasm_set: BTreeSet<String> = BTreeSet::new();
    let mut uses_pick_executor = false;

    for file in &visited_set {
        let src =
            fs::read_to_string(file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        let base_dir = file.parent().unwrap_or(demo_dir);
        if file != &texture_assets_js {
            for raw_wasm in extract_wasm_urls(&src) {
                if let Some(resolved) = resolve_specifier(base_dir, &raw_wasm) {
                    wasm_set.insert(relative_href(demo_dir, &resolved));
                }
            }
        }
        if file != &bridge_js
            && file != &renderer_select_js
            && source_mentions_ident(&src, "pickExecutor")
        {
            uses_pick_executor = true;
        }
    }

    let executor = if uses_pick_executor {
        ExecutorKind::Auto
    } else if visited_set.contains(&webgl2_js) {
        ExecutorKind::WebGl2
    } else {
        ExecutorKind::None
    };

    let shaders =
        if matches!(executor, ExecutorKind::Auto | ExecutorKind::WebGl2) && webgl2_js.is_file() {
            let src = fs::read_to_string(&webgl2_js)
                .map_err(|e| format!("reading {}: {e}", webgl2_js.display()))?;
            parse_webgl2_shaders(&src)
        } else {
            Vec::new()
        };

    let (webgpu_graph, webgl2_graph) = if executor == ExecutorKind::Auto {
        (
            graph_diff_hrefs(demo_dir, &webgpu_js, &visited_set)?,
            graph_diff_hrefs(demo_dir, &webgl2_js, &visited_set)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };

    Ok(DemoPreloadPlan {
        modulepreloads,
        wasm_urls: wasm_set.into_iter().collect(),
        executor,
        shaders,
        webgpu_graph,
        webgl2_graph,
        early_start_src: relative_href(demo_dir, &early_start_js),
    })
}

/// Discovers every `site/demos/<name>` directory containing an `index.html`, sorted by name.
pub fn discover_demo_dirs(root: &Path) -> Result<Vec<PathBuf>, String> {
    let demos_root = root.join("site/demos");
    let entries =
        fs::read_dir(&demos_root).map_err(|e| format!("reading {}: {e}", demos_root.display()))?;
    let mut dirs = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() && path.join("index.html").is_file() {
            dirs.push(path);
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// Regenerates the marked preload block in every `site/demos/*/index.html`.
pub fn write_all(root: &Path) -> Result<(), String> {
    let dirs = discover_demo_dirs(root)?;
    let mut written = 0usize;
    for dir in &dirs {
        let index_path = dir.join("index.html");
        let original = fs::read_to_string(&index_path)
            .map_err(|e| format!("reading {}: {e}", index_path.display()))?;
        let plan = plan_demo(root, dir)?;
        let updated = apply_preload_block(&original, &plan)?;
        if updated != original {
            fs::write(&index_path, updated)
                .map_err(|e| format!("writing {}: {e}", index_path.display()))?;
            written += 1;
        }
    }
    eprintln!(
        "preloads: checked {} demo(s), wrote {} file(s)",
        dirs.len(),
        written
    );
    Ok(())
}

/// Verifies every `site/demos/*/index.html` has an up-to-date preload block.
/// Returns the list of stale demo names (empty when all are fresh).
pub fn stale_demos(root: &Path) -> Result<Vec<String>, String> {
    let dirs = discover_demo_dirs(root)?;
    let mut stale = Vec::new();
    for dir in &dirs {
        let index_path = dir.join("index.html");
        let actual = fs::read_to_string(&index_path)
            .map_err(|e| format!("reading {}: {e}", index_path.display()))?;
        let plan = plan_demo(root, dir)?;
        let expected = apply_preload_block(&actual, &plan)?;
        if actual != expected {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| dir.display().to_string());
            stale.push(name);
        }
    }
    Ok(stale)
}

/// Checks every `site/demos/*/index.html` preload block, failing with a
/// regeneration hint if any demo is stale.
pub fn check_all(root: &Path) -> Result<(), String> {
    let stale = stale_demos(root)?;
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} demo preload block(s) out of date ({}) — run `cargo run -p xtask -- preloads`",
            stale.len(),
            stale.join(", ")
        ))
    }
}

#[cfg(test)]
#[path = "demo_preloads_tests.rs"]
mod tests;
