//! Read a crate's capability manifests (`capabilities/*.toml`, falling back to
//! the legacy single `capabilities.toml`): what the engine can do, which demo
//! shows it, and which tests prove it.
//!
//! Only the TOML subset the manifests need is understood, so `repo-rules` and
//! `xtask` stay dependency-free:
//!
//! ```toml
//! # comment
//! [[capability]]
//! name = "Ohm's law"
//! description = "Current, voltage and power through a single resistor."
//! demo = "demos/hello-circuit/#closed"
//! proves = [
//!   "tests/analysis::ohms_law_single_resistor",
//!   "mna::tests",
//! ]
//! ```
//!
//! A `proves` entry matches a test whose module is that path, any module
//! under it, or the single test with that full name. Integration tests live
//! under `tests/<file>` (e.g. `tests/analysis::ohms_law_single_resistor`).
//!
//! ## Model cards
//!
//! A passing test proves the engine matches a textbook answer, but not
//! *which* textbook idea it uses or where that idea stops being true. A
//! **model card** says so, in four more keys:
//!
//! ```toml
//! model = "Simple pendulum: a point mass on a massless, rigid rod."
//! assumptions = [
//!   "No air resistance or pivot friction.",
//!   { text = "The textbook period holds only for small swings.", breaks = "world_tests::pendulum_large_angle", watch = "demos/physics/#preset=pendulum&angle=90" },
//! ]
//! valid_range = "Any amplitude; time steps up to about 1/60 s."
//! references = [
//!   { title = "OpenStax University Physics, 15.4 Pendulums", url = "https://openstax.org/..." },
//! ]
//! ```
//!
//! Simulation crates (see [`needs_model_card`]) must give every capability
//! a `model`, at least one assumption and at least one reference.

pub use crate::capabilities_assumptions::{
    assumption_coverage_in_caps, dangling_breaks, dangling_watches, unmatched_breaks,
    watch_page_exists, Assumption,
};
pub use crate::capabilities_store::{
    has_manifest, load_crate, migrate_all, migrate_crate, slug_for_name, split_manifest_blocks,
};

/// One `[[capability]]` table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capability {
    pub name: String,
    pub description: String,
    /// A path relative to the site root, e.g. `demos/hello-circuit/#closed`.
    pub demo: Option<String>,
    pub proves: Vec<String>,
    /// The idealised picture of the world the engine computes, in one line.
    pub model: Option<String>,
    /// What the model leaves out, optionally naming a test that shows the
    /// assumption breaking (`breaks`) and a live demo link (`watch`).
    pub assumptions: Vec<Assumption>,
    /// The inputs over which the model's answers can be trusted.
    pub valid_range: Option<String>,
    /// Where a learner can read the physics behind the model.
    pub references: Vec<Reference>,
}

/// A citation: a textbook chapter, a primary source or a paper.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reference {
    pub title: String,
    /// A stable `https://` link.
    pub url: String,
}

/// A manifest line the reader could not understand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    pub line: usize,
    pub message: String,
}

/// Parse a whole manifest.
pub fn parse(text: &str) -> Result<Vec<Capability>, ManifestError> {
    let mut caps: Vec<Capability> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line_no = i + 1;
        let line = strip_comment(lines[i]).trim().to_string();
        i += 1;
        if line.is_empty() {
            continue;
        }
        if line == "[[capability]]" {
            caps.push(Capability::default());
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(err(
                line_no,
                format!("expected `key = value`, found `{line}`"),
            ));
        };
        let key = key.trim();
        let mut value = value.trim().to_string();
        // A multi-line array continues until its closing bracket.
        if value.starts_with('[') {
            while !value.trim_end().ends_with(']') && i < lines.len() {
                value.push(' ');
                value.push_str(strip_comment(lines[i]).trim());
                i += 1;
            }
        }
        let Some(cap) = caps.last_mut() else {
            return Err(err(
                line_no,
                "a key appeared before the first [[capability]]".into(),
            ));
        };
        match key {
            "name" => cap.name = string(&value).map_err(|m| err(line_no, m))?,
            "description" => cap.description = string(&value).map_err(|m| err(line_no, m))?,
            "demo" => cap.demo = Some(string(&value).map_err(|m| err(line_no, m))?),
            "proves" => cap.proves = array(&value).map_err(|m| err(line_no, m))?,
            "model" => cap.model = Some(string(&value).map_err(|m| err(line_no, m))?),
            "assumptions" => {
                cap.assumptions = crate::capabilities_assumptions::assumptions(&value)
                    .map_err(|m| err(line_no, m))?
            }
            "valid_range" => cap.valid_range = Some(string(&value).map_err(|m| err(line_no, m))?),
            "references" => cap.references = references(&value).map_err(|m| err(line_no, m))?,
            other => return Err(err(line_no, format!("unknown key `{other}`"))),
        }
    }
    if let Some(unnamed) = caps.iter().position(|c| c.name.is_empty()) {
        return Err(err(0, format!("capability #{} has no name", unnamed + 1)));
    }
    Ok(caps)
}

fn err(line: usize, message: String) -> ManifestError {
    ManifestError { line, message }
}

/// Drop a `#` comment that is not inside a string.
pub(crate) fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            '\\' if in_str => escaped = !escaped,
            '"' if !escaped => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    line
}

/// A basic `"..."` string with `\"`, `\\`, `\n` and `\t` escapes.
pub(crate) fn string(value: &str) -> Result<String, String> {
    let (s, rest) = take_string(value.trim())?;
    if !rest.trim().is_empty() {
        return Err(format!("unexpected text after string: `{}`", rest.trim()));
    }
    Ok(s)
}

pub(crate) fn take_string(value: &str) -> Result<(String, &str), String> {
    let body = value
        .strip_prefix('"')
        .ok_or_else(|| format!("expected a \"string\", found `{value}`"))?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &body[i + 1..])),
            '\\' => match chars.next().map(|(_, e)| e) {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                other => return Err(format!("unsupported escape `\\{}`", other.unwrap_or(' '))),
            },
            c => out.push(c),
        }
    }
    Err("unterminated string".into())
}

/// `["a", "b",]` → `vec!["a", "b"]`.
fn array(value: &str) -> Result<Vec<String>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("expected an [array], found `{value}`"))?;
    let mut items = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let (item, after) = take_string(rest)?;
        items.push(item);
        rest = after.trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    Ok(items)
}

/// `[{ title = "t", url = "https://u" }, ...]` → one [`Reference`] each.
/// Both keys are required and the URL must be a web link, so a typo can't
/// ship a citation nobody can follow.
fn references(value: &str) -> Result<Vec<Reference>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("expected an [array], found `{value}`"))?;
    let mut refs = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let mut table = rest
            .strip_prefix('{')
            .ok_or_else(|| format!("expected an inline {{ table }}, found `{rest}`"))?
            .trim_start();
        let mut r = Reference::default();
        loop {
            if let Some(after) = table.strip_prefix('}') {
                rest = after.trim_start();
                break;
            }
            let (key, after) = table.split_once('=').ok_or_else(|| {
                format!("expected `key = \"value\"` in reference, found `{table}`")
            })?;
            let (text, after) = take_string(after.trim_start())?;
            match key.trim() {
                "title" => r.title = text,
                "url" => r.url = text,
                other => return Err(format!("unknown reference key `{other}`")),
            }
            table = after.trim_start();
            table = table.strip_prefix(',').unwrap_or(table).trim_start();
            if table.is_empty() {
                return Err("unterminated reference { table }".into());
            }
        }
        if r.title.is_empty() {
            return Err("a reference has no title".into());
        }
        if !(r.url.starts_with("https://") || r.url.starts_with("http://")) {
            return Err(format!("reference `{}` needs an http(s) url", r.title));
        }
        refs.push(r);
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    Ok(refs)
}

/// Must this crate's capabilities carry model cards?
///
/// Every crate that computes how the world behaves does: a learner (or a
/// game built on the engine) needs to know which physics it is trusting.
/// Rendering, animation, plotting, maths utilities, puzzles and the
/// browser bridges only *present* a simulation, so cards are optional
/// there. New engine crates are covered by default.
pub fn needs_model_card(krate: &str) -> bool {
    const PRESENTATION: [&str; 11] = [
        "repo-rules",
        "simbiguity",
        "simbiguity-anim",
        "simbiguity-math",
        "simbiguity-plot",
        "simbiguity-props",
        "simbiguity-puzzle",
        "simbiguity-reference",
        "simbiguity-render",
        "simbiguity-texture",
        "xtask",
    ];
    let presents = ["-view", "-wasm", "-puzzle"]
        .iter()
        .any(|suffix| krate.ends_with(suffix));
    !presents && !PRESENTATION.contains(&krate)
}

/// The parts of a model card this capability is missing, e.g.
/// `["model", "references"]`. Empty means the card is complete.
pub fn missing_card_fields(cap: &Capability) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if cap.model.as_deref().map_or(true, |m| m.trim().is_empty()) {
        missing.push("model");
    }
    if cap.assumptions.is_empty() {
        missing.push("assumptions");
    }
    if cap.references.is_empty() {
        missing.push("references");
    }
    missing
}

/// One line per capability in `krate` that needs a model card and lacks
/// one: `simbiguity-physics › friction: missing model, references`.
pub fn model_card_gaps(krate: &str, caps: &[Capability]) -> Vec<String> {
    if !needs_model_card(krate) {
        return Vec::new();
    }
    caps.iter()
        .filter_map(|cap| {
            let missing = missing_card_fields(cap);
            (!missing.is_empty())
                .then(|| format!("{krate} › {}: missing {}", cap.name, missing.join(", ")))
        })
        .collect()
}

/// Does `pattern` (a `proves` entry) cover the test at `module::name`?
pub fn proves(pattern: &str, module: &str, name: &str) -> bool {
    let full = if module.is_empty() {
        name.to_string()
    } else {
        format!("{module}::{name}")
    };
    full == pattern || module == pattern || module.starts_with(&format!("{pattern}::"))
}

/// Every `#[test]` in a crate, found by reading its source rather than by
/// running it, as `(module, name)` pairs in the shape [`proves`] takes.
///
/// Unit tests come from the module tree under `src/lib.rs`, e.g.
/// `("sim::tests", "probe_ring_buffer_keeps_the_newest_samples_oldest_first")`.
/// Each integration-test file `tests/<file>.rs` is its own binary, so its
/// tests sit under the module `tests/<file>`, e.g.
/// `("tests/ac", "series_rlc_at_2f0")` — the same shape the status report
/// gives a `cargo test` result, so a `proves` entry matches the same tests
/// here as it does there.
pub fn source_tests(crate_dir: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut add = |prefix: &str, root: &str| {
        for t in crate::test_descriptions::scan(crate_dir, root) {
            let (module, name) = match t.path.rsplit_once("::") {
                Some((m, n)) => (m.to_string(), n.to_string()),
                None => (String::new(), t.path.clone()),
            };
            let module = match (prefix.is_empty(), module.is_empty()) {
                (true, _) => module,
                (false, true) => prefix.to_string(),
                (false, false) => format!("{prefix}::{module}"),
            };
            out.push((module, name));
        }
    };
    if crate_dir.join("src/lib.rs").exists() {
        add("", "src/lib.rs");
    }
    let mut files: Vec<String> = std::fs::read_dir(crate_dir.join("tests"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.ends_with(".rs"))
        .collect();
    files.sort();
    for file in files {
        let stem = file.trim_end_matches(".rs");
        add(&format!("tests/{stem}"), &format!("tests/{file}"));
    }
    out
}

/// Every dangling `proves` entry across all the crates under `crates_dir`,
/// one line each, e.g. ``simbiguity-physics › Resonance: `oscillator_tests::typo` ``.
///
/// Tests are found by reading source ([`source_tests`]), not by running
/// them, so this takes milliseconds: `cargo test` uses it to stop a stale
/// entry reaching main, and site-report uses it to fail before spending
/// minutes running every crate's tests. A manifest that does not parse is
/// an error.
pub fn dangling_proves(crates_dir: &std::path::Path) -> Result<Vec<String>, String> {
    let mut dirs: Vec<std::path::PathBuf> = std::fs::read_dir(crates_dir)
        .map_err(|e| format!("reading {}: {e}", crates_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        if !has_manifest(&dir) {
            continue;
        }
        let caps = load_crate(&dir)?;
        let krate = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        for (cap, pattern) in unmatched_proves(&caps, &source_tests(&dir)) {
            out.push(format!("{krate} › {cap}: `{pattern}`"));
        }
    }
    Ok(out)
}

/// The `proves` entries that match none of `tests`, as
/// `(capability name, pattern)` pairs in manifest order.
///
/// An entry like that is a broken promise on the status page: the
/// capability claims a test that does not exist (a typo, a renamed test, a
/// test moved into an inner `mod tests`, or a JavaScript file `cargo test`
/// never runs), so the page shows it as untested.
pub fn unmatched_proves(caps: &[Capability], tests: &[(String, String)]) -> Vec<(String, String)> {
    caps.iter()
        .flat_map(|cap| {
            cap.proves
                .iter()
                .filter(|pattern| !tests.iter().any(|(m, n)| proves(pattern, m, n)))
                .map(|pattern| (cap.name.clone(), pattern.clone()))
        })
        .collect()
}

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;
