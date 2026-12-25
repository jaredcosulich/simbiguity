//! Path normalization and static ES module import graph traversal for `demo_preloads`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::demo_preloads_scan::extract_static_imports;

/// Normalizes a path lexically (resolving `.` and `..`) without touching the filesystem.
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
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
pub(crate) fn resolve_specifier(base_dir: &Path, spec: &str) -> Option<PathBuf> {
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

/// Sorts graph entries by `(bfs_depth, relative_href)` for deterministic preload output.
pub(crate) fn sorted_hrefs(
    from_dir: &Path,
    graph: &BTreeMap<PathBuf, usize>,
) -> Vec<(usize, String)> {
    let mut items: Vec<(usize, String)> = graph
        .iter()
        .map(|(path, &depth)| (depth, relative_href(from_dir, path)))
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    items
}

/// Walks `entry_file` and returns relative hrefs not already present in `already_preloaded`.
pub(crate) fn graph_diff_hrefs(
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
