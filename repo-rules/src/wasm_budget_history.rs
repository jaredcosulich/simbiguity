//! Helpers for verifying recorded WASM size reduction comment trails in
//! `site/pkg-budget/*.txt` and auditing reduction tests for leftover live
//! binary baseline comparisons.

/// Extracts the recorded `measured <N> bytes` (or `measured <N> B`) byte count
/// from a `# reason:` comment line in `budget_src` that contains `needle`.
pub fn extract_recorded_measured_bytes(budget_src: &str, needle: &str) -> Result<u64, String> {
    for raw_line in budget_src.lines() {
        let trimmed = raw_line.trim();
        if !trimmed.starts_with('#') || !trimmed.contains(needle) {
            continue;
        }
        let Some(idx) = trimmed.find("measured ") else {
            continue;
        };
        let rest = &trimmed[idx + "measured ".len()..];
        let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len == 0 {
            continue;
        }
        let after = rest[digits_len..].trim_start();
        if after.starts_with("bytes") || after.starts_with('B') {
            return rest[..digits_len]
                .parse::<u64>()
                .map_err(|_| format!("Invalid recorded byte count in comment line: {trimmed}"));
        }
    }
    Err(format!(
        "Budget comment trail is missing recorded 'measured <bytes>' line matching '{needle}'"
    ))
}

/// Counts non-comment lines inside `fn <fn_name>(...) { ... }` in `src` that
/// inspect live built WASM artifacts under `site/pkg/` (via `site/pkg`,
/// `fs::metadata`, or `read_actual_wasm_bytes`). Returns `usize::MAX` if the
/// function header is not found.
pub fn count_live_binary_checks_in_fn(src: &str, fn_name: &str) -> usize {
    let header = format!("fn {fn_name}(");
    let Some(start) = src.find(&header) else {
        return usize::MAX;
    };
    let tail = &src[start..];
    let Some(open_rel) = tail.find('{') else {
        return usize::MAX;
    };

    let body_from_brace = &tail[open_rel..];
    let mut depth = 0usize;
    let mut end_rel = body_from_brace.len();
    for (idx, ch) in body_from_brace.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end_rel = idx;
                    break;
                }
            }
            _ => {}
        }
    }

    body_from_brace[..end_rel]
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter(|line| {
            line.contains("site/pkg/")
                || line.contains("site/pkg\"")
                || line.contains("fs::metadata")
                || line.contains("read_actual_wasm_bytes")
        })
        .count()
}
