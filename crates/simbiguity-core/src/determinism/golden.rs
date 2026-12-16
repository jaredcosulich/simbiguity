//! Zero-dependency parser and checker for per-bridge `determinism.toml` golden
//! files.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use super::FNV_OFFSET_BASIS;

/// One `[[case]]` entry parsed from a bridge's `determinism.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenCase {
    /// Scenario selector passed to `<engine>_det_probe`.
    pub scenario: u32,
    /// Seed passed to `<engine>_det_probe`.
    pub seed: u32,
    /// Number of initial steps before probing and snapshotting.
    pub steps: u32,
    /// Number of replay steps after snapshot/restore.
    pub k: u32,
    /// Expected decimal `u64` fingerprint returned by `<engine>_det_probe`.
    pub fingerprint: u64,
    /// Human-readable description of the scenario case.
    pub what: String,
}

/// Parsed contents of a bridge's `determinism.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenFile {
    /// `"stateful"` (default when omitted) or `"stateless"`.
    pub kind: String,
    /// Optional explanation, required when `kind == "stateless"`.
    pub reason: Option<String>,
    /// One or more golden determinism cases.
    pub cases: Vec<GoldenCase>,
}

/// Error returned when a `determinism.toml` golden file is malformed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenError {
    /// 1-based line number where parsing failed (0 for whole-file errors).
    pub line: usize,
    /// Diagnostic message naming the offending key or value.
    pub message: String,
}

impl fmt::Display for GoldenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: {}", self.line, self.message)
        } else {
            write!(f, "{}", self.message)
        }
    }
}

#[derive(Default)]
struct PartialCase {
    start_line: usize,
    scenario: Option<u32>,
    seed: Option<u32>,
    steps: Option<u32>,
    k: Option<u32>,
    fingerprint: Option<u64>,
    what: Option<String>,
}

impl PartialCase {
    fn finish(self) -> Result<GoldenCase, GoldenError> {
        let line = self.start_line;
        let require = |name: &str| GoldenError {
            line,
            message: format!("missing `{name}` in [[case]]"),
        };
        Ok(GoldenCase {
            scenario: self.scenario.ok_or_else(|| require("scenario"))?,
            seed: self.seed.ok_or_else(|| require("seed"))?,
            steps: self.steps.ok_or_else(|| require("steps"))?,
            k: self.k.ok_or_else(|| require("k"))?,
            fingerprint: self.fingerprint.ok_or_else(|| require("fingerprint"))?,
            what: self.what.ok_or_else(|| require("what"))?,
        })
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quotes = false;
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == '#' {
            return &line[..idx];
        }
    }
    line
}

fn parse_quoted_string(raw: &str, line: usize) -> Result<String, GoldenError> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 || !trimmed.starts_with('"') || !trimmed.ends_with('"') {
        return Err(GoldenError {
            line,
            message: format!("expected quoted string, got `{trimmed}`"),
        });
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    return Err(GoldenError {
                        line,
                        message: format!("unsupported escape `\\{other}`"),
                    });
                }
                None => {
                    return Err(GoldenError {
                        line,
                        message: "dangling backslash in string".to_string(),
                    });
                }
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_u32_field(raw: &str, key: &str, line: usize) -> Result<u32, GoldenError> {
    let clean: String = raw.trim().chars().filter(|&c| c != '_').collect();
    clean.parse::<u32>().map_err(|_| GoldenError {
        line,
        message: format!("invalid u32 for `{key}`: `{raw}`"),
    })
}

fn parse_u64_string_field(raw: &str, key: &str, line: usize) -> Result<u64, GoldenError> {
    let s = parse_quoted_string(raw, line)?;
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(GoldenError {
            line,
            message: format!("`{key}` must be a decimal u64 string, got `{s}`"),
        });
    }
    s.parse::<u64>().map_err(|_| GoldenError {
        line,
        message: format!("`{key}` out of u64 range: `{s}`"),
    })
}

fn parse_top_level_entry(
    key: &str,
    val: &str,
    line_no: usize,
    kind: &mut Option<String>,
    reason: &mut Option<String>,
) -> Result<(), GoldenError> {
    match key {
        "kind" => {
            let parsed = parse_quoted_string(val, line_no)?;
            if parsed != "stateful" && parsed != "stateless" {
                return Err(GoldenError {
                    line: line_no,
                    message: format!(
                        "`kind` must be \"stateful\" or \"stateless\", got \"{parsed}\""
                    ),
                });
            }
            *kind = Some(parsed);
            Ok(())
        }
        "reason" => {
            *reason = Some(parse_quoted_string(val, line_no)?);
            Ok(())
        }
        _ => Err(GoldenError {
            line: line_no,
            message: format!("unknown top-level key `{key}`"),
        }),
    }
}

fn parse_case_entry(
    case: &mut PartialCase,
    key: &str,
    val: &str,
    line_no: usize,
) -> Result<(), GoldenError> {
    match key {
        "scenario" => case.scenario = Some(parse_u32_field(val, key, line_no)?),
        "seed" => case.seed = Some(parse_u32_field(val, key, line_no)?),
        "steps" => case.steps = Some(parse_u32_field(val, key, line_no)?),
        "k" => case.k = Some(parse_u32_field(val, key, line_no)?),
        "fingerprint" => case.fingerprint = Some(parse_u64_string_field(val, key, line_no)?),
        "what" => case.what = Some(parse_quoted_string(val, line_no)?),
        _ => {
            return Err(GoldenError {
                line: line_no,
                message: format!("unknown [[case]] key `{key}`"),
            });
        }
    }
    Ok(())
}

fn finalize_golden_file(
    kind: Option<String>,
    reason: Option<String>,
    cases: Vec<GoldenCase>,
) -> Result<GoldenFile, GoldenError> {
    if cases.is_empty() {
        return Err(GoldenError {
            line: 0,
            message: "determinism.toml must contain at least one [[case]]".to_string(),
        });
    }
    let kind = kind.unwrap_or_else(|| "stateful".to_string());
    if kind == "stateless" && reason.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Err(GoldenError {
            line: 0,
            message: "kind = \"stateless\" requires a non-empty `reason`".to_string(),
        });
    }
    Ok(GoldenFile {
        kind,
        reason,
        cases,
    })
}

/// Parses a full `determinism.toml` file (top-level `kind` / `reason` plus
/// `[[case]]` tables).
pub fn parse_golden_file(text: &str) -> Result<GoldenFile, GoldenError> {
    let mut kind: Option<String> = None;
    let mut reason: Option<String> = None;
    let mut cases = Vec::new();
    let mut current: Option<PartialCase> = None;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[case]]" {
            if let Some(prev) = current.take() {
                cases.push(prev.finish()?);
            }
            current = Some(PartialCase {
                start_line: line_no,
                ..PartialCase::default()
            });
            continue;
        }
        if line.starts_with('[') {
            return Err(GoldenError {
                line: line_no,
                message: format!("unexpected table header `{line}`"),
            });
        }
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            return Err(GoldenError {
                line: line_no,
                message: format!("expected `key = value`, got `{line}`"),
            });
        };
        let key = key_raw.trim();
        let val = val_raw.trim();

        match current.as_mut() {
            None => parse_top_level_entry(key, val, line_no, &mut kind, &mut reason)?,
            Some(case) => parse_case_entry(case, key, val, line_no)?,
        }
    }

    if let Some(last) = current.take() {
        cases.push(last.finish()?);
    }

    finalize_golden_file(kind, reason, cases)
}

/// Parses the `[[case]]` entries from a `determinism.toml` golden file.
pub fn parse_golden(text: &str) -> Result<Vec<GoldenCase>, GoldenError> {
    parse_golden_file(text).map(|file| file.cases)
}

fn check_single_case(
    case: &GoldenCase,
    probe: fn(u32, u32, u32) -> u64,
    replay: fn(u32, u32, u32, u32) -> u64,
    failures: &mut Vec<String>,
) {
    if case.fingerprint == 0 || case.fingerprint == FNV_OFFSET_BASIS {
        failures.push(format!(
            "case `{}` has invalid placeholder fingerprint {}",
            case.what, case.fingerprint
        ));
        return;
    }
    let actual = probe(case.scenario, case.seed, case.steps);
    if actual != case.fingerprint {
        failures.push(format!(
            "case `{}` (scenario={}, seed={}, steps={}): expected {}, got {}: if the physics change is intended, set `fingerprint = \"{}\"` in determinism.toml",
            case.what, case.scenario, case.seed, case.steps, case.fingerprint, actual, actual
        ));
    }
    let expected_after_k = probe(case.scenario, case.seed, case.steps.saturating_add(case.k));
    let replayed = replay(case.scenario, case.seed, case.steps, case.k);
    if replayed == 0 || replayed != expected_after_k {
        failures.push(format!(
            "case `{}` replay failed (scenario={}, seed={}, steps={}, k={}): expected {}, got {}",
            case.what, case.scenario, case.seed, case.steps, case.k, expected_after_k, replayed
        ));
    }
}

/// Verifies every `[[case]]` in a `determinism.toml` string against a bridge's
/// `probe` and `replay` functions.
///
/// For each case it asserts:
/// 1. The golden fingerprint is neither `0` nor [`FNV_OFFSET_BASIS`].
/// 2. `probe(scenario, seed, steps) == fingerprint`.
/// 3. `replay(scenario, seed, steps, k)` is non-zero and equals
///    `probe(scenario, seed, steps + k)`.
///
/// On mismatch, the error message names both expected and actual values so an
/// intended physics change can be updated in a reviewed one-line diff.
pub fn check_golden(
    text: &str,
    probe: fn(u32, u32, u32) -> u64,
    replay: fn(u32, u32, u32, u32) -> u64,
) -> Result<(), String> {
    let file = parse_golden_file(text).map_err(|e| format!("invalid determinism.toml: {e}"))?;
    let mut failures = Vec::new();
    for case in &file.cases {
        check_single_case(case, probe, replay, &mut failures);
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::determinism::Fingerprint;

    fn sample_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
        let mut fp = Fingerprint::new();
        fp.u32(scenario).u32(seed).u32(steps);
        fp.finish()
    }

    fn sample_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
        sample_probe(scenario, seed, steps.saturating_add(k))
    }

    /// `parse_golden_file` parses comments, escaped quotes, underscores in u32
    /// fields, and `kind = "stateless"` with a `reason`.
    #[test]
    fn parse_golden_file_handles_comments_escapes_and_stateless_reason() {
        let text = r#"
# Top comment
kind = "stateless"
reason = "Pure forward evaluator; no mutable state" # trailing comment

[[case]]
scenario = 0
seed = 1_000
steps = 10
k = 5
fingerprint = "16452471488581957077"
what = "escaped \"quote\" # not a comment"
"#;
        let parsed = parse_golden_file(text).expect("valid stateless golden");
        assert_eq!(parsed.kind, "stateless");
        assert_eq!(
            parsed.reason.as_deref(),
            Some("Pure forward evaluator; no mutable state")
        );
        assert_eq!(parsed.cases.len(), 1);
        assert_eq!(parsed.cases[0].seed, 1000);
        assert_eq!(parsed.cases[0].fingerprint, 16_452_471_488_581_957_077);
        assert_eq!(parsed.cases[0].what, "escaped \"quote\" # not a comment");
    }

    /// `parse_golden` defaults `kind` to `"stateful"` when omitted and rejects
    /// missing required fields, unknown keys, invalid kind, and missing
    /// stateless reason.
    #[test]
    fn parse_golden_rejects_malformed_inputs() {
        let cases = parse_golden(
            "[[case]]\nscenario = 0\nseed = 1\nsteps = 2\nk = 1\nfingerprint = \"42\"\nwhat = \"ok\"\n",
        )
        .expect("default stateful");
        assert_eq!(cases.len(), 1);

        assert!(parse_golden("").is_err());
        assert!(parse_golden_file("kind = \"stateless\"\n[[case]]\nscenario = 0\nseed = 1\nsteps = 2\nk = 1\nfingerprint = \"42\"\nwhat = \"ok\"\n").is_err());
        assert!(parse_golden_file("kind = \"bogus\"\n[[case]]\nscenario = 0\nseed = 1\nsteps = 2\nk = 1\nfingerprint = \"42\"\nwhat = \"ok\"\n").is_err());
        assert!(parse_golden("[other]\n").is_err());
        assert!(parse_golden("[[case]]\nscenario = 0\n").is_err());
        assert!(parse_golden("[[case]]\nscenario = 0\nseed = 1\nsteps = 2\nk = 1\nfingerprint = \"not-digits\"\nwhat = \"x\"\n").is_err());
    }

    /// Editing a committed golden fingerprint's last digit by one causes
    /// `check_golden` to fail and report both the expected and actual values.
    #[test]
    fn determinism_golden_rejects_off_by_one() {
        let good_val = sample_probe(0, 7, 10);
        let good_toml = format!(
            "kind = \"stateful\"\n\n[[case]]\nscenario = 0\nseed = 7\nsteps = 10\nk = 5\nfingerprint = \"{good_val}\"\nwhat = \"sample\"\n"
        );
        assert!(check_golden(&good_toml, sample_probe, sample_replay).is_ok());

        let off_by_one = good_val ^ 1;
        let bad_toml = format!(
            "kind = \"stateful\"\n\n[[case]]\nscenario = 0\nseed = 7\nsteps = 10\nk = 5\nfingerprint = \"{off_by_one}\"\nwhat = \"sample\"\n"
        );
        let err = check_golden(&bad_toml, sample_probe, sample_replay).unwrap_err();
        let failures = usize::from(
            err.contains(&good_val.to_string()) && err.contains(&off_by_one.to_string()),
        );
        assert!(failures >= 1, "unexpected error message: {err}");
    }

    /// `check_golden` rejects placeholder fingerprints (`0` or
    /// `FNV_OFFSET_BASIS`) and catches replay mismatches when `replay` returns
    /// `0` or diverges from `probe(scenario, seed, steps + k)`.
    #[test]
    fn check_golden_rejects_placeholder_and_replay_mismatch() {
        fn broken_replay(_: u32, _: u32, _: u32, _: u32) -> u64 {
            0
        }
        let basis_toml = format!(
            "[[case]]\nscenario = 0\nseed = 1\nsteps = 1\nk = 1\nfingerprint = \"{FNV_OFFSET_BASIS}\"\nwhat = \"basis\"\n"
        );
        assert!(check_golden(&basis_toml, sample_probe, sample_replay)
            .unwrap_err()
            .contains("placeholder"));

        let good_val = sample_probe(0, 1, 5);
        let good_toml = format!(
            "[[case]]\nscenario = 0\nseed = 1\nsteps = 5\nk = 2\nfingerprint = \"{good_val}\"\nwhat = \"replay-check\"\n"
        );
        assert!(check_golden(&good_toml, sample_probe, broken_replay)
            .unwrap_err()
            .contains("replay failed"));
    }
}
