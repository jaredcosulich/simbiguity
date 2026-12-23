//! Lightweight zero-dependency JavaScript tokenizer for `demo_preloads_scan`.
//!
//! Strips `//` and `/* … */` comments and skips regex literals and template
//! string bodies cleanly while yielding identifiers, string literals, and
//! single-character punctuation tokens.

/// Lexical token used by the lightweight ES module scanner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum JsToken {
    Ident(String),
    Str(String),
    Punct(char),
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_ident_continue(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}

fn regex_can_follow(prev: Option<&JsToken>) -> bool {
    match prev {
        None => true,
        Some(JsToken::Punct(c)) => matches!(
            c,
            '(' | '['
                | '{'
                | ','
                | ';'
                | ':'
                | '?'
                | '='
                | '!'
                | '&'
                | '|'
                | '^'
                | '~'
                | '+'
                | '-'
                | '*'
                | '%'
                | '<'
                | '>'
        ),
        Some(JsToken::Ident(kw)) => matches!(
            kw.as_str(),
            "return"
                | "throw"
                | "case"
                | "in"
                | "of"
                | "typeof"
                | "void"
                | "delete"
                | "await"
                | "yield"
                | "else"
                | "do"
        ),
        Some(JsToken::Str(_)) => false,
    }
}

/// Tokenizes JavaScript source into identifiers, string literals, and single
/// punctuation characters while stripping `//` and `/* … */` comments and
/// skipping template/regex bodies cleanly.
pub(crate) fn tokenize_js(src: &str) -> Vec<JsToken> {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'/' && regex_can_follow(tokens.last()) {
            i += 1;
            let mut in_class = false;
            while i < bytes.len() {
                match bytes[i] {
                    b'\\' => i = (i + 2).min(bytes.len()),
                    b'[' => {
                        in_class = true;
                        i += 1;
                    }
                    b']' => {
                        in_class = false;
                        i += 1;
                    }
                    b'/' if !in_class => {
                        i += 1;
                        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                            i += 1;
                        }
                        break;
                    }
                    b'\n' => break,
                    _ => i += 1,
                }
            }
            tokens.push(JsToken::Ident("/re/".into()));
            continue;
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            let mut val = String::new();
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && i + 1 < bytes.len() {
                    val.push(bytes[i + 1] as char);
                    i += 2;
                } else if c == quote {
                    i += 1;
                    break;
                } else {
                    val.push(c as char);
                    i += 1;
                }
            }
            tokens.push(JsToken::Str(val));
            continue;
        }
        if b == b'`' {
            i += 1;
            let mut depth = 0usize;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if c == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    depth += 1;
                    i += 2;
                } else if c == b'}' && depth > 0 {
                    depth -= 1;
                    i += 1;
                } else if c == b'`' && depth == 0 {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            tokens.push(JsToken::Str(String::new()));
            continue;
        }
        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            tokens.push(JsToken::Ident(src[start..i].to_string()));
            continue;
        }
        if b.is_ascii_digit() {
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            tokens.push(JsToken::Ident("0".into()));
            continue;
        }
        tokens.push(JsToken::Punct(b as char));
        i += 1;
    }
    tokens
}
