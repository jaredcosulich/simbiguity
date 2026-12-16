//! Per-change changelog fragments (`changelog.d/<slug>.md`) and rendering of
//! `CHANGELOG.md`'s `## [Unreleased]` and release sections.
//!
//! Each plan drops a single Markdown file under `changelog.d/` instead of
//! appending to `CHANGELOG.md`, so parallel plans never conflict on the
//! Unreleased list. `cargo run -p xtask -- changelog` regenerates
//! `## [Unreleased]`, `repo-rules` fails if it is stale, and
//! `cargo run -p xtask -- release <version>` folds the fragments into
//! `## [<version>]` and removes the fragment files.

use std::fs;
use std::path::{Path, PathBuf};

pub use crate::changelog_render::{
    check_unreleased, fold_release, render_sections, render_unreleased, write_unreleased,
};

/// The Keep-a-Changelog subsection a fragment belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    /// New features, engines, APIs or demos.
    Added,
    /// Changes to existing behaviour that are not breaking.
    Changed,
    /// Bug fixes.
    Fixed,
    /// Breaking changes to public APIs or wire formats.
    Breaking,
}

impl Section {
    /// Canonical rendering order for subsections.
    pub const ALL: [Section; 4] = [
        Section::Added,
        Section::Changed,
        Section::Fixed,
        Section::Breaking,
    ];

    /// Parse a front-matter section name (case-insensitive).
    pub fn parse(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "added" => Ok(Section::Added),
            "changed" => Ok(Section::Changed),
            "fixed" => Ok(Section::Fixed),
            "breaking" => Ok(Section::Breaking),
            other => Err(format!(
                "unknown changelog section `{other}` (expected added, changed, fixed, or breaking)"
            )),
        }
    }

    /// Markdown `### <Heading>` label for this section.
    pub fn heading(self) -> &'static str {
        match self {
            Section::Added => "Added",
            Section::Changed => "Changed",
            Section::Fixed => "Fixed",
            Section::Breaking => "Breaking",
        }
    }
}

/// One parsed fragment from `changelog.d/<slug>.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fragment {
    /// Filename stem under `changelog.d/`.
    pub slug: String,
    /// Subsection this fragment renders under.
    pub section: Section,
    /// Markdown bullet(s) after the YAML front matter.
    pub body: String,
}

/// Parse one fragment file (`---` front matter with `section:` + bullet body).
pub fn parse_fragment(slug: &str, text: &str) -> Result<Fragment, String> {
    let mut lines = text.lines();
    let section = parse_front_matter(slug, &mut lines)?;
    let body = validate_fragment_body(slug, lines)?;

    Ok(Fragment {
        slug: slug.to_string(),
        section,
        body,
    })
}

fn parse_front_matter<'a>(slug: &str, lines: &mut std::str::Lines<'a>) -> Result<Section, String> {
    let Some(first) = lines.next() else {
        return Err(format!("changelog.d/{slug}.md: file is empty"));
    };
    if first.trim() != "---" {
        return Err(format!(
            "changelog.d/{slug}.md: expected `---` front matter on line 1"
        ));
    }

    let mut section = None;
    let mut closed = false;
    let mut line_no = 1;
    for line in lines.by_ref() {
        line_no += 1;
        let trimmed = line.trim();
        if trimmed == "---" {
            closed = true;
            break;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            return Err(format!(
                "changelog.d/{slug}.md:{line_no}: expected `key: value` in front matter, found `{trimmed}`"
            ));
        };
        match key.trim() {
            "section" => {
                section = Some(
                    Section::parse(value)
                        .map_err(|m| format!("changelog.d/{slug}.md:{line_no}: {m}"))?,
                );
            }
            other => {
                return Err(format!(
                    "changelog.d/{slug}.md:{line_no}: unknown front-matter key `{other}`"
                ));
            }
        }
    }
    if !closed {
        return Err(format!(
            "changelog.d/{slug}.md: unterminated `---` front matter"
        ));
    }
    section.ok_or_else(|| format!("changelog.d/{slug}.md: missing `section:` in front matter"))
}

fn validate_fragment_body<'a>(slug: &str, lines: std::str::Lines<'a>) -> Result<String, String> {
    let rest: Vec<&str> = lines.collect();
    let body = rest.join("\n").trim().to_string();
    if body.is_empty() {
        return Err(format!("changelog.d/{slug}.md: fragment body is empty"));
    }
    if !body.starts_with("- ") {
        return Err(format!(
            "changelog.d/{slug}.md: fragment body must start with a Markdown bullet (`- `)"
        ));
    }
    Ok(body)
}

/// Sorted paths of all fragment files under `changelog.d/` (ignoring
/// `README.md` and hidden files). Returns an empty list if `changelog.d/` does
/// not exist yet.
pub fn fragment_paths(root: &Path) -> Result<Vec<PathBuf>, String> {
    let dir = root.join("changelog.d");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| format!("reading {}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name.eq_ignore_ascii_case("README.md") {
            continue;
        }
        if path.extension().is_some_and(|e| e == "md") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

/// Load and parse every fragment in `changelog.d/`, sorted by `(section, slug)`.
pub fn load_fragments(root: &Path) -> Result<Vec<Fragment>, String> {
    let mut fragments = Vec::new();
    for path in fragment_paths(root)? {
        let slug = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("non-UTF-8 fragment path: {}", path.display()))?;
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        fragments.push(parse_fragment(slug, &text)?);
    }
    fragments.sort_by(|a, b| a.section.cmp(&b.section).then_with(|| a.slug.cmp(&b.slug)));
    Ok(fragments)
}
