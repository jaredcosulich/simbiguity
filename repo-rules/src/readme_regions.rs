//! Shared marker-bounded region extraction and replacement for generated
//! sections of `README.md` (Demos list and Crates tables).

/// Return the slice of `readme` strictly between the line containing
/// `start_marker` and the line containing `end_marker` (matched as full
/// trimmed lines).
pub(crate) fn extract_marked_region<'a>(
    readme: &'a str,
    start_marker: &str,
    end_marker: &str,
) -> Result<&'a str, String> {
    let (after_start, end_pos) = marked_region_bounds(readme, start_marker, end_marker)?;
    Ok(&readme[after_start..end_pos])
}

/// Rewrite only the region of `readme` between `start_marker` and `end_marker`
/// (matched as full trimmed lines), leaving every surrounding line untouched.
pub(crate) fn replace_marked_region(
    readme: &str,
    start_marker: &str,
    end_marker: &str,
    replacement: &str,
) -> Result<String, String> {
    let (after_start, end_pos) = marked_region_bounds(readme, start_marker, end_marker)?;
    let mut out = String::with_capacity(readme.len() + replacement.len());
    out.push_str(&readme[..after_start]);
    out.push_str(replacement);
    out.push_str(&readme[end_pos..]);
    Ok(out)
}

fn marked_region_bounds(
    readme: &str,
    start_marker: &str,
    end_marker: &str,
) -> Result<(usize, usize), String> {
    let start_pos = find_marker_line(readme, start_marker)
        .ok_or_else(|| format!("README.md is missing `{start_marker}` marker"))?;
    let after_start = line_end_after(readme, start_pos);
    let end_pos = find_marker_line(&readme[after_start..], end_marker)
        .map(|rel| after_start + rel)
        .ok_or_else(|| {
            format!("README.md is missing `{end_marker}` marker after `{start_marker}`")
        })?;
    Ok((after_start, end_pos))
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
