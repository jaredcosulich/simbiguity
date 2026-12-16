//! Minimal zero-dependency `Cargo.toml` parsing and workspace loading for
//! crates.io publish checks.

use std::fs;
use std::path::Path;

use crate::crate_dirs;
use crate::layers::layer_of;
use crate::publish::{PackageFacts, PathDep, PublishError};
use crate::publish_files::package_files;

/// Reads `[workspace.package] version` from the root `Cargo.toml`.
pub fn workspace_version(manifest: &str) -> Option<String> {
    workspace_package_field(manifest, "version")
}

/// Reads `[workspace.package] repository` from the root `Cargo.toml`.
pub fn workspace_repository(manifest: &str) -> Option<String> {
    workspace_package_field(manifest, "repository")
}

fn workspace_package_field(manifest: &str, key: &str) -> Option<String> {
    let mut in_table = false;
    for raw in manifest.lines() {
        let line = strip_toml_comment(raw).trim();
        if line.starts_with('[') {
            in_table = line == "[workspace.package]";
            continue;
        }
        if in_table {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return unquote(v.trim());
                }
            }
        }
    }
    None
}

/// Parses one crate's `Cargo.toml` into [`PackageFacts`] (without scanning disk
/// for `packaged_files`; call [`package_files`] separately when needed).
pub fn parse_manifest(dir: &Path, manifest: &str) -> Result<PackageFacts, PublishError> {
    let mut facts = PackageFacts {
        dir: dir.to_path_buf(),
        ..PackageFacts::default()
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        Other,
        Package,
        Features,
        Deps,
        DocsRs,
    }

    let mut section = Section::Other;
    let mut pending_array: Option<(String, String)> = None;

    for raw in manifest.lines() {
        let line = strip_toml_comment(raw).trim();
        if line.is_empty() {
            continue;
        }

        if let Some((key, mut buf)) = pending_array.take() {
            buf.push(' ');
            buf.push_str(line);
            if buf.contains(']') {
                apply_package_array(&mut facts, &key, &buf);
            } else {
                pending_array = Some((key, buf));
            }
            continue;
        }

        if line.starts_with('[') && !line.starts_with("[[") {
            section = match line {
                "[package]" => Section::Package,
                "[features]" => Section::Features,
                "[dependencies]" | "[build-dependencies]" => Section::Deps,
                "[package.metadata.docs.rs]" => {
                    facts.has_docs_rs_metadata = true;
                    Section::DocsRs
                }
                _ => Section::Other,
            };
            continue;
        }
        if line.starts_with("[[") {
            section = Section::Other;
            continue;
        }

        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();

        match section {
            Section::Package => apply_package_field(&mut facts, key, val, &mut pending_array),
            Section::Features => {
                if key == "std" {
                    facts.has_std_feature = true;
                }
            }
            Section::Deps => {
                if let Some(dep) = parse_path_dep(key, val) {
                    if !facts.path_deps.iter().any(|d| d.name == dep.name) {
                        facts.path_deps.push(dep);
                    }
                }
            }
            Section::DocsRs | Section::Other => {}
        }
    }

    if facts.name.is_empty() {
        return Err(PublishError::Io(format!(
            "{}/Cargo.toml has no [package] name",
            dir.display()
        )));
    }
    Ok(facts)
}

fn apply_package_field(
    facts: &mut PackageFacts,
    key: &str,
    val: &str,
    pending_array: &mut Option<(String, String)>,
) {
    match key {
        "name" => {
            if let Some(s) = unquote(val) {
                facts.layer = layer_of(&s);
                facts.name = s;
            }
        }
        "publish" => {
            if val == "false" {
                facts.publish = Some(false);
            } else if val == "true" {
                facts.publish = Some(true);
            }
        }
        "description" => facts.description = unquote(val),
        "license" => facts.has_license = unquote(val).is_some_and(|s| !s.is_empty()),
        "license.workspace" => {
            if val == "true" {
                facts.has_license = true;
            }
        }
        "repository" => facts.has_repository = unquote(val).is_some_and(|s| !s.is_empty()),
        "repository.workspace" => {
            if val == "true" {
                facts.has_repository = true;
            }
        }
        "readme" => facts.readme = unquote(val),
        "keywords" | "categories" | "include" => {
            if val.starts_with('[') && !val.contains(']') {
                *pending_array = Some((key.to_string(), val.to_string()));
            } else {
                apply_package_array(facts, key, val);
            }
        }
        _ => {}
    }
}

fn apply_package_array(facts: &mut PackageFacts, key: &str, raw: &str) {
    let items = parse_string_array(raw);
    match key {
        "keywords" => facts.keywords = items,
        "categories" => facts.categories = items,
        "include" => facts.include = Some(items),
        _ => {}
    }
}

fn parse_path_dep(name: &str, val: &str) -> Option<PathDep> {
    if !val.starts_with('{') {
        return None;
    }
    let inner = val.trim_start_matches('{').trim_end_matches('}');
    let mut has_path = false;
    let mut version = None;
    for part in split_top_level_commas(inner) {
        if let Some((k, v)) = part.split_once('=') {
            match k.trim() {
                "path" => has_path = true,
                "version" => version = unquote(v.trim()),
                _ => {}
            }
        }
    }
    has_path.then(|| PathDep {
        name: name.to_string(),
        version,
    })
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '[' | '{' => depth += 1,
            ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn parse_string_array(raw: &str) -> Vec<String> {
    let Some(start) = raw.find('[') else {
        return Vec::new();
    };
    let Some(end) = raw.rfind(']') else {
        return Vec::new();
    };
    split_top_level_commas(&raw[start + 1..end])
        .into_iter()
        .filter_map(|item| unquote(item.trim()))
        .collect()
}

fn unquote(raw: &str) -> Option<String> {
    let s = raw.strip_prefix('"')?.strip_suffix('"')?;
    Some(s.replace("\\\"", "\"").replace("\\\\", "\\"))
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

/// Loads the workspace version and [`PackageFacts`] for every crate under
/// `crates/` plus `repo-rules` and `xtask` when present.
pub fn load_workspace_packages(root: &Path) -> Result<(String, Vec<PackageFacts>), PublishError> {
    let root_manifest = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| PublishError::Io(format!("reading Cargo.toml: {e}")))?;
    let version = workspace_version(&root_manifest).ok_or_else(|| {
        PublishError::Io("root Cargo.toml has no [workspace.package] version".into())
    })?;

    let mut dirs = crate_dirs(root).map_err(PublishError::Io)?;
    for tool in ["repo-rules", "xtask"] {
        let dir = root.join(tool);
        if dir.join("Cargo.toml").is_file() {
            dirs.push(dir);
        }
    }

    let mut packages = Vec::with_capacity(dirs.len());
    for dir in dirs {
        let manifest_path = dir.join("Cargo.toml");
        let text = fs::read_to_string(&manifest_path)
            .map_err(|e| PublishError::Io(format!("reading {}: {e}", manifest_path.display())))?;
        let mut facts = parse_manifest(&dir, &text)?;
        if let Some(ref include) = facts.include {
            facts.packaged_files = package_files(&dir, include)?;
        }
        packages.push(facts);
    }
    Ok((version, packages))
}
