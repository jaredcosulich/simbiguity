//! Enforces the unified determinism contract across every browser bridge crate.
//!
//! Each `crates/simbiguity-<engine>-wasm` bridge must export
//! `<engine>_fingerprint`, `<engine>_det_probe`, and `<engine>_det_replay`,
//! carry a valid `determinism.toml` golden (non-empty, non-basis decimal `u64`
//! fingerprints, plus a non-empty `reason` when `kind = "stateless"`), and
//! define a `///`-described native `fn determinism_golden_matches` test.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use crate::bridge_exports::{discover_bridges, rust_exports};
    use crate::repo_root;

    const FNV_OFFSET_BASIS: u64 = 14_695_981_039_346_656_037;

    #[derive(Default)]
    struct CaseFlags {
        scenario: bool,
        seed: bool,
        steps: bool,
        k: bool,
        fingerprint: bool,
        what: bool,
    }

    impl CaseFlags {
        fn push_missing(&self, idx: usize, errors: &mut Vec<String>) {
            for (name, present) in [
                ("scenario", self.scenario),
                ("seed", self.seed),
                ("steps", self.steps),
                ("k", self.k),
                ("fingerprint", self.fingerprint),
                ("what", self.what),
            ] {
                if !present {
                    errors.push(format!("case #{idx} missing `{name}`"));
                }
            }
        }
    }

    fn strip_toml_comment(line: &str) -> &str {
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

    fn unquote_toml_str(raw: &str) -> Result<String, String> {
        let trimmed = raw.trim();
        if trimmed.len() < 2 || !trimmed.starts_with('"') || !trimmed.ends_with('"') {
            return Err(format!("expected quoted string, got `{trimmed}`"));
        }
        Ok(trimmed[1..trimmed.len() - 1].to_string())
    }

    fn validate_top_level_key(
        key: &str,
        val: &str,
        line_no: usize,
        kind: &mut String,
        reason: &mut Option<String>,
        errors: &mut Vec<String>,
    ) {
        match key {
            "kind" => match unquote_toml_str(val) {
                Ok(s) if s == "stateful" || s == "stateless" => *kind = s,
                Ok(s) => errors.push(format!("line {line_no}: invalid kind `{s}`")),
                Err(e) => errors.push(format!("line {line_no}: {e}")),
            },
            "reason" => match unquote_toml_str(val) {
                Ok(s) => *reason = Some(s),
                Err(e) => errors.push(format!("line {line_no}: {e}")),
            },
            other => errors.push(format!("line {line_no}: unknown key `{other}`")),
        }
    }

    fn validate_fingerprint_value(val: &str, line_no: usize, errors: &mut Vec<String>) -> bool {
        match unquote_toml_str(val) {
            Ok(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
                match s.parse::<u64>() {
                    Ok(0) => {
                        errors.push(format!("line {line_no}: fingerprint cannot be 0"));
                        false
                    }
                    Ok(FNV_OFFSET_BASIS) => {
                        errors.push(format!(
                            "line {line_no}: fingerprint cannot be the empty-input FNV basis ({FNV_OFFSET_BASIS})"
                        ));
                        false
                    }
                    Ok(_) => true,
                    Err(_) => {
                        errors.push(format!(
                            "line {line_no}: fingerprint out of u64 range `{s}`"
                        ));
                        false
                    }
                }
            }
            Ok(s) => {
                errors.push(format!(
                    "line {line_no}: fingerprint must be a decimal u64 string, got `{s}`"
                ));
                false
            }
            Err(e) => {
                errors.push(format!("line {line_no}: {e}"));
                false
            }
        }
    }

    fn validate_u32_flag(
        val: &str,
        key: &str,
        line_no: usize,
        flag: &mut bool,
        errors: &mut Vec<String>,
    ) {
        if val.replace('_', "").parse::<u32>().is_ok() {
            *flag = true;
        } else {
            errors.push(format!("line {line_no}: invalid {key} `{val}`"));
        }
    }

    fn validate_case_key(
        key: &str,
        val: &str,
        line_no: usize,
        flags: &mut CaseFlags,
        errors: &mut Vec<String>,
    ) {
        match key {
            "scenario" => validate_u32_flag(val, key, line_no, &mut flags.scenario, errors),
            "seed" => validate_u32_flag(val, key, line_no, &mut flags.seed, errors),
            "steps" => validate_u32_flag(val, key, line_no, &mut flags.steps, errors),
            "k" => validate_u32_flag(val, key, line_no, &mut flags.k, errors),
            "fingerprint" => {
                if validate_fingerprint_value(val, line_no, errors) {
                    flags.fingerprint = true;
                }
            }
            "what" => match unquote_toml_str(val) {
                Ok(s) if !s.trim().is_empty() => flags.what = true,
                Ok(_) => errors.push(format!("line {line_no}: `what` cannot be empty")),
                Err(e) => errors.push(format!("line {line_no}: {e}")),
            },
            other => errors.push(format!("line {line_no}: unknown case key `{other}`")),
        }
    }

    fn validate_determinism_toml(text: &str) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        let mut kind = String::from("stateful");
        let mut reason: Option<String> = None;
        let mut case_count = 0usize;
        let mut current: Option<CaseFlags> = None;

        for (i, raw) in text.lines().enumerate() {
            let line_no = i + 1;
            let line = strip_toml_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if line == "[[case]]" {
                if let Some(prev) = current.take() {
                    prev.push_missing(case_count, &mut errors);
                }
                case_count += 1;
                current = Some(CaseFlags::default());
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                errors.push(format!("line {line_no}: malformed entry `{line}`"));
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match current.as_mut() {
                None => {
                    validate_top_level_key(key, val, line_no, &mut kind, &mut reason, &mut errors)
                }
                Some(flags) => validate_case_key(key, val, line_no, flags, &mut errors),
            }
        }
        if let Some(last) = current.take() {
            last.push_missing(case_count, &mut errors);
        }
        if case_count == 0 {
            errors.push("determinism.toml has no [[case]] entries".to_string());
        }
        if kind == "stateless" && reason.as_deref().map(str::trim).unwrap_or("").is_empty() {
            errors.push("kind = \"stateless\" requires a non-empty `reason`".to_string());
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn bridge_has_documented_golden_test(crate_dir: &Path) -> bool {
        let src = crate_dir.join("src");
        let Ok(entries) = fs::read_dir(&src) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let lines: Vec<&str> = text.lines().collect();
            for (idx, line) in lines.iter().enumerate() {
                if line.contains("fn determinism_golden_matches") {
                    let mut saw_doc = false;
                    let mut j = idx;
                    while j > 0 {
                        j -= 1;
                        let prev = lines[j].trim();
                        if prev.starts_with("///") {
                            saw_doc = true;
                            break;
                        }
                        if prev.starts_with("#[") || prev.is_empty() {
                            continue;
                        }
                        break;
                    }
                    if saw_doc {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `validate_determinism_toml` accepts valid stateful and stateless files
    /// and rejects placeholder fingerprints, missing fields, and missing
    /// stateless reasons.
    #[test]
    fn validate_determinism_toml_catches_invalid_goldens() {
        let valid = "kind = \"stateless\"\nreason = \"pure\"\n[[case]]\nscenario = 0\nseed = 1\nsteps = 5\nk = 2\nfingerprint = \"123456789\"\nwhat = \"smoke\"\n";
        assert!(validate_determinism_toml(valid).is_ok());

        let zero_fp = "[[case]]\nscenario = 0\nseed = 1\nsteps = 5\nk = 2\nfingerprint = \"0\"\nwhat = \"bad\"\n";
        assert!(validate_determinism_toml(zero_fp).is_err());

        let basis_fp = format!(
            "[[case]]\nscenario = 0\nseed = 1\nsteps = 5\nk = 2\nfingerprint = \"{FNV_OFFSET_BASIS}\"\nwhat = \"basis\"\n"
        );
        assert!(validate_determinism_toml(&basis_fp).is_err());

        let no_reason = "kind = \"stateless\"\n[[case]]\nscenario = 0\nseed = 1\nsteps = 5\nk = 2\nfingerprint = \"42\"\nwhat = \"x\"\n";
        assert!(validate_determinism_toml(no_reason).is_err());
    }

    /// Every bridge crate meets the shared determinism contract: it exports
    /// `<engine>_fingerprint`, `<engine>_det_probe` and `<engine>_det_replay`,
    /// carries a valid `determinism.toml` golden (non-empty, non-basis decimal
    /// `u64` fingerprints, plus `reason` when `kind = "stateless"`), and has a
    /// `///`-described native `fn determinism_golden_matches` test.
    #[test]
    fn every_bridge_has_a_determinism_contract() {
        let mut missing = Vec::new();
        for bridge in discover_bridges(&repo_root()).expect("bridge crates are readable") {
            let mut problems = Vec::new();
            let exports = rust_exports(&bridge.crate_dir).expect("bridge src/ is readable");
            for suffix in ["fingerprint", "det_probe", "det_replay"] {
                let expected = format!("{}_{suffix}", bridge.engine);
                if !exports.contains(&expected) {
                    problems.push(format!("missing export `{expected}`"));
                }
            }

            let golden_path = bridge.crate_dir.join("determinism.toml");
            match fs::read_to_string(&golden_path) {
                Ok(text) => {
                    if let Err(errs) = validate_determinism_toml(&text) {
                        problems.extend(errs);
                    }
                }
                Err(_) => problems.push("missing determinism.toml".to_string()),
            }

            if !bridge_has_documented_golden_test(&bridge.crate_dir) {
                problems
                    .push("missing `///`-described `fn determinism_golden_matches`".to_string());
            }

            if !problems.is_empty() {
                missing.push(format!("{}: {}", bridge.engine, problems.join("; ")));
            }
        }
        assert_eq!(
            missing.len(),
            0,
            "bridges violating determinism contract:\n  {}",
            missing.join("\n  ")
        );
    }
}
