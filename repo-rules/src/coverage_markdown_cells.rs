//! Shared Markdown table cell parsers and line-count invariants for coverage
//! reports (`docs/coverage-report.md` and `docs/coverage-per-file.md`).

/// Parses a Markdown percentage cell such as `94.61%` into a finite `f64`
/// within `[0.0, 100.0]`.
pub(crate) fn parse_percent_cell(cell: &str, label: &str) -> Result<f64, String> {
    let trimmed = cell
        .trim()
        .strip_suffix('%')
        .ok_or_else(|| format!("missing '%' suffix for {label}: '{cell}'"))?;
    let val: f64 = trimmed
        .trim()
        .parse()
        .map_err(|e| format!("invalid percentage '{cell}' for {label}: {e}"))?;
    if !val.is_finite() || !(0.0..=100.0).contains(&val) {
        return Err(format!("percentage out of [0, 100] for {label}: {val}"));
    }
    Ok(val)
}

/// Parses an integer cell, stripping thousands-separator commas (e.g. `13,554`).
pub(crate) fn parse_usize_cell(cell: &str, label: &str) -> Result<usize, String> {
    let cleaned: String = cell.trim().chars().filter(|&c| c != ',').collect();
    cleaned
        .parse::<usize>()
        .map_err(|e| format!("invalid integer '{cell}' for {label}: {e}"))
}

/// Extracts the inner text of a single backtick-wrapped Markdown cell.
pub(crate) fn strip_backticks(cell: &str) -> Option<&str> {
    cell.trim().strip_prefix('`')?.strip_suffix('`')
}

/// Verifies that `hit_lines <= total_lines` and `total_lines - hit_lines == uncovered`.
pub(crate) fn check_uncovered_count(
    kind: &str,
    name: &str,
    hit_lines: usize,
    total_lines: usize,
    uncovered: usize,
) -> Result<(), String> {
    if hit_lines > total_lines || total_lines - hit_lines != uncovered {
        return Err(format!(
            "inconsistent uncovered count for {kind} '{name}': hit={hit_lines}, total={total_lines}, uncovered={uncovered}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse_percent_cell` accepts boundary and fractional percentages and
    /// rejects missing `%` suffixes, non-numeric text, NaN, and out-of-range values.
    #[test]
    fn parse_percent_cell_validates_format_and_bounds() {
        assert!((parse_percent_cell("0.00%", "zero").unwrap() - 0.0).abs() < 1e-12);
        assert!((parse_percent_cell(" 94.61% ", "typical").unwrap() - 94.61).abs() < 1e-12);
        assert!((parse_percent_cell("100%", "full").unwrap() - 100.0).abs() < 1e-12);

        assert!(parse_percent_cell("94.61", "no-pct")
            .unwrap_err()
            .contains("missing '%'"));
        assert!(parse_percent_cell("abc%", "bad")
            .unwrap_err()
            .contains("invalid percentage"));
        assert!(parse_percent_cell("-0.1%", "neg")
            .unwrap_err()
            .contains("out of [0, 100]"));
        assert!(parse_percent_cell("100.1%", "over")
            .unwrap_err()
            .contains("out of [0, 100]"));
        assert!(parse_percent_cell("NaN%", "nan")
            .unwrap_err()
            .contains("out of [0, 100]"));
    }

    /// `parse_usize_cell` strips thousands commas and surrounding whitespace and
    /// rejects empty, negative, or non-integer text.
    #[test]
    fn parse_usize_cell_strips_commas_and_rejects_invalid_integers() {
        assert_eq!(parse_usize_cell("0", "zero").unwrap(), 0);
        assert_eq!(parse_usize_cell(" 13,554 ", "commas").unwrap(), 13_554);
        assert_eq!(parse_usize_cell("321,503", "large").unwrap(), 321_503);

        assert!(parse_usize_cell("", "empty")
            .unwrap_err()
            .contains("invalid integer"));
        assert!(parse_usize_cell("-5", "neg")
            .unwrap_err()
            .contains("invalid integer"));
        assert!(parse_usize_cell("12.3", "float")
            .unwrap_err()
            .contains("invalid integer"));
    }

    /// `strip_backticks` returns the inner slice only when both ends are
    /// delimited by backticks, returning `None` for plain or half-quoted cells.
    #[test]
    fn strip_backticks_requires_matching_delimiters() {
        assert_eq!(
            strip_backticks("`xtask/src/main.rs`"),
            Some("xtask/src/main.rs")
        );
        assert_eq!(strip_backticks("  `repo-rules`  "), Some("repo-rules"));
        assert_eq!(strip_backticks("``"), Some(""));
        assert_eq!(strip_backticks("plain"), None);
        assert_eq!(strip_backticks("`unclosed"), None);
        assert_eq!(strip_backticks("unopened`"), None);
    }

    /// `check_uncovered_count` accepts exact arithmetic including zero totals
    /// and rejects mismatched uncovered counts or hits exceeding totals.
    #[test]
    fn check_uncovered_count_enforces_exact_difference() {
        assert!(check_uncovered_count("file", "a.rs", 0, 0, 0).is_ok());
        assert!(check_uncovered_count("file", "a.rs", 90, 100, 10).is_ok());
        assert!(check_uncovered_count("file", "a.rs", 100, 100, 0).is_ok());

        assert!(check_uncovered_count("file", "a.rs", 90, 100, 9)
            .unwrap_err()
            .contains("inconsistent uncovered count"));
        assert!(check_uncovered_count("file", "a.rs", 101, 100, 0)
            .unwrap_err()
            .contains("inconsistent uncovered count"));
    }
}
