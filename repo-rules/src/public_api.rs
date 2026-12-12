//! The public-API listing: every crate's public surface as a plain text
//! file under `api/`, committed and checked by a test.
//!
//! ```text
//! cargo run -p xtask -- public-api          # rewrite api/*.txt
//! ```
//!
//! **Why.** An outside program (a game, a lesson) depends on simbiguity by
//! git tag. If a change renames a function or adds an enum variant, that
//! program breaks on its next update. The listing makes such a change
//! *visible in review*: the diff of `api/simbiguity-physics.txt` shows
//! exactly which public names moved, and the changelog must say so.
//!
//! **How.** simbiguity has no outside dependencies, so there is no Rust
//! parser to lean on. This module reads the source text instead and keeps a
//! small stack of the blocks it is inside (a module, an `impl`, a `pub
//! enum`, a function body). It records:
//!
//! - every `pub` item outside a function body (functions, types, traits,
//!   consts, statics, modules, re-exports, struct fields), labelled with the
//!   `impl`, trait or module it sits in;
//! - every variant of a `pub enum` and every method of a `pub trait`, which
//!   are public without saying `pub`.
//!
//! Signatures are written on one line, from the item's start to its `{` or
//! `;`. Test code (`#[cfg(test)]` items and `*_tests.rs` files) is skipped.
//! It is a reader of well-formatted code, not a compiler: `cargo fmt` style
//! is assumed, and the listing only has to be *stable* so a diff means a
//! real change.

use std::fs;
use std::path::{Path, PathBuf};

/// The kind of block the scanner is inside.
#[derive(Debug, Clone, PartialEq)]
enum Block {
    /// A module, `impl` or other block whose `pub` items are listed. The
    /// label (e.g. `impl World`) prefixes each item found in it.
    Listed(String),
    /// A `pub enum`: its variants are public.
    Enum(String),
    /// A `pub trait`: its methods are public.
    Trait(String),
    /// A function body, a private type, or test code: nothing in here is
    /// part of the public surface.
    Hidden,
}

/// The public surface of one crate, one item per line, in source order
/// within each file and files in path order.
pub fn listing(crate_dir: &Path) -> Result<String, String> {
    let src = crate_dir.join("src");
    let mut files = Vec::new();
    collect_rs(&src, &mut files)?;
    files.sort();
    let mut out = String::new();
    for file in files {
        let name = file
            .strip_prefix(&src)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_file(&name) {
            continue;
        }
        let text = fs::read_to_string(&file).map_err(|e| format!("reading {name}: {e}"))?;
        for item in scan(&text) {
            out.push_str(&name);
            out.push_str(": ");
            out.push_str(&item);
            out.push('\n');
        }
    }
    Ok(out)
}

/// Whether a path under `src/` holds only test code (`*_tests.rs` or a
/// `tests.rs` module), which is never part of the public surface.
pub fn is_test_file(name: &str) -> bool {
    name.ends_with("_tests.rs") || name == "tests.rs" || name.ends_with("/tests.rs")
}

/// Every `.rs` file under `dir`, recursively.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect_rs(&path, out)?;
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The public items in one file's source text.
pub fn scan(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<Block> = Vec::new();
    let mut skip_next_item = false;
    let mut pending: Option<String> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        // Join a multi-line signature until its `{` or `;`.
        let continuing = pending.is_some();
        let line = join_pending(pending.take(), line);
        let hidden = stack.contains(&Block::Hidden);
        if !hidden && line.starts_with("#[cfg(test)]") {
            skip_next_item = true;
            continue;
        }
        if line.starts_with("#[") || line.starts_with("#![") {
            continue;
        }
        let opens = count(&line, '{');
        let closes = count(&line, '}');
        let ends_item = line.ends_with('{') || line.ends_with(';') || line.ends_with('}');
        let open_use =
            (line.starts_with("pub use ") || line.starts_with("use ")) && !line.ends_with(';');
        let starts = continuing || (starts_item(&line) && !line.ends_with(','));
        if !hidden && (open_use || (!ends_item && starts)) {
            pending = Some(line);
            continue;
        }
        if !hidden && !skip_next_item {
            if let Some(item) = public_item(&line, stack.last()) {
                out.push(item);
            }
        }
        // Push one block per net opening brace, pop one per net close.
        let net = opens as i64 - closes as i64;
        if net > 0 {
            let block = if hidden || skip_next_item {
                Block::Hidden
            } else {
                block_for(&line, stack.last())
            };
            stack.push(block);
            for _ in 1..net {
                stack.push(Block::Hidden);
            }
        } else {
            for _ in 0..(-net) {
                stack.pop();
            }
        }
        if skip_next_item && (net > 0 || line.ends_with(';')) {
            skip_next_item = false;
        }
    }
    out
}

/// `line` appended to the unfinished signature `pending` (with one space
/// between), or `line` alone when no signature is open.
fn join_pending(pending: Option<String>, line: String) -> String {
    match pending {
        Some(mut head) => {
            head.push(' ');
            head.push_str(&line);
            head
        }
        None => line,
    }
}

/// The line with any `//` comment removed. A `//` inside a string literal
/// (a URL) also cuts the line, which only ever drops balanced text from
/// a function body, so the block stack is unaffected.
fn strip_comment(line: &str) -> &str {
    match line.find("//") {
        Some(i) => &line[..i],
        None => line,
    }
}

fn count(line: &str, c: char) -> usize {
    // Braces inside string or char literals ("{", '}') do not open or close Rust blocks.
    let mut n = 0;
    let mut in_str = false;
    let mut escape = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
            continue;
        }
        if ch == '\'' {
            let mut look = chars.clone();
            match (look.next(), look.next(), look.next()) {
                (Some('\\'), Some(_), Some('\'')) => {
                    chars.next();
                    chars.next();
                    chars.next();
                    continue;
                }
                (Some(_), Some('\''), _) => {
                    chars.next();
                    chars.next();
                    continue;
                }
                _ => {}
            }
        }
        if ch == c {
            n += 1;
        }
    }
    n
}

/// Whether the line starts an item whose signature may continue below.
fn starts_item(line: &str) -> bool {
    let l = line.trim_start_matches("pub ");
    [
        "fn ",
        "const fn ",
        "unsafe fn ",
        "extern ",
        "unsafe extern ",
        "struct ",
        "enum ",
        "trait ",
        "impl",
        "type ",
        "use ",
    ]
    .iter()
    .any(|p| l.starts_with(p))
        && !line.starts_with("pub(")
}

/// The block a line opening a brace starts.
fn block_for(line: &str, parent: Option<&Block>) -> Block {
    let in_trait = matches!(parent, Some(Block::Trait(_)));
    if line.starts_with("pub enum ") {
        return Block::Enum(name_after(line, "pub enum "));
    }
    if line.starts_with("pub trait ") || line.starts_with("pub unsafe trait ") {
        return Block::Trait(name_after(line, "trait "));
    }
    if line.starts_with("pub mod ") {
        return Block::Listed(format!("mod {}", name_after(line, "pub mod ")));
    }
    if line.starts_with("impl") {
        return Block::Listed(signature(line));
    }
    if line.starts_with("pub struct ") {
        return Block::Listed(format!("struct {}", name_after(line, "pub struct ")));
    }
    if in_trait || is_fn(line) {
        return Block::Hidden;
    }
    if line.starts_with("mod ") {
        // A private module: its items are not reachable from outside unless
        // re-exported, and re-exports are listed where they happen.
        return Block::Hidden;
    }
    Block::Hidden
}

fn is_fn(line: &str) -> bool {
    line.contains("fn ")
        && (line.starts_with("fn ")
            || line.starts_with("pub ")
            || line.starts_with("const ")
            || line.starts_with("unsafe ")
            || line.starts_with("extern ")
            || line.starts_with("async "))
}

/// The identifier right after `prefix`.
fn name_after(line: &str, prefix: &str) -> String {
    let rest = match line.find(prefix) {
        Some(i) => &line[i + prefix.len()..],
        None => line,
    };
    identifier(rest)
}

/// The Rust identifier `text` starts with (letters, digits, `_`), or an
/// empty string if it starts with anything else.
pub fn identifier(text: &str) -> String {
    text.chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect()
}

/// The line up to (not including) its body or terminator, whitespace
/// collapsed.
fn signature(line: &str) -> String {
    let end = line
        .find(" {")
        .or_else(|| line.find('{'))
        .unwrap_or(line.len());
    let sig = line[..end].trim_end_matches(';').trim();
    sig.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(", )", ")")
        .replace(",)", ")")
        .replace("< ", "<")
        .replace(", >", ">")
}

/// The listing line for `line` in the block `parent`, if it is public.
fn public_item(line: &str, parent: Option<&Block>) -> Option<String> {
    let label = |item: String| match parent {
        Some(Block::Listed(l)) | Some(Block::Enum(l)) | Some(Block::Trait(l)) => {
            format!("{l} :: {item}")
        }
        _ => item,
    };
    match parent {
        Some(Block::Enum(_)) => {
            let first = line.chars().next()?;
            if first.is_uppercase() {
                let variant = signature(line);
                return Some(label(variant.trim_end_matches(',').to_string()));
            }
            None
        }
        Some(Block::Trait(_)) => {
            if line.starts_with("fn ") || line.starts_with("type ") || line.starts_with("const ") {
                return Some(label(signature(line)));
            }
            None
        }
        _ => {
            if line.starts_with("pub use ") {
                return Some(label(tidy_use(line)));
            }
            if line.starts_with("pub ") && !line.starts_with("pub(") {
                return Some(label(signature(line).trim_end_matches(',').to_string()));
            }
            None
        }
    }
}

/// A `pub use` re-export on one line with its whole braced list kept (the
/// names are the point), whitespace collapsed and the `;` dropped.
pub fn tidy_use(line: &str) -> String {
    let joined = line.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .trim_end_matches(';')
        .replace("{ ", "{")
        .replace(", }", "}")
        .replace(" }", "}")
}

/// Where the listings live: `api/<crate>.txt` at the repo root.
pub fn api_dir(root: &Path) -> PathBuf {
    root.join("api")
}

/// A crate's name: its directory's name under `crates/`.
pub fn crate_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What `api/<name>.txt` should hold for the crate at `dir` right now:
/// the header, then the listing read from its source.
pub fn expected_listing(name: &str, dir: &Path) -> Result<String, String> {
    Ok(header(name) + &listing(dir)?)
}

/// The first line where the listing the source gives (`want`) and the
/// committed one (`have`) disagree, phrased for a test failure.
pub fn first_difference(want: &str, have: &str) -> String {
    want.lines()
        .zip(have.lines())
        .find(|(w, h)| w != h)
        .map(|(w, h)| format!("source has `{w}`, listing has `{h}`"))
        .unwrap_or_else(|| "one listing is longer than the other".to_string())
}

/// The header each listing starts with, so a reader landing on the file
/// knows what it is and how to update it.
pub fn header(name: &str) -> String {
    format!(
        "# The public API of {name}, one item per line.\n\
         # Generated by `cargo run -p xtask -- public-api`; checked by\n\
         # `public_api_listing_matches`. A change here is a change outside\n\
         # programs can see: note it in CHANGELOG.md.\n"
    )
}

/// `public-api`: rewrites `api/*.txt` from the current source.
pub fn write_all(root: &Path) -> Result<(), String> {
    let dir = api_dir(root);
    fs::create_dir_all(&dir).map_err(|e| format!("creating api/: {e}"))?;
    let mut written = 0;
    for path in crate::crate_dirs(root)? {
        let name = crate_name(&path);
        let text = expected_listing(&name, &path)?;
        let file = dir.join(format!("{name}.txt"));
        let old = fs::read_to_string(&file).unwrap_or_default();
        if old != text {
            fs::write(&file, &text).map_err(|e| format!("writing {}: {e}", file.display()))?;
            eprintln!("public-api: updated api/{name}.txt");
            written += 1;
        }
    }
    eprintln!("public-api: {written} listing(s) changed");
    Ok(())
}

/// Every crate whose committed listing differs from its source, with the
/// first differing line, so the test can say exactly what changed.
pub fn differences(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for path in crate::crate_dirs(root)? {
        let name = crate_name(&path);
        let want = expected_listing(&name, &path)?;
        let file = api_dir(root).join(format!("{name}.txt"));
        let Ok(have) = fs::read_to_string(&file) else {
            out.push(format!("api/{name}.txt is missing"));
            continue;
        };
        if have != want {
            let first = first_difference(&want, &have);
            out.push(format!("api/{name}.txt is out of date: {first}"));
        }
    }
    Ok(out)
}
