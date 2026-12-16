//! Publishability rules, topological publish order, and package whitelist checks
//! for publishing simbiguity crates to crates.io.
//!
//! Every crate under `crates/` except a `-wasm` bridge is published; the
//! bridges, `repo-rules`, and `xtask` carry `publish = false`. The publish
//! order is computed directly from the `[dependencies]` and
//! `[build-dependencies]` tables by Kahn's topological sort with ties broken
//! alphabetically by crate name.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;

use crate::layers::{layer_of, Layer};
use crate::publish_files::is_forbidden_path;

pub use crate::publish_files::{
    forbidden_packaged_files, matches_include, package_files, package_size_bytes, MAX_PACKAGE_BYTES,
};
pub use crate::publish_manifest::{
    load_workspace_packages, parse_manifest, workspace_repository, workspace_version,
};
pub use crate::publish_readme::{
    crate_readme_diffs, extract_lead_paragraph, render_crate_readme, short_version,
    write_crate_readmes,
};

/// crates.io category slugs accepted by simbiguity manifests.
pub const VALID_CATEGORIES: &[&str] = &[
    "algorithms",
    "api-bindings",
    "command-line-utilities",
    "computer-vision",
    "cryptography",
    "data-structures",
    "development-tools",
    "embedded",
    "encoding",
    "game-development",
    "game-engines",
    "graphics",
    "mathematics",
    "multimedia",
    "multimedia::audio",
    "multimedia::images",
    "no-std",
    "no-std::no-alloc",
    "rendering",
    "rendering::engine",
    "science",
    "simulation",
    "visualization",
    "wasm",
];

/// Errors produced by publish-order computation or manifest loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublishError {
    /// The workspace dependency graph contains a cycle among the named crates.
    Cycle {
        /// Sorted names of crates remaining with non-zero in-degree.
        crates: Vec<String>,
    },
    /// Filesystem or manifest parsing error.
    Io(String),
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PublishError::Cycle { crates } => {
                write!(f, "dependency cycle among crates: {}", crates.join(", "))
            }
            PublishError::Io(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for PublishError {}

/// One workspace path dependency declared under `[dependencies]` or
/// `[build-dependencies]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathDep {
    /// Dependency crate name.
    pub name: String,
    /// Optional `version = "..."` requirement on the path dependency.
    pub version: Option<String>,
}

/// Facts extracted from one workspace member's `Cargo.toml` and directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageFacts {
    /// `[package] name`.
    pub name: String,
    /// Directory holding `Cargo.toml`.
    pub dir: PathBuf,
    /// Architectural layer from [`layer_of`], or `None` for workspace tools.
    pub layer: Option<Layer>,
    /// Explicit `[package] publish = true|false`, if present.
    pub publish: Option<bool>,
    /// `[package] description`.
    pub description: Option<String>,
    /// Whether `license` or `license.workspace = true` is set.
    pub has_license: bool,
    /// Whether `repository` or `repository.workspace = true` is set.
    pub has_repository: bool,
    /// `[package] readme`.
    pub readme: Option<String>,
    /// `[package] keywords`.
    pub keywords: Vec<String>,
    /// `[package] categories`.
    pub categories: Vec<String>,
    /// Whether `[package.metadata.docs.rs]` is declared.
    pub has_docs_rs_metadata: bool,
    /// Whether `[features]` defines `std`.
    pub has_std_feature: bool,
    /// Workspace path dependencies from `[dependencies]` and `[build-dependencies]`.
    pub path_deps: Vec<PathDep>,
    /// Explicit `[package] include = [...]` whitelist, if set.
    pub include: Option<Vec<String>>,
    /// Files matched by `include` and their byte sizes on disk.
    pub packaged_files: Vec<(PathBuf, u64)>,
}

/// Whether `name` belongs to a publishable layer (every layer under `crates/`
/// except `Layer::Bridge`; workspace tools have no layer and are not published).
pub fn is_publishable(name: &str) -> bool {
    matches!(
        layer_of(name),
        Some(
            Layer::Foundation
                | Layer::Runtime
                | Layer::Engine
                | Layer::Presentation
                | Layer::View
                | Layer::Umbrella
        )
    )
}

/// Whether a keyword obeys crates.io's rules (1..=20 ASCII chars, starting
/// with ASCII alphanumeric, containing only ASCII alphanumeric, `-`, or `_`).
pub fn is_valid_keyword(kw: &str) -> bool {
    if kw.is_empty() || kw.len() > 20 || !kw.is_ascii() {
        return false;
    }
    let mut bytes = kw.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether `cat` is a known valid crates.io category slug.
pub fn is_valid_category(cat: &str) -> bool {
    VALID_CATEGORIES.contains(&cat)
}

/// Validates every package against the publish rule and metadata requirements,
/// returning one readable line per violation.
pub fn metadata_violations(packages: &[PackageFacts], workspace_version: &str) -> Vec<String> {
    let by_name: BTreeMap<&str, &PackageFacts> =
        packages.iter().map(|p| (p.name.as_str(), p)).collect();
    let mut out = Vec::new();

    for pkg in packages {
        if !is_publishable(&pkg.name) {
            if pkg.publish != Some(false) {
                out.push(format!(
                    "{}: non-publishable crate must set `publish = false`",
                    pkg.name
                ));
            }
            continue;
        }
        check_package_metadata(pkg, &mut out);
        check_include_patterns(pkg, &mut out);
        check_path_dependencies(pkg, &by_name, workspace_version, &mut out);
    }

    out
}

fn check_package_metadata(pkg: &PackageFacts, out: &mut Vec<String>) {
    let name = &pkg.name;
    if pkg.publish == Some(false) {
        out.push(format!(
            "{name}: publishable crate must not set `publish = false`"
        ));
    }
    if pkg
        .description
        .as_deref()
        .map_or(true, |d| d.trim().is_empty())
    {
        out.push(format!("{name}: missing `description` in [package]"));
    }
    if !pkg.has_license {
        out.push(format!("{name}: missing `license` in [package]"));
    }
    if !pkg.has_repository {
        out.push(format!("{name}: missing `repository` in [package]"));
    }
    if pkg.readme.as_deref() != Some("README.md") {
        out.push(format!("{name}: must set `readme = \"README.md\"`"));
    }
    if pkg.keywords.is_empty() {
        out.push(format!("{name}: missing `keywords` (1..=5 required)"));
    } else if pkg.keywords.len() > 5 {
        out.push(format!(
            "{name}: too many `keywords` ({}, crates.io max is 5)",
            pkg.keywords.len()
        ));
    }
    for kw in &pkg.keywords {
        if !is_valid_keyword(kw) {
            out.push(format!(
                "{name}: invalid crates.io keyword `{kw}` (must be 1..=20 ASCII chars)"
            ));
        }
    }
    if pkg.categories.is_empty() {
        out.push(format!("{name}: missing `categories`"));
    } else if pkg.categories.len() > 5 {
        out.push(format!(
            "{name}: too many `categories` ({}, crates.io max is 5)",
            pkg.categories.len()
        ));
    }
    for cat in &pkg.categories {
        if !is_valid_category(cat) {
            out.push(format!("{name}: unknown crates.io category `{cat}`"));
        }
    }
    if !pkg.has_docs_rs_metadata {
        out.push(format!("{name}: missing `[package.metadata.docs.rs]`"));
    }
}

fn check_include_patterns(pkg: &PackageFacts, out: &mut Vec<String>) {
    let name = &pkg.name;
    match &pkg.include {
        None => out.push(format!("{name}: missing `include` whitelist in [package]")),
        Some(patterns) if patterns.is_empty() => {
            out.push(format!("{name}: `include` whitelist must not be empty"));
        }
        Some(patterns) => {
            for pat in patterns {
                if is_forbidden_path(pat) {
                    out.push(format!(
                        "{name}: `include` pattern `{pat}` ships non-library files"
                    ));
                }
            }
        }
    }
}

fn check_path_dependencies(
    pkg: &PackageFacts,
    by_name: &BTreeMap<&str, &PackageFacts>,
    workspace_version: &str,
    out: &mut Vec<String>,
) {
    let name = &pkg.name;
    for dep in &pkg.path_deps {
        if dep.name == *name {
            continue;
        }
        match dep.version.as_deref() {
            None => out.push(format!(
                "{name}: path dependency `{}` is missing `version = \"{workspace_version}\"`",
                dep.name
            )),
            Some(v) if v != workspace_version => out.push(format!(
                "{name}: path dependency `{}` has version `{v}`, expected `{workspace_version}`",
                dep.name
            )),
            Some(_) => {}
        }
        let dep_marked_unpublishable = by_name
            .get(dep.name.as_str())
            .is_some_and(|p| p.publish == Some(false));
        if !is_publishable(&dep.name) || dep_marked_unpublishable {
            out.push(format!(
                "{name}: depends on unpublishable crate `{}`",
                dep.name
            ));
        }
    }
}

/// Computes a deterministic publish order using Kahn's topological sort with
/// ties broken lexicographically by crate name.
///
/// Each entry in `edges` is `(crate_name, dependencies_of_crate)`. Every
/// dependency `b` appears before any crate `a` that depends on `b`. Returns
/// [`PublishError::Cycle`] naming the cyclic crates if no topological order
/// exists.
pub fn publish_order(edges: &[(String, Vec<String>)]) -> Result<Vec<String>, PublishError> {
    let node_set: BTreeSet<&str> = edges.iter().map(|(n, _)| n.as_str()).collect();
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependants: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for (name, _) in edges {
        in_degree.insert(name.clone(), 0);
        dependants.entry(name.clone()).or_default();
    }

    for (name, deps) in edges {
        let mut unique_deps = BTreeSet::new();
        for dep in deps {
            if dep != name && node_set.contains(dep.as_str()) && unique_deps.insert(dep.as_str()) {
                *in_degree.get_mut(name).expect("registered") += 1;
                dependants
                    .entry(dep.clone())
                    .or_default()
                    .push(name.clone());
            }
        }
    }

    let mut ready: BTreeSet<String> = in_degree
        .iter()
        .filter(|&(_, &deg)| deg == 0)
        .map(|(k, _)| k.clone())
        .collect();
    let mut order = Vec::with_capacity(in_degree.len());

    while let Some(u) = ready.pop_first() {
        order.push(u.clone());
        if let Some(children) = dependants.get(&u) {
            for v in children {
                let deg = in_degree.get_mut(v).expect("registered");
                *deg -= 1;
                if *deg == 0 {
                    ready.insert(v.clone());
                }
            }
        }
    }

    if order.len() < in_degree.len() {
        let crates: Vec<String> = in_degree
            .into_iter()
            .filter_map(|(k, deg)| (deg > 0).then_some(k))
            .collect();
        return Err(PublishError::Cycle { crates });
    }

    Ok(order)
}

/// Computes the publish order for all publishable crates in `packages`.
pub fn workspace_publish_order(packages: &[PackageFacts]) -> Result<Vec<String>, PublishError> {
    let edges: Vec<(String, Vec<String>)> = packages
        .iter()
        .filter(|p| is_publishable(&p.name))
        .map(|p| {
            (
                p.name.clone(),
                p.path_deps.iter().map(|d| d.name.clone()).collect(),
            )
        })
        .collect();
    publish_order(&edges)
}
