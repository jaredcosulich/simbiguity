//! Lightweight HTML and ES-module source scanners used by `demo_preloads`.
//!
//! Zero external dependencies: strips comments, regexes, and template bodies
//! cleanly while extracting static `import`/`export ... from` specifiers,
//! eager `new URL("…wasm", import.meta.url)` references, identifier mentions,
//! and WebGL2 shader filenames from `PROGRAMS`.

use std::collections::BTreeSet;

use crate::demo_preloads::{BEGIN_MARKER, END_MARKER};
use crate::demo_preloads_lex::{tokenize_js, JsToken};

/// Strips any existing generated preload block from an HTML string so scanning
/// for the demo's entry `<script type="module" src="…">` is idempotent.
fn strip_preload_block(html: &str) -> String {
    if let (Some(start), Some(end_rel)) = (html.find(BEGIN_MARKER), html.find(END_MARKER)) {
        if end_rel >= start {
            let end = end_rel + END_MARKER.len();
            let mut out = String::with_capacity(html.len() - (end - start));
            out.push_str(&html[..start]);
            out.push_str(&html[end..]);
            return out;
        }
    }
    html.to_string()
}

/// Extracts an HTML attribute value (`name="value"` or `name='value'`) from a tag slice.
fn html_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let name_bytes = name.as_bytes();
    let mut i = 0;
    while i + name_bytes.len() < bytes.len() {
        let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if prev_ok && bytes[i..].starts_with(name_bytes) {
            let mut j = i + name_bytes.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    let start = j + 1;
                    if let Some(rel_end) = tag.as_bytes()[start..].iter().position(|&b| b == quote)
                    {
                        return Some(tag[start..start + rel_end].to_string());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Finds the demo's entry `<script type="module" src="…">` attribute in `html`.
pub fn parse_entry_script(html: &str) -> Option<String> {
    let cleaned = strip_preload_block(html);
    let lower = cleaned.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<script") {
        let tag_start = pos + rel;
        let Some(rel_end) = cleaned[tag_start..].find('>') else {
            break;
        };
        let tag = &cleaned[tag_start..=tag_start + rel_end];
        if html_attr(tag, "type").as_deref() == Some("module") {
            if let Some(src) = html_attr(tag, "src") {
                return Some(src);
            }
        }
        pos = tag_start + rel_end + 1;
    }
    None
}

/// Extracts static `import … from "…"`, side-effect `import "…"`, and
/// `export … from "…"` module specifiers from JavaScript source.
/// Dynamic `import(…)` calls are intentionally ignored.
pub fn extract_static_imports(src: &str) -> Vec<String> {
    let tokens = tokenize_js(src);
    let mut specs = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        let prev_is_dot = i > 0 && tokens[i - 1] == JsToken::Punct('.');
        match &tokens[i] {
            JsToken::Ident(kw) if kw == "import" && !prev_is_dot => {
                match tokens.get(i + 1) {
                    Some(JsToken::Punct('(')) | Some(JsToken::Punct('.')) => {
                        i += 1;
                        continue;
                    }
                    Some(JsToken::Str(s)) => {
                        specs.push(s.clone());
                        i += 2;
                        continue;
                    }
                    _ => {}
                }
                let mut j = i + 1;
                while j < tokens.len() {
                    if tokens[j] == JsToken::Punct(';') {
                        break;
                    }
                    if matches!(&tokens[j], JsToken::Ident(w) if w == "from") {
                        if let Some(JsToken::Str(s)) = tokens.get(j + 1) {
                            specs.push(s.clone());
                            j += 2;
                        }
                        break;
                    }
                    j += 1;
                }
                i = j;
            }
            JsToken::Ident(kw) if kw == "export" && !prev_is_dot => match tokens.get(i + 1) {
                Some(JsToken::Punct('*')) => {
                    let mut j = i + 2;
                    while j < tokens.len() && tokens[j] != JsToken::Punct(';') {
                        if matches!(&tokens[j], JsToken::Ident(w) if w == "from") {
                            if let Some(JsToken::Str(s)) = tokens.get(j + 1) {
                                specs.push(s.clone());
                                j += 2;
                            }
                            break;
                        }
                        j += 1;
                    }
                    i = j;
                }
                Some(JsToken::Punct('{')) => {
                    let mut j = i + 2;
                    while j < tokens.len() && tokens[j] != JsToken::Punct('}') {
                        j += 1;
                    }
                    if matches!(tokens.get(j + 1), Some(JsToken::Ident(w)) if w == "from") {
                        if let Some(JsToken::Str(s)) = tokens.get(j + 2) {
                            specs.push(s.clone());
                            j += 3;
                        }
                    }
                    i = j + 1;
                }
                _ => i += 1,
            },
            _ => i += 1,
        }
    }
    specs
}

/// Extracts every eager scalar `.wasm` relative path referenced via
/// `new URL("…wasm", import.meta.url)` in JavaScript source, skipping any
/// occurrence marked with `// preload:lazy` on the same or immediately preceding line.
pub fn extract_wasm_urls(src: &str) -> Vec<String> {
    let mut filtered_lines = Vec::new();
    let mut skip_next = false;
    for line in src.lines() {
        let is_lazy = line.contains("preload:lazy");
        if is_lazy {
            skip_next = !line.contains(".wasm");
            continue;
        }
        if skip_next {
            skip_next = false;
            if line.contains(".wasm") {
                continue;
            }
        }
        filtered_lines.push(line);
    }
    let filtered = filtered_lines.join("\n");
    let tokens = tokenize_js(&filtered);
    let mut urls = Vec::new();
    let mut i = 0;

    while i + 9 < tokens.len() {
        let is_new_url = matches!(&tokens[i], JsToken::Ident(w) if w == "new")
            && matches!(&tokens[i + 1], JsToken::Ident(w) if w == "URL")
            && tokens[i + 2] == JsToken::Punct('(')
            && tokens[i + 4] == JsToken::Punct(',')
            && matches!(&tokens[i + 5], JsToken::Ident(w) if w == "import")
            && tokens[i + 6] == JsToken::Punct('.')
            && matches!(&tokens[i + 7], JsToken::Ident(w) if w == "meta")
            && tokens[i + 8] == JsToken::Punct('.')
            && matches!(&tokens[i + 9], JsToken::Ident(w) if w == "url");
        if is_new_url {
            if let JsToken::Str(s) = &tokens[i + 3] {
                if s.ends_with(".wasm") {
                    urls.push(s.clone());
                }
            }
            i += 10;
            continue;
        }
        i += 1;
    }
    urls
}

/// Returns whether the tokenized JS source contains identifier `needle`.
pub(crate) fn source_mentions_ident(src: &str, needle: &str) -> bool {
    tokenize_js(src)
        .iter()
        .any(|t| matches!(t, JsToken::Ident(name) if name == needle))
}

/// Parses unique shader filenames from `PROGRAMS` in `site/js/webgl2-executor.js`.
pub fn parse_webgl2_shaders(executor_src: &str) -> Vec<String> {
    let Some(start) = executor_src.find("export const PROGRAMS") else {
        return Vec::new();
    };
    let slice = &executor_src[start..];
    let Some(open) = slice.find('[') else {
        return Vec::new();
    };
    let body = &slice[open..];
    let mut depth = 0usize;
    let mut end = body.len();
    for (idx, b) in body.bytes().enumerate() {
        match b {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end = idx + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for tok in tokenize_js(&body[..end]) {
        if let JsToken::Str(s) = tok {
            if (s.ends_with(".vert") || s.ends_with(".frag")) && seen.insert(s.clone()) {
                out.push(s);
            }
        }
    }
    out
}
