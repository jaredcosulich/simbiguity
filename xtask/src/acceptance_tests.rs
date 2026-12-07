#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{Mutex, MutexGuard};

    /// Held by tests that start a cargo build and by tests that time
    /// frames, so the two never run at once: a compile on the other cores
    /// would make a frame-time budget fail for reasons that aren't the
    /// code's (`walk_path_p99_frame_ratio` measured 1.58 beside one, 1.5
    /// allowed, and passes alone).
    static BUSY_CPU: Mutex<()> = Mutex::new(());

    /// Takes [`BUSY_CPU`]. A test that panicked while holding it leaves it
    /// poisoned; the lock still only means "one at a time", so carry on.
    pub(crate) fn one_heavy_test_at_a_time() -> MutexGuard<'static, ()> {
        BUSY_CPU
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits inside the repo")
            .to_path_buf()
    }

    /// Runs cargo with its own target directory, so it never waits on the
    /// lock of the `cargo test` build that is running this test.
    fn cargo(root: &Path) -> Command {
        let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
        cmd.current_dir(root)
            .args(["--color", "never"])
            .env("CARGO_TARGET_DIR", root.join("target").join("xtask-checks"));
        cmd
    }

    /// The `warning:` lines in rustdoc's output, minus cargo's
    /// "generated N warnings" summary lines, which repeat the count.
    fn doc_warnings(stderr: &str) -> Vec<&str> {
        stderr
            .lines()
            .filter(|l| l.starts_with("warning:") && !l.contains(" generated "))
            .collect()
    }

    /// Every `crates/<crate>/examples/<name>.rs`, as (crate, example name).
    fn examples(root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for dir in crate::crate_dirs(root).expect("crates/ is readable") {
            let Ok(entries) = std::fs::read_dir(dir.join("examples")) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|x| x == "rs") {
                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                    out.push((
                        crate::public_api::crate_name(&dir),
                        stem.unwrap_or_default(),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    /// `cargo doc` for the whole workspace gives 0 warnings: no broken
    /// intra-doc link, no bad code block. An outside program learns the API
    /// from these pages, so a link that goes nowhere is a bug.
    #[test]
    fn cargo_doc_warnings() {
        let _quiet = one_heavy_test_at_a_time();
        let root = repo_root();
        let out = cargo(&root)
            .args(["doc", "--workspace", "--no-deps"])
            .output()
            .expect("cargo runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "cargo doc failed:\n{stderr}");
        let warnings = doc_warnings(&stderr);
        assert_eq!(
            warnings.len(),
            0,
            "cargo doc warnings:\n{}",
            warnings.join("\n")
        );
    }

    /// Every example under `crates/*/examples/` builds and runs to a clean
    /// exit: 0 failures. Examples are the first code an outside programmer
    /// copies, so one that no longer runs teaches the wrong thing.
    #[test]
    fn examples_build_and_run() {
        let _quiet = one_heavy_test_at_a_time();
        let root = repo_root();
        let found = examples(&root);
        assert!(
            found.iter().any(|(_, n)| n == "room_with_a_falling_book"),
            "expected the falling-book example, found {found:?}"
        );
        let mut failures = Vec::new();
        for (krate, name) in &found {
            let out = cargo(&root)
                .args(["run", "-q", "-p", krate, "--example", name])
                .output()
                .expect("cargo runs");
            if !out.status.success() {
                failures.push(format!(
                    "{krate} --example {name}:\n{}",
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
        assert_eq!(failures.len(), 0, "{}", failures.join("\n"));
    }

    /// The warning counter skips cargo's per-crate summary line, so one
    /// broken link counts once, not twice.
    #[test]
    fn doc_warnings_counts_each_warning_once() {
        let stderr = "warning: unresolved link to `Wrold`\n  --> src/lib.rs:3:5\n\
                      warning: `simbiguity-physics` (lib doc) generated 1 warning\n\
                      Finished `dev` profile";
        assert_eq!(
            doc_warnings(stderr),
            vec!["warning: unresolved link to `Wrold`"]
        );
        assert!(doc_warnings("Documenting simbiguity-core\n").is_empty());
    }
}
