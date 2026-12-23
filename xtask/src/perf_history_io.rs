//! Compact JSONL serialization, parsing, index management, and release-promotion
//! helpers for `site/status/history/`.

use std::fs;
use std::path::Path;

use repo_rules::json::{self, Json};

/// History directory relative to the repository root.
pub const HISTORY_DIR_REL: &str = "site/status/history";

/// One regressed metric axis recorded in a [`PerfLine`]'s `"r"` array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Axis {
    /// Load time (`"l"`).
    Load,
    /// Interaction frame p95 (`"p"`).
    P95,
    /// Realism FLIP error (`"f"`).
    Flip,
}

impl Axis {
    /// Compact single-letter JSON key for this axis.
    pub fn as_code(self) -> &'static str {
        match self {
            Axis::Load => "l",
            Axis::P95 => "p",
            Axis::Flip => "f",
        }
    }

    /// Parse a compact axis code (`"l"`, `"p"`, or `"f"`).
    pub fn from_code(code: &str) -> Result<Self, String> {
        match code {
            "l" => Ok(Axis::Load),
            "p" => Ok(Axis::P95),
            "f" => Ok(Axis::Flip),
            other => Err(format!("unknown perf-history regression axis `{other}`")),
        }
    }
}

/// Line 1 of a `site/status/history/<release>.jsonl` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerfHeader {
    pub release: String,
    pub commit: String,
    pub at: String,
    pub adapter: String,
    pub viewport: String,
    pub runs: u32,
    pub backfilled: bool,
}

impl PerfHeader {
    /// Serialize this header as a single compact JSONL line (without trailing newline).
    pub fn to_json_line(&self) -> String {
        let mut out = String::with_capacity(144);
        out.push_str("{\"release\":");
        push_json_str(&mut out, &self.release);
        out.push_str(",\"commit\":");
        push_json_str(&mut out, &self.commit);
        out.push_str(",\"at\":");
        push_json_str(&mut out, &self.at);
        out.push_str(",\"adapter\":");
        push_json_str(&mut out, &self.adapter);
        out.push_str(",\"viewport\":");
        push_json_str(&mut out, &self.viewport);
        out.push_str(",\"runs\":");
        out.push_str(&self.runs.to_string());
        if self.backfilled {
            out.push_str(",\"backfilled\":true");
        }
        out.push('}');
        out
    }

    /// Parse line 1 of a history JSONL file into a [`PerfHeader`].
    pub fn from_json_line(line: &str) -> Result<Self, String> {
        let val = json::parse(line).map_err(|e| format!("header JSON: {e}"))?;
        let release = required_str(&val, "release")?;
        let commit = required_str(&val, "commit")?;
        let at = required_str(&val, "at")?;
        let adapter = required_str(&val, "adapter")?;
        let viewport = required_str(&val, "viewport")?;
        let runs_usize = val
            .get("runs")
            .and_then(Json::as_usize)
            .ok_or_else(|| "header missing non-negative integer `runs`".to_string())?;
        let runs = u32::try_from(runs_usize).map_err(|_| "header `runs` overflows u32")?;
        let backfilled = match val.get("backfilled") {
            None | Some(Json::Null) => false,
            Some(Json::Bool(b)) => *b,
            Some(_) => return Err("header `backfilled` must be boolean".into()),
        };
        Ok(Self {
            release,
            commit,
            at,
            adapter,
            viewport,
            runs,
            backfilled,
        })
    }
}

/// One demo's recorded measurements in a `site/status/history/<release>.jsonl` file.
#[derive(Debug, Clone, PartialEq)]
pub struct PerfLine {
    pub demo: String,
    pub load_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub flip: Option<f64>,
    pub regressions: Vec<Axis>,
}

impl PerfLine {
    /// Serialize this demo record as a single compact JSONL line (without trailing newline).
    pub fn to_json_line(&self) -> String {
        let mut out = String::with_capacity(64);
        out.push_str("{\"d\":");
        push_json_str(&mut out, &self.demo);
        out.push_str(",\"l\":");
        push_opt_num(&mut out, self.load_ms, 1);
        out.push_str(",\"p\":");
        push_opt_num(&mut out, self.p95_ms, 1);
        out.push_str(",\"f\":");
        push_opt_num(&mut out, self.flip, 3);
        if !self.regressions.is_empty() {
            out.push_str(",\"r\":[");
            for (i, axis) in self.regressions.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                push_json_str(&mut out, axis.as_code());
            }
            out.push(']');
        }
        out.push('}');
        out
    }

    /// Parse one demo line from a history JSONL file into a [`PerfLine`].
    pub fn from_json_line(line: &str) -> Result<Self, String> {
        let val = json::parse(line).map_err(|e| format!("demo JSON: {e}"))?;
        let demo = required_str(&val, "d")?;
        let load_ms = opt_finite_f64(&val, "l")?;
        let p95_ms = opt_finite_f64(&val, "p")?;
        let flip = opt_finite_f64(&val, "f")?;
        let mut regressions = Vec::new();
        if let Some(raw_r) = val.get("r") {
            let Json::Arr(items) = raw_r else {
                return Err(format!("demo `{demo}` field `r` must be an array"));
            };
            for item in items {
                let code = item
                    .as_str()
                    .ok_or_else(|| format!("demo `{demo}` field `r` must hold strings"))?;
                regressions.push(Axis::from_code(code)?);
            }
        }
        Ok(Self {
            demo,
            load_ms,
            p95_ms,
            flip,
            regressions,
        })
    }
}

/// Complete parsed contents of one `site/status/history/<release>.jsonl` file.
#[derive(Debug, Clone, PartialEq)]
pub struct PerfSnapshot {
    pub header: PerfHeader,
    pub lines: Vec<PerfLine>,
}

impl PerfSnapshot {
    /// Serialize the full snapshot as JSONL with demo lines sorted by slug.
    pub fn to_jsonl(&self) -> String {
        let mut sorted = self.lines.clone();
        sorted.sort_by(|a, b| a.demo.cmp(&b.demo));
        let mut out = String::with_capacity(160 + sorted.len() * 50);
        out.push_str(&self.header.to_json_line());
        out.push('\n');
        for line in &sorted {
            out.push_str(&line.to_json_line());
            out.push('\n');
        }
        out
    }

    /// Parse a full JSONL file into a [`PerfSnapshot`].
    pub fn from_jsonl(text: &str) -> Result<Self, String> {
        let mut non_empty = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let first = non_empty
            .next()
            .ok_or_else(|| "perf history file is empty".to_string())?;
        let header = PerfHeader::from_json_line(first)?;
        let mut lines = Vec::new();
        for (idx, raw) in non_empty.enumerate() {
            let parsed =
                PerfLine::from_json_line(raw).map_err(|e| format!("line {}: {e}", idx + 2))?;
            lines.push(parsed);
        }
        Ok(Self { header, lines })
    }
}

/// Reads `site/status/history/releases.json`, returning an empty list if absent.
pub fn read_releases_index(history_dir: &Path) -> Result<Vec<String>, String> {
    let path = history_dir.join("releases.json");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let val = json::parse(&text).map_err(|e| format!("parsing {}: {e}", path.display()))?;
    let Json::Arr(items) = val else {
        return Err(format!("{}: expected a JSON array", path.display()));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let s = item
            .as_str()
            .ok_or_else(|| format!("{}: expected string entries", path.display()))?;
        out.push(s.to_string());
    }
    Ok(out)
}

/// Writes `site/status/history/releases.json` as a compact JSON array.
pub fn write_releases_index(history_dir: &Path, entries: &[String]) -> Result<(), String> {
    fs::create_dir_all(history_dir)
        .map_err(|e| format!("creating {}: {e}", history_dir.display()))?;
    let mut out = String::from("[\n");
    for (i, entry) in entries.iter().enumerate() {
        out.push_str("  ");
        push_json_str(&mut out, entry);
        if i + 1 < entries.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    let path = history_dir.join("releases.json");
    fs::write(&path, out).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Inserts `entry` into the ordered `releases.json` list: semver tags sorted
/// ascending (`v0.3.0`, `v0.4.0`, `v0.5.0`, …) with `"next"` always last.
pub fn upsert_release_entry(entries: &mut Vec<String>, entry: &str) {
    if !entries.iter().any(|e| e == entry) {
        entries.push(entry.to_string());
    }
    entries.sort_by_key(|a| release_sort_key(a));
}

pub(crate) fn release_sort_key(id: &str) -> (u8, (u64, u64, u64), String) {
    if id == "next" {
        return (2, (u64::MAX, u64::MAX, u64::MAX), id.to_string());
    }
    if let Some(rest) = id.strip_prefix('v') {
        let parts: Vec<&str> = rest.split('.').collect();
        if let [maj, min, pat] = parts.as_slice() {
            if let (Ok(a), Ok(b), Ok(c)) = (maj.parse(), min.parse(), pat.parse()) {
                return (0, (a, b, c), id.to_string());
            }
        }
    }
    (1, (0, 0, 0), id.to_string())
}

/// Validates that `site/status/history/next.jsonl` exists, parses cleanly,
/// matches `head` or `parent`, and that `<tag>.jsonl` does not yet exist.
pub(crate) fn verify_release_snapshot(
    root: &Path,
    tag: &str,
    head: &str,
    parent: Option<&str>,
) -> Result<PerfSnapshot, String> {
    let history_dir = root.join(HISTORY_DIR_REL);
    let next_path = history_dir.join("next.jsonl");
    if !next_path.is_file() {
        return Err(format!(
            "missing performance snapshot `{HISTORY_DIR_REL}/next.jsonl` for {tag}: \
             run `cargo run -p xtask -- perf-history snapshot` and commit it first"
        ));
    }
    if history_dir.join(format!("{tag}.jsonl")).exists() {
        return Err(format!(
            "performance snapshot `{HISTORY_DIR_REL}/{tag}.jsonl` already exists"
        ));
    }
    let text = fs::read_to_string(&next_path)
        .map_err(|e| format!("reading {HISTORY_DIR_REL}/next.jsonl: {e}"))?;
    let snapshot = PerfSnapshot::from_jsonl(&text)
        .map_err(|e| format!("invalid {HISTORY_DIR_REL}/next.jsonl: {e}"))?;

    let snap_commit = snapshot.header.commit.trim();
    let matches_commit = |candidate: &str| -> bool {
        !snap_commit.is_empty()
            && (candidate == snap_commit
                || (snap_commit.len() >= 7 && candidate.starts_with(snap_commit))
                || (candidate.len() >= 7 && snap_commit.starts_with(candidate)))
    };

    if !matches_commit(head) && !parent.is_some_and(matches_commit) {
        return Err(format!(
            "performance snapshot `{HISTORY_DIR_REL}/next.jsonl` is for commit `{snap_commit}`, \
             not HEAD (`{head}`) or its parent: re-run `cargo run -p xtask -- perf-history snapshot`"
        ));
    }
    Ok(snapshot)
}

/// Promotes `next.jsonl` to `<tag>.jsonl` on disk and updates `releases.json`.
pub(crate) fn promote_next_snapshot(
    root: &Path,
    tag: &str,
    snapshot: &PerfSnapshot,
) -> Result<(), String> {
    let history_dir = root.join(HISTORY_DIR_REL);
    let next_path = history_dir.join("next.jsonl");
    let release_path = history_dir.join(format!("{tag}.jsonl"));

    let mut frozen = snapshot.clone();
    frozen.header.release = tag.to_string();
    fs::write(&release_path, frozen.to_jsonl())
        .map_err(|e| format!("writing {}: {e}", release_path.display()))?;
    fs::remove_file(&next_path).map_err(|e| format!("removing {}: {e}", next_path.display()))?;

    let mut index = read_releases_index(&history_dir)?;
    index.retain(|entry| entry != "next");
    upsert_release_entry(&mut index, tag);
    write_releases_index(&history_dir, &index)
}

pub(crate) fn required_str(val: &Json, key: &str) -> Result<String, String> {
    val.get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing string field `{key}`"))
}

pub(crate) fn opt_finite_f64(val: &Json, key: &str) -> Result<Option<f64>, String> {
    match val.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Num(n)) if n.is_finite() => Ok(Some(*n)),
        Some(_) => Err(format!("field `{key}` must be a finite number or null")),
    }
}

pub(crate) fn round_to(v: f64, decimals: u32) -> f64 {
    let factor = 10_f64.powi(decimals as i32);
    (v * factor).round() / factor
}

pub(crate) fn push_opt_num(out: &mut String, val: Option<f64>, max_decimals: usize) {
    match val {
        None => out.push_str("null"),
        Some(v) if !v.is_finite() => out.push_str("null"),
        Some(v) => {
            let formatted = format!("{v:.max_decimals$}");
            let trimmed = if formatted.contains('.') {
                let s = formatted.trim_end_matches('0').trim_end_matches('.');
                if s == "-0" {
                    "0"
                } else {
                    s
                }
            } else {
                formatted.as_str()
            };
            out.push_str(trimmed);
        }
    }
}

pub(crate) fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
