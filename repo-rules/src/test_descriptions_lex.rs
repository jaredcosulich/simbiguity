//! Zero-dependency per-line Rust lexical scanner for [`crate::test_descriptions`].
//!
//! Tracks multi-line regular strings, raw strings (`r"..."`, `r#"..."#`,
//! `br#"..."#`, `cr#"..."#`), and nested block comments (`/* /* */ */`) across
//! source lines while accounting for `{` and `}` brace depth outside literals
//! and comments.

/// Multi-line lexical state carried across source lines by
/// [`crate::test_descriptions::scan_source`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LexState {
    #[default]
    Code,
    String,
    RawString(usize),
    BlockComment(usize),
}

/// Net `{` minus `}` on a line, ignoring string, raw-string, and char literals
/// as well as line and block comments.
#[cfg(test)]
fn brace_delta(line: &str) -> i32 {
    let mut state = LexState::Code;
    scan_line(line, &mut state)
}

/// Advances multi-line string, raw-string, and block-comment state across one
/// source line and returns the net `{` minus `}` brace delta in non-literal,
/// non-comment code on that line.
pub(crate) fn scan_line(line: &str, state: &mut LexState) -> i32 {
    let bytes = line.as_bytes();
    let mut delta = 0;
    let mut i = 0;
    while i < bytes.len() {
        match *state {
            LexState::RawString(hashes) => {
                if let Some(end) = find_raw_close(bytes, i, hashes) {
                    *state = LexState::Code;
                    i = end;
                } else {
                    return delta;
                }
            }
            LexState::String => {
                if bytes[i] == b'\\' {
                    if i + 1 < bytes.len() {
                        i += 2;
                    } else {
                        return delta;
                    }
                } else if bytes[i] == b'"' {
                    *state = LexState::Code;
                    i += 1;
                } else {
                    i += 1;
                }
            }
            LexState::BlockComment(depth) => {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    *state = LexState::BlockComment(depth + 1);
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    *state = if depth == 1 {
                        LexState::Code
                    } else {
                        LexState::BlockComment(depth - 1)
                    };
                    i += 2;
                } else {
                    i += 1;
                }
            }
            LexState::Code => {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
                    return delta;
                }
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    *state = LexState::BlockComment(1);
                    i += 2;
                    continue;
                }
                if let Some((hashes, next)) = raw_string_open(bytes, i) {
                    *state = LexState::RawString(hashes);
                    i = next;
                    continue;
                }
                if bytes[i] == b'"' {
                    *state = LexState::String;
                    i += 1;
                    continue;
                }
                if bytes[i] == b'\'' {
                    if let Some(end) = char_literal_end(line, i) {
                        i = end;
                        continue;
                    }
                }
                match bytes[i] {
                    b'{' => delta += 1,
                    b'}' => delta -= 1,
                    _ => {}
                }
                i += 1;
            }
        }
    }
    delta
}

/// If `bytes[r_idx..]` begins a Rust raw string (`r"..."`, `r#"..."#`,
/// `br#"..."#`, `cr#"..."#`), returns `(hash_count, byte_offset_after_quote)`.
fn raw_string_open(bytes: &[u8], r_idx: usize) -> Option<(usize, usize)> {
    if bytes.get(r_idx) != Some(&b'r') || !is_raw_prefix_start(bytes, r_idx) {
        return None;
    }
    let mut j = r_idx + 1;
    while j < bytes.len() && bytes[j] == b'#' {
        j += 1;
    }
    if bytes.get(j) == Some(&b'"') {
        Some((j - (r_idx + 1), j + 1))
    } else {
        None
    }
}

/// If `line[quote_idx..]` begins a Rust char or byte literal (e.g. `'{'`,
/// `'\''`, `'"'`, `'\u{7B}'`), returns the byte offset immediately after its
/// closing `'`. Lifetimes like `'a` return `None`.
fn char_literal_end(line: &str, quote_idx: usize) -> Option<usize> {
    let rest = &line[quote_idx + 1..];
    let mut chars = rest.chars();
    let first = chars.next()?;
    if first == '\\' {
        let _escaped = chars.next()?;
        let after_escaped = chars.as_str();
        let rel_close = after_escaped.find('\'')?;
        let middle = &after_escaped[..rel_close];
        if middle
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '_'))
        {
            let prefix_len = rest.len() - after_escaped.len();
            return Some(quote_idx + 1 + prefix_len + rel_close + 1);
        }
        return None;
    }
    if first != '\'' && chars.next() == Some('\'') {
        return Some(quote_idx + 1 + first.len_utf8() + 1);
    }
    None
}

fn is_raw_prefix_start(bytes: &[u8], r_idx: usize) -> bool {
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    if r_idx == 0 {
        return true;
    }
    let prev = bytes[r_idx - 1];
    if matches!(prev, b'b' | b'c') {
        return r_idx == 1 || !is_ident(bytes[r_idx - 2]);
    }
    !is_ident(prev)
}

fn find_raw_close(bytes: &[u8], start: usize, hashes: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'"'
            && i + 1 + hashes <= bytes.len()
            && bytes[i + 1..i + 1 + hashes].iter().all(|&b| b == b'#')
        {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    None
}

#[cfg(test)]
#[path = "test_descriptions_lex_tests.rs"]
mod tests;
