#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// No leftovers are committed: git tracks no merge debris (`.orig`,
    /// `.rej`), stray patches, `scratch*` files, or loose `.rs` files at the
    /// repo root. Those come from interrupted edits and confuse anyone who
    /// clones the project to learn from it.
    #[test]
    fn test_no_junk_files_in_tree() {
        let root = repo_root();
        let output = Command::new("git")
            .current_dir(&root)
            .args(["ls-files"])
            .output()
            .unwrap();

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if line.ends_with(".orig")
                || line.ends_with(".rej")
                || line.ends_with(".patch")
                || line == "patch.diff"
                || line.starts_with("scratch")
            {
                panic!("Junk file found in tree: {}", line);
            }
            if line.ends_with(".rs") && !line.contains("/") {
                panic!("Root-level Rust file found in tree: {}", line);
            }
        }
    }

    /// `scripts/check-extra.sh` is valid POSIX sh and runs only the checks no
    /// other editor static check or test partition covers (umbrella
    /// `--all-features` clippy/tests, workspace rustdoc, and the worked
    /// example), never re-running the full workspace or node test suites.
    #[test]
    fn test_check_extra_script_is_valid_and_slim() {
        let root = repo_root();
        let script = root.join("scripts/check-extra.sh");
        let text = std::fs::read_to_string(&script)
            .expect("scripts/check-extra.sh must exist and be readable");

        let syntax = Command::new("sh")
            .arg("-n")
            .arg(&script)
            .output()
            .expect("sh -n should execute");
        assert!(
            syntax.status.success(),
            "scripts/check-extra.sh failed sh -n: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );

        let commands: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();

        assert!(
            commands.contains(&"set -e"),
            "scripts/check-extra.sh must enable set -e"
        );
        for required in [
            "cargo clippy -p simbiguity --all-features --all-targets -- -D warnings",
            "cargo test -p simbiguity --all-features",
            "RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace --no-deps --all-features",
            "cargo run -q -p simbiguity --all-features --example room_with_a_falling_book",
        ] {
            assert!(
                commands.contains(&required),
                "scripts/check-extra.sh missing required check: {required}"
            );
        }
        for forbidden in [
            "cargo fmt",
            "cargo clippy --workspace",
            "cargo test --workspace",
            "build-site.sh",
            "node --test",
        ] {
            assert!(
                !commands.iter().any(|cmd| cmd.contains(forbidden)),
                "scripts/check-extra.sh must not duplicate {forbidden}"
            );
        }
    }

    /// `.codeyam/editor.json` points the editor's static check at
    /// `scripts/check-extra.sh` under the name `check-extra` rather than
    /// `check-all`, while keeping `cargo-fmt`, `cargo-clippy`, and `build-site`.
    #[test]
    fn test_editor_static_checks_uses_check_extra() {
        let root = repo_root();
        let text = std::fs::read_to_string(root.join(".codeyam/editor.json"))
            .expect(".codeyam/editor.json must be readable");
        let parsed = crate::json::parse(&text).expect(".codeyam/editor.json must be valid JSON");
        let checks = parsed
            .get("staticChecks")
            .expect("staticChecks key must exist")
            .items();

        let entries: Vec<(&str, &str)> = checks
            .iter()
            .map(|entry| {
                (
                    entry.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                    entry.get("command").and_then(|v| v.as_str()).unwrap_or(""),
                )
            })
            .collect();

        assert!(
            entries.contains(&("check-extra", "sh scripts/check-extra.sh")),
            "staticChecks must contain check-extra -> sh scripts/check-extra.sh, got {entries:?}"
        );
        assert!(
            !entries
                .iter()
                .any(|(name, cmd)| *name == "check-all" || cmd.contains("check-all.sh")),
            "staticChecks must no longer run check-all.sh, got {entries:?}"
        );
        for kept in ["cargo-fmt", "cargo-clippy", "build-site"] {
            assert!(
                entries.iter().any(|(name, _)| *name == kept),
                "staticChecks must keep {kept}, got {entries:?}"
            );
        }
    }

    /// `scripts/check-all.sh` stays intact as the human and CI full-check entry
    /// point while noting that the editor runs `scripts/check-extra.sh` instead.
    #[test]
    fn test_check_all_script_stays_full_entry_point() {
        let root = repo_root();
        let script = root.join("scripts/check-all.sh");
        let text = std::fs::read_to_string(&script)
            .expect("scripts/check-all.sh must exist and be readable");

        let syntax = Command::new("sh")
            .arg("-n")
            .arg(&script)
            .output()
            .expect("sh -n should execute");
        assert!(
            syntax.status.success(),
            "scripts/check-all.sh failed sh -n: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );

        assert!(
            text.lines()
                .take(4)
                .any(|line| line.starts_with('#') && line.contains("scripts/check-extra.sh")),
            "scripts/check-all.sh should note scripts/check-extra.sh in its top comment"
        );
        for expected in [
            "cargo fmt --all -- --check",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "cargo test --workspace",
            "cargo clippy -p simbiguity --all-features --all-targets -- -D warnings",
            "cargo test -p simbiguity --all-features",
            "RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace --no-deps --all-features",
            "cargo run -q -p simbiguity --all-features --example room_with_a_falling_book",
            "sh scripts/build-site.sh",
            "node --test \"site/**/*.test.js\"",
        ] {
            assert!(
                text.lines().any(|line| line.trim() == expected),
                "scripts/check-all.sh must keep command: {expected}"
            );
        }
    }
}
