//! Model-card assumptions: mixed string/inline-table parsing and validation of
//! `breaks` test paths and `watch` demo links.

use std::path::{Path, PathBuf};

use crate::capabilities::{
    has_manifest, load_crate, proves, source_tests, take_string, Capability,
};

/// One model assumption, optionally paired with a `breaks` test that shows
/// where the assumption stops holding and a `watch` link to a live demo at
/// that edge.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Assumption {
    pub text: String,
    /// Rust test path (same matching rules as `proves`) showing the failure.
    pub breaks: Option<String>,
    /// Site-relative demo link (e.g. `demos/physics/#preset=pendulum&angle=90`).
    pub watch: Option<String>,
}

impl Assumption {
    /// A plain-text assumption with no `breaks` test or `watch` link.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            breaks: None,
            watch: None,
        }
    }
}

impl From<&str> for Assumption {
    fn from(text: &str) -> Self {
        Self::plain(text)
    }
}

impl From<String> for Assumption {
    fn from(text: String) -> Self {
        Self::plain(text)
    }
}

/// `["plain", { text = "t", breaks = "m::f", watch = "demos/x/#y" }, ...]`
/// → one [`Assumption`] each. Plain strings stay valid alongside inline
/// tables; inline tables require a non-empty `text` and reject unknown keys.
pub(crate) fn assumptions(value: &str) -> Result<Vec<Assumption>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("expected an [array], found `{value}`"))?;
    let mut items = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        if rest.starts_with('{') {
            let (item, after) = parse_assumption_table(rest)?;
            items.push(item);
            rest = after;
        } else {
            let (text, after) = take_string(rest)?;
            items.push(Assumption::plain(text));
            rest = after.trim_start();
        }
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    Ok(items)
}

fn parse_assumption_table(rest: &str) -> Result<(Assumption, &str), String> {
    let mut table = rest
        .strip_prefix('{')
        .ok_or_else(|| format!("expected an inline {{ table }}, found `{rest}`"))?
        .trim_start();
    let mut item = Assumption::default();
    let after_table;
    loop {
        if let Some(after) = table.strip_prefix('}') {
            after_table = after.trim_start();
            break;
        }
        let (key, after) = table
            .split_once('=')
            .ok_or_else(|| format!("expected `key = \"value\"` in assumption, found `{table}`"))?;
        let (val, after) = take_string(after.trim_start())?;
        match key.trim() {
            "text" => item.text = val,
            "breaks" => {
                if val.trim().is_empty() {
                    return Err("assumption `breaks` must not be empty".into());
                }
                item.breaks = Some(val);
            }
            "watch" => {
                if val.trim().is_empty() {
                    return Err("assumption `watch` must not be empty".into());
                }
                item.watch = Some(val);
            }
            other => return Err(format!("unknown assumption key `{other}`")),
        }
        table = after.trim_start();
        table = table.strip_prefix(',').unwrap_or(table).trim_start();
        if table.is_empty() {
            return Err("unterminated assumption { table }".into());
        }
    }
    if item.text.trim().is_empty() {
        return Err("an assumption table has no text".into());
    }
    Ok((item, after_table))
}

/// The assumption `breaks` entries that match none of `tests`, as
/// `(capability name, pattern)` pairs in manifest order.
pub fn unmatched_breaks(caps: &[Capability], tests: &[(String, String)]) -> Vec<(String, String)> {
    caps.iter()
        .flat_map(|cap| {
            cap.assumptions
                .iter()
                .filter_map(|a| a.breaks.as_ref())
                .filter(|pattern| !tests.iter().any(|(m, n)| proves(pattern, m, n)))
                .map(|pattern| (cap.name.clone(), pattern.clone()))
        })
        .collect()
}

/// Every dangling assumption `breaks` entry across all crates under
/// `crates_dir`, one line each, e.g.
/// ``simbiguity-physics › springs and rods: `world_tests::typo` ``.
pub fn dangling_breaks(crates_dir: &Path) -> Result<Vec<String>, String> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(crates_dir)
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
        for (cap, pattern) in unmatched_breaks(&caps, &source_tests(&dir)) {
            out.push(format!("{krate} › {cap}: `{pattern}`"));
        }
    }
    Ok(out)
}

/// Does a `watch` link (e.g. `demos/physics/#preset=pendulum&angle=90`) point
/// to an existing page under `site_dir`?
pub fn watch_page_exists(site_dir: &Path, watch: &str) -> bool {
    let before_hash = watch.split('#').next().unwrap_or("");
    let before_query = before_hash.split('?').next().unwrap_or("");
    let rel = before_query.trim_start_matches('/');
    if rel.is_empty() || rel.split('/').any(|seg| seg == "..") {
        return false;
    }
    let path = site_dir.join(rel);
    if rel.ends_with('/') {
        path.join("index.html").is_file()
    } else {
        path.is_file() || path.join("index.html").is_file()
    }
}

/// Every assumption `watch` link across all crates under `crates_dir` whose
/// target page does not exist under `site_dir`.
pub fn dangling_watches(crates_dir: &Path, site_dir: &Path) -> Result<Vec<String>, String> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(crates_dir)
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
        for cap in &caps {
            for a in &cap.assumptions {
                if let Some(watch) = &a.watch {
                    if !watch_page_exists(site_dir, watch) {
                        out.push(format!("{krate} › {}: `{watch}`", cap.name));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Counts `(with_breaks, total)` assumptions across `caps`.
pub fn assumption_coverage_in_caps(caps: &[Capability]) -> (usize, usize) {
    let mut with_breaks = 0;
    let mut total = 0;
    for cap in caps {
        for a in &cap.assumptions {
            total += 1;
            if a.breaks.is_some() {
                with_breaks += 1;
            }
        }
    }
    (with_breaks, total)
}
