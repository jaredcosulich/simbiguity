//! Markdown rendering, `## [Unreleased]` regeneration, and release folding for
//! `CHANGELOG.md` fragments.

use std::fs;
use std::path::{Path, PathBuf};

use crate::changelog::{load_fragments, Fragment, Section};

/// Render `fragments` grouped under `### Added`, `### Changed`, `### Fixed`,
/// `### Breaking` headings. Empty sections are omitted.
pub fn render_sections(fragments: &[Fragment]) -> String {
    let mut sorted: Vec<&Fragment> = fragments.iter().collect();
    sorted.sort_by(|a, b| a.section.cmp(&b.section).then_with(|| a.slug.cmp(&b.slug)));

    let mut out = String::new();
    for section in Section::ALL {
        let group: Vec<&&Fragment> = sorted.iter().filter(|f| f.section == section).collect();
        if group.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("### ");
        out.push_str(section.heading());
        out.push('\n');
        for frag in group {
            out.push_str(frag.body.trim_end());
            out.push('\n');
        }
    }
    out
}

/// Rewrite only the `## [Unreleased]` section of `changelog` from `fragments`,
/// preserving everything above it and every released `## [<version>]` section
/// below it.
pub fn render_unreleased(changelog: &str, fragments: &[Fragment]) -> Result<String, String> {
    let (body_start, section_end) = section_span(changelog, "## [Unreleased]")
        .ok_or_else(|| "CHANGELOG.md is missing `## [Unreleased]` section".to_string())?;
    let has_next_heading = section_end < changelog.len();
    let rendered = render_sections(fragments);

    let mut out = String::with_capacity(changelog.len() + rendered.len() + 16);
    out.push_str(&changelog[..body_start]);
    if rendered.is_empty() {
        if has_next_heading {
            out.push('\n');
        }
    } else {
        out.push('\n');
        out.push_str(&rendered);
        if has_next_heading {
            out.push('\n');
        }
    }
    out.push_str(&changelog[section_end..]);
    Ok(out)
}

/// Fold `fragments` into `## [<version>]` in `changelog` and empty
/// `## [Unreleased]`.
///
/// - If `## [<version>]` does not exist yet, it is created directly below
///   `## [Unreleased]`.
/// - If `## [<version>]` already exists (for instance with a hand-written
///   release summary paragraph), its existing text is kept and the rendered
///   fragment sections are appended after it.
/// - Existing earlier released sections stay untouched.
pub fn fold_release(
    changelog: &str,
    version: &str,
    fragments: &[Fragment],
) -> Result<String, String> {
    if fragments.is_empty() {
        return Ok(changelog.to_string());
    }
    let emptied = render_unreleased(changelog, &[])?;
    let rendered = render_sections(fragments);
    let heading = format!("## [{version}]");

    if let Some((body_start, section_end)) = section_span(&emptied, &heading) {
        return Ok(append_to_existing_release(
            &emptied,
            body_start,
            section_end,
            &rendered,
        ));
    }

    let (_, unreleased_end) = section_span(&emptied, "## [Unreleased]")
        .ok_or_else(|| "CHANGELOG.md is missing `## [Unreleased]` section".to_string())?;
    Ok(insert_new_release(
        &emptied,
        unreleased_end,
        &heading,
        &rendered,
    ))
}

/// Regenerate `## [Unreleased]` in `CHANGELOG.md` from `changelog.d/`.
/// Returns `Ok(true)` if `CHANGELOG.md` changed, `Ok(false)` if already current.
pub fn write_unreleased(root: &Path) -> Result<bool, String> {
    let (path, have, want) = read_and_render_unreleased(root)?;
    if have == want {
        return Ok(false);
    }
    fs::write(&path, &want).map_err(|e| format!("writing CHANGELOG.md: {e}"))?;
    Ok(true)
}

/// Verify `CHANGELOG.md`'s `## [Unreleased]` matches `changelog.d/`, failing
/// with the regeneration command if stale.
pub fn check_unreleased(root: &Path) -> Result<(), String> {
    let (_, have, want) = read_and_render_unreleased(root)?;
    if have == want {
        return Ok(());
    }
    let diff = crate::public_api::first_difference(&want, &have);
    Err(format!(
        "CHANGELOG.md `## [Unreleased]` is out of date ({diff}); run `cargo run -p xtask -- changelog`"
    ))
}

fn read_and_render_unreleased(root: &Path) -> Result<(PathBuf, String, String), String> {
    let fragments = load_fragments(root)?;
    let path = root.join("CHANGELOG.md");
    let have = fs::read_to_string(&path).map_err(|e| format!("reading CHANGELOG.md: {e}"))?;
    let want = render_unreleased(&have, &fragments)?;
    Ok((path, have, want))
}

fn append_to_existing_release(
    emptied: &str,
    body_start: usize,
    section_end: usize,
    rendered: &str,
) -> String {
    let existing = emptied[body_start..section_end].trim();
    let has_next_heading = section_end < emptied.len();
    let mut out = String::with_capacity(emptied.len() + rendered.len() + 16);
    out.push_str(&emptied[..body_start]);
    out.push('\n');
    if !existing.is_empty() {
        out.push_str(existing);
        out.push_str("\n\n");
    }
    out.push_str(rendered);
    if has_next_heading {
        out.push('\n');
    }
    out.push_str(&emptied[section_end..]);
    out
}

fn insert_new_release(
    emptied: &str,
    unreleased_end: usize,
    heading: &str,
    rendered: &str,
) -> String {
    let has_next_heading = unreleased_end < emptied.len();
    let mut out = String::with_capacity(emptied.len() + rendered.len() + heading.len() + 16);
    out.push_str(&emptied[..unreleased_end]);
    if !out.ends_with("\n\n") {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(heading);
    out.push_str("\n\n");
    out.push_str(rendered);
    if has_next_heading {
        out.push('\n');
    }
    out.push_str(&emptied[unreleased_end..]);
    out
}

/// Byte span `(body_start, section_end)` for a level-2 `## ...` heading:
/// `body_start` is the byte right after the heading's newline, and
/// `section_end` is the start of the next `## ` line (or EOF).
fn section_span(changelog: &str, heading: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    let mut body_start = None;
    for line in changelog.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some(start) = body_start {
            if trimmed.starts_with("## ") {
                return Some((start, offset));
            }
        } else if trimmed == heading || trimmed.starts_with(&format!("{heading} ")) {
            body_start = Some(offset + line.len());
        }
        offset += line.len();
    }
    body_start.map(|start| (start, changelog.len()))
}
