//! Per-demo metadata (`site/demos/<slug>/demo.toml`) and the two generated
//! artifacts built from it: the `<!-- demos:start -->` .. `<!-- demos:end -->`
//! region of `README.md` and the gallery index `site/demos/manifest.json`.
//!
//! Each demo describes itself in its own directory so parallel plans adding
//! different demos never edit the same central list. `cargo run -p xtask --
//! readme` and `cargo run -p xtask -- manifest` (or `demos` for both)
//! regenerate the artifacts, and `repo-rules` fails if either is stale or if
//! any demo directory with `index.html` lacks a `demo.toml`.

use std::fs;
use std::path::{Path, PathBuf};

pub use crate::readme_demos_manifest::{check_manifest, render_manifest_json, write_manifest};
pub use crate::readme_demos_parse::parse_demo_toml;

/// Opening marker for the generated Demos list in `README.md`.
pub const DEMOS_START: &str = "<!-- demos:start -->";
/// Closing marker for the generated Demos list in `README.md`.
pub const DEMOS_END: &str = "<!-- demos:end -->";

/// Optional 3D realism scoring and deterministic capture metadata declared
/// under `[realism]` in `site/demos/<slug>/demo.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct RealismConfig {
    /// Whether this demo renders a 3D view through `simbiguity-render`.
    pub view_3d: bool,
    /// Named deterministic capture pose / preset identifier (e.g. `"default"`).
    pub pose: String,
    /// URL hash fragment that opens the browser demo at this capture pose.
    pub hash: String,
    /// Deterministic RNG seed for simulation and path-traced reference capture.
    pub seed: u64,
    /// Deterministic simulation time at capture.
    pub time: f64,
    /// Frames to render before capture so TAA/GI settles.
    pub settle_frames: u32,
    /// Consecutive still frames captured to measure temporal stability.
    pub stability_frames: u32,
}

impl Default for RealismConfig {
    fn default() -> Self {
        Self {
            view_3d: false,
            pose: "default".to_string(),
            hash: String::new(),
            seed: 0,
            time: 0.0,
            settle_frames: 12,
            stability_frames: 8,
        }
    }
}

/// Metadata parsed from `site/demos/<slug>/demo.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoMeta {
    /// Directory name under `site/demos/`.
    pub slug: String,
    /// Link text shown in the README Demos list (and default gallery title).
    pub title: String,
    /// One-paragraph Markdown description (links and inline code allowed).
    pub blurb: String,
    /// Workspace crates demonstrated by this page.
    pub crates: Vec<String>,
    /// Optional explicit sort key; demos without one sort after numbered
    /// entries, alphabetically by `slug`.
    pub order: Option<u32>,
    /// Whether to include this demo in the README Demos list (defaults to `true`).
    pub readme: bool,
    /// Capability identifiers demonstrated by this page in `site/demos/manifest.json`.
    pub capabilities: Vec<String>,
    /// Optional gallery card description for `site/demos/manifest.json`
    /// (defaults to `blurb` when omitted).
    pub description: Option<String>,
    /// Optional gallery card title for `site/demos/manifest.json`
    /// (defaults to `title` when omitted).
    pub manifest_title: Option<String>,
    /// Optional thumbnail path relative to `site/demos/`
    /// (defaults to `<slug>/thumb.png` when omitted).
    pub thumbnail: Option<String>,
    /// Optional explicit sort key for `site/demos/manifest.json`
    /// (falls back to `order`, then `slug`).
    pub manifest_order: Option<u32>,
    /// Main interaction driven by the real-GPU demo health sweep
    /// (`"orbit"`, `"walk"`, `"slider:<id>"`, or `"click:<selector>"`).
    pub interaction: Option<String>,
    /// Optional 3D realism scoring and deterministic capture pose config.
    pub realism: Option<RealismConfig>,
}

impl Default for DemoMeta {
    fn default() -> Self {
        Self {
            slug: String::new(),
            title: String::new(),
            blurb: String::new(),
            crates: Vec::new(),
            order: None,
            readme: true,
            capabilities: Vec::new(),
            description: None,
            manifest_title: None,
            thumbnail: None,
            manifest_order: None,
            interaction: None,
            realism: None,
        }
    }
}

/// Verify that every `site/demos/<slug>/` directory containing `index.html`
/// also has a `demo.toml` manifest, naming every missing file deterministically.
pub fn check_all_demos_have_toml(root: &Path) -> Result<(), String> {
    let (_, missing) = scan_demo_dirs(root)?;
    if missing.is_empty() {
        return Ok(());
    }
    Err(format_missing_demo_toml(&missing))
}

/// Load and sort every `site/demos/<slug>/demo.toml` under `root`.
///
/// Fails if any `site/demos/<slug>/` directory containing `index.html` lacks
/// a `demo.toml`. Sorted by `(order.unwrap_or(u32::MAX), slug)` so numbered
/// entries keep editorial order and unnumbered entries sort deterministically
/// by folder.
pub fn load_demos(root: &Path) -> Result<Vec<DemoMeta>, String> {
    let (dirs, missing) = scan_demo_dirs(root)?;
    if !missing.is_empty() {
        return Err(format_missing_demo_toml(&missing));
    }

    let mut demos = Vec::new();
    for dir in dirs {
        let slug = dir_slug(&dir)?;
        let toml_path = dir.join("demo.toml");
        let text = fs::read_to_string(&toml_path)
            .map_err(|e| format!("reading {}: {e}", toml_path.display()))?;
        demos.push(parse_demo_toml(slug, &text)?);
    }
    demos.sort_by(|a, b| {
        a.order
            .unwrap_or(u32::MAX)
            .cmp(&b.order.unwrap_or(u32::MAX))
            .then_with(|| a.slug.cmp(&b.slug))
    });
    Ok(demos)
}

/// Load every demo whose `site/demos/<slug>/demo.toml` declares a 3D view
/// (`[realism] view_3d = true`), sorted deterministically by `order` then `slug`.
pub fn load_3d_demos(root: &Path) -> Result<Vec<DemoMeta>, String> {
    let demos = load_demos(root)?;
    Ok(demos
        .into_iter()
        .filter(|d| d.realism.as_ref().is_some_and(|r| r.view_3d))
        .collect())
}

fn scan_demo_dirs(root: &Path) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let demos_dir = root.join("site/demos");
    let entries =
        fs::read_dir(&demos_dir).map_err(|e| format!("reading {}: {e}", demos_dir.display()))?;
    let mut dirs = Vec::new();
    let mut missing = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.is_dir() {
            continue;
        }
        if path.join("demo.toml").is_file() {
            dirs.push(path);
        } else if path.join("index.html").is_file() {
            let slug = dir_slug(&path)?;
            missing.push(format!("{slug}/demo.toml"));
        }
    }
    dirs.sort();
    missing.sort();
    Ok((dirs, missing))
}

fn dir_slug(path: &Path) -> Result<&str, String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("non-UTF-8 demo dir: {}", path.display()))
}

fn format_missing_demo_toml(missing: &[String]) -> String {
    format!(
        "demo director{} containing index.html missing demo.toml: {}",
        if missing.len() == 1 { "y" } else { "ies" },
        missing.join(", ")
    )
}

/// Render all demos with `readme == true` into Markdown list bullets.
pub fn render_demo_list(demos: &[DemoMeta]) -> String {
    let mut out = String::new();
    for demo in demos.iter().filter(|d| d.readme) {
        let mut lines = demo.blurb.trim().lines();
        let first = lines.next().unwrap_or_default().trim();
        out.push_str(&format!(
            "- [{}](site/demos/{}/) — {first}\n",
            demo.title, demo.slug
        ));
        for line in lines {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                out.push_str("  ");
                out.push_str(trimmed);
                out.push('\n');
            }
        }
    }
    out
}

/// Rewrite only the region of `readme` between `<!-- demos:start -->` and
/// `<!-- demos:end -->`, leaving every surrounding line untouched.
pub fn render_readme(readme: &str, demos: &[DemoMeta]) -> Result<String, String> {
    let start_pos = find_marker_line(readme, DEMOS_START)
        .ok_or_else(|| format!("README.md is missing `{DEMOS_START}` marker"))?;
    let after_start = line_end_after(readme, start_pos);
    let end_pos = find_marker_line(&readme[after_start..], DEMOS_END)
        .map(|rel| after_start + rel)
        .ok_or_else(|| {
            format!("README.md is missing `{DEMOS_END}` marker after `{DEMOS_START}`")
        })?;

    let mut out = String::with_capacity(readme.len() + 256);
    out.push_str(&readme[..after_start]);
    out.push_str(&render_demo_list(demos));
    out.push_str(&readme[end_pos..]);
    Ok(out)
}

/// Regenerate the Demos region of `README.md` from `site/demos/*/demo.toml`.
/// Returns `Ok(true)` if `README.md` was updated, `Ok(false)` if already current.
pub fn write_readme(root: &Path) -> Result<bool, String> {
    let (path, have, want) = read_and_render_readme(root)?;
    if have == want {
        return Ok(false);
    }
    fs::write(&path, &want).map_err(|e| format!("writing README.md: {e}"))?;
    Ok(true)
}

/// Verify `README.md`'s Demos region matches `site/demos/*/demo.toml`,
/// failing with the regeneration command if stale.
pub fn check_readme(root: &Path) -> Result<(), String> {
    let (_, have, want) = read_and_render_readme(root)?;
    if have == want {
        return Ok(());
    }
    let diff = crate::public_api::first_difference(&want, &have);
    Err(format!(
        "README.md Demos region is out of date ({diff}); run `cargo run -p xtask -- readme`"
    ))
}

fn read_and_render_readme(root: &Path) -> Result<(PathBuf, String, String), String> {
    let demos = load_demos(root)?;
    let path = root.join("README.md");
    let have = fs::read_to_string(&path).map_err(|e| format!("reading README.md: {e}"))?;
    let want = render_readme(&have, &demos)?;
    Ok((path, have, want))
}

fn find_marker_line(text: &str, marker: &str) -> Option<usize> {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.trim() == marker {
            return Some(offset);
        }
        offset += line.len();
    }
    None
}

fn line_end_after(text: &str, line_start: usize) -> usize {
    match text[line_start..].find('\n') {
        Some(rel) => line_start + rel + 1,
        None => text.len(),
    }
}
