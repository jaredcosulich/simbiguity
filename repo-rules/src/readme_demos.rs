//! Per-demo README metadata (`site/demos/<slug>/demo.toml`) and the
//! generated `<!-- demos:start -->` .. `<!-- demos:end -->` region of
//! `README.md`.
//!
//! Each demo describes itself in its own directory so parallel plans adding
//! different demos never edit the same list in `README.md`. `cargo run -p
//! xtask -- readme` regenerates the marked region, and `repo-rules` fails if
//! `README.md` is stale.

use std::fs;
use std::path::{Path, PathBuf};

pub use crate::readme_demos_parse::parse_demo_toml;

/// Opening marker for the generated Demos list in `README.md`.
pub const DEMOS_START: &str = "<!-- demos:start -->";
/// Closing marker for the generated Demos list in `README.md`.
pub const DEMOS_END: &str = "<!-- demos:end -->";

/// Metadata parsed from `site/demos/<slug>/demo.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoMeta {
    /// Directory name under `site/demos/`.
    pub slug: String,
    /// Link text shown in the README Demos list.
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
}

/// Load and sort every `site/demos/<slug>/demo.toml` under `root`.
///
/// Sorted by `(order.unwrap_or(u32::MAX), slug)` so numbered entries keep
/// editorial order and unnumbered entries sort deterministically by folder.
pub fn load_demos(root: &Path) -> Result<Vec<DemoMeta>, String> {
    let demos_dir = root.join("site/demos");
    let entries =
        fs::read_dir(&demos_dir).map_err(|e| format!("reading {}: {e}", demos_dir.display()))?;
    let mut dirs = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() && path.join("demo.toml").is_file() {
            dirs.push(path);
        }
    }
    dirs.sort();

    let mut demos = Vec::new();
    for dir in dirs {
        let slug = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("non-UTF-8 demo dir: {}", dir.display()))?;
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
